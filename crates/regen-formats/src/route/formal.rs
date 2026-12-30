// SPDX-License-Identifier: Apache-2.0
//! Allocation-free path selection. Adjacency comes from the same declarations
//! as Route::checked. Chain::connect additionally checks installed readers and
//! obtains the actual adapters. No product bytes participate in discovery.
use crate::{Profile as P, is_requirements, is_workload};
use P::{
    AsciiDoc, CertAssuranceCase, CertExamination, CertPolicy, CertTestDiscovery, CommonMark,
    Compose, CritxAddBundle, CritxInventory, CritxPacket, CritxPlan, CritxRecord, Csv, Html, Json,
    Jsonl, NeedsJson, Reqif, Rst, RstNeeds, SqlPg, SqlSqlite, Sysml, SysmlJson, Toml,
    TomlFrontmatter, Tsv, Xhtml, Xml, Yaml, YamlFrontmatter,
};

/// Shape carried by a checked edge. The encoding of a document alone does
/// not identify the model its next consumer can use.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IrDomain {
    ValueTree,
    RecordTable,
    MarkupBlock,
    HtmlTable,
    SqlRelation,
    RequirementSet,
    WorkloadSpec,
    ArtifactManifest,
    PolicySet,
}

/// Classify every directed adapter, including projections and normalizers.
#[must_use]
pub fn domain(a: P, b: P) -> IrDomain {
    use IrDomain::{
        ArtifactManifest, HtmlTable, MarkupBlock, PolicySet, RecordTable, RequirementSet,
        SqlRelation, ValueTree, WorkloadSpec,
    };
    match (a, b) {
        (SqlPg | SqlSqlite, _) | (_, SqlPg | SqlSqlite) => SqlRelation,
        (Csv, Html) | (Html, Csv) => HtmlTable,
        (Rst, Json) | (Json, Rst) => RequirementSet,
        _ if is_requirements(a) || is_requirements(b) => RequirementSet,
        (CertPolicy | CritxPlan | CertAssuranceCase | CertExamination | CertTestDiscovery, _)
        | (_, CertPolicy | CritxPlan | CertAssuranceCase | CertExamination | CertTestDiscovery) => {
            PolicySet
        }
        _ if crate::is_foundation(a) || crate::is_foundation(b) => ArtifactManifest,
        _ if is_workload(a) || is_workload(b) => WorkloadSpec,
        (Csv | Tsv | Jsonl, _) | (_, Csv | Tsv | Jsonl) => RecordTable,
        (Json | Yaml | Toml, Json | Yaml | Toml) => ValueTree,
        _ => MarkupBlock,
    }
}

/// A change of domain requires a particular checked projection. In
/// particular, the JSON view of an XML tree cannot feed a SQL dump reader.
#[must_use]
pub fn compatible(a: P, pivot: P, b: P) -> bool {
    use IrDomain::{
        ArtifactManifest, HtmlTable, MarkupBlock, PolicySet, RecordTable, RequirementSet,
        SqlRelation, ValueTree, WorkloadSpec,
    };
    let (left, right) = (domain(a, pivot), domain(pivot, b));
    if left == right {
        return true;
    }
    match pivot {
        Json => left == ValueTree || right == ValueTree,
        Html => matches!(
            (left, right),
            (HtmlTable, MarkupBlock) | (MarkupBlock, HtmlTable)
        ),
        Csv => {
            matches!(left, RecordTable | HtmlTable | SqlRelation)
                || matches!(right, RecordTable | HtmlTable | SqlRelation)
                || (left == RequirementSet
                    && right == PolicySet
                    && matches!(b, CritxPlan | CertAssuranceCase | CertExamination))
        }
        Compose => left == WorkloadSpec && matches!(right, ArtifactManifest | PolicySet),
        CritxInventory => {
            matches!(a, CertAssuranceCase | CertExamination) && right == ArtifactManifest
        }
        _ => false,
    }
}

const COUNT: usize = CertExamination as usize + 1;
const _: () = assert!(COUNT <= 64);
const fn add(mut index: [u64; COUNT], group: &[(&str, P, P)]) -> [u64; COUNT] {
    let mut i = 0;
    while i < group.len() {
        let (_, from, to) = group[i];
        index[from as usize] |= 1 << (to as u8);
        i += 1;
    }
    index
}
const DIRECT: [u64; COUNT] = {
    let mut index = add([0; COUNT], crate::REQUIREMENTS_CONVERSIONS);
    let mut i = 0;
    while i < crate::DATA_GROUPS.len() {
        index = add(index, crate::DATA_GROUPS[i]);
        i += 1;
    }
    index
};

fn registered(a: P, b: P) -> bool {
    DIRECT[a as usize] & (1 << b as u8) != 0
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Via {
    nodes: [P; 6],
    len: usize,
}

impl Via {
    fn new() -> Self {
        Self {
            nodes: [Json; 6],
            len: 0,
        }
    }
    fn push(&mut self, p: P) -> Option<()> {
        *self.nodes.get_mut(self.len)? = p;
        self.len += 1;
        Some(())
    }
    pub(super) fn as_slice(&self) -> &[P] {
        self.nodes.get(..self.len).unwrap_or_default()
    }
    fn join(head: &[P], tail: &[P]) -> Option<Self> {
        let mut path = Self::new();
        for &p in head {
            path.push(p)?;
        }
        for &p in tail.iter().rev() {
            path.push(p)?;
        }
        (path.len > 0).then_some(path)
    }
}

fn markup(p: P) -> bool {
    matches!(p, CommonMark | AsciiDoc | Rst | Html | Xhtml | Xml)
}
fn transport(p: P) -> bool {
    markup(p) || matches!(p, Csv | Tsv | Jsonl | SqlPg | SqlSqlite)
}

// Intermediates from an endpoint toward (but excluding) the CSV pivot.
// Importing a plan makes a recipe, whereas export uses the criteria view.
fn leg(p: P, from: bool) -> Option<&'static [P]> {
    match p {
        Csv | Tsv | Jsonl | Html | SqlPg | SqlSqlite | RstNeeds | Compose | CritxInventory
        | CertPolicy | CertTestDiscovery | CertAssuranceCase | CertExamination => Some(&[]),
        CritxPlan => Some(if from { &[RstNeeds] } else { &[] }),
        CritxRecord if from => Some(&[]),
        CritxPacket | CritxRecord => Some(&[CritxInventory]),
        CritxAddBundle if from => Some(&[CritxInventory]),
        CommonMark | AsciiDoc | Rst | Xhtml => Some(&[Html]),
        Xml => Some(&[Xhtml, Html]),
        _ if is_requirements(p) => Some(&[RstNeeds]),
        _ if is_workload(p) => Some(&[Compose]),
        _ => None,
    }
}

fn table(a: P, b: P) -> Option<Via> {
    let mut path = Via::new();
    for &p in leg(a, true)? {
        path.push(p)?;
    }
    if a != Csv && b != Csv {
        path.push(Csv)?;
    }
    for &p in leg(b, false)?.iter().rev() {
        path.push(p)?;
    }
    (path.len > 0).then_some(path)
}

fn tree(a: P, b: P) -> Option<Via> {
    // Leaf markup <-> HTML <-> XHTML <-> XML <-> JSON <-> YAML/TOML.
    let position = |p| match p {
        CommonMark | AsciiDoc | Rst => Some(0),
        Html => Some(1),
        Xhtml => Some(2),
        Xml => Some(3),
        Json => Some(4),
        Yaml | Toml => Some(5),
        _ => None,
    };
    let (x, y) = (position(a)?, position(b)?);
    let steps = [CommonMark, Html, Xhtml, Xml, Json];
    let path = steps.get(x.min(y) + 1..x.max(y))?;
    if x < y {
        Via::join(path, &[])
    } else {
        Via::join(&[], path)
    }
}

/// The default path is a function of its endpoints, never a graph search
/// through arbitrary byte-compatible formats.
pub(super) fn select(a: P, b: P) -> Option<Via> {
    if a == b || registered(a, b) {
        return None;
    }
    let via: &[P] = match (a, b) {
        (CritxPacket | CritxAddBundle, Jsonl)
        | (Jsonl, CritxPacket | CritxRecord)
        | (CertExamination | CertAssuranceCase, CritxPacket) => &[CritxInventory],
        (w, Jsonl) | (Jsonl, w) if is_workload(w) => &[Compose],
        (Compose, CritxPacket | CritxRecord) => &[CritxInventory],
        (w, CritxInventory) if is_workload(w) => &[Compose],
        (w, CritxPacket | CritxRecord) if is_workload(w) => &[Compose, CritxInventory],
        (CritxPlan | CertPolicy | CertAssuranceCase | CertExamination, p) if is_requirements(p) => {
            &[RstNeeds]
        }
        (p, CritxPlan | CertAssuranceCase | CertExamination) if is_requirements(p) => {
            return table(a, b);
        }
        (CertAssuranceCase, CritxPlan | CertExamination) => &[RstNeeds, Csv],
        (YamlFrontmatter | TomlFrontmatter, Yaml | Toml)
        | (Yaml | Toml, YamlFrontmatter | TomlFrontmatter) => &[Json],
        (NeedsJson, Yaml | Toml) => &[RstNeeds, Json],
        (Yaml | Toml, NeedsJson) => &[Json, RstNeeds],
        (NeedsJson, Json | Reqif | Sysml | SysmlJson)
        | (Json | Reqif | Sysml | SysmlJson, NeedsJson) => &[RstNeeds],
        (Jsonl | Csv | Tsv | SqlPg | SqlSqlite | Reqif, Yaml)
        | (Yaml, Jsonl | Csv | Tsv | SqlPg | SqlSqlite)
        | (Yaml | Toml, Reqif | Rst | RstNeeds | Sysml | SysmlJson)
        | (Rst | RstNeeds | Sysml | SysmlJson, Yaml | Toml) => &[Json],
        _ if (markup(a) && markup(b))
            || matches!(a, Json | Yaml | Toml)
            || matches!(b, Json | Yaml | Toml) =>
        {
            return tree(a, b);
        }
        _ if transport(a) || transport(b) => return table(a, b),
        _ => return None,
    };
    Via::join(via, &[])
}

// The same list generates the match and the test axis. The match catches
// future variants even after the last discriminant used to compute COUNT.
#[cfg(any(test, kani))]
macro_rules! profile_axis {
    ($($name:ident),+ $(,)?) => {
        const AXIS: &[P; COUNT] = &[$(P::$name),+];
        const _: () = {
            let mut seen = 0u64;
            let mut rest = AXIS.as_slice();
            while let [p, tail @ ..] = rest {
                let bit = match p {
                    $(P::$name)|+ => 1u64 << (*p as u8),
                };
                assert!(seen & bit == 0);
                seen |= bit;
                rest = tail;
            }
        };
    };
}

#[cfg(any(test, kani))]
profile_axis!(
    Json,
    Yaml,
    Toml,
    Jsonl,
    Csv,
    Tsv,
    SqlPg,
    SqlSqlite,
    CommonMark,
    AsciiDoc,
    Rst,
    Html,
    YamlFrontmatter,
    TomlFrontmatter,
    Xml,
    Xhtml,
    Reqif,
    RstNeeds,
    NeedsJson,
    Sysml,
    SysmlJson,
    Compose,
    Quadlet,
    K8s,
    Pod,
    Nixos,
    Ansible,
    Terraform,
    Puppet,
    Chef,
    Salt,
    CritxInventory,
    CritxPacket,
    CritxBinder,
    CritxPlan,
    CritxAddBundle,
    CritxRecord,
    CertPolicy,
    CertTestDiscovery,
    CertAssuranceCase,
    CertExamination,
);

#[cfg(any(test, kani))]
fn checked_selection(a: P, b: P) -> Option<Via> {
    let path = select(a, b);
    assert_eq!(path, select(a, b));
    assert_eq!(domain(a, b), domain(b, a));
    if a == b || registered(a, b) {
        assert!(path.is_none());
    }
    // Only the frontmatter bridge is bidirectional here. A bundle
    // projects to an inventory, which cannot reconstruct the bundle.
    if matches!(
        (a, b),
        (YamlFrontmatter | TomlFrontmatter, Yaml | Toml)
            | (Yaml | Toml, YamlFrontmatter | TomlFrontmatter)
    ) {
        assert!(path.is_some_and(|via| via.as_slice() == [Json]));
    }
    if a == CritxAddBundle && b == Jsonl {
        assert!(path.is_some_and(|via| via.as_slice() == [CritxInventory]));
    }
    if a == Jsonl && b == CritxAddBundle {
        assert!(path.is_none());
    }
    path
}

#[cfg(any(test, kani))]
fn invariants(a: P, b: P, via: Via) {
    assert!(!registered(a, b) && a != b);
    assert!((1..=6).contains(&via.len));
    let mut seen = 1u64 << (a as u8);
    let mut previous = None;
    let mut from = a;
    for i in 0..=via.len {
        let to = if i == via.len { b } else { via.nodes[i] };
        let bit = 1u64 << (to as u8);
        assert!(seen & bit == 0);
        seen |= bit;
        assert!(registered(from, to));
        if let Some(p) = previous {
            assert!(compatible(p, from, to));
        }
        previous = Some(from);
        from = to;
    }
}

#[cfg(kani)]
#[kani::proof]
#[kani::unwind(7)]
fn selected_paths_compose() {
    let x: u8 = kani::any();
    let y: u8 = kani::any();
    kani::assume(x < AXIS.len() as u8 && y < AXIS.len() as u8);
    let a = AXIS[x as usize];
    let b = AXIS[y as usize];
    let path = checked_selection(a, b);
    kani::cover!(a == b, "identity stays direct");
    kani::cover!(
        a == P::CritxBinder && b == Json && registered(a, b),
        "binder export"
    );
    kani::cover!(
        path.is_none() && a != b && registered(a, b),
        "direct precedence"
    );
    kani::cover!(
        path.is_none() && is_workload(a) && is_requirements(b),
        "separate domains"
    );
    if let Some(via) = path {
        invariants(a, b, via);
        kani::cover!(via.len == 1, "one intermediate");
        kani::cover!(via.len >= 4, "long chain");
        kani::cover!(a == SqlPg && b == CritxPacket, "SQL to manifest");
        kani::cover!(
            a == YamlFrontmatter && b == Toml,
            "YAML frontmatter via JSON"
        );
        kani::cover!(
            a == TomlFrontmatter && b == Yaml,
            "TOML frontmatter via JSON"
        );
        kani::cover!(a == CritxAddBundle && b == Jsonl, "bundle via inventory");
    }
}

#[cfg(kani)]
#[kani::proof]
#[kani::unwind(7)]
fn via_capacity() {
    let mut path = Via::new();
    for _ in 0..6 {
        let index: u8 = kani::any();
        kani::assume(index < AXIS.len() as u8);
        // J-TEST: select from the complete axis under the bound above.
        let node = AXIS[index as usize];
        let before = path;
        assert!(path.push(node).is_some());
        assert!(path.len == before.len + 1);
        assert!(path.as_slice().starts_with(before.as_slice()));
        assert!(path.as_slice().last() == Some(&node));
    }
    let full = path;
    assert!(path.push(Json).is_none());
    assert!(path == full);
    kani::cover!(
        path.len == 6,
        "overflow leaves the six intermediates intact"
    );
}

#[cfg(all(test, feature = "json"))]
#[test]
fn all_profile_pairs_compose() {
    use super::{Route, chain::Chain};
    for &a in AXIS {
        for &b in AXIS {
            assert_eq!(
                registered(a, b),
                Route::checked().any(|r| (r.key().1, r.key().2) == (a, b))
            );
            let selected = checked_selection(a, b);
            let path = Chain::select(a, b);
            if !a.available() || !b.available() {
                assert!(path.is_none());
                continue;
            }
            if let Some(via) = selected {
                invariants(a, b, via);
                let mut from = a;
                let available = via.as_slice().iter().copied().chain([b]).all(|to| {
                    let hop = Route::select(None, from, to);
                    from = to;
                    hop.and_then(Route::plain).is_some()
                });
                assert_eq!(path.is_some(), available, "{a:?} -> {b:?}");
                if let Some(chain) = path {
                    assert!(chain.via().eq(via.as_slice().iter().copied()));
                    assert!(Chain::select_explicit(a, b, via.as_slice()).is_some());
                    assert!(
                        chain
                            .steps()
                            .iter()
                            .all(|step| Route::checked().any(|r| r.key() == step.key()))
                    );
                }
            } else {
                assert!(path.is_none());
            }
        }
    }
    assert!(Chain::select_explicit(Xml, Reqif, &[Json]).is_none());
    assert!(Chain::select_explicit(Compose, RstNeeds, &[Csv]).is_none());
}
