// SPDX-License-Identifier: Apache-2.0
use super::{Child, Document, Grammar, Token, Tokenizer};
use crate::{
    semantic::{Binder, Native, Step},
    source::Inventory,
};
use regen_core::{
    Cancellation, Result,
    contracts::{Limits, UnitRef, Universe},
};
use std::ops::Range;

pub const KINDS: &[(&str, &str)] = &[
    ("document", "document"),
    ("xml/element", "map"),
    ("xml/name", "string"),
    ("xml/namespace", "string"),
    ("xml/attribute", "map"),
    ("xml/attribute-value", "string"),
    ("xml/text", "string"),
    ("xml/comment", "string"),
    ("xml/instruction", "string"),
    ("xml/instruction-target", "string"),
    ("xml/doctype", "string"),
    ("xml/namespace-declaration", "map"),
];

#[derive(Debug, Default)]
pub(super) struct Presentation<'a> {
    pub(super) misc: Vec<Misc<'a>>,
    declarations: Vec<(usize, super::RawAttribute<'a>, bool)>,
}

#[derive(Debug)]
pub(super) struct Misc<'a> {
    pub(super) kind: &'static str,
    pub(super) key: String,
    value: std::borrow::Cow<'a, str>,
    pub(super) span: Range<usize>,
}

impl<'a> Document<'a> {
    pub(super) fn observe(
        &mut self,
        token: &Token<'a>,
        source: &'a str,
        scope: &[(&str, super::Namespace)],
        budget: &mut crate::source::Budget<'_>,
    ) -> Result<()> {
        let mut save = |kind, text: &'a str, span| {
            let key = if kind == "doctype" {
                "$doctype".to_owned()
            } else {
                format!("${kind}{}", self.presentation.misc.len())
            };
            let value = if kind == "doctype" {
                text.into()
            } else {
                super::line_ends(text)
            };
            budget.charge(
                key.len()
                    + if matches!(value, std::borrow::Cow::Owned(_)) {
                        value.len()
                    } else {
                        0
                    },
            )?;
            budget.push(
                &mut self.presentation.misc,
                Misc {
                    kind,
                    key,
                    value,
                    span,
                },
            )
        };
        match token {
            Token::Declaration { span }
                if source
                    .get(span.clone())
                    .is_some_and(|s| s.starts_with("<!DOCTYPE")) =>
            {
                save(
                    "doctype",
                    super::profile::captured(source, span.clone())?,
                    span.clone(),
                )?;
            }
            Token::Comment { span } => {
                save(
                    "comment",
                    super::profile::captured(source, span.start + 4..span.end - 3)?,
                    span.clone(),
                )?;
            }
            Token::Instruction { target, span } => {
                let end = span.start + 2 + target.len();
                save("instruction-target", target, span.start + 2..end)?;
                let data = super::profile::captured(source, end..span.end - 2)?
                    .trim_start_matches([' ', '\t', '\r', '\n']);
                save("instruction", data, span.end - 2 - data.len()..span.end - 2)?;
            }
            Token::Start { attributes, .. } => {
                for attr in attributes {
                    let prefix = match attr.name {
                        "xmlns" => "",
                        other => match other.strip_prefix("xmlns:") {
                            Some(prefix) => prefix,
                            None => continue,
                        },
                    };
                    let inherited = scope
                        .iter()
                        .rev()
                        .find(|(p, _)| *p == prefix)
                        .and_then(|(_, ns)| ns.checked_sub(1))
                        .and_then(|n| self.names.get(n as usize))
                        .map_or("", String::as_str);
                    let redundant = prefix == "xml" || attr.value == inherited;
                    if matches!(attr.value, std::borrow::Cow::Owned(_)) {
                        budget.charge(attr.value.len())?;
                    }
                    budget.push(
                        &mut self.presentation.declarations,
                        (self.elements.len(), attr.clone(), redundant),
                    )?;
                }
            }
            _ => (),
        }
        Ok(())
    }
}

impl<'a> Presentation<'a> {
    pub(super) fn declarations(
        &self,
        element: usize,
    ) -> impl Iterator<Item = (&super::RawAttribute<'a>, bool)> {
        self.declarations
            .iter()
            .skip(self.declarations.partition_point(|(i, ..)| *i < element))
            .take_while(move |(i, ..)| *i == element)
            .map(|(_, attr, redundant)| (attr, *redundant))
    }
}

pub(crate) fn syntax<F: FnMut(&UnitRef<'_>) -> Result<()>>(
    bytes: &[u8],
    grammar: Grammar,
    limits: &Limits,
    cancel: &dyn Cancellation,
    inv: &mut Inventory<'_, F>,
) -> Result<()> {
    let mut tokens = Tokenizer::with_grammar(bytes, limits, cancel, grammar)?;
    if bytes.starts_with(b"\xef\xbb\xbf") {
        inv.emit(Universe::Syntax, Some(0..3), &["xml", "bom"])?;
    }
    while let Some(token) = tokens.next()? {
        let span = token.span();
        #[cfg(feature = "xhtml")]
        if grammar == Grammar::Xhtml {
            let mut record = |value: &Range<usize>| -> Result<()> {
                for (reference, _) in
                    super::profile::named(super::profile::captured(tokens.source(), value.clone())?)
                {
                    inv.emit(
                        Universe::Syntax,
                        Some(value.start + reference.start..value.start + reference.end),
                        &["xhtml", "named-entity"],
                    )?;
                }
                Ok(())
            };
            match &token {
                Token::Start { attributes, .. } => {
                    for a in attributes {
                        record(&a.span)?;
                    }
                }
                Token::Text { span, .. } => record(span)?,
                _ => (),
            }
        }
        let kind = match token {
            Token::Declaration { .. }
                if bytes
                    .get(span.clone())
                    .is_some_and(|b| b.starts_with(b"<!DOCTYPE")) =>
            {
                "doctype"
            }
            Token::Declaration { .. } => "declaration",
            Token::Start { attributes, .. } => {
                for attr in attributes {
                    inv.emit(
                        Universe::Syntax,
                        Some(attr.at..attr.span.end + 1),
                        &["xml", "attribute-specification"],
                    )?;
                }
                "start-tag"
            }
            Token::End { .. } => "end-tag",
            Token::Space { .. } => "space",
            Token::Comment { .. } => "comment",
            Token::Instruction { .. } => "instruction",
            Token::CData { .. } => "cdata",
            Token::Text { .. } => "character-data",
        };
        inv.emit(Universe::Syntax, Some(span), &["xml", kind])?;
    }
    Ok(())
}

// Only CDATA markup can occur inside a contiguous run of character data. A comment or PI
// between its parts has its own syntax unit, not a span belonging to this merged value.
fn text_span(bytes: &[u8], span: Range<usize>) -> Option<Range<usize>> {
    let mut run = bytes.get(span.clone())?;
    while let Some(at) = run.iter().position(|&b| b == b'<') {
        let data = run.get(at..)?.strip_prefix(b"<![CDATA[")?;
        run = data.get(data.windows(3).position(|w| w == b"]]>")? + 3..)?;
    }
    Some(span)
}

struct Visitor<'a, 'b, 'd, B, F: FnMut(&UnitRef<'_>) -> Result<()>> {
    bytes: &'a [u8],
    doc: &'d Document<'d>,
    inventory: &'a mut Inventory<'b, F>,
    bindings: &'a mut B,
}
impl<'d, B: Binder<'d>, F: FnMut(&UnitRef<'_>) -> Result<()>> Visitor<'_, '_, 'd, B, F> {
    fn unit(
        &mut self,
        kind: &str,
        span: Option<Range<usize>>,
        native: Native<'d>,
        parent: Option<usize>,
        step: Step<'d>,
    ) -> Result<usize> {
        let mut here = 0;
        self.inventory
            .emit_bound(Universe::TypedValues, span, &["xml", kind], |unit| {
                here = self.bindings.bind(unit, native, parent, step)?;
                Ok(())
            })?;
        Ok(here)
    }
    fn attribute_values(
        &mut self,
        parent: Option<usize>,
        name: &'d str,
        namespace: &'d str,
        value: &'d str,
        start: usize,
        span: Range<usize>,
    ) -> Result<()> {
        self.unit(
            "name",
            Some(start..start + name.len()),
            Native::XmlValue(name),
            parent,
            Step::Value("$name"),
        )?;
        self.unit(
            "namespace",
            None,
            Native::XmlValue(namespace),
            parent,
            Step::Value("$namespace"),
        )?;
        self.unit(
            "attribute-value",
            Some(span),
            Native::XmlValue(value),
            parent,
            Step::Value("$value"),
        )?;
        Ok(())
    }
    fn element(&mut self, i: usize, parent: Option<usize>, step: Step<'d>) -> Result<()> {
        let el = self.doc.element(i);
        let parent = Some(self.unit(
            "element",
            Some(el.span.clone()),
            Native::XmlElement,
            parent,
            step,
        )?);
        self.unit(
            "name",
            Some(el.tag.start + 1..el.tag.start + 1 + el.name.len()),
            Native::XmlValue(el.name),
            parent,
            Step::Value("$name"),
        )?;
        self.unit(
            "namespace",
            None,
            Native::XmlValue(self.doc.namespace_name(el.namespace)),
            parent,
            Step::Value("$namespace"),
        )?;
        if i == self.doc.root() {
            for misc in &self.doc.presentation.misc {
                let native = if misc.kind == "doctype" {
                    Native::XmlValue(&misc.value)
                } else {
                    Native::XmlPresentation(Some(&misc.value))
                };
                self.unit(
                    misc.kind,
                    Some(misc.span.clone()),
                    native,
                    parent,
                    Step::Value(&misc.key),
                )?;
            }
        }
        for (attr, redundant) in self.doc.presentation.declarations(i) {
            let declaration = Some(self.unit(
                "namespace-declaration",
                Some(attr.at..attr.span.end + 1),
                if redundant {
                    Native::XmlPresentation(None)
                } else {
                    Native::XmlElement
                },
                parent,
                Step::Value(attr.name),
            )?);
            self.attribute_values(
                declaration,
                attr.name,
                super::XMLNS_NAMESPACE,
                &attr.value,
                attr.at,
                attr.span.clone(),
            )?;
        }
        for attr in &el.attributes {
            // The tokenizer borrows both names from the same start tag.
            let start =
                el.tag.start + 1 + attr.name.as_ptr().addr().abs_diff(el.name.as_ptr().addr());
            let attribute = Some(self.unit(
                "attribute",
                Some(start..attr.span.end + 1),
                Native::XmlElement,
                parent,
                Step::Value(attr.name),
            )?);
            self.attribute_values(
                attribute,
                attr.name,
                self.doc.namespace_name(attr.namespace),
                &attr.value,
                start,
                attr.span.clone(),
            )?;
        }
        for (ordinal, child) in el.children.iter().enumerate() {
            let step = Step::Ordinal(ordinal as u64);
            match child {
                Child::Element(i) => self.element(*i, parent, step)?,
                Child::Text(i) => {
                    let text = self.doc.text(*i);
                    self.unit(
                        "text",
                        text_span(self.bytes, text.span.clone()),
                        Native::XmlValue(&text.value),
                        parent,
                        step,
                    )?;
                }
            }
        }
        Ok(())
    }
}
pub(crate) fn values<'d, B: Binder<'d>, F: FnMut(&UnitRef<'_>) -> Result<()>>(
    doc: &'d Document<'d>,
    bytes: &[u8],
    inventory: &mut Inventory<'_, F>,
    bindings: &mut B,
    parent: Option<usize>,
) -> Result<()> {
    Visitor {
        bytes,
        doc,
        inventory,
        bindings,
    }
    .element(doc.root(), parent, Step::ValueRoot)
}
