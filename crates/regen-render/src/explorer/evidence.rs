// SPDX-License-Identifier: Apache-2.0
//! The same key supplies the printed tables and the browser's metric controls.
use super::{Basis, CheckedBy, Measure, Reach};
use std::fmt::Write as _;

struct Sign {
    token: &'static str,
    label: &'static str,
    meaning: &'static str,
    path: &'static str,
}

impl Sign {
    fn draw(&self, out: &mut String) {
        let _ = write!(
            out,
            r#"<svg data-rgx-sign="{}" viewBox="0 0 18 18" width="18" height="18" aria-hidden="true"><path d="{}"/></svg>"#,
            self.token, self.path
        );
    }
}

impl Basis {
    fn sign(self) -> Sign {
        match self {
            Self::Observation => Sign {
                token: "observation",
                label: "Observation",
                meaning: "Measured on the supplied inputs",
                path: "M1 9Q9-2 17 9Q9 20 1 9ZM11.5 9a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0Z",
            },
            Self::Table => Sign {
                token: "table",
                label: "Rule table",
                meaning: "Read from the adapter’s rules",
                path: "M2 3H16V15H2ZM2 7H16M2 11H16M7 7V15",
            },
            Self::Specification => Sign {
                token: "specification",
                label: "Inventory",
                meaning: "Read from a specification inventory",
                path: "M2 5L4 7 7 3M10 5H16M2 12L4 14 7 10M10 12H16",
            },
        }
    }
}

impl Reach {
    fn sign(self) -> Sign {
        match self {
            Self::Input => Sign {
                token: "input",
                label: "Input",
                meaning: "This input only",
                path: "M4 2H11L15 6V16H4ZM11 2V6H15",
            },
            Self::Set => Sign {
                token: "set",
                label: "Set",
                meaning: "This set of inputs",
                path: "M2 5L9 1.5 16 5 9 8.5ZM2 9L9 12.5 16 9M2 13L9 16.5 16 13",
            },
            Self::Adapter => Sign {
                token: "adapter",
                label: "Adapter",
                meaning: "The transformation adapter",
                path: "M6 2V6M12 2V6M3 6H15V8A6 6 0 0 1 3 8ZM9 14V17",
            },
            Self::Format => Sign {
                token: "format",
                label: "Format",
                meaning: "The format itself",
                path: "M6 3L1.5 9 6 15M12 3L16.5 9 12 15M10.5 2L7.5 16",
            },
        }
    }
}

impl CheckedBy {
    fn sign(self) -> Sign {
        match self {
            Self::Host => Sign {
                token: "host",
                label: "Host",
                meaning: "Recomputed from bytes",
                path: "M2 2H16V13H2ZM9 13V16M5 16H13M5.5 7.5 8 10 12.5 5.5",
            },
            Self::Comparator => Sign {
                token: "comparator",
                label: "Comparator",
                meaning: "Evaluated the selected relation",
                path: "M5 2H2V16H5M13 2H16V16H13M6 7H12M6 11H12",
            },
            Self::Producer => Sign {
                token: "producer",
                label: "Producer only",
                meaning: "Producer records, not rechecked",
                path: "M2 3H16V13H9L5 16V13H2ZM5 8H6M8.5 8H9.5M12 8H13",
            },
            Self::Declared => Sign {
                token: "declared",
                label: "Declared",
                meaning: "Supplied in a table, inventory or element list",
                path: "M3 16V2H15L12 6 15 10H3",
            },
        }
    }
}

pub(super) fn key(out: &mut String) {
    fn group(out: &mut String, title: &str, signs: &[Sign]) {
        let _ = write!(out, "<div><strong>{title}</strong>");
        for sign in signs {
            out.push_str("<div>");
            sign.draw(out);
            let _ = write!(
                out,
                "<span><b>{}</b>: {}</span></div>",
                sign.label, sign.meaning
            );
        }
        out.push_str("</div>");
    }
    out.push_str(r#"<details class="rgx-metric-key"><summary>Metric key</summary><div>"#);
    group(
        out,
        "Basis",
        &[Basis::Observation, Basis::Table, Basis::Specification].map(Basis::sign),
    );
    group(
        out,
        "Scope",
        &[Reach::Input, Reach::Set, Reach::Adapter, Reach::Format].map(Reach::sign),
    );
    group(
        out,
        "Checker",
        &[
            CheckedBy::Host,
            CheckedBy::Comparator,
            CheckedBy::Producer,
            CheckedBy::Declared,
        ]
        .map(CheckedBy::sign),
    );
    out.push_str("</div></details>");
}

pub(super) fn row(out: &mut String, measure: &Measure) {
    let signs = [
        measure.basis.sign(),
        measure.scope.sign(),
        measure.checked_by.sign(),
    ];
    out.push_str(r#"<span class="rgx-evidence">"#);
    for sign in &signs {
        sign.draw(out);
    }
    let [basis, scope, checker] = signs;
    let _ = write!(
        out,
        "<span>{}, {}, {}</span></span>",
        basis.label, scope.label, checker.label
    );
}
