// SPDX-License-Identifier: Apache-2.0
//! Named site and documentation generation capacity, and generation modes.
//! A capacity is an explicit host selection of admission limits: generated or
//! authored data never selects it. A mode selects which derived records one
//! build writes; no mode relaxes escaping, containment, input isolation, link
//! validation or the refusal of unknown data.
use crate::{BindingStorage, Error, Result, contracts::Limits};

/// File written at the serving mount root of every tailored site build.
pub const TAILORED_MARKER: &str = "regen-tailored-build.txt";
/// Comment appended to every page of a tailored site build, before its mode.
pub const TAILORED_COMMENT: &str = "<!--regen-tailored-build/1 ";
/// Attribute of the visible statement element in every page of a tailored build.
pub const TAILORED_ATTRIBUTE: &str = "data-regen-tailored-build";

/// Share of the accounted memory which all in-memory products of one build
/// (pages, copied assets, reports, inventories) may occupy together. Consumers
/// of a build bound one retained report or source set by the same share.
pub const fn product_bytes(limits: &Limits) -> u64 {
    limits.memory_bytes / 8
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SiteCapacity {
    #[default]
    #[serde(rename = "regen.site-capacity.bounded/1")]
    BoundedV1,
    #[serde(rename = "regen.site-capacity.large/1")]
    LargeV1,
}
impl SiteCapacity {
    pub const ALL: [Self; 2] = [Self::BoundedV1, Self::LargeV1];
    /// Default of the site commands (`site`, `run`, `preview`).
    pub const SITE: Self = Self::BoundedV1;
    /// Default of the documentation commands (`documentation`, `docs-dev`,
    /// `editor-session`): exactly the limits manual assembly always ran under.
    pub const DOCUMENTATION: Self = Self::LargeV1;
    pub const fn id(self) -> &'static str {
        match self {
            Self::BoundedV1 => "regen.site-capacity.bounded/1",
            Self::LargeV1 => "regen.site-capacity.large/1",
        }
    }
    /// Command-line spelling of `--capacity`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::BoundedV1 => "bounded",
            Self::LargeV1 => "large",
        }
    }
    pub fn from_name(name: &str) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|capacity| capacity.name() == name)
            .ok_or_else(|| {
                Error::invalid("site_capacity", "unknown capacity; select bounded or large")
            })
    }
    pub fn from_id(id: &str) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|capacity| capacity.id() == id)
            .ok_or_else(|| {
                Error::invalid("site_capacity", "unknown explicitly selected site capacity")
            })
    }
    pub const fn bytes(self) -> &'static [u8] {
        match self {
            Self::BoundedV1 => include_bytes!("capacity/site-bounded-v1.json"),
            Self::LargeV1 => include_bytes!("capacity/site-large-v1.json"),
        }
    }
    pub fn binding(self) -> Result<BindingStorage> {
        BindingStorage::new(self.id(), "1.0.0", crate::sha256(self.bytes()))
    }
    /// Aggregate bytes of the site report index and all page reports of one build.
    pub const fn report_bytes(self) -> u64 {
        match self {
            Self::BoundedV1 => 16 * 1024 * 1024,
            Self::LargeV1 => 64 * 1024 * 1024,
        }
    }
    /// Accounted working memory of one build; admission, not a measured RSS.
    pub const fn memory_bytes(self) -> u64 {
        match self {
            Self::BoundedV1 => 256 * 1024 * 1024,
            Self::LargeV1 => 1024 * 1024 * 1024,
        }
    }
    /// Pages, copied assets, reports and inventories of one build, together.
    pub const fn product_bytes(self) -> u64 {
        self.memory_bytes() / 8
    }
    /// Retained native page provenance of one build, before report encoding.
    pub const fn provenance_bytes(self) -> u64 {
        self.memory_bytes() / 4
    }
    /// The largest capacity is the hard native ceiling of `Limits::validate`:
    /// nothing above it is admitted by any selection.
    pub fn limits(self) -> Limits {
        let mut limits = Limits::bounded();
        limits.report_bytes = self.report_bytes();
        limits.memory_bytes = self.memory_bytes();
        limits
    }
    /// The named capacity whose limits are exactly these, if any. Explicit
    /// intermediate limits remain valid library selections without a name.
    pub fn of(limits: &Limits) -> Option<Self> {
        Self::ALL.into_iter().find(|capacity| {
            let named = capacity.limits();
            macro_rules! same { ($($n:ident),*) => { true $(&& named.$n == limits.$n)* }; }
            same!(
                control_bytes,
                frame_bytes,
                stream_bytes,
                input_resource_bytes,
                output_bytes,
                report_bytes,
                stderr_bytes,
                spool_bytes,
                memory_bytes,
                artifacts,
                resources,
                outputs,
                streams,
                open_streams,
                frames,
                units,
                diagnostics,
                depth,
                dag_nodes,
                dag_edges,
                wall_ms,
                cpu_ms,
                cancel_grace_ms,
                kill_grace_ms,
                handshake_ms,
                credit_bytes,
                queue_bytes,
                expansion_nodes,
                alias_depth
            )
        })
    }
}

/// How a refusal under `limits` names the capacity that would admit the input:
/// the smallest other named capacity whose limits `admits` accepts, or that no
/// named capacity does. It names an explicit selection; data never selects one.
pub fn admitting(limits: &Limits, admits: impl Fn(&Limits) -> bool) -> String {
    let selected = SiteCapacity::of(limits);
    match SiteCapacity::ALL
        .into_iter()
        .filter(|capacity| Some(*capacity) != selected)
        .find(|capacity| admits(&capacity.limits()))
    {
        Some(capacity) => format!(
            "the {} capacity admits it (--capacity {})",
            capacity.name(),
            capacity.name()
        ),
        None => format!(
            "no named capacity admits it ({}, the largest, does not)",
            SiteCapacity::LargeV1.name()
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
    /// Command-line spelling of `--mode`; also the recorded value.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Dev => "dev",
            Self::Quick => "quick",
        }
    }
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
    pub const fn tailored(self) -> bool {
        !matches!(self, Self::Full)
    }
    /// Declared omissions of the site renderer relative to a full build.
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
    fn named_capacities_bind_their_descriptors_and_the_hard_ceiling() {
        for capacity in SiteCapacity::ALL {
            let text = std::str::from_utf8(capacity.bytes()).unwrap();
            for (field, value) in [
                ("depth", capacity.limits().depth),
                ("report_bytes", capacity.report_bytes()),
                ("memory_bytes", capacity.memory_bytes()),
                ("product_bytes", capacity.product_bytes()),
                ("provenance_bytes", capacity.provenance_bytes()),
                ("output_bytes", capacity.limits().output_bytes),
            ] {
                assert!(text.contains(&format!("\"{field}\":{value},")), "{field}");
            }
            assert!(text.contains(&format!("\"id\":\"{}\"", capacity.id())));
            assert!(text.contains(&format!("\"name\":\"{}\"", capacity.name())));
            assert_eq!(
                capacity.binding().unwrap().digest(),
                crate::sha256(capacity.bytes())
            );
            capacity.limits().validate().unwrap();
            assert_eq!(SiteCapacity::of(&capacity.limits()), Some(capacity));
            assert_eq!(SiteCapacity::from_name(capacity.name()).unwrap(), capacity);
            assert_eq!(SiteCapacity::from_id(capacity.id()).unwrap(), capacity);
        }
        assert_eq!(
            SiteCapacity::of(&Limits::bounded()),
            Some(SiteCapacity::BoundedV1)
        );
        // The documentation default is field for field what documentation
        // always ran under; the site default is the bounded limits.
        assert_eq!(
            SiteCapacity::of(&Limits::native_documentation()),
            Some(SiteCapacity::LargeV1)
        );
        assert_eq!(SiteCapacity::DOCUMENTATION, SiteCapacity::LargeV1);
        assert_eq!(SiteCapacity::SITE, SiteCapacity::default());
        assert_eq!(
            SiteCapacity::of(&Limits::bounded()),
            Some(SiteCapacity::SITE)
        );
        // One byte above the largest named capacity is refused by every selection.
        let fields: [fn(&mut Limits) -> &mut u64; 2] = [
            |limits| &mut limits.report_bytes,
            |limits| &mut limits.memory_bytes,
        ];
        for field in fields {
            let mut over = SiteCapacity::LargeV1.limits();
            *field(&mut over) += 1;
            assert!(over.validate().is_err());
            assert_eq!(SiteCapacity::of(&over), None);
            let mut between = SiteCapacity::BoundedV1.limits();
            *field(&mut between) += 1;
            between.validate().unwrap();
            assert_eq!(
                SiteCapacity::of(&between),
                None,
                "explicit unnamed selection"
            );
        }
        for name in [
            "",
            "Bounded",
            "huge",
            "regen.site-capacity.large/1",
            "unbounded",
        ] {
            assert!(SiteCapacity::from_name(name).is_err(), "{name}");
        }
        assert!(SiteCapacity::from_id("regen.site-capacity.large/2").is_err());
    }
    #[test]
    fn refusals_name_the_smallest_other_capacity_that_admits() {
        let large = SiteCapacity::LargeV1.limits().memory_bytes;
        let needs = |bytes: u64| move |limits: &Limits| bytes <= limits.memory_bytes;
        assert_eq!(
            admitting(&Limits::bounded(), needs(large)),
            "the large capacity admits it (--capacity large)"
        );
        for limits in [Limits::bounded(), SiteCapacity::LargeV1.limits()] {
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
    fn only_the_default_mode_is_complete() {
        assert_eq!(GenerationMode::default(), GenerationMode::Full);
        assert!(!GenerationMode::Full.tailored() && GenerationMode::Full.omitted().is_empty());
        for mode in [GenerationMode::Dev, GenerationMode::Quick] {
            assert!(mode.tailored() && !mode.omitted().is_empty());
            assert_eq!(GenerationMode::from_name(mode.name()).unwrap(), mode);
        }
        for name in ["", "Full", "fast", "development", "release"] {
            assert!(GenerationMode::from_name(name).is_err(), "{name}");
        }
    }
}
