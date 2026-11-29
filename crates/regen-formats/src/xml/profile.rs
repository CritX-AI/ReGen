// SPDX-License-Identifier: Apache-2.0
//! Whole-document spelling. `ReqIF` uses its fragment writer instead.
use super::{Document, Grammar, Token, Tokenizer, Writer};
#[cfg(feature = "xhtml")]
use regen_core::Error;
use regen_core::{Cancellation, Result, contracts::Limits};

pub const XHTML_NAMESPACE: &str = "http://www.w3.org/1999/xhtml";

pub(super) fn canonical(document: &Document<'_>, limits: &Limits) -> Result<Vec<u8>> {
    let mut out = Writer::new(limits.output_bytes);
    if let Some(declaration) = document.doctype {
        out.raw(declaration)?;
    }
    document.canonical(document.root(), &[], &mut out)?;
    Ok(out.finish())
}

pub(crate) fn equal(
    left: &[u8],
    right: &[u8],
    grammar: Grammar,
    spelling_significant: bool,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<bool> {
    let read = |bytes: &[u8]| {
        canonical(
            &Document::with_grammar(bytes, limits, cancel, grammar)?,
            limits,
        )
    };
    if spelling_significant && left != right {
        Document::with_grammar(left, limits, cancel, grammar)?;
        Document::with_grammar(right, limits, cancel, grammar)?;
        return Ok(false);
    }
    Ok(read(left)? == read(right)?)
}

fn exclude_redundant(doc: &Document<'_>, i: usize, path: &str, context: &crate::Context<'_>) {
    for (attr, redundant) in doc.presentation.declarations(i) {
        if redundant {
            context.exclude_by(&format!("{path}/{}", attr.name), "normalization-loss", 14);
        }
    }
    for (n, child) in doc.element(i).children.iter().enumerate() {
        if let super::Child::Element(i) = child {
            exclude_redundant(doc, *i, &format!("{path}/{n}"), context);
        }
    }
}

/// Read the original bytes under `from`. An XML-to-XHTML conversion checks the root without
/// admitting XHTML entities in the source; the reverse emits numeric references for their occurrences.
///
/// # Errors
/// Returns a grammar, cancellation or limit error, or `xhtml_root` for a non-XHTML root.
pub fn serialize(
    bytes: &[u8],
    from: Grammar,
    to: Grammar,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let document = Document::with_grammar(bytes, limits, cancel, from)?;
    write_document(&document, bytes, from, to, limits, cancel)
}

pub(crate) fn serialize_in(
    bytes: &[u8],
    from: Grammar,
    to: Grammar,
    limits: &Limits,
    cancel: &dyn Cancellation,
    context: &crate::Context<'_>,
) -> Result<Vec<u8>> {
    if context.excluded.is_none() {
        return serialize(bytes, from, to, limits, cancel);
    }
    let document = Document::read(bytes, limits, cancel, from, true)?;
    let output = write_document(&document, bytes, from, to, limits, cancel)?;
    for misc in &document.presentation.misc {
        if misc.kind != "doctype" {
            context.exclude(&format!("/{}", misc.key), "normalization-loss");
        }
    }
    exclude_redundant(&document, document.root(), "", context);
    Ok(output)
}

fn write_document(
    document: &Document<'_>,
    bytes: &[u8],
    from: Grammar,
    to: Grammar,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    #[cfg(feature = "xhtml")]
    if to == Grammar::Xhtml {
        check_root(document)?;
    }
    if from == Grammar::Xml {
        return canonical(document, limits);
    }
    let mut tokens = Tokenizer::with_grammar(bytes, limits, cancel, from)?;
    let source = tokens.source();
    let mut out = Writer::new(limits.output_bytes);
    let mut elements = 0;
    let slice = |span| captured(source, span);
    let mut ends = Vec::new();
    while let Some(token) = tokens.next()? {
        match token {
            Token::Declaration { span } => {
                let raw = slice(span)?;
                if raw.starts_with("<!DOCTYPE") {
                    out.raw(raw)?;
                }
            }
            Token::Start {
                name,
                attributes,
                empty,
                ..
            } => {
                let el = document.element(elements);
                elements += 1;
                out.raw("<")?;
                out.raw(name)?;
                let mut decls = el.declarations.clone();
                decls.sort_unstable();
                let inherited = el.parent.map_or_else(Vec::new, |i| document.in_scope(i));
                for (prefix, ns) in decls {
                    if ns
                        == inherited
                            .iter()
                            .find(|(p, _)| *p == prefix)
                            .map_or(0, |(_, n)| *n)
                    {
                        continue;
                    }
                    let name = if prefix.is_empty() {
                        "xmlns".into()
                    } else {
                        format!("xmlns:{prefix}")
                    };
                    let attr = attributes.iter().find(|a| a.name == name).ok_or_else(|| {
                        super::syntax("missing namespace declaration", el.tag.start)
                    })?;
                    attribute(
                        &mut out,
                        &name,
                        &attr.value,
                        slice(attr.span.clone())?,
                        from,
                        to,
                    )?;
                }
                let mut attrs: Vec<_> = el.attributes.iter().collect();
                attrs.sort_unstable_by_key(|a| (document.namespace_name(a.namespace), a.local));
                for a in attrs {
                    attribute(&mut out, a.name, &a.value, slice(a.span.clone())?, from, to)?;
                }
                let has_content = !el.children.is_empty();
                out.raw(if has_content { ">" } else { "/>" })?;
                if !empty {
                    ends.push(has_content);
                }
            }
            Token::End { name, .. } => {
                if ends.pop() == Some(true) {
                    out.raw("</")?;
                    out.raw(name)?;
                    out.raw(">")?;
                }
            }
            Token::Text { value, span } => spell(&mut out, &value, slice(span)?, false, from, to)?,
            Token::CData { value, .. } => out.text(&value)?,
            Token::Comment { .. } | Token::Instruction { .. } | Token::Space { .. } => (),
        }
    }
    Ok(out.finish())
}

#[cfg(feature = "xhtml")]
pub(super) fn check_root(document: &Document<'_>) -> Result<()> {
    let el = document.element(document.root());
    if el.local == "html" && document.namespace_name(el.namespace) == XHTML_NAMESPACE {
        Ok(())
    } else {
        Err(
            Error::invalid("xhtml_root", "use html in the XHTML namespace as the root")
                .at(el.tag.start + 1),
        )
    }
}

fn attribute(
    out: &mut Writer,
    name: &str,
    value: &str,
    raw: &str,
    from: Grammar,
    to: Grammar,
) -> Result<()> {
    out.raw(" ")?;
    out.raw(name)?;
    out.raw("=\"")?;
    spell(out, value, raw, true, from, to)?;
    out.raw("\"")
}

/// Named XHTML references with their original byte ranges in validated text or attribute data.
#[cfg(feature = "xhtml")]
pub(super) fn named(raw: &str) -> impl Iterator<Item = (std::ops::Range<usize>, char)> {
    raw.match_indices('&').filter_map(|(at, _)| {
        let (name, _) = raw.get(at + 1..)?.split_once(';')?;
        Some((at..at + name.len() + 2, super::entities::lookup(name)?))
    })
}

fn spell(
    out: &mut Writer,
    value: &str,
    raw: &str,
    attr: bool,
    from: Grammar,
    to: Grammar,
) -> Result<()> {
    let _ = (raw, from, to);
    #[cfg(feature = "xhtml")]
    if from == Grammar::Xhtml {
        let mut refs = named(raw).peekable();
        if refs.peek().is_none() {
            return out.escaped(value, attr);
        }
        let mut pending = raw;
        for (span, c) in refs {
            let before = raw.len() - pending.len();
            let plain = super::decode(captured(raw, before..span.start)?, before, attr, from)?;
            out.escaped(&plain, attr)?;
            if to == Grammar::Xhtml {
                out.raw(captured(raw, span.clone())?)?;
            } else {
                out.raw(&format!("&#x{:X};", u32::from(c)))?;
            }
            pending = captured(raw, span.end..raw.len())?;
        }
        return out.escaped(
            &super::decode(pending, raw.len() - pending.len(), attr, from)?,
            attr,
        );
    }
    out.escaped(value, attr)
}

pub(super) fn captured(source: &str, span: std::ops::Range<usize>) -> Result<&str> {
    let at = span.start;
    source
        .get(span)
        .ok_or_else(|| super::syntax("XML span outside its captured source", at))
}
