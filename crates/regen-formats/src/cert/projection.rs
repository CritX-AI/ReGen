// SPDX-License-Identifier: Apache-2.0
//! Rule tables (`regen.adapter-rules/2`) for CritX CERT tabular projections,
//! examination exports, and deterministic fail-closed policy generators.

use crate::{
    Profile as P,
    rules::{Effect, Rule, SPELLING, value},
};

const JSON_OBJ: &[&str] = &["json", "object"];
const JSON_ARR: &[&str] = &["json", "array"];
const JSON_KEY: &[&str] = &["json", "string-key"];
const JSON_STR: &[&str] = &["json", "string"];
const JSON_NUM: &[&str] = &["json", "number"];
const JSON_BOOL: &[&str] = &["json", "boolean"];
const JSON_NULL: &[&str] = &["json", "null"];
const CSV_ROW: &[&str] = &["csv", "record"];
const CSV_FIELD: &[&str] = &["csv", "field"];
const CSV_NAME: &[&str] = &["csv", "name"];

const fn rewrite(a: &'static [&'static str], b: &'static [&'static str]) -> Rule {
    Rule {
        effect: Effect::Rewritten { target: b },
        ..value(a, b)
    }
}

pub(crate) const POLICY_TO_CSV: &[Rule] = &[
    value(&[], &[]),
    Rule {
        when: "criterion object",
        ..value(JSON_OBJ, CSV_ROW)
    },
    value(JSON_STR, CSV_FIELD),
    rewrite(JSON_NUM, CSV_FIELD),
    rewrite(JSON_BOOL, CSV_FIELD),
    rewrite(JSON_NULL, CSV_FIELD),
    rewrite(JSON_ARR, CSV_FIELD),
    Rule {
        when: "JSON object expected",
        ..rewrite(JSON_OBJ, CSV_FIELD)
    },
    rewrite(JSON_KEY, CSV_NAME),
    Rule {
        source: None,
        universe: "typed_values",
        when: "policy envelope or nested JSON",
        effect: Effect::Excluded,
    },
    SPELLING[0],
    SPELLING[1],
    SPELLING[2],
    Rule {
        source: None,
        universe: "typed_values",
        when: "metric or invalid policy",
        effect: Effect::Refused {
            code: "cert_policy_*",
        },
    },
];

pub(crate) const CSV_TO_POLICY: &[Rule] = &[
    value(&[], &[]),
    value(CSV_ROW, JSON_OBJ),
    Rule {
        when: "string field",
        ..value(CSV_FIELD, JSON_STR)
    },
    Rule {
        when: "JSON number expected",
        ..rewrite(CSV_FIELD, JSON_NUM)
    },
    Rule {
        when: "JSON boolean expected",
        ..rewrite(CSV_FIELD, JSON_BOOL)
    },
    Rule {
        when: "JSON null expected",
        ..rewrite(CSV_FIELD, JSON_NULL)
    },
    Rule {
        when: "JSON array expected",
        ..rewrite(CSV_FIELD, JSON_ARR)
    },
    Rule {
        when: "JSON object expected",
        ..rewrite(CSV_FIELD, JSON_OBJ)
    },
    rewrite(CSV_NAME, JSON_KEY),
    Rule {
        source: None,
        universe: "typed_values",
        when: "unused CSV projection cells",
        effect: Effect::Excluded,
    },
    SPELLING[0],
    SPELLING[1],
    SPELLING[2],
    Rule {
        source: None,
        universe: "typed_values",
        when: "empty CSV or invalid row",
        effect: Effect::Refused {
            code: "cert_policy_*",
        },
    },
];

pub(crate) const DISCOVERY_TO_CSV: &[Rule] = &[
    value(&[], &[]),
    value(JSON_OBJ, CSV_ROW),
    value(JSON_STR, CSV_FIELD),
    rewrite(JSON_BOOL, CSV_FIELD),
    rewrite(JSON_KEY, CSV_NAME),
    Rule {
        source: None,
        universe: "typed_values",
        when: "discovery envelope and suites",
        effect: Effect::Excluded,
    },
    SPELLING[0],
    SPELLING[1],
    SPELLING[2],
    Rule {
        source: None,
        universe: "typed_values",
        when: "invalid discovery document",
        effect: Effect::Refused {
            code: "cert_test_discovery_*",
        },
    },
];

pub(crate) const CSV_TO_DISCOVERY: &[Rule] = &[
    value(&[], &[]),
    value(CSV_ROW, JSON_OBJ),
    Rule {
        when: "suite or case string cell",
        ..value(CSV_FIELD, JSON_STR)
    },
    Rule {
        when: "ignored boolean",
        ..rewrite(CSV_FIELD, JSON_BOOL)
    },
    rewrite(CSV_NAME, JSON_KEY),
    Rule {
        source: None,
        universe: "typed_values",
        when: "repeated suite or sentinel row",
        effect: Effect::Excluded,
    },
    SPELLING[0],
    SPELLING[1],
    SPELLING[2],
    Rule {
        source: None,
        universe: "typed_values",
        when: "invalid discovery row",
        effect: Effect::Refused {
            code: "cert_test_discovery_*",
        },
    },
];

pub(crate) const EXAMINATION_TO_CSV: &[Rule] = &[
    value(&[], &[]),
    value(JSON_OBJ, CSV_ROW),
    value(JSON_STR, CSV_FIELD),
    rewrite(JSON_BOOL, CSV_FIELD),
    rewrite(JSON_KEY, CSV_NAME),
    Rule {
        source: None,
        universe: "typed_values",
        when: "unprojected record fields",
        effect: Effect::Excluded,
    },
    SPELLING[0],
    SPELLING[1],
    SPELLING[2],
    Rule {
        source: None,
        universe: "typed_values",
        when: "invalid examination record",
        effect: Effect::Refused {
            code: "cert_examination_*",
        },
    },
];

#[cfg(feature = "rst")]
pub(crate) const EXAMINATION_TO_RST_NEEDS: &[Rule] = &[
    value(&[], &[]),
    Rule {
        when: "projected identifier",
        ..rewrite(JSON_STR, &["rst", "item-id"])
    },
    Rule {
        when: "projected title",
        ..rewrite(JSON_STR, &["rst", "title"])
    },
    Rule {
        source: None,
        universe: "typed_values",
        when: "unprojected record fields",
        effect: Effect::Excluded,
    },
    SPELLING[0],
    SPELLING[1],
    SPELLING[2],
    Rule {
        source: None,
        universe: "typed_values",
        when: "empty obligations or bad config",
        effect: Effect::Refused {
            code: "cert_examination_*",
        },
    },
];

pub(crate) const EXAMINATION_TO_INVENTORY: &[Rule] = &[
    value(&[], &[]),
    value(JSON_OBJ, JSON_OBJ),
    value(JSON_STR, JSON_STR),
    value(JSON_NUM, JSON_NUM),
    value(JSON_KEY, JSON_KEY),
    Rule {
        source: None,
        universe: "typed_values",
        when: "envelope or duplicate binding",
        effect: Effect::Excluded,
    },
    SPELLING[0],
    SPELLING[1],
    SPELLING[2],
    Rule {
        source: None,
        universe: "typed_values",
        when: "empty or conflicting bindings",
        effect: Effect::Refused {
            code: "cert_examination_*",
        },
    },
];

pub(crate) const PLAN_TO_POLICY: &[Rule] = &[
    value(&[], &[]),
    value(JSON_OBJ, JSON_OBJ),
    rewrite(JSON_STR, JSON_STR),
    Rule {
        source: None,
        universe: "typed_values",
        when: "plan envelope and non-evidence",
        effect: Effect::Excluded,
    },
    SPELLING[0],
    SPELLING[1],
    SPELLING[2],
    Rule {
        source: None,
        universe: "typed_values",
        when: "empty criteria or unsafe path",
        effect: Effect::Refused {
            code: "cert_policy_*",
        },
    },
];

pub(crate) const ASSURANCE_CASE_TO_POLICY: &[Rule] = &[
    value(&[], &[]),
    value(JSON_STR, JSON_STR),
    Rule {
        source: None,
        universe: "typed_values",
        when: "case nodes and duplicate paths",
        effect: Effect::Excluded,
    },
    SPELLING[0],
    SPELLING[1],
    SPELLING[2],
    Rule {
        source: None,
        universe: "typed_values",
        when: "invalid case or unsafe path",
        effect: Effect::Refused {
            code: "cert_policy_*",
        },
    },
];

#[cfg(feature = "workload")]
pub(crate) const WORKLOAD_TO_POLICY: &[Rule] = &[
    value(&[], &[]),
    rewrite(&["workload", "service-id"], JSON_STR),
    value(&["workload", "image"], JSON_STR),
    value(&["workload", "boolean"], JSON_BOOL),
    value(&["workload", "list"], JSON_ARR),
    value(&["workload", "map"], JSON_OBJ),
    value(&["workload", "member"], JSON_KEY),
    value(&["workload", "number"], JSON_NUM),
    value(&["workload", "string"], JSON_STR),
    Rule {
        source: None,
        universe: "typed_values",
        when: "unprojected service fields",
        effect: Effect::Excluded,
    },
    SPELLING[0],
    SPELLING[1],
    SPELLING[2],
    Rule {
        source: None,
        universe: "typed_values",
        when: "unpinned image or policy refusal",
        effect: Effect::Refused {
            code: "cert_policy_*",
        },
    },
];

#[cfg(feature = "requirements")]
macro_rules! req_policy_rules {
    ($prefix:literal $(, $extra:expr)* $(,)?) => {
        &[
            value(&[], &[]),
            value(&[$prefix, "item-id"], JSON_STR),
            Rule {
                when: "string policy attribute",
                ..value(&[$prefix, "string"], JSON_STR)
            },
            Rule {
                when: "boolean expected literal",
                ..rewrite(&[$prefix, "string"], JSON_BOOL)
            },
            Rule {
                when: "numeric expected literal",
                ..rewrite(&[$prefix, "string"], JSON_NUM)
            },
            Rule {
                when: "null expected literal",
                ..rewrite(&[$prefix, "string"], JSON_NULL)
            },
            Rule {
                when: "array expected literal",
                ..rewrite(&[$prefix, "string"], JSON_ARR)
            },
            Rule {
                when: "object expected literal",
                ..rewrite(&[$prefix, "string"], JSON_OBJ)
            },
            value(&[$prefix, "boolean"], JSON_BOOL),
            value(&[$prefix, "integer"], JSON_NUM),
            value(&[$prefix, "real"], JSON_NUM),
            $($extra,)*
            Rule {
                source: None,
                universe: "typed_values",
                when: "prose-only or non-policy fields",
                effect: Effect::Excluded,
            },
            SPELLING[0],
            SPELLING[1],
            SPELLING[2],
            Rule {
                source: None,
                universe: "typed_values",
                when: "empty or refused policy attr",
                effect: Effect::Refused {
                    code: "cert_policy_*",
                },
            },
        ]
    };
}

#[cfg(feature = "reqif")]
const REQIF_TO_POLICY: &[Rule] = req_policy_rules!(
    "reqif",
    value(&["reqif", "plain"], JSON_STR),
    value(&["reqif", "enum"], JSON_STR),
);
#[cfg(feature = "rst")]
const RST_TO_POLICY: &[Rule] = req_policy_rules!("rst", value(&["rst", "list"], JSON_ARR));
#[cfg(feature = "rst")]
const NEEDS_TO_POLICY: &[Rule] = req_policy_rules!("needs", value(&["needs", "list"], JSON_ARR));
#[cfg(feature = "sysml")]
const SYSML_TO_POLICY: &[Rule] = req_policy_rules!("sysml");

pub(crate) fn rules(source: P, target: P) -> Option<&'static [Rule]> {
    match (source, target) {
        (P::CertPolicy, P::Csv) => Some(POLICY_TO_CSV),
        (P::Csv, P::CertPolicy) => Some(CSV_TO_POLICY),
        (P::CertTestDiscovery, P::Csv) => Some(DISCOVERY_TO_CSV),
        (P::Csv, P::CertTestDiscovery) => Some(CSV_TO_DISCOVERY),
        (P::CertExamination, P::Csv) => Some(EXAMINATION_TO_CSV),
        #[cfg(feature = "rst")]
        (P::CertExamination | P::CertAssuranceCase | P::CertPolicy, P::RstNeeds) => {
            Some(EXAMINATION_TO_RST_NEEDS)
        }
        (P::CertExamination | P::CertAssuranceCase, P::CritxInventory) => {
            Some(EXAMINATION_TO_INVENTORY)
        }
        (P::CertAssuranceCase, P::Csv) => Some(EXAMINATION_TO_CSV),
        (P::CritxPlan, P::CertPolicy) => Some(PLAN_TO_POLICY),
        (P::CertAssuranceCase, P::CertPolicy) => Some(ASSURANCE_CASE_TO_POLICY),
        #[cfg(feature = "workload")]
        (w, P::CertPolicy) if crate::is_workload(w) => Some(WORKLOAD_TO_POLICY),
        #[cfg(feature = "reqif")]
        (P::Reqif, P::CertPolicy) => Some(REQIF_TO_POLICY),
        #[cfg(feature = "rst")]
        (P::RstNeeds, P::CertPolicy) => Some(RST_TO_POLICY),
        #[cfg(feature = "rst")]
        (P::NeedsJson, P::CertPolicy) => Some(NEEDS_TO_POLICY),
        #[cfg(feature = "sysml")]
        (P::Sysml | P::SysmlJson, P::CertPolicy) => Some(SYSML_TO_POLICY),
        _ => None,
    }
}
