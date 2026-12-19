// SPDX-License-Identifier: Apache-2.0
//! `regen.requirements-loss/2`: the loss selection of a run and the named policies it records.
//! Declared by the contract package; implemented by work package E, which owns this module.
//!
//! A conversion between two requirements formats drops a unit only under a named policy. Three of the
//! policies are selected by the run (`residue`, `text`, `computed`); the others follow from the
//! conversion itself or from the mapping. A run that binds no selection selects nothing: the first unit
//! that only a selectable policy may drop stops the conversion with [`UNSELECTED`].
use crate::Context;
use regen_core::{Error, Result, contracts::Limits};

pub const FORMAT: &str = "regen.requirements-loss/2";
/// Spelling: comments, prefixes, attribute order, white space, adornments, wrapping, notes, the place of a statement. Always.
pub const NORMALIZATION: &str = "normalization-loss";
/// What only the source format has, and opaque units outside items. `residue: exclude`.
pub const RESIDUE: &str = "format-residue-loss";
/// Text constructs the target cannot spell; runs are kept. `text: reduce`.
pub const TEXT: &str = "rich-text-reduction";
/// Nothing in the file: defaults, predicates and derived fields exist and were not applied. `computed: authored-only`.
pub const AUTHORED: &str = "authored-values-only";
/// Back links and build-computed fields of a `needs.json`. With `residue: exclude`.
pub const COMPUTED_FIELDS: &str = "needs-computed-fields";
/// Sections and nesting, into `needs.json`. With `residue: exclude`.
pub const OUTLINE: &str = "outline-loss";
/// Items of a type, links of a type and attributes that the mapping maps to nothing, or does not carry.
pub const MAPPING: &str = "mapping-exclusion";
/// Every named policy with the selection that admits it.
pub const POLICIES: [(&str, &str); 7] = [
    (NORMALIZATION, "always"),
    (RESIDUE, "residue: exclude"),
    (TEXT, "text: reduce"),
    (AUTHORED, "computed: authored-only"),
    (COMPUTED_FIELDS, "residue: exclude"),
    (OUTLINE, "residue: exclude"),
    (MAPPING, "the mapping's null entries"),
];
/// The refusal of a conversion that meets a unit only an unselected policy may drop.
pub const UNSELECTED: &str = "req_loss_unselected";

/// The selection of one run. The default selects nothing: every member refuses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Loss {
    /// `residue: exclude`.
    pub residue: bool,
    /// `text: reduce`.
    pub reduce: bool,
    /// `computed: authored-only`.
    pub authored_only: bool,
}
impl Loss {
    /// Read a selection: a closed document that states all three members.
    pub fn parse(bytes: &[u8], limits: &Limits) -> Result<Self> {
        let bad = || {
            Error::invalid(
                "requirements_loss",
                "the loss selection is a regen.requirements-loss/2 document: residue exclude or refuse, text refuse or reduce, computed refuse or authored-only",
            )
        };
        let document = crate::json::Document::parse(bytes, limits)?;
        let root = document.root();
        root.closed(&["format", "residue", "text", "computed"])
            .map_err(|_| bad())?;
        let member = |name: &str| root.get(name).and_then(|value| value.string().ok());
        match (
            member("format"),
            member("residue"),
            member("text"),
            member("computed"),
        ) {
            (
                Some(FORMAT | "regen.requirements-loss/1"),
                Some(residue @ ("exclude" | "refuse")),
                Some(text @ ("refuse" | "reduce")),
                Some(computed @ ("refuse" | "authored-only")),
            ) => Ok(Self {
                residue: residue == "exclude",
                reduce: text == "reduce",
                authored_only: computed == "authored-only",
            }),
            _ => Err(bad()),
        }
    }
    /// The selection a run binds; nothing selected where it binds none.
    pub fn of(context: &Context<'_>, limits: &Limits) -> Result<Self> {
        match context.loss {
            Some(bytes) => Self::parse(bytes, limits),
            None => Ok(Self::default()),
        }
    }
    /// The selection as the closed document a run binds.
    pub fn document(&self) -> String {
        format!(
            "{{\"format\":\"{FORMAT}\",\"residue\":\"{}\",\"text\":\"{}\",\"computed\":\"{}\"}}",
            if self.residue { "exclude" } else { "refuse" },
            if self.reduce { "reduce" } else { "refuse" },
            if self.authored_only {
                "authored-only"
            } else {
                "refuse"
            }
        )
    }
    /// Whether the selection admits a policy.
    pub fn selects(&self, policy: &str) -> bool {
        match policy {
            RESIDUE | COMPUTED_FIELDS | OUTLINE => self.residue,
            TEXT => self.reduce,
            AUTHORED => self.authored_only,
            _ => true,
        }
    }
    /// Hold a unit that only `policy` may drop to the selection: refused with [`UNSELECTED`] where the run did not select it.
    pub fn require(&self, policy: &'static str, what: &str, offset: usize) -> Result<()> {
        if self.selects(policy) {
            return Ok(());
        }
        let selection = POLICIES
            .iter()
            .find(|(id, _)| *id == policy)
            .map_or("", |(_, selection)| selection);
        // The next step as a user writes it: this run's selection with the one member changed that admits the policy.
        let admitted = Self {
            residue: self.residue || matches!(policy, RESIDUE | COMPUTED_FIELDS | OUTLINE),
            reduce: self.reduce || policy == TEXT,
            authored_only: self.authored_only || policy == AUTHORED,
        };
        Err(crate::source::unsupported(
            UNSELECTED,
            format!(
                "the target has no place for {what}: converting drops it under the policy {policy}, which a run selects by stating {selection} in its loss selection; to convert with that loss, write {} to a file and pass it with --loss FILE",
                admitted.document()
            ),
            offset,
        ))
    }
}
/// How far a dropped address reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Extent {
    /// Every typed value at or below the address.
    Subtree,
    /// A text construct alone: the node, its name, its attributes and its content list, not the nodes it held, which the target keeps.
    Construct,
}
/// The excluding rule of a conversion's table by what identifies it there: its source kind (`*` for a rule of any kind) and its condition.
pub type By = (&'static str, &'static str);
/// One unit of the source that a conversion dropped: the address of its typed value in the source's tree
/// (`requirements::tree`, or the JSON pointer of a record member), how far it reaches, the named policy and, where the
/// conversion's table has one, the excluding rule that says so.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dropped {
    pub address: String,
    pub extent: Extent,
    pub policy: &'static str,
    pub rule: Option<By>,
}
/// What a conversion dropped, in the order it met the units.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Losses {
    pub dropped: Vec<Dropped>,
    /// Values the conversion places at another address of the output: from, to, and the carrying rule by its source kind and condition.
    pub moved: Vec<(String, crate::Destination, By)>,
    /// Once the source's step is done ([`Losses::view`]): where each value it moved stands in the view (from, to), by which
    /// an address of the view is stated at its address in the source.
    view: Option<Vec<(String, String)>>,
    /// The moves the target's step states, from an address of the view; [`Losses::finish`] states them from the source.
    later: Vec<(String, String, By)>,
}
/// One part of an address, escaped as a JSON pointer token.
pub fn token(part: &str) -> String {
    part.replace('~', "~0").replace('/', "~1")
}
/// Whether `address` is `prefix` or lies below it.
fn at_or_below(address: &str, prefix: &str) -> bool {
    address
        .strip_prefix(prefix)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}
/// An address of the view at its address in the source, through the nearest of the moves (from, to) that holds it.
fn through(moves: &[(String, String)], address: String) -> String {
    match moves
        .iter()
        .filter(|(_, to)| at_or_below(&address, to))
        .max_by_key(|(_, to)| to.len())
    {
        Some((from, to)) => format!("{from}{}", &address[to.len()..]),
        None => address,
    }
}
impl Losses {
    /// The source's step is done: the target's step states what it drops and moves at addresses of the view, which
    /// differ from those of the source where the source's step moved a value (an outline node after a dropped one).
    pub fn view(&mut self) {
        self.view = Some(
            self.moved
                .iter()
                .map(|(from, to, _)| (from.clone(), to.pointer().into_owned()))
                .collect(),
        );
    }
    /// The address in the source of an address of the view: through the nearest value the source's step moved.
    fn source_of(&self, address: String) -> String {
        match self.view.as_deref() {
            Some(moves) => through(moves, address),
            None => address,
        }
    }
    /// A value of the view the target's step drops: no move of the source's step carries it any longer.
    fn stated(&mut self, address: String) -> String {
        if self.view.is_some() {
            let moves = self.view.as_ref().map_or(0, Vec::len);
            let mut index = 0;
            self.moved.retain(|(_, to, _)| {
                index += 1;
                index > moves || !at_or_below(&to.pointer(), &address)
            });
        }
        self.source_of(address)
    }
    /// A unit dropped under a policy for which the table states no excluding rule of its own.
    pub fn drop(&mut self, address: impl Into<String>, policy: &'static str) {
        let address = self.stated(address.into());
        self.dropped.push(Dropped {
            address,
            extent: Extent::Subtree,
            policy,
            rule: None,
        });
    }
    /// A value placed at another address of the output, as a carrying rule of the table says.
    pub fn moved(&mut self, from: impl Into<String>, to: impl Into<String>, rule: By) {
        if self.view.is_some() {
            self.later.push((from.into(), to.into(), rule));
        } else {
            self.moved.push((from.into(), to.into().into(), rule));
        }
    }
    /// A unit dropped as an excluding rule of the table says; what stands below it goes by the same rule.
    pub fn drop_by(&mut self, address: impl Into<String>, policy: &'static str, rule: By) {
        let address = self.stated(address.into());
        self.dropped.push(Dropped {
            address,
            extent: Extent::Subtree,
            policy,
            rule: Some(rule),
        });
    }
    pub fn drop_construct(
        &mut self,
        address: impl Into<String>,
        policy: &'static str,
        rule: Option<By>,
    ) {
        let address = self.stated(address.into());
        self.dropped.push(Dropped {
            address,
            extent: Extent::Construct,
            policy,
            rule,
        });
    }
    /// The conversion is done: each move of the target's step is stated from the source. A value the source's step moved to the
    /// address the target's step moves on goes on to the new address, with everything below it.
    pub fn finish(&mut self) {
        let Some(moves) = self.view.take() else {
            return;
        };
        let count = moves.len().min(self.moved.len());
        for (from, to, rule) in std::mem::take(&mut self.later) {
            let carried = self.moved[..count]
                .iter()
                .any(|(_, earlier, _)| earlier.pointer() == from);
            let source = through(&moves, from.clone());
            for (_, earlier, _) in &mut self.moved[..count] {
                if let Some(suffix) = earlier.pointer().strip_prefix(&from)
                    && (suffix.is_empty() || suffix.starts_with('/'))
                {
                    *earlier = format!("{to}{suffix}").into();
                }
            }
            if !carried {
                self.moved.push((source, to.into(), rule));
            }
        }
    }
    /// The policy a typed value of the source was dropped under: that of the nearest dropped address that reaches it.
    pub fn policy_of(&self, address: &str) -> Option<&'static str> {
        self.dropped
            .iter()
            .filter(
                |dropped| match address.strip_prefix(dropped.address.as_str()) {
                    Some("") => true,
                    Some(rest) if rest.starts_with('/') => {
                        dropped.extent == Extent::Subtree || !rest[1..].contains('/')
                    }
                    _ => false,
                },
            )
            .max_by_key(|dropped| dropped.address.len())
            .map(|dropped| dropped.policy)
    }
}
