// SPDX-License-Identifier: Apache-2.0
//! Rules for the structured data writers, expressed in native extractor kinds.
use super::{Adapter, HeldBy, Rule, SPELLING, value};
#[cfg(any(feature = "yaml", feature = "jsonl"))]
use super::{Effect, RoundTrip};
use crate::Profile;

const HELD: &[HeldBy] = &[HeldBy {
    test: super::CORPUS_TEST,
    file: "crates/regen-formats/src/rules.rs",
    corpus: "structured data writer witnesses",
}];

#[cfg(feature = "yaml")]
const JSON_YAML: Adapter = Adapter {
    id: "json-to-yaml-checked",
    source: Profile::Json,
    target: Profile::Yaml,
    round_trip: Some(RoundTrip {
        inverse: "yaml-to-json-checked",
        preformatted: "bytes",
        otherwise: "json-values",
        except: "",
    }),
    held_by: HELD,
    rules: &[
        value(&[], &[]),
        value(&["json", "object"], &["yaml", "mapping"]),
        value(&["json", "array"], &["yaml", "sequence"]),
        value(&["json", "string-key"], &["yaml", "string"]),
        value(&["json", "string"], &["yaml", "string"]),
        Rule {
            when: "integer",
            ..value(&["json", "number"], &["yaml", "integer"])
        },
        value(&["json", "boolean"], &["yaml", "boolean"]),
        value(&["json", "null"], &["yaml", "null"]),
        Rule {
            when: "decimal or exponent",
            ..value(&["json", "number"], &["yaml", "float"])
        },
        SPELLING[0],
        SPELLING[1],
        SPELLING[2],
    ],
};

#[cfg(feature = "yaml")]
const YAML_JSON: Adapter = Adapter {
    id: "yaml-to-json-checked",
    source: Profile::Yaml,
    target: Profile::Json,
    round_trip: Some(RoundTrip {
        inverse: "json-to-yaml-checked",
        preformatted: "yaml-values",
        otherwise: "yaml-values",
        except: "0x/0o ints, leading +/zeros, .5/1., integer-looking !!float (returns as int).",
    }),
    held_by: HELD,
    rules: &[
        value(&[], &[]),
        value(&["yaml", "mapping"], &["json", "object"]),
        value(&["yaml", "sequence"], &["json", "array"]),
        Rule {
            when: "mapping key",
            ..value(&["yaml", "string"], &["json", "string-key"])
        },
        Rule {
            when: "string value",
            ..value(&["yaml", "string"], &["json", "string"])
        },
        value(&["yaml", "integer"], &["json", "number"]),
        value(&["yaml", "boolean"], &["json", "boolean"]),
        value(&["yaml", "null"], &["json", "null"]),
        Rule {
            when: "finite float",
            ..value(&["yaml", "float"], &["json", "number"])
        },
        Rule {
            universe: "typed_values",
            source: Some(&["yaml", "float"]),
            when: "NaN or infinity",
            effect: Effect::Refused {
                code: "yaml_json_nonfinite",
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["yaml", "alias-expansion"]),
            when: "alias is expanded",
            effect: Effect::Excluded,
        },
        SPELLING[0],
        SPELLING[1],
        SPELLING[2],
    ],
};

#[cfg(all(feature = "toml", feature = "yaml"))]
const TOML_YAML: Adapter = Adapter {
    id: "toml-to-yaml-checked",
    source: Profile::Toml,
    target: Profile::Yaml,
    round_trip: Some(RoundTrip {
        inverse: "yaml-to-toml-checked",
        preformatted: "toml-values",
        otherwise: "toml-values",
        except: "0x/0o/0b ints, underscores, leading + (also +inf/+nan), integer -0.",
    }),
    held_by: HELD,
    rules: &[
        value(&[], &[]),
        value(&["toml", "table"], &["yaml", "mapping"]),
        value(&["toml", "array"], &["yaml", "sequence"]),
        value(&["toml", "string-key"], &["yaml", "string"]),
        value(&["toml", "string"], &["yaml", "string"]),
        value(&["toml", "integer"], &["yaml", "integer"]),
        value(&["toml", "boolean"], &["yaml", "boolean"]),
        value(&["toml", "inline-table"], &["yaml", "mapping"]),
        value(&["toml", "finite-float"], &["yaml", "float"]),
        Rule {
            when: "explicit infinity",
            ..value(&["toml", "infinity"], &["yaml", "float"])
        },
        Rule {
            when: "unsigned NaN",
            ..value(&["toml", "nan"], &["yaml", "float"])
        },
        Rule {
            universe: "typed_values",
            source: None,
            when: "typed date or time",
            effect: Effect::Refused {
                code: "toml_yaml_datetime",
            },
        },
        Rule {
            universe: "typed_values",
            source: None,
            when: "negative NaN or float overflow",
            effect: Effect::Refused {
                code: "toml_yaml_nonfinite",
            },
        },
        SPELLING[0],
        SPELLING[1],
        SPELLING[2],
    ],
};

#[cfg(all(feature = "toml", feature = "yaml"))]
const YAML_TOML: Adapter = Adapter {
    id: "yaml-to-toml-checked",
    source: Profile::Yaml,
    target: Profile::Toml,
    round_trip: Some(RoundTrip {
        inverse: "toml-to-yaml-checked",
        preformatted: "yaml-values",
        otherwise: "yaml-values",
        except: "0x/0o ints, leading +/zeros, .5/1., !!float 1→1.0, int -0, noncanonical .inf/-.inf/.nan.",
    }),
    held_by: HELD,
    rules: &[
        value(&[], &[]),
        Rule {
            when: "document root",
            ..value(&["yaml", "mapping"], &["toml", "table"])
        },
        value(&["yaml", "sequence"], &["toml", "array"]),
        Rule {
            when: "mapping key",
            ..value(&["yaml", "string"], &["toml", "string-key"])
        },
        Rule {
            when: "string value",
            ..value(&["yaml", "string"], &["toml", "string"])
        },
        Rule {
            when: "signed 64-bit",
            ..value(&["yaml", "integer"], &["toml", "integer"])
        },
        value(&["yaml", "boolean"], &["toml", "boolean"]),
        Rule {
            when: "nested mapping",
            ..value(&["yaml", "mapping"], &["toml", "inline-table"])
        },
        Rule {
            when: "finite and within range",
            ..value(&["yaml", "float"], &["toml", "finite-float"])
        },
        Rule {
            when: "signed infinity",
            ..value(&["yaml", "float"], &["toml", "infinity"])
        },
        Rule {
            when: "NaN",
            ..value(&["yaml", "float"], &["toml", "nan"])
        },
        Rule {
            universe: "typed_values",
            source: None,
            when: "root is not a mapping",
            effect: Effect::Refused {
                code: "yaml_toml_root",
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["yaml", "null"]),
            when: "",
            effect: Effect::Refused {
                code: "yaml_toml_null",
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["yaml", "integer"]),
            when: "outside signed 64-bit",
            effect: Effect::Refused {
                code: "yaml_toml_integer",
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["yaml", "float"]),
            when: "finite decimal overflows",
            effect: Effect::Refused {
                code: "yaml_toml_float",
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["yaml", "alias-expansion"]),
            when: "alias is expanded",
            effect: Effect::Excluded,
        },
        SPELLING[0],
        SPELLING[1],
        SPELLING[2],
    ],
};

#[cfg(feature = "jsonl")]
const JSON_JSONL: Adapter = Adapter {
    id: "json-to-jsonl-checked",
    source: Profile::Json,
    target: Profile::Jsonl,
    round_trip: Some(RoundTrip {
        inverse: "jsonl-to-json-checked",
        preformatted: "bytes",
        otherwise: "json-values",
        except: "",
    }),
    held_by: HELD,
    rules: &[
        value(&[], &[]),
        Rule {
            when: "document root",
            ..value(&["json", "array"], &["jsonl", "ordered-record-stream"])
        },
        value(&["json", "object"], &["json", "object"]),
        Rule {
            when: "nested array",
            ..value(&["json", "array"], &["json", "array"])
        },
        value(&["json", "string-key"], &["json", "string-key"]),
        value(&["json", "string"], &["json", "string"]),
        value(&["json", "number"], &["json", "number"]),
        value(&["json", "boolean"], &["json", "boolean"]),
        value(&["json", "null"], &["json", "null"]),
        Rule {
            universe: "typed_values",
            source: None,
            when: "root is not an array",
            effect: Effect::Refused {
                code: "json_jsonl_root",
            },
        },
        SPELLING[0],
        SPELLING[1],
        SPELLING[2],
    ],
};

#[cfg(feature = "jsonl")]
const JSONL_JSON: Adapter = Adapter {
    id: "jsonl-to-json-checked",
    source: Profile::Jsonl,
    target: Profile::Json,
    round_trip: Some(RoundTrip {
        inverse: "json-to-jsonl-checked",
        preformatted: "bytes",
        otherwise: "jsonl-values",
        except: "",
    }),
    held_by: HELD,
    rules: &[
        value(&[], &[]),
        value(&["jsonl", "ordered-record-stream"], &["json", "array"]),
        value(&["json", "object"], &["json", "object"]),
        value(&["json", "array"], &["json", "array"]),
        value(&["json", "string-key"], &["json", "string-key"]),
        value(&["json", "string"], &["json", "string"]),
        value(&["json", "number"], &["json", "number"]),
        value(&["json", "boolean"], &["json", "boolean"]),
        value(&["json", "null"], &["json", "null"]),
        SPELLING[0],
        SPELLING[1],
        SPELLING[2],
    ],
};

#[cfg(feature = "jsonl")]
const JSONL_JSONL: Adapter = Adapter {
    id: "same-profile",
    source: Profile::Jsonl,
    target: Profile::Jsonl,
    round_trip: None,
    held_by: HELD,
    rules: &[
        value(&[], &[]),
        value(
            &["jsonl", "ordered-record-stream"],
            &["jsonl", "ordered-record-stream"],
        ),
        value(&["json", "object"], &["json", "object"]),
        value(&["json", "array"], &["json", "array"]),
        value(&["json", "string-key"], &["json", "string-key"]),
        value(&["json", "string"], &["json", "string"]),
        value(&["json", "number"], &["json", "number"]),
        value(&["json", "boolean"], &["json", "boolean"]),
        value(&["json", "null"], &["json", "null"]),
        SPELLING[0],
        SPELLING[1],
        SPELLING[2],
    ],
};

#[cfg(feature = "yaml")]
const YAML_YAML: Adapter = Adapter {
    id: "same-profile",
    source: Profile::Yaml,
    target: Profile::Yaml,
    round_trip: None,
    held_by: HELD,
    rules: &[
        value(&[], &[]),
        value(&["yaml", "mapping"], &["yaml", "mapping"]),
        value(&["yaml", "sequence"], &["yaml", "sequence"]),
        value(&["yaml", "string"], &["yaml", "string"]),
        value(&["yaml", "integer"], &["yaml", "integer"]),
        value(&["yaml", "boolean"], &["yaml", "boolean"]),
        value(&["yaml", "null"], &["yaml", "null"]),
        value(&["yaml", "float"], &["yaml", "float"]),
        Rule {
            universe: "typed_values",
            source: Some(&["yaml", "alias-expansion"]),
            when: "alias is expanded",
            effect: Effect::Excluded,
        },
        SPELLING[0],
        SPELLING[1],
        SPELLING[2],
    ],
};

#[cfg(feature = "toml")]
const TOML_TOML: Adapter = Adapter {
    id: "same-profile",
    source: Profile::Toml,
    target: Profile::Toml,
    round_trip: None,
    held_by: HELD,
    rules: &[
        value(&[], &[]),
        Rule {
            when: "document root",
            ..value(&["toml", "table"], &["toml", "table"])
        },
        value(&["toml", "inline-table"], &["toml", "inline-table"]),
        value(&["toml", "array"], &["toml", "array"]),
        value(&["toml", "string-key"], &["toml", "string-key"]),
        value(&["toml", "string"], &["toml", "string"]),
        value(&["toml", "integer"], &["toml", "integer"]),
        value(&["toml", "finite-float"], &["toml", "finite-float"]),
        value(&["toml", "infinity"], &["toml", "infinity"]),
        value(&["toml", "nan"], &["toml", "nan"]),
        value(&["toml", "boolean"], &["toml", "boolean"]),
        value(&["toml", "offset-datetime"], &["toml", "offset-datetime"]),
        value(&["toml", "local-datetime"], &["toml", "local-datetime"]),
        value(&["toml", "local-date"], &["toml", "local-date"]),
        value(&["toml", "local-time"], &["toml", "local-time"]),
        Rule {
            when: "nested table",
            ..value(&["toml", "table"], &["toml", "inline-table"])
        },
        SPELLING[0],
        SPELLING[1],
        SPELLING[2],
    ],
};

pub(super) fn register(all: &mut Vec<&'static Adapter>) {
    #[cfg(feature = "yaml")]
    all.push(&JSON_YAML);
    #[cfg(feature = "yaml")]
    all.push(&YAML_JSON);
    #[cfg(all(feature = "toml", feature = "yaml"))]
    all.push(&TOML_YAML);
    #[cfg(all(feature = "toml", feature = "yaml"))]
    all.push(&YAML_TOML);
    #[cfg(feature = "jsonl")]
    all.push(&JSON_JSONL);
    #[cfg(feature = "jsonl")]
    all.push(&JSONL_JSON);
    #[cfg(feature = "jsonl")]
    all.push(&JSONL_JSONL);
    #[cfg(feature = "yaml")]
    all.push(&YAML_YAML);
    #[cfg(feature = "toml")]
    all.push(&TOML_TOML);
}
