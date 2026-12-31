// SPDX-License-Identifier: Apache-2.0
//! Named site and documentation generation capacity, and generation modes.
//! A capacity is an explicit host selection of admission limits: generated or
//! authored data never selects it. A mode selects which derived records one
//! build writes; no mode relaxes escaping, containment, input isolation, link
//! validation or the refusal of unknown data.
use crate::{BindingStorage, CommonContract, Error, Result, contracts::Limits, site_accounting};

/// File written at the serving mount root of every tailored site build.
pub const TAILORED_MARKER: &str = "regen-tailored-build.txt";
/// Comment appended to every page of a tailored site build, before its mode.
pub const TAILORED_COMMENT: &str = "<!--regen-tailored-build/1 ";
/// Attribute of the visible statement element in every page of a tailored build.
pub const TAILORED_ATTRIBUTE: &str = "data-regen-tailored-build";

/// Separate inclusive ceilings for the archive, temporary spool and inflated members.
#[cfg(feature = "evidence-zip")]
pub const RUN_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// ZIP32 avoids the 65,535 sentinel, counting the manifest as an entry.
#[cfg(feature = "evidence-zip")]
pub const RUN_ENTRIES: usize = 65_534;
/// Entire UTF-8 summary document.
pub const SUMMARY_BYTES: u64 = 4096;

/// Share of the accounted memory which all in-memory products of one build
/// (generated pages, reports, inventories) may occupy together. Consumers
/// of a build bound one retained report or source set by the same share.
pub fn product_bytes(limits: &Limits) -> u64 {
    // A site can admit more page metadata without enlarging retained records.
    // Other budgets use the same one-eighth share, including both v1 profiles.
    SiteCapacity::SELECTABLE
        .into_iter()
        .find(|capacity| {
            capacity.memory_bytes() == limits.memory_bytes && capacity.limits() == *limits
        })
        .map_or(limits.memory_bytes / 8, SiteCapacity::product_bytes)
}

/// Additional resource and stream slots for build controls.
pub const RESERVE: u64 = 1024;

/// Independent site file populations admitted by a version 2 capacity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SiteCounts {
    pub generated: u64,
    pub sources: u64,
    pub copied: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SiteCapacity {
    #[serde(rename = "regen.site-capacity.bounded/1")]
    BoundedV1,
    #[serde(rename = "regen.site-capacity.large/1")]
    LargeV1,
    #[default]
    #[serde(rename = "regen.site-capacity.bounded/2")]
    BoundedV2,
    #[serde(rename = "regen.site-capacity.large/2")]
    LargeV2,
}
impl SiteCapacity {
    /// All capacities a retained record may cite, including legacy capacities.
    pub const ALL: [Self; 4] = [
        Self::BoundedV1,
        Self::LargeV1,
        Self::BoundedV2,
        Self::LargeV2,
    ];
    /// Capacities selectable by name, smallest first.
    pub const SELECTABLE: [Self; 2] = [Self::BoundedV2, Self::LargeV2];
    const LEGACY_SELECTABLE: [Self; 2] = [Self::BoundedV1, Self::LargeV1];
    pub const LARGEST: Self = Self::LargeV2;
    /// Default of the site commands (`site`, `run`, `preview`).
    pub const SITE: Self = Self::BoundedV2;
    /// Default of the documentation commands (`documentation`, `docs-dev`,
    /// `editor-session`).
    pub const DOCUMENTATION: Self = Self::LargeV2;
    pub const fn id(self) -> &'static str {
        match self {
            Self::BoundedV1 => "regen.site-capacity.bounded/1",
            Self::LargeV1 => "regen.site-capacity.large/1",
            Self::BoundedV2 => "regen.site-capacity.bounded/2",
            Self::LargeV2 => "regen.site-capacity.large/2",
        }
    }
    #[must_use]
    pub const fn contract(self) -> CommonContract {
        match self {
            Self::BoundedV1 | Self::LargeV1 => CommonContract::V1,
            Self::BoundedV2 | Self::LargeV2 => CommonContract::V2,
        }
    }
    #[must_use]
    pub const fn version(self) -> &'static str {
        self.contract().version()
    }
    #[must_use]
    pub const fn counts(self) -> Option<SiteCounts> {
        match self {
            Self::BoundedV1 | Self::LargeV1 => None,
            Self::BoundedV2 => Some(SiteCounts {
                generated: 16_384,
                sources: 65_536,
                copied: 65_536,
            }),
            Self::LargeV2 => Some(SiteCounts {
                generated: 262_144,
                sources: 1_048_576,
                copied: 1_048_576,
            }),
        }
    }
    /// Command-line spelling of `--capacity`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::BoundedV1 | Self::BoundedV2 => "bounded",
            Self::LargeV1 | Self::LargeV2 => "large",
        }
    }
    pub fn from_name(name: &str) -> Result<Self> {
        Self::SELECTABLE
            .into_iter()
            .find(|capacity| capacity.name() == name)
            .ok_or_else(|| {
                Error::invalid(
                    "site_capacity",
                    format!("unknown capacity {name:?}; select bounded or large"),
                )
            })
    }
    pub fn from_id(id: &str) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|capacity| capacity.id() == id)
            .ok_or_else(|| crate::unknown_version("site_capacity", id))
    }
    pub const fn bytes(self) -> &'static [u8] {
        match self {
            Self::BoundedV1 => include_bytes!("capacity/site-bounded-v1.json"),
            Self::LargeV1 => include_bytes!("capacity/site-large-v1.json"),
            Self::BoundedV2 => include_bytes!("capacity/site-bounded-v2.json"),
            Self::LargeV2 => include_bytes!("capacity/site-large-v2.json"),
        }
    }
    pub fn binding(self) -> Result<BindingStorage> {
        BindingStorage::new(self.id(), self.version(), crate::sha256(self.bytes()))
    }
    /// Aggregate bytes of the site report index and all page reports of one build.
    pub const fn report_bytes(self) -> u64 {
        match self {
            Self::BoundedV1 | Self::BoundedV2 => 16 * 1024 * 1024,
            Self::LargeV1 => 64 * 1024 * 1024,
            Self::LargeV2 => 256 * 1024 * 1024,
        }
    }
    /// Accounted working memory of one build; admission, not a measured RSS.
    pub const fn memory_bytes(self) -> u64 {
        match self.counts() {
            Some(counts) => site_accounting::site_memory_bytes(counts.generated),
            None => self.evidence_memory_bytes(),
        }
    }
    /// Working-memory base for complete evidence, independent of site metadata.
    /// Bounded v2 keeps the original base. Large v2 uses 4 GiB of its
    /// 16 GiB accounting limit as the base for products and provenance.
    #[must_use]
    pub const fn evidence_memory_bytes(self) -> u64 {
        match self {
            Self::BoundedV1 | Self::BoundedV2 => 256 * 1024 * 1024,
            Self::LargeV1 => 1024 * 1024 * 1024,
            Self::LargeV2 => 4 * 1024 * 1024 * 1024,
        }
    }
    /// In-memory generated pages, reports and inventories; excludes streamed copies.
    pub const fn product_bytes(self) -> u64 {
        self.evidence_memory_bytes() / 8
    }
    /// Retained native page provenance of one build, before report encoding.
    pub const fn provenance_bytes(self) -> u64 {
        self.evidence_memory_bytes() / 4
    }
    /// The largest capacity is the hard native ceiling of `Limits::validate`:
    /// nothing above it is admitted by any selection.
    #[must_use]
    pub const fn limits(self) -> Limits {
        let mut limits = Limits::bounded();
        limits.report_bytes = self.report_bytes();
        limits.memory_bytes = self.memory_bytes();
        if let Some(counts) = self.counts() {
            limits.outputs = counts.generated;
            limits.resources = counts.sources + counts.copied + RESERVE;
            limits.artifacts = limits.resources;
            limits.streams = counts.generated + RESERVE;
            let units = 32 * counts.generated;
            if units > limits.units {
                limits.units = units;
            }
        }
        limits
    }
    /// Format commands retain the v1 byte and population budgets for each name.
    #[must_use]
    pub const fn format_limits(self) -> Limits {
        let base = match self {
            Self::BoundedV1 | Self::BoundedV2 => Self::BoundedV1,
            Self::LargeV1 | Self::LargeV2 => Self::LargeV1,
        };
        let mut limits = base.limits();
        limits.units *= base.evidence_memory_bytes() / Self::BoundedV1.evidence_memory_bytes();
        limits
    }

    /// The name and legacy identifier used by format reports. Unlike [`Self::of`],
    /// this recognizes the format budget, not the site budget.
    #[must_use]
    pub fn of_format_limits(limits: &Limits) -> Option<Self> {
        Self::LEGACY_SELECTABLE
            .into_iter()
            .find(|capacity| capacity.format_limits() == *limits)
    }

    /// The named capacity whose limits are exactly these, if any. Explicit
    /// intermediate limits remain valid library selections without a name.
    pub fn of(limits: &Limits) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|capacity| capacity.limits() == *limits)
    }
}

/// Run container v1 records short names and budgets archive work separately
/// from the site report's versioned capacity and build working memory.
#[cfg(feature = "evidence-zip")]
pub(crate) fn run_capacity(name: &str) -> Result<SiteCapacity> {
    match name {
        "bounded" => Ok(SiteCapacity::BoundedV1),
        "large" => Ok(SiteCapacity::LargeV1),
        _ => Err(crate::unknown_version("site_capacity", name)),
    }
}

/// How a refusal under `limits` names the capacity that would admit the input:
/// the smallest other named capacity whose limits `admits` accepts, or that no
/// named capacity does. It names an explicit selection; data never selects one.
pub fn admitting(limits: &Limits, admits: impl Fn(&Limits) -> bool) -> String {
    let selected = SiteCapacity::of(limits);
    let choices = if selected.is_some_and(|capacity| capacity.contract() == CommonContract::V1) {
        SiteCapacity::LEGACY_SELECTABLE
    } else {
        SiteCapacity::SELECTABLE
    };
    capacity_remedy(admitting_capacity(choices, selected, |capacity| {
        admits(&capacity.limits())
    }))
}

/// A format population refusal identifies a capacity only for the count,
/// independently of the parser and evidence byte budgets. When `exact` is
/// false, `observed` is a lower bound and does not establish that the larger
/// capacity will admit the full population.
#[must_use]
pub fn admitting_format_population(limits: &Limits, observed: u64, exact: bool) -> String {
    let alternative = admitting_capacity(
        SiteCapacity::LEGACY_SELECTABLE,
        SiteCapacity::of_format_limits(limits),
        |capacity| observed <= capacity.format_limits().units,
    );
    match alternative {
        Some(capacity) if !exact => format!(
            "the observed count fits --capacity {} (up to {} units); if the full population exceeds that ceiling, split the input artifact or the evidence-producing step",
            capacity.name(),
            capacity.format_limits().units
        ),
        Some(_) => format!(
            "{} for this population; other limits still apply",
            capacity_remedy(alternative)
        ),
        None => format!(
            "{}; split the input artifact or the evidence-producing step",
            capacity_remedy(alternative)
        ),
    }
}

fn admitting_capacity(
    choices: [SiteCapacity; 2],
    selected: Option<SiteCapacity>,
    admits: impl Fn(SiteCapacity) -> bool,
) -> Option<SiteCapacity> {
    choices
        .into_iter()
        .filter(|capacity| Some(*capacity) != selected)
        .find(|capacity| admits(*capacity))
}

fn capacity_remedy(alternative: Option<SiteCapacity>) -> String {
    match alternative {
        Some(capacity) => format!(
            "the {} capacity admits it (--capacity {})",
            capacity.name(),
            capacity.name()
        ),
        None => format!(
            "no named capacity admits it ({}, the largest, does not)",
            SiteCapacity::LARGEST.name()
        ),
    }
}

/// Which derived records one site or documentation build writes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GenerationMode {
    /// Everything: complete rendering trace, source maps and integrity records.
    #[default]
    Full,
    /// Live development: keeps what the editor and browser need to map a page
    /// back to its source; omits the complete rendering trace.
    Dev,
    /// One-shot preview: pages and assets only; no page reports.
    Quick,
}
impl GenerationMode {
    pub const ALL: [Self; 3] = [Self::Full, Self::Dev, Self::Quick];
    /// Spelling in a retained generation record.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Dev => "dev",
            Self::Quick => "quick",
        }
    }
    /// Read the mode recorded by a renderer or an earlier CLI.
    ///
    /// # Errors
    /// `name` is not a supported generation mode.
    pub fn from_name(name: &str) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|mode| mode.name() == name)
            .ok_or_else(|| {
                Error::invalid(
                    "generation_mode",
                    "unknown mode; select full (default), dev or quick",
                )
            })
    }
    /// A tailored build is not a complete build: verification, assembly and
    /// publication must refuse it.
    #[must_use]
    pub const fn tailored(self) -> bool {
        !matches!(self, Self::Full)
    }
    /// Declared omissions of the site renderer relative to a full build.
    #[must_use]
    pub const fn omitted(self) -> &'static [&'static str] {
        match self {
            Self::Full => &[],
            Self::Dev => &["page_reports.page.rendering.observations"],
            Self::Quick => &["page_reports"],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_capacity_descriptors_match_admission() -> Result<(), Box<dyn std::error::Error>> {
        use serde_json::Value;

        for capacity in SiteCapacity::ALL {
            let doc: Value = serde_json::from_slice(capacity.bytes())?;
            let limits = capacity.limits();
            for (field, value) in [
                ("depth", limits.depth),
                ("report_bytes", capacity.report_bytes()),
                ("memory_bytes", capacity.memory_bytes()),
                ("product_bytes", capacity.product_bytes()),
                ("provenance_bytes", capacity.provenance_bytes()),
                ("output_bytes", limits.output_bytes),
            ] {
                assert_eq!(
                    doc.get(field).and_then(Value::as_u64),
                    Some(value),
                    "{field}"
                );
            }
            assert_eq!(doc.get("id").and_then(Value::as_str), Some(capacity.id()));
            assert_eq!(
                doc.get("name").and_then(Value::as_str),
                Some(capacity.name())
            );
            assert_eq!(
                doc.get("version").and_then(Value::as_str),
                Some(capacity.version())
            );
            assert_eq!(
                doc.get("limits_schema").and_then(Value::as_str),
                Some(format!("{}#/$defs/Limits", capacity.contract().id()).as_str())
            );
            if let Some(counts) = capacity.counts() {
                for (field, value) in [
                    ("generated_files", counts.generated),
                    ("captured_sources", counts.sources),
                    ("copied_files", counts.copied),
                    ("reserve", RESERVE),
                    ("outputs", limits.outputs),
                    ("artifacts", limits.artifacts),
                    ("resources", limits.resources),
                    ("streams", limits.streams),
                    ("open_streams", limits.open_streams),
                    ("units", limits.units),
                    ("dag_nodes", limits.dag_nodes),
                    ("dag_edges", limits.dag_edges),
                    ("spool_bytes", limits.spool_bytes),
                ] {
                    assert_eq!(
                        doc.get(field).and_then(Value::as_u64),
                        Some(value),
                        "{field}"
                    );
                }
            }
        }
        Ok(())
    }

    #[test]
    fn legacy_descriptors_retain_their_exact_identity() -> Result<()> {
        for (capacity, digest) in [
            (
                SiteCapacity::BoundedV1,
                "0c02d2e0ef9cef516e9c4165d8ebf1e6f3b00e4ca3658d36a6755e4efecdb34f",
            ),
            (
                SiteCapacity::LargeV1,
                "af4778d9b73b08846467757cc036dfee0ab81c08b976a01042007c11433c6c8a",
            ),
        ] {
            assert_eq!(capacity.binding()?.digest(), digest);
        }
        Ok(())
    }

    #[test]
    fn capacity_names_select_v2_but_ids_reopen_all_versions() -> Result<()> {
        for capacity in SiteCapacity::ALL {
            capacity.limits().validate()?;
            assert_eq!(SiteCapacity::of(&capacity.limits()), Some(capacity));
            if capacity.counts().is_some() {
                assert_eq!(SiteCapacity::from_name(capacity.name())?, capacity);
            }
            assert_eq!(SiteCapacity::from_id(capacity.id())?, capacity);
        }
        assert_eq!(
            SiteCapacity::of(&Limits::bounded()),
            Some(SiteCapacity::BoundedV1)
        );
        assert_eq!(
            SiteCapacity::of(&Limits::native_documentation()),
            Some(SiteCapacity::LargeV1)
        );
        assert_eq!(SiteCapacity::DOCUMENTATION, SiteCapacity::LargeV2);
        assert_eq!(SiteCapacity::SITE, SiteCapacity::default());
        assert_eq!(
            SiteCapacity::of(&SiteCapacity::SITE.limits()),
            Some(SiteCapacity::SITE)
        );
        Ok(())
    }

    #[test]
    fn capacity_limits_admit_unnamed_selections_under_the_hard_ceiling() -> Result<()> {
        let fields: [fn(&mut Limits) -> &mut u64; 2] = [
            |limits| &mut limits.report_bytes,
            |limits| &mut limits.memory_bytes,
        ];
        for field in fields {
            let mut over = SiteCapacity::LARGEST.limits();
            *field(&mut over) += 1;
            assert!(over.validate().is_err());
            assert_eq!(SiteCapacity::of(&over), None);
            let mut between = SiteCapacity::BoundedV1.limits();
            *field(&mut between) += 1;
            between.validate()?;
            assert_eq!(SiteCapacity::of(&between), None);
        }
        Ok(())
    }

    #[test]
    fn capacity_selection_refuses_unknown_names_and_ids() -> Result<(), Box<dyn std::error::Error>>
    {
        for name in [
            "",
            "Bounded",
            "huge",
            "regen.site-capacity.large/1",
            "unbounded",
        ] {
            assert!(SiteCapacity::from_name(name).is_err(), "{name}");
        }
        let unknown = "regen.site-capacity.large/3";
        let Err(error) = SiteCapacity::from_id(unknown) else {
            return Err("accepted an unknown capacity identifier".into());
        };
        assert!(error.message.contains(unknown));
        assert!(
            error
                .message
                .contains("read it with a ReGen release that knows it")
        );
        Ok(())
    }

    #[test]
    fn only_large_v2_expands_the_named_product_budget() {
        for (legacy, expanded, factor, bytes) in [
            (
                SiteCapacity::BoundedV1,
                SiteCapacity::BoundedV2,
                1,
                32 << 20,
            ),
            (SiteCapacity::LargeV1, SiteCapacity::LargeV2, 4, 512 << 20),
        ] {
            assert!(expanded.memory_bytes() > legacy.memory_bytes());
            assert_eq!(product_bytes(&expanded.limits()), bytes);
            assert_eq!(bytes, factor * product_bytes(&legacy.limits()));
            assert_eq!(expanded.format_limits(), legacy.format_limits());
        }
        let mut custom = SiteCapacity::BoundedV2.limits();
        custom.memory_bytes = 64 * 1024 * 1024;
        assert_eq!(product_bytes(&custom), 8 * 1024 * 1024);
    }
    #[test]
    fn refusals_name_the_smallest_other_capacity_that_admits() {
        let large = SiteCapacity::LARGEST.limits().memory_bytes;
        let needs = |bytes: u64| move |limits: &Limits| bytes <= limits.memory_bytes;
        for (capacity, maximum) in [
            (SiteCapacity::BoundedV1, SiteCapacity::LargeV1),
            (SiteCapacity::BoundedV2, SiteCapacity::LargeV2),
        ] {
            assert_eq!(
                admitting(&capacity.limits(), needs(maximum.memory_bytes())),
                "the large capacity admits it (--capacity large)"
            );
        }
        for limits in [Limits::bounded(), SiteCapacity::LARGEST.limits()] {
            assert_eq!(
                admitting(&limits, needs(large + 1)),
                "no named capacity admits it (large, the largest, does not)"
            );
        }
        let mut small = Limits::bounded();
        small.memory_bytes = 1024;
        assert_eq!(
            admitting(&small, needs(4096)),
            "the bounded capacity admits it (--capacity bounded)"
        );
    }
    #[test]
    fn format_population_remedies_use_format_budgets_and_respect_lower_bounds() {
        let bounded = SiteCapacity::BoundedV1.format_limits();
        let large = SiteCapacity::LargeV1.format_limits();
        assert_eq!(bounded.units, 1_000_000);
        assert_eq!(large.units, 4_000_000);
        assert_eq!(
            Limits {
                units: large.units,
                ..SiteCapacity::LargeV1.limits()
            },
            large
        );
        assert_eq!(SiteCapacity::of(&large), None);
        assert_eq!(
            SiteCapacity::of_format_limits(&large),
            Some(SiteCapacity::LargeV1)
        );

        let exact = admitting_format_population(&bounded, large.units, true);
        assert!(exact.contains("--capacity large"));
        let lower_bound = admitting_format_population(&bounded, bounded.units + 1, false);
        assert!(lower_bound.contains("--capacity large"));
        assert!(lower_bound.contains("if the full population exceeds"));
        for limits in [bounded, large] {
            let remedy = admitting_format_population(&limits, large.units + 1, false);
            assert!(remedy.contains("no named capacity admits it"));
            assert!(remedy.contains("split the input artifact"));
            assert!(!remedy.contains("--capacity large"));
        }
    }

    #[test]
    fn only_the_default_mode_is_complete() -> Result<()> {
        assert_eq!(GenerationMode::default(), GenerationMode::Full);
        assert!(!GenerationMode::Full.tailored() && GenerationMode::Full.omitted().is_empty());
        for mode in [GenerationMode::Dev, GenerationMode::Quick] {
            assert!(mode.tailored() && !mode.omitted().is_empty());
            assert_eq!(GenerationMode::from_name(mode.name())?, mode);
        }
        for name in ["", "Full", "fast", "development", "release"] {
            assert!(GenerationMode::from_name(name).is_err(), "{name}");
        }
        Ok(())
    }
}
