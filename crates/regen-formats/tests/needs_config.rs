// SPDX-License-Identifier: Apache-2.0
//! The Sphinx-Needs configuration resource: the `[needs]` table as closed data. Expectations follow
//! Sphinx-Needs 9.2.0 `docs/configuration.rst` and the classification frozen in
//! `contracts/requirements/sphinx-needs-config-keys.json`.
#![cfg(feature = "rst")]
use regen_core::{
    NeverCancel,
    contracts::{Disposition, Limits},
};
use regen_formats::id_pattern::Admission;
use regen_formats::needs_config::{
    COMPUTED, Configuration, ContentModel, Declared, Kind, READ, UNUSED,
};
use std::path::Path;

fn parse(text: &str) -> regen_core::Result<Configuration> {
    Configuration::parse(text.as_bytes(), &Limits::bounded(), &NeverCancel)
}
fn code(text: &str) -> &'static str {
    let error = parse(text).err().unwrap_or_else(|| panic!("read: {text}"));
    assert_eq!(error.disposition, Disposition::InvalidInput, "{text}");
    error.code
}
fn root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

#[test]
fn every_option_of_the_pinned_release_is_classified_as_the_contract_states() {
    let contract: serde_json::Value = serde_json::from_slice(
        &std::fs::read(root().join("contracts/requirements/sphinx-needs-config-keys.json"))
            .unwrap(),
    )
    .unwrap();
    for (class, compiled) in [("read", READ), ("computed", COMPUTED), ("unused", UNUSED)] {
        let stated: Vec<&str> = contract[class]
            .as_array()
            .unwrap()
            .iter()
            .map(|key| key.as_str().unwrap())
            .collect();
        assert_eq!(stated, compiled, "{class}");
    }
    assert_eq!(READ.len() + COMPUTED.len() + UNUSED.len(), 91);
    // Each key is accepted with a value of a plausible shape, and one outside the three lists is refused.
    for key in UNUSED.iter().chain(COMPUTED) {
        assert!(parse(&format!("[needs]\n{key} = 1\n")).is_ok(), "{key}");
    }
    for key in COMPUTED {
        assert_eq!(
            parse(&format!("[needs]\n{key} = 1\n")).unwrap().computed,
            [format!("needs.{key}")],
            "{key}"
        );
    }
    assert!(
        parse("[needs]\nflow_engine = \"graphviz\"\n")
            .unwrap()
            .computed
            .is_empty()
    );
    assert_eq!(
        code("[needs]\nid_regexp = \"x\"\n"),
        "sphinx_needs_config_key"
    );
}
#[test]
fn the_fixture_configuration_reads_as_types_fields_and_links() {
    let configuration = Configuration::parse(
        &std::fs::read(
            root().join("../../examples/transformations/inputs/requirements/rst/ubproject.toml"),
        )
        .unwrap(),
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    assert_eq!(
        configuration
            .types
            .iter()
            .map(|kind| (
                kind.directive.as_str(),
                kind.title.as_str(),
                kind.inherits.as_deref()
            ))
            .collect::<Vec<_>>(),
        [
            ("req", "Requirement", None),
            ("spec", "Specification", Some("req")),
            ("test", "Verification case", None)
        ]
    );
    let kind = |name: &str| {
        configuration
            .fields
            .iter()
            .find(|field| field.name == name)
            .map(|field| field.kind)
    };
    assert_eq!(
        [
            kind("status"),
            kind("tags"),
            kind("hide"),
            kind("scope"),
            kind("priority"),
            kind("effort"),
            kind("due"),
            kind("safety"),
            kind("platforms"),
            kind("docname")
        ],
        [
            Some(Kind::String),
            Some(Kind::List),
            Some(Kind::Boolean),
            Some(Kind::String),
            Some(Kind::Integer),
            Some(Kind::Number),
            Some(Kind::Date),
            Some(Kind::Boolean),
            Some(Kind::List),
            None
        ]
    );
    assert_eq!(
        configuration
            .links
            .iter()
            .map(|link| link.name.as_str())
            .collect::<Vec<_>>(),
        ["links", "verifies", "refines"]
    );
    assert!(
        configuration.id_required
            && configuration.title_optional
            && !configuration.title_from_content
            && configuration.parse_dynamic_functions
            && configuration.computed.is_empty()
    );
    assert_eq!(
        configuration.directives,
        [
            ("tab".to_owned(), ContentModel::Body),
            ("mermaid".to_owned(), ContentModel::Literal)
        ]
    );
    // Types and options are matched ignoring case and stored as declared (9.2.0, "needs_fields").
    let spec = configuration.need_type("SPEC").unwrap();
    assert_eq!(spec.directive, "spec");
    assert!(
        matches!(configuration.option(spec, "STATUS"), Some(Declared::Field(field)) if field.name == "status")
    );
    assert!(
        matches!(configuration.option(spec, "Verifies"), Some(Declared::Link(link)) if link.name == "verifies")
    );
    assert!(
        matches!(configuration.option(spec, "ID"), Some(Declared::Id))
            && configuration.option(spec, "docname").is_none()
    );
    // The identifier matches the project's pattern, the type's own and that of the type it inherits from.
    assert_eq!(configuration.admits(spec, "BRK-S01").0, Admission::Admitted);
    assert_eq!(
        configuration.admits(spec, "BRK-R01"),
        (Admission::Refused, "^[A-Z]+-S")
    );
    assert_eq!(
        configuration
            .admits(configuration.need_type("req").unwrap(), "BRK_R01!")
            .0,
        Admission::Refused
    );
}
#[test]
fn need_types_follow_the_rules_of_the_pinned_release() {
    let names = |text: &str| {
        parse(text)
            .unwrap()
            .types
            .iter()
            .map(|kind| format!("{}:{}", kind.directive, kind.title))
            .collect::<Vec<_>>()
    };
    // No types: the five defaults. A bare entry of a default type narrows it and keeps the others.
    assert_eq!(
        names("[needs]\n"),
        [
            "req:Requirement",
            "spec:Specification",
            "impl:Implementation",
            "test:Test Case",
            "need:Need"
        ]
    );
    let narrowed = parse("[needs.fields.linked]\nschema = { type = \"integer\" }\n[needs.types.req.fields.linked]\nderive = { kind = \"count\", over = \"links\" }\n").unwrap();
    assert_eq!(
        (
            narrowed.types.len(),
            narrowed.types[0].fields[0].kind,
            narrowed.computed.as_slice()
        ),
        (
            5,
            Kind::Integer,
            ["needs.types.req.fields.linked.derive".to_owned()].as_slice()
        )
    );
    // An entry that gives a title and a prefix makes the list the project's types; a default named beside it is filled at its place.
    assert_eq!(
        names(
            "[[needs.types]]\ndirective = \"story\"\ntitle = \"Story\"\nprefix = \"U_\"\n[[needs.types]]\ndirective = \"test\"\n"
        ),
        ["story:Story", "test:Test Case"]
    );
    assert_eq!(
        names(
            "[needs.types.story]\ntitle = \"Story\"\nprefix = \"\"\ncolor = \"#fff\"\nstyle = \"node\"\n"
        ),
        ["story:Story"]
    );
    // What Sphinx-Needs reports with a warning and drops is refused here.
    for text in [
        "[needs.types.epic]\n",
        "[needs.types.epic]\ntitle = \"Epic\"\n",
        "[[needs.types]]\ntitle = \"T\"\nprefix = \"P\"\n",
        "[[needs.types]]\ndirective = \"a\"\ntitle = \"A\"\nprefix = \"\"\n[[needs.types]]\ndirective = \"A\"\ntitle = \"B\"\nprefix = \"\"\n",
        "[needs.types.a]\ntitle = \"A\"\nprefix = \"\"\ninherits = \"b\"\n",
        "[needs.types.a]\ntitle = \"A\"\nprefix = \"\"\ninherits = \"b\"\n[needs.types.b]\ntitle = \"B\"\nprefix = \"\"\ninherits = \"a\"\n",
        "[needs.types.\"a b\"]\ntitle = \"A\"\nprefix = \"\"\n",
        "[needs]\ntypes = 3\n",
        "[needs.types.req]\ndirective = \"other\"\n",
    ] {
        assert_eq!(code(text), "sphinx_needs_config", "{text}");
    }
}
#[test]
fn fields_links_and_switches_are_closed_data() {
    let configuration = parse("[needs]\nid_regex = \"^X\"\ntitle_from_content = true\nparse_dynamic_functions = false\nextra_options = [\"owner\", { name = \"cost\", schema = { type = \"number\" } }]\n\
        extra_links = [{ option = \"blocks\", incoming = \"is blocked by\", outgoing = \"blocks\", copy = true }]\nstatuses = [{ name = \"open\", description = \"\" }]\ntags = [\"a\"]\n\
        [needs.fields.tags]\nschema = { items = { enum = [\"x\"] }, minItems = 1 }\n[needs.fields.when]\nschema = { type = \"string\", format = \"date-time\" }\ndefault = \"2026-01-01T00:00:00Z\"\n\
        [needs.fields.count]\nschema = { type = \"integer\" }\nparse_variants = true\n[needs.links.tests]\nincoming = \"tested by\"\noutgoing = \"tests\"\nparse_conditions = false\n[variants]\na = 1\n").unwrap();
    let field = |name: &str| {
        configuration
            .fields
            .iter()
            .find(|field| field.name == name)
            .unwrap()
    };
    assert_eq!(
        (
            field("owner").kind,
            field("cost").kind,
            field("tags").kind,
            field("when").kind,
            field("when").format.as_deref(),
            field("count").variants
        ),
        (
            Kind::String,
            Kind::Number,
            Kind::List,
            Kind::Date,
            Some("date-time"),
            true
        )
    );
    assert_eq!(
        configuration
            .links
            .iter()
            .map(|link| (link.name.as_str(), link.conditions))
            .collect::<Vec<_>>(),
        [("links", true), ("blocks", true), ("tests", false)]
    );
    assert!(
        configuration.title_from_content
            && !configuration.parse_dynamic_functions
            && configuration.id_regex.source() == "^X"
    );
    // Which keys compute, whatever the order they were met in.
    assert_eq!(
        configuration
            .computed
            .iter()
            .map(String::as_str)
            .collect::<std::collections::BTreeSet<_>>(),
        [
            "variants",
            "needs.extra_links.blocks.copy",
            "needs.fields.when.default",
            "needs.fields.count.parse_variants"
        ]
        .into()
    );
    // An unknown key is refused wherever it stands; Sphinx-Needs itself warns and ignores it inside an entry.
    for text in [
        "[needs.fields.x]\ndervie = 1\n",
        "[needs.fields.x]\nschema = { enmu = [] }\n",
        "[needs.links.x]\ntarget_type = \"a\"\n",
        "[needs.types.req]\nicon = \"x\"\n",
        "[needs.fields.x.schema.items]\nfoo = 1\n",
        "[needs]\n[regen]\nx = 1\n",
        "[needs]\n[regen.rst]\nroles = 1\n",
    ] {
        assert_eq!(code(text), "sphinx_needs_config_key", "{text}");
    }
    // A value of the wrong shape, a name that cannot be an option, a declaration outside the profile.
    for text in [
        "x = 1\n",
        "needs = 1\n",
        "[needs]\nid_required = \"yes\"\n",
        "[needs]\nfields = []\n",
        "[needs.fields.docname]\n",
        "[needs.fields.id]\n",
        "[needs.fields.\"a b\"]\n",
        "[needs.fields.Status]\n",
        "[needs.fields.x]\nschema = { type = \"object\" }\n",
        "[needs.fields.x]\nschema = { type = \"array\", items = { type = \"integer\" } }\n",
        "[needs.fields.status]\nschema = { type = \"integer\" }\n",
        "[needs.fields.links]\n",
        "[needs.links.status]\nincoming = \"a\"\noutgoing = \"b\"\n",
        "[needs.links.x]\nincoming = 1\n",
        "[needs.fields.x]\nnullable = 1\n",
        "[needs]\nextra_links = [{ incoming = \"a\" }]\n",
        "[needs]\n[regen.rst.directives]\nreq = \"body\"\n",
        "[needs]\n[regen.rst.directives]\nbox = \"table\"\n",
        "not toml [",
    ] {
        assert_eq!(code(text), "sphinx_needs_config", "{text}");
    }
    assert_eq!(
        code("[needs]\nid_regex = \"(?i)x\"\n"),
        "sphinx_needs_id_regex"
    );
    assert_eq!(
        code("[needs.types.req]\nid_regex = \"a*?\"\n"),
        "sphinx_needs_id_regex"
    );
}
