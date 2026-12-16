// SPDX-License-Identifier: Apache-2.0
//! Fixed executable registration and checked streaming batches for the image derive stage.
use regen_build::{
    executable::{DescriptorStorage, ExecutableProvider},
    host::{CopyStage, HostRoot},
};
use regen_core::{Cancellation, Error, Result, StreamHasher, contracts::Limits, sha256};
use regen_render::site::{ImageOutput, ImageRecipe};
use serde::Serialize;
use serde_json::{Value, json};

mod invocation;
mod record;
mod registration;

const PACKAGE: &str = "regen-site-images";
const RECIPE_FORMAT: &str = "regen.site-images.recipe/1";
const SPEC_FORMAT: &str = "regen.site-images.variants/1";
const RECIPE_SCHEMA: &[u8] = include_bytes!("../../../../contracts/site-images-recipe.schema.json");
const RECORD_SCHEMA: &[u8] = include_bytes!("../../../../contracts/site-images-record.schema.json");
const RECORD: &str = "record";

pub(super) struct Helper {
    pub(super) descriptor_sha256: String,
    descriptor_bytes: Vec<u8>,
    descriptor: DescriptorStorage,
    executable: regen_build::executable::RuntimeMember,
    descriptor_file: regen_build::executable::RuntimeMember,
}

pub(super) struct Input {
    pub(super) name: String,
    pub(super) source: String,
    pub(super) length: u64,
    pub(super) sha256: String,
    pub(super) key: String,
}

fn specification(recipe: &ImageRecipe) -> (Vec<u32>, Value) {
    let mut widths = recipe.widths.clone();
    widths.sort_unstable();
    widths.dedup();
    let output = match &recipe.output {
        ImageOutput::Jpeg {
            quality,
            background,
        } => json!({
            "type": "image/jpeg", "quality": quality,
            "background": background.as_deref().map(str::to_ascii_lowercase),
        }),
        ImageOutput::Png => json!({"type": "image/png"}),
    };
    (widths, output)
}

fn encode(value: &impl Serialize) -> Result<Vec<u8>> {
    serde_json::to_vec(value).map_err(|error| Error::invalid("site_images_json", error.to_string()))
}

fn spec_bytes(widths: &[u32], output: &Value) -> Result<Vec<u8>> {
    encode(&json!({"format": SPEC_FORMAT, "widths": widths, "output": output}))
}

pub(super) fn normalized(recipe: &ImageRecipe) -> Result<Vec<u8>> {
    let (widths, output) = specification(recipe);
    spec_bytes(&widths, &output)
}

pub(super) fn key(sha: &str, spec: &[u8], descriptor: &str) -> String {
    let mut hash = StreamHasher::new();
    for field in [
        b"regen.site-images.key/1".as_slice(),
        sha.as_bytes(),
        spec,
        descriptor.as_bytes(),
    ] {
        hash.update(&(field.len() as u64).to_be_bytes());
        hash.update(field);
    }
    hash.finish()
}

fn variant_id(index: usize, width: u32) -> String {
    format!("variant/{index}/{width}")
}

impl Helper {
    pub(super) fn run(
        &self,
        root: &HostRoot,
        stage: &mut CopyStage<'_>,
        recipe: &ImageRecipe,
        inputs: &[Input],
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Vec<Value>> {
        if inputs.is_empty() {
            return Ok(Vec::new());
        }
        let (widths, output) = specification(recipe);
        let spec_sha = sha256(&spec_bytes(&widths, &output)?);
        let registration = self.registration()?;
        self.descriptor.with_view(|descriptor| {
            let operation = registration::operation(descriptor)?;
            let provider =
                ExecutableProvider::new(descriptor, &registration, &self.descriptor_bytes, limits)
                    .map_err(registration::unavailable)?;
            let selected = Limits {
                open_streams: limits
                    .open_streams
                    .min(stage.remaining_limits().open_streams),
                ..*limits
            };
            let wire =
                provider.wire_limits(regen_core::contracts::Operation::Transform, &selected)?;
            let plan = invocation::Plan::new(
                recipe,
                &widths,
                &output,
                operation,
                provider.contract(),
                wire,
            )?;
            let mut rows = Vec::with_capacity(inputs.len());
            let mut remaining = inputs;
            while !remaining.is_empty() {
                let batch = plan.batch(remaining, cancel)?;
                let before = stage.bindings().len();
                let record = batch.invoke(&provider, &plan, root, stage, cancel)?;
                rows.extend(record::check(
                    record,
                    &self.descriptor_sha256,
                    &spec_sha,
                    &plan,
                    &batch,
                    stage.bindings().split_at(before).1,
                )?);
                remaining = remaining.split_at(batch.inputs.len()).1;
            }
            Ok(rows)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variant_key_matches_the_helper_contract() -> Result<()> {
        let recipe = ImageRecipe {
            name: "gallery".into(),
            originals: vec!["original.jpg".into()],
            destination: "assets/gallery/".into(),
            widths: vec![1440, 480, 960, 480],
            output: ImageOutput::Jpeg {
                quality: 85,
                background: None,
            },
        };
        assert_eq!(
            key(&"a".repeat(64), &normalized(&recipe)?, &"d".repeat(64)),
            "e47a63f2f36aebe964f0fe2dfdc4dbe552b7434362d7913ea4fc486fea616550"
        );
        Ok(())
    }
}
