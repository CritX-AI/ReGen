// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "requirement-set")]
use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::{
    Profile,
    requirement_set::{Resources, import},
};
const SPEC: &[u8] = include_bytes!("../../../examples/specification/spec.md");
#[test]
fn markdown_contract() {
    let run = |body| {
        import(
            Profile::CommonMark,
            ("spec.md", body),
            &Resources::default(),
            &Limits::bounded(),
            &NeverCancel,
        )
    };
    let imported = run(SPEC).unwrap();
    assert_eq!(
        imported.set.canonical_bytes().unwrap(),
        include_bytes!("../../regen-core/contracts/fixtures/requirement-set.json")
    );
    assert_eq!(imported.undeclared["REQ-LOCK-1"], ["domain", "targets"]);
    assert!(
        run(b"| ID | Shall | Strength |\n|---|---|---|\n")
            .unwrap_err()
            .message
            .contains("Acceptance")
    );
}
#[test]
fn property_only_inheritance() {
    let limits = Limits::bounded();
    let base=import(Profile::CommonMark,("base.md",b"| ID | Shall | Acceptance | Strength | Targets | Domain |\n|---|---|---|---|---|---|\n| REQ-A-1 | S | A | V1 | linux, mac | native |"),&Resources::default(),&limits,&NeverCancel).unwrap().set.canonical_bytes().unwrap();
    let r=import(Profile::CommonMark,("spec.md",b"| ID | Shall | Acceptance | Strength | Property | Domain |\n|---|---|---|---|---|---|\n| REQ-B-1 | S | A | V2 | base.json#REQ-A-1 | other |"),&Resources{properties:&[("base.json",&base)],..Resources::default()},&limits,&NeverCancel).unwrap();
    let row = &r.set.requirements[0];
    assert_eq!(row.domain.as_deref(), Some("other"));
    assert_eq!(row.targets.as_ref().unwrap(), &["linux", "mac"]);
    assert_eq!(
        row.property.as_ref().unwrap().record.sha256,
        regen_core::sha256(&base)
    );
}
#[cfg(all(feature = "reqif", feature = "rst", feature = "sysml"))]
#[test]
fn native_examples_agree() {
    macro_rules! lock {
        ($file:literal) => {
            include_bytes!(concat!(
                "../../../examples/transformations/inputs/requirements/",
                $file
            ))
            .as_slice()
        };
    }
    let aliases: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../examples/specification/lock-mapping.json"
    ))
    .unwrap();
    for (profile, body) in [
        (Profile::Reqif, lock!("lock.reqif")),
        (Profile::RstNeeds, lock!("lock.rst")),
        (
            Profile::Sysml,
            include_bytes!("../../../examples/specification/lock.sysml").as_slice(),
        ),
    ] {
        let r = import(
            profile,
            ("spec", body),
            &Resources {
                mapping: (profile != Profile::Sysml).then_some((
                    "map.json",
                    include_bytes!("../../../examples/specification/lock-mapping.json"),
                )),
                needs_configuration: (profile == Profile::RstNeeds)
                    .then_some(("ubproject.toml", lock!("ubproject.toml"))),
                ..Resources::default()
            },
            &Limits::bounded(),
            &NeverCancel,
        )
        .unwrap();
        assert_eq!(r.set.requirements.len(), 2);
        if profile == Profile::RstNeeds {
            assert!(
                r.skipped
                    .iter()
                    .any(|s| s == "test_lock_engages_within_200_ms")
            );
        }
        for (row, (native, shall)) in r.set.requirements.iter().zip([
            (
                "LOCK-R01",
                "The controller shall engage the lock within 200 ms of a lock command.",
            ),
            (
                "LOCK-R02",
                "The controller shall report the lock state once per cycle.",
            ),
        ]) {
            assert_eq!(row.shall, shall);
            assert_eq!(row.id, aliases[native]["id"].as_str().unwrap());
            assert_eq!(
                row.acceptance,
                aliases[native]["acceptance"].as_str().unwrap()
            );
            use regen_core::requirement_set::{MappedClaim::*, Strength};
            assert_eq!(row.strength, Strength::V2);
            if profile == Profile::Sysml {
                assert!(row.mapped_claims.is_empty() && r.set.mapping.is_none());
            } else {
                assert_eq!(row.mapped_claims, [Acceptance, Strength]);
            }
        }
    }
}

#[test]
fn mapping_cannot_fill_markdown_or_name_an_absent_item() {
    let run = |source, mapping| {
        import(
            Profile::CommonMark,
            ("spec.md", source),
            &Resources {
                mapping: Some(("map", mapping)),
                ..Default::default()
            },
            &Limits::bounded(),
            &NeverCancel,
        )
    };
    let blank = b"| ID | Shall | Acceptance | Strength |\n|---|---|---|---|\n| REQ-A-1 | S | | |";
    assert!(
        run(
            blank,
            br#"{"REQ-A-1":{"id":"REQ-A-1","acceptance":"A","strength":"V2"}}"#
        )
        .unwrap_err()
        .message
        .contains("in the specification")
    );
    assert!(
        run(SPEC, br#"{"typo":{"id":"REQ-A-1"}}"#)
            .unwrap_err()
            .message
            .contains("names typo")
    );
}

#[cfg(feature = "sysml")]
#[test]
fn scoped_golden_binds_actual_source_and_mapping_claims() {
    use regen_formats::requirement_set::{Scope, import_with_property_reader};
    let source = r#"requirement <'LOCK-R01'> { doc /* The controller shall engage the lock. */ attribute property = "scope/é.json#scope"; }"#.as_bytes();
    let mapping = br#"{"LOCK-R01":{"id":"REQ-LOCK-1","acceptance":"A lock command engages the lock.","strength":"V2"}}"#;
    let property = br#"{"scope":["native","linux-x64"]}"#;
    let r = import_with_property_reader(
        Profile::Sysml,
        ("spec/lock.sysml", source),
        &Resources {
            mapping: Some(("spec/mapping.json", mapping)),
            properties: &[("scope/é.json", property)],
            ..Default::default()
        },
        &Limits::bounded(),
        &NeverCancel,
        |(_, bytes)| {
            let data: std::collections::BTreeMap<String, (String, String)> =
                serde_json::from_slice(bytes).unwrap();
            Ok((
                "critx.example-2/1".into(),
                data.into_iter()
                    .map(|(k, (domain, target))| {
                        (
                            k,
                            Scope {
                                domain: Some(domain),
                                targets: Some(vec![target]),
                            },
                        )
                    })
                    .collect(),
            ))
        },
    )
    .unwrap();
    assert_eq!(
        r.set.canonical_bytes().unwrap(),
        include_bytes!("../../regen-core/contracts/fixtures/requirement-set-scoped.json")
    );
}
