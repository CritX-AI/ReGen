// SPDX-License-Identifier: Apache-2.0
//! The recipe: a closed, versioned description of which variants to make.
//!
//! Accepted form (`regen.site-images.recipe/1`, schema `contracts/recipe.schema.json`):
//!
//! ```json
//! {"format": "regen.site-images.recipe/1", "name": "gallery",
//!  "originals": ["photos/a.jpg", "photos/b.jpg"],
//!  "widths": [1440, 480, 960, 960],
//!  "output": {"type": "image/jpeg", "quality": 85, "background": null},
//!  "on_failure": "refuse_original"}
//! ```
//!
//! Normalization: widths are sorted ascending and repeated widths removed;
//! `background` is absent or `null` for "none", otherwise `#rrggbb` in lower
//! case; `on_failure` absent means `refuse_original`; PNG output has no
//! quality and no background. The normalized bytes are compact JSON with the
//! keys in the order above, so two recipes that mean the same have the same
//! bytes. Their SHA-256 is the recipe's identity. The part that decides a
//! variant's bytes (widths and output) has its own normalized bytes, the
//! variant specification, which is what a key binds.
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::refusal::Refusal;

pub const RECIPE_FORMAT: &str = "regen.site-images.recipe/1";
pub const SPEC_FORMAT: &str = "regen.site-images.variants/1";
/// At most this many widths in one recipe.
pub const MAX_WIDTHS: usize = 16;
/// Widths are whole pixels from 1 to this value.
pub const MAX_WIDTH: u32 = 16_384;
/// At most this many originals in one recipe; one helper invocation also
/// stays within the host's 1,024 declared outputs (see `crate::protocol`).
pub const MAX_ORIGINALS: usize = 1024;
/// Longest logical name of an original, in bytes.
pub const MAX_NAME_BYTES: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    Jpeg {
        quality: u8,
        background: Option<[u8; 3]>,
    },
    Png,
}
impl Output {
    #[must_use]
    pub fn media_type(self) -> &'static str {
        match self {
            Self::Jpeg { .. } => "image/jpeg",
            Self::Png => "image/png",
        }
    }
    #[must_use]
    pub fn extension(self) -> &'static str {
        match self {
            Self::Jpeg { .. } => "jpg",
            Self::Png => "png",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnFailure {
    /// A refused original is listed with its refusal; the others are made.
    RefuseOriginal,
    /// The first refused original ends the batch without a result.
    FailBatch,
}

/// What decides a variant's bytes: the sorted, distinct widths and the output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VariantSpec {
    pub widths: Vec<u32>,
    pub output: Output,
}
impl VariantSpec {
    /// Normalized bytes of the variant specification.
    #[must_use]
    pub fn normalized(&self) -> Vec<u8> {
        let mut value = Map::new();
        value.insert("format".into(), SPEC_FORMAT.into());
        value.insert("widths".into(), self.widths.as_slice().into());
        value.insert("output".into(), output_value(self.output));
        Value::Object(value).to_string().into_bytes()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recipe {
    pub name: String,
    pub originals: Vec<String>,
    pub spec: VariantSpec,
    pub on_failure: OnFailure,
}

fn output_value(output: Output) -> Value {
    let mut value = Map::new();
    value.insert("type".into(), output.media_type().into());
    if let Output::Jpeg {
        quality,
        background,
    } = output
    {
        value.insert("quality".into(), quality.into());
        value.insert(
            "background".into(),
            background.map_or(Value::Null, |[r, g, b]| {
                format!("#{r:02x}{g:02x}{b:02x}").into()
            }),
        );
    }
    Value::Object(value)
}

fn invalid(message: impl Into<String>) -> Refusal {
    Refusal::recipe(message)
}

fn closed<'a>(
    value: &'a Value,
    what: &str,
    allowed: &[&str],
) -> Result<&'a Map<String, Value>, Refusal> {
    let object = value
        .as_object()
        .ok_or_else(|| invalid(format!("{what} must be a JSON object")))?;
    if let Some(key) = object.keys().find(|key| !allowed.contains(&key.as_str())) {
        return Err(invalid(format!(
            "{what} has the unknown field {key:?}; allowed are {allowed:?}"
        )));
    }
    Ok(object)
}

/// A logical name: portable relative path of ASCII letters, digits and
/// `._@+-`, parts separated by `/`, no empty, `.` or `..` part.
#[must_use]
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME_BYTES
        && name.split('/').all(|part| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._@+-".contains(&b))
        })
}

fn background(text: &str) -> Option<[u8; 3]> {
    let hex = text.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let channel = |at: usize| u8::from_str_radix(hex.get(at..at + 2)?, 16).ok();
    Some([channel(0)?, channel(2)?, channel(4)?])
}

impl Recipe {
    /// Parse and normalize a recipe document.
    ///
    /// # Errors
    /// A refusal naming the first field that is not part of the closed form.
    pub fn from_json(bytes: &[u8]) -> Result<Self, Refusal> {
        let value: Value = serde_json::from_slice(bytes)
            .map_err(|error| invalid(format!("the recipe is not JSON: {error}")))?;
        Self::from_value(&value)
    }

    /// # Errors
    /// See [`Recipe::from_json`].
    pub fn from_value(value: &Value) -> Result<Self, Refusal> {
        let object = closed(
            value,
            "the recipe",
            &[
                "format",
                "name",
                "originals",
                "widths",
                "output",
                "on_failure",
            ],
        )?;
        if object.get("format").and_then(Value::as_str) != Some(RECIPE_FORMAT) {
            return Err(invalid(format!("\"format\" must be {RECIPE_FORMAT:?}")));
        }
        let name = object
            .get("name")
            .and_then(Value::as_str)
            .filter(|name| crate::protocol::valid_id(name))
            .ok_or_else(|| {
                invalid("\"name\" must be 1 to 128 letters, digits and ._:/- starting with a letter or digit")
            })?
            .to_owned();
        let listed = object
            .get("originals")
            .and_then(Value::as_array)
            .ok_or_else(|| invalid("\"originals\" must be a list of logical names"))?;
        if listed.is_empty() || listed.len() > MAX_ORIGINALS {
            return Err(invalid(format!(
                "\"originals\" lists {} names; a recipe takes 1 to {MAX_ORIGINALS}",
                listed.len()
            )));
        }
        let mut originals = Vec::with_capacity(listed.len());
        for entry in listed {
            let name = entry
                .as_str()
                .filter(|name| valid_name(name))
                .ok_or_else(|| {
                    invalid(format!(
                        "{entry} is not a logical name: a relative path of letters, digits and ._@+- in parts separated by /"
                    ))
                })?;
            if originals.iter().any(|seen: &String| seen == name) {
                return Err(invalid(format!(
                    "{name:?} is listed twice in \"originals\""
                )));
            }
            originals.push(name.to_owned());
        }
        let listed = object
            .get("widths")
            .and_then(Value::as_array)
            .ok_or_else(|| invalid("\"widths\" must be a list of whole pixel widths"))?;
        if listed.is_empty() || listed.len() > MAX_WIDTHS {
            return Err(invalid(format!(
                "\"widths\" lists {} values; a recipe takes 1 to {MAX_WIDTHS}",
                listed.len()
            )));
        }
        let mut widths = Vec::with_capacity(listed.len());
        for entry in listed {
            let width = entry
                .as_u64()
                .and_then(|width| u32::try_from(width).ok())
                .filter(|width| (1..=MAX_WIDTH).contains(width))
                .ok_or_else(|| {
                    invalid(format!(
                        "width {entry} is not a whole number of pixels from 1 to {MAX_WIDTH}"
                    ))
                })?;
            widths.push(width);
        }
        widths.sort_unstable();
        widths.dedup();
        let output = Self::output(
            object
                .get("output")
                .ok_or_else(|| invalid("\"output\" is missing"))?,
        )?;
        let on_failure = match object.get("on_failure") {
            None => OnFailure::RefuseOriginal,
            Some(value) => match value.as_str() {
                Some("refuse_original") => OnFailure::RefuseOriginal,
                Some("fail_batch") => OnFailure::FailBatch,
                _ => {
                    return Err(invalid(
                        "\"on_failure\" must be \"refuse_original\" or \"fail_batch\"",
                    ));
                }
            },
        };
        Ok(Self {
            name,
            originals,
            spec: VariantSpec { widths, output },
            on_failure,
        })
    }

    fn output(value: &Value) -> Result<Output, Refusal> {
        let object = closed(value, "\"output\"", &["type", "quality", "background"])?;
        match object.get("type").and_then(Value::as_str) {
            Some("image/jpeg") => {
                let quality = object
                    .get("quality")
                    .and_then(Value::as_u64)
                    .and_then(|quality| u8::try_from(quality).ok())
                    .filter(|quality| (1..=100).contains(quality))
                    .ok_or_else(|| {
                        invalid("JPEG output needs \"quality\", a whole number from 1 to 100")
                    })?;
                let background = match object.get("background") {
                    None | Some(Value::Null) => None,
                    Some(value) => Some(value.as_str().and_then(background).ok_or_else(|| {
                        invalid("\"background\" must be null or a colour written #rrggbb")
                    })?),
                };
                Ok(Output::Jpeg {
                    quality,
                    background,
                })
            }
            Some("image/png") => {
                if object.contains_key("quality") || object.contains_key("background") {
                    return Err(invalid(
                        "PNG output is lossless and keeps transparency: it takes no \"quality\" and no \"background\"",
                    ));
                }
                Ok(Output::Png)
            }
            _ => Err(invalid(
                "\"output\".\"type\" must be \"image/jpeg\" or \"image/png\"",
            )),
        }
    }

    /// Normalized recipe bytes.
    #[must_use]
    pub fn normalized(&self) -> Vec<u8> {
        let mut value = Map::new();
        value.insert("format".into(), RECIPE_FORMAT.into());
        value.insert("name".into(), self.name.clone().into());
        value.insert("originals".into(), self.originals.as_slice().into());
        value.insert("widths".into(), self.spec.widths.as_slice().into());
        value.insert("output".into(), output_value(self.spec.output));
        value.insert(
            "on_failure".into(),
            match self.on_failure {
                OnFailure::RefuseOriginal => "refuse_original",
                OnFailure::FailBatch => "fail_batch",
            }
            .into(),
        );
        Value::Object(value).to_string().into_bytes()
    }

    /// SHA-256 of the normalized recipe bytes.
    #[must_use]
    pub fn sha256(&self) -> String {
        hex(&Sha256::digest(self.normalized()))
    }

    /// The logical name of one variant: the original's name, `-`, the width,
    /// `w.` and the output's extension, as in `photos/a.jpg-480w.jpg`.
    #[must_use]
    pub fn variant_name(&self, original: &str, width: u32) -> String {
        format!("{original}-{width}w.{}", self.spec.output.extension())
    }
}

/// Lowercase hexadecimal.
#[must_use]
pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}
