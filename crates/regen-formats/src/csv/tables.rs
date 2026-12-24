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
pub(crate) const ALL: [Adapter; 5] = [
    Adapter {
        id: "same-profile",
        source: Profile::Csv,
        target: Profile::Csv,
        rules: &[
            value(&[], &[]),
            value(&["csv", "table"], &["csv", "table"]),
            value(&["csv", "record"], &["csv", "record"]),
            value(&["csv", "name"], &["csv", "name"]),
            value(&["csv", "field"], &["csv", "field"]),
            syntax(&["csv", "bom"]),
            syntax(&["csv", "quote"]),
            syntax(&["csv", "delimiter"]),
            syntax(&["csv", "record-end"]),
            syntax(&["csv", "terminal-lf"]),
            syntax(&["csv", "no-terminal-lf"]),
            SPELLING[0],
            SPELLING[1],
            SPELLING[2],
        ],
        round_trip: None,
        held_by: HELD,
    },
    Adapter {
        id: "csv-to-jsonl-checked",
        source: Profile::Csv,
        target: Profile::Jsonl,
        rules: &[
            value(&[], &[]),
            Rule {
                when: "at least one record",
                ..value(&["csv", "table"], &["jsonl", "ordered-record-stream"])
            },
            value(&["csv", "record"], &["json", "object"]),
            value(&["csv", "name"], &["json", "string-key"]),
            value(&["csv", "field"], &["json", "string"]),
            syntax(&["csv", "bom"]),
            syntax(&["csv", "quote"]),
            syntax(&["csv", "delimiter"]),
            syntax(&["csv", "record-end"]),
            syntax(&["csv", "terminal-lf"]),
            syntax(&["csv", "no-terminal-lf"]),
            SPELLING[0],
            SPELLING[1],
            SPELLING[2],
            refuse(
                Some(&["csv", "table"]),
                "csv_header_only",
                "header without records",
            ),
        ],
        round_trip: Some(RoundTrip {
            inverse: "jsonl-to-csv-checked",
            preformatted: "bytes",
            otherwise: "csv-values",
            except: "",
        }),
        held_by: HELD,
    },
    Adapter {
        id: "csv-to-json-checked",
        source: Profile::Csv,
        target: Profile::Json,
        rules: &[
            value(&[], &[]),
            Rule {
                when: "at least one record",
                ..value(&["csv", "table"], &["json", "array"])
            },
            value(&["csv", "record"], &["json", "object"]),
            value(&["csv", "name"], &["json", "string-key"]),
            value(&["csv", "field"], &["json", "string"]),
            syntax(&["csv", "bom"]),
            syntax(&["csv", "quote"]),
            syntax(&["csv", "delimiter"]),
            syntax(&["csv", "record-end"]),
            syntax(&["csv", "terminal-lf"]),
            syntax(&["csv", "no-terminal-lf"]),
            SPELLING[0],
            SPELLING[1],
            SPELLING[2],
            refuse(
                Some(&["csv", "table"]),
                "csv_header_only",
                "header without records",
            ),
        ],
        round_trip: Some(RoundTrip {
            inverse: "json-to-csv-checked",
            preformatted: "bytes",
            otherwise: "csv-values",
            except: "",
        }),
        held_by: HELD,
    },
    Adapter {
        id: "json-to-csv-checked",
        source: Profile::Json,
        target: Profile::Csv,
        rules: &[
            value(&[], &[]),
            Rule {
                when: "at least one record",
                ..value(&["json", "array"], &["csv", "table"])
            },
            Rule {
                when: "same columns in order",
                ..value(&["json", "object"], &["csv", "record"])
            },
            Rule {
                when: "nonempty name",
                ..value(&["json", "string-key"], &["csv", "name"])
            },
            value(&["json", "string"], &["csv", "field"]),
            SPELLING[0],
            SPELLING[1],
            SPELLING[2],
            refuse(None, "csv_array", "non-array root"),
            refuse(Some(&["json", "array"]), "csv_no_records", "empty array"),
            refuse(None, "csv_object", "non-object record"),
            refuse(
                Some(&["json", "object"]),
                "csv_no_columns",
                "first object empty",
            ),
            refuse(
                Some(&["json", "string-key"]),
                "csv_empty_name",
                "empty name",
            ),
            refuse(
                Some(&["json", "object"]),
                "csv_columns",
                "different members or order",
            ),
            refuse(None, "csv_nul", "name or field contains NUL"),
            refuse(None, "csv_string", "non-string member"),
        ],
        round_trip: Some(RoundTrip {
            inverse: "csv-to-json-checked",
            preformatted: "bytes",
            otherwise: "json-values",
            except: "",
        }),
        held_by: HELD,
    },
    Adapter {
        id: "jsonl-to-csv-checked",
        source: Profile::Jsonl,
        target: Profile::Csv,
        rules: &[
            value(&[], &[]),
            Rule {
                when: "at least one record",
                ..value(&["jsonl", "ordered-record-stream"], &["csv", "table"])
            },
            Rule {
                when: "same columns in order",
                ..value(&["json", "object"], &["csv", "record"])
            },
            Rule {
                when: "nonempty name",
                ..value(&["json", "string-key"], &["csv", "name"])
            },
            value(&["json", "string"], &["csv", "field"]),
            SPELLING[0],
            SPELLING[1],
            SPELLING[2],
            refuse(None, "csv_object", "non-object record"),
            refuse(
                Some(&["jsonl", "ordered-record-stream"]),
                "csv_no_records",
                "empty stream",
            ),
            refuse(
                Some(&["json", "object"]),
                "csv_no_columns",
                "first object empty",
            ),
            refuse(
                Some(&["json", "string-key"]),
                "csv_empty_name",
                "empty name",
            ),
            refuse(
                Some(&["json", "object"]),
                "csv_columns",
                "different members or order",
            ),
            refuse(None, "csv_nul", "name or field contains NUL"),
            refuse(None, "csv_string", "non-string member"),
        ],
        round_trip: Some(RoundTrip {
            inverse: "csv-to-jsonl-checked",
            preformatted: "bytes",
            otherwise: "jsonl-values",
            except: "",
        }),
        held_by: HELD,
    },
];
