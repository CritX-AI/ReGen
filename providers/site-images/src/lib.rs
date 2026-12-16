// SPDX-License-Identifier: Apache-2.0
//! Generate responsive images for a site from a recipe of originals, widths
//! and JPEG or PNG output settings. The host runs one batch per invocation
//! and reuses variants by key. Each record lists names, dimensions, media
//! types, byte lengths and SHA-256 digests.
//!
//! This provider runs separately so the [`regen-cli`](https://crates.io/crates/regen-cli)
//! executable can build sites without linking image codecs.
//!
//! - [`recipe`]: the closed, normalized recipe;
//! - [`engine`]: decoding, orientation, Lanczos3 resampling and encoding with
//!   the stated limits;
//! - [`record`]: the record and the key;
//! - [`protocol`]: the helper's side of the executable protocol;
//! - [`descriptor`]: the static descriptor and contract bytes;
//! - [`identity`]: the provider identity, with codec versions.
#![cfg_attr(regen_api_no_source, doc(html_no_source))]

pub mod descriptor;
pub mod engine;
pub mod identity;
mod png_metadata;
pub mod protocol;
pub mod recipe;
pub mod record;
pub mod refusal;
pub mod resample;
pub mod scan;
