// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "xml")]
use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::xml::{Document, Grammar, Token, Tokenizer};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    error::Error,
    fs,
    path::{Path, PathBuf},
};

type TestResult<T> = Result<T, Box<dyn Error>>;
#[derive(Deserialize)]
struct File {
    path: String,
    bytes: usize,
    sha256: String,
}
impl File {
    fn read(&self, root: &Path) -> TestResult<Vec<u8>> {
        let bytes = fs::read(root.join(&self.path))?;
        assert_eq!(
            (bytes.len(), regen_core::sha256(&bytes)),
            (self.bytes, self.sha256.clone()),
            "{}",
            self.path
        );
        Ok(bytes)
    }
}
#[derive(Deserialize)]
struct Cases {
    cases: Vec<Case>,
}
#[derive(Deserialize)]
struct Case {
    id: String,
    input: File,
    collection: String,
    upstream: String,
    expected: String,
    output: Option<File>,
    oracle: Option<String>,
    default_attribute: Option<String>,
}

// XMLTEST canonxml.html, not ReGen's normal form. PI data and expanded empty tags are significant here.
fn escaped(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' => out.push_str("&#9;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            _ => out.push(c),
        }
    }
}
fn observation(input: &[u8]) -> TestResult<String> {
    let mut reader =
        Tokenizer::with_grammar(input, &Limits::bounded(), &NeverCancel, Grammar::Xml)?;
    let mut out = String::new();
    while let Some(token) = reader.next()? {
        match token {
            Token::Start {
                name,
                mut attributes,
                empty,
                ..
            } => {
                out.push('<');
                out.push_str(name);
                attributes.sort_unstable_by_key(|a| a.name);
                for a in attributes {
                    out.push(' ');
                    out.push_str(a.name);
                    out.push_str("=\"");
                    escaped(&mut out, &a.value);
                    out.push('"');
                }
                out.push('>');
                if empty {
                    out.push_str("</");
                    out.push_str(name);
                    out.push('>');
                }
            }
            Token::End { name, .. } => {
                out.push_str("</");
                out.push_str(name);
                out.push('>');
            }
            Token::Text { value, .. } | Token::CData { value, .. } => escaped(&mut out, &value),
            Token::Instruction { target, span } => {
                let body = reader
                    .source()
                    .get(span)
                    .and_then(|s| s.strip_prefix("<?"))
                    .and_then(|s| s.strip_prefix(target))
                    .and_then(|s| s.strip_suffix("?>"))
                    .ok_or("missing instruction")?;
                out.push_str("<?");
                out.push_str(target);
                out.push(' ');
                out.push_str(body.trim_start_matches([' ', '\t', '\r', '\n']));
                out.push_str("?>");
            }
            _ => (),
        }
    }
    Ok(out)
}
// Every mandatory XML 1.0 Fifth Edition / Namespaces 1.0 case whose document entity
// can establish the outcome in UTF-8 without an internal subset or external entity.
// Count subset, encoding and external-entity boundary controls separately, not as proof
// of the underlying fault. The manifest accounts for every exclusion by collection.
#[test]
#[ignore = "materialize the pinned xml suite before running with --ignored"]
fn w3c_xml_cases() -> TestResult<()> {
    let root = std::env::var_os("REGEN_UPSTREAM_DIR").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.regen-upstream"),
        PathBuf::from,
    );
    let cases: Cases = serde_json::from_slice(include_bytes!("upstream/xml/cases.json"))?;
    let mut counts = BTreeMap::new();
    let mut errors = Vec::new();
    for case in &cases.cases {
        let input = case.input.read(&root)?;
        let parsed = Document::with_grammar(&input, &Limits::bounded(), &NeverCancel, Grammar::Xml);
        let observed = parsed.as_ref().err().map_or("accepted", |e| e.code);
        if case.expected != observed {
            errors.push(format!(
                "{}: expected {}, got {observed}",
                case.id, case.expected
            ));
        }
        *counts
            .entry((case.collection.as_str(), case.upstream.as_str(), observed))
            .or_insert(0) += 1;
        if parsed.is_ok()
            && let Some(file) = &case.output
        {
            let actual = observation(&input)?;
            let output = file.read(&root)?;
            let oracle = std::str::from_utf8(&output)?;
            let matches = match case.oracle.as_deref() {
                Some("document-content") => actual == oracle,
                // Second Canonical Form can prefix the document with notation declarations
                // from an external DTD. Compare all the element and character content.
                Some("external-notations") => {
                    oracle.starts_with("<!DOCTYPE ")
                        && oracle
                            .split_once("]>\n")
                            .is_some_and(|(_, body)| actual == body)
                }
                Some("external-default-attribute") => {
                    let attr = case.default_attribute.as_deref().ok_or("missing default")?;
                    let end = actual.find('>').ok_or("missing root")?;
                    oracle == format!("{} {attr}{}", &actual[..end], &actual[end..])
                }
                _ => false,
            };
            if !matches {
                errors.push(format!("{}: {:?} oracle mismatch", case.id, case.oracle));
            }
        }
    }
    println!("visited {}: {counts:?}", cases.cases.len());
    assert!(errors.is_empty(), "{}", errors.join("\n"));
    Ok(())
}
