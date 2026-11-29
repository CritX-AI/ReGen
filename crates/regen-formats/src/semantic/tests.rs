// SPDX-License-Identifier: Apache-2.0
use super::test_policy::policy;
use super::*;

fn every_node(
    profile: Profile,
    source: &[u8],
    output: &[u8],
    cross: bool,
    target_profile: Profile,
) {
    let limits = Limits::bounded();
    let cancel = regen_core::NeverCancel;
    let a = Model::parse(profile, source, &limits, &cancel)
        .unwrap()
        .unwrap();
    let b = Model::parse(target_profile, output, &limits, &cancel)
        .unwrap()
        .unwrap();
    let mut captured = Vec::new();
    crate::source_units(profile, source, "source", &limits, &cancel, |unit| {
        captured.push(serde_json::to_vec(unit).unwrap());
        Ok(())
    })
    .unwrap();
    let mut at = 0;
    let ai = a
        .index(profile, source, "source", &limits, &cancel, |unit| {
            assert_eq!(serde_json::to_vec(unit).unwrap(), captured[at]);
            at += 1;
            Ok(())
        })
        .unwrap();
    assert_eq!(at, captured.len());
    let bi = b
        .index(target_profile, output, "output", &limits, &cancel, |_| {
            Ok(())
        })
        .unwrap();
    let mut observed = 0;
    if cross {
        assert_eq!(
            ai.compare(
                ai.document().unwrap(),
                &bi,
                bi.document().unwrap(),
                &policy(),
                false,
                &cancel
            )
            .unwrap_err()
            .disposition,
            regen_core::contracts::Disposition::Unsupported
        )
    }
    a.visit(profile, source, "source", &limits, &cancel, |unit| {
        if *unit.universe != Universe::TypedValues || ai.is_reference(unit) {
            return Ok(());
        }
        let node = ai
            .unit(unit)
            .expect("actual source emission must resolve to its native node");
        let target = ai
            .corresponding(node, &bi)
            .expect("actual native address must remain representable");
        assert!(ai.compare(node, &bi, target, &policy(), cross, &cancel)?);
        bi.with_unit(target, |unit| {
            assert_eq!(bi.unit(unit), Some(target));
            Ok(())
        })?;
        observed += 1;
        Ok(())
    })
    .unwrap();
    assert!(observed > 0);
}
#[test]
fn json_native_addresses_preserve_all_normalized_nodes() {
    let source = br#" { "a": [1e0,false,null,{},[]], "b": "\u0061", "c": false } "#;
    let output = crate::serialize(
        Profile::Json,
        source,
        &Limits::bounded(),
        &regen_core::NeverCancel,
        false,
    )
    .unwrap();
    every_node(Profile::Json, source, &output, false, Profile::Json)
}

#[cfg(feature = "toml")]
#[test]
fn toml_integer_zero_contextual_relations_preserve_numeric_kinds() {
    let limits = Limits::bounded();
    let cancel = regen_core::NeverCancel;
    let mut selected = policy();
    selected.number = EquivalencePolicyNumber::ExactValue;
    selected.negative_zero = EquivalencePolicyNegativeZero::Distinct;
    for (left, right, expected) in [
        (b"x=-0".as_slice(), b"x=0".as_slice(), true),
        (b"x=+0", b"x=0", true),
        (b"x=-0.0", b"x=0.0", false),
        (b"x=0", b"x=0.0", false),
    ] {
        let a = Model::parse(Profile::Toml, left, &limits, &cancel)
            .unwrap()
            .unwrap();
        let b = Model::parse(Profile::Toml, right, &limits, &cancel)
            .unwrap()
            .unwrap();
        let ai = a
            .index(Profile::Toml, left, "source", &limits, &cancel, |_| Ok(()))
            .unwrap();
        let bi = b
            .index(Profile::Toml, right, "output", &limits, &cancel, |_| Ok(()))
            .unwrap();
        assert_eq!(
            ai.compare(
                ai.document().unwrap(),
                &bi,
                bi.document().unwrap(),
                &selected,
                false,
                &cancel
            )
            .unwrap(),
            expected
        );
    }
}
#[test]
fn equal_values_at_different_addresses_are_not_the_same_occurrence() {
    let limits = Limits::bounded();
    let cancel = regen_core::NeverCancel;
    let bytes = br#"{"a":false,"b":false}"#;
    let model = Model::parse(Profile::Json, bytes, &limits, &cancel)
        .unwrap()
        .unwrap();
    let index = model
        .index(Profile::Json, bytes, "source", &limits, &cancel, |_| Ok(()))
        .unwrap();
    let a = index
        .entries
        .iter()
        .position(|entry| entry.step == Step::Value("a"))
        .unwrap();
    let b = index
        .entries
        .iter()
        .position(|entry| entry.step == Step::Value("b"))
        .unwrap();
    assert!(
        !index
            .compare(a, &index, b, &policy(), false, &cancel)
            .unwrap()
    );
    assert!(
        !index
            .compare(
                a,
                &index,
                index.document().unwrap(),
                &policy(),
                false,
                &cancel
            )
            .unwrap()
    );
}
#[test]
fn deleted_changed_and_reordered_native_nodes_do_not_pass() {
    let limits = Limits::bounded();
    let cancel = regen_core::NeverCancel;
    let original = br#"{"a":[0,1],"present":null}"#;
    let a = Model::parse(Profile::Json, original, &limits, &cancel)
        .unwrap()
        .unwrap();
    let ai = a
        .index(Profile::Json, original, "source", &limits, &cancel, |_| {
            Ok(())
        })
        .unwrap();
    for changed in [
        br#"{"a":[0,1]}"#.as_slice(),
        br#"{"a":[0,2],"present":null}"#,
        br#"{"a":[1,0],"present":null}"#,
    ] {
        let b = Model::parse(Profile::Json, changed, &limits, &cancel)
            .unwrap()
            .unwrap();
        let bi = b
            .index(Profile::Json, changed, "output", &limits, &cancel, |_| {
                Ok(())
            })
            .unwrap();
        assert!(
            !ai.compare(
                ai.document().unwrap(),
                &bi,
                bi.document().unwrap(),
                &policy(),
                false,
                &cancel
            )
            .unwrap()
        )
    }
}
#[cfg(feature = "yaml")]
#[test]
fn aliases_bind_expanded_native_nodes_at_each_logical_occurrence() {
    let source = b"[&a {x: 0}, *a, *a]\n";
    let output = crate::serialize(
        Profile::Yaml,
        source,
        &Limits::bounded(),
        &regen_core::NeverCancel,
        true,
    )
    .unwrap();
    every_node(Profile::Yaml, source, &output, false, Profile::Yaml);
    let keyed = b"base: &k foo\n*k : 1\n";
    let output = crate::serialize(
        Profile::Yaml,
        keyed,
        &Limits::bounded(),
        &regen_core::NeverCancel,
        true,
    )
    .unwrap();
    every_node(Profile::Yaml, keyed, &output, false, Profile::Yaml)
}
#[cfg(feature = "yaml")]
#[test]
fn checked_yaml_json_nodes_need_explicit_cross_relation() {
    let source = b"a: [1, true, null, {}]\nb: \"x\"\n";
    let output = crate::yaml::Document::parse(source, &Limits::bounded())
        .unwrap()
        .to_json_checked(&Limits::bounded(), &regen_core::NeverCancel)
        .unwrap();
    every_node(Profile::Yaml, source, &output, true, Profile::Json)
}
#[cfg(feature = "toml")]
#[test]
fn toml_tables_aot_datetimes_and_scalars_keep_native_addresses() {
    let source=b"a.b = {c = [1, 2], d = -0.0}\nwhen = 07:32:00.12345678901234567890\n[[items]]\nx = 0x10\n[[items]]\nx = 2\n";
    let output = crate::serialize(
        Profile::Toml,
        source,
        &Limits::bounded(),
        &regen_core::NeverCancel,
        true,
    )
    .unwrap();
    every_node(Profile::Toml, source, &output, false, Profile::Toml)
}
#[cfg(feature = "toml")]
#[test]
fn checked_json_toml_and_toml_json_preserve_representable_nodes() {
    let limits = Limits::bounded();
    let cancel = regen_core::NeverCancel;
    let source = br#"{"a":{"b":[1,-0.0,{},[]]},"s":"x"}"#;
    let document = crate::json::Document::parse(source, &limits).unwrap();
    let output = crate::toml::from_json_checked(&document, &limits, &cancel).unwrap();
    every_node(Profile::Json, source, &output, true, Profile::Toml);
    let source = b"a.b = [0x10, 2]\n[[items]]\nx = true\n";
    let output = crate::toml::Document::parse(source, &limits)
        .unwrap()
        .to_json_checked(&limits, &cancel)
        .unwrap();
    every_node(Profile::Toml, source, &output, true, Profile::Json)
}
#[cfg(feature = "jsonl")]
#[test]
fn jsonl_record_roots_and_repeated_values_keep_record_identity() {
    let source = b"false\r\n false\r\n{\"a\":[]}\r\n";
    let output = crate::serialize(
        Profile::Jsonl,
        source,
        &Limits::bounded(),
        &regen_core::NeverCancel,
        true,
    )
    .unwrap();
    every_node(Profile::Jsonl, source, &output, false, Profile::Jsonl);
    let limits = Limits::bounded();
    let model = Model::parse(Profile::Jsonl, source, &limits, &regen_core::NeverCancel)
        .unwrap()
        .unwrap();
    let index = model
        .index(
            Profile::Jsonl,
            source,
            "source",
            &limits,
            &regen_core::NeverCancel,
            |_| Ok(()),
        )
        .unwrap();
    let first = index
        .entries
        .iter()
        .position(|entry| entry.step == Step::Record(0))
        .unwrap();
    let second = index
        .entries
        .iter()
        .position(|entry| entry.step == Step::Record(1))
        .unwrap();
    assert!(
        !index
            .compare(
                first,
                &index,
                second,
                &policy(),
                false,
                &regen_core::NeverCancel
            )
            .unwrap()
    )
}

#[cfg(feature = "yaml")]
#[test]
fn wide_yaml_numeric_mappings_compare_decoded_spelling_not_original_offsets() {
    let limits = Limits::bounded();
    let cancel = regen_core::NeverCancel;
    let mut selected = policy();
    for (source, normalized) in [("n: 0x10\n", "n: 16\n"), ("n: !!int \"16\"\n", "n: 16\n")] {
        for (width, little) in [(2, false), (2, true), (4, false), (4, true)] {
            let mut bytes = match (width, little) {
                (2, false) => vec![0xfe, 0xff],
                (2, true) => vec![0xff, 0xfe],
                (4, false) => vec![0, 0, 0xfe, 0xff],
                _ => vec![0xff, 0xfe, 0, 0],
            };
            if width == 2 {
                for unit in source.encode_utf16() {
                    bytes.extend_from_slice(&if little {
                        unit.to_le_bytes()
                    } else {
                        unit.to_be_bytes()
                    });
                }
            } else {
                for scalar in source.chars() {
                    let value = scalar as u32;
                    bytes.extend_from_slice(&if little {
                        value.to_le_bytes()
                    } else {
                        value.to_be_bytes()
                    });
                }
            }
            let model = Model::parse(Profile::Yaml, &bytes, &limits, &cancel)
                .unwrap()
                .unwrap();
            let original = model
                .index(Profile::Yaml, &bytes, "original", &limits, &cancel, |_| {
                    Ok(())
                })
                .unwrap();
            for (other, same_value, same_spelling) in [
                (source, true, true),
                (normalized, true, false),
                ("n: 17\n", false, false),
            ] {
                let target_model = Model::parse(Profile::Yaml, other.as_bytes(), &limits, &cancel)
                    .unwrap()
                    .unwrap();
                let target = target_model
                    .index(
                        Profile::Yaml,
                        other.as_bytes(),
                        "target",
                        &limits,
                        &cancel,
                        |_| Ok(()),
                    )
                    .unwrap();
                selected.number = EquivalencePolicyNumber::ExactValue;
                assert_eq!(
                    original
                        .compare(
                            original.document().unwrap(),
                            &target,
                            target.document().unwrap(),
                            &selected,
                            false,
                            &cancel
                        )
                        .unwrap(),
                    same_value
                );
                selected.number = EquivalencePolicyNumber::ExactSpelling;
                assert_eq!(
                    original
                        .compare(
                            original.document().unwrap(),
                            &target,
                            target.document().unwrap(),
                            &selected,
                            false,
                            &cancel
                        )
                        .unwrap(),
                    same_spelling
                );
            }
        }
    }
}

#[cfg(feature = "yaml")]
#[test]
fn yaml11_directive_keeps_yaml12_native_addresses_and_types() {
    let body = "flag: yes\nwords: [no, yes, on, off]\nbooleans: [true, false]\nnumbers: [012, 0o12, 0x10, 1.5]\nplain: a\u{85}b\u{2028}c\u{2029}d\nquoted: \"é😀a\u{85}b\u{2028}c\u{2029}d\"\n";
    let source = format!("%YAML 1.1\n---\n{body}");
    let yaml12 = format!("%YAML 1.2\n---\n{body}");
    every_node(
        Profile::Yaml,
        source.as_bytes(),
        yaml12.as_bytes(),
        false,
        Profile::Yaml,
    );
    every_node(
        Profile::Yaml,
        source.as_bytes(),
        body.as_bytes(),
        false,
        Profile::Yaml,
    );
}

#[cfg(feature = "yaml")]
#[test]
fn yaml11_directive_never_relates_legacy_words_to_booleans_or_decimal_to_octal() {
    let limits = Limits::bounded();
    let cancel = regen_core::NeverCancel;
    // YAML 1.2.2 core resolution supplies the distinctions independently of either parse.
    for (scalar, different) in [
        ("no", "false"),
        ("yes", "true"),
        ("on", "true"),
        ("off", "false"),
        ("012", "10"),
        ("true", "'true'"),
        ("false", "'false'"),
        ("1.5", "'1.5'"),
    ] {
        let source = format!("%YAML 1.1\n---\nvalue: {scalar}\n");
        let target = format!("%YAML 1.2\n---\nvalue: {different}\n");
        let model = Model::parse(Profile::Yaml, source.as_bytes(), &limits, &cancel)
            .unwrap()
            .unwrap();
        let other = Model::parse(Profile::Yaml, target.as_bytes(), &limits, &cancel)
            .unwrap()
            .unwrap();
        let a = model
            .index(
                Profile::Yaml,
                source.as_bytes(),
                "source",
                &limits,
                &cancel,
                |_| Ok(()),
            )
            .unwrap();
        let b = other
            .index(
                Profile::Yaml,
                target.as_bytes(),
                "target",
                &limits,
                &cancel,
                |_| Ok(()),
            )
            .unwrap();
        assert!(
            !a.compare(
                a.document().unwrap(),
                &b,
                b.document().unwrap(),
                &policy(),
                false,
                &cancel
            )
            .unwrap()
        );
    }
}

/// The requirements seam without a reader: the tree of a view binds into the index exactly as a JSON
/// document does, so every typed value of the view has the address of its JSON counterpart.
#[cfg(feature = "requirements")]
#[test]
fn a_requirements_tree_binds_at_the_addresses_of_its_json() {
    use crate::requirements::{json, kinds, tree::Tree};
    let (limits, cancel) = (Limits::bounded(), regen_core::NeverCancel);
    let directory = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/transformations/inputs/requirements/"
    );
    for (file, name, profile, model) in [
        ("lock.rst.json", "rst", Profile::RstNeeds, kinds::RST_NEEDS),
        ("lock.reqif.json", "reqif", Profile::Reqif, kinds::REQIF),
        ("lock.sysml.json", "sysml", Profile::Sysml, kinds::SYSML),
    ] {
        let bytes = std::fs::read(format!("{directory}{file}")).unwrap();
        let view = json::read(&bytes, name, "json_shape", false, &limits, &cancel).unwrap();
        let tree = Tree::of(&view, model, limits.units).unwrap();
        // The view was read from these bytes, so its spans lie in them: bind the tree as the units of this artifact.
        let mut index = Index::new(profile, limits.memory_bytes).unwrap();
        let mut units = 0;
        let mut inventory = Inventory::new("source", &bytes, &limits, &cancel, |unit| {
            units += usize::from(*unit.universe == Universe::TypedValues);
            Ok(())
        })
        .unwrap();
        let mut document = 0;
        inventory
            .emit_bound(Universe::TypedValues, Some(0..bytes.len()), &[], |unit| {
                document = index.bind(unit, Native::Tree(&tree.nodes[0]), None, Step::Document)?;
                Ok(())
            })
            .unwrap();
        tree.inventory(&mut inventory, &mut index, Some(document))
            .unwrap();
        // A format's own typed-value unit is refused while the shared seam emits them for it.
        inventory.typed_values(false);
        assert_eq!(
            inventory
                .emit(Universe::TypedValues, None, &[name, "item"])
                .unwrap_err()
                .code,
            "semantic_tree"
        );
        inventory
            .emit(Universe::Syntax, None, &["xml", "element"])
            .unwrap();
        inventory.typed_values(true);
        drop(inventory);
        assert_eq!(
            (units, index.len()),
            (tree.nodes.len() + 1, tree.nodes.len() + 1),
            "{file}"
        );
        let model = Model::parse(Profile::Json, &bytes, &limits, &cancel)
            .unwrap()
            .unwrap();
        let other = model
            .index(
                Profile::Json,
                &bytes,
                "output",
                &limits,
                &cancel,
                |_| Ok(()),
            )
            .unwrap();
        assert_eq!(
            index.len(),
            other.len(),
            "{file}: one typed value a JSON node"
        );
        for node in 0..index.len() {
            let target = index
                .corresponding(node, &other)
                .unwrap_or_else(|| panic!("{file}: node {node} has no JSON counterpart"));
            assert!(
                index
                    .compare(node, &other, target, &policy(), true, &cancel)
                    .unwrap(),
                "{file}: node {node}"
            );
            assert!(
                other
                    .compare(target, &index, node, &policy(), true, &cancel)
                    .unwrap(),
                "{file}: node {node}"
            );
            // The same-profile relation is deep and exact; a leaf's stated text is what measurement reads.
            assert!(
                index
                    .compare(node, &index, node, &policy(), false, &cancel)
                    .unwrap()
            );
            let (_, _, _, class) = index.place(node);
            assert_eq!(
                index.lexeme(node).is_some(),
                !matches!(class, "document" | "map" | "sequence" | "boolean"),
                "{file}: node {node} {class}"
            );
        }
        // Without the explicit cross relation two profiles are never compared.
        assert_eq!(
            index
                .compare(0, &other, 0, &policy(), false, &cancel)
                .unwrap_err()
                .code,
            "mapping_conversion_policy"
        );
        assert!(index.ordered() && !other.ordered());
        // A conversion's statement about a value covers the value and everything below it, and nothing beside it.
        let statements = std::collections::BTreeMap::from([(
            "/items".to_owned(),
            "mapping-exclusion".to_owned(),
        )]);
        for node in 0..index.len() {
            let pointer = index.pointer(node);
            let found = index.stated_at(node, &statements);
            assert_eq!(
                found.is_some(),
                pointer == "/items" || pointer.starts_with("/items/"),
                "{file}: {pointer}"
            );
            // Where it was stated: the value itself, or a prefix of its pointer.
            if let Some((at, length, _)) = &found {
                assert_eq!(
                    (at.as_str(), *length == at.len(), &at[..*length]),
                    (pointer.as_str(), pointer == "/items", "/items"),
                    "{file}: {pointer}"
                );
            }
            // Walking from the root to a value's pointer finds it, and its member name where that is asked for.
            if node != index.document().unwrap() {
                assert_eq!(
                    index.resolve(&pointer, index.is_name(node)),
                    Some(node),
                    "{file}: {pointer}"
                );
            }
            assert_eq!(
                index.depth(node),
                pointer.matches('/').count(),
                "{file}: {pointer}"
            );
        }
    }
}
