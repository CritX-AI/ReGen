// SPDX-License-Identifier: Apache-2.0
//! Transformation metrics and element traces (contracts
//! `regen.transformation-metrics/1`, `regen.transformation-metrics-set/1` and
//! `regen.element-trace/1`; schemas in `regen_core`).
//!
//! Every number is a count over a named denominator and carries what kind of
//! statement it is (`basis`), what it speaks about (`scope`) and who produced
//! it (`checked_by`). There is no composite score. A host check here reads the
//! artifacts with the profile's own parser, so it is correlated with an adapter
//! that shares that parser; records carry `correlated_parser`. Metrics are
//! development signals: not qualification, acceptance or permission to publish.
pub mod agree;
pub mod depth;
pub mod elements;
pub mod laws;
mod layer;
pub mod record;
pub mod set;
mod step;
mod table;
pub mod trace;
use crate::Profile;
pub use agree::{Origin, agreement, agreement_in};
pub use depth::{DepthRow, by_depth};
pub use elements::{ElementList, RuleTrace};
pub use record::{AdapterEntry, Artifact, Evidence, Metric, Part, Record, Reference, Set, Timing};
use regen_core::{Error, Result};
pub use set::{Expectation, Frozen, MemberInput, MissingCase, SetInput, manifest_sha256, set};
#[cfg(all(
    test,
    any(feature = "markdown", all(feature = "workload", feature = "toml"))
))]
pub(crate) use step::exact_policy;
#[cfg(debug_assertions)]
#[doc(hidden)]
pub use step::passes;
pub use step::{
    Observation, conversion, conversion_in, conversion_with, normalized_json, observed, pair,
    pair_in, pair_refusal, pair_refusal_in, refusal, refusal_in,
};
pub use table::{TableReport, adapter_entry, table_metrics, table_report};

pub const METRICS_FORMAT: &str = "regen.transformation-metrics/1";
pub const METRICS_SET_FORMAT: &str = "regen.transformation-metrics-set/1";
pub const TRACE_FORMAT: &str = "regen.element-trace/1";
pub const CASES_FORMAT: &str = "regen.measure-cases/2";
pub const CASES_SCHEMA_BYTES: &[u8] = include_bytes!("../contracts/measure-cases.schema.json");

/// One artifact with the identity it has in a record and in a trace.
#[derive(Clone, Copy)]
pub struct Bound<'a> {
    /// The trace layer id.
    pub layer: &'a str,
    /// The artifact id, as an accompanying manifest or the installed files name it.
    pub artifact: &'a str,
    pub label: &'a str,
    /// The layer's role: `source`, `intermediate` or `target`.
    pub role: &'a str,
    pub rank: u64,
    pub lane: u64,
    pub profile: Profile,
    pub media_type: &'a str,
    pub bytes: &'a [u8],
}
impl std::fmt::Debug for Bound<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bound")
            .field("profile", &self.profile)
            .field("role", &self.role)
            .field("bytes", &self.bytes.len())
            .finish_non_exhaustive()
    }
}
/// Material a caller supplied as data: its bytes under the id the evidence list names, and what they hold.
pub struct Supplied<'a, T> {
    pub id: &'a str,
    pub bytes: &'a [u8],
    pub value: &'a T,
}
impl<T> std::fmt::Debug for Supplied<'_, T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Supplied")
            .field("id", &self.id)
            .field("bytes", &self.bytes.len())
            .finish_non_exhaustive()
    }
}
impl<T> Clone for Supplied<'_, T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Supplied<'_, T> {}
/// How the elements of one side of a supplied pair are known.
#[derive(Clone, Debug, Copy)]
pub enum Reading<'a> {
    /// This build reads the artifact with the format's own parser.
    Host(Profile),
    /// This build cannot read the artifact: its elements are the caller's list.
    Listed(Supplied<'a, ElementList>),
}
/// One side of a supplied pair; the members are those of [`Bound`].
#[derive(Clone, Copy)]
pub struct PairSide<'a> {
    pub layer: &'a str,
    pub artifact: &'a str,
    pub label: &'a str,
    pub role: &'a str,
    pub rank: u64,
    pub lane: u64,
    pub media_type: &'a str,
    pub bytes: &'a [u8],
    pub reading: Reading<'a>,
}
impl std::fmt::Debug for PairSide<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PairSide")
            .field("role", &self.role)
            .field("reading", &self.reading)
            .field("bytes", &self.bytes.len())
            .finish_non_exhaustive()
    }
}
impl<'a> PairSide<'a> {
    pub fn of(bound: &Bound<'a>) -> Self {
        Self {
            layer: bound.layer,
            artifact: bound.artifact,
            label: bound.label,
            role: bound.role,
            rank: bound.rank,
            lane: bound.lane,
            media_type: bound.media_type,
            bytes: bound.bytes,
            reading: Reading::Host(bound.profile),
        }
    }
    /// The name of the side's format: a profile id of this build, or the caller's name for a format it cannot read.
    pub fn profile(&self) -> &'a str {
        match self.reading {
            Reading::Host(profile) => profile.id(),
            Reading::Listed(list) => list.value.profile.as_str(),
        }
    }
    /// The profile of a side this build reads.
    pub fn host(&self) -> Option<Profile> {
        match self.reading {
            Reading::Host(profile) => Some(profile),
            Reading::Listed(_) => None,
        }
    }
}
/// A source and a candidate output nothing in this build produced, measured as they are: elements are
/// linked by their complete semantic address. No adapter ran, so the record names no implementation.
#[derive(Clone, Copy)]
pub struct Pair<'a> {
    pub id: &'a str,
    pub label: &'a str,
    pub operation: &'a str,
    /// A conversion mode of this build, where the pair is one; its declared table then applies.
    pub conversion: Option<&'a str>,
    pub source: PairSide<'a>,
    pub target: PairSide<'a>,
    /// The candidate's own rule table. Its declaration is analysed; which rule an element followed is
    /// known only from `claims`.
    pub table: Option<Supplied<'a, crate::rules::Table>>,
    /// The candidate's own account of the rule each source element followed.
    pub claims: Option<Supplied<'a, RuleTrace>>,
    /// Format models the caller supplied for a side this build declares none for.
    pub source_model: Option<Supplied<'a, crate::model::Model>>,
    pub target_model: Option<Supplied<'a, crate::model::Model>>,
}
impl std::fmt::Debug for Pair<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pair")
            .field("id", &self.id)
            .field("operation", &self.operation)
            .field("source", &self.source)
            .field("target", &self.target)
            .finish_non_exhaustive()
    }
}
/// A retained record: the bytes the numbers are computed from, under the id the evidence list names.
#[derive(Clone, Copy)]
pub struct Retained<'a> {
    pub id: &'a str,
    pub bytes: &'a [u8],
}
impl std::fmt::Debug for Retained<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Retained")
            .field("id", &self.id)
            .field("bytes", &self.bytes.len())
            .finish_non_exhaustive()
    }
}
/// The native records of one executed conversion.
#[derive(Clone, Debug, Copy)]
pub struct Run<'a> {
    pub dispositions: Retained<'a>,
    pub provenance: Retained<'a>,
    pub inventory: Option<Retained<'a>>,
}
/// The transformation being measured.
#[derive(Clone, Debug, Copy)]
pub struct Subject<'a> {
    /// The step id, shared by the record, the trace step and a showcase view.
    pub id: &'a str,
    /// The verb, at most 14 characters.
    pub label: &'a str,
    /// The conversion mode whose rule table applies.
    pub conversion: &'a str,
    /// The frozen operation name.
    pub operation: &'a str,
    pub source: Bound<'a>,
    /// The output; absent for a transformation that wrote none.
    pub target: Option<Bound<'a>>,
    /// The profile the transformation was to write, where no output exists.
    pub target_profile: Option<Profile>,
}
/// A transformation that stopped: the failure as the provider reported it.
#[derive(Clone, Copy)]
pub struct Refusal<'a> {
    pub disposition: &'a str,
    pub code: &'a str,
    pub message: &'a str,
    pub offset: Option<u64>,
    /// A retained refusal record, where the caller keeps one.
    pub evidence: Option<Retained<'a>>,
}
impl std::fmt::Debug for Refusal<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Refusal")
            .field("disposition", &self.disposition)
            .field("code", &self.code)
            .field("offset", &self.offset)
            .finish_non_exhaustive()
    }
}
/// One measured transformation: its record, its trace step and the layers the step joins.
pub struct Measured {
    pub record: Record,
    pub step: trace::Step,
    pub source: trace::Layer,
    pub target: Option<trace::Layer>,
    /// How many units followed each rule of the conversion's table, in table order.
    pub fired: Vec<u64>,
    /// The candidate's own rule table, where the record was read against one.
    pub table: Option<crate::rules::Table>,
}
impl std::fmt::Debug for Measured {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Measured")
            .field("fired", &self.fired.len())
            .field("has_target", &self.target.is_some())
            .finish_non_exhaustive()
    }
}
impl Measured {
    /// The member of a set this measurement is, with the table its record was read against.
    pub fn member(
        self,
        expectation: Option<Expectation>,
        held: bool,
        code: Option<String>,
        value_sha256: Option<String>,
    ) -> (MemberInput, trace::Step, trace::Layer, Option<trace::Layer>) {
        let table = self.table.or_else(|| {
            self.record.conversion.as_deref().and_then(|conversion| {
                crate::rules::all()
                    .iter()
                    .find(|adapter| {
                        adapter.id == conversion
                            && Some(adapter.source.id())
                                == self
                                    .record
                                    .inputs
                                    .first()
                                    .and_then(|input| input.profile.as_deref())
                    })
                    .map(|adapter| crate::rules::Table::of(adapter))
            })
        });
        (
            MemberInput {
                adapter: self.record.conversion.clone(),
                record: self.record,
                table,
                fired: self.fired,
                code,
                expectation,
                held,
                value_sha256,
            },
            self.step,
            self.source,
            self.target,
        )
    }
}
/// One artifact as a trace layer: every typed value the profile's extractor emits, with its address.
pub fn layer_of(
    bound: &Bound<'_>,
    limits: &regen_core::contracts::Limits,
    cancel: &dyn regen_core::Cancellation,
) -> Result<trace::Layer> {
    layer_of_in(bound, &crate::Context::default(), limits, cancel)
}
/// [`layer_of`] under the resources of a run.
pub fn layer_of_in(
    bound: &Bound<'_>,
    context: &crate::Context<'_>,
    limits: &regen_core::contracts::Limits,
    cancel: &dyn regen_core::Cancellation,
) -> Result<trace::Layer> {
    layer::read(
        bound,
        context,
        crate::has_document_view(bound.profile),
        true,
        limits,
        cancel,
        |side| Ok(side.layer.clone()),
    )
}
/// Chain survival: how many scalar values of the layer `first` reach the layer `last` by walking links step
/// by step. Counted on a complete listing, never by multiplying the shares of the steps between them.
pub fn chain_survival(trace: &trace::Trace, first: &str, last: &str) -> Option<Metric> {
    let (reached, scalars) = trace.survival(first, last)?;
    Some(
        Metric::share("coverage.scalars", reached, scalars, "scalar values")
            .scope("set")
            .from(&["dispositions", "render_coverage"])
            .layers(&[first, last]),
    )
}
/// The format models this build declares.
pub fn models() -> Vec<crate::model::Model> {
    [
        Profile::Json,
        Profile::Toml,
        Profile::Yaml,
        Profile::Jsonl,
        Profile::Csv,
        Profile::Tsv,
        Profile::AsciiDoc,
        Profile::Xml,
        Profile::Xhtml,
        Profile::Reqif,
        Profile::RstNeeds,
        Profile::NeedsJson,
        Profile::Sysml,
        Profile::SysmlJson,
        Profile::Compose,
        Profile::Quadlet,
        Profile::K8s,
        Profile::Pod,
        Profile::Nixos,
        Profile::Ansible,
        Profile::Terraform,
        Profile::Puppet,
        Profile::Chef,
        Profile::Salt,
        Profile::CritxInventory,
        Profile::CritxPacket,
        Profile::CritxBinder,
        Profile::CritxPlan,
        Profile::CritxAddBundle,
        Profile::CritxRecord,
        Profile::CertPolicy,
        Profile::CertTestDiscovery,
        Profile::CertAssuranceCase,
        Profile::CertExamination,
    ]
    .into_iter()
    .filter_map(crate::model::declared)
    .collect()
}
/// At most `maximum` characters, the last an ellipsis where the text was cut.
pub(crate) fn clip(text: &str, maximum: usize) -> String {
    if text.chars().count() <= maximum {
        text.to_owned()
    } else {
        text.chars()
            .take(maximum - 1)
            .chain(std::iter::once('…'))
            .collect()
    }
}
/// The canonical bytes of a record: compact JSON in member order.
pub(crate) fn to_bytes<T: serde::Serialize>(value: &T) -> Result<Vec<u8>> {
    serde_json::to_vec(value).map_err(|error| Error::invalid("measure_record", error.to_string()))
}
