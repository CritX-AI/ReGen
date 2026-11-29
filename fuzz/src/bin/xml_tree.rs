// SPDX-License-Identifier: Apache-2.0
#![no_main]
use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::json::{self, Node};
use regen_formats::xml::{Document, Grammar, tree};

fn field<'a>(node: &'a Node<'_>, key: &str) -> &'a str {
    node.field(key).unwrap().string().unwrap()
}

fn children<'a>(before: &'a Node<'_>, after: &Node<'_>, bindings: &mut Vec<(&'a str, &'a str)>) {
    let mut observed = after.field("children").unwrap().array().unwrap().iter();
    let mut text = String::new();
    for child in before.field("children").unwrap().array().unwrap() {
        if let Ok(chunk) = child.string() {
            text.push_str(chunk);
            continue;
        }
        if child.get("comment").is_some() || child.get("instruction").is_some() {
            continue;
        }
        if !text.is_empty() {
            assert_eq!(observed.next().unwrap().string().unwrap(), text);
            text.clear();
        }
        let target = observed.next().unwrap();
        if let Some(doctype) = child.get("doctype") {
            assert_eq!(doctype.string().unwrap(), field(target, "doctype"));
            continue;
        }
        assert_eq!(field(child, "name"), field(target, "name"));
        assert_eq!(field(child, "namespace"), field(target, "namespace"));
        let mark = bindings.len();
        let mut expected = Vec::new();
        for a in child.field("attributes").unwrap().array().unwrap() {
            let (name, uri, value) = (field(a, "name"), field(a, "namespace"), field(a, "value"));
            if uri == regen_formats::xml::XMLNS_NAMESPACE {
                let prefix = name.strip_prefix("xmlns:").unwrap_or("");
                if bindings
                    .iter()
                    .rev()
                    .find(|(p, _)| *p == prefix)
                    .map_or("", |(_, uri)| *uri)
                    != value
                {
                    bindings.push((prefix, value));
                    expected.push(((false, "", prefix), (name, uri, value)));
                }
            } else {
                let local = name.rsplit(':').next().unwrap();
                expected.push(((true, uri, local), (name, uri, value)));
            }
        }
        expected.sort_unstable_by_key(|a| a.0);
        assert!(
            expected.iter().map(|a| a.1).eq(target
                .field("attributes")
                .unwrap()
                .array()
                .unwrap()
                .iter()
                .map(|a| (field(a, "name"), field(a, "namespace"), field(a, "value"))))
        );
        children(child, target, bindings);
        bindings.truncate(mark);
    }
    if !text.is_empty() {
        assert_eq!(observed.next().unwrap().string().unwrap(), text);
    }
    assert!(observed.next().is_none());
}
regen_fuzz::target!(|input: &[u8]| {
    let limits = Limits::bounded();
    if let Ok(xml) = tree::from_json(input, &limits, &NeverCancel) {
        Document::with_grammar(&xml, &limits, &NeverCancel, Grammar::Xml).unwrap();
        let normal = tree::to_json(&xml, &limits, &NeverCancel).unwrap();
        let source = json::Document::parse(input, &limits).unwrap();
        let target = json::Document::parse(&normal, &limits).unwrap();
        children(
            source.root(),
            target.root(),
            &mut vec![("xml", regen_formats::xml::XML_NAMESPACE)],
        );
        assert_eq!(
            tree::from_json(&normal, &limits, &NeverCancel).unwrap(),
            xml
        );
    }
});
