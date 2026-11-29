// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "four-part")]
#[path = "support/four_part.rs"]
mod supplied;
use regen_core::{NeverCancel, contracts::Limits};
use regen_state::{four_part::*, four_part_projection as projector};
use std::collections::{BTreeMap, BTreeSet};

#[test]
fn one_capture_has_exact_nine_products_complete_maps_and_native_observations() {
    let mut fixture = supplied::fixture();
    let projection = fixture.projection().unwrap();
    assert_eq!(projection.products.len(), 9);
    assert_eq!(projection.svgs.len(), 7);
    assert_eq!(projection.traces.len(), 8);
    assert_eq!(projection.export.palette_recipe, fixture.state.palette);
    assert_eq!(projection.controls.palettes[0].id, "synthetic-primary");
    let record: ExportRecord = serde_json::from_str(&projection.json).unwrap();
    assert_eq!(record, projection.export);
    for product in &projection.products {
        let text = match product.media_type() {
            "application/json" => &projection.json,
            "text/css" => &projection.css,
            "image/svg+xml" => {
                &projection
                    .svgs
                    .iter()
                    .find(|svg| product.id() == format!("four-part-svg-{}", svg.view.as_str()))
                    .unwrap()
                    .text
            }
            _ => panic!("unexpected product"),
        };
        assert_eq!(product.len(), text.len() as u64);
        assert_eq!(product.digest(), regen_core::sha256(text.as_bytes()));
    }
    for trace in &projection.traces {
        assert!(trace.observations.contains("\"event\":\"emit\""));
        assert!(trace.observations.contains("\"event\":\"lookup\""));
        assert!(trace.observations.contains("\"span\""));
        assert!(trace.context.contains("\"parts\""));
    }
    assert!(projection.maps.iter().any(|m| m.relation == "copy"
        && projection.map_sources[usize::from(m.source)].id() == "synthetic-geometry"));
    assert!(projection.maps.iter().any(|m| m.relation == "derived"
        && projection.map_sources[usize::from(m.source)].id() == "test-authored-state"));
    assert!(
        projection
            .maps
            .iter()
            .all(|m| m.output_start <= m.output_end
                && m.source_start.is_some() == m.source_end.is_some()
                && usize::from(m.source) < projection.map_sources.len())
    );
    let mut source_ids = BTreeSet::new();
    for source in &projection.map_sources {
        assert!(source_ids.insert(source.id()));
        source
            .verify(
                &fixture
                    .artifacts
                    .iter()
                    .find(|(a, _)| a.id() == source.id())
                    .unwrap()
                    .1,
            )
            .unwrap();
    }
    for map in &projection.maps {
        let output = match map.product.as_str() {
            "json" => &projection.json,
            "css" => &projection.css,
            product => {
                &projection
                    .svgs
                    .iter()
                    .find(|svg| product == format!("svg-{}", svg.view.as_str()))
                    .unwrap()
                    .text
            }
        };
        assert!(map.output_end <= output.len() as u64);
        if let (Some(start), Some(end)) = (map.source_start, map.source_end) {
            let source = &fixture
                .artifacts
                .iter()
                .find(|(a, _)| a.id() == projection.map_sources[usize::from(map.source)].id())
                .unwrap()
                .1;
            assert!(start <= end && end <= source.len() as u64);
            if map.relation == "copy" {
                assert_eq!(
                    &source[start as usize..end as usize],
                    &output.as_bytes()[map.output_start as usize..map.output_end as usize]
                );
            }
        }
    }
    assert!(
        projection
            .maps
            .iter()
            .filter(|map| map.product == "json"
                && projection.map_sources[usize::from(map.source)].id() == "test-authored-state"
                && map.source_start.is_some())
            .count()
            >= 6
    );
}

// This independent closed-profile CSS extraction reads ONLY CSS, not JSON,
// projector context, state, template, resource cache or original input.
fn css_display(css: &str) -> Option<Vec<(String, BTreeMap<String, String>)>> {
    let mut tail = css.trim();
    let mut result = Vec::new();
    while !tail.is_empty() {
        let open = tail.find('{')?;
        let close = tail.find('}')?;
        if close < open || tail[open + 1..close].contains('{') {
            return None;
        }
        let selector = tail[..open].trim();
        let mut declarations = BTreeMap::new();
        for declaration in tail[open + 1..close]
            .split(';')
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let colon = declaration.find(':')?;
            if declarations
                .insert(
                    declaration[..colon].trim().into(),
                    declaration[colon + 1..].trim().into(),
                )
                .is_some()
            {
                return None;
            }
        }
        result.push((selector.into(), declarations));
        tail = tail[close + 1..].trim();
        if result.len() > 5 {
            return None;
        }
    }
    (result.len() == 5).then_some(result)
}
fn permutations() -> Vec<[u8; 4]> {
    let mut result = Vec::new();
    for a in 0..4 {
        for b in 0..4 {
            for c in 0..4 {
                for d in 0..4 {
                    let mapping = [a, b, c, d];
                    if valid_mapping(&mapping) {
                        result.push(mapping);
                    }
                }
            }
        }
    }
    result
}
#[test]
fn all_placements_keep_physical_geometry_prefixes_and_independent_css_assignment() {
    let mut fixture = supplied::fixture();
    let first = fixture.projection().unwrap();
    let prefixes: Vec<_> = first
        .svgs
        .iter()
        .map(|svg| (svg.view, svg.prefix.clone()))
        .collect();
    for mapping in permutations() {
        fixture.state.mapping = mapping;
        let projection = fixture.projection().unwrap();
        let css = css_display(&projection.css).unwrap();
        assert_eq!(
            css[0].1["--regen-revision"],
            fixture.state.revision.to_string()
        );
        for (part, assigned) in mapping.iter().enumerate() {
            let role = &projection.controls.roles[*assigned as usize].id;
            assert_eq!(css[part + 1].1["--regen-role"], format!("\"{role}\""));
            assert_eq!(
                css[part + 1].1["stroke"],
                projection.export.roles[*assigned as usize].color
            );
            assert!(css[part + 1].0.contains(&format!(
                "data-segment=\"{}\"",
                projection.controls.parts[part].id
            )));
        }
        for svg in &projection.svgs {
            assert_eq!(
                prefixes
                    .iter()
                    .find(|(view, _)| *view == svg.view)
                    .unwrap()
                    .1,
                svg.prefix
            );
            for (part, assigned) in mapping.iter().enumerate() {
                assert!(svg.text.contains(&format!(
                    "data-segment=\"{}\" data-role=\"{}\"",
                    projection.controls.parts[part].id,
                    projection.controls.roles[*assigned as usize].id
                )));
            }
            for literal in [
                "x=\"5\" y=\"5\" width=\"40\" height=\"40\"",
                "x=\"55\" y=\"5\"",
                "x=\"55\" y=\"55\"",
                "x=\"5\" y=\"55\"",
            ] {
                assert!(svg.text.contains(literal));
            }
            assert!(
                !svg.text.contains("<style")
                    && !svg.text.contains("style=")
                    && !svg.text.contains("href=")
            );
        }
    }
}
#[test]
fn identity_labels_and_each_css_population_mutation_are_observable() {
    let mut fixture = supplied::fixture();
    fixture.state.title = "<&\"' 雪 🚀".into();
    let projection = fixture.projection().unwrap();
    assert!(
        projection
            .svgs
            .iter()
            .all(|svg| svg.text.contains("&lt;&amp;&quot;&#39; 雪 🚀"))
    );
    assert_eq!(
        serde_json::from_str::<ExportRecord>(&projection.json)
            .unwrap()
            .title,
        fixture.state.title
    );
    let baseline = css_display(&projection.css).unwrap();
    for needle in [
        "--regen-revision: 0",
        "--regen-state-sha256:",
        "--regen-model-sha256:",
        "--regen-specimen-sha256:",
        "--regen-recipe-sha256:",
        "--role-alpha:",
        "data-segment=\"northwest\"",
        "--regen-role: \"alpha\"",
        "#2060C0",
    ] {
        assert!(
            projection.css.contains(needle),
            "challenge population absent: {needle}"
        );
        let altered = projection.css.replacen(needle, &format!("{needle}x"), 1);
        assert_ne!(
            css_display(&altered),
            Some(baseline.clone()),
            "inverse ignored mutation {needle}"
        );
    }
    assert!(css_display(&(projection.css.clone() + "a{color:red}")).is_none());
}
#[test]
fn missing_forged_overlimit_cancelled_resources_and_active_svg_fail_closed() {
    let mut fixture = supplied::fixture();
    fixture
        .resources
        .resources
        .retain(|r| r.logical_id != "four-part-css-policy");
    fixture.finish();
    assert!(fixture.projection().is_err());
    let mut fixture = supplied::fixture();
    fixture
        .artifacts
        .iter_mut()
        .find(|(a, _)| a.id() == "four-part-svg-template")
        .unwrap()
        .1[0] ^= 1;
    assert!(fixture.projection().is_err());
    let mut limits = Limits::bounded();
    limits.output_bytes = 1;
    let mut fixture = supplied::fixture();
    let document = fixture.state_document();
    assert!(
        fixture
            .resources
            .with_view(|resources| projector::project(
                &fixture.state,
                &fixture.identity,
                &document,
                resources,
                &fixture,
                &limits,
                &NeverCancel
            ))
            .unwrap()
            .is_err()
    );
    struct Cancelled;
    impl regen_core::Cancellation for Cancelled {
        fn is_cancelled(&self) -> bool {
            true
        }
    }
    assert!(
        fixture
            .resources
            .with_view(|resources| projector::project(
                &fixture.state,
                &fixture.identity,
                &document,
                resources,
                &fixture,
                &Limits::bounded(),
                &Cancelled
            ))
            .unwrap()
            .is_err()
    );
    let prefix = "synthetic-demo-all";
    for forbidden in [
        "<script/>",
        "<style/>",
        "<foreignObject/>",
        "<image href=\"https://example.invalid/\"/>",
        "<animate/>",
        "<path onclick=\"alert(1)\"/>",
        "<path style=\"fill:red\"/>",
        "<path fill=\"url(https://example.invalid/)\"/>",
        "<stop stop-color=\"url(https://example.invalid/)\"/>",
        "<path mask=\"url(#missing)\"/>",
        "<g id=\"synthetic-demo-all-a\"/><g id=\"synthetic-demo-all-a\"/>",
    ] {
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 100\">{forbidden}</svg>"
        );
        assert!(
            projector::admit_svg(svg.as_bytes(), prefix, &Limits::bounded(), &NeverCancel).is_err(),
            "active/dangling product admitted: {forbidden}"
        );
    }
}
#[test]
fn artwork_capture_is_recipe_spelling_title_and_revision_independent_but_export_is_not() {
    let mut fixture = supplied::fixture();
    let document = fixture.state_document();
    let basis = SnapshotBasis {
        model: fixture.identity.clone(),
        state_document: document.clone(),
        state_bytes: serde_json::to_string(&fixture.state).unwrap(),
        state: fixture.state.clone(),
        context: Context::Artwork,
    };
    let first = fixture
        .resources
        .with_view(|resources| {
            projector::render_snapshot(
                &basis,
                resources,
                &fixture,
                &Limits::bounded(),
                &NeverCancel,
            )
        })
        .unwrap()
        .unwrap();
    fixture.state.title = "New title".into();
    fixture.state.revision = 1;
    let colors = palette_colors(&fixture.state.palette);
    fixture.state.palette = PaletteRecipe::Seeded {
        base: colors,
        seed: "explicit zero-amplitude recipe".into(),
        amplitude: 0,
    };
    let later = SnapshotBasis {
        model: fixture.identity.clone(),
        state_document: fixture.state_document(),
        state_bytes: serde_json::to_string(&fixture.state).unwrap(),
        state: fixture.state.clone(),
        context: Context::Artwork,
    };
    let second = fixture
        .resources
        .with_view(|resources| {
            projector::render_snapshot(
                &later,
                resources,
                &fixture,
                &Limits::bounded(),
                &NeverCancel,
            )
        })
        .unwrap()
        .unwrap();
    assert_eq!(first, second);
    let SnapshotPayload::Artwork { svgs } = first else {
        panic!("artwork context")
    };
    assert!(
        svgs.iter()
            .all(|svg| !svg.text.contains("data-state-sha256")
                && !svg.text.contains("data-revision")
                && !svg.text.contains("New title"))
    );
    let export = fixture.projection().unwrap();
    assert_eq!(export.export.authored_revision, 1);
    assert_eq!(export.export.palette_recipe, fixture.state.palette);
    assert_eq!(
        export
            .svgs
            .iter()
            .map(|s| s.prefix.as_str())
            .collect::<BTreeSet<_>>()
            .len(),
        7
    );
}
