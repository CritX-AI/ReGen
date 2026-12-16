// SPDX-License-Identifier: Apache-2.0
//! Count and retained-memory accounting shared by site planning and the host.
use crate::{
    Error, Result, capacity,
    contracts::{ArtifactRef, Limits},
};

pub const DECLARATION_ENTRY_BYTES: u64 = 2048;
pub const MAX_PATH_BYTES: u64 = 4096;

// The site contract carries the generated count separately. The resource and
// artifact populations each reserve room for the same two independent groups
// (sources and copies), plus controls. Older library limits use one file count.
const fn split_population(limits: &Limits) -> bool {
    limits.resources > capacity::RESERVE || limits.artifacts > capacity::RESERVE
}

#[must_use]
pub const fn source_count(limits: &Limits) -> u64 {
    let population = min(limits.resources, limits.artifacts);
    if split_population(limits) {
        population.saturating_sub(capacity::RESERVE) / 2
    } else {
        population
    }
}

#[must_use]
pub const fn copy_count(limits: &Limits) -> u64 {
    if split_population(limits) {
        source_count(limits)
    } else {
        limits.outputs
    }
}

#[must_use]
pub const fn control_count(limits: &Limits) -> u64 {
    if split_population(limits) {
        capacity::RESERVE
    } else {
        // Legacy limits count controls in the shared installed-file ceiling.
        min(limits.outputs, capacity::RESERVE)
    }
}

#[must_use]
pub const fn installed_count(limits: &Limits) -> u64 {
    if split_population(limits) {
        limits
            .outputs
            .saturating_add(copy_count(limits))
            .saturating_add(capacity::RESERVE)
    } else {
        limits.outputs
    }
}

// Complete evidence has its own budget. Extra working memory follows the
// generated population, not the number of bytes of evidence a site retains.
#[must_use]
pub const fn site_memory_bytes(generated: u64) -> u64 {
    generated.saturating_mul(64 * 1024)
}

const fn min(a: u64, b: u64) -> u64 {
    if a < b { a } else { b }
}

const fn max(a: u64, b: u64) -> u64 {
    if a > b { a } else { b }
}

#[must_use]
pub const fn declaration_table_bytes(limits: &Limits) -> u64 {
    limits.outputs.saturating_mul(DECLARATION_ENTRY_BYTES + 1)
}

// Per-entry allocator allowances cover allocation headers and alignment plus
// collection slack (vacant B-tree slots or unused capacity of growing Vecs).
// Callers supply any heap capacities not included in the inline representation.
#[must_use]
pub const fn tree_entry_charge(fixed: u64, strings: u64) -> u64 {
    fixed.saturating_add(strings).saturating_add(128)
}

#[must_use]
pub const fn payload_handle_charge(fixed: u64, strings: u64) -> u64 {
    fixed.saturating_add(strings).saturating_add(64)
}

#[must_use]
pub const fn declaration_charge(fixed: u64, strings: u64) -> u64 {
    fixed.saturating_add(strings).saturating_add(64)
}

#[must_use]
pub const fn copy_receipt_charge(fixed: u64, strings: u64) -> u64 {
    fixed.saturating_add(strings).saturating_add(96)
}

#[must_use]
pub const fn snapshot_entry_charge(fixed: u64, strings: u64) -> u64 {
    fixed.saturating_add(strings).saturating_add(96)
}

pub fn artifact_strings(artifact: &ArtifactRef<'_>) -> u64 {
    (artifact.id.0.len()
        + artifact.role.0.len()
        + artifact.media_type.len()
        + artifact.sha256.0.len()
        + artifact.profile.id.0.len()
        + artifact.profile.version.0.len()
        + artifact.profile.sha256.0.len()
        + artifact.display_name.map_or(0, str::len)) as u64
}

#[must_use]
pub const fn snapshot_share(limits: &Limits) -> u64 {
    limits.memory_bytes / 8
}

#[must_use]
pub const fn route_charge(fixed: u64, strings: u64) -> u64 {
    fixed.saturating_add(strings).saturating_add(96)
}

#[must_use]
pub const fn tree_share(limits: &Limits) -> u64 {
    limits.memory_bytes / 4
}

#[must_use]
pub const fn payload_handle_share(limits: &Limits) -> u64 {
    limits.memory_bytes / 8
}

#[must_use]
pub const fn declaration_share(limits: &Limits) -> u64 {
    limits.memory_bytes / 8
}

#[must_use]
pub const fn copy_receipt_share(limits: &Limits) -> u64 {
    limits.memory_bytes / 4
}

#[must_use]
pub const fn route_share(limits: &Limits) -> u64 {
    limits.memory_bytes / 16
}

#[must_use]
pub const fn fragment_parse_bytes(limits: &Limits) -> u64 {
    limits.memory_bytes / 8
}

#[must_use]
pub const fn configuration_bytes(limits: &Limits) -> u64 {
    let scaled = if split_population(limits) {
        installed_count(limits).saturating_mul(512)
    } else {
        0
    };
    min(max(limits.control_bytes, scaled), limits.memory_bytes / 16)
}

#[must_use]
pub const fn configuration_parse_bytes(limits: &Limits) -> u64 {
    if split_population(limits) {
        limits.memory_bytes / 4
    } else {
        limits.memory_bytes / 64
    }
}

/// Captured source payloads have a separate budget from closure metadata.
#[must_use]
pub const fn captured_source_bytes(limits: &Limits) -> u64 {
    min(limits.input_resource_bytes, limits.memory_bytes / 8)
}

/// Resource closure metadata is serialized into a hasher, not retained as JSON.
#[must_use]
pub const fn resource_closure_bytes(limits: &Limits) -> u64 {
    let scaled = if split_population(limits) {
        limits.resources.saturating_mul(768)
    } else {
        0
    };
    min(max(limits.control_bytes, scaled), limits.memory_bytes / 8)
}

#[must_use]
pub const fn plan_bytes(limits: &Limits) -> u64 {
    let scaled = if split_population(limits) {
        resource_closure_bytes(limits)
            .saturating_add(limits.artifacts.saturating_mul(384))
            .saturating_add(limits.outputs.saturating_mul(256))
    } else {
        0
    };
    min(max(limits.control_bytes, scaled), limits.memory_bytes / 8)
}

#[must_use]
pub const fn journal_bytes(limits: &Limits) -> u64 {
    if split_population(limits) {
        min(
            installed_count(limits).saturating_mul(2048),
            limits.memory_bytes / 8,
        )
    } else {
        min(limits.report_bytes, limits.memory_bytes / 16)
    }
}

/// Node/port indices, artifact/resource lookup tables, and adjacency lists.
/// The formula uses actual admitted populations, including repeated references
/// across nodes; a large contract does not reserve a large graph up front.
#[must_use]
pub const fn dag_admission_charge(
    nodes: u64,
    artifacts: u64,
    resources: u64,
    ports: u64,
    edges: u64,
) -> u64 {
    nodes
        .saturating_mul(1024)
        .saturating_add(artifacts.saturating_mul(576))
        .saturating_add(resources.saturating_mul(576))
        .saturating_add(ports.saturating_mul(128))
        .saturating_add(edges.saturating_mul(64))
}

/// Refuse a population above the ceiling selected by `allowed`.
///
/// # Errors
/// The observed count exceeds the selected ceiling.
pub fn admit_count(
    what: &str,
    observed: u64,
    limits: &Limits,
    allowed: impl Fn(&Limits) -> u64,
) -> Result<()> {
    let maximum = allowed(limits);
    if observed > maximum {
        return Err(limit_error(what, observed, maximum, limits, |candidate| {
            observed <= allowed(candidate)
        }));
    }
    Ok(())
}

/// JSON values and object keys in both inventories and the move table.
#[must_use]
pub const fn journal_units(limits: &Limits) -> u64 {
    if split_population(limits) {
        max(limits.units, installed_count(limits).saturating_mul(128))
    } else {
        limits.units
    }
}

#[must_use]
pub const fn journal_unit_charge(limits: &Limits) -> u64 {
    if split_population(limits) { 24 } else { 256 }
}

#[must_use]
pub const fn dag_admission_share(limits: &Limits) -> u64 {
    limits.memory_bytes / 4
}

pub fn limit_error(
    what: &str,
    observed: u64,
    allowed: u64,
    limits: &Limits,
    admits: impl Fn(&Limits) -> bool,
) -> Error {
    Error::limit(format!(
        "{what}: observed {observed}, allowed {allowed}; reduce this quantity or select a capacity that admits it: {}",
        capacity::admitting(limits, admits)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ArtifactStorage, BindingStorage, capacity::SiteCapacity, contracts::Disposition};

    #[test]
    fn v2_source_copy_and_control_populations_have_independent_boundaries()
    -> Result<(), Box<dyn std::error::Error>> {
        type Population = (&'static str, u64, fn(&Limits) -> u64);

        let legacy = Limits::bounded();
        assert_eq!(source_count(&legacy), legacy.resources);
        assert_eq!(copy_count(&legacy), legacy.outputs);
        assert_eq!(installed_count(&legacy), legacy.outputs);

        let selected = SiteCapacity::BoundedV2;
        let limits = selected.limits();
        let counts = selected.counts().ok_or("missing v2 file populations")?;
        let populations: [Population; 3] = [
            ("captured sources", counts.sources, source_count),
            ("copied files", counts.copied, copy_count),
            ("control files", capacity::RESERVE, control_count),
        ];
        for (name, ceiling, allowed) in populations {
            admit_count(name, ceiling, &limits, allowed)?;
            let Err(error) = admit_count(name, ceiling + 1, &limits, allowed) else {
                return Err(format!("{name}: accepted one over the ceiling").into());
            };
            assert_eq!(error.disposition, Disposition::LimitExceeded);
            assert!(error.message.contains(&format!(
                "{name}: observed {}, allowed {ceiling}",
                ceiling + 1
            )));
        }
        assert_eq!(
            installed_count(&limits),
            counts.generated + counts.copied + capacity::RESERVE
        );
        Ok(())
    }

    #[test]
    fn retained_metadata_fits_at_named_v2_populations() -> Result<(), Box<dyn std::error::Error>> {
        for selected in SiteCapacity::SELECTABLE {
            let limits = selected.limits();
            let counts = selected.counts().ok_or("missing v2 file populations")?;
            let installed = installed_count(&limits);
            // Representative inline records and UTF-8 heap capacities, in bytes.
            let charges = [
                (
                    "tree",
                    installed * tree_entry_charge(256, 128),
                    tree_share(&limits),
                ),
                (
                    "snapshot",
                    installed * snapshot_entry_charge(256, 128),
                    snapshot_share(&limits),
                ),
                (
                    "copy receipts",
                    counts.copied * copy_receipt_charge(256, 256),
                    copy_receipt_share(&limits),
                ),
                (
                    "declarations",
                    counts.generated * declaration_charge(256, 512),
                    declaration_share(&limits),
                ),
                (
                    "routes",
                    counts.generated * route_charge(168, 512),
                    route_share(&limits),
                ),
                (
                    "payload handles",
                    (counts.generated + counts.sources) * payload_handle_charge(192, 128),
                    payload_handle_share(&limits),
                ),
                (
                    "plan indices",
                    dag_admission_charge(
                        1,
                        counts.generated,
                        limits.resources,
                        counts.generated,
                        0,
                    ),
                    dag_admission_share(&limits),
                ),
            ];
            for (name, bytes, share) in charges {
                assert!(
                    bytes.saturating_mul(2) <= share,
                    "{} {name}: {bytes} exceeds half of {share}",
                    selected.id()
                );
            }
        }
        Ok(())
    }

    #[test]
    fn metadata_budgets_scale_without_expanding_the_legacy_control_frame() {
        let legacy = Limits::bounded();
        assert_eq!(configuration_bytes(&legacy), legacy.control_bytes);
        assert_eq!(resource_closure_bytes(&legacy), legacy.control_bytes);
        assert_eq!(plan_bytes(&legacy), legacy.control_bytes);
        assert_eq!(journal_units(&legacy), legacy.units);
        assert!(configuration_parse_bytes(&legacy) < fragment_parse_bytes(&legacy));

        for selected in SiteCapacity::SELECTABLE {
            let limits = selected.limits();
            assert_eq!(limits.control_bytes, legacy.control_bytes);
            assert!(resource_closure_bytes(&limits) > legacy.control_bytes);
            assert!(plan_bytes(&limits) > resource_closure_bytes(&limits));
            assert!(configuration_bytes(&limits) > legacy.control_bytes);
            assert!(configuration_parse_bytes(&limits) > configuration_bytes(&limits));

            let installed = installed_count(&limits);
            // Two inventories and the move table can describe one installed file each.
            let journal_rows = 3 * installed;
            let journal_values = 16 * journal_rows;
            assert!(journal_bytes(&limits) >= 256 * journal_rows);
            assert!(journal_units(&limits) >= journal_values);
            assert!(journal_values * journal_unit_charge(&limits) < limits.memory_bytes / 4);
            assert!(declaration_table_bytes(&limits) >= limits.outputs * 1024);
        }
    }

    #[test]
    fn captured_source_payloads_respect_both_admission_limits() {
        let mut limits = SiteCapacity::BoundedV2.limits();
        let working_bound = captured_source_bytes(&limits);
        assert!(working_bound < limits.input_resource_bytes);
        limits.input_resource_bytes = working_bound - 1;
        assert_eq!(captured_source_bytes(&limits), limits.input_resource_bytes);
        limits.memory_bytes /= 2;
        assert!(captured_source_bytes(&limits) < limits.input_resource_bytes);
    }

    #[test]
    fn entry_charges_account_for_overhead_without_wrapping() {
        let charges: [fn(u64, u64) -> u64; 6] = [
            tree_entry_charge,
            snapshot_entry_charge,
            copy_receipt_charge,
            declaration_charge,
            route_charge,
            payload_handle_charge,
        ];
        for charge in charges {
            assert!(charge(96, 128) > 224);
            assert_eq!(charge(96, u64::MAX), u64::MAX);
        }
        assert_eq!(dag_admission_charge(1, 0, u64::MAX, 1, 1), u64::MAX);
    }

    #[test]
    fn artifact_string_charge_includes_distinct_profile_and_display_bytes() -> Result<()> {
        let profile = BindingStorage::new("source", "1.2.3", "a".repeat(64))?;
        let artifact =
            ArtifactStorage::capture("chapter", "input", "text/plain", profile, b"example")?;
        // Two digests, the profile ID and version, and the artifact ID, role and media type.
        let base = 2 * 64 + "source1.2.3chapterinputtext/plain".len() as u64;
        assert_eq!(artifact.with_view(artifact_strings), base);
        let named = artifact.with_display_name(Some("Résumé".to_owned()))?;
        assert_eq!(named.with_view(artifact_strings), base + 8);
        Ok(())
    }
}
