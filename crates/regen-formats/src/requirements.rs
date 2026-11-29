// SPDX-License-Identifier: Apache-2.0
//! The requirements formats: ReqIF, reStructuredText with Sphinx-Needs, `needs.json` and SysML v2.
//!
//! Each profile reads its file into one [`view::View`]: items by identifier, links by type, source and
//! target, documents with an outline. What only one format has is residue under a member named after
//! it. The `/1` contracts may change and lie in `contracts/requirements/`: the view, the two
//! mappings, the loss selection, the conversion modes, the four format models and the rule tables.
//!
//! Work packages. The contract package owns this file, `view.rs`, `kinds.rs`, `tree.rs` and `json.rs`. A format package owns
//! its module (`crate::reqif` with `crate::xml`; `crate::rst`, `crate::needs_config`,
//! `crate::id_pattern`, `crate::needs_json`; `crate::sysml`) and implements [`view::Format`] there. The
//! conversions package owns `mapping.rs`, `loss.rs` and `convert.rs`. No package edits another's file.
// Without a format feature the dispatch below has no arm to evaluate its arguments in.
#![cfg_attr(
    not(any(feature = "reqif", feature = "rst", feature = "sysml")),
    allow(unused_variables, unused_imports, dead_code)
)]
pub mod convert;
pub mod json;
pub mod kinds;
pub mod loss;
pub mod mapping;
pub mod tree;
pub mod view;
use crate::{Context, Profile, source::Inventory};
use regen_core::{
    Cancellation, Result,
    contracts::{EquivalencePolicy, Limits, UnitRef},
};
use view::Format;

pub use crate::{
    REQUIREMENTS_CONVERSIONS as CONVERSIONS, REQUIREMENTS_MODES as MODES, RESOURCE_ROLES,
};

/// Evaluate `$body` with `$format` naming the type that implements a requirements profile.
macro_rules! with_format {
    ($profile:expr, $format:ident => $body:expr, $otherwise:expr) => {
        match $profile {
            #[cfg(feature = "reqif")]
            Profile::Reqif => {
                type $format = crate::reqif::Reqif;
                $body
            }
            #[cfg(feature = "rst")]
            Profile::Rst | Profile::RstNeeds => {
                type $format = crate::rst::RstNeeds;
                $body
            }
            #[cfg(feature = "rst")]
            Profile::NeedsJson => {
                type $format = crate::needs_json::NeedsJson;
                $body
            }
            #[cfg(feature = "sysml-json")]
            Profile::SysmlJson => {
                type $format = crate::sysml_json::SysmlJson;
                $body
            }
            #[cfg(feature = "sysml")]
            Profile::Sysml => {
                type $format = crate::sysml::Sysml;
                $body
            }
            _ => $otherwise,
        }
    };
}
fn absent<T>() -> Result<T> {
    Err(crate::source::unsupported(
        "format_feature",
        "format is not installed",
        0,
    ))
}
/// Whether a profile is one of the requirements formats, installed or not.
pub fn is(profile: Profile) -> bool {
    crate::is_requirements(profile)
}
/// Whether the profile's package has implemented it in this build.
pub fn implemented(profile: Profile) -> bool {
    with_format!(profile, F => <F as Format>::IMPLEMENTED, false)
}
/// The format's command name: `reqif`, `rst-needs` (also for `rst`), `needs-json`, `sysml`.
pub fn name(profile: Profile) -> Option<&'static str> {
    with_format!(profile, F => Some(<F as Format>::NAME), None)
}
/// The profile's statement of what it validates, where it carries opaque units it does not check ([`Format::VALIDITY`]).
pub fn validity(profile: Profile) -> Option<&'static str> {
    with_format!(profile, F => Some(<F as Format>::VALIDITY).filter(|text| !text.is_empty()), None)
}
/// The frozen kinds of the profile's format model.
pub fn kinds(profile: Profile) -> Option<&'static [(&'static str, &'static str)]> {
    with_format!(profile, F => Some(<F as Format>::KINDS), None)
}
/// The resources a profile reads: `rst` is `rst-needs` with an empty configuration, whatever the run binds.
fn scoped<'a>(profile: Profile, context: &Context<'a>) -> Context<'a> {
    if profile == Profile::Rst {
        Context {
            needs_configuration: None,
            ..*context
        }
    } else {
        *context
    }
}
/// Read an artifact of a requirements profile into the view.
pub fn to_view(
    profile: Profile,
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<view::View> {
    with_format!(profile, F => <F as Format>::to_view(bytes, &scoped(profile, context), limits, cancel), absent())
}
/// Write a view in a requirements profile's canonical spelling.
pub fn from_view(
    profile: Profile,
    view: &view::View,
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    with_format!(profile, F => <F as Format>::from_view(view, &scoped(profile, context), limits, cancel), absent())
}
pub(crate) fn serialize(
    profile: Profile,
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    with_format!(profile, F => <F as Format>::serialize(bytes, &scoped(profile, context), limits, cancel), absent())
}
pub(crate) fn compare(
    profile: Profile,
    left: &[u8],
    right: &[u8],
    context: &Context<'_>,
    policy: &EquivalencePolicy<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<bool> {
    with_format!(profile, F => <F as Format>::compare(left, right, &scoped(profile, context), policy, limits, cancel), absent())
}
/// The format's lexical leaves and syntax units. Its typed values are the tree of its view, emitted
/// by the caller; a typed-value unit emitted by the format itself is refused (`semantic_tree`).
pub(crate) fn source_inventory<F: FnMut(&UnitRef<'_>) -> Result<()>>(
    profile: Profile,
    bytes: &[u8],
    context: &Context<'_>,
    inventory: &mut Inventory<'_, F>,
) -> Result<()> {
    // A requirements artifact is mostly markup: its leaves and syntax units are recorded as groups with exact counts.
    inventory.typed_values(false);
    let result = inventory.grouped(|inventory| with_format!(profile, T => <T as Format>::source_inventory(bytes, &scoped(profile, context), inventory), absent()));
    inventory.typed_values(true);
    result
}
/// The typed-value tree of an artifact: its view under the profile's format model.
pub fn tree(
    profile: Profile,
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<tree::Tree> {
    let kinds = kinds(profile).ok_or_else(|| {
        crate::source::unsupported("format_feature", "format is not installed", 0)
    })?;
    tree::Tree::of(
        &to_view(profile, bytes, context, limits, cancel)?,
        kinds,
        limits.units,
    )
}
/// One conversion of the requirements formats. The JSON pair of a format is its view as JSON
/// ([`Format::to_json`], [`Format::from_json`]); every other mode is [`convert::run`]'s.
pub fn conversion(
    mode: &str,
    source: Profile,
    target: Profile,
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    if target == Profile::Json
        && name(source).is_some_and(|name| mode.strip_prefix(name) == Some("-to-json-checked"))
    {
        return with_format!(source, F => <F as Format>::to_json(bytes, &scoped(source, context), limits, cancel), absent());
    }
    if source == Profile::Json
        && name(target).is_some_and(|name| {
            mode.strip_prefix("json-to-")
                .and_then(|rest| rest.strip_suffix("-checked"))
                == Some(name)
        })
    {
        return with_format!(target, F => <F as Format>::from_json(bytes, &scoped(target, context), limits, cancel), absent());
    }
    // A conversion the target's own package implements; every other one is the conversions package's.
    if let Some(result) = with_format!(target, F => <F as Format>::convert_into(mode, source, bytes, &scoped(target, context), limits, cancel), None)
    {
        return result;
    }
    convert::run(mode, source, target, bytes, context, limits, cancel)
}

/// The rule tables of every conversion a format or conversions package has registered, in a fixed
/// order. Empty until a package implements one: a table is listed only beside its conversion.
pub fn tables() -> Vec<&'static crate::rules::Adapter> {
    #[allow(unused_imports)]
    use view::Format;
    #[allow(unused_mut)]
    let mut all: Vec<&'static crate::rules::Adapter> = Vec::new();
    #[cfg(feature = "reqif")]
    all.extend_from_slice(crate::reqif::Reqif::tables());
    #[cfg(feature = "rst")]
    all.extend_from_slice(crate::rst::RstNeeds::tables());
    #[cfg(feature = "rst")]
    all.extend_from_slice(crate::needs_json::NeedsJson::tables());
    #[cfg(feature = "sysml")]
    all.extend_from_slice(crate::sysml::Sysml::tables());
    #[cfg(feature = "sysml-json")]
    all.extend_from_slice(crate::sysml_json::SysmlJson::tables());
    all.extend_from_slice(convert::tables());
    all
}
