// SPDX-License-Identifier: Apache-2.0
//! The members of `regen.transformation-metrics/1` and
//! `regen.transformation-metrics-set/1`, in the order they are written. The
//! serialization of these types is the canonical form record digests are taken over.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Anchor {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adapter: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layers: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}
/// The listing cap does not restrict the population counted by a metric.
pub(super) const MAX_PARTS: usize = 64;

/// At most 96 characters of a breakdown key.
fn key(text: impl Into<String>) -> String {
    super::clip(&text.into(), 96)
}
impl Part {
    pub fn count(name: impl Into<String>, value: u64) -> Self {
        Self {
            key: key(name),
            value: Some(value),
            ..Self::default()
        }
    }
    pub fn share(name: impl Into<String>, value: u64, of: u64) -> Self {
        Self {
            key: key(name),
            value: Some(value),
            of: Some(of),
            ..Self::default()
        }
    }
    pub fn state(name: impl Into<String>, state: &str) -> Self {
        Self {
            key: key(name),
            state: Some(state.to_owned()),
            ..Self::default()
        }
    }
    pub fn note(name: impl Into<String>, note: &str) -> Self {
        Self {
            key: key(name),
            note: Some(note.to_owned()),
            ..Self::default()
        }
    }
    pub fn with_state(mut self, state: &str) -> Self {
        self.state = Some(state.to_owned());
        self
    }
    pub fn with_note(mut self, note: &str) -> Self {
        self.note = Some(note.to_owned());
        self
    }
    pub fn with_rule(mut self, rule: Option<usize>) -> Self {
        self.rule = rule.map(|rule| rule as u64);
        self
    }
}
/// One catalogue entry. A share is a count over a named denominator; nothing here is a composite.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Metric {
    pub id: String,
    pub question: String,
    pub form: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grade: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relation: Option<String>,
    pub basis: String,
    pub scope: String,
    pub checked_by: String,
    #[serde(default)]
    pub from: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<Anchor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<Part>,
}
/// The closed catalogue with the question each entry answers.
pub const CATALOGUE: [(&str, &str); 45] = [
    ("coverage.typed_values", "effectivity"),
    ("coverage.scalars", "effectivity"),
    ("coverage.names", "effectivity"),
    ("coverage.containers", "effectivity"),
    ("accounting.reconciled", "effectivity"),
    ("loss.units", "effectivity"),
    ("loss.bytes", "effectivity"),
    ("fidelity.value", "quality"),
    ("fidelity.type", "quality"),
    ("fidelity.structure", "quality"),
    ("fidelity.order", "quality"),
    ("fidelity.lexeme", "quality"),
    ("fidelity.bytes", "quality"),
    ("bytes.source_carried", "efficiency"),
    ("bytes.target_from_source", "efficiency"),
    ("roundtrip.source_restored", "quality"),
    ("roundtrip.target_restored", "quality"),
    ("roundtrip.grade", "quality"),
    ("normalize.idempotent", "quality"),
    ("normalize.canonical_output", "quality"),
    ("congruence.sample", "quality"),
    ("injectivity.sample", "quality"),
    ("determinism.repeat", "quality"),
    ("table.rules", "efficiency"),
    ("table.source_kinds", "effectivity"),
    ("table.target_kinds", "effectivity"),
    ("table.kind_collapses", "quality"),
    ("exercise.rules", "effectivity"),
    ("exercise.undeclared", "quality"),
    ("acceptance.inputs", "effectivity"),
    ("refusal.declared", "quality"),
    ("refusal.no_output", "quality"),
    ("refusal.located", "quality"),
    ("refusal.expected", "quality"),
    ("refusal.unwritten", "effectivity"),
    ("agreement.bytes", "quality"),
    ("agreement.values", "quality"),
    ("agreement.elements", "quality"),
    ("spec.constructs_ruled", "effectivity"),
    ("spec.constructs_tested", "effectivity"),
    ("spec.suite_cases", "effectivity"),
    ("size.source_bytes", "efficiency"),
    ("size.target_bytes", "efficiency"),
    ("size.record_bytes", "efficiency"),
    ("size.units", "efficiency"),
];
impl Metric {
    /// An observation about the bound input that the host recomputed; the builders below narrow or change that declaration.
    fn new(id: &str, form: &str) -> Self {
        let question = CATALOGUE
            .iter()
            .find(|(known, _)| *known == id)
            .map(|(_, question)| *question)
            .expect("a catalogue id");
        Self {
            id: id.to_owned(),
            question: question.to_owned(),
            form: form.to_owned(),
            value: None,
            of: None,
            unit: None,
            state: None,
            grade: None,
            relation: None,
            basis: "observation".to_owned(),
            scope: "input".to_owned(),
            checked_by: "host".to_owned(),
            from: Vec::new(),
            anchor: None,
            reason: None,
            parts: Vec::new(),
        }
    }
    /// A share; over an empty denominator it is `not_applicable`, never complete.
    pub fn share(id: &str, value: u64, of: u64, unit: &str) -> Self {
        let mut metric = Self::new(id, "share");
        (metric.value, metric.of, metric.unit) = (Some(value), Some(of), Some(unit.to_owned()));
        if of == 0 {
            metric.state = Some("not_applicable".to_owned());
        }
        metric
    }
    pub fn count(id: &str, value: u64, unit: &str) -> Self {
        let mut metric = Self::new(id, "count");
        (metric.value, metric.unit) = (Some(value), Some(unit.to_owned()));
        metric
    }
    pub fn verdict(id: &str, state: &str) -> Self {
        let mut metric = Self::new(id, "verdict");
        metric.state = Some(state.to_owned());
        metric
    }
    pub fn grade(id: &str, grade: &str) -> Self {
        let mut metric = Self::new(id, "grade");
        metric.grade = Some(grade.to_owned());
        metric
    }
    /// A metric this build cannot compute, with the reason.
    pub fn unsupported(id: &str, reason: &str) -> Self {
        Self::verdict(id, "unsupported").reason(reason)
    }
    pub fn declared(mut self, basis: &str, scope: &str, checked_by: &str) -> Self {
        (self.basis, self.scope, self.checked_by) =
            (basis.to_owned(), scope.to_owned(), checked_by.to_owned());
        self
    }
    #[must_use]
    pub fn by(mut self, checked_by: &str) -> Self {
        checked_by.clone_into(&mut self.checked_by);
        self
    }
    #[must_use]
    pub fn scope(mut self, scope: &str) -> Self {
        scope.clone_into(&mut self.scope);
        self
    }
    pub fn from(mut self, sources: &[&str]) -> Self {
        self.from = sources.iter().map(|source| (*source).to_owned()).collect();
        self
    }
    pub fn state(mut self, state: &str) -> Self {
        self.state = Some(state.to_owned());
        self
    }
    pub fn relation(mut self, relation: &str) -> Self {
        self.relation = Some(relation.to_owned());
        self
    }
    pub fn reason(mut self, reason: &str) -> Self {
        self.reason = Some(super::clip(reason, 200));
        self
    }
    pub fn step(mut self, step: &str) -> Self {
        self.anchor.get_or_insert_with(Anchor::default).step = Some(step.to_owned());
        self
    }
    pub fn adapter(mut self, adapter: &str) -> Self {
        self.anchor.get_or_insert_with(Anchor::default).adapter = Some(adapter.to_owned());
        self
    }
    pub fn layers(mut self, layers: &[&str]) -> Self {
        self.anchor.get_or_insert_with(Anchor::default).layers =
            Some(layers.iter().map(|layer| (*layer).to_owned()).collect());
        self
    }
    pub fn rule(mut self, rule: usize) -> Self {
        self.anchor.get_or_insert_with(Anchor::default).rule = Some(rule as u64);
        self
    }
    /// At most 64 breakdown rows are kept; the value above them stays exact.
    pub fn parts(mut self, parts: impl IntoIterator<Item = Part>) -> Self {
        self.parts = parts.into_iter().take(MAX_PARTS).collect();
        self
    }
    pub fn passed(&self) -> bool {
        self.state.as_deref() == Some("pass")
    }
}
pub fn verdict(holds: bool) -> &'static str {
    if holds { "pass" } else { "fail" }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Artifact {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub role: String,
    pub profile: Option<String>,
    pub media_type: String,
    pub bytes: u64,
    pub sha256: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    pub role: String,
    pub id: String,
    pub bytes: u64,
    pub sha256: String,
    /// Who or what produced a record the caller supplied, as the record itself states.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supplied_by: Option<String>,
}
impl Evidence {
    pub fn of(role: &str, id: &str, bytes: &[u8]) -> Self {
        Self {
            role: role.to_owned(),
            id: id.to_owned(),
            bytes: bytes.len() as u64,
            sha256: regen_core::sha256(bytes),
            supplied_by: None,
        }
    }
    /// A record the caller supplied: an element list or a rule trace.
    pub fn supplied(role: &str, id: &str, bytes: &[u8], by: &str) -> Self {
        Self {
            supplied_by: Some(super::clip(by, 96)),
            ..Self::of(role, id, bytes)
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeasuredOver {
    pub universe: String,
    pub unit: String,
    pub relation: Option<String>,
    pub denominators: String,
    pub oracle: String,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KindRow {
    pub kind: String,
    pub class: String,
    pub universe: String,
    pub total: u64,
    pub mapped: u64,
    pub passthrough: u64,
    pub consumed: u64,
    pub excluded: u64,
    pub failed: u64,
    pub unknown: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}
impl KindRow {
    pub fn add(&mut self, disposition: &str) {
        self.total += 1;
        *match disposition {
            "mapped" => &mut self.mapped,
            "passthrough" => &mut self.passthrough,
            "consumed" => &mut self.consumed,
            "excluded" => &mut self.excluded,
            "failed" => &mut self.failed,
            _ => &mut self.unknown,
        } += 1;
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleRow {
    pub index: u64,
    pub universe: String,
    pub source: Option<String>,
    pub when: String,
    pub effect: String,
    pub target: Option<String>,
    pub code: Option<String>,
    pub label: String,
    pub fired: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inputs: Option<u64>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Implementation {
    pub adapter_id: String,
    pub version: String,
    pub package_sha256: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reference {
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    pub independence: String,
    pub cases: u64,
}
/// Environment-bound; the only member of a record that is not reproducible to the byte.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Timing {
    pub clock: String,
    pub span: String,
    pub repeats: u64,
    pub nanos_min: u64,
    pub nanos_median: u64,
    pub nanos_max: u64,
}
impl Timing {
    /// Minimum, median and maximum of the supplied monotonic durations of one span.
    pub fn of(span: &str, mut nanos: Vec<u64>) -> Option<Self> {
        nanos.sort_unstable();
        let (first, last) = (*nanos.first()?, *nanos.last()?);
        Some(Self {
            clock: "monotonic".to_owned(),
            span: span.to_owned(),
            repeats: nanos.len().min(1000) as u64,
            nanos_min: first,
            nanos_median: nanos[nanos.len() / 2],
            nanos_max: last,
        })
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub format: String,
    pub id: String,
    pub label: String,
    pub operation: String,
    pub disposition: String,
    pub conversion: Option<String>,
    pub implementation: Option<Implementation>,
    pub inputs: Vec<Artifact>,
    pub output: Option<Artifact>,
    pub evidence: Vec<Evidence>,
    pub measured: MeasuredOver,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<Reference>,
    pub metrics: Vec<Metric>,
    #[serde(default)]
    pub kinds: Vec<KindRow>,
    #[serde(default)]
    pub rules: Vec<RuleRow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timing: Option<Timing>,
    #[serde(default)]
    pub caveats: Vec<String>,
}
impl Record {
    pub fn metric(&self, id: &str) -> Option<&Metric> {
        self.metrics.iter().find(|metric| metric.id == id)
    }
    /// Insert law metrics where a reader expects them: after the fidelity shares, before the byte shares.
    pub fn insert_laws(&mut self, laws: Vec<Metric>) {
        let at = self
            .metrics
            .iter()
            .position(|metric| {
                metric.id.starts_with("bytes.")
                    || metric.id.starts_with("exercise.")
                    || metric.id.starts_with("size.")
            })
            .unwrap_or(self.metrics.len());
        self.metrics.splice(at..at, laws);
    }
    pub fn caveat(&mut self, caveat: &str) {
        if !self.caveats.iter().any(|known| known == caveat) {
            self.caveats.push(caveat.to_owned());
        }
    }
    /// The canonical bytes: compact JSON in member order.
    pub fn to_bytes(&self) -> regen_core::Result<Vec<u8>> {
        super::to_bytes(self)
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Population {
    pub cases: u64,
    pub completed: u64,
    pub refused: u64,
    pub invalid: u64,
    pub failed: u64,
    pub held: u64,
    pub missing: u64,
    pub manifest_sha256: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Member {
    pub id: String,
    pub label: String,
    pub adapter: Option<String>,
    pub disposition: String,
    pub record_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub headline: Vec<Metric>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoundTrip {
    pub inverse: String,
    pub preformatted: String,
    pub otherwise: String,
    pub except: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeldBy {
    pub test: String,
    pub file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corpus: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableInfo {
    pub rules: u64,
    pub sha256: Option<String>,
    pub round_trip: Option<RoundTrip>,
    pub held_by: Vec<HeldBy>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdapterEntry {
    pub id: String,
    pub source: String,
    pub target: String,
    pub table: TableInfo,
    pub metrics: Vec<Metric>,
    pub rules: Vec<RuleRow>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kinds: Vec<KindRow>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Set {
    pub format: String,
    pub title: String,
    pub population: Population,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<Reference>,
    pub members: Vec<Member>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub records: Vec<Record>,
    pub adapters: Vec<AdapterEntry>,
    pub metrics: Vec<Metric>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timing: Option<Timing>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub caveats: Vec<String>,
}
impl Set {
    pub fn to_bytes(&self) -> regen_core::Result<Vec<u8>> {
        super::to_bytes(self)
    }
}
