// SPDX-License-Identifier: Apache-2.0
#![cfg(all(feature = "sysml-json", feature = "reqif", feature = "rst"))]
#[path = "common/engine.rs"]
mod engine;
use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::{
    Context, Profile,
    requirements::{self, view::Format},
    sysml::Sysml,
    sysml_json::SysmlJson,
};
use serde_json::Value;
use std::{fs, path::Path};
type Test = Result<(), Box<dyn std::error::Error>>;

// Compare requirements, not the two notations' storage. Never rewrite a paragraph or a link.
fn requirements_only(v: &mut Value, hidden: &[&str]) {
    match v {
        Value::Object(o) => {
            if let Some(m) = o.get_mut("sysml").and_then(Value::as_object_mut) {
                for key in ["elements", "imports"] {
                    m.remove(key);
                }
                if m.get("visibility").and_then(Value::as_str) == Some("public") {
                    m.remove("visibility");
                }
                if m.is_empty() {
                    o.remove("sysml");
                }
            }
            if let Some(a) = o.get_mut("outline").and_then(Value::as_array_mut) {
                a.retain(|n| {
                    n.get("opaque")
                        .and_then(Value::as_str)
                        .is_none_or(|s| hidden.contains(&s))
                });
                if a.is_empty() {
                    o.remove("outline");
                }
            }
            for child in o.values_mut() {
                requirements_only(child, hidden);
            }
        }
        Value::Array(a) => {
            for child in a {
                requirements_only(child, hidden);
            }
        }
        _ => {}
    }
}
fn textual(bytes: &[u8], c: &Context<'_>, l: &Limits) -> Result<Value, Box<dyn std::error::Error>> {
    let view = Sysml::to_view(bytes, c, l, &NeverCancel)?;
    let hidden = regen_formats::sysml::opaque_requirements(&view);
    let hidden: Vec<_> = hidden.iter().map(|s| s.value.as_str()).collect();
    let mut json = serde_json::from_slice(&Sysml::to_json(bytes, c, l, &NeverCancel)?)?;
    requirements_only(&mut json, &hidden);
    Ok(json)
}
fn accepted_text(file: &str, output: &[u8]) -> Test {
    let written = std::env::temp_dir().join(format!("regen-written-{}-{file}", std::process::id()));
    fs::write(&written, output)?;
    let answer = engine::run("sysml-v2-pilot", &written, &[]).json();
    fs::remove_file(written)?;
    assert_eq!(
        answer.get("accepted"),
        Some(&Value::Bool(true)),
        "{file}: {answer}"
    );
    Ok(())
}
fn compare_source(file: &str, actual: &Value, mut original: Value, keys: &[String]) -> Test {
    match file {
        "typed-target.sysml" => {
            assert_eq!(
                actual.get("links"),
                Some(
                    &serde_json::json!({"satisfies":{"P":{"R":{}},"Q":{"R":{}}},"verifies":{"V":{"R":{}}}})
                )
            );
            assert!(original.get("links").is_none());
            for statement in ["satisfy R by P;", "satisfy R;", "objective { verify R; }"] {
                assert!(original.to_string().contains(statement));
            }
            assert_eq!(original.get("items"), actual.get("items"));
        }
        "libraries.sysml" => {
            assert_eq!(keys, ["D", "R", "P", "E", "S"]);
            assert_eq!(
                actual.get("links"),
                Some(&serde_json::json!({"satisfies":{"P":{"R":{}}},"dependency":{"S":{"E":{}}}}))
            );
            assert!(original.get("items").is_none());
            assert!(original.to_string().contains("library package <N>"));
        }
        "ordinary.sysml" => {
            let text = original
                .pointer_mut("/items/R/text")
                .and_then(Value::as_array_mut)
                .ok_or("missing first doc")?;
            assert_eq!(text.len(), 2);
            text.push(serde_json::json!({"e":"p","c":["Inspect the supply."]}));
            assert_eq!(actual, &original);
        }
        _ => assert_eq!(actual, &original, "{file}"),
    }
    Ok(())
}
fn compare(
    path: &Path,
    bytes: &[u8],
    resources: &Path,
    opaque: bool,
    relationship_fixture: bool,
) -> Test {
    let config = fs::read(resources.join("ubproject.toml"))?;
    let mapping = fs::read(resources.join("mapping.json"))?;
    let loss = fs::read(engine::fixture("loss.json"))?;
    let c = Context {
        needs_configuration: Some(&config),
        mapping: Some(&mapping),
        loss: Some(&loss),
        ..Default::default()
    };
    let l = Limits::bounded();
    let json = SysmlJson::to_json(bytes, &c, &l, &NeverCancel);
    let mut keys = Vec::new();
    let mut expected = Value::Null;
    let file = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("missing source name")?;
    if opaque {
        let error = json
            .err()
            .ok_or("an opaque relation became a projected link")?;
        assert_eq!(error.code, "sysml_json_opaque_requirement");
        assert!(error.offset.is_some());
    } else {
        let mut actual: Value = serde_json::from_slice(&json?)?;
        let original = textual(&fs::read(path)?, &c, &l)?;
        requirements_only(&mut actual, &[]);
        keys.extend(
            actual
                .get("items")
                .and_then(Value::as_object)
                .ok_or("missing item map")?
                .keys()
                .cloned(),
        );
        compare_source(file, &actual, original, &keys)?;
        expected = actual;
    }
    for target in [Profile::Sysml, Profile::Reqif, Profile::RstNeeds] {
        let source = Profile::SysmlJson;
        let result = requirements::conversion(
            regen_formats::conversion_mode(source, target).ok_or("missing conversion")?,
            source,
            target,
            bytes,
            &c,
            &l,
            &NeverCancel,
        );
        let qualified_key = matches!(
            file,
            "packages.sysml" | "declarations.sysml" | "qualified-names.sysml"
        );
        let refusal = match (opaque, relationship_fixture, target) {
            (true, _, _) => Some("sysml_json_opaque_requirement"),
            (_, true, Profile::Reqif) => Some("sysml_reqif_identifier"),
            (_, true, Profile::RstNeeds) => Some("req_needs_value"),
            (_, _, Profile::Reqif) if qualified_key => Some("sysml_reqif_identifier"),
            (_, _, Profile::Sysml) if file == "typed-target.sysml" => {
                Some("req_sysml_reference_undeclared")
            }
            (_, _, Profile::RstNeeds) if qualified_key => Some("sysml_needs_id"),
            _ => None,
        };
        if let Some(code) = refusal {
            let error = result.err().ok_or("expected refusal")?;
            if code == "req_needs_value" {
                let pos = usize::try_from(error.offset.ok_or("no item position")?)?;
                assert!(bytes.get(pos..).is_some_and(|b| b.starts_with(b"\"R2\"")));
            }
            assert_eq!(error.code, code, "{} to {target:?}", path.display());
        } else {
            let output = result?;
            if target == Profile::Sysml {
                accepted_text(file, &output)?;
                assert_eq!(
                    textual(&output, &c, &l)?,
                    expected,
                    "{file}: written notation"
                );
            }
            let returned = requirements::to_view(target, &output, &c, &l, &NeverCancel)?;
            for key in &keys {
                assert!(
                    returned.items.iter().any(|i| &i.id.value == key),
                    "{} to {target:?}: missing {key}",
                    path.display()
                );
            }
        }
    }
    Ok(())
}
#[test]
#[ignore = "reference engines are pinned, not installed: run python3 scripts/reference_engines.py prepare, then this test with --ignored"]
fn pilot_exports_match_the_textual_requirements() -> Test {
    for source in [
        "sysml-json/relationships.sysml",
        "projects/amr/motion-gate.sysml",
        "projects/medical/acquisition-gate.sysml",
        "projects/satellite/satellite.sysml",
        "projects/automotive/supervisor.sysml",
        "sysml-json/ordinary.sysml",
        "sysml-json/inside-part.sysml",
        "sysml-json/libraries.sysml",
        "sysml-json/attributes.sysml",
        "sysml-json/declarations.sysml",
        "sysml-json/typed-target.sysml",
        "sysml-json/packages.sysml",
        "sysml-json/qualified-names.sysml",
        "sysml-json/unnamed-verification.sysml",
        "sysml-json/negated-package.sysml",
        "sysml-json/negated-part.sysml",
    ] {
        let path = engine::fixture(source);
        let resources = path.parent().ok_or("source directory missing")?;
        let export = engine::run("sysml-v2-pilot", &path, &["--export-elements"]);
        assert_eq!(export.origin(), "engine:sysml-v2-pilot 2026-09.1");
        compare(
            &path,
            &export.bytes,
            resources,
            source.contains("/negated-") || source.ends_with("/unnamed-verification.sysml"),
            source.ends_with("/relationships.sysml"),
        )?;
        if source.ends_with("/unnamed-verification.sysml") {
            let error = requirements::conversion(
                "sysml-to-reqif",
                Profile::Sysml,
                Profile::Reqif,
                &fs::read(&path)?,
                &Context::default(),
                &Limits::bounded(),
                &NeverCancel,
            )
            .err()
            .ok_or("textual conversion lost the unnamed verification")?;
            assert_eq!(error.code, "sysml_opaque_requirement");
        }
        if source.ends_with("/libraries.sysml") {
            let named = engine::run("sysml-v2-pilot", &path, &["--export-root", "Local"]);
            let view = SysmlJson::to_view(
                &named.bytes,
                &Context::default(),
                &Limits::bounded(),
                &NeverCancel,
            )?;
            assert!(
                view.items
                    .iter()
                    .map(|i| i.id.value.as_str())
                    .eq(["D", "R", "P"])
            );
            let link = view.links.first().ok_or("missing satisfaction")?;
            assert_eq!(
                (&*link.kind.value, &*link.source.value, &*link.target.value),
                ("satisfies", "P", "R")
            );
        }
        if source == "sysml-json/ordinary.sysml" {
            let named = engine::run("sysml-v2-pilot", &path, &["--export-root", "Ordinary"]);
            compare(&path, &named.bytes, resources, false, false)?;
        }
        if source.ends_with("/packages.sysml") {
            let named = engine::run("sysml-v2-pilot", &path, &["--export-root", "Outer::Inner"]);
            let keys = |bytes: &[u8]| -> regen_core::Result<Vec<String>> {
                Ok(SysmlJson::to_view(
                    bytes,
                    &Context::default(),
                    &Limits::bounded(),
                    &NeverCancel,
                )?
                .items
                .into_iter()
                .map(|i| i.id.value)
                .collect())
            };
            let subset = keys(&named.bytes)?;
            assert_eq!(subset, ["R", "Outer::Inner::Deep::Parent::Child"]);
            let whole = keys(&export.bytes)?;
            assert!(subset.iter().all(|key| whole.contains(key)));
        }
    }
    Ok(())
}
