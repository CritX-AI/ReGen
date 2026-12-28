// SPDX-License-Identifier: Apache-2.0
use html5ever::{
    Attribute, QualName,
    driver::{ParseOpts, parse_document, parse_fragment},
    tendril::{StrTendril, TendrilSink},
    tree_builder::{ElementFlags, NodeOrText, QuirksMode, TreeSink},
};
use regen_render::html::{DomNode, Fragment, NodeValue, ParsePolicy};
use std::{
    borrow::Cow,
    cell::RefCell,
    rc::{Rc, Weak},
};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Value {
    Document,
    Doctype(String, String, String),
    Element(String, String),
    Text,
    Comment(String),
    ProcessingInstruction(String, String),
}

#[derive(Debug)]
struct Node {
    value: Value,
    name: Option<QualName>,
    text: RefCell<String>,
    attributes: RefCell<Vec<Attribute>>,
    parent: RefCell<Weak<Node>>,
    children: RefCell<Vec<Rc<Node>>>,
    template: Option<Rc<Node>>,
    integration: bool,
}

impl Node {
    fn new(
        value: Value,
        name: Option<QualName>,
        attributes: Vec<Attribute>,
        template: Option<Rc<Node>>,
        integration: bool,
    ) -> Rc<Self> {
        Rc::new(Self {
            value,
            name,
            text: RefCell::default(),
            attributes: RefCell::new(attributes),
            parent: RefCell::new(Weak::new()),
            children: RefCell::default(),
            template,
            integration,
        })
    }

    fn document() -> Rc<Self> {
        Self::new(Value::Document, None, Vec::new(), None, false)
    }
}

struct Sink {
    document: Rc<Node>,
}

impl Sink {
    fn new() -> Self {
        Self {
            document: Node::document(),
        }
    }

    fn detach(node: &Rc<Node>) {
        if let Some(parent) = node.parent.borrow().upgrade() {
            parent
                .children
                .borrow_mut()
                .retain(|child| !Rc::ptr_eq(child, node));
        }
        *node.parent.borrow_mut() = Weak::new();
    }

    fn insert(parent: &Rc<Node>, child: NodeOrText<Rc<Node>>, before: Option<&Rc<Node>>) {
        let index = before
            .and_then(|before| {
                parent
                    .children
                    .borrow()
                    .iter()
                    .position(|child| Rc::ptr_eq(child, before))
            })
            .unwrap_or_else(|| parent.children.borrow().len());
        let child = match child {
            NodeOrText::AppendNode(node) => {
                Self::detach(&node);
                node
            }
            NodeOrText::AppendText(text) => {
                if index > 0 {
                    let previous = parent.children.borrow()[index - 1].clone();
                    if previous.value == Value::Text {
                        previous.text.borrow_mut().push_str(&text);
                        return;
                    }
                }
                let node = Node::new(Value::Text, None, Vec::new(), None, false);
                node.text.borrow_mut().push_str(&text);
                node
            }
        };
        *child.parent.borrow_mut() = Rc::downgrade(parent);
        let index = before
            .and_then(|before| {
                parent
                    .children
                    .borrow()
                    .iter()
                    .position(|child| Rc::ptr_eq(child, before))
            })
            .unwrap_or_else(|| parent.children.borrow().len());
        parent.children.borrow_mut().insert(index, child);
    }
}

impl TreeSink for Sink {
    type Handle = Rc<Node>;
    type Output = Rc<Node>;
    type ElemName<'a>
        = &'a QualName
    where
        Self: 'a;

    fn finish(self) -> Rc<Node> {
        self.document
    }

    fn parse_error(&self, _: Cow<'static, str>) {}

    fn get_document(&self) -> Rc<Node> {
        self.document.clone()
    }

    fn elem_name<'a>(&'a self, node: &'a Rc<Node>) -> &'a QualName {
        node.name.as_ref().expect("element name")
    }

    fn create_element(
        &self,
        name: QualName,
        attributes: Vec<Attribute>,
        flags: ElementFlags,
    ) -> Rc<Node> {
        let template = flags.template.then(Node::document);
        Node::new(
            Value::Element(name.ns.to_string(), name.local.to_string()),
            Some(name),
            attributes,
            template,
            flags.mathml_annotation_xml_integration_point,
        )
    }

    fn create_comment(&self, text: StrTendril) -> Rc<Node> {
        Node::new(
            Value::Comment(text.to_string()),
            None,
            Vec::new(),
            None,
            false,
        )
    }

    fn create_pi(&self, target: StrTendril, text: StrTendril) -> Rc<Node> {
        Node::new(
            Value::ProcessingInstruction(target.to_string(), text.to_string()),
            None,
            Vec::new(),
            None,
            false,
        )
    }

    fn append(&self, parent: &Rc<Node>, child: NodeOrText<Rc<Node>>) {
        Self::insert(parent, child, None);
    }

    fn append_based_on_parent_node(
        &self,
        node: &Rc<Node>,
        previous: &Rc<Node>,
        child: NodeOrText<Rc<Node>>,
    ) {
        if let Some(parent) = node.parent.borrow().upgrade() {
            Self::insert(&parent, child, Some(node));
        } else {
            Self::insert(previous, child, None);
        }
    }

    fn append_doctype_to_document(
        &self,
        name: StrTendril,
        public_id: StrTendril,
        system_id: StrTendril,
    ) {
        let node = Node::new(
            Value::Doctype(
                name.to_string(),
                public_id.to_string(),
                system_id.to_string(),
            ),
            None,
            Vec::new(),
            None,
            false,
        );
        Self::insert(&self.document, NodeOrText::AppendNode(node), None);
    }

    fn get_template_contents(&self, node: &Rc<Node>) -> Rc<Node> {
        node.template.as_ref().expect("template contents").clone()
    }

    fn same_node(&self, left: &Rc<Node>, right: &Rc<Node>) -> bool {
        Rc::ptr_eq(left, right)
    }

    fn set_quirks_mode(&self, _: QuirksMode) {}

    fn append_before_sibling(&self, sibling: &Rc<Node>, child: NodeOrText<Rc<Node>>) {
        let parent = sibling.parent.borrow().upgrade().expect("sibling parent");
        Self::insert(&parent, child, Some(sibling));
    }

    fn add_attrs_if_missing(&self, target: &Rc<Node>, attributes: Vec<Attribute>) {
        let mut current = target.attributes.borrow_mut();
        for attribute in attributes {
            if !current.iter().any(|old| old.name == attribute.name) {
                current.push(attribute);
            }
        }
    }

    fn remove_from_parent(&self, target: &Rc<Node>) {
        Self::detach(target);
    }

    fn reparent_children(&self, node: &Rc<Node>, new_parent: &Rc<Node>) {
        let children = std::mem::take(&mut *node.children.borrow_mut());
        for child in children {
            Self::insert(new_parent, NodeOrText::AppendNode(child), None);
        }
    }

    fn is_mathml_annotation_xml_integration_point(&self, node: &Rc<Node>) -> bool {
        node.integration
    }

    fn pop(&self, node: &Rc<Node>) {
        if matches!(&node.value, Value::Element(ns, local)
            if ns == "http://www.w3.org/1999/xhtml" && local == "option")
        {
            self.maybe_clone_an_option_into_selectedcontent(node);
        }
    }

    fn maybe_clone_an_option_into_selectedcontent(&self, option: &Rc<Node>) {
        fn element(node: &Rc<Node>, local: &str) -> bool {
            node.name.as_ref().is_some_and(|name| {
                AsRef::<str>::as_ref(&name.ns) == "http://www.w3.org/1999/xhtml"
                    && AsRef::<str>::as_ref(&name.local) == local
            })
        }
        fn attr(node: &Rc<Node>, local: &str) -> bool {
            node.attributes.borrow().iter().any(|attribute| {
                AsRef::<str>::as_ref(&attribute.name.ns).is_empty()
                    && AsRef::<str>::as_ref(&attribute.name.local) == local
            })
        }
        fn copyable(node: &&Rc<Node>) -> bool {
            match &node.value {
                Value::Element(ns, local) if ns == "http://www.w3.org/1999/xhtml" => !matches!(
                    local.as_str(),
                    "embed" | "frame" | "iframe" | "object" | "script"
                ),
                Value::Element(ns, local) if ns == "http://www.w3.org/2000/svg" => local != "script",
                _ => true,
            }
        }
        fn clone_node(node: &Rc<Node>) -> Rc<Node> {
            let template = node.template.as_ref().map(clone_node);
            let cloned = Node::new(
                node.value.clone(),
                node.name.clone(),
                node.attributes.borrow().clone(),
                template,
                node.integration,
            );
            *cloned.text.borrow_mut() = node.text.borrow().clone();
            for child in node.children.borrow().iter().filter(copyable) {
                Sink::insert(&cloned, NodeOrText::AppendNode(clone_node(child)), None);
            }
            cloned
        }

        let mut ancestor = option.parent.borrow().upgrade();
        let mut optgroup = false;
        let select = loop {
            let Some(node) = ancestor else {
                return;
            };
            if element(&node, "datalist") || element(&node, "hr") || element(&node, "option") {
                return;
            }
            if element(&node, "optgroup") {
                if optgroup {
                    return;
                }
                optgroup = true;
            }
            if element(&node, "select") {
                break node;
            }
            ancestor = node.parent.borrow().upgrade();
        };
        if attr(&select, "multiple") {
            return;
        }
        let mut pending = vec![select.clone()];
        let mut options = Vec::new();
        let mut selectedcontents = Vec::new();
        while let Some(node) = pending.pop() {
            if !Rc::ptr_eq(&node, &select) && element(&node, "select") {
                continue;
            }
            if element(&node, "option") {
                options.push(node);
                continue;
            }
            if element(&node, "selectedcontent") {
                selectedcontents.push(node);
                continue;
            }
            pending.extend(node.children.borrow().iter().rev().cloned());
        }
        let selected = options
            .iter()
            .rev()
            .find(|node| attr(node, "selected"))
            .or_else(|| options.iter().find(|node| !attr(node, "disabled")));
        if selected.is_some_and(|choice| !Rc::ptr_eq(choice, option)) {
            return;
        }
        for target in selectedcontents {
            for old in std::mem::take(&mut *target.children.borrow_mut()) {
                *old.parent.borrow_mut() = Weak::new();
            }
            if let Some(selected) = selected {
                for child in selected.children.borrow().iter().filter(copyable) {
                    Self::insert(&target, NodeOrText::AppendNode(clone_node(child)), None);
                }
            }
        }
    }
}

pub struct Product {
    pub maximum_depth: u64,
    pub identifiers: Vec<String>,
}

fn check(node: &Rc<Node>, observed: &DomNode, depth: u64, connected: bool, product: &mut Product) {
    product.maximum_depth = product.maximum_depth.max(depth);
    let value = match &node.value {
        Value::Document => NodeValue::Document,
        Value::Doctype(name, public_id, system_id) => NodeValue::Doctype {
            name: name.clone(),
            public_id: public_id.clone(),
            system_id: system_id.clone(),
        },
        Value::Element(namespace, local) => NodeValue::Element {
            namespace: namespace.clone(),
            local: local.clone(),
            attributes: node
                .attributes
                .borrow()
                .iter()
                .map(|attribute| {
                    (
                        attribute.name.ns.to_string(),
                        attribute.name.local.to_string(),
                        attribute.value.to_string(),
                    )
                })
                .collect(),
        },
        Value::Text => NodeValue::Text {
            text: node.text.borrow().clone(),
        },
        Value::Comment(text) => NodeValue::Comment { text: text.clone() },
        Value::ProcessingInstruction(target, text) => NodeValue::ProcessingInstruction {
            target: target.clone(),
            text: text.clone(),
        },
    };
    assert_eq!(value, observed.value);
    if connected {
        let html_anchor = node.name.as_ref().is_some_and(|name| {
            AsRef::<str>::as_ref(&name.ns) == "http://www.w3.org/1999/xhtml"
                && AsRef::<str>::as_ref(&name.local) == "a"
        });
        for attribute in node.attributes.borrow().iter() {
            if AsRef::<str>::as_ref(&attribute.name.ns).is_empty()
                && !attribute.value.is_empty()
                && (AsRef::<str>::as_ref(&attribute.name.local) == "id"
                    || (html_anchor && AsRef::<str>::as_ref(&attribute.name.local) == "name"))
            {
                product.identifiers.push(attribute.value.to_string());
            }
        }
    }
    let children = node.children.borrow();
    assert_eq!(children.len(), observed.children.len());
    for (child, observed) in children.iter().zip(&observed.children) {
        assert!(
            child
                .parent
                .borrow()
                .upgrade()
                .is_some_and(|parent| Rc::ptr_eq(&parent, node))
        );
        check(child, observed, depth + 1, connected, product);
    }
    assert_eq!(node.template.is_some(), observed.template.is_some());
    if let (Some(template), Some(observed)) = (&node.template, &observed.template) {
        check(template, observed, depth + 1, false, product);
    }
}

/// A differential check of the product's limits and charging against a plain
/// sink on the same tree builder. The pinned html5lib corpus is the independent
/// oracle for tree construction.
pub fn assert_same(bytes: &[u8], policy: &ParsePolicy, observed: &DomNode) -> Product {
    let opts = ParseOpts {
        tree_builder: html5ever::tree_builder::TreeBuilderOpts {
            exact_errors: true,
            scripting_enabled: policy.scripting,
            ..Default::default()
        },
        tokenizer: html5ever::tokenizer::TokenizerOpts {
            exact_errors: true,
            discard_bom: false,
            ..Default::default()
        },
    };
    let sink = Sink::new();
    let document = if let Some(Fragment {
        namespace,
        local,
        scripting,
        ..
    }) = &policy.fragment
    {
        parse_fragment(
            sink,
            opts,
            QualName::new(None, namespace.as_str().into(), local.as_str().into()),
            Vec::new(),
            *scripting,
        )
        .from_utf8()
        .one(bytes)
    } else {
        parse_document(sink, opts).from_utf8().one(bytes)
    };
    let mut product = Product {
        maximum_depth: 0,
        identifiers: Vec::new(),
    };
    check(&document, observed, 0, true, &mut product);
    product.identifiers.sort_unstable();
    product.identifiers.dedup();
    product
}
