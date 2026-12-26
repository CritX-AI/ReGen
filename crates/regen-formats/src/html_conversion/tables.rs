// SPDX-License-Identifier: Apache-2.0
//! Rule rows describe original event and native HTML element kinds. A rule is
//! not evidence that an individual occurrence has a known output position.
use crate::{
    Profile,
    rules::{Adapter, Effect, HeldBy, RoundTrip, Rule, SPELLING},
};
const HELD: &[HeldBy] = &[
    HeldBy {
        test: "tables_agree_with_fragment_conversions",
        file: "crates/regen-render/tests/html_conversion.rs",
        corpus: "CommonMark and HTML fragments",
    },
    HeldBy {
        test: "round_trip_relations_hold_as_declared",
        file: "crates/regen-render/tests/html_conversion.rs",
        corpus: "CommonMark renderings and raw HTML spellings",
    },
];
const fn mapped(
    source: &'static [&'static str],
    target: &'static [&'static str],
    when: &'static str,
) -> Rule {
    Rule {
        universe: "typed_values",
        source: Some(source),
        when,
        effect: Effect::Mapped { target },
    }
}
const fn refused(code: &'static str, when: &'static str) -> Rule {
    Rule {
        universe: "typed_values",
        source: None,
        when,
        effect: Effect::Refused { code },
    }
}
macro_rules! pairs {
    ($(($md:literal,$html:literal)),+ $(,)?) => {
        pub const FORWARD:Adapter = Adapter {id:"commonmark-to-html-checked", source:Profile::CommonMark,target:Profile::Html,held_by:HELD,
            rules:&[mapped(&[],&[],""),mapped(&["commonmark","attribute"], &["html","attribute"],"carried with its element"),
                mapped(&["commonmark","soft-break"], &["html","text"],"emits a line feed"),
                $(mapped(&["commonmark",$md], &["html",$html],concat!("emits ",$html)),)+
                mapped(&["commonmark","html"], &["html","token"],"complete tag or comment"), mapped(&["commonmark","html"], &["html","text"],"complete text interval"),
                mapped(&["commonmark","inline-html"], &["html","token"],"complete tag or comment"),
                Rule {universe:"typed_values",source:Some(&["commonmark","image-description-markup"]),when:"image description markup → alt",effect:Effect::Excluded},
                SPELLING[0], SPELLING[1], SPELLING[2]],
            round_trip:Some(RoundTrip {inverse:"html-to-commonmark-checked",preformatted:"document-values",otherwise:"document-values",except:"Where the inverse accepts, except raw HTML spelled differently from the restored rendering (tag or attribute case, void-element slash and break layout, quoting, character references or layout whitespace)."})};
        pub const REVERSE:Adapter = Adapter { id:"html-to-commonmark-checked", source:Profile::Html,target:Profile::CommonMark,held_by:HELD,
            rules:&[mapped(&[],&[],""),mapped(&["html","attribute"], &["commonmark","attribute"],"carried with its element"),
                $(mapped(&["html",$html], &["commonmark",$md],concat!("restores ",$md)),)+
                refused("html_markdown_attribute","unrepresentable attribute"),refused("html_markdown_code","code with nonliteral children"),refused("html_markdown_element","element outside CommonMark"),refused("html_markdown_foreign","non-HTML namespace"),refused("html_markdown_list","unrepresentable ordinal"),refused("html_markdown_node","comment or declaration"),refused("html_markdown_recovery","parser recovery"),refused("html_markdown_relation","read-back tree differs"),refused("html_markdown_wrapper","document wrapper"), SPELLING[0], SPELLING[1], SPELLING[2]],round_trip:None};
    }
}
pairs!(
    ("occurrences", "occurrences"),
    ("destination", "attribute"),
    ("title", "attribute"),
    ("decoded-text", "decoded-text"),
    ("table", "table"),
    ("table-part", "other"),
    ("paragraph", "p"),
    ("heading", "heading"),
    ("block-quote", "blockquote"),
    ("code-block", "pre"),
    ("list", "list"),
    ("list-item", "li"),
    ("emphasis", "em"),
    ("strong", "strong"),
    ("link-use", "a"),
    ("image", "img"),
    ("code-span", "code"),
    ("hard-break", "br"),
    ("thematic-break", "hr"),
    ("text", "text")
);
macro_rules! kinds {($profile:literal; $($name:literal),+ $(,)?)=>{&[("document","document"),(concat!($profile,"/occurrences"),"map"),$((concat!($profile,"/",$name),"string")),+]};}
pub const MD: &[(&str, &str)] = kinds!("commonmark"; "table","table-part","attribute","destination","title","decoded-text","image-description-markup","paragraph","heading","block-quote","code-block","list","list-item","emphasis","strong","link-use","image","code-span","hard-break","thematic-break","text","soft-break","html","inline-html");
macro_rules! body_kinds {
    ($($kind:literal),+ $(,)?) => {
        pub const HTML: &[(&str,&str)] = kinds!("html"; $($kind,)+ "foreign", "comment", "token");
        pub const NORMAL: Adapter = Adapter {
            id: "same-profile",
            source: Profile::Html,
            target: Profile::Html,
            rules: &[
                mapped(&[], &[], ""),
                mapped(&["html","occurrences"], &["html","occurrences"], ""),
                $(mapped(&["html",$kind], &["html",$kind], "same body tree"),)+
                Rule { universe:"typed_values",source:Some(&["html","token"]),
                    when:"source tag spelling", effect:Effect::Excluded },
                refused("html_xhtml_structure","explicit elements required"),
                refused("html_xhtml_node","foreign content or comment"),
                refused("html_namespace","namespaced attribute"),
                refused("html_normalization","read-back tree differs"),
                SPELLING[0], SPELLING[1], SPELLING[2],
            ],
            round_trip: None,
            held_by: &[HeldBy {
                file:"crates/regen-cli/tests/support/chains.rs",
                test:"pipe_tables_and_html_normalization",
                corpus:"Explicit HTML body fragments and table text",
            }],
        };
    }
}
body_kinds!(
    "document",
    "heading",
    "p",
    "blockquote",
    "pre",
    "list",
    "li",
    "em",
    "strong",
    "a",
    "img",
    "code",
    "br",
    "hr",
    "html",
    "script",
    "style",
    "table",
    "div",
    "span",
    "other",
    "decoded-text",
    "text",
    "attribute",
);

#[cfg(feature = "csv")]
const CSV_HTML_HELD: &[HeldBy] = &[HeldBy {
    test: "cross_group_csv_html_and_chains_round_trip",
    file: "crates/regen-cli/tests/support/chains.rs",
    corpus: "RFC 4180 CSV tables and single-table HTML fragments",
}];

#[cfg(feature = "csv")]
pub const CSV_TO_HTML: Adapter = Adapter {
    id: "csv-to-html-checked",
    source: Profile::Csv,
    target: Profile::Html,
    held_by: CSV_HTML_HELD,
    rules: &[
        mapped(&[], &[], ""),
        Rule {
            universe: "typed_values",
            source: Some(&["csv", "table"]),
            when: "",
            effect: Effect::Rewritten {
                target: &["html", "table"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["csv", "record"]),
            when: "tbody tr",
            effect: Effect::Rewritten {
                target: &["html", "other"],
            },
        },
        mapped(&["csv", "name"], &["html", "decoded-text"], "thead th text"),
        mapped(
            &["csv", "field"],
            &["html", "decoded-text"],
            "non-empty td text",
        ),
        Rule {
            universe: "typed_values",
            source: Some(&["csv", "field"]),
            when: "empty td cell",
            effect: Effect::Excluded,
        },
        refused("csv_html_cr", "carriage return inside cell"),
        SPELLING[0],
        SPELLING[1],
        SPELLING[2],
    ],
    round_trip: Some(RoundTrip {
        inverse: "html-to-csv-checked",
        preformatted: "bytes",
        otherwise: "csv-values",
        except: "",
    }),
};

#[cfg(feature = "csv")]
pub const HTML_TO_CSV: Adapter = Adapter {
    id: "html-to-csv-checked",
    source: Profile::Html,
    target: Profile::Csv,
    held_by: CSV_HTML_HELD,
    rules: &[
        mapped(&[], &[], ""),
        Rule {
            universe: "typed_values",
            source: Some(&["html", "table"]),
            when: "",
            effect: Effect::Rewritten {
                target: &["csv", "table"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["html", "other"]),
            when: "tbody tr",
            effect: Effect::Rewritten {
                target: &["csv", "record"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["html", "other"]),
            when: "thead, tbody, th or td",
            effect: Effect::Excluded,
        },
        mapped(&["html", "decoded-text"], &["csv", "name"], "thead th text"),
        mapped(
            &["html", "decoded-text"],
            &["csv", "field"],
            "tbody td text",
        ),
        Rule {
            universe: "typed_values",
            source: Some(&["html", "decoded-text"]),
            when: "layout space or header-only",
            effect: Effect::Excluded,
        },
        Rule {
            universe: "typed_values",
            source: None,
            when: "fragment wrapper or token mark",
            effect: Effect::Excluded,
        },
        refused("html_xhtml_structure", "parse error or implied tag"),
        refused("html_xhtml_node", "foreign content or comment"),
        refused("html_table_fragment", "not a single table fragment"),
        refused("html_table_attribute", "attribute on table element"),
        refused("html_table_section", "missing thead or bad section"),
        refused("html_table_header", "empty or duplicate header cell"),
        refused("html_table_width", "empty row or ragged columns"),
        refused("html_table_cell", "nested markup inside th or td"),
        refused("csv_nul", "NUL byte in cell text"),
        SPELLING[0],
        SPELLING[1],
        SPELLING[2],
    ],
    round_trip: Some(RoundTrip {
        inverse: "csv-to-html-checked",
        preformatted: "document-values",
        otherwise: "document-values",
        except: "Inter-tag layout whitespace and character reference spellings normalize to compact canonical table markup.",
    }),
};
