// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "sysml-json")]
use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::{
    Context, Profile,
    requirements::{self, view::Format},
    sysml::Sysml,
    sysml_json::SysmlJson,
};
use std::{fs, path::Path};
const ROOT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../examples/transformations/inputs/requirements/"
);
type Test = Result<(), Box<dyn std::error::Error>>;
fn input(name: &str) -> std::io::Result<Vec<u8>> {
    fs::read(Path::new(ROOT).join("sysml-json").join(name))
}
#[test]
fn graph_and_view_round_trip() -> Test {
    let bytes = input("elements.json")?;
    let c = Context::default();
    let l = Limits::bounded();
    let view = SysmlJson::to_json(&bytes, &c, &l, &NeverCancel)?;
    let v: serde_json::Value = serde_json::from_slice(&view)?;
    assert_eq!(
        v.pointer("/items/R1/title").and_then(|s| s.as_str()),
        Some("Pump")
    );
    assert!(String::from_utf8_lossy(&view).contains("Supply water."));
    let back = SysmlJson::from_json(&view, &c, &l, &NeverCancel)?;
    assert_eq!(
        back,
        regen_formats::serialize(Profile::Json, &bytes, &l, &NeverCancel, false)?
    );
    Ok(())
}

#[test]
fn package_outline_and_captured_elements_share_the_json_budget() -> Test {
    let bytes = format!(
        r#"[{{"@id":"p","@type":"Package","declaredName":"{}"}}]"#,
        "a".repeat(8192)
    );
    let read = |memory_bytes| {
        SysmlJson::to_view(
            bytes.as_bytes(),
            &Context::default(),
            &Limits {
                memory_bytes,
                ..Limits::bounded()
            },
            &NeverCancel,
        )
    };
    let memory = bytes.len() as u64 * 4;
    let error = read(memory).err().ok_or("missing projection refusal")?;
    assert_eq!(error.code, "limit_exceeded");
    let refusal = regen_formats::source::Refusal::of(&error).ok_or("missing budget")?;
    assert_eq!((refusal.limit, refusal.allowed), ("memory_bytes", memory));
    assert_eq!(read(memory * 4)?.documents.len(), 1);
    Ok(())
}
#[test]
fn graph_refusals_have_source_offsets() -> Test {
    for (file, code, spelling) in [
        ("page.json", "sysml_json_shape", "{"),
        ("duplicate-id.json", "sysml_json_duplicate_id", "\"r\""),
        ("wrong-member.json", "sysml_json_member", "42"),
        (
            "missing-reference.json",
            "sysml_json_reference",
            "\"absent\"",
        ),
        ("owning-cycle.json", "sysml_json_owning_cycle", "{"),
    ] {
        let bytes = input(file)?;
        let result = SysmlJson::to_view(
            &bytes,
            &Context::default(),
            &Limits::bounded(),
            &NeverCancel,
        );
        let Err(error) = result else {
            return Err(format!("{file}: accepted").into());
        };
        assert_eq!(error.code, code, "{file}");
        assert!(
            error
                .offset
                .and_then(|n| usize::try_from(n).ok())
                .and_then(|n| bytes.get(n..))
                .is_some_and(|s| s.starts_with(spelling.as_bytes())),
            "{file}: {:?}",
            error.offset
        );
    }
    Ok(())
}
#[test]
fn project_requirements_return_in_textual_notation() -> Test {
    let paths = [
        "sysml-json/relationships.sysml",
        "sysml-json/qualified-names.sysml",
        "projects/set-a/batch.sysml",
        "projects/set-c/acquisition-gate.sysml",
        "projects/set-d/set-d.sysml",
        "projects/set-b/supervisor.sysml",
    ];
    let l = Limits::bounded();
    let c = Context::default();
    for path in paths {
        let input = fs::read(Path::new(ROOT).join(path))?;
        let convert = |s, t, bytes: &[u8]| {
            requirements::conversion(
                regen_formats::conversion_mode(s, t).unwrap_or(""),
                s,
                t,
                bytes,
                &c,
                &l,
                &NeverCancel,
            )
        };
        let graph = convert(Profile::Sysml, Profile::SysmlJson, &input)?;
        if path.ends_with("/qualified-names.sysml") {
            let view = SysmlJson::to_view(&graph, &c, &l, &NeverCancel)?;
            assert!(view.items.iter().map(|i| i.id.value.as_str()).eq([
                "'Vehicle requirements'::'Max speed'",
                r"'Vehicle requirements'::'Driver\'s côté'",
            ]));
        }
        let back = convert(Profile::SysmlJson, Profile::Sysml, &graph)?;
        assert_eq!(
            graph,
            convert(Profile::Sysml, Profile::SysmlJson, &input)?,
            "{path}: deterministic"
        );
        assert_eq!(
            Sysml::to_json(&input, &c, &l, &NeverCancel)?,
            Sysml::to_json(&back, &c, &l, &NeverCancel)?,
            "{path}"
        );
    }
    Ok(())
}

#[test]
fn stale_projection_is_not_silently_replaced() -> Test {
    let bytes = input("stale-view.json")?;
    let Err(error) = SysmlJson::from_json(
        &bytes,
        &Context::default(),
        &Limits::bounded(),
        &NeverCancel,
    ) else {
        return Err("inconsistent projection accepted".into());
    };
    assert_eq!(error.code, "json_sysml_json_shape");
    Ok(())
}

#[test]
fn ownership_depth_is_bounded_even_with_flat_json() -> Test {
    let mut chain = vec![serde_json::json!({"@id":"0","@type":"Other"})];
    let limits = Limits {
        depth: 6,
        ..Limits::bounded()
    };
    for i in 1..=limits.depth {
        chain.push(serde_json::json!({
            "@id":i.to_string(), "@type":"Other",
            "owningRelationship":{"@id":(i-1).to_string()}
        }));
        let result = SysmlJson::to_view(
            &serde_json::to_vec(&chain)?,
            &Context::default(),
            &limits,
            &NeverCancel,
        );
        if i < limits.depth {
            result?;
        } else {
            let err = result.err().ok_or("unbounded ownership depth")?;
            let refusal = err.refusal.as_deref().ok_or("missing depth limit")?;
            assert_eq!(err.code, "limit_exceeded");
            assert_eq!(
                (refusal.budget, refusal.what),
                ("depth", "SysML JSON ownership depth")
            );
            assert_eq!((refusal.ceiling, refusal.observed), (6, 7));
        }
    }
    Ok(())
}

#[test]
fn null_literal_has_no_api_metaclass() -> Test {
    let input = input("null-attribute.view.json")?;
    let Err(error) = SysmlJson::from_json(
        &input,
        &Context::default(),
        &Limits::bounded(),
        &NeverCancel,
    ) else {
        return Err("null attribute accepted".into());
    };
    assert_eq!(error.code, "json_sysml_json_null");
    Ok(())
}

#[test]
fn export_shaped_records_preserve_the_input() -> Test {
    // Authored from the ordinary.sysml named-root export; no engine IDs or library payloads.
    let seed = include_bytes!("../../../fuzz/corpus/sysml_json/named-package.json");
    let payloads: Vec<serde_json::Value> = serde_json::from_slice(seed)?;
    let records: Vec<_> = payloads
        .iter()
        .map(|p| serde_json::json!({"identity":{"@id":p.get("@id")},"payload":p}))
        .collect();
    let (c, l) = (Context::default(), Limits::bounded());
    for graph in [seed.to_vec(), serde_json::to_vec(&records)?] {
        let json = SysmlJson::to_json(&graph, &c, &l, &NeverCancel)?;
        let view: serde_json::Value = serde_json::from_slice(&json)?;
        assert_eq!(
            view.pointer("/items/R/text"),
            Some(&serde_json::json!([{"e":"p","c":["Supply water."]},{"e":"p","c":["Verify."]}]))
        );
        assert_eq!(
            SysmlJson::from_json(&json, &c, &l, &NeverCancel)?,
            regen_formats::serialize(Profile::Json, &graph, &l, &NeverCancel, false)?
        );
    }
    Ok(())
}

#[test]
fn all_documentation_joins_without_trimming_nonbreaking_space() -> Test {
    // ordinary.sysml: two Documentation members on one requirement.
    use serde_json::json;
    let rows = [
        json!({"@id":"r","@type":"RequirementUsage","declaredShortName":"R","documentation":[{"@id":"a"},{"@id":"b"}]}),
        membership("ma", "r", "a"),
        json!({"@id":"a","@type":"Documentation","body":" first\u{a0}\t"}),
        membership("mb", "r", "b"),
        json!({"@id":"b","@type":"Documentation","body":"\u{c} second  "}),
    ];
    assert_eq!(
        projected(&rows)?.pointer("/items/R/text"),
        Some(&json!([{"e":"p","c":["first\u{a0}"]},{"e":"p","c":["second"]}]))
    );
    Ok(())
}

#[test]
fn explicit_subject_names_the_part_not_the_container() -> Test {
    // Authored from inside-part.sysml: the subject's FeatureValue names a FeatureReferenceExpression.
    let mut rows = serde_json::json!([
        {"@id":"a","@type":"PartUsage","declaredShortName":"A"},
        {"@id":"p","@type":"PartUsage","declaredShortName":"P","owningRelationship":{"@id":"outside"}},
        {"@id":"r","@type":"RequirementUsage","declaredShortName":"R"},
        {"@id":"s","@type":"SatisfyRequirementUsage","owningType":{"@id":"a"},"subjectParameter":{"@id":"subject"},"satisfiedRequirement":{"@id":"r"}},
        {"@id":"subject","@type":"ReferenceUsage","ownedRelationship":[{"@id":"value"}]},
        {"@id":"value","@type":"FeatureValue","value":{"@id":"expression"}},
        {"@id":"expression","@type":"FeatureReferenceExpression","referent":{"@id":"p"}}
    ]);
    let bytes = serde_json::to_vec(&rows)?;
    let view = SysmlJson::to_view(
        &bytes,
        &Context::default(),
        &Limits::bounded(),
        &NeverCancel,
    )?;
    assert_eq!(view.links.len(), 1);
    let link = view.links.first().ok_or("missing satisfaction")?;
    assert_eq!(
        (&*link.kind.value, &*link.source.value, &*link.target.value),
        ("satisfies", "P", "R")
    );
    let relation = rows.get_mut(3).ok_or("missing relation")?;
    relation["satisfyingFeature"] = serde_json::json!({"@id":"a"});
    let bytes = serde_json::to_vec(&rows)?;
    let error = SysmlJson::to_view(
        &bytes,
        &Context::default(),
        &Limits::bounded(),
        &NeverCancel,
    )
    .err()
    .ok_or("accepted a conflicting by expression")?;
    assert_eq!(error.code, "sysml_json_member");
    let at = usize::try_from(error.offset.ok_or("missing position")?)?;
    assert!(
        bytes
            .get(at..)
            .is_some_and(|b| b.starts_with(br#"{"@id":"s","@type""#))
    );
    Ok(())
}

#[test]
fn malformed_headers_have_source_positions() -> Test {
    use serde_json::json;
    for value in [
        json!([true]),
        json!([{}]),
        json!([{"@id":1,"@type":"Other"}]),
        json!([{"@id":"r"}]),
        json!([{"@id":"r","@type":1}]),
    ] {
        let bytes = serde_json::to_vec(&value)?;
        let err = SysmlJson::to_view(
            &bytes,
            &Context::default(),
            &Limits::bounded(),
            &NeverCancel,
        )
        .err()
        .ok_or("malformed element header accepted")?;
        assert_eq!(err.code, "sysml_json_member");
        assert!(err.offset.is_some_and(|pos| pos < bytes.len() as u64));
    }
    Ok(())
}

fn assert_carried(rows: &serde_json::Value, key: &str) -> Test {
    let (c, l) = (Context::default(), Limits::bounded());
    let bytes = serde_json::to_vec(rows)?;
    let json = SysmlJson::to_json(&bytes, &c, &l, &NeverCancel)?;
    let view: serde_json::Value = serde_json::from_slice(&json)?;
    let item = view
        .pointer(&format!("/items/{key}"))
        .ok_or("missing item")?;
    assert!(item.get("attributes").is_none() && item.get("text").is_none());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&SysmlJson::from_json(
            &json,
            &c,
            &l,
            &NeverCancel
        )?)?,
        *rows
    );
    Ok(())
}
fn check(v: &serde_json::Value, code: &str, spelling: &[u8]) -> Test {
    let bytes = serde_json::to_vec(v)?;
    let error = SysmlJson::to_view(
        &bytes,
        &Context::default(),
        &Limits::bounded(),
        &NeverCancel,
    )
    .err()
    .ok_or("accepted changed meaning")?;
    assert_eq!(error.code, code);
    let pos = usize::try_from(error.offset.ok_or("no offset")?)?;
    assert!(bytes.get(pos..).is_some_and(|b| b.starts_with(spelling)));
    Ok(())
}
#[test]
fn verification_does_not_pass_an_unnamed_case() -> Test {
    verification_refuses_at_membership("VerificationCaseUsage")
}

#[test]
fn verification_does_not_pass_an_analysis_case() -> Test {
    verification_refuses_at_membership("AnalysisCaseUsage")
}

fn verification_refuses_at_membership(case_kind: &str) -> Test {
    use serde_json::json;
    check(
        &json!([
            {"@id":"R","@type":"RequirementUsage","declaredShortName":"R"},
            {"@id":"P","@type":"PartUsage","declaredShortName":"P"},
            membership("m","P","case"),
            {"@id":"case","@type":case_kind},
            {"@id":"goal","@type":"ObjectiveMembership","owningRelatedElement":{"@id":"case"},"ownedMemberElement":{"@id":"objective"}},
            {"@id":"objective","@type":"RequirementUsage"},
            {"@id":"verify","@type":"RequirementVerificationMembership","owningRelatedElement":{"@id":"objective"},"verifiedRequirement":{"@id":"R"}}
        ]),
        "sysml_json_opaque_requirement",
        br#"{"@id":"verify""#,
    )
}

#[test]
fn verification_outside_an_objective_stays_in_the_records() -> Test {
    let rows = serde_json::json!([
        {"@id":"P","@type":"PartUsage","declaredShortName":"P"},
        {"@id":"other","@type":"ReferenceUsage"},
        {"@id":"v","@type":"RequirementVerificationMembership","owningRelatedElement":{"@id":"P"},"verifiedRequirement":{"@id":"other"}}
    ]);
    let bytes = serde_json::to_vec(&rows)?;
    let (context, limits) = (Context::default(), Limits::bounded());
    let view = SysmlJson::to_view(&bytes, &context, &limits, &NeverCancel)?;
    if !view.links.is_empty() {
        return Err("verification has a projected link".into());
    }
    let json = SysmlJson::to_json(&bytes, &context, &limits, &NeverCancel)?;
    let exported: serde_json::Value = serde_json::from_slice(&json)?;
    let record = exported
        .pointer("/sysml/elements/2")
        .and_then(|v| v.as_str())
        .ok_or("missing verification record")?;
    assert_eq!(
        Some(&serde_json::from_str::<serde_json::Value>(record)?),
        rows.get(2)
    );
    Ok(())
}

#[test]
fn verification_refuses_an_unprojected_target() -> Test {
    use serde_json::json;
    check(
        &json!([
            {"@id":"P","@type":"PartUsage","declaredShortName":"P"},
            {"@id":"other","@type":"ReferenceUsage"},
            {"@id":"goal","@type":"ObjectiveMembership","owningRelatedElement":{"@id":"P"},"ownedMemberElement":{"@id":"objective"}},
            {"@id":"objective","@type":"RequirementUsage"},
            {"@id":"verify","@type":"RequirementVerificationMembership","owningRelatedElement":{"@id":"objective"},"verifiedRequirement":{"@id":"other"}}
        ]),
        "sysml_json_opaque_requirement",
        br#"{"@id":"verify""#,
    )
}

#[test]
fn meaning_changes_refuse_at_the_member() -> Test {
    use serde_json::json;
    let opaque = "sysml_json_opaque_requirement";
    let req = json!({"@id":"R","@type":"RequirementUsage","declaredShortName":"R"});
    let part = json!({"@id":"P","@type":"PartUsage","declaredShortName":"P"});
    let record = json!({"identity":{"@id":"R"},"payload":req});
    check(
        &json!([record, part]),
        "sysml_json_member",
        br#"{"@id":"P""#,
    )?;
    check(
        &json!([part, record]),
        "sysml_json_member",
        br#"{"identity""#,
    )?;
    let root = json!({"@id":"pkg","@type":"Package","owningRelationship":{"@id":"external"}});
    check(
        &json!([root,{"@id":"m","@type":"OwningMembership","ownedMemberElement":{"@id":"pkg"}}]),
        "sysml_json_member",
        br#"{"@id":"pkg","@type""#,
    )?;
    let disagreeing = json!({"@id":"pkg","@type":"Package","owningRelationship":{"@id":"external"},"owningMembership":{"@id":"different"}});
    check(
        &json!([disagreeing]),
        "sysml_json_member",
        br#"{"@id":"different""#,
    )?;
    check(
        &json!([{"identity":{"@id":"other"},"payload":req}]),
        "sysml_json_member",
        b"\"other\"",
    )?;
    check(
        &json!([{"@id":"a","@type":"AttributeUsage","owningRelationship":{"@id":"outside"}}]),
        "sysml_json_reference",
        b"\"outside\"",
    )?;
    let membership =
        json!({"@id":"m","@type":"FeatureMembership","owningRelatedElement":{"@id":"R"}});
    let attribute = json!({"@id":"a","@type":"AttributeUsage","declaredName":"x","owningRelationship":{"@id":"m"}});
    for rows in [
        json!([req, membership, attribute]),
        json!([req,membership,attribute,{"@id":"v","@type":"FeatureValue","featureWithValue":{"@id":"a"},"value":{"@id":"expr"}},{"@id":"expr","@type":"FeatureReferenceExpression"}]),
    ] {
        assert_carried(&rows, "R")?;
    }
    check(
        &json!([req,part,membership,{"@id":"doc","@type":"Documentation","owningRelationship":{"@id":"m"},"documentedElement":{"@id":"P"}}]),
        "sysml_json_member",
        b"{",
    )?;
    check(
        &json!([req,part,{"@id":"s","@type":"SatisfyRequirementUsage","isNegated":true,
        "satisfiedRequirement":{"@id":"R"},"satisfyingFeature":{"@id":"P"}}]),
        opaque,
        b"true",
    )?;
    check(
        &json!([req,part,{"@id":"d","@type":"Dependency","client":[{"@id":"P"},{"@id":"R"}],
        "supplier":[{"@id":"R"}]}]),
        opaque,
        b"{",
    )?;
    // Authored from the relationships.sysml export. A carried feature is not a link endpoint.
    let feature = json!({"@id":"other","@type":"ReferenceUsage"});
    for relation in [
        json!({"@id":"d","@type":"Dependency","client":[{"@id":"P"}],"supplier":[{"@id":"other"}]}),
        json!({"@id":"s","@type":"SatisfyRequirementUsage","satisfiedRequirement":{"@id":"R"}}),
        json!({"@id":"s","@type":"SatisfyRequirementUsage","satisfiedRequirement":{"@id":"R"},"satisfyingFeature":{"@id":"other"}}),
        json!({"@id":"v","@type":"RequirementVerificationMembership","verifiedRequirement":{"@id":"R"}}),
    ] {
        check(&json!([req, part, feature, relation]), opaque, b"{")?;
    }
    for (ty, id) in [("Documentation", "d"), ("AttributeUsage", "a")] {
        assert_carried(
            &json!([req,{"@id":"action","@type":"ActionUsage","owningRelationship":{"@id":"m"}},
            {"@id":"m","@type":"FeatureMembership","owningRelatedElement":{"@id":"R"}},
            {"@id":"n","@type":"OwningMembership","owningRelatedElement":{"@id":"action"}},
            {"@id":id,"@type":ty,"owningRelationship":{"@id":"n"}}]),
            "R",
        )?;
    }
    for (flag, value) in [("isDefault", 120), ("isInitial", 0)] {
        assert_carried(
            &json!([req,membership,attribute,{"@id":"v","@type":"FeatureValue","featureWithValue":{"@id":"a"},(flag):true,"value":{"@id":"num"}},{"@id":"num","@type":"LiteralInteger","value":value}]),
            "R",
        )?;
    }
    check(
        &json!([req,part,{"@id":"m","@type":"OwningMembership","owningRelatedElement":{"@id":"P"},
        "ownedRelatedElement":[{"@id":"v"}]}, {"@id":"v","@type":"Usage","owner":{"@id":"R"}}]),
        "sysml_json_member",
        b"{",
    )?;
    Ok(())
}

#[test]
fn unprojected_library_references_and_other_members_are_carried() -> Test {
    let bytes = br#"[{"@id":"m","@type":"MetadataUsage","metadataDefinition":{"@id":"library"},"unread":23},
        {"@id":"d","@type":"Dependency","client":[{"@id":"elsewhere"}]},
        {"@id":"v","@type":"FeatureValue","value":{"@id":"external"}},
        {"@id":"objective-member","@type":"ObjectiveMembership","ownedRelatedElement":[{"@id":"objective"}]},
        {"@id":"objective","@type":"RequirementUsage","declaredShortName":42},
        {"@id":"r","@type":"RequirementUsage","declaredName":"Pump","type":[{"@id":"lib"}]}]"#;
    let c = Context::default();
    let l = Limits::bounded();
    let view = SysmlJson::to_json(bytes, &c, &l, &NeverCancel)?;
    assert_eq!(
        SysmlJson::from_json(&view, &c, &l, &NeverCancel)?,
        regen_formats::serialize(Profile::Json, bytes, &l, &NeverCancel, false)?
    );
    Ok(())
}

#[test]
fn item_identity_uses_the_key_not_the_title() -> Test {
    let c = Context::default();
    let l = Limits::bounded();
    for title in ["Same", "Renamed"] {
        let source = format!("package Demo {{ requirement <R> {title}; requirement <S> Same; }}");
        let view = Sysml::to_view(source.as_bytes(), &c, &l, &NeverCancel)?;
        let graph: Vec<serde_json::Value> =
            serde_json::from_slice(&SysmlJson::from_view(&view, &c, &l, &NeverCancel)?)?;
        let r = graph
            .iter()
            .find(|e| e.get("declaredShortName").and_then(|v| v.as_str()) == Some("R"))
            .ok_or("no R")?;
        assert_eq!(
            r.get("@id").and_then(|v| v.as_str()),
            Some("764061a3-7633-8d05-8918-7884123f9f54")
        );
    }
    let unnamed = Sysml::to_view(b"package; package;", &c, &l, &NeverCancel)?;
    let graph: Vec<serde_json::Value> =
        serde_json::from_slice(&SysmlJson::from_view(&unnamed, &c, &l, &NeverCancel)?)?;
    let packages: Vec<_> = graph
        .iter()
        .filter(|e| e.get("@type").and_then(|v| v.as_str()) == Some("Package"))
        .filter_map(|e| e.get("@id")?.as_str())
        .collect();
    assert_eq!(
        packages,
        [
            "f0a6eed8-1401-80dd-8db7-2440d504258c",
            "94150013-4715-8ba4-b36a-1bd97c72174f"
        ]
    );
    Ok(())
}

#[cfg(all(feature = "reqif", feature = "rst"))]
#[test]
fn mapped_sysml_json_project_conversions() -> Test {
    let project = Path::new(ROOT).join("projects/set-c");
    let config = fs::read(project.join("ubproject.toml"))?;
    let mapping = fs::read(project.join("mapping.json"))?;
    let loss = fs::read(project.join("loss.json"))?;
    let c = Context {
        needs_configuration: Some(&config),
        mapping: Some(&mapping),
        loss: Some(&loss),
        ..Default::default()
    };
    let l = Limits::bounded();
    let convert = |source, target, bytes: &[u8]| {
        requirements::conversion(
            regen_formats::conversion_mode(source, target).unwrap_or(""),
            source,
            target,
            bytes,
            &c,
            &l,
            &NeverCancel,
        )
    };
    for (profile, file) in [
        (Profile::Reqif, "delivery.reqif"),
        (Profile::RstNeeds, "software-requirements.rst"),
    ] {
        let api = convert(profile, Profile::SysmlJson, &fs::read(project.join(file))?)?;
        let returned = convert(Profile::SysmlJson, profile, &api)?;
        let view: serde_json::Value =
            serde_json::from_slice(&convert(profile, Profile::Json, &returned)?)?;
        assert!(
            view.pointer("/items/RT-SW-001/text").is_some(),
            "{file}: first requirement body"
        );
    }
    let empty = br#"[{"@id":"r","@type":"RequirementUsage","declaredShortName":"R","documentation":[{"@id":"doc"}]},
        {"@id":"doc","@type":"Documentation","body":" " }]"#;
    let error = convert(Profile::SysmlJson, Profile::RstNeeds, empty)
        .err()
        .ok_or("accepted empty need documentation")?;
    assert_eq!(error.code, "req_needs_value");
    let at = usize::try_from(error.offset.ok_or("no key position")?)?;
    assert!(empty.get(at..).is_some_and(|s| s.starts_with(br#""R""#)));
    Ok(())
}

// Authored relationships carry the derived ends present in the Pilot's exports.
fn relation(id: &str, ty: &str, source: &str, target: &str) -> serde_json::Value {
    serde_json::json!({"@id":id,"@type":ty,"source":[{"@id":source}],"target":[{"@id":target}],
                      "relatedElement":[{"@id":source},{"@id":target}]})
}
fn membership(id: &str, parent: &str, child: &str) -> serde_json::Value {
    serde_json::json!({"@id":id,"@type":"OwningMembership","source":[{"@id":parent}],"target":[{"@id":child}],
        "relatedElement":[{"@id":parent},{"@id":child}],"owningRelatedElement":{"@id":parent},"ownedMemberElement":{"@id":child}})
}
fn projected(rows: &[serde_json::Value]) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    Ok(serde_json::from_slice(&SysmlJson::to_json(
        &serde_json::to_vec(rows)?,
        &Context::default(),
        &Limits::bounded(),
        &NeverCancel,
    )?)?)
}

#[test]
fn library_items_and_links_remain_local() -> Test {
    // libraries.sysml: the inherited flag is also true inside the nested package.
    use serde_json::json;
    let mut rows = vec![
        json!({"@id":"file","@type":"Namespace"}),
        membership("m", "file", "lib"),
        json!({"@id":"lib","@type":"LibraryPackage","declaredName":"Local"}),
        membership("md", "lib", "d"),
        json!({"@id":"d","@type":"RequirementDefinition","declaredName":"Spec"}),
        membership("mr", "lib", "r"),
        json!({"@id":"r","@type":"RequirementUsage","declaredShortName":"R"}),
        relation("rel", "Dependency", "r", "d"),
    ];
    let link = rows.last_mut().ok_or("no dependency")?;
    link["client"] = json!([{"@id":"r"}]);
    link["supplier"] = json!([{"@id":"d"}]);
    for row in rows.iter_mut().skip(2) {
        row["isLibraryElement"] = json!(true);
    }
    for nested in [false, true] {
        if nested {
            rows.first_mut().ok_or("no file")?["@type"] = json!("Package");
            rows.first_mut().ok_or("no file")?["declaredName"] = json!("Outer");
        }
        let view = projected(&rows)?;
        let key = if nested {
            "Outer::Local::Spec"
        } else {
            "Local::Spec"
        };
        assert!(view.pointer(&format!("/items/{key}")).is_some());
        assert!(
            view.pointer(&format!("/links/dependency/R/{key}"))
                .is_some()
        );
    }
    // A scalar-only imported classifier is not a local requirement declaration.
    rows.push(json!({"@id":"ref","@type":"RequirementDefinition","isLibraryElement":true,
        "declaredName":"FunctionalRequirementCheck","qualifiedName":"Requirements::FunctionalRequirementCheck"}));
    assert!(
        projected(&rows)?
            .pointer("/items/Requirements::FunctionalRequirementCheck")
            .is_none()
    );
    rows.drain(..2);
    let root = rows.first_mut().ok_or("no library root")?;
    root["owningRelationship"] = json!({"@id":"outside"});
    root["ownedRelationship"] = json!([{"@id":"md"},{"@id":"mr"}]);
    let named = projected(&rows)?;
    assert_eq!(
        named.pointer("/documents/0/outline"),
        Some(&json!([{"item":"Local::Spec"},{"item":"R"}]))
    );
    assert!(named.pointer("/links/dependency/R/Local::Spec").is_some());
    // A local membership also claims this externally owned classifier.
    rows.last_mut().ok_or("no classifier")?["owningRelationship"] = json!({"@id":"outside"});
    rows.push(membership("conflict", "lib", "ref"));
    check(&json!(rows), "sysml_json_member", br#"{"@id":"ref""#)?;
    Ok(())
}

#[test]
fn named_root_uses_payload_key_and_anonymous_items_stay_in_records() -> Test {
    // packages.sysml by named root; declarations.sysml's unnamed redefining part.
    use serde_json::json;
    let rows = [
        json!({"@id":"p","@type":"Package","declaredName":"Inner","owningRelationship":{"@id":"outside"}}),
        membership("m", "p", "r"),
        json!({"@id":"r","@type":"RequirementUsage","declaredName":"Duty","qualifiedName":"Outer::Inner::Duty"}),
        membership("a", "p", "u"),
        json!({"@id":"u","@type":"PartUsage","qualifiedName":"Outer::Inner::inherited"}),
    ];
    let view = projected(&rows)?;
    assert_eq!(
        view.get("items")
            .and_then(serde_json::Value::as_object)
            .map(serde_json::Map::len),
        Some(1)
    );
    assert!(view.pointer("/items/Outer::Inner::Duty").is_some());
    Ok(())
}

#[test]
fn declaration_tails_are_complete_notation() -> Test {
    // declarations.sysml: a quoted general, two specializations and a multiplicity.
    use serde_json::json;
    let mut rows = vec![
        json!({"@id":"f","@type":"PartDefinition","declaredName":"Fuel Pump"}),
        json!({"@id":"q","@type":"PartDefinition","declaredName":"Backup"}),
        json!({"@id":"d","@type":"PartDefinition","declaredName":"Combined","ownedSpecialization":[{"@id":"s1"},{"@id":"s2"}]}),
        json!({"@id":"p","@type":"PartUsage","declaredName":"usePump","ownedSpecialization":[{"@id":"t"}],"multiplicity":{"@id":"range"}}),
        json!({"@id":"range","@type":"MultiplicityRange","upperBound":{"@id":"four"}}),
        json!({"@id":"four","@type":"LiteralInteger","value":4}),
    ];
    for (id, ty, s, t) in [
        ("s1", "Subclassification", "d", "f"),
        ("s2", "Subclassification", "d", "q"),
        ("t", "FeatureTyping", "p", "f"),
    ] {
        let mut edge = relation(id, ty, s, t);
        edge.as_object_mut()
            .ok_or("no relationship")?
            .insert("general".into(), json!({"@id":t}));
        rows.push(edge);
    }
    let view = projected(&rows)?;
    assert_eq!(
        view.pointer("/items/Combined/sysml/specialization"),
        Some(&json!(":> 'Fuel Pump', Backup"))
    );
    assert_eq!(
        view.pointer("/items/usePump/sysml/specialization"),
        Some(&json!(": 'Fuel Pump' [4]"))
    );
    rows.insert(
        0,
        json!({"@id":"base","@type":"PartUsage","declaredName":"installed"}),
    );
    for (kind, op) in [("Subsetting", ":>"), ("Redefinition", ":>>")] {
        let edge = rows.last_mut().ok_or("no specialization")?;
        edge["@type"] = json!(kind);
        edge["general"] = json!({"@id":"base"});
        edge["target"] = json!([{"@id":"base"}]);
        edge["relatedElement"] = json!([{"@id":"p"},{"@id":"base"}]);
        assert_eq!(
            projected(&rows)?.pointer("/items/usePump/sysml/specialization"),
            Some(&json!(format!("{op} installed [4]")))
        );
    }
    let typing = rows.last_mut().ok_or("no typing")?;
    typing["@type"] = json!("OtherSpecialization");
    assert!(
        projected(&rows)?
            .pointer("/items/usePump/sysml/specialization")
            .is_none()
    );
    Ok(())
}

#[test]
fn only_literal_attributes_describe_the_item() -> Test {
    // ordinary.sysml and attributes.sysml: subject, constraint and connection are not requirement links.
    use serde_json::json;
    let mut rows = vec![
        json!({"@id":"r","@type":"RequirementUsage","declaredShortName":"R"}),
        membership("m", "r", "a"),
        json!({"@id":"a","@type":"AttributeUsage","declaredName":"x"}),
        relation("s", "SubjectMembership", "r", "subj"),
        json!({"@id":"subj","@type":"ReferenceUsage"}),
        relation("c", "RequirementConstraintMembership", "r", "condition"),
        json!({"@id":"condition","@type":"ConstraintUsage"}),
        relation("link", "ConnectionUsage", "r", "subj"),
    ];
    assert_carried(&json!(rows), "R")?;
    let mut assignment = relation("v", "FeatureValue", "a", "expr");
    let ends = assignment.as_object_mut().ok_or("no assignment")?;
    ends.insert("featureWithValue".into(), json!({"@id":"a"}));
    ends.insert("value".into(), json!({"@id":"expr"}));
    rows.extend([
        assignment,
        json!({"@id":"n","@type":"LiteralInteger","value":40}),
        json!({"@id":"expr","@type":"OperatorExpression","operator":"-","argument":[{"@id":"n"}]}),
    ]);
    assert_eq!(
        projected(&rows)?.pointer("/items/R/attributes/x"),
        Some(&json!(-40))
    );
    for expr in [
        json!({"@id":"expr","@type":"OperatorExpression","operator":"[]"}),
        json!({"@id":"expr","@type":"FeatureReferenceExpression"}),
    ] {
        *rows.last_mut().ok_or("no expression")? = expr;
        assert_carried(&json!(rows), "R")?;
    }
    *rows.last_mut().ok_or("no expression")? =
        json!({"@id":"expr","@type":"LiteralInteger","value":1});
    rows.get_mut(2).ok_or("no attribute")?["ownedSpecialization"] = json!([{"@id":"redef"}]);
    rows.push(relation("redef", "Redefinition", "a", "base"));
    assert_carried(&json!(rows), "R")?;
    Ok(())
}

#[test]
fn generated_satisfactions_belong_to_their_source() -> Test {
    // relationships.sysml uses both library stand-ins.
    let (c, l) = (Context::default(), Limits::bounded());
    let model = Sysml::to_view(&input("relationships.sysml")?, &c, &l, &NeverCancel)?;
    let rows: Vec<serde_json::Value> =
        serde_json::from_slice(&SysmlJson::from_view(&model, &c, &l, &NeverCancel)?)?;
    let row = |ty| {
        rows.iter()
            .find(|v| v.get("@type").and_then(|s| s.as_str()) == Some(ty))
    };
    let sat = row("SatisfyRequirementUsage").ok_or("no satisfaction")?;
    let membership = rows
        .iter()
        .find(|v| v.get("@id") == sat.pointer("/owningRelationship/@id"))
        .ok_or("no owning membership")?;
    assert_eq!(
        membership.get("@type").and_then(|s| s.as_str()),
        Some("FeatureMembership")
    );
    assert_eq!(
        membership.get("owningRelatedElement"),
        sat.get("owningType")
    );
    assert_eq!(
        membership.pointer("/ownedMemberElement/@id"),
        sat.get("@id")
    );
    let libs: Vec<_> = rows
        .iter()
        .filter(|v| v.get("@type").and_then(|s| s.as_str()) == Some("LibraryPackage"))
        .collect();
    assert_eq!(libs.len(), 2);
    assert!(
        libs.iter()
            .all(|v| v.get("isStandard").and_then(serde_json::Value::as_bool) == Some(false))
    );
    Ok(())
}
