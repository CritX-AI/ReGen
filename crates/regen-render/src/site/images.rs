// SPDX-License-Identifier: Apache-2.0
//! Site declarations and placement for caller-derived responsive images.
use super::{Config, Result, invalid, routes};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Which variants to derive from a named list of original resources.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageRecipe {
    pub name: String,
    pub originals: Vec<String>,
    /// A mount-relative, unaddressed directory under `assets/`.
    pub destination: String,
    pub widths: Vec<u32>,
    pub output: ImageOutput,
}

/// The media type and encoding options of every variant in a recipe.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "media_type", deny_unknown_fields)]
pub enum ImageOutput {
    #[serde(rename = "image/jpeg")]
    Jpeg {
        quality: u8,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        background: Option<String>,
    },
    #[serde(rename = "image/png")]
    Png,
}
impl ImageOutput {
    #[must_use]
    pub const fn media_type(&self) -> &'static str {
        match self {
            Self::Jpeg { .. } => "image/jpeg",
            Self::Png => "image/png",
        }
    }
}

fn stem(original: &str) -> &str {
    let file = original.rsplit('/').next().unwrap_or(original);
    file.rsplit_once('.')
        .filter(|(stem, _)| !stem.is_empty())
        .map_or(file, |(stem, _)| stem)
}

impl ImageRecipe {
    /// The logical destination for a declared width, even if its output is narrower.
    #[must_use]
    pub fn destination(&self, original: &str, width: u32) -> String {
        let extension = match self.output {
            ImageOutput::Jpeg { .. } => "jpg",
            ImageOutput::Png => "png",
        };
        format!(
            "{}{}-{width}w.{extension}",
            self.destination,
            stem(original)
        )
    }

    fn widths(&self) -> Vec<u32> {
        let mut widths = self.widths.clone();
        widths.sort_unstable();
        widths.dedup();
        widths
    }
}

pub(super) fn check_recipes(config: &Config) -> Result<()> {
    let mut names = BTreeSet::new();
    for recipe in &config.images {
        let name = &recipe.name;
        if name.len() > 128
            || !name.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            || !names.insert(name)
        {
            return Err(invalid(format!(
                "images recipe name {name:?} must be a unique identifier starting with a letter and containing only ASCII letters, digits and underscores"
            )));
        }
        if !recipe.destination.starts_with("assets/")
            || !recipe
                .destination
                .strip_suffix('/')
                .is_some_and(regen_core::portable_path)
        {
            return Err(invalid(format!(
                "images recipe {name:?} destination must be a portable directory prefix under assets/ ending in '/'"
            )));
        }
        if recipe.originals.is_empty() || recipe.originals.len() > 1024 {
            return Err(invalid(format!(
                "images recipe {name:?} lists {} originals; allowed 1 to 1024; add an original or split the originals among recipes",
                recipe.originals.len(),
            )));
        }
        if recipe.widths.is_empty() || recipe.widths.len() > 16 {
            return Err(invalid(format!(
                "images recipe {name:?} lists {} widths; allowed 1 to 16; add or remove widths",
                recipe.widths.len(),
            )));
        }
        if let Some(width) = recipe
            .widths
            .iter()
            .find(|width| !(1..=16_384).contains(*width))
        {
            return Err(invalid(format!(
                "images recipe {name:?} specifies {width} pixels; widths must be 1 to 16384 pixels"
            )));
        }
        if let ImageOutput::Jpeg {
            quality,
            background,
        } = &recipe.output
            && (!(1..=100).contains(quality)
                || background.as_deref().is_some_and(|color| {
                    !color.strip_prefix('#').is_some_and(|hex| {
                        hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit())
                    })
                }))
        {
            return Err(invalid(format!(
                "images recipe {name:?} requires JPEG quality from 1 to 100 and an optional #rrggbb background"
            )));
        }
        let mut stems = BTreeSet::new();
        for original in &recipe.originals {
            if original.len() > 1024 || !regen_core::portable_path(original) {
                return Err(invalid(format!(
                    "images recipe {name:?} original {original:?} must be a portable relative resource name of at most 1024 bytes"
                )));
            }
            if !stems.insert(stem(original).to_ascii_lowercase()) {
                return Err(invalid(format!(
                    "images recipe {name:?} original {original:?} has a duplicate file stem"
                )));
            }
        }
    }
    Ok(())
}

/// Reserve every declared slot, even if the helper does not fill it.
pub(super) fn plan(config: &Config, asset_root: &str, paths: &mut routes::Paths) -> Result<()> {
    for recipe in &config.images {
        let widths = recipe.widths();
        for original in &recipe.originals {
            for &width in &widths {
                let destination = recipe.destination(original, width);
                paths
                    .insert(&place_path(asset_root, &destination))
                    .map_err(|mut error| {
                        error.message = format!(
                            "images recipe {:?} variant {destination}: {}",
                            recipe.name, error.message
                        );
                        error
                    })?;
            }
        }
    }
    Ok(())
}

/// One oriented original and the subset of variant slots actually filled.
#[derive(Clone, Debug)]
pub struct CopiedImage {
    pub original: String,
    pub width: u32,
    pub height: u32,
    /// In ascending effective width.
    pub variants: Vec<CopiedImageVariant>,
}

/// A produced variant, with dimensions from the helper and a host binding.
#[derive(Clone, Debug)]
pub struct CopiedImageVariant {
    /// The declared slot path, before mount and content addressing.
    pub destination: String,
    pub width: u32,
    pub height: u32,
    pub length: u64,
    pub sha256: String,
}

pub(super) struct PlacedRecipe<'a> {
    pub(super) media_type: &'static str,
    pub(super) originals: Vec<PlacedImage<'a>>,
}

pub(super) struct PlacedImage<'a> {
    pub(super) original: &'a CopiedImage,
    pub(super) variants: Vec<(String, &'a CopiedImageVariant)>,
}

fn place_path(asset_root: &str, destination: &str) -> String {
    let tail = destination.strip_prefix("assets/").unwrap_or(destination);
    format!("{asset_root}{tail}")
}

pub(super) fn place<'a>(
    config: &'a Config,
    copied: &'a BTreeMap<String, Vec<CopiedImage>>,
    asset_root: &str,
) -> Result<BTreeMap<&'a str, PlacedRecipe<'a>>> {
    let mut placed = BTreeMap::new();
    // Planning-only callers can supply placeholders for plain copies without deriving images.
    if copied.is_empty() {
        return Ok(placed);
    }
    if copied.len() != config.images.len() {
        return Err(invalid(
            "copied image recipes differ from the configuration",
        ));
    }
    for recipe in &config.images {
        let originals = copied.get(&recipe.name).ok_or_else(|| {
            invalid(format!(
                "missing copied images for recipe {:?}",
                recipe.name
            ))
        })?;
        if originals.len() != recipe.originals.len() {
            return Err(invalid(format!(
                "copied originals differ for images recipe {:?}",
                recipe.name
            )));
        }
        let widths = recipe.widths();
        let mut rows = Vec::with_capacity(originals.len());
        for (original, row) in recipe.originals.iter().zip(originals) {
            let mut slots = widths.iter().copied().scan(0, |previous, declared| {
                let capped = declared.min(row.width);
                if *previous == capped {
                    None
                } else {
                    *previous = capped;
                    Some((declared, capped))
                }
            });
            let mismatch = || {
                invalid(format!(
                    "copied images for {original:?} differ from recipe {:?}",
                    recipe.name
                ))
            };
            if row.original != *original || row.width == 0 || row.height == 0 {
                return Err(mismatch());
            }
            let mut variants = Vec::with_capacity(row.variants.len());
            for variant in &row.variants {
                let (declared, capped) = slots.next().ok_or_else(mismatch)?;
                if variant.destination != recipe.destination(original, declared)
                    || variant.width != capped
                    || variant.height == 0
                {
                    return Err(mismatch());
                }
                variants.push((place_path(asset_root, &variant.destination), variant));
            }
            if slots.next().is_some() {
                return Err(mismatch());
            }
            rows.push(PlacedImage {
                original: row,
                variants,
            });
        }
        placed.insert(
            recipe.name.as_str(),
            PlacedRecipe {
                media_type: recipe.output.media_type(),
                originals: rows,
            },
        );
    }
    Ok(placed)
}
