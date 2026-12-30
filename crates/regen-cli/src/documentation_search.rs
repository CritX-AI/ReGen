// SPDX-License-Identifier: Apache-2.0
//! Index the normalized article, after includes and glossary expansion. Never
//! index a directory, the repeated guide shell, or private inspection records.
use super::{Cancellation, Error, Limits, Page, Result, route};
use regen_core::BoundedBytes;
use regen_render::html::{DomNode, NodeValue, page_parse};
use std::io::Write;

pub(super) struct Index {
    script: BoundedBytes,
    first: bool,
}

fn budget(error: std::io::Error) -> Error {
    Error::limit(format!("guide search index: {error}"))
}

impl Index {
    pub(super) fn new(limits: &Limits) -> Self {
        Self {
            script: BoundedBytes::new(limits.output_bytes.min(limits.memory_bytes / 8)),
            first: true,
        }
    }

    pub(super) fn add(
        &mut self,
        page: &Page,
        opening: Option<&str>,
        body: &str,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<()> {
        let mut passages = Passages::default();
        for part in opening.into_iter().chain([body]) {
            let document = page_parse(part.as_bytes(), &page.id, limits, cancel)?;
            passages.visit(document.tree(), "body");
            passages.flush("body");
        }
        let data = serde_json::to_string(&(route(page), &page.title, passages.rows))
            .map_err(|error| Error::invalid("docs_search", error.to_string()))?;
        // A data script, like the glossary, works from file: without a server.
        // The only non-JSON tokens are the fixed assignment and delimiters.
        let prefix: &[u8] = if self.first {
            b"window.RegenGuideIndex = ["
        } else {
            b",\n"
        };
        self.first = false;
        self.script.write_all(prefix).map_err(budget)?;
        let mut rest = data.as_str();
        while let Some(at) = rest.find(['<', '>', '&', '\u{2028}', '\u{2029}']) {
            let (plain, escaped) = rest.split_at(at);
            self.script.write_all(plain.as_bytes()).map_err(budget)?;
            let mut chars = escaped.chars();
            if let Some(ch) = chars.next() {
                write!(self.script, "\\u{:04x}", u32::from(ch)).map_err(budget)?;
            }
            rest = chars.as_str();
        }
        self.script.write_all(rest.as_bytes()).map_err(budget)
    }

    pub(super) fn finish(mut self) -> Result<Vec<u8>> {
        if self.first {
            return Err(Error::invalid("docs_search", "the guide has no pages"));
        }
        self.script.write_all(b"];\n").map_err(budget)?;
        Ok(self.script.into_bytes())
    }
}

const BLOCKS: &[&str] = &[
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "p",
    "li",
    "dt",
    "dd",
    "pre",
    "td",
    "th",
    "caption",
    "figcaption",
    "summary",
    "blockquote",
    "div",
];

#[derive(Default)]
struct Passages {
    rows: Vec<(&'static str, String)>,
    text: String,
}

impl Passages {
    fn flush(&mut self, tag: &'static str) {
        let text = self.text.trim();
        if !text.is_empty() {
            self.rows.push((tag, text.to_owned()));
        }
        self.text.clear();
    }

    fn visit(&mut self, node: &DomNode, parent: &'static str) {
        let mut block = None;
        let mut detail = false;
        match &node.value {
            NodeValue::Text { text } => self.text.push_str(text),
            NodeValue::Element {
                local, attributes, ..
            } => {
                if matches!(
                    local.as_str(),
                    "script" | "style" | "svg" | "template" | "button" | "dialog"
                ) || attributes.iter().any(|(_, name, value)| {
                    name == "hidden"
                        || name == "aria-hidden" && value == "true"
                        || name == "class"
                            && value.split_ascii_whitespace().any(|class| {
                                matches!(
                                    class,
                                    "rgd-index"
                                        | "rgd-description"
                                        | "rgd-map-bar"
                                        | "rgd-parents"
                                        | "rgd-case-key"
                                        | "rgd-color-key"
                                        | "rgd-role-key"
                                        | "rgd-boundary-note"
                                        | "rgx-tables"
                                        | "rgs-notes"
                                        | "rgs-records"
                                        | "rgs-browse"
                                        | "rgs-levels"
                                        | "rgm-text"
                                )
                            })
                }) {
                    return;
                }
                if local == "math"
                    && let Some((_, _, tex)) = attributes
                        .iter()
                        .find(|(_, name, _)| name == "data-guide-tex")
                {
                    self.text.push_str(tex);
                    return;
                }
                detail = attributes
                    .iter()
                    .any(|(_, name, _)| name == "data-detail-node" || name == "data-detail-edge");
                if local == "br" {
                    self.text.push(' ');
                } else if let Some(&tag) = BLOCKS.iter().find(|&&tag| tag == local.as_str()) {
                    self.flush(parent);
                    block = Some(tag);
                }
            }
            NodeValue::Document => {}
            _ => return,
        }
        for child in &node.children {
            // Keep the readable label and description, not another copy of
            // every property in the disclosure's serialized source record.
            if detail
                && matches!(&child.value, NodeValue::Element { local, .. } if local == "details")
            {
                continue;
            }
            self.visit(child, block.unwrap_or(parent));
        }
        if let Some(tag) = block {
            self.flush(tag);
        }
    }
}
