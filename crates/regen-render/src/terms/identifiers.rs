// SPDX-License-Identifier: Apache-2.0
//! Exact local identifiers are independent of glossary form folding and reader preferences.
use super::{Error, Result, escape_text, word};
use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicUsize, Ordering},
};

/// One guide's identifier index with destinations relative to the current page.
#[derive(Debug)]
pub struct Identifiers<'a> {
    targets: &'a BTreeMap<String, usize>,
    paths: Vec<String>,
    remaining: AtomicUsize,
}

impl<'a> Identifiers<'a> {
    /// A target indexes `paths`; an empty path means this page. `budget` bounds
    /// total link markup across the page, its includes and glossary entries.
    ///
    /// # Errors
    /// Rejects destinations other than relative local paths.
    pub fn new(
        targets: &'a BTreeMap<String, usize>,
        paths: Vec<String>,
        budget: u64,
    ) -> Result<Self> {
        for path in &paths {
            if !path.is_empty() && !regen_core::portable_path(path.trim_start_matches("../")) {
                return Err(Error::invalid(
                    "docs_identifier",
                    "use local guide routes for identifier definitions",
                ));
            }
        }
        Ok(Self {
            targets,
            paths,
            remaining: AtomicUsize::new(usize::try_from(budget).unwrap_or(usize::MAX)),
        })
    }

    /// A named identifier, never a bare number or an ordinary word.
    #[must_use]
    pub fn valid(id: &str) -> bool {
        id.starts_with(|c: char| c.is_ascii_alphabetic())
            && id.len() <= 128
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            && id.bytes().any(|b| b.is_ascii_digit() || b == b'-')
    }

    /// Link a complete code span or each exact identifier in plain prose.
    /// Returns `None` when the caller should retain the original rendering.
    ///
    /// # Errors
    /// Rejects a missing destination or exhausted page budget.
    pub fn annotate(&self, text: &str, code: bool) -> Result<Option<String>> {
        let mut html = String::new();
        if code {
            if let Some(path) = self.destination(text)? {
                link(&mut html, path, text, true);
            }
        } else {
            self.prose(text, &mut html, |out, plain| {
                escape_text(out, plain);
                Ok(())
            })?;
        }
        Ok((!html.is_empty()).then_some(html))
    }

    /// Resolve a required identifier reference to its relative fragment.
    ///
    /// # Errors
    /// Rejects unknown identifiers and exhausted page budgets.
    pub fn href(&self, id: &str) -> Result<String> {
        self.destination(id)?
            .map(|path| format!("{path}#ID-{id}"))
            .ok_or_else(|| {
                Error::invalid(
                    "docs_identifier",
                    format!(
                        "id:{id} has no definition; check the identifier and selected includes"
                    ),
                )
            })
    }

    fn destination(&self, id: &str) -> Result<Option<&str>> {
        if !Self::valid(id) {
            return Ok(None);
        }
        let Some(index) = self.targets.get(id) else {
            return Ok(None);
        };
        let path = self
            .paths
            .get(*index)
            .ok_or_else(|| Error::missing("identifier destination"))?;
        let cost = path.len().saturating_add(id.len() * 2 + 40);
        self.remaining
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                n.checked_sub(cost)
            })
            .map_err(|left| {
                Error::limit(format!(
                    "guide identifier link needs {cost} bytes, {left} left; use --limit normalized_bytes=VALUE"
                ))
            })?;
        Ok(Some(path))
    }

    /// Leave explicit references to the caller. Only render the gaps here if a link matched.
    pub(super) fn prose(
        &self,
        mut text: &str,
        out: &mut String,
        mut plain: impl FnMut(&mut String, &str) -> Result<()>,
    ) -> Result<bool> {
        let token = |c: char| word(c) || matches!(c, '-' | '/' | '@' | '#' | '\\');
        let mut scan = text;
        let mut changed = false;
        while !scan.is_empty() {
            let start = scan.trim_start_matches(|c| !token(c));
            if start.is_empty() {
                break;
            }
            let rest = start.trim_start_matches(token);
            let id = start.split_at(start.len() - rest.len()).0;
            let before = text.split_at(text.len() - start.len()).0;
            scan = rest;
            // Do not link parts of dotted names, paths or qualified identifiers.
            if before.strip_suffix('.').is_some_and(|s| s.ends_with(token))
                || rest.strip_prefix('.').is_some_and(|s| s.starts_with(token))
                || before.ends_with("::")
                || rest.starts_with("::")
            {
                continue;
            }
            if let Some(path) = self.destination(id)? {
                plain(out, before)?;
                link(out, path, id, false);
                changed = true;
                text = rest;
            }
        }
        if changed {
            plain(out, text)?;
        }
        Ok(changed)
    }
}

// Both the route and the identifier use a closed, attribute-safe ASCII alphabet.
fn link(html: &mut String, path: &str, id: &str, code: bool) {
    html.push_str("<a href=\"");
    html.push_str(path);
    html.push_str("#ID-");
    html.push_str(id);
    html.push_str(if code { "\"><code>" } else { "\">" });
    html.push_str(id);
    html.push_str(if code { "</code></a>" } else { "</a>" });
}
