// SPDX-License-Identifier: Apache-2.0
//! The records of one conversion in their two forms.
//!
//! The per-unit form states every unit in full: `DispositionRecord[]` and a `ProvenanceMap`, each
//! `UnitRef` with its identity, span and path. The compact form states each unit once, as a row of a
//! unit table (`regen.source-units.compact/2`, one table for the source and one for the output), and
//! refers to it by occurrence from the dispositions (`regen.dispositions.compact/2`) and the provenance
//! (`regen.provenance.compact/1`). Reasons, artifacts and the operation are stated once a record.
//!
//! The two forms say the same: [`expand_dispositions`], [`expand_provenance`] and [`expand_units`]
//! write, from the compact records alone, the bytes the per-unit form has. A reader that wants rows
//! reads either form with [`dispositions`] and [`provenance`], one row at a time.
//!
//! What a digest binds: the digest of a record binds the bytes of the form it was written in. A
//! per-unit record is a function of the compact dispositions (or provenance) and the two unit tables,
//! so those three digests together bind what one per-unit digest binds.
//!
//! The codec lives in `regen_core::compact`, which the complete-record reader shares; this module
//! re-exports it beside the format-specific selection below.
pub use regen_core::compact::*;

/// The largest source artifact whose records are written per unit when the caller selects no form: 128 KiB.
///
/// Why this size: every tracked example, fixture and documentation input stays per unit with a margin (the
/// largest is 63,306 bytes; a test holds the margin), so the records that exist keep their bytes, and the
/// per-unit records of a requirements file of this size fit both capacities. Above it a run writes the compact
/// form, and a format recorded token by token is recorded with its lexical leaves and syntax units as groups.
pub const PER_UNIT_SOURCE_BYTES: usize = regen_core::evidence::Summary::LEXICAL_THRESHOLD_BYTES;
/// Whether a profile's typed values have addresses a compact record can refer to: the profiles with a
/// typed-value address model. The others (CommonMark and the two front-matter profiles) are recorded per
/// unit at any size, as before, and refuse an explicit selection of the compact form.
pub const fn addressed(profile: crate::Profile) -> bool {
    matches!(
        profile,
        crate::Profile::Json
            | crate::Profile::Yaml
            | crate::Profile::Toml
            | crate::Profile::Jsonl
            | crate::Profile::Csv
            | crate::Profile::Tsv
            | crate::Profile::Xml
            | crate::Profile::Xhtml
            | crate::Profile::Html
            | crate::Profile::AsciiDoc
    ) || crate::has_document_view(profile)
        || crate::is_workload(profile)
}
/// The initial form `auto` selects: compact above [`PER_UNIT_SOURCE_BYTES`] where both profiles
/// are [`addressed`]; per unit otherwise. An automatic conversion can also write compact records
/// when its per-unit dispositions or provenance exceed the declared report limit.
pub const fn compact_by_default(
    source: crate::Profile,
    target: crate::Profile,
    source_bytes: usize,
) -> bool {
    source_bytes > PER_UNIT_SOURCE_BYTES && addressed(source) && addressed(target)
}
/// The result schema of a provider that may write the compact form: the per-unit results and the three carriers.
pub const COMPACT_RESULT_SCHEMA_BYTES: &[u8] =
    include_bytes!("../contracts/compact-results.schema.json");
pub const COMPACT_RESULT_SCHEMA_ID: &str = "urn:regen:formats:compact-results:1";
/// The source units a record row stands for: a grouped lexical row (`["leaves", N]`) or syntax row
/// (`[..., "units", N]`) stands for `N`, every other row for one.
#[must_use]
pub fn represented(universe: regen_core::contracts::Universe, path: &[&str]) -> u64 {
    use regen_core::contracts::Universe;
    let stated = |marker: &str| match path {
        [.., named, count] if *named == marker => count.parse::<u64>().ok(),
        _ => None,
    };
    match universe {
        Universe::LexicalTrivia if path.len() == 2 => stated("leaves"),
        Universe::Syntax => stated("units"),
        _ => None,
    }
    .unwrap_or(1)
}
/// The outcomes of a run's source units, counted where the provider decides each one: what a summary states,
/// without a row, a table or a record stream. Universes and outcomes are in the order of [`Tally::UNIVERSES`]
/// and [`Tally::OUTCOMES`]; a universe no unit of the run belongs to stays unmeasured.
#[derive(Debug, Default)]
pub struct Tally {
    pub(crate) grouped: std::cell::Cell<bool>,
    cells: std::cell::RefCell<[Option<[u64; 6]>; 6]>,
    /// Carried and unknown raw HTML pieces of a Markdown or HTML source, as a report counts them.
    raw: std::cell::Cell<(u64, u64)>,
}
impl Tally {
    /// Whether this conversion grouped spelling and syntax units for the record.
    #[must_use]
    pub fn lexical_grouping(&self) -> bool {
        self.grouped.get()
    }

    pub const UNIVERSES: [regen_core::contracts::Universe; 6] = [
        regen_core::contracts::Universe::SourceBytes,
        regen_core::contracts::Universe::LexicalTrivia,
        regen_core::contracts::Universe::Syntax,
        regen_core::contracts::Universe::TypedValues,
        regen_core::contracts::Universe::DomainObligations,
        regen_core::contracts::Universe::ProgramBranches,
    ];
    pub const OUTCOMES: [&'static str; 6] = [
        "mapped",
        "consumed",
        "passthrough",
        "excluded",
        "failed",
        "unknown",
    ];
    pub(crate) fn add_count(
        &self,
        universe: regen_core::contracts::Universe,
        disposition: &str,
        amount: u64,
    ) -> regen_core::Result<()> {
        use regen_core::contracts::Universe;
        // Every universe has its cell; a new one does not compile until it has.
        let at = match universe {
            Universe::SourceBytes => 0,
            Universe::LexicalTrivia => 1,
            Universe::Syntax => 2,
            Universe::TypedValues => 3,
            Universe::DomainObligations => 4,
            Universe::ProgramBranches => 5,
        };
        let outcome = Self::OUTCOMES
            .iter()
            .position(|known| *known == disposition)
            .ok_or_else(|| {
                regen_core::Error::new(
                    regen_core::contracts::Disposition::ProviderError,
                    "summary_outcome",
                    format!("a summary has no counter for the outcome {disposition:?}"),
                )
            })?;
        let mut cells = self.cells.borrow_mut();
        if let Some(cell) = cells.get_mut(at) {
            let counts = cell.get_or_insert_default();
            if let Some(count) = counts.get_mut(outcome) {
                *count = count
                    .checked_add(amount)
                    .ok_or_else(|| regen_core::Error::limit("summary count"))?;
            }
        }
        Ok(())
    }
    /// Count one decided unit, weighted by the source units it stands for.
    ///
    /// # Errors
    ///
    /// An outcome a summary has no counter for, which is an internal error and names the outcome: a new
    /// disposition fails here instead of being counted in another one. A count beyond `u64`.
    pub fn add(
        &self,
        universe: regen_core::contracts::Universe,
        path: &[&str],
        disposition: &str,
    ) -> regen_core::Result<()> {
        use regen_core::contracts::Universe;
        self.add_count(universe, disposition, represented(universe, path))?;
        if universe == Universe::TypedValues
            && path
                .last()
                .is_some_and(|kind| matches!(*kind, "html" | "inline-html"))
        {
            let (carried, unknown) = self.raw.get();
            self.raw.set(match disposition {
                "mapped" | "passthrough" => (carried + 1, unknown),
                "unknown" => (carried, unknown + 1),
                _ => (carried, unknown),
            });
        }
        Ok(())
    }
    /// Each universe's outcomes, in [`Tally::OUTCOMES`] order; `None` for a universe no unit belongs to.
    #[must_use]
    pub fn outcomes(&self) -> [Option<[u64; 6]>; 6] {
        *self.cells.borrow()
    }
    /// The carried and the unknown raw HTML pieces.
    #[must_use]
    pub fn raw_pieces(&self) -> (u64, u64) {
        self.raw.get()
    }
}

#[cfg(test)]
mod tally_tests {
    use super::{Tally, represented};
    use regen_core::contracts::Universe;

    /// A grouped row counts the units it stands for; each outcome lands in its universe's cell; a universe no
    /// unit belongs to stays unmeasured; raw HTML pieces count carried and unknown.
    #[test]
    fn a_tally_counts_the_units_each_decision_stands_for() -> regen_core::Result<()> {
        assert_eq!(represented(Universe::LexicalTrivia, &["leaves", "7"]), 7);
        assert_eq!(represented(Universe::Syntax, &["object", "units", "3"]), 3);
        assert_eq!(represented(Universe::TypedValues, &["units", "3"]), 1);
        let tally = Tally::default();
        tally.add(Universe::LexicalTrivia, &["leaves", "7"], "excluded")?;
        tally.add(Universe::TypedValues, &["html"], "mapped")?;
        tally.add(Universe::TypedValues, &["inline-html"], "unknown")?;
        tally.add(Universe::TypedValues, &["string"], "failed")?;
        let outcomes = tally.outcomes();
        let at = |universe| Tally::UNIVERSES.iter().position(|known| *known == universe);
        let of = |name| Tally::OUTCOMES.iter().position(|known| *known == name);
        let cell = |universe, name| {
            at(universe)
                .and_then(|u| outcomes.get(u).copied().flatten())
                .zip(of(name))
                .and_then(|(counts, o)| counts.get(o).copied())
        };
        assert_eq!(cell(Universe::LexicalTrivia, "excluded"), Some(7));
        assert_eq!(cell(Universe::TypedValues, "mapped"), Some(1));
        assert_eq!(cell(Universe::TypedValues, "failed"), Some(1));
        assert_eq!(
            at(Universe::Syntax).and_then(|u| outcomes.get(u).copied().flatten()),
            None
        );
        assert_eq!(tally.raw_pieces(), (1, 1));
        Ok(())
    }

    /// An outcome a summary has no counter for is an internal error that names it, and is counted nowhere.
    #[test]
    fn an_outcome_without_a_counter_is_refused() {
        let tally = Tally::default();
        let refused = tally
            .add(Universe::TypedValues, &["string"], "carried")
            .err();
        assert!(
            refused
                .as_ref()
                .is_some_and(|error| error.code == "summary_outcome"
                    && error.message.contains("\"carried\"")),
            "{refused:?}"
        );
        assert!(tally.outcomes().iter().all(Option::is_none));
    }

    /// Each universe is counted in its own cell, in the order of [`Tally::UNIVERSES`]: none falls into another.
    #[test]
    fn each_universe_is_counted_in_its_own_cell() -> regen_core::Result<()> {
        for (at, universe) in Tally::UNIVERSES.into_iter().enumerate() {
            let tally = Tally::default();
            tally.add(universe, &[], "mapped")?;
            let cells = tally.outcomes();
            for (other, cell) in cells.iter().enumerate() {
                assert_eq!(cell.is_some(), other == at, "{universe:?}");
            }
        }
        Ok(())
    }
}
