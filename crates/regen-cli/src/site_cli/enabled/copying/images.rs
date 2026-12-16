// SPDX-License-Identifier: Apache-2.0
//! Only the installed tree is a variant cache. A receipt can stand in for the
//! helper's claims only when the installed inventory witnesses that same record.
use super::{
    image_batch::{self, Helper, Input},
    *,
};
use regen_core::Cancellation;
use site::{CopiedImage, CopiedImageVariant, ImageRecipe, processing::DerivedImage};

pub(super) type Records = BTreeMap<String, Vec<Value>>;

#[derive(Default)]
pub(super) struct Images {
    pub(super) context: BTreeMap<String, Vec<CopiedImage>>,
    pub(super) records: Records,
}

/// Bind the image records alongside the compactors' digest. Builds without
/// image records keep the byte-identical compaction witness.
pub(super) fn witness(compaction: Option<[u8; 32]>, images: &Records) -> Option<[u8; 32]> {
    if images.is_empty() {
        return compaction;
    }
    let mut hash = regen_core::StreamHasher::new();
    hash.update(b"regen.derived-receipts/2\0images\0");
    hash.update(&[u8::from(compaction.is_some())]);
    if let Some(compaction) = compaction {
        hash.update(&compaction);
    }
    let mut bytes = Vec::new();
    for (recipe, rows) in images {
        for row in rows {
            bytes.clear();
            serde_json::to_writer(&mut bytes, &(recipe, row)).ok()?;
            hash.update(&(bytes.len() as u64).to_be_bytes());
            hash.update(&bytes);
        }
    }
    Some(hash.finish_bytes())
}

pub(super) struct Build<'a, 'r> {
    pub(super) args: &'a Args,
    pub(super) reuse: &'a derive::Reuse<'a>,
    pub(super) stage: &'a mut CopyStage<'r>,
    pub(super) index: &'a mut InputIndex,
    pub(super) trust: &'a mut Trust,
    pub(super) processing: &'a mut Processing,
    pub(super) inputs: &'a mut Vec<CopyBinding>,
    pub(super) planned: &'a mut Vec<Planned>,
    pub(super) receipts: &'a BTreeMap<&'a str, &'a Receipt>,
    pub(super) cancel: &'a dyn Cancellation,
}

fn string<'a>(row: &'a Value, field: &str) -> Result<&'a str> {
    row.get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| Error::missing(format!("image record {field}")))
}
fn number(row: &Value, field: &str) -> Result<u64> {
    row.get(field)
        .and_then(Value::as_u64)
        .ok_or_else(|| Error::missing(format!("image record {field}")))
}
fn dimension(row: &Value, field: &str) -> Result<u32> {
    u32::try_from(number(row, field)?)
        .map_err(|error| Error::limit(format!("image {field}: {error}")))
}
fn image(recipe: &ImageRecipe, row: &Value) -> Result<CopiedImage> {
    let name = string(row, "name")?;
    let variants = row
        .get("variants")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::missing("image variants"))?
        .iter()
        .map(|v| {
            // A capped variant occupies its first requested slot at or above
            // the actual width. Its URL is always inside the planned domain.
            let slot_width = string(v, "artifact")?
                .rsplit('/')
                .next()
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| Error::missing("variant width slot"))?;
            Ok(CopiedImageVariant {
                destination: recipe.destination(name, slot_width),
                width: dimension(v, "width")?,
                height: dimension(v, "height")?,
                sha256: string(v, "sha256")?.to_owned(),
                length: number(v, "bytes")?,
            })
        })
        .collect::<Result<_>>()?;
    Ok(CopiedImage {
        original: name.to_owned(),
        width: dimension(row, "width")?,
        height: dimension(row, "height")?,
        variants,
    })
}

impl Build<'_, '_> {
    fn original(&mut self, name: &str, spec: &[u8], helper: &Helper) -> Result<Input> {
        let source = source_path(self.args, name)?;
        if delivery::private_path(&source) {
            return Err(Error::invalid(
                "site_resource",
                "private .regen state is not a site resource",
            ));
        }
        simple::protect_sources(
            Some(self.args.root_path()),
            self.reuse.output,
            std::iter::once(source.as_str()),
        )?;
        let root = self.reuse.root;
        let signature_hit = if self.reuse.verify {
            None
        } else {
            root.indexed_input(self.index, &source)?
        };
        let (length, sha256) = if let Some(binding) = signature_hit {
            self.trust.inputs_by_signature += 1;
            binding
        } else {
            let (length, sha256, signature) = root.hash_input(&source, self.cancel)?;
            self.index.record(&source, signature, &sha256);
            self.trust.inputs_read += 1;
            (length, sha256)
        };
        if self.reuse.verify {
            self.inputs.push(CopyBinding::new(
                name.into(),
                length,
                sha256.clone(),
                name.into(),
            )?);
        }
        let key = image_batch::key(&sha256, spec, &helper.descriptor_sha256);
        Ok(Input {
            name: name.into(),
            source,
            length,
            sha256,
            key,
        })
    }

    fn reuse(&mut self, key: &str, image: &CopiedImage) -> Result<bool> {
        let prior: Option<Vec<_>> = image
            .variants
            .iter()
            .map(|v| {
                let receipt = self
                    .receipts
                    .get(format!("{}{key}\0{}", derive::PREFIX, v.destination).as_str())?;
                let binding = receipt.copy.binding();
                (binding.resource == v.destination
                    && binding.sha256 == v.sha256
                    && binding.length == v.length)
                    .then_some(&receipt.copy)
            })
            .collect();
        match prior {
            Some(prior) => self.stage.stage_installed_set(prior, self.cancel),
            None => Ok(false),
        }
    }

    pub(super) fn run(
        mut self,
        helper: &Helper,
        recipes: &[ImageRecipe],
        mut previous: Records,
    ) -> Result<Images> {
        let mut result = Images::default();
        for recipe in recipes {
            let spec = image_batch::normalized(recipe)?;
            let spec_record = self.reuse.complete.then(|| parse_json(&spec)).transpose()?;
            let start = self.stage.bindings().len();
            let mut cached = BTreeMap::new();
            if self.reuse.witnessed && !self.reuse.verify {
                for row in previous.remove(&recipe.name).unwrap_or_default() {
                    cached.insert(string(&row, "name")?.to_owned(), row);
                }
            }
            let mut completed = BTreeMap::new();
            let mut misses = Vec::new();
            for name in &recipe.originals {
                let input = self.original(name, &spec, helper)?;
                if let Some(row) = cached.remove(name)
                    && row.get("key").and_then(Value::as_str) == Some(input.key.as_str())
                {
                    let item = image(recipe, &row)?;
                    if self.reuse(&input.key, &item)? {
                        completed.insert(input.name.clone(), (input, item, row, true));
                        continue;
                    }
                }
                misses.push(input);
            }
            if !misses.is_empty() {
                let rows = helper.run(
                    self.reuse.root,
                    self.stage,
                    recipe,
                    &misses,
                    self.reuse.limits,
                    self.cancel,
                )?;
                for (input, row) in misses.into_iter().zip(rows) {
                    let item = image(recipe, &row)?;
                    completed.insert(input.name.clone(), (input, item, row, false));
                }
            }
            let mut by_destination = BTreeMap::new();
            let mut items = Vec::with_capacity(completed.len());
            let mut records = Vec::with_capacity(completed.len());
            let counts = self.processing.processors.entry("images").or_default();
            for name in &recipe.originals {
                let (input, item, row, reused) = completed
                    .remove(name)
                    .ok_or_else(|| Error::missing("image original record"))?;
                counts.bytes_before += input.length;
                counts.processed += u64::from(!reused);
                let variants = item.variants.len() as u64;
                *counts.variants.get_or_insert(0) += variants;
                if reused {
                    counts.derived_reused += variants;
                } else {
                    counts.derived_created += variants;
                }
                for variant in &item.variants {
                    counts.bytes_after += variant.length;
                    by_destination.insert(
                        variant.destination.clone(),
                        (input.key.clone(), input.source.clone()),
                    );
                }
                if let Some(spec) = &spec_record {
                    self.processing.derived_images.push(DerivedImage {
                        key: input.key,
                        inputs: [input.sha256],
                        normalized_recipe: spec.clone(),
                        helper_identity: helper.descriptor_sha256.clone(),
                        record: row.clone(),
                    });
                }
                items.push(item);
                records.push(row);
            }
            for binding in self.stage.bindings().iter().skip(start) {
                let (key, source) = by_destination
                    .remove(&binding.resource)
                    .ok_or_else(|| Error::missing("checked image slot"))?;
                self.planned.push(Planned {
                    key: format!("{}{key}\0{}", derive::PREFIX, binding.resource),
                    resource: binding.resource.clone(),
                    source,
                    declared: binding.resource.clone(),
                    media: recipe.output.media_type(),
                    asset: true,
                    derive: None,
                });
            }
            if !by_destination.is_empty() {
                return Err(Error::missing("staged image variant"));
            }
            result.context.insert(recipe.name.clone(), items);
            result.records.insert(recipe.name.clone(), records);
        }
        Ok(result)
    }
}
