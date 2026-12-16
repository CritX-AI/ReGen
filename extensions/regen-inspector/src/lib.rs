// SPDX-License-Identifier: Apache-2.0
//! Bind a generated page to its exact report and select source occurrences.
mod editor;
mod index;
mod inputs;
mod markdown;
mod page;
#[cfg(test)]
mod tests;
mod wire;

pub use editor::{Catalog, read_catalog, source_range};
pub use index::Site;
pub use page::Page;
use sha2::{Digest, Sha256};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

const LIMIT: usize = 32 * 1024 * 1024;

#[derive(Debug)]
pub enum Fault {
    Malformed(serde_json::Error),
    Refusal(&'static str),
}
use Fault::Refusal;
type Result<T, E = Fault> = std::result::Result<T, E>;

impl From<serde_json::Error> for Fault {
    fn from(error: serde_json::Error) -> Self {
        Self::Malformed(error)
    }
}
impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            // Serde's description may quote an entire input field.
            Self::Malformed(error) => write!(
                f,
                "Malformed metadata at line {}, column {}. Rebuild the report with complete evidence.",
                error.line(),
                error.column()
            ),
            Self::Refusal(message) => f.write_str(message),
        }
    }
}
impl std::error::Error for Fault {}

#[cfg(target_arch = "wasm32")]
impl From<Fault> for JsValue {
    fn from(error: Fault) -> Self {
        JsError::new(&error.to_string()).into()
    }
}

fn require(ok: bool, message: &'static str) -> Result<()> {
    if ok { Ok(()) } else { Err(Refusal(message)) }
}

fn hash(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
#[must_use]
pub fn byte_limit() -> usize {
    LIMIT
}

/// Only an upward path to the fixed index is a native marker locator.
/// # Errors
/// Refuses malformed or duplicate loaded-generation markers.
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn marker(comment: &str, duplicate: bool) -> Result<String> {
    let error = Refusal("Malformed or ambiguous loaded-generation marker");
    let (binding, path) = comment
        .strip_prefix("regen-source-binding/1 ")
        .and_then(|value| value.split_once(' '))
        .ok_or(error)?;
    require(
        !duplicate
            && wire::digest(binding)
            && path.len() <= 8192
            && path.trim_start_matches("../") == "regen-site.json",
        "Malformed or ambiguous loaded-generation marker",
    )?;
    Ok(path.to_owned())
}
