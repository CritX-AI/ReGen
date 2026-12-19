// SPDX-License-Identifier: Apache-2.0
//! Private guide precision, keyed by the original numeric childNodes path.
use crate::index::relative;
use crate::wire::{Wire, digest};
use crate::{Refusal, Result, hash, require};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

const INVALID: &str = "Invalid Markdown binding. Rebuild the live guide with complete evidence.";

#[derive(Debug)]
pub(super) struct Range {
    pub tag: String,
    pub pointer: &'static str,
    pub start: usize,
    pub end: usize,
}

#[derive(Debug)]
pub(super) struct Markdown {
    pub artifact: String,
    pub ranges: BTreeMap<Vec<u32>, Range>,
}

pub(super) type Pages = BTreeMap<String, Rc<Markdown>>;

fn path(text: &str) -> Result<Vec<u32>> {
    require(text.len() <= 704, INVALID)?;
    let mut path = Vec::new();
    for component in text.split('.') {
        require(
            path.len() < 64
                && !component.starts_with('+')
                && (component == "0" || !component.starts_with('0')),
            INVALID,
        )?;
        path.push(component.parse().map_err(|_invalid| Refusal(INVALID))?);
    }
    Ok(path)
}

pub(super) fn read(catalog: &Value, sources: &BTreeSet<&str>) -> Result<Pages> {
    let mut pages = Pages::new();
    let mut left = 100_000_usize;
    for page in catalog.rows("markdown")? {
        page.closed("destination source_artifact ranges")?;
        let destination = page.string("destination")?;
        relative(destination)?;
        let artifact = page.string("source_artifact")?;
        require(
            pages
                .last_key_value()
                .is_none_or(|(last, _)| last.as_str() < destination)
                && artifact.strip_prefix("docs-").is_some_and(digest)
                && sources.contains(artifact),
            INVALID,
        )?;
        let rows = page.field("ranges")?.list()?;
        left = left.checked_sub(rows.len()).ok_or(Refusal(
            "More than 100,000 Markdown ranges. Split the guide.",
        ))?;
        let mut ranges = BTreeMap::new();
        for row in rows {
            let [key, tag, pointer, start, end] = row.tuple()?;
            let key = path(key.text()?)?;
            let tag = tag.text()?;
            let pointer = match pointer.text()? {
                "/data/body" => "/data/body",
                "/data/map_opening" => "/data/map_opening",
                "/data/studio_opening" => "/data/studio_opening",
                _ => return Err(Refusal(INVALID)),
            };
            let offset =
                |v: &Value| usize::try_from(v.number()?).map_err(|_large| Refusal(INVALID));
            let (start, end) = (offset(start)?, offset(end)?);
            require(
                ranges.last_key_value().is_none_or(|(last, _)| last < &key)
                    && (1..=256).contains(&tag.len())
                    && !tag.contains(char::is_whitespace)
                    && start < end
                    && end <= 8 * 1024 * 1024,
                INVALID,
            )?;
            ranges.insert(
                key,
                Range {
                    tag: tag.to_owned(),
                    pointer,
                    start,
                    end,
                },
            );
        }
        pages.insert(
            destination.to_owned(),
            Rc::new(Markdown {
                artifact: artifact.to_owned(),
                ranges,
            }),
        );
    }
    Ok(pages)
}

// Check every destination against the bound index. A misspelled destination
// must not turn a corrupt precision table into an apparent document-only hit.
pub(super) fn check_index(pages: &Pages, root: &Value, sources: &[Value]) -> Result<()> {
    let mut artifacts = BTreeMap::new();
    for row in root.rows("resources")? {
        let artifact = row.field("artifact")?;
        artifacts.insert(artifact.string("id")?, (row, artifact));
    }
    let mut registered = BTreeMap::new();
    for source in sources {
        registered.insert(source.string("id")?, source);
    }
    let mut matched = 0;
    for entry in root.rows("page_reports")? {
        let Some(page) = pages.get(entry.string("destination")?) else {
            continue;
        };
        let id = page.artifact.as_str();
        let &(row, artifact) = artifacts.get(id).ok_or(Refusal(INVALID))?;
        let source = registered.get(id).ok_or(Refusal(INVALID))?;
        let bytes = artifact.field("bytes")?.number()?;
        // The report names the logical resource. The catalog locates its
        // bytes under an approved root, which may start deeper in the tree.
        let name = row.string("logical_name")?;
        require(
            entry.string("language")? == "en"
                && row.string("kind")? == "asset"
                && name.starts_with("original/")
                && id == format!("docs-{}", hash(name.as_bytes()))
                && artifact.string("role")? == "documentation-source"
                && artifact.string("media_type")? == "text/plain"
                && artifact.field("profile")?.string("id")? == "asset-inventory-and-opaque-copy"
                && artifact.field("sha256")? == source.field("sha256")?
                && page.ranges.values().all(|range| range.end as u64 <= bytes),
            INVALID,
        )?;
        matched += 1;
    }
    require(matched == pages.len(), INVALID)
}
