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
pub const MD: &[(&str, &str)] = kinds!("commonmark"; "attribute","destination","title","decoded-text","image-description-markup","paragraph","heading","block-quote","code-block","list","list-item","emphasis","strong","link-use","image","code-span","hard-break","thematic-break","text","soft-break","html","inline-html");
pub const HTML: &[(&str, &str)] = kinds!("html"; "document","heading","p","blockquote","pre","list","li","em","strong","a","img","code","br","hr","html","script","style","table","div","span","other","foreign","decoded-text","comment","text","token","attribute");
