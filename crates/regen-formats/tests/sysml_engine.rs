// SPDX-License-Identifier: Apache-2.0
//! The SysML v2 profile against the Pilot Implementation (`sysml-v2-pilot`, 2026-09.1): an independent
//! Xtext parser with the model libraries, full name resolution and validation. Ignored until the engine is
//! prepared (`python3 scripts/reference_engines.py prepare --engine sysml-v2-pilot`).
//!
//! What agrees here: the engine accepts every fixture and the canonical notation this writer makes of it;
//! its root packages are the view's documents; it types every item placed in a package as the metaclass of
//! the item's type, with the same short name and name. What the harness does not expose: the element a
//! reference resolved to below the second level of a listing. The engine accepting a written reference
//! shows that it resolves and is valid there, not that it names the item the view names; that comparison
//! needs the engine's JSON export and stays open.
#![cfg(feature = "sysml")]
#[path = "common/engine.rs"]
mod engine;
use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::{
    Context,
    requirements::view::{Content, Format, Title},
    sysml::Sysml,
};

const IGNORED: &str = "reference engines are pinned, not installed: run python3 scripts/reference_engines.py prepare, then this test with --ignored";
fn metaclass(kind: &str) -> &'static str {
    match kind {
        "requirement" => "RequirementUsage",
        "requirement def" => "RequirementDefinition",
        "part" => "PartUsage",
        "part def" => "PartDefinition",
        "verification" => "VerificationCaseUsage",
        _ => "VerificationCaseDefinition",
    }
}
/// A model of this test's own in the temporary directory; the shared helper names its copy after a fixture in the top directory.
fn model(name: &str, text: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!(
        "regen-sysml-engine-{}-{name}.sysml",
        std::process::id()
    ));
    std::fs::write(&path, text).unwrap();
    path
}
fn basic(name: &str) -> bool {
    name.bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        && !name.as_bytes()[0].is_ascii_digit()
}

#[test]
#[ignore = "reference engines are pinned, not installed: run python3 scripts/reference_engines.py prepare, then this test with --ignored"]
fn the_pilot_implementation_accepts_the_fixtures_and_their_canonical_notation() {
    let _ = IGNORED;
    let (limits, cancel, context) = (Limits::bounded(), NeverCancel, Context::default());
    // Fixture, root elements that are no package in the source, and in the canonical notation (a root-level
    // `satisfy … by …` moves into its part).
    for (name, loose, written) in [
        ("lock.sysml", 0, 0),
        ("sysml/trace.sysml", 4, 3),
        ("sysml/carried.sysml", 0, 0),
    ] {
        let source = std::fs::read(engine::fixture(name)).unwrap();
        let view = Sysml::to_view(&source, &context, &limits, &cancel).unwrap();
        let canonical = model(
            &name.replace(['/', '.'], "-"),
            std::str::from_utf8(&Sysml::serialize(&source, &context, &limits, &cancel).unwrap())
                .unwrap(),
        );
        let packages: Vec<String> = view
            .documents
            .iter()
            .map(|document| {
                format!(
                    "Package{}{}",
                    document
                        .id
                        .as_ref()
                        .map_or(String::new(), |id| format!(" <{}>", id.value)),
                    document
                        .title
                        .as_ref()
                        .map_or(String::new(), |title| format!(" {}", title.value))
                )
            })
            .collect();
        let shown: Vec<String> = view
            .documents
            .iter()
            .filter_map(|document| document.title.as_ref())
            .map(|title| {
                if basic(&title.value) {
                    title.value.clone()
                } else {
                    format!("'{}'", title.value)
                }
            })
            .collect();
        let mut arguments = Vec::new();
        for name in &shown {
            arguments.extend(["--show", name.as_str()]);
        }
        for (path, others) in [(engine::fixture(name), loose), (canonical.clone(), written)] {
            let reference = engine::run("sysml-v2-pilot", &path, &arguments);
            assert_eq!(reference.origin(), "engine:sysml-v2-pilot 2026-09.1");
            let parsed = reference.json();
            assert_eq!(parsed["accepted"], true, "{name}: {}", parsed["errors"]);
            // The root packages are the view's documents; the other root elements are the relation statements written there.
            let elements: Vec<&str> = parsed["elements"]
                .as_array()
                .unwrap()
                .iter()
                .map(|element| element.as_str().unwrap())
                .collect();
            assert_eq!(
                elements
                    .iter()
                    .filter(|element| element.starts_with("Package"))
                    .copied()
                    .collect::<Vec<_>>(),
                packages,
                "{name}"
            );
            assert_eq!(
                elements.len() - packages.len(),
                others,
                "{name}: {elements:?}"
            );
            // Every item placed in a package is typed by the engine as the metaclass of its type, with its short name and name.
            for (document, listed) in view
                .documents
                .iter()
                .filter(|document| document.title.is_some())
                .zip(&shown)
            {
                let listing = parsed["shown"][listed.as_str()]
                    .as_str()
                    .unwrap_or_else(|| panic!("{name}: no listing of {listed}"));
                for node in &document.outline {
                    let Content::Item(id) = &node.content else {
                        continue;
                    };
                    let item = view
                        .items
                        .iter()
                        .find(|item| item.id.value == id.value)
                        .unwrap();
                    let short = match (
                        item.residue.iter().any(|member| member.name.value == "key"),
                        item.residue
                            .iter()
                            .find(|member| member.name.value == "short_name")
                            .map(|member| &member.value),
                    ) {
                        (false, _) => format!(" <{}>", item.id.value),
                        (true, Some(regen_formats::requirements::view::Residue::String(short))) => {
                            format!(" <{}>", short.value)
                        }
                        (true, _) => String::new(),
                    };
                    let title = match &item.title {
                        Some(Title::Plain(title)) => format!(" {}", title.value),
                        _ => String::new(),
                    };
                    let line = format!(
                        "  [OwningMembership] {}{short}{title} (id)",
                        metaclass(&item.kind.as_ref().unwrap().value)
                    );
                    assert!(
                        listing.lines().any(|found| found == line),
                        "{name}: the engine does not list {line:?} in {listed}:\n{listing}"
                    );
                }
            }
        }
        let _ = std::fs::remove_file(canonical);
    }
}

#[test]
#[ignore = "reference engines are pinned, not installed: run python3 scripts/reference_engines.py prepare, then this test with --ignored"]
fn the_pilot_implementation_refuses_what_this_profile_does_not_read_as_a_link() {
    let (limits, cancel, context) = (Limits::bounded(), NeverCancel, Context::default());
    // A feature nested in a definition, referred to from outside through `::`: the engine refuses the model
    // (KerML 8.3.3.3.10, validateSubsettingFeaturingTypes); this reader keeps the statement an opaque unit and the
    // writer refuses to write such a link. An earlier canonical file of this package was refused by the engine for it.
    let nested = model(
        "nested",
        "package P {\n    requirement def G {\n        requirement <'N'>;\n    }\n    part <'S'> {\n        satisfy G::'N';\n    }\n}\n",
    );
    let refused = engine::run("sysml-v2-pilot", &nested, &[]).json();
    assert!(
        refused["accepted"] == false
            && refused["errors"]
                .as_array()
                .unwrap()
                .iter()
                .any(|error| error.as_str().unwrap().contains("accessible feature")),
        "{refused}"
    );
    let view =
        Sysml::to_view(&std::fs::read(&nested).unwrap(), &context, &limits, &cancel).unwrap();
    assert!(view.links.is_empty() && regen_formats::sysml::opaque_requirements(&view).len() == 1);
    let _ = std::fs::remove_file(nested);
    // The same relation to a requirement in a package is a link here and a model the engine accepts.
    let flat = model(
        "flat",
        "package P {\n    package G {\n        requirement <'N'>;\n    }\n    part <'S'> {\n        satisfy G::'N';\n    }\n}\n",
    );
    assert_eq!(
        engine::run("sysml-v2-pilot", &flat, &[]).json()["accepted"],
        true
    );
    let view = Sysml::to_view(&std::fs::read(&flat).unwrap(), &context, &limits, &cancel).unwrap();
    assert_eq!(
        view.links
            .iter()
            .map(|link| (
                link.kind.value.as_str(),
                link.source.value.as_str(),
                link.target.value.as_str()
            ))
            .collect::<Vec<_>>(),
        [("satisfies", "S", "N")]
    );
    let _ = std::fs::remove_file(flat);
}
