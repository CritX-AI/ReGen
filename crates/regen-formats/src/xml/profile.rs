// SPDX-License-Identifier: Apache-2.0
//! Whole-document spelling. `ReqIF` uses its fragment writer instead.
use super::{Document, Grammar, Token, Tokenizer, Writer};
use regen_core::{Cancellation, Error, Result, contracts::Limits};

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
    if from == Grammar::Xml {
        return streamed(bytes, to, limits, cancel);
    }
    let document = Document::with_grammar(bytes, limits, cancel, from)?;
    write_document(&document, bytes, from, to, limits, cancel)
}

/// [`canonical`] of an XML document written as it is read, without building its tree: each start tag is
/// resolved as [`Document::read`] resolves it, with the same checks, and written in canonical spelling; an
/// element's `>` or `/>` waits for its first child or its end. The bytes are those of [`canonical`], and a
/// document is refused for the same reason: a refusal of the XHTML root waits for the end of the document,
/// where reading it whole would have found any other refusal first.
fn streamed(
    bytes: &[u8],
    to: Grammar,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    use super::Namespace;
    let mut tokens = Tokenizer::with_grammar(bytes, limits, cancel, Grammar::Xml)?;
    let source = tokens.source();
    let mut document = Document::empty();
    let mut out = super::StreamOut {
        bytes: Vec::new(),
        budget: crate::source::Budget::new(limits, cancel, bytes.len() as u64)?,
    };
    // The bindings in scope as read; the bindings written, innermost last; each open element with its name and
    // where its read and its written bindings start.
    let mut scope: Vec<(&str, Namespace)> = Vec::new();
    let mut written: Vec<(&str, Namespace)> = Vec::new();
    let mut open: Vec<(&str, usize, usize)> = Vec::new();
    // The innermost open element's start tag still waits for `>` or `/>`.
    let mut waiting = false;
    let (mut doctype, mut root, mut deferred) = (None, true, None);
    while let Some(token) = tokens.next()? {
        match token {
            Token::Declaration { span } => {
                doctype = source.get(span).filter(|raw| raw.starts_with("<!DOCTYPE"));
            }
            Token::Start {
                name,
                attributes,
                empty,
                span,
            } => {
                if std::mem::take(&mut waiting) {
                    out.raw(">")?;
                }
                let mark = scope.len();
                let mut element =
                    document.resolve_tag(name, attributes, span, &mut scope, &mut out.budget)?;
                if std::mem::take(&mut root) {
                    deferred = root_refusal(&document, &element, to);
                    if deferred.is_none()
                        && let Some(declaration) = doctype
                    {
                        out.raw(declaration)?;
                    }
                }
                let bound = written.len();
                if deferred.is_none() {
                    start_tag(&document, &mut element, &mut written, &mut out)?;
                }
                if empty {
                    if deferred.is_none() {
                        out.raw("/>")?;
                    }
                    scope.truncate(mark);
                    written.truncate(bound);
                } else {
                    out.budget.push(&mut open, (element.name, mark, bound))?;
                    waiting = deferred.is_none();
                }
                out.budget.release(element.tag_storage());
            }
            Token::End { .. } => {
                if let Some((name, mark, bound)) = open.pop() {
                    if std::mem::take(&mut waiting) {
                        out.raw("/>")?;
                    } else if deferred.is_none() {
                        out.raw("</")?;
                        out.raw(name)?;
                        out.raw(">")?;
                    }
                    scope.truncate(mark);
                    written.truncate(bound);
                }
            }
            Token::Text { value, .. } | Token::CData { value, .. } => {
                if deferred.is_some() || value.is_empty() || open.is_empty() {
                    continue;
                }
                if std::mem::take(&mut waiting) {
                    out.raw(">")?;
                }
                super::escaped_segments(&value, false, |s| out.raw(s))?;
            }
            Token::Comment { .. } | Token::Instruction { .. } | Token::Space { .. } => {}
        }
    }
    if let Some(error) = deferred {
        return Err(error);
    }
    Ok(out.bytes)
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

/// Write `element`'s start tag without its `>`: the declarations that change a binding of `written`, then the
/// attributes ordered by namespace name and local name.
fn start_tag<'s>(
    document: &Document<'s>,
    element: &mut super::Element<'s>,
    written: &mut Vec<(&'s str, super::Namespace)>,
    out: &mut super::StreamOut<'_>,
) -> Result<()> {
    out.raw("<")?;
    out.raw(element.name)?;
    element.declarations.sort_unstable();
    for &(prefix, namespace) in &element.declarations {
        let current = written
            .iter()
            .rev()
            .find(|(other, _)| *other == prefix)
            .map_or(0, |(_, namespace)| *namespace);
        if current == namespace {
            continue;
        }
        out.raw(" xmlns")?;
        if !prefix.is_empty() {
            out.raw(":")?;
            out.raw(prefix)?;
        }
        out.raw("=\"")?;
        super::escaped_segments(document.namespace_name(namespace), true, |s| out.raw(s))?;
        out.raw("\"")?;
        out.budget.push(written, (prefix, namespace))?;
    }
    element.attributes.sort_unstable_by_key(|attribute| {
        (
            document.namespace_name(attribute.namespace),
            attribute.local,
        )
    });
    for attribute in &element.attributes {
        out.raw(" ")?;
        out.raw(attribute.name)?;
        out.raw("=\"")?;
        super::escaped_segments(&attribute.value, true, |s| out.raw(s))?;
        out.raw("\"")?;
    }
    Ok(())
}

/// Where the target is XHTML, the refusal of a root that is not `html` in the XHTML namespace.
fn root_refusal(document: &Document<'_>, root: &super::Element<'_>, to: Grammar) -> Option<Error> {
    #[cfg(feature = "xhtml")]
    if to == Grammar::Xhtml
        && !(root.local == "html" && document.namespace_name(root.namespace) == XHTML_NAMESPACE)
    {
        return Some(
            Error::invalid("xhtml_root", "use html in the XHTML namespace as the root")
                .at(root.tag.start + 1),
        );
    }
    let _ = (document, root, to);
    None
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

/// Well-formed seeds and their mutations, the same on every run: the inputs on which a streamed reading is held
/// to the reading of the whole document.
#[cfg(test)]
pub(super) fn mutations() -> Vec<Vec<u8>> {
    let seeds: [&[u8]; 3] = [
        b"\xef\xbb\xbf<?xml version=\"1.0\"?>\n<!DOCTYPE a:r>\n<!-- c --><a:r xmlns:a=\"urn:a\" xmlns=\"urn:d\" a:x=\"&lt;1&#10;\" y='\"'>\n  <e>t&amp;&#x263A;<![CDATA[<c>]]]]><![CDATA[>]]></e><?pi d?><f xml:lang=\"en\" xmlns:b=\"urn:b\" b:y=\"2\" xmlns=\"\"/><g xmlns:a=\"urn:a\"><a:h xmlns:a=\"urn:z\" a:k=\"1\" k=\"2\"></a:h><i><!--x--></i></g>\r\n</a:r>\n",
        include_bytes!("../../../../examples/transformations/inputs/note.xml"),
        b"<html xmlns=\"http://www.w3.org/1999/xhtml\"><body><p title=\"x y\">a<b>t</b>&amp;<br/><i></i></p></body></html>",
    ];
    let mut state = 20_261_209_u64;
    let mut next = |below: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((state >> 33) as usize) % below.max(1)
    };
    let mut inputs = Vec::new();
    for seed in seeds {
        for end in 0..=seed.len() {
            inputs.push(seed.get(..end).unwrap_or_default().to_vec());
        }
        for _ in 0..2000 {
            let mut bytes = seed.to_vec();
            let at = next(bytes.len());
            let pick = b"<>&;\"'=/?![]-:x \n\r\x00#a";
            let byte = pick.get(next(pick.len())).copied().unwrap_or(b'x');
            match next(4) {
                0 => {
                    bytes.remove(at);
                }
                1 => {
                    if let Some(slot) = bytes.get_mut(at) {
                        *slot = byte;
                    }
                }
                2 => bytes.insert(at, byte),
                _ => {
                    let end = (at + next(24)).min(bytes.len());
                    let copy = bytes.get(at..end).unwrap_or_default().to_vec();
                    bytes.splice(at..at, copy);
                }
            }
            inputs.push(bytes);
        }
    }
    inputs
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "xhtml")]
    #[test]
    fn invalid_xhtml_root_precedes_output_admission_but_not_xml_grammar() {
        let limits = Limits {
            output_bytes: 3,
            ..Limits::bounded()
        };
        for bytes in [b"<r/>".as_slice(), b"<r><a:x/></r>"] {
            let code = |result: Result<Vec<u8>>| result.err().map(|error| error.code);
            let expected =
                Document::with_grammar(bytes, &limits, &regen_core::NeverCancel, Grammar::Xml)
                    .and_then(|doc| {
                        write_document(
                            &doc,
                            bytes,
                            Grammar::Xml,
                            Grammar::Xhtml,
                            &limits,
                            &regen_core::NeverCancel,
                        )
                    });
            assert!(expected.is_err());
            assert_eq!(
                code(streamed(
                    bytes,
                    Grammar::Xhtml,
                    &limits,
                    &regen_core::NeverCancel
                )),
                code(expected)
            );
        }
    }

    #[test]
    fn attribute_storage_for_preceding_siblings_is_not_live() -> Result<()> {
        let bytes = format!("<r>{}</r>", "<s a=\"1\"/>".repeat(256));
        let limits = Limits {
            memory_bytes: 16 * 1024,
            ..Limits::bounded()
        };
        Document::validate(
            bytes.as_bytes(),
            &limits,
            &regen_core::NeverCancel,
            Grammar::Xml,
        )?;
        assert_eq!(
            streamed(
                bytes.as_bytes(),
                Grammar::Xml,
                &limits,
                &regen_core::NeverCancel
            )?,
            bytes.as_bytes()
        );
        Ok(())
    }

    #[test]
    fn streamed_output_must_fit_beside_the_input() {
        let input = format!("<r>{}</r>", "operating range ".repeat(384));
        let limits = Limits {
            memory_bytes: input.len() as u64 + 4096,
            ..Limits::bounded()
        };
        for result in [
            streamed(
                input.as_bytes(),
                Grammar::Xml,
                &limits,
                &regen_core::NeverCancel,
            ),
            super::super::tree::to_json(input.as_bytes(), &limits, &regen_core::NeverCancel),
        ] {
            assert_eq!(
                result.as_ref().err().map(|e| e.message.as_str()),
                Some("XML output storage")
            );
        }
    }

    #[test]
    fn writing_while_reading_spells_and_refuses_as_the_whole_document_does() {
        let limits = Limits::bounded();
        let cancel = regen_core::NeverCancel;
        let mut targets = vec![Grammar::Xml];
        #[cfg(feature = "xhtml")]
        targets.push(Grammar::Xhtml);
        let (mut written, mut refused) = (0, 0);
        for input in mutations() {
            for to in &targets {
                let whole = Document::with_grammar(&input, &limits, &cancel, Grammar::Xml)
                    .and_then(|document| {
                        write_document(&document, &input, Grammar::Xml, *to, &limits, &cancel)
                    });
                let streamed = streamed(&input, *to, &limits, &cancel);
                let key =
                    |result: Result<Vec<u8>>| result.map_err(|e| (e.code, e.message, e.offset));
                let (whole, streamed) = (key(whole), key(streamed));
                assert_eq!(
                    streamed,
                    whole,
                    "{to:?} {:?}",
                    String::from_utf8_lossy(&input)
                );
                if whole.is_ok() {
                    written += 1;
                } else {
                    refused += 1;
                }
            }
        }
        assert!(
            written > 300 && refused > 3000,
            "written {written}, refused {refused}"
        );
    }
}
