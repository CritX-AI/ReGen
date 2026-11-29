// SPDX-License-Identifier: Apache-2.0
//! XML exchange tree: child order and attribute order are explicit arrays. A qualified name and
//! its namespace URI identify an expanded name without discarding the prefix used to write it.
use super::{
    Document, Grammar, Token, Tokenizer, Writer, XMLNS_NAMESPACE, doctype, first_illegal,
    is_ncname, profile, qualified,
};
use crate::{
    json::{self, Kind, Node},
    source::{Budget, append, check_cancel},
};
use regen_core::{Cancellation, Error, Result, contracts::Limits};

struct JsonOut {
    bytes: Vec<u8>,
    max: u64,
}
impl JsonOut {
    fn raw(&mut self, s: &str) -> Result<()> {
        append(&mut self.bytes, s.as_bytes(), self.max)
    }
    fn string(&mut self, s: &str) -> Result<()> {
        json::write_string(&mut self.bytes, s, self.max)
    }
    fn name(&mut self, name: &str, namespace: &str) -> Result<()> {
        self.raw("{\"name\":")?;
        self.string(name)?;
        self.raw(",\"namespace\":")?;
        self.string(namespace)
    }
}

/// Write an XML document as the ordered JSON exchange tree.
///
/// # Errors
/// Returns a grammar, cancellation or limit error, including the JSON target's depth limit.
pub fn to_json(bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<Vec<u8>> {
    to_json_in(bytes, limits, cancel, &crate::Context::default())
}
pub(crate) fn to_json_in(
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
    context: &crate::Context<'_>,
) -> Result<Vec<u8>> {
    let doc = Document::read(
        bytes,
        limits,
        cancel,
        Grammar::Xml,
        context.excluded.is_some(),
    )?;
    let mut tokens = Tokenizer::with_grammar(bytes, limits, cancel, Grammar::Xml)?;
    let source = tokens.source();
    let mut out = JsonOut {
        bytes: Vec::new(),
        max: limits.output_bytes,
    };
    out.raw("{\"children\":[")?;
    let mut comma = false;
    let mut element = 0;
    while let Some(token) = tokens.next()? {
        let raw = profile::captured(source, token.span())?;
        match token {
            Token::Space { .. } => continue,
            Token::Declaration { .. } if !raw.starts_with("<!DOCTYPE") => continue,
            Token::End { .. } => {
                out.raw("]}")?;
                comma = true;
                continue;
            }
            _ => (),
        }
        if comma {
            out.raw(",")?;
        }
        comma = true;
        match token {
            Token::Start {
                name,
                attributes,
                empty,
                ..
            } => {
                let el = doc.element(element);
                element += 1;
                out.name(name, doc.namespace_name(el.namespace))?;
                out.raw(",\"attributes\":[")?;
                for (i, attr) in attributes.iter().enumerate() {
                    if i != 0 {
                        out.raw(",")?;
                    }
                    let namespace = el
                        .attributes
                        .iter()
                        .find(|a| a.name == attr.name)
                        .map_or(XMLNS_NAMESPACE, |a| doc.namespace_name(a.namespace));
                    out.name(attr.name, namespace)?;
                    out.raw(",\"value\":")?;
                    out.string(&attr.value)?;
                    out.raw("}")?;
                }
                out.raw("],\"children\":[")?;
                if empty {
                    out.raw("]}")?;
                } else {
                    comma = false;
                }
            }
            Token::Text { value, .. } | Token::CData { value, .. } => out.string(&value)?,
            Token::Comment { .. } => {
                out.raw("{\"comment\":")?;
                out.string(&super::line_ends(profile::captured(
                    source,
                    token.span().start + 4..token.span().end - 3,
                )?))?;
                out.raw("}")?;
            }
            Token::Instruction { target, .. } => {
                out.raw("{\"target\":")?;
                out.string(target)?;
                out.raw(",\"instruction\":")?;
                let data = raw
                    .get(2 + target.len()..)
                    .and_then(|s| s.strip_suffix("?>"))
                    .ok_or_else(|| {
                        super::syntax("invalid instruction delimiters", token.span().start)
                    })?;
                out.string(&super::line_ends(
                    data.trim_start_matches([' ', '\t', '\n', '\r']),
                ))?;
                out.raw("}")?;
            }
            Token::Declaration { .. } => {
                out.raw("{\"doctype\":")?;
                out.string(raw)?;
                out.raw("}")?;
            }
            Token::Space { .. } | Token::End { .. } => (),
        }
    }
    out.raw("]}")?;
    // The checked target must fit its own parser's limits too (each element adds an array and an object).
    let target = json::Document::parse_with_cancel(&out.bytes, limits, cancel)?;
    correspond(&doc, target.root(), context, false)?;
    Ok(out.bytes)
}

fn bad(node: &Node<'_>, why: &str) -> Error {
    Error::invalid("xml_tree", why).at(node.span.start)
}
fn closed(node: &Node<'_>, fields: &[&str]) -> Result<()> {
    for member in node.object().map_err(|e| bad(node, &e.message))? {
        if !fields.contains(&member.key.as_ref()) {
            return Err(
                Error::invalid("xml_tree", "unexpected XML tree member").at(member.key_span.start)
            );
        }
        match member.key.as_ref() {
            "children" | "attributes" => {
                array(&member.value)?;
            }
            "name" => {
                name(&member.value)?;
            }
            _ => {
                member
                    .value
                    .string()
                    .map_err(|e| bad(&member.value, &e.message))?;
            }
        }
    }
    if fields.iter().all(|k| node.get(k).is_some()) {
        Ok(())
    } else {
        Err(bad(node, "missing XML tree member"))
    }
}
fn string<'a>(node: &'a Node<'_>) -> Result<&'a str> {
    node.string()
        .map_err(|e| bad(node, &e.message))
        .and_then(|s| {
            if first_illegal(s).is_some() {
                Err(bad(node, "string contains a non-XML character"))
            } else {
                Ok(s)
            }
        })
}
fn array<'a, 's>(node: &'a Node<'s>) -> Result<&'a [Node<'s>]> {
    node.array().map_err(|e| bad(node, &e.message))
}
fn name<'a>(node: &'a Node<'_>) -> Result<&'a str> {
    let s = string(node)?;
    if s.len() > super::MAX_NAME_BYTES || qualified(s, 0).is_err() {
        Err(bad(node, "expected a bounded qualified name"))
    } else {
        Ok(s)
    }
}

struct Build<'a> {
    out: Writer,
    origins: Vec<(usize, usize)>,
    names: Vec<&'a Node<'a>>,
    budget: Budget<'a>,
    root: bool,
    doctype: bool,
}
impl<'a> Build<'a> {
    fn mark(&mut self, node: &Node<'_>) -> Result<()> {
        self.budget
            .push(&mut self.origins, (self.out.len(), node.span.start))
    }
    fn child(&mut self, n: &'a Node<'a>, outer: bool, depth: u64) -> Result<()> {
        check_cancel(self.budget.cancel)?;
        self.mark(n)?;
        if matches!(n.kind, Kind::String(_)) {
            if outer {
                return Err(bad(n, "text belongs inside the root element"));
            }
            return self.out.text(string(n)?);
        }
        if n.get("name").is_some() {
            if depth > self.budget.limits.depth.min(super::MAX_DEPTH) {
                return Err(Error::limit("XML tree depth").at(n.span.start));
            }
            if outer && std::mem::replace(&mut self.root, true) {
                return Err(bad(n, "expected one root element"));
            }
            closed(n, &["name", "namespace", "attributes", "children"])?;
            let tag = name(n.field("name")?)?;
            string(n.field("namespace")?)?;
            self.budget.push(&mut self.names, n)?;
            self.mark(n.field("name")?)?;
            self.out.raw("<")?;
            self.out.raw(tag)?;
            for (ordinal, a) in array(n.field("attributes")?)?.iter().enumerate() {
                if ordinal >= super::MAX_ATTRIBUTES {
                    return Err(Error::limit("XML attributes of one element").at(a.span.start));
                }
                closed(a, &["name", "namespace", "value"])?;
                self.mark(a.field("name")?)?;
                string(a.field("namespace")?)?;
                self.out
                    .attribute(name(a.field("name")?)?, string(a.field("value")?)?)?;
            }
            self.out.raw(">")?;
            for child in array(n.field("children")?)? {
                self.child(child, false, depth + 1)?;
            }
            self.out.raw("</")?;
            self.out.raw(tag)?;
            return self.out.raw(">");
        }
        if let Some(c) = n.get("comment") {
            closed(n, &["comment"])?;
            let text = string(c)?;
            if text.contains("--") || text.ends_with('-') {
                return Err(bad(c, "invalid XML comment text"));
            }
            self.out.raw("<!--")?;
            self.out.raw(text)?;
            return self.out.raw("-->");
        }
        if let Some(t) = n.get("target") {
            closed(n, &["target", "instruction"])?;
            let target = string(t)?;
            if !is_ncname(target)
                || target.len() > super::MAX_NAME_BYTES
                || target.eq_ignore_ascii_case("xml")
            {
                return Err(bad(t, "invalid processing instruction target"));
            }
            let data = n.field("instruction")?;
            let data_text = string(data)?;
            if data_text.contains("?>") {
                return Err(bad(data, "invalid processing instruction text"));
            }
            self.out.raw("<?")?;
            self.out.raw(target)?;
            self.out.raw(" ")?;
            self.out.raw(data_text)?;
            return self.out.raw("?>");
        }
        if let Some(d) = n.get("doctype") {
            closed(n, &["doctype"])?;
            let raw = string(d)?;
            if !outer
                || self.root
                || self.doctype
                || !raw.starts_with("<!DOCTYPE")
                || doctype::end(raw, 0).ok() != Some(raw.len())
            {
                return Err(bad(
                    d,
                    "expected one inert document type declaration before the root",
                ));
            }
            self.doctype = true;
            return self.out.raw(raw);
        }
        Err(Error::invalid(
            "xml_tree",
            "expected an element, comment, processing instruction or document type",
        )
        .at(n
            .object()
            .ok()
            .and_then(|m| m.first())
            .map_or(n.span.start, |m| m.key_span.start)))
    }
}

/// Write `ReGen`'s XML normal form from an ordered JSON exchange tree.
///
/// # Errors
/// Refuses malformed JSON or XML tree data, cancellation or a resource limit.
pub fn from_json(bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<Vec<u8>> {
    from_json_in(bytes, limits, cancel, &crate::Context::default())
}
pub(crate) fn from_json_in(
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
    context: &crate::Context<'_>,
) -> Result<Vec<u8>> {
    let source = json::Document::parse_with_cancel(bytes, limits, cancel)?;
    let root = source.root();
    closed(root, &["children"])?;
    let mut build = Build {
        out: Writer::new(limits.output_bytes),
        origins: Vec::new(),
        names: Vec::new(),
        budget: Budget::new(limits, cancel, source.storage_bytes())?,
        root: false,
        doctype: false,
    };
    for n in array(root.field("children")?)? {
        build.child(n, true, 1)?;
    }
    if !build.root {
        return Err(bad(root, "expected one root element"));
    }
    let xml = build.out.finish();
    let doc = Document::read(
        &xml,
        limits,
        cancel,
        Grammar::Xml,
        context.excluded.is_some(),
    )
    .map_err(|e| {
        if e.disposition != regen_core::contracts::Disposition::InvalidInput {
            return e;
        }
        let i = build
            .origins
            .partition_point(|(pos, _)| *pos as u64 <= e.offset.unwrap_or(0));
        Error::invalid("xml_tree", e.message).at(i
            .checked_sub(1)
            .and_then(|i| build.origins.get(i))
            .map_or(root.span.start, |(_, pos)| *pos))
    })?;
    for (i, n) in build.names.iter().enumerate() {
        let el = doc.element(i);
        let ns = n.field("namespace")?;
        if ns.string()? != doc.namespace_name(el.namespace) {
            return Err(bad(
                ns,
                "namespace does not match the element's prefix binding",
            ));
        }
        for a in array(n.field("attributes")?)? {
            let qname = a.field("name")?.string()?;
            let expected = el
                .attributes
                .iter()
                .find(|attr| attr.name == qname)
                .map_or(XMLNS_NAMESPACE, |attr| doc.namespace_name(attr.namespace));
            let ns = a.field("namespace")?;
            if ns.string()? != expected {
                return Err(bad(
                    ns,
                    "namespace does not match the attribute's prefix binding",
                ));
            }
        }
    }
    correspond(&doc, root, context, true)?;
    profile::canonical(&doc, limits)
}

// Bind a source value only where one exchange-tree member represents it. In particular,
// several strings split by a comment do not each stand for the whole merged XML text.
fn correspond(
    doc: &Document<'_>,
    root: &Node<'_>,
    ctx: &crate::Context<'_>,
    reverse: bool,
) -> Result<()> {
    if ctx.excluded.is_none() {
        return Ok(());
    }
    let children = root.field("children")?.array()?;
    if reverse {
        // The document object is a wrapper. Its unpaired arrays, names, object wrappers and
        // normalized child strings take the excluding row of their own kind.
        ctx.exclude_by("", "normalization-loss", 9);
        for (i, child) in children.iter().enumerate() {
            if child.get("doctype").is_some() {
                ctx.moved(&format!("/children/{i}/doctype"), "/$doctype", 7);
            }
        }
    } else {
        misc_pairs(children, "", &mut doc.presentation.misc.iter(), ctx)?;
    }
    if let Some((i, n)) = children
        .iter()
        .enumerate()
        .find(|(_, n)| n.get("name").is_some())
    {
        pairs(
            doc,
            doc.root(),
            n,
            "",
            &format!("/children/{i}"),
            &|x, j, r| {
                if reverse {
                    ctx.moved(j, x, r);
                } else {
                    ctx.moved(x, j, r);
                }
            },
            reverse.then_some(ctx),
        )?;
    }
    Ok(())
}

// Miscellaneous tokens appear in document order in both the tokenizer and this tree walk.
fn misc_pairs(
    children: &[Node<'_>],
    parent: &str,
    misc: &mut std::slice::Iter<'_, super::inventory::Misc<'_>>,
    ctx: &crate::Context<'_>,
) -> Result<()> {
    for (i, child) in children.iter().enumerate() {
        let path = format!("{parent}/children/{i}");
        if let Some(list) = child.get("children") {
            misc_pairs(list.array()?, &path, misc, ctx)?;
        } else {
            for (field, rule) in [
                ("comment", 9),
                ("target", 11),
                ("instruction", 10),
                ("doctype", 12),
            ] {
                if child.get(field).is_some() {
                    let source = misc.next().ok_or_else(|| bad(child, "missing XML token"))?;
                    ctx.moved(
                        &format!("/{}", source.key),
                        &format!("{path}/{field}"),
                        rule,
                    );
                }
            }
        }
    }
    Ok(())
}

fn pairs(
    doc: &Document<'_>,
    i: usize,
    node: &Node<'_>,
    xml: &str,
    json: &str,
    pair: &impl Fn(&str, &str, usize),
    inverse: Option<&crate::Context<'_>>,
) -> Result<()> {
    let el = doc.element(i);
    pair(xml, json, 1);
    pair(&format!("{xml}/$name"), &format!("{json}/name"), 2);
    pair(
        &format!("{xml}/$namespace"),
        &format!("{json}/namespace"),
        3,
    );
    for (ordinal, attr) in node.field("attributes")?.array()?.iter().enumerate() {
        let name = attr.field("name")?.string()?;
        let decl = doc
            .presentation
            .declarations(i)
            .find(|(attr, _)| attr.name == name);
        let x = format!("{xml}/{name}");
        let j = format!("{json}/attributes/{ordinal}");
        if let Some(ctx) = inverse
            && decl.is_some_and(|(_, redundant)| redundant)
        {
            for suffix in ["", "/name", "/namespace", "/value"] {
                ctx.exclude_by(&format!("{j}{suffix}"), "normalization-loss", 13);
            }
            continue;
        }
        let rule = if decl.is_none() {
            4
        } else if inverse.is_some() {
            8
        } else {
            13
        };
        pair(&x, &j, rule);
        pair(&format!("{x}/$name"), &format!("{j}/name"), 2);
        pair(&format!("{x}/$namespace"), &format!("{j}/namespace"), 3);
        pair(&format!("{x}/$value"), &format!("{j}/value"), 6);
    }
    let list = node.field("children")?.array()?;
    let mut next = 0;
    for (ordinal, child) in el.children.iter().enumerate() {
        let path = format!("{xml}/{ordinal}");
        let mut iter = list.iter().enumerate().skip(next);
        match child {
            super::Child::Element(index) => {
                if let Some((j, n)) = iter.find(|(_, n)| n.get("name").is_some()) {
                    pairs(
                        doc,
                        *index,
                        n,
                        &path,
                        &format!("{json}/children/{j}"),
                        pair,
                        inverse,
                    )?;
                    next = j + 1;
                }
            }
            super::Child::Text(index) => {
                let mut only = None;
                let mut count = 0;
                for (j, n) in iter.take_while(|(_, n)| n.get("name").is_none()) {
                    if let Ok(value) = n.string()
                        && !value.is_empty()
                    {
                        count += 1;
                        only = Some((j, value));
                    }
                    next = j + 1;
                }
                if let Some((j, value)) = only
                    && count == 1
                    && value == doc.text(*index).value
                {
                    pair(&path, &format!("{json}/children/{j}"), 5);
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{from_json, to_json};
    use regen_core::{NeverCancel, Result, contracts::Limits};
    #[test]
    fn namespace_shadowing_survives_the_exchange() -> Result<()> {
        let limits = Limits::bounded();
        let src = br#"<x xmlns="urn:a"><x xmlns="urn:b"/><x xmlns=""/></x>"#;
        let tree = to_json(src, &limits, &NeverCancel)?;
        assert_eq!(from_json(&tree, &limits, &NeverCancel)?, src);
        Ok(())
    }
}
