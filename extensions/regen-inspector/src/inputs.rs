// SPDX-License-Identifier: Apache-2.0
//! Retain source identities independently of the editor's filesystem locators.
use crate::editor::verified_text;
use crate::index::relative;
use crate::wire::{self, Wire};
use crate::{Refusal, Result, hash, require};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Debug)]
pub(super) struct Input {
    pub name: String,
    pub sha256: String,
    pub bytes: u64,
    markdown: bool,
}

#[derive(Debug)]
pub(super) struct Inputs {
    by_id: BTreeMap<String, Input>,
    pub normalized: Option<String>,
}

impl Inputs {
    pub fn read(root: &Value, page: &Value) -> Result<Self> {
        let mut by_id = BTreeMap::new();
        let mut normalized = None;
        let guide =
            root.string("site_id")? == "regen-documentation" && page.string("language")? == "en";
        let translation = page.string("translation_id")?;
        let page_name = guide.then(|| format!("pages/{translation}.json"));
        let config = root.field("configuration")?;
        let mut add = |artifact: &Value, name: &str, kind: &str| -> Result<()> {
            let id = artifact.string("id")?;
            let docs = guide && artifact.string("role")? == "documentation-source";
            let media = artifact.string("media_type")?;
            if docs
                && kind == "data"
                && media == "application/json"
                && page_name.as_deref() == Some(name)
                && artifact.field("profile")?.string("id")? == "json-rfc8259-unique-utf8"
                && id == format!("docs-{}", hash(name.as_bytes()))
            {
                normalized = Some(id.to_owned());
            }
            by_id.insert(
                id.to_owned(),
                Input {
                    name: name.to_owned(),
                    sha256: artifact.string("sha256")?.to_owned(),
                    bytes: artifact.field("bytes")?.number()?,
                    markdown: docs
                        && kind == "asset"
                        && media == "text/plain"
                        && artifact.field("profile")?.string("id")?
                            == "asset-inventory-and-opaque-copy",
                },
            );
            Ok(())
        };
        // Configuration has no logical resource name. Its ID is a label, never a path.
        add(config, config.string("id")?, "configuration")?;
        for row in root.rows("resources")? {
            add(
                row.field("artifact")?,
                row.string("logical_name")?,
                row.string("kind")?,
            )?;
        }
        Ok(Self { by_id, normalized })
    }

    pub fn get(&self, id: &str) -> Result<&Input> {
        self.by_id.get(id).ok_or(Refusal("Unknown original source"))
    }

    pub fn document<'a>(
        &self,
        bytes: &[u8],
        id: &str,
        destination: &str,
        pointers: impl Iterator<Item = (Option<&'a str>, u64, u64)>,
    ) -> Result<Value> {
        let input = self.get(id)?;
        require(
            self.normalized.as_deref() == Some(id) && bytes.len() as u64 == input.bytes,
            "Not this guide page's normalized input",
        )?;
        verified_text(bytes, &input.sha256)?;
        let page = wire::document(bytes)?;
        let data = page.field("data")?;
        require(
            data.string("normalized_resource")? == input.name
                && data.string("planned_route")? == destination,
            "Normalized input belongs to another page",
        )?;
        for (pointer, start, end) in pointers {
            let pointer = pointer.ok_or(Refusal("Missing normalized input pointer"))?;
            let value = page
                .pointer(pointer)
                .ok_or(Refusal("Unbound normalized input pointer"))?;
            if matches!(
                pointer,
                "/data/body" | "/data/map_opening" | "/data/studio_opening"
            ) {
                let offset =
                    |n| usize::try_from(n).map_err(|_large| Refusal("Invalid normalized offset"));
                let span = bytes
                    .get(offset(start)?..offset(end)?)
                    .ok_or(Refusal("Missing normalized span"))?;
                require(
                    value.is_string() && wire::document(span)? == *value,
                    "Mixed guide fragment",
                )?;
            }
        }
        let artifact = data.string("source_artifact")?;
        let original = self.get(artifact)?;
        let source = data.string("source")?;
        relative(source)?;
        require(
            original.markdown
                && source.rsplit_once('.').is_some_and(|(_, ext)| {
                    ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown")
                })
                && original.name.strip_prefix("original/") == Some(source)
                && artifact == format!("docs-{}", hash(original.name.as_bytes()))
                && data.string("source_sha256")? == original.sha256
                && data.field("source_bytes")?.number()? == original.bytes,
            "Unbound original Markdown document",
        )?;
        Ok(
            json!({"artifact":artifact,"source":source,"bytes":original.bytes,"sha256":original.sha256}),
        )
    }
}
