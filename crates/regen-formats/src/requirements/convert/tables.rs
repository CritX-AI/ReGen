// SPDX-License-Identifier: Apache-2.0
//! The rule tables of the conversions this package implements: the frozen twins under
//! `contracts/requirements/rules/`, read once and held for the life of the process. A table is the
//! twin's own bytes, so the two cannot differ; `tests/requirements.rs` holds each to its conversion.
use crate::Profile;
use crate::rules::{Adapter, Effect, HeldBy, RoundTrip, Rule, Table, TableEffect};
use std::sync::OnceLock;

fn keep(text: &str) -> &'static str {
    Box::leak(text.to_owned().into_boxed_str())
}
fn path(parts: &[String]) -> &'static [&'static str] {
    Box::leak(
        parts
            .iter()
            .map(|part| keep(part))
            .collect::<Vec<_>>()
            .into_boxed_slice(),
    )
}
/// The profile a twin names: by its id.
fn profile(id: &str) -> Profile {
    [
        Profile::Json,
        Profile::Csv,
        Profile::Tsv,
        Profile::Jsonl,
        Profile::Toml,
        Profile::Reqif,
        Profile::RstNeeds,
        Profile::NeedsJson,
        Profile::Sysml,
        Profile::SysmlJson,
    ]
    .into_iter()
    .find(|profile| profile.id() == id)
    .unwrap_or_else(|| panic!("a frozen rule table names the profile {id}"))
}
fn adapter(twin: &str) -> &'static Adapter {
    let table = Table::parse(twin.as_bytes())
        .unwrap_or_else(|error| panic!("a frozen rule table is closed data: {}", error.message));
    let rules: Vec<Rule> = table
        .rules
        .iter()
        .map(|rule| Rule {
            universe: ["typed_values", "syntax", "lexical_trivia", "source_bytes"]
                .into_iter()
                .find(|universe| *universe == rule.universe)
                .expect("a parsed table names a known universe"),
            source: rule.source.as_deref().map(path),
            when: keep(&rule.when),
            effect: match &rule.effect {
                TableEffect::Mapped { target } if rule.rewrites() => Effect::Rewritten {
                    target: path(target),
                },
                TableEffect::Mapped { target } => Effect::Mapped {
                    target: path(target),
                },
                TableEffect::Excluded => Effect::Excluded,
                TableEffect::Refused { code } => Effect::Refused { code: keep(code) },
            },
        })
        .collect();
    let held: Vec<HeldBy> = table
        .held_by
        .iter()
        .map(|held| HeldBy {
            test: keep(&held.test),
            file: keep(&held.file),
            corpus: keep(&held.corpus),
        })
        .collect();
    Box::leak(Box::new(Adapter {
        id: keep(&table.id),
        source: profile(&table.source),
        target: profile(&table.target),
        rules: Box::leak(rules.into_boxed_slice()),
        round_trip: table.round_trip.as_ref().map(|trip| RoundTrip {
            inverse: keep(&trip.inverse),
            preformatted: keep(&trip.preformatted),
            otherwise: keep(&trip.otherwise),
            except: keep(&trip.except),
        }),
        held_by: Box::leak(held.into_boxed_slice()),
    }))
}
macro_rules! twin {
    ($name:literal) => {
        adapter(include_str!(concat!(
            "../../../contracts/requirements/rules/",
            $name,
            ".rules.json"
        )))
    };
}
/// One table beside each conversion this build runs, in the order of the conversion registry.
pub(super) fn all() -> &'static [&'static Adapter] {
    static ALL: OnceLock<Vec<&'static Adapter>> = OnceLock::new();
    ALL.get_or_init(|| {
        #[cfg_attr(not(any(feature="sysml-json", all(feature="reqif",feature="rst"),all(feature="reqif",feature="sysml"),all(feature="rst",feature="sysml"))),expect(unused_mut, reason="J-INTERFACE: a build with no matching conversion has no enabled table to append"))]
        let mut all: Vec<&'static Adapter> = Vec::new();
        #[cfg(all(feature = "reqif", feature = "rst"))]
        all.extend([twin!("reqif-to-rst-needs"), twin!("rst-needs-to-reqif")]);
        #[cfg(all(feature = "reqif", feature = "sysml"))]
        all.extend([twin!("reqif-to-sysml"), twin!("sysml-to-reqif")]);
        #[cfg(all(feature = "rst", feature = "sysml"))]
        all.extend([twin!("rst-needs-to-sysml"), twin!("sysml-to-rst-needs")]);
        #[cfg(feature = "sysml-json")]
        all.extend([
            twin!("sysml-json-to-json-checked"),
            twin!("json-to-sysml-json-checked"),
        ]);
        #[cfg(feature = "sysml-json")]
        all.extend([twin!("sysml-json-to-sysml"), twin!("sysml-to-sysml-json")]);
        #[cfg(all(feature = "sysml-json", feature = "reqif"))]
        all.extend([twin!("sysml-json-to-reqif"), twin!("reqif-to-sysml-json")]);
        #[cfg(all(feature = "sysml-json", feature = "rst"))]
        all.extend([
            twin!("sysml-json-to-rst-needs"),
            twin!("rst-needs-to-sysml-json"),
        ]);
        #[cfg(all(feature = "reqif", feature = "rst"))]
        all.push(twin!("reqif-to-needs-config"));
        all.extend([
            twin!("json-records-to-requirements"),
            twin!("json-table-to-requirements"),
            twin!("requirements-to-json-records"),
        ]);
        #[cfg(feature = "csv")]
        all.extend([twin!("csv-table-to-requirements"), twin!("tsv-table-to-requirements")]);
        #[cfg(feature = "jsonl")]
        all.push(twin!("jsonl-table-to-requirements"));
        all
    })
}
