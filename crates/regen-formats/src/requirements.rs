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
/// The view the input check of a plain conversion built ([`check`]), held in the run's [`crate::Handoff`] until
/// the conversion of the same artifact takes it ([`validated`]): the artifact is read into one view, which is
/// validated and converted. It is dropped with the run's slot at the latest.
pub(crate) struct Validated {
    profile: Profile,
    artifact: String,
    resources: [Option<Vec<u8>>; 3],
    limits: Vec<u8>,
    view: Option<view::View>,
}
impl Drop for Validated {
    fn drop(&mut self) {
        #[cfg(debug_assertions)]
        KEPT.set(KEPT.get() - 1);
    }
}
#[cfg(debug_assertions)]
std::thread_local! {
    static KEPT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static HANDED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}
/// Test support, absent from release builds: the validated views alive on this thread now.
#[cfg(debug_assertions)]
#[doc(hidden)]
#[must_use]
pub fn kept_views() -> u64 {
    KEPT.get()
}
/// Test support, absent from release builds: the validated views a conversion on this thread has taken so far.
#[cfg(debug_assertions)]
#[doc(hidden)]
#[must_use]
pub fn handed_views() -> u64 {
    HANDED.get()
}
/// What a view read under `context` and `limits` depends on beside the artifact: the three resources and the limits.
fn resources<'c>(context: &Context<'c>) -> [Option<&'c [u8]>; 3] {
    [context.needs_configuration, context.mapping, context.loss]
}
fn limits_key(limits: &Limits) -> Vec<u8> {
    serde_json::to_vec(limits).unwrap_or_default()
}
/// Check an artifact of a requirements profile as a plain conversion does ([`crate::check`]): it is read into its
/// view, which accepts and refuses exactly what [`to_view`] does. Where the context hands on ([`crate::Handed`]),
/// the view is left in the run's slot until the conversion of the same artifact under the same resources and
/// limits takes it, or the next check replaces it.
///
/// # Errors
///
/// As [`to_view`]: the profile is not installed, the artifact is malformed, or one of the reader's limits is exceeded.
pub fn check(
    profile: Profile,
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<()> {
    if let Some(handed) = context.handoff {
        handed.slot.kept.replace(None);
    }
    let view = to_view(profile, bytes, context, limits, cancel)?;
    // `rst` is `rst-needs` read without a configuration: one view under the resources it reads.
    let (profile, context) = (
        if profile == Profile::Rst {
            Profile::RstNeeds
        } else {
            profile
        },
        &scoped(profile, context),
    );
    // A conversion that records what it excludes reads its source itself.
    if context.excluded.is_none() {
        keep(profile, bytes, context, limits, view);
    }
    Ok(())
}
/// Leave `view` of the artifact `context` hands on in the run's slot, replacing what it held; nothing without a slot.
fn keep(profile: Profile, bytes: &[u8], context: &Context<'_>, limits: &Limits, view: view::View) {
    let Some(handed) = context.handoff.filter(|h| h.matches(bytes)) else {
        return;
    };
    #[cfg(debug_assertions)]
    KEPT.set(KEPT.get() + 1);
    handed.slot.kept.replace(Some(Validated {
        profile,
        artifact: handed.digest().into_owned(),
        resources: resources(context).map(|resource| resource.map(<[u8]>::to_vec)),
        limits: limits_key(limits),
        view: Some(view),
    }));
}
/// The view [`check`] built of the same artifact, read under the same resources and limits, if the run's slot still
/// holds it. Taking it releases it, whether it is the one asked for or not.
pub(crate) fn validated(
    profile: Profile,
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
) -> Option<view::View> {
    // Consume even a mismatched slot so the old view cannot outlive this attempt.
    let handed = context.handoff?;
    let mut kept = handed.slot.kept.take()?;
    let taken = context.excluded.is_none()
        && kept.profile == profile
        && handed.matches(bytes)
        && kept.artifact == handed.digest()
        && kept
            .resources
            .iter()
            .map(Option::as_deref)
            .eq(resources(context))
        && kept.limits == limits_key(limits);
    if !taken {
        return None;
    }
    #[cfg(debug_assertions)]
    HANDED.set(HANDED.get() + 1);
    kept.view.take()
}
impl crate::Handed<'_> {
    fn matches(self, bytes: &[u8]) -> bool {
        std::ptr::eq(self.bytes, bytes) || self.bytes == bytes
    }
    fn digest(&self) -> std::borrow::Cow<'_, str> {
        self.verified.map_or_else(
            || std::borrow::Cow::Owned(regen_core::sha256(self.bytes)),
            std::borrow::Cow::Borrowed,
        )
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

#[cfg(all(test, debug_assertions))]
mod handoff_tests {
    use super::*;

    /// What a check leaves in the run's slot is taken once by the conversion of the same artifact under the same
    /// limits; a conversion of another artifact releases it without taking it, and nothing stays held.
    #[test]
    fn a_kept_view_is_handed_on_once_and_released() {
        let limits = crate::source::RunPath::Plain.limits(&Limits::bounded());
        let slot = crate::Handoff::default();
        let handed = |bytes| Context {
            handoff: Some(slot.bind(bytes)),
            ..Context::default()
        };
        let (kept, taken) = (kept_views(), handed_views());
        keep(
            Profile::Reqif,
            b"a",
            &Context::default(),
            &limits,
            view::View::default(),
        );
        assert_eq!(kept_views(), kept);
        keep(
            Profile::Reqif,
            b"a",
            &handed(b"a"),
            &limits,
            view::View::default(),
        );
        assert_eq!(kept_views(), kept + 1);
        assert!(validated(Profile::Reqif, b"a", &handed(b"a"), &limits).is_some());
        assert_eq!((kept_views(), handed_views()), (kept, taken + 1));
        keep(
            Profile::Reqif,
            b"a",
            &handed(b"a"),
            &limits,
            view::View::default(),
        );
        assert!(validated(Profile::Reqif, b"b", &handed(b"a"), &limits).is_none());
        assert!(validated(Profile::Reqif, b"a", &handed(b"a"), &limits).is_none());
        assert_eq!((kept_views(), handed_views()), (kept, taken + 1));
    }
}
