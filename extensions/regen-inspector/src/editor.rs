// SPDX-License-Identifier: Apache-2.0
//! Validate private catalog proposals and map original bytes to editor positions.
use crate::index::relative;
use crate::markdown::{self, Pages};
use crate::wire::{self, Wire, digest, identity};
use crate::{LIMIT, Refusal, Result, hash, require};
use serde_json::{Value, json};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

// WASM has no native host Path. Compare local, absolute proposals lexically;
// only the host can authorize a directory and verify its physical identity.
fn root(path: &str) -> Result<Cow<'_, str>> {
    require(path.len() <= 4096, "Catalog root exceeds limit")?;
    let windows = matches!(
        path.as_bytes(),
        [b'a'..=b'z' | b'A'..=b'Z', b':', b'/' | b'\\', ..]
    );
    let key = if windows {
        Cow::Owned(path.replace('\\', "/").to_ascii_lowercase())
    } else {
        Cow::Borrowed(path)
    };
    let tail = key.get(if windows { 3.. } else { 1.. });
    require(
        (windows || path.starts_with('/'))
            && !key.contains('\\')
            && tail.is_some_and(|s| {
                s.is_empty()
                    || ((!windows || !s.contains(':'))
                        && !s.split('/').any(|p| matches!(p, "" | "." | "..")))
            }),
        "Choose a catalog with absolute local roots",
    )?;
    Ok(key)
}

fn locators(catalog: &Value) -> Result<BTreeSet<&str>> {
    let declarations = catalog.rows("source_roots")?;
    require(
        (1..=32).contains(&declarations.len()),
        "Invalid source root count",
    )?;
    let mut roots = BTreeMap::new();
    for row in declarations {
        row.closed("id path")?;
        let path = root(row.string("path")?)?;
        require(
            !roots.values().any(|other| other == &path)
                && roots.insert(identity(row.string("id")?)?, path).is_none(),
            "Duplicate source root",
        )?;
    }
    let mut ids = BTreeSet::new();
    let mut paths = BTreeSet::new();
    for row in catalog.rows("sources")? {
        row.closed("id root path sha256 format")?;
        let base = roots
            .get(row.string("root")?)
            .ok_or(Refusal("Unknown source root"))?;
        let path = row.string("path")?;
        relative(path)?;
        let mut key = format!("{}/{path}", base.trim_end_matches('/'));
        if !base.starts_with('/') {
            key.make_ascii_lowercase();
        }
        require(
            ids.insert(identity(row.string("id")?)?)
                && paths.insert(key)
                && digest(row.string("sha256")?)
                && matches!(
                    row.string("format")?,
                    "json" | "yaml" | "toml" | "jsonl" | "commonmark" | "unchanged-span"
                ),
            "Invalid or ambiguous catalog source",
        )?;
    }
    Ok(ids)
}

#[derive(Debug)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub struct Catalog {
    pub(super) proposals: Value,
    pub(super) markdown: Pages,
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
impl Catalog {
    /// Filesystem proposals for the host. The private range table stays in Rust.
    #[must_use]
    pub fn proposals(&self) -> String {
        self.proposals.to_string()
    }

    /// # Errors
    /// Refuses a failed, pending, superseded or unrelated live generation.
    pub fn check_status(&self, bytes: &[u8]) -> Result<()> {
        let status = wire::parse(bytes)?;
        status.closed("format session_id kind generation last_good attempt latest_attempt diagnostic last_installed")?;
        let installed = status.field("last_installed")?;
        installed.closed("build_id entry inventory_sha256")?;
        let generation = self.proposals.string("generation")?;
        let session = self.proposals.string("session_id")?;
        let attempt = status.field("attempt")?.number()?;
        require(
            self.proposals.field("live")? == true
                && status.string("format")? == "regen.service-status/1"
                && status.string("kind")? == "development"
                && status.string("session_id")? == session
                && status.string("generation")? == generation
                && status.string("last_good")? == generation
                && status.string("latest_attempt")? == "installed"
                && status.string("diagnostic")? == "complete_inventory"
                && installed.string("build_id")? == generation
                && installed
                    .string("entry")?
                    .starts_with(&format!("/g/{generation}/"))
                && digest(installed.string("inventory_sha256")?)
                && attempt > 0
                && generation == format!("{session}-{attempt}"),
            "The live build is not current. Reload the latest successful preview.",
        )
    }
}

/// Check a private session without authorizing any path.
/// # Errors
/// Refuses malformed catalogs, ambiguous locators and mixed live generations.
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn read_catalog(bytes: &[u8]) -> Result<Catalog> {
    let mut catalog = wire::parse(bytes)?;
    let precision = match catalog.string("format")? {
        "regen.editor-session/2" => false,
        "regen.editor-session/3" => true,
        _ => return Err(Refusal("Choose a ReGen /2 or live guide /3 editor catalog")),
    };
    catalog.closed(if precision {
        "format session_id generation live site_id source_roots report sources markdown"
    } else {
        "format session_id generation live site_id source_roots report sources"
    })?;
    identity(catalog.string("session_id")?)?;
    identity(catalog.string("site_id")?)?;
    let generation = identity(catalog.string("generation")?)?;
    let live = catalog
        .field("live")?
        .as_bool()
        .ok_or(Refusal("Invalid session mode"))?;
    let report = catalog.field("report")?;
    report.closed("root path sha256")?;
    root(report.string("root")?)?;
    let path = report.string("path")?;
    relative(path)?;
    require(
        digest(report.string("sha256")?)
            && (path == "regen-site.json" || path.ends_with("/regen-site.json"))
            && (!live
                || (!generation.contains('/')
                    && path == format!("generations/{generation}/guide/regen-site.json"))),
        "Invalid catalog report binding",
    )?;
    let sources = locators(&catalog)?;
    let markdown = if precision {
        require(
            live && catalog.string("site_id")? == "regen-documentation",
            "Markdown ranges require a live documentation session",
        )?;
        let pages = markdown::read(&catalog, &sources)?;
        if let Some(fields) = catalog.as_object_mut() {
            fields.remove("markdown");
        }
        pages
    } else {
        Pages::new()
    };
    Ok(Catalog {
        proposals: catalog,
        markdown,
    })
}

// A wasm-bindgen u32 argument would silently truncate fractions and wrap large
// JavaScript numbers before the kernel could reject them.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "J-INTERFACE: accept only whole nonnegative JS numbers; saturating overflow exceeds LIMIT"
)]
pub(crate) fn byte_count(value: f64) -> Result<usize> {
    let count = value as usize;
    require(
        value >= 0.0 && value.fract() == 0.0 && count <= LIMIT,
        "Invalid byte count or offset",
    )?;
    Ok(count)
}

pub(crate) fn verified_text<'a>(bytes: &'a [u8], sha256: &str) -> Result<&'a str> {
    require(
        bytes.len() <= LIMIT && digest(sha256) && hash(bytes) == sha256,
        "Source differs from the selected generation; rebuild the preview",
    )?;
    std::str::from_utf8(bytes).map_err(|_utf8| Refusal("Source is not UTF-8"))
}

pub(super) fn split(text: &str, at: usize) -> Result<(&str, &str)> {
    text.split_at_checked(at)
        .filter(|(left, right)| !(left.ends_with('\r') && right.starts_with('\n')))
        .ok_or(Refusal("Source offset splits a character or line ending"))
}

#[derive(Default)]
struct Position {
    line: usize,
    character: usize,
}
impl Position {
    fn advance(&mut self, text: &str) -> Value {
        let mut cr = false;
        for c in text.chars() {
            match c {
                '\n' if cr => (),
                '\r' | '\n' => {
                    self.line += 1;
                    self.character = 0;
                }
                _ => self.character += c.len_utf16(),
            }
            cr = c == '\r';
        }
        json!({"line":self.line, "character":self.character})
    }
}

/// Translate an end-exclusive UTF-8 byte span into zero-based UTF-16 positions.
/// # Errors
/// Refuses changed bytes, invalid UTF-8 and unrepresentable offsets.
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn source_range(source_bytes: &[u8], sha256: &str, start: f64, end: f64) -> Result<String> {
    let (start, end) = (byte_count(start)?, byte_count(end)?);
    require(
        start <= end && end <= source_bytes.len(),
        "Invalid source range",
    )?;
    let text = verified_text(source_bytes, sha256)?;
    Ok(position(text, start, end)?.to_string())
}

pub(super) fn position(text: &str, start: usize, end: usize) -> Result<Value> {
    let (through_end, _) = split(text, end)?;
    let (prefix, span) = split(through_end, start)?;
    let mut position = Position::default();
    let start_point = position.advance(prefix.strip_prefix('\u{feff}').unwrap_or(prefix));
    let end_point = position.advance(if start == 0 {
        span.strip_prefix('\u{feff}').unwrap_or(span)
    } else {
        span
    });
    Ok(json!({"start":start_point, "end":end_point}))
}

// Several contributors may use one large file. Walk its UTF-8 once, including
// for nested spans. Offsets refer to disk bytes; the editor consumes one BOM.
pub(super) fn positions(text: &str, spans: &[(usize, usize)]) -> Result<Vec<Value>> {
    if let &[(start, end)] = spans {
        return Ok(vec![position(text, start, end)?]);
    }
    let mut points = BTreeMap::new();
    for &(start, end) in spans {
        points.insert(start, Value::Null);
        points.insert(end, Value::Null);
    }
    let mut position = Position::default();
    let mut previous = 0;
    for (&offset, point) in &mut points {
        let (prefix, _) = split(text, offset)?;
        let (_, part) = split(prefix, previous)?;
        *point = position.advance(if previous == 0 {
            part.strip_prefix('\u{feff}').unwrap_or(part)
        } else {
            part
        });
        previous = offset;
    }
    Ok(spans
        .iter()
        .map(|(start, end)| json!({"start":points.get(start),"end":points.get(end)}))
        .collect())
}
