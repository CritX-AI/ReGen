// SPDX-License-Identifier: Apache-2.0
use crate::{
    Profile,
    rules::{Adapter, Effect, HeldBy, RoundTrip, Rule, SPELLING, value},
};
const fn refuse(
    source: Option<&'static [&'static str]>,
    code: &'static str,
    when: &'static str,
) -> Rule {
    Rule {
        universe: "typed_values",
        source,
        when,
        effect: Effect::Refused { code },
    }
}
const fn syntax(path: &'static [&'static str]) -> Rule {
    Rule {
        source: Some(path),
        ..SPELLING[0]
    }
}
const HELD: &[HeldBy] = &[HeldBy {
    test: "csv_tables_and_inverse",
    file: "crates/regen-formats/tests/csv.rs",
    corpus: "authored CSV and JSON Lines",
}];
const TSV_HELD: &[HeldBy] = &[HeldBy {
    test: "tsv_tables_and_inverse",
    file: "crates/regen-formats/tests/csv.rs",
    corpus: "authored TSV, CSV, JSON and JSON Lines",
}];

const fn inverse(mode: &'static str, relation: &'static str) -> RoundTrip {
    RoundTrip {
        inverse: mode,
        preformatted: "bytes",
        otherwise: relation,
        except: "",
    }
}

// Keep the type paths specific to each profile. The two delimiters have
// identical spelling rules and restrictions on ordered string records.
macro_rules! table_rules {
    ($from:literal, $to:literal) => {
        &[
            value(&[], &[]),
            value(&[$from, "table"], &[$to, "table"]),
            value(&[$from, "record"], &[$to, "record"]),
            value(&[$from, "name"], &[$to, "name"]),
            value(&[$from, "field"], &[$to, "field"]),
            syntax(&[$from, "bom"]),
            syntax(&[$from, "quote"]),
            syntax(&[$from, "delimiter"]),
            syntax(&[$from, "record-end"]),
            syntax(&[$from, "terminal-lf"]),
            syntax(&[$from, "no-terminal-lf"]),
            SPELLING[0],
            SPELLING[1],
            SPELLING[2],
        ]
    };
}

macro_rules! to_objects {
    ($source:ident, $from:literal, $target:ident, $to:literal, $kind:literal, $held:ident) => {
        Adapter {
            id: concat!($from, "-to-", $to, "-checked"),
            source: Profile::$source,
            target: Profile::$target,
            rules: &[
                value(&[], &[]),
                Rule {
                    when: "at least one record",
                    ..value(&[$from, "table"], &[$to, $kind])
                },
                value(&[$from, "record"], &["json", "object"]),
                value(&[$from, "name"], &["json", "string-key"]),
                value(&[$from, "field"], &["json", "string"]),
                syntax(&[$from, "bom"]),
                syntax(&[$from, "quote"]),
                syntax(&[$from, "delimiter"]),
                syntax(&[$from, "record-end"]),
                syntax(&[$from, "terminal-lf"]),
                syntax(&[$from, "no-terminal-lf"]),
                SPELLING[0],
                SPELLING[1],
                SPELLING[2],
                refuse(
                    Some(&[$from, "table"]),
                    "csv_header_only",
                    "header without records",
                ),
            ],
            round_trip: Some(inverse(
                concat!($to, "-to-", $from, "-checked"),
                concat!($from, "-values"),
            )),
            held_by: $held,
        }
    };
}

macro_rules! from_objects {
    ($source:ident, $from:literal, $kind:literal, $target:ident, $to:literal, $held:ident, $($refusal:expr),+ $(,)?) => {
        Adapter {
            id: concat!($from, "-to-", $to, "-checked"),
            source: Profile::$source,
            target: Profile::$target,
            rules: &[
                value(&[], &[]),
                Rule {
                    when: "at least one record",
                    ..value(&[$from, $kind], &[$to, "table"])
                },
                Rule {
                    when: "same columns in order",
                    ..value(&["json", "object"], &[$to, "record"])
                },
                Rule {
                    when: "nonempty name",
                    ..value(&["json", "string-key"], &[$to, "name"])
                },
                value(&["json", "string"], &[$to, "field"]),
                SPELLING[0],
                SPELLING[1],
                SPELLING[2],
                $($refusal,)+
                refuse(Some(&["json", "object"]), "csv_no_columns", "first object empty"),
                refuse(Some(&["json", "string-key"]), "csv_empty_name", "empty name"),
                refuse(Some(&["json", "object"]), "csv_columns", "different members or order"),
                refuse(None, "csv_nul", "name or field contains NUL"),
                refuse(None, "csv_string", "non-string member"),
            ],
            round_trip: Some(inverse(concat!($to, "-to-", $from, "-checked"), concat!($from, "-values"))),
            held_by: $held,
        }
    };
}

macro_rules! adapters {
    ($profile:ident, $name:literal, $held:ident) => {
        [
            Adapter {
                id: "same-profile",
                source: Profile::$profile,
                target: Profile::$profile,
                rules: table_rules!($name, $name),
                round_trip: None,
                held_by: $held,
            },
            to_objects!(
                $profile,
                $name,
                Jsonl,
                "jsonl",
                "ordered-record-stream",
                $held
            ),
            to_objects!($profile, $name, Json, "json", "array", $held),
            from_objects!(
                Json,
                "json",
                "array",
                $profile,
                $name,
                $held,
                refuse(None, "csv_array", "non-array root"),
                refuse(Some(&["json", "array"]), "csv_no_records", "empty array"),
                refuse(None, "csv_object", "non-object record"),
            ),
            from_objects!(
                Jsonl,
                "jsonl",
                "ordered-record-stream",
                $profile,
                $name,
                $held,
                refuse(None, "csv_object", "non-object record"),
                refuse(
                    Some(&["jsonl", "ordered-record-stream"]),
                    "csv_no_records",
                    "empty stream"
                ),
            ),
        ]
    };
}

pub(crate) const CSV: [Adapter; 5] = adapters!(Csv, "csv", HELD);
pub(crate) const TSV: [Adapter; 5] = adapters!(Tsv, "tsv", TSV_HELD);
pub(crate) const EXCHANGE: [Adapter; 2] = [
    Adapter {
        id: "tsv-to-csv-checked",
        source: Profile::Tsv,
        target: Profile::Csv,
        rules: table_rules!("tsv", "csv"),
        round_trip: Some(inverse("csv-to-tsv-checked", "tsv-values")),
        held_by: TSV_HELD,
    },
    Adapter {
        id: "csv-to-tsv-checked",
        source: Profile::Csv,
        target: Profile::Tsv,
        rules: table_rules!("csv", "tsv"),
        round_trip: Some(inverse("tsv-to-csv-checked", "csv-values")),
        held_by: TSV_HELD,
    },
];
