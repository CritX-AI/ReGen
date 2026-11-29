// SPDX-License-Identifier: Apache-2.0
//! The shared seam of the requirements formats, held to the frozen examples without any reader: the
//! view read from its JSON, the typed-value tree derived from it, and the JSON written back. The
//! element lists were derived from the same hand-written views by a script of the design, so they are
//! a second derivation of addresses, roles, kinds and values, not this code's own output.
#![cfg(feature = "requirements")]
use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::requirements::{
    json, kinds,
    tree::{At, Tree},
    view::{Residue, Spanned, Value},
};
use std::path::Path;

fn example(name: &str) -> Vec<u8> {
    std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/transformations/inputs/requirements")
            .join(name),
    )
    .unwrap()
}
/// (address, role, kind, class, value) of every element but the document.
fn listed(name: &str) -> Vec<(String, String, String, String, Option<String>)> {
    let list: serde_json::Value = serde_json::from_slice(&example(name)).unwrap();
    let text = |value: &serde_json::Value| value.as_str().unwrap().to_owned();
    list["elements"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|element| element["role"] != "document")
        .map(|element| {
            (
                text(&element["address"]),
                text(&element["role"]),
                text(&element["kind"]),
                text(&element["class"]),
                element.get("value").map(text),
            )
        })
        .collect()
}
fn derived(tree: &Tree) -> Vec<(String, String, String, String, Option<String>)> {
    tree.nodes
        .iter()
        .enumerate()
        .map(|(at, node)| {
            let value = node
                .boolean
                .map(|value| value.to_string())
                .or_else(|| node.text.clone());
            (
                tree.address(at),
                if matches!(node.at, At::Name(_)) {
                    "name"
                } else {
                    "value"
                }
                .to_owned(),
                node.kind.to_owned(),
                node.class.to_owned(),
                value,
            )
        })
        .collect()
}

#[test]
fn the_tree_of_a_view_is_the_frozen_element_list() {
    let (limits, cancel) = (Limits::bounded(), NeverCancel);
    for (file, list, name, code, model) in [
        (
            "lock.rst.json",
            "lock.rst-needs.elements.json",
            "rst",
            "json_rst_shape",
            kinds::RST_NEEDS,
        ),
        (
            "lock.sysml.json",
            "lock.sysml.elements.json",
            "sysml",
            "json_sysml_shape",
            kinds::SYSML,
        ),
    ] {
        let bytes = example(file);
        let view = json::read(&bytes, name, code, false, &limits, &cancel).unwrap();
        let tree = Tree::of(&view, model, limits.units).unwrap();
        assert_eq!(derived(&tree), listed(list), "{file}");
        // Every value read from the JSON carries its bytes; a fixed member name has none.
        assert!(
            tree.nodes
                .iter()
                .all(|node| if node.kind == format!("{name}/member") {
                    node.span.is_none()
                } else {
                    node.text.is_none() || node.span.is_some()
                }),
            "{file}"
        );
        // Written back, the view is the same JSON value in the same member order, in the JSON profile's spelling.
        let written = json::write(&view, name, &limits, &cancel).unwrap();
        assert_eq!(
            regen_formats::serialize(
                regen_formats::Profile::Json,
                &bytes,
                &limits,
                &cancel,
                false
            )
            .unwrap(),
            written,
            "{file}"
        );
        assert_eq!(
            regen_formats::serialize(
                regen_formats::Profile::Json,
                &written,
                &limits,
                &cancel,
                false
            )
            .unwrap(),
            written,
            "{file}"
        );
    }
}

#[test]
fn a_view_with_residue_keeps_every_address_and_restores_kinds_only_where_json_states_them() {
    let (limits, cancel) = (Limits::bounded(), NeverCancel);
    let bytes = example("lock.reqif.json");
    let view = json::read(&bytes, "reqif", "json_reqif_shape", false, &limits, &cancel).unwrap();
    let (found, wanted) = (
        derived(&Tree::of(&view, kinds::REQIF, limits.units).unwrap()),
        listed("lock.reqif.elements.json"),
    );
    assert_eq!(found.len(), wanted.len());
    // JSON does not tell an identifier, a timestamp or an enumeration value from a string: the ReqIF writer restores those from its definitions.
    let generic = |kind: &str| {
        match kind {
            "reqif/id" | "reqif/time" => "reqif/meta-string",
            "reqif/enum" | "reqif/plain" | "reqif/date" => "reqif/string",
            other => other,
        }
        .to_owned()
    };
    for (found, wanted) in found.iter().zip(&wanted) {
        assert_eq!(
            (&found.0, &found.1, &found.4),
            (&wanted.0, &wanted.1, &wanted.4)
        );
        assert_eq!(found.2, generic(&wanted.2), "{}", wanted.0);
    }
    let written = json::write(&view, "reqif", &limits, &cancel).unwrap();
    assert_eq!(
        regen_formats::serialize(
            regen_formats::Profile::Json,
            &bytes,
            &limits,
            &cancel,
            false
        )
        .unwrap(),
        written
    );
    // Another format's member is refused, or dropped where the caller excludes it under a policy it records.
    assert_eq!(
        json::read(&bytes, "rst", "json_rst_shape", false, &limits, &cancel)
            .unwrap_err()
            .code,
        "json_rst_shape"
    );
    let foreign = json::read(&bytes, "rst", "json_rst_shape", true, &limits, &cancel).unwrap();
    assert!(
        foreign.residue.is_empty()
            && foreign.items.iter().all(|item| item.residue.is_empty())
            && foreign.items.len() == view.items.len()
    );
}

#[test]
fn a_view_outside_its_model_or_ambiguous_in_its_addresses_is_refused() {
    let (limits, cancel) = (Limits::bounded(), NeverCancel);
    let mut view = json::read(
        &example("lock.sysml.json"),
        "sysml",
        "json_sysml_shape",
        false,
        &limits,
        &cancel,
    )
    .unwrap();
    // SysML declares no date, no list and no null: such a value has no kind to be emitted under.
    for value in [
        Value::Date(Spanned::derived("2026-11-11".to_owned())),
        Value::List(vec![Spanned::derived("a".to_owned())]),
        Value::Null(None),
    ] {
        let mut changed = view.clone();
        changed.items[0].attributes[0].value = value;
        assert_eq!(
            Tree::of(&changed, kinds::SYSML, limits.units)
                .unwrap_err()
                .code,
            "view_kind"
        );
    }
    let mut residue = view.clone();
    residue.items[0]
        .residue
        .push(regen_formats::requirements::view::Member {
            name: Spanned::derived("subject".to_owned()),
            value: Residue::Time(Spanned::derived("t".to_owned())),
        });
    assert_eq!(
        Tree::of(&residue, kinds::SYSML, limits.units)
            .unwrap_err()
            .code,
        "view_kind"
    );
    let mut twice = view.clone();
    twice.items.push(twice.items[0].clone());
    assert_eq!(
        Tree::of(&twice, kinds::SYSML, limits.units)
            .unwrap_err()
            .code,
        "view_item_duplicate"
    );
    view.links.push(view.links[0].clone());
    assert_eq!(
        Tree::of(&view, kinds::SYSML, limits.units)
            .unwrap_err()
            .code,
        "view_link_duplicate"
    );
    assert_eq!(
        Tree::of(
            &regen_formats::requirements::view::View::default(),
            kinds::SYSML,
            0
        )
        .unwrap_err()
        .code,
        "limit_exceeded"
    );
    // A number JSON cannot spell is refused in writing, never respelled.
    let mut number = json::read(
        &example("lock.rst.json"),
        "rst",
        "json_rst_shape",
        false,
        &limits,
        &cancel,
    )
    .unwrap();
    number.items[1].attributes[1].value = Value::Integer(Spanned::derived("+2".to_owned()));
    assert_eq!(
        json::write(&number, "rst", &limits, &cancel)
            .unwrap_err()
            .code,
        "view_json_number"
    );
    assert!(
        ["0", "-1", "2.50", "1e9", "-0.0E-2"]
            .iter()
            .all(|lexeme| json::json_number(lexeme))
            && ["", "+1", "01", "1.", ".5", "INF", "NaN", "1e", "0x1"]
                .iter()
                .all(|lexeme| !json::json_number(lexeme))
    );
    // SysML distinguishes an explicit empty documentation comment from an absent one.
    for format in ["reqif", "rst", "needs"] {
        assert!(
            json::read(
                br#"{"items":{"A":{"text":[]}}}"#,
                format,
                "view_shape",
                false,
                &limits,
                &cancel
            )
            .is_err()
        );
    }
    for broken in [
        r#"[]"#,
        r#"{"items":[]}"#,
        r#"{"items":{"A":{"kind":"x"}}}"#,
        r#"{"items":{"A":{"text":"plain"}}}"#,
        r#"{"items":{"A":{"text":[{"e":"p","c":[]}]}}}"#,
        r#"{"documents":[{"outline":[{"body":[]}]}]}"#,
        r#"{"documents":[{"outline":[{"item":"A","heading":"H"}]}]}"#,
        r#"{"documents":[{"outline":[{"label":"l"}]}]}"#,
        r#"{"links":{"t":{"s":{"o":{"weight":1}}}}}"#,
        r#"{"other":1}"#,
    ] {
        assert_eq!(
            json::read(
                broken.as_bytes(),
                "sysml",
                "json_sysml_shape",
                false,
                &limits,
                &cancel
            )
            .unwrap_err()
            .code,
            "json_sysml_shape",
            "{broken}"
        );
    }
}

#[test]
fn a_grouped_inventory_states_every_leaf_and_syntax_unit_by_count_and_keeps_each_typed_value() {
    use regen_core::contracts::Universe;
    type Found = (Universe, Option<(u64, u64)>, Vec<String>);
    use regen_formats::{Context, Profile};
    let (limits, cancel, bytes) = (Limits::bounded(), NeverCancel, example("lock.reqif.json"));
    let units = |grouped: bool| {
        let mut found: Vec<Found> = Vec::new();
        let record = |unit: &regen_core::contracts::UnitRef<'_>| {
            found.push((
                *unit.universe,
                unit.span.map(|span| (span.start, span.end)),
                unit.path.iter().map(|part| part.0.to_owned()).collect(),
            ));
            Ok(())
        };
        if grouped {
            regen_formats::source_units_grouped(
                Profile::Json,
                &bytes,
                &Context::default(),
                "input",
                &limits,
                &cancel,
                record,
            )
            .unwrap()
        } else {
            regen_formats::source_units_in(
                Profile::Json,
                &bytes,
                &Context::default(),
                "input",
                &limits,
                &cancel,
                record,
            )
            .unwrap()
        }
        found
    };
    let (each, grouped) = (units(false), units(true));
    let of = |found: &[Found], universe: Universe| {
        found
            .iter()
            .filter(|unit| unit.0 == universe)
            .cloned()
            .collect::<Vec<_>>()
    };
    // Every typed value is a unit of its own, in the same order, whichever way the artifact is recorded.
    assert_eq!(
        of(&each, Universe::TypedValues),
        of(&grouped, Universe::TypedValues)
    );
    // The leaves partition the bytes: recorded one by one, or as one run that states how many they are.
    let (leaves, runs) = (
        of(&each, Universe::LexicalTrivia),
        of(&grouped, Universe::LexicalTrivia),
    );
    assert_eq!(
        runs,
        vec![(
            Universe::LexicalTrivia,
            Some((0, bytes.len() as u64)),
            vec!["leaves".to_owned(), leaves.len().to_string()]
        )]
    );
    // Syntax units are recorded one a type path, with the exact count of that path and the bytes its units cover.
    let (syntax, groups) = (of(&each, Universe::Syntax), of(&grouped, Universe::Syntax));
    let counted: u64 = groups
        .iter()
        .filter(|group| group.2.len() >= 2 && group.2[group.2.len() - 2] == "units")
        .map(|group| group.2.last().unwrap().parse::<u64>().unwrap())
        .sum();
    assert_eq!(
        counted + 1,
        syntax.len() as u64,
        "every syntax unit but the whole-artifact one is in a group"
    );
    for group in groups.iter().filter(|group| !group.2.is_empty()) {
        let path = &group.2[..group.2.len() - 2];
        // The units of a numbering role (`["json", "ordinal", "<n>"]`, one an array item) are one group whatever their number.
        let numbered = |unit: &[String]| {
            path.last().is_some_and(|role| role == "ordinal")
                && unit.len() == path.len() + 1
                && unit[..path.len()] == *path
                && unit[path.len()].bytes().all(|byte| byte.is_ascii_digit())
        };
        let members: Vec<_> = syntax
            .iter()
            .filter(|unit| unit.2 == path || numbered(&unit.2))
            .collect();
        assert_eq!(
            members.len().to_string(),
            *group.2.last().unwrap(),
            "{path:?}"
        );
        assert_eq!(
            group.1,
            Some((
                members.iter().map(|unit| unit.1.unwrap().0).min().unwrap(),
                members.iter().map(|unit| unit.1.unwrap().1).max().unwrap()
            )),
            "{path:?}"
        );
    }
    assert!(
        grouped.len() < each.len() / 8
            && grouped.len() <= of(&each, Universe::TypedValues).len() + 16,
        "{} units grouped, {} one by one",
        grouped.len(),
        each.len()
    );
    // A refusal family declares the codes of one shared writer; nothing shorter than a named area is a family.
    assert!(
        regen_formats::rules::declares("req_sysml_*", "req_sysml_name")
            && regen_formats::rules::declares("req_loss_*", "req_loss_unselected")
            && regen_formats::rules::declares("x", "x")
    );
    assert!(
        !regen_formats::rules::declares("req_*", "req_sysml_name")
            && !regen_formats::rules::declares("req_sysml_*", "req_needs_list_item")
            && !regen_formats::rules::declares("req_sysml*", "req_sysml_name")
    );
}
