// SPDX-License-Identifier: Apache-2.0
//! Round-trip, normal-form and repetition laws, evaluated on the bound bytes.
//! A law that holds says these inputs were restored; it is never a statement
//! about the adapter beyond them.
use super::record::*;
use crate::Profile;
use regen_core::{Cancellation, Result, contracts::Limits};

/// The name of the value relation of one profile.
pub fn value_relation(profile: Profile) -> &'static str {
    match profile {
        p if crate::is_foundation(p) => "foundation-values",
        p if crate::is_cert(p) => "cert-values",
        Profile::Json => "json-values",
        Profile::Toml => "toml-values",
        Profile::Yaml => "yaml-values",
        Profile::Jsonl => "jsonl-values",
        Profile::Csv => "csv-values",
        Profile::AsciiDoc => "asciidoc-values",
        Profile::Xml => "xml-values",
        Profile::Xhtml => "xhtml-values",
        Profile::Reqif => "reqif-values",
        Profile::Rst => "rst-values",
        Profile::RstNeeds => "rst-needs-values",
        Profile::NeedsJson => "needs-json-values",
        Profile::SysmlJson => "sysml-json-values",
        Profile::Sysml => "sysml-values",
        p if crate::is_workload(p) => "workload-values",
        _ => "document-values",
    }
}
/// Whether two artifacts of one profile hold equal values: exact number
/// lexemes, member order and string content; syntax and trivia are not compared.
pub fn values_equal(
    profile: Profile,
    left: &[u8],
    right: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<bool> {
    values_equal_in(
        profile,
        left,
        right,
        &crate::Context::default(),
        limits,
        cancel,
    )
}
/// [`values_equal`] under the resources of a run.
pub fn values_equal_in(
    profile: Profile,
    left: &[u8],
    right: &[u8],
    context: &crate::Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<bool> {
    if left == right {
        return Ok(true);
    }
    match profile {
        // The same relation `regen roundtrip` selects by default.
        Profile::Json => Ok(crate::serialize(profile, left, limits, cancel, false)?
            == crate::serialize(profile, right, limits, cancel, false)?),
        _ => crate::compare_in(
            profile,
            left,
            right,
            context,
            &super::step::exact_policy(),
            limits,
            cancel,
        ),
    }
}
/// First affected occurrence under the same ordered, exact-spelling `toml-values` relation.
#[cfg(feature = "toml")]
pub fn toml_value_difference(
    left: &[u8],
    right: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Option<crate::toml::ValueDifference>> {
    if left == right {
        return Ok(None);
    }
    crate::toml::value_difference(left, right, &super::step::exact_policy(), limits, cancel)
}

/// A digest of the value an artifact holds, where the profile has a canonical value form.
pub fn value_sha256(
    profile: Profile,
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Option<String> {
    match profile {
        Profile::Json => crate::serialize(profile, bytes, limits, cancel, false)
            .ok()
            .map(|canonical| regen_core::sha256(&canonical)),
        _ => None,
    }
}
fn law(metric: Metric, step: &str, layers: &[&str], from: &[&str]) -> Metric {
    metric.from(from).step(step).layers(layers)
}
/// One source and what came back for it.
pub struct Trip<'a> {
    pub profile: Profile,
    /// How the parts name the source, for example `input` or `formatted input`.
    pub name: &'a str,
    pub source: &'a [u8],
    /// The inverse applied to the output.
    pub back: &'a [u8],
    /// An earlier form of the same input, compared with the same reconstruction.
    pub original: Option<(&'a str, &'a [u8])>,
}
impl std::fmt::Debug for Trip<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Trip")
            .field("profile", &self.profile)
            .field("source_bytes", &self.source.len())
            .field("back_bytes", &self.back.len())
            .finish_non_exhaustive()
    }
}
/// `G(F(a))` against `a`: stated under the strongest relation that holds, with every relation tried as a part.
/// Returns the metric and the grade: `bytes`, `values` or `none`.
pub fn source_restored(
    trip: &Trip<'_>,
    step: &str,
    layers: &[&str],
    from: &[&str],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<(Metric, &'static str)> {
    source_restored_in(
        trip,
        step,
        layers,
        from,
        &crate::Context::default(),
        limits,
        cancel,
    )
}
/// [`source_restored`] under the resources of a run.
pub fn source_restored_in(
    trip: &Trip<'_>,
    step: &str,
    layers: &[&str],
    from: &[&str],
    context: &crate::Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<(Metric, &'static str)> {
    let relation = value_relation(trip.profile);
    let (bytes, values) = (
        trip.source == trip.back,
        values_equal_in(
            trip.profile,
            trip.source,
            trip.back,
            context,
            limits,
            cancel,
        )?,
    );
    let mut parts = vec![
        Part::state(format!("{}: bytes", trip.name), verdict(bytes)),
        Part::state(format!("{}: {relation}", trip.name), verdict(values)),
    ];
    if let Some((name, original)) = trip.original {
        parts.extend([
            Part::state(
                format!("{name}: {relation}"),
                verdict(values_equal_in(
                    trip.profile,
                    original,
                    trip.back,
                    context,
                    limits,
                    cancel,
                )?),
            ),
            Part::state(format!("{name}: bytes"), verdict(original == trip.back)),
        ]);
    }
    let grade = if bytes {
        "bytes"
    } else if values {
        "values"
    } else {
        "none"
    };
    Ok((
        law(
            Metric::verdict("roundtrip.source_restored", verdict(bytes || values))
                .relation(if bytes { "bytes" } else { relation })
                .by("comparator")
                .parts(parts),
            step,
            layers,
            from,
        ),
        grade,
    ))
}
/// `F(G(b))` against `b`, in bytes.
pub fn target_restored(
    output: &[u8],
    again: &[u8],
    step: &str,
    layers: &[&str],
    from: &[&str],
) -> Metric {
    law(
        Metric::verdict("roundtrip.target_restored", verdict(output == again))
            .relation("bytes")
            .by("comparator"),
        step,
        layers,
        from,
    )
}
pub fn grade(grade: &str, step: &str, from: &[&str]) -> Metric {
    Metric::grade("roundtrip.grade", grade)
        .by("comparator")
        .from(from)
        .step(step)
}
/// `N_target(F(a)) = F(a)`: the adapter writes the target format's own spelling.
pub fn canonical_output(
    profile: Profile,
    output: &[u8],
    step: &str,
    layers: &[&str],
    from: &[&str],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Metric> {
    canonical_output_in(
        profile,
        output,
        step,
        layers,
        from,
        &crate::Context::default(),
        limits,
        cancel,
    )
}
/// [`canonical_output`] under the resources of a run.
#[expect(
    clippy::too_many_arguments,
    reason = "J-INTERFACE: public law signature; each argument is an independent input of the law, as in normalization_in"
)]
pub fn canonical_output_in(
    profile: Profile,
    output: &[u8],
    step: &str,
    layers: &[&str],
    from: &[&str],
    context: &crate::Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Metric> {
    if profile == Profile::Html {
        return Ok(law(
            Metric::unsupported(
                "normalize.canonical_output",
                "the HTML fragment profile has no canonical serialization",
            ),
            step,
            layers,
            from,
        ));
    }
    let again = crate::serialize_in(profile, output, context, limits, cancel, true)?;
    Ok(law(
        Metric::verdict("normalize.canonical_output", verdict(again == output)).relation("bytes"),
        step,
        layers,
        from,
    ))
}
/// The laws of a same-profile step `N`: whether it changed the bytes at all,
/// whether `N(N(a)) = N(a)`, and the strongest relation between input and output.
#[expect(
    clippy::too_many_arguments,
    reason = "J-INTERFACE: public law signature; each argument is an independent input of the law, as in normalization_in"
)]
pub fn normalization(
    profile: Profile,
    source: &[u8],
    output: &[u8],
    step: &str,
    layers: [&str; 2],
    from: &[&str],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<Metric>> {
    normalization_in(
        profile,
        source,
        output,
        step,
        layers,
        from,
        &crate::Context::default(),
        limits,
        cancel,
    )
}
/// [`normalization`] under the resources of a run.
#[expect(
    clippy::too_many_arguments,
    reason = "J-INTERFACE: independent source, target and execution controls on the existing conversion interface"
)]
pub fn normalization_in(
    profile: Profile,
    source: &[u8],
    output: &[u8],
    step: &str,
    layers: [&str; 2],
    from: &[&str],
    context: &crate::Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<Metric>> {
    let again = crate::serialize_in(profile, output, context, limits, cancel, true)?;
    let (bytes, values) = (
        source == output,
        values_equal_in(profile, source, output, context, limits, cancel)?,
    );
    Ok(normalization_results(
        bytes,
        values,
        again == output,
        step,
        layers,
        from,
    ))
}
/// Present the three normalization laws from the observed comparisons.
#[must_use]
pub fn normalization_results(
    bytes: bool,
    values: bool,
    idempotent: bool,
    step: &str,
    layers: [&str; 2],
    from: &[&str],
) -> Vec<Metric> {
    vec![
        law(
            Metric::verdict("fidelity.bytes", verdict(bytes)).relation("bytes"),
            step,
            &layers,
            from,
        ),
        law(
            Metric::verdict("normalize.idempotent", verdict(idempotent)).relation("bytes"),
            step,
            &layers[1..],
            from,
        ),
        grade(
            if bytes {
                "bytes"
            } else if values {
                "values"
            } else {
                "none"
            },
            step,
            from,
        ),
    ]
}
