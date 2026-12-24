// SPDX-License-Identifier: Apache-2.0
//! Agreement with a supplied reference. The measuring host never produces a
//! reference; it refuses one whose stated origin is the candidate, and it says
//! when a reference that equals the output came without any stated origin.
use super::layer;
use super::record::*;
use super::{Bound, clip};
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use std::collections::BTreeMap;

/// What a record says of a reference that the reader of the adapter's own build judged: `independence` and `oracle`.
pub const CORRELATED: &str = "correlated";
/// Where a reference came from, as the caller stated it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    pub kind: String,
    pub origin: Option<String>,
    pub independence: String,
}
impl Origin {
    /// `authored`, `engine:NAME` or `suite:NAME`; absent when the caller stated nothing.
    pub fn parse(stated: Option<&str>) -> Result<Self> {
        let refused = || {
            Error::invalid(
                "reference_origin",
                "a reference produced by the candidate is not a reference; supply authored, engine:NAME or suite:NAME",
            )
        };
        let named = |kind: &str, name: &str| {
            let name = name.trim();
            if name.is_empty() || name.chars().count() > 96 {
                return Err(Error::invalid(
                    "reference_origin",
                    "an engine or suite origin names it in at most 96 characters",
                ));
            }
            if ["candidate", "self", "regen", "regen-formats", "output"]
                .contains(&name.to_ascii_lowercase().as_str())
            {
                return Err(refused());
            }
            Ok(Self {
                kind: kind.to_owned(),
                origin: Some(name.to_owned()),
                independence: "not_stated".to_owned(),
            })
        };
        match stated {
            None => Ok(Self {
                kind: "not_stated".to_owned(),
                origin: None,
                independence: "not_stated".to_owned(),
            }),
            Some("authored") => Ok(Self {
                kind: "authored".to_owned(),
                origin: None,
                independence: "not_stated".to_owned(),
            }),
            Some("candidate" | "self" | "output") => Err(refused()),
            Some(other) => match other.split_once(':') {
                Some(("engine", name)) => named("engine", name),
                Some(("suite", name)) => named("upstream_suite", name),
                _ => Err(Error::invalid(
                    "reference_origin",
                    "--reference-origin requires authored, engine:NAME or suite:NAME",
                )),
            },
        }
    }
    pub fn stated(&self) -> bool {
        self.kind != "not_stated"
    }
    pub fn reference(&self, cases: u64) -> Reference {
        Reference {
            kind: self.kind.clone(),
            origin: self.origin.clone(),
            independence: self.independence.clone(),
            cases,
        }
    }
}
/// Compare one output with its reference and attach the agreement metrics to the record.
pub fn agreement(
    record: &mut Record,
    output: &Bound<'_>,
    reference: &Bound<'_>,
    origin: &Origin,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<()> {
    agreement_in(
        record,
        output,
        reference,
        origin,
        &crate::Context::default(),
        limits,
        cancel,
    )
}
/// [`agreement`] under the resources of the run: the output and the reference are read under them.
pub fn agreement_in(
    record: &mut Record,
    output: &Bound<'_>,
    reference: &Bound<'_>,
    origin: &Origin,
    context: &crate::Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<()> {
    let step = record.id.clone();
    let bytes = output.bytes == reference.bytes;
    let policy = super::step::exact_policy();
    let values = bytes
        || crate::compare_in(
            output.profile,
            output.bytes,
            reference.bytes,
            context,
            &policy,
            limits,
            cancel,
        )?;
    let (found, total, parts) = layer::read(
        reference,
        context,
        false,
        true,
        limits,
        cancel,
        |expected| {
            layer::read(output, context, false, true, limits, cancel, |actual| {
                let (mut found, mut parts, mut matched): (u64, Vec<Part>, BTreeMap<usize, usize>) =
                    (0, Vec::new(), BTreeMap::new());
                let mut counted = vec![false; expected.layer.elements.len()];
                let unread = || {
                    Error::invalid(
                        "measure_reference",
                        "a reference is compared in a format this build reads",
                    )
                };
                let (expected_index, actual_index) = (
                    expected.index.as_ref().ok_or_else(unread)?,
                    actual.index.as_ref().ok_or_else(unread)?,
                );
                let mut differ = |what: &str, side: &layer::Side<'_>, element: usize| {
                    let entry = &side.layer.elements[element];
                    parts.push(Part::state(
                        clip(
                            &format!(
                                "{what}: {} {}",
                                entry.role,
                                if entry.address.is_empty() {
                                    "(root)"
                                } else {
                                    entry.address.as_str()
                                }
                            ),
                            96,
                        ),
                        "fail",
                    ));
                };
                for element in 0..expected.layer.elements.len() {
                    crate::source::check_cancel(cancel)?;
                    let Some(other) = expected_index.corresponding(element, actual_index) else {
                        differ("missing", expected, element);
                        continue;
                    };
                    matched.insert(other, element);
                    if expected.paths[element] != actual.paths[other] {
                        differ("kind differs", expected, element);
                        continue;
                    }
                    if expected.leaf(element)
                        && !expected_index.compare(
                            element,
                            actual_index,
                            other,
                            &policy,
                            false,
                            cancel,
                        )?
                    {
                        differ("value differs", expected, element);
                        continue;
                    }
                    if let Some(slot) = counted.get_mut(element) {
                        *slot = true;
                    }
                    found += 1;
                }
                // A container whose members come in another order fails element agreement and is listed apart.
                for (group, entry) in expected.layer.groups.iter().enumerate() {
                    let places: Vec<usize> = expected
                        .layer
                        .elements
                        .iter()
                        .enumerate()
                        .filter(|(_, element)| {
                            element.group == Some(group as u64) && element.role == "value"
                        })
                        .filter_map(|(element, _)| {
                            expected_index.corresponding(element, actual_index)
                        })
                        .collect();
                    if !places.windows(2).all(|pair| pair[0] < pair[1])
                        && let Some(container) = entry.element
                    {
                        let idx = container as usize;
                        if let Some(slot) = counted.get_mut(idx)
                            && *slot
                        {
                            *slot = false;
                            found = found.saturating_sub(1);
                        }
                        differ("order differs", expected, idx);
                    }
                }
                let mut extra_count: u64 = 0;
                for element in 0..actual.layer.elements.len() {
                    if !matched.contains_key(&element) {
                        extra_count += 1;
                        differ("extra", actual, element);
                    }
                }
                Ok((
                    found,
                    expected.layer.elements.len() as u64 + extra_count,
                    parts,
                ))
            })
        },
    )?;
    let seen = ["output_bytes", "reference_bytes"];
    record.metrics.extend([
        Metric::share("agreement.bytes", u64::from(bytes), 1, "cases")
            .from(&seen)
            .step(&step),
        Metric::share("agreement.values", u64::from(values), 1, "cases")
            .by("comparator")
            .relation(super::laws::value_relation(output.profile))
            .from(&seen)
            .step(&step),
        Metric::share("agreement.elements", found, total, "reference elements")
            .from(&seen)
            .step(&step)
            .parts(parts),
    ]);
    record.inputs.push(Artifact {
        id: reference.artifact.to_owned(),
        label: Some(clip(reference.label, 80)),
        role: "reference".to_owned(),
        profile: Some(reference.profile.id().to_owned()),
        media_type: reference.media_type.to_owned(),
        bytes: reference.bytes.len() as u64,
        sha256: regen_core::sha256(reference.bytes),
    });
    record.reference = Some(origin.reference(1));
    // An adapter of this build wrote the output and the host read the reference with the same format reader:
    // agreement in values and elements is then a correlated judgement, whatever the reference's origin.
    if record.implementation.is_some()
        || record
            .metric("coverage.typed_values")
            .is_some_and(|metric| metric.checked_by == "producer")
    {
        if let Some(reference) = record.reference.as_mut() {
            CORRELATED.clone_into(&mut reference.independence);
        }
        CORRELATED.clone_into(&mut record.measured.oracle);
    }
    // A reference that is the output, byte for byte, with nothing said about where it came from.
    if bytes && !origin.stated() {
        record.caveat("reference_origin_not_stated");
    }
    Ok(())
}
/// Agreement with a reference in a format this build cannot read: the bytes are compared, and nothing else can be.
pub fn agreement_in_bytes(
    record: &mut Record,
    output: &[u8],
    id: &str,
    reference: &[u8],
    media_type: &str,
    profile: &str,
    origin: &Origin,
) {
    let (step, bytes, seen) = (
        record.id.clone(),
        output == reference,
        ["output_bytes", "reference_bytes"],
    );
    let reason =
        format!("this build cannot read {profile}: a reference in it is compared in bytes only");
    record.metrics.extend([
        Metric::share("agreement.bytes", u64::from(bytes), 1, "cases")
            .from(&seen)
            .step(&step),
        Metric::unsupported("agreement.values", &reason)
            .by("comparator")
            .from(&seen)
            .step(&step),
        Metric::unsupported("agreement.elements", &reason)
            .from(&seen)
            .step(&step),
    ]);
    record.inputs.push(Artifact {
        id: id.to_owned(),
        label: Some("Reference".to_owned()),
        role: "reference".to_owned(),
        profile: Some(profile.to_owned()),
        media_type: media_type.to_owned(),
        bytes: reference.len() as u64,
        sha256: regen_core::sha256(reference),
    });
    record.reference = Some(origin.reference(1));
    if bytes && !origin.stated() {
        record.caveat("reference_origin_not_stated");
    }
}
