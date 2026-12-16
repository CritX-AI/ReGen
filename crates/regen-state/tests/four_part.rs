// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "four-part")]
use regen_core::{ArtifactStorage, BindingStorage, sha256};
use regen_state::{contracts::Limits, example::MAX_REVISION, four_part::*, wire};
fn binding(id: &str, bytes: &[u8]) -> BindingStorage {
    BindingStorage::new(id, "1.0.0", sha256(bytes)).unwrap()
}
fn specimen() -> Specimen {
    Specimen {
        format: "regen.four-part-specimen/1".into(),
        id: "synthetic-parts".into(),
        parts: ["north-west", "north-east", "south-east", "south-west"].map(|s| NamedSlot {
            id: s.into(),
            label: s.into(),
        }),
        roles: ["first", "second", "third", "fourth"].map(|s| NamedSlot {
            id: s.into(),
            label: s.into(),
        }),
        default_mapping: [0, 1, 2, 3],
        palettes: vec![PalettePreset {
            id: "synthetic".into(),
            label: "Synthetic RGB".into(),
            colors: [[10, 20, 30], [40, 50, 60], [70, 80, 90], [100, 110, 120]],
        }],
        default_palette: "synthetic".into(),
        source_bindings: vec![
            ArtifactStorage::capture(
                "synthetic-source",
                "model-resource",
                "text/plain",
                binding("synthetic-source-profile", b"profile"),
                b"four squares, no private artwork",
            )
            .unwrap(),
        ],
        source_map: "synthetic-map".into(),
    }
}
fn reference(id: &str) -> ResourceBinding {
    ResourceBinding {
        logical_id: id.into(),
        binding: binding(id, id.as_bytes()),
    }
}
fn recipe(specimen: &BindingStorage) -> ProjectionRecipe {
    ProjectionRecipe {
        format: "regen.four-part-projection-recipe/1".into(),
        specimen: specimen.clone(),
        svg_template: reference("svg"),
        css_template: reference("css"),
        template_policy: reference("template-policy"),
        svg_namespace: "synthetic".into(),
        views: VIEWS.map(|view| ViewInstance {
            view,
            instance_id: view.as_str().into(),
        }),
        material: Material {
            mono_ink: "#112233".into(),
            silver: ["#EEEEEE", "#AAAAAA", "#666666", "#222222"].map(str::to_owned),
            surface: "#FFFFFF".into(),
            detail: "#FFFFFF".into(),
            signal: "#FFFFFF".into(),
            surface_opacity: 100,
            detail_opacity: 160,
            signal_opacity: 320,
            gradient_start_opacity: 1000,
            gradient_end_opacity: 650,
        },
        source_map: reference("synthetic-map"),
        svg_policy: reference("svg-policy"),
        css_policy: reference("css-policy"),
    }
}
fn state() -> State {
    let s = specimen();
    State::initial(
        &s,
        binding(&s.id, &serde_json::to_vec(&s).unwrap()),
        binding("synthetic-recipe", b"recipe"),
        "Synthetic".into(),
    )
    .unwrap()
}
fn permutations() -> Vec<[u8; 4]> {
    let mut result = Vec::new();
    for a in 0..4 {
        for b in 0..4 {
            for c in 0..4 {
                for d in 0..4 {
                    let m = [a, b, c, d];
                    if valid_mapping(&m) {
                        result.push(m);
                    }
                }
            }
        }
    }
    result
}
#[test]
fn complete_24_placements_384_exchanges_96_noops_288_changes() {
    let specimen = specimen();
    let mut noops = 0;
    let mut changes = 0;
    assert_eq!(permutations().len(), 24);
    for mapping in permutations() {
        let original = State { mapping, ..state() };
        let same = reduce(&original, &Command::Mapping { mapping }, &specimen).unwrap();
        assert!(same.state.is_none());
        for role in 0..4 {
            for part in 0..4 {
                let holder = mapping.iter().position(|r| *r == role).unwrap();
                let transition =
                    reduce(&original, &Command::Exchange { role, part }, &specimen).unwrap();
                if holder == usize::from(part) {
                    noops += 1;
                    assert!(transition.state.is_none());
                    assert!(transition.changed_dependencies.is_empty());
                } else {
                    changes += 1;
                    let mut expected = mapping;
                    expected.swap(holder, usize::from(part));
                    let next = transition.state.unwrap();
                    assert_eq!(next.mapping, expected);
                    assert_eq!(next.revision, 1);
                    assert_eq!(next.palette, original.palette);
                    assert_eq!(next.specimen, original.specimen);
                    assert_eq!(next.recipe, original.recipe);
                    assert_eq!(next.title, original.title);
                    assert_eq!(
                        transition.changed_dependencies,
                        [DependencyKind::Artwork, DependencyKind::Export]
                    );
                    assert!(
                        reduce(&next, &Command::Exchange { role, part }, &specimen)
                            .unwrap()
                            .state
                            .is_none()
                    );
                    let inverse = reduce(
                        &next,
                        &Command::Exchange {
                            role,
                            part: holder as u8,
                        },
                        &specimen,
                    )
                    .unwrap()
                    .state
                    .unwrap();
                    assert_eq!(inverse.mapping, mapping);
                    assert_eq!(inverse.revision, 2);
                }
            }
        }
        let reset = reduce(&original, &Command::ResetMapping {}, &specimen).unwrap();
        if mapping == specimen.default_mapping {
            assert!(reset.state.is_none());
        } else {
            let reset = reset.state.unwrap();
            assert_eq!(reset.mapping, specimen.default_mapping);
            assert_eq!(reset.palette, original.palette);
            assert!(
                reduce(&reset, &Command::ResetMapping {}, &specimen)
                    .unwrap()
                    .state
                    .is_none()
            );
        }
        for target in permutations() {
            let t = reduce(&original, &Command::Mapping { mapping: target }, &specimen).unwrap();
            assert_eq!(t.state.is_some(), target != mapping);
            if let Some(next) = t.state {
                assert_eq!(next.mapping, target);
                assert_eq!(next.palette, original.palette);
            }
        }
    }
    assert_eq!((noops, changes), (96, 288));
}
#[test]
fn palette_title_and_recipe_identity_have_exact_dependencies() {
    let s = State {
        mapping: [3, 2, 1, 0],
        ..state()
    };
    let specimen = specimen();
    let rename = reduce(
        &s,
        &Command::Rename {
            title: "  e\u{301}🦀  ".into(),
        },
        &specimen,
    )
    .unwrap();
    assert_eq!(rename.changed_dependencies, [DependencyKind::Export]);
    let renamed = rename.state.unwrap();
    assert_eq!(renamed.title, "  e\u{301}🦀  ");
    assert_eq!(renamed.mapping, s.mapping);
    let base = palette_colors(&s.palette);
    let command = Command::SeedPalette {
        base,
        seed: "explicit".into(),
        amplitude: 0,
    };
    let seeded = reduce(&s, &command, &specimen).unwrap();
    assert_eq!(seeded.changed_dependencies, [DependencyKind::Export]);
    let seeded = seeded.state.unwrap();
    assert_eq!(palette_colors(&seeded.palette), base);
    assert_eq!(seeded.mapping, s.mapping);
    assert!(
        reduce(&seeded, &command, &specimen)
            .unwrap()
            .state
            .is_none()
    );
    let respelled = reduce(
        &seeded,
        &Command::SeedPalette {
            base,
            seed: "different".into(),
            amplitude: 0,
        },
        &specimen,
    )
    .unwrap();
    assert_eq!(respelled.changed_dependencies, [DependencyKind::Export]);
    let literal = reduce(&seeded, &Command::Palette { colors: base }, &specimen).unwrap();
    assert_eq!(literal.changed_dependencies, [DependencyKind::Export]);
    let preset = reduce(
        &seeded,
        &Command::UsePalette {
            id: "synthetic".into(),
        },
        &specimen,
    )
    .unwrap()
    .state
    .unwrap();
    assert_eq!(preset.palette, s.palette);
    let colors = [[255, 0, 255]; 4];
    let changed = reduce(&s, &Command::Palette { colors }, &specimen).unwrap();
    assert_eq!(
        changed.changed_dependencies,
        [DependencyKind::Artwork, DependencyKind::Export]
    );
    assert_eq!(changed.state.unwrap().mapping, s.mapping);
}
#[test]
fn title_seed_id_and_revision_boundaries_fail_without_mutation() {
    let specimen = specimen();
    let s = state();
    for title in [
        "x".repeat(65),
        "🦀".repeat(65),
        "control\n".into(),
        "\u{fffe}".into(),
        "\u{ffff}".into(),
    ] {
        assert!(reduce(&s, &Command::Rename { title }, &specimen).is_err());
    }
    for title in [
        "".to_owned(),
        "🦀".repeat(64),
        "é".repeat(64),
        "\u{fffd}\u{10000}\u{10ffff}".into(),
    ] {
        let next = reduce(
            &s,
            &Command::Rename {
                title: title.clone(),
            },
            &specimen,
        )
        .unwrap()
        .state
        .unwrap();
        assert_eq!(next.title, title);
    }
    for seed in ["", " ", "\u{2003}", "x\n"] {
        assert!(validate_seed(seed).is_err());
    }
    assert!(validate_seed(&"🦀".repeat(64)).is_ok());
    assert!(validate_seed(&"🦀".repeat(65)).is_err());
    assert!(
        validate_seed("\u{fffe}\u{ffff}").is_ok(),
        "seed scalars are not XML title content"
    );
    for id in ["", "9part", "Upper", "x_y", "a/../b", "α", "a\n"] {
        assert!(!valid_safe_id(id));
    }
    for command in [
        Command::Mapping {
            mapping: [0, 0, 2, 3],
        },
        Command::Mapping {
            mapping: [0, 1, 2, 4],
        },
        Command::Exchange { role: 4, part: 0 },
        Command::Exchange { role: 0, part: 4 },
        Command::UsePalette {
            id: "absent".into(),
        },
        Command::Capture {
            id: "x".into(),
            context: Context::Artwork,
        },
        Command::Select { id: "x".into() },
    ] {
        assert!(reduce(&s, &command, &specimen).is_err());
    }
    let exhausted = State {
        revision: MAX_REVISION,
        ..s.clone()
    };
    assert!(
        reduce(
            &exhausted,
            &Command::Rename {
                title: "changed".into()
            },
            &specimen
        )
        .is_err()
    );
    assert!(
        reduce(&exhausted, &Command::Noop {}, &specimen)
            .unwrap()
            .state
            .is_none()
    );
    let penultimate = State {
        revision: MAX_REVISION - 1,
        ..s.clone()
    };
    assert_eq!(
        reduce(
            &penultimate,
            &Command::Rename {
                title: "changed".into()
            },
            &specimen
        )
        .unwrap()
        .state
        .unwrap()
        .revision,
        MAX_REVISION
    );
    assert_eq!(s.revision, 0);
}
#[test]
fn lexical_numeric_and_unique_key_admission_is_stricter_than_metadata() {
    let limits = Limits::bounded();
    for command in [
        r#"{"kind":"exchange","role":-0,"part":0}"#,
        r#"{"kind":"exchange","role":1.0,"part":0}"#,
        r#"{"kind":"exchange","role":1e0,"part":0}"#,
        r#"{"kind":"exchange","role":256,"part":0}"#,
        r#"{"kind":"exchange","role":-1,"part":0}"#,
        r#"{"kind":"exchange","role":0,"part":0,"part":1}"#,
        r#"{"kind":"noop","extra":true}"#,
        r#"{"kind":"reset_mapping","extra":true}"#,
        r#"{"kind":"rename","title":"\ud800"}"#,
        r#"{"kind":"rename","title":"\u0000"}"#,
        r#"{"kind":"exchange","role":NaN,"part":0}"#,
        r#"{"kind":"exchange","role":18446744073709551616,"part":0}"#,
    ] {
        assert!(
            decode::<Command>(command.as_bytes(), &limits).is_err(),
            "{command}"
        );
    }
    assert!(decode::<Command>(b"\xef\xbb\xbf{\"kind\":\"noop\"}", &limits).is_err());
    assert!(decode::<Command>(b"{\"kind\":\"rename\",\"title\":\"\xff\"}", &limits).is_err());
    let original = b" { \"kind\" : \"noop\" } \n";
    assert!(matches!(
        decode::<Command>(original, &limits).unwrap(),
        Command::Noop {}
    ));
    let s = state();
    let canonical = serde_json::to_string(&s).unwrap();
    assert!(
        canonical
            .starts_with("{\"format\":\"regen.four-part-state/1\",\"revision\":0,\"specimen\":")
    );
    assert!(!canonical.ends_with('\n'));
    assert_eq!(color_hex(&[0, 15, 255]), "#000FFF");
}
/// Independent oracle: exact digest framing + exhaustive signed-distance comparison,
/// rather than the implementation's division quantizer. No floating point or private code.
fn seed_oracle(base: Colors, seed: &str, amplitude: u8) -> Colors {
    let mut input = b"regen.four-part.palette/1\0".to_vec();
    input.extend_from_slice(&(seed.len() as u32).to_be_bytes());
    input.extend_from_slice(seed.as_bytes());
    for role in base {
        input.extend_from_slice(&role);
    }
    input.push(amplitude);
    let hex = sha256(&input);
    let mut result = base;
    for i in 0..12 {
        let r = i64::from(u16::from_str_radix(&hex[4 * i..4 * i + 4], 16).unwrap());
        let n = (2 * r - 65535) * i64::from(amplitude);
        let q = (-255i64..=255)
            .min_by_key(|q| ((q * 65535 - n).abs(), -q.abs()))
            .unwrap();
        result[i / 3][i % 3] = (i64::from(base[i / 3][i % 3]) + q).clamp(0, 255) as u8;
    }
    result
}
#[test]
fn numeric_seed_unicode_saturation_and_quantizer_corpus() {
    for amplitude in [0u8, 1, 127, 255] {
        for r in 0..=u16::MAX {
            let n = (2 * i64::from(r) - 65535) * i64::from(amplitude);
            let q = quantize_channel(r, amplitude);
            assert!((q * 65535 - n).abs() <= 32767);
            assert_eq!(q, -quantize_channel(u16::MAX - r, amplitude));
            assert!(q.abs() <= i64::from(amplitude));
        }
        for base in [
            [[0; 3]; 4],
            [[255; 3]; 4],
            [[0, 127, 255], [255, 128, 0], [1, 254, 128], [100, 200, 50]],
        ] {
            for seed in ["A", "seed", "é", "e\u{301}", "种子", "🦀", "  exact  "] {
                let recipe = PaletteRecipe::Seeded {
                    base,
                    seed: seed.into(),
                    amplitude,
                };
                assert_eq!(palette_colors(&recipe), seed_oracle(base, seed, amplitude));
                if amplitude == 0 {
                    assert_eq!(palette_colors(&recipe), base);
                }
            }
        }
    }
    assert_eq!(quantize_channel(0, 255), -255);
    assert_eq!(quantize_channel(65535, 255), 255);
    assert_eq!(quantize_channel(32767, 255), 0);
    assert_eq!(quantize_channel(32768, 255), 0);
    let a = PaletteRecipe::Seeded {
        base: [[128; 3]; 4],
        seed: "é".into(),
        amplitude: 255,
    };
    let b = PaletteRecipe::Seeded {
        base: [[128; 3]; 4],
        seed: "e\u{301}".into(),
        amplitude: 255,
    };
    assert_ne!(palette_colors(&a), palette_colors(&b));
}
#[test]
fn specimen_recipe_and_initial_palette_are_explicit() {
    let specimen = specimen();
    let s = state();
    let recipe = recipe(&s.specimen);
    s.validate(&specimen, &recipe).unwrap();
    assert_eq!(
        s.palette,
        PaletteRecipe::Literal {
            colors: specimen.palettes[0].colors
        }
    );
    let mut bad = specimen.clone();
    bad.parts[1].id = bad.parts[0].id.clone();
    assert!(bad.validate().is_err());
    let mut bad = specimen.clone();
    bad.roles[1].id = bad.roles[0].id.clone();
    assert!(bad.validate().is_err());
    let mut bad = specimen.clone();
    bad.default_palette = "unknown".into();
    assert!(bad.validate().is_err());
    let mut bad = specimen.clone();
    bad.default_mapping = [0, 0, 2, 3];
    assert!(bad.validate().is_err());
    let mut bad = recipe.clone();
    bad.views[1] = bad.views[0].clone();
    assert!(bad.validate().is_err());
    let mut bad = recipe.clone();
    bad.views[1].instance_id = bad.views[0].instance_id.clone();
    assert!(bad.validate().is_err());
    let mut bad = recipe.clone();
    bad.svg_namespace = "x\" onload=\"x".into();
    assert!(bad.validate().is_err());
    let mut bad = recipe.clone();
    bad.material.signal_opacity = 1001;
    assert!(bad.validate().is_err());
    let mut bad = recipe.clone();
    bad.material.signal = "url(https://invalid)".into();
    assert!(bad.validate().is_err());
    let mut bad = s.clone();
    bad.specimen = binding("different-source", b"different");
    assert!(bad.validate(&specimen, &recipe).is_err());
}

fn identity() -> wire::Identity {
    wire::Identity {
        model: binding("regen.four-part", MODEL),
        state_schema: binding("urn:regen:four-part:state:1", STATE_SCHEMA),
        command_schema: binding("urn:regen:four-part:command:1", COMMAND_SCHEMA),
        projection_schema: binding("urn:regen:four-part:projection:1", PROJECTION_SCHEMA),
        snapshot_schema: binding("urn:regen:four-part:snapshots:1", SNAPSHOT_SCHEMA),
        source: Some(wire::BytesIdentity::capture(
            b"synthetic source observation, not qualification",
        )),
        toolchain: Some(binding("synthetic-toolchain", b"fixture")),
        native_provider: Some(binding("synthetic-native", b"fixture")),
        wasm_module: None,
        abi: "regen.model.linear-memory/1".into(),
        numeric_policy: binding("regen.four-part.integer-palette-policy", NUMERIC),
        dependency_inventory: Some(wire::BytesIdentity::capture(b"synthetic dependencies")),
    }
}
#[test]
fn exact_snapshot_dependency_domains_and_view_tokens() {
    let s = state();
    let id = identity();
    let limits = Limits::bounded();
    supported(&id).unwrap();
    let art = dependency_digest(&s, &id, Context::Artwork, &limits).unwrap();
    let export = dependency_digest(&s, &id, Context::Export, &limits).unwrap();
    let renamed = State {
        revision: 1,
        title: "other".into(),
        ..s.clone()
    };
    assert_eq!(
        dependency_digest(&renamed, &id, Context::Artwork, &limits).unwrap(),
        art
    );
    assert_ne!(
        dependency_digest(&renamed, &id, Context::Export, &limits).unwrap(),
        export
    );
    let seeded = State {
        revision: 1,
        palette: PaletteRecipe::Seeded {
            base: palette_colors(&s.palette),
            seed: "explicit".into(),
            amplitude: 0,
        },
        ..s.clone()
    };
    assert_eq!(
        dependency_digest(&seeded, &id, Context::Artwork, &limits).unwrap(),
        art
    );
    assert_ne!(
        dependency_digest(&seeded, &id, Context::Export, &limits).unwrap(),
        export
    );
    let changed = State {
        revision: 1,
        mapping: [1, 0, 2, 3],
        ..s.clone()
    };
    assert_ne!(
        dependency_digest(&changed, &id, Context::Artwork, &limits).unwrap(),
        art
    );
    let later_same_values = State {
        revision: 2,
        ..s.clone()
    };
    assert_eq!(
        dependency_digest(&later_same_values, &id, Context::Artwork, &limits).unwrap(),
        art
    );
    assert_ne!(
        dependency_digest(&later_same_values, &id, Context::Export, &limits).unwrap(),
        export
    );
    let mut other = id.clone();
    other.native_provider = Some(binding("another-provider", b"another"));
    assert_ne!(
        dependency_digest(&s, &other, Context::Artwork, &limits).unwrap(),
        art
    );
    for view in VIEWS {
        assert_eq!(
            serde_json::to_string(&view).unwrap(),
            format!("\"{}\"", view.as_str())
        );
        assert_eq!(
            decode::<View>(format!("\"{}\"", view.as_str()).as_bytes(), &limits).unwrap(),
            view
        );
    }
    assert!(decode::<View>(b"\"role0\"", &limits).is_err());
}

#[path = "support/four_part.rs"]
mod supplied;
mod operations {
    use super::*;
    use regen_state::{
        bundle,
        contracts::ModelCallOperation as Op,
        example::{ResultRecord, Selection},
    };
    fn run(f: &supplied::Fixture, op: Op, command: Option<&[u8]>, prior: Option<&[u8]>) -> Vec<u8> {
        bundle::evaluate(&f.input(op, command, prior).unwrap(), &f.identity).unwrap()
    }
    fn record(out: &[u8]) -> ResultRecord {
        wire::decode(bundle::decode(out).unwrap().metadata).unwrap()
    }
    fn emitted(out: &[u8], role: &str) -> Option<Vec<u8>> {
        let frame = bundle::decode(out).unwrap();
        let result: ResultRecord = wire::decode(frame.metadata).unwrap();
        let d = match role {
            "state" => result.state,
            "projection" => result.projection,
            "snapshot" => result.snapshot,
            _ => None,
        };
        d.and_then(|d| {
            frame
                .artifacts
                .iter()
                .find(|(id, _)| *id == d.artifact.id())
                .map(|(_, b)| b.to_vec())
        })
    }
    fn capture_both(f: &supplied::Fixture) -> Vec<u8> {
        let first = run(
            f,
            Op::Snapshot,
            Some(br#"{"kind":"capture","id":"artwork","context":"artwork"}"#),
            None,
        );
        let art = emitted(&first, "snapshot").unwrap();
        let second = run(
            f,
            Op::Snapshot,
            Some(br#"{"kind":"capture","id":"export","context":"export"}"#),
            Some(&art),
        );
        let both = emitted(&second, "snapshot").unwrap();
        let selected = run(
            f,
            Op::Snapshot,
            Some(br#"{"kind":"select","id":"artwork"}"#),
            Some(&both),
        );
        emitted(&selected, "snapshot").unwrap()
    }
    fn raw_state_input(
        f: &supplied::Fixture,
        op: Op,
        state: &[u8],
        command: Option<&[u8]>,
        prior: Option<&[u8]>,
    ) -> Vec<u8> {
        let original = f.input(op, command, prior).unwrap();
        let frame = bundle::decode(&original).unwrap();
        let mut call: wire::Call = wire::decode(frame.metadata).unwrap();
        call.state.artifact = ArtifactStorage::capture(
            call.state.artifact.id(),
            "model-input",
            "application/json",
            call.model.state_schema.clone(),
            state,
        )
        .unwrap();
        let artifacts: Vec<_> = frame
            .artifacts
            .iter()
            .map(|(id, bytes)| {
                (
                    *id,
                    if *id == call.state.artifact.id() {
                        state
                    } else {
                        *bytes
                    },
                )
            })
            .collect();
        bundle::encode(&serde_json::to_vec(&call).unwrap(), &artifacts).unwrap()
    }
    #[test]
    fn actual_five_operations_rederive_old_basis_and_invalidate_exactly() {
        let f = supplied::fixture();
        let validation = run(&f, Op::Validate, None, None);
        assert!(!record(&validation).semantic_changed);
        let projected = run(&f, Op::Project, None, None);
        let projection: Projection = decode(
            &emitted(&projected, "projection").unwrap(),
            &Limits::bounded(),
        )
        .unwrap();
        assert_eq!(projection.export.mapping, f.state.mapping);
        assert_eq!(projection.export.palette_recipe, f.state.palette);
        let prior = capture_both(&f);
        let snapshots: Snapshots = decode(&prior, &Limits::bounded()).unwrap();
        assert_eq!(snapshots.revision, 3);
        assert_eq!(snapshots.snapshots[0].selection, Selection::Selected);
        assert_eq!(
            snapshots.snapshots[0].basis.state,
            snapshots.snapshots[1].basis.state
        );
        let mut cases = vec![
            (
                Command::Rename {
                    title: "different title".into(),
                },
                vec!["export"],
            ),
            (
                Command::Exchange {
                    role: f.state.mapping[0],
                    part: 1,
                },
                vec!["artwork", "export"],
            ),
            (
                Command::Palette {
                    colors: palette_colors(&f.state.palette).map(|r| r.map(|v| 255 - v)),
                },
                vec!["artwork", "export"],
            ),
            (
                Command::SeedPalette {
                    base: palette_colors(&f.state.palette),
                    seed: "explicit".into(),
                    amplitude: 0,
                },
                vec!["export"],
            ),
        ];
        for (command, expected_ids) in cases.drain(..) {
            let bytes = serde_json::to_vec(&command).unwrap();
            let classified = run(&f, Op::ClassifyChange, Some(&bytes), Some(&prior));
            let result = record(&classified);
            assert!(result.semantic_changed);
            assert_eq!(result.invalidated_snapshots, expected_ids);
            assert_eq!(
                result.state.unwrap().artifact.digest(),
                sha256(&serde_json::to_vec(&f.state).unwrap())
            );
            assert_eq!(result.snapshot.unwrap().artifact.digest(), sha256(&prior));
            assert!(bundle::decode(&classified).unwrap().artifacts.is_empty());
            let reduced = run(&f, Op::Reduce, Some(&bytes), Some(&prior));
            assert_eq!(record(&reduced).invalidated_snapshots, expected_ids);
            let next: State =
                decode(&emitted(&reduced, "state").unwrap(), &Limits::bounded()).unwrap();
            let next_snapshots = emitted(&reduced, "snapshot").unwrap();
            let retained: Snapshots = decode(&next_snapshots, &Limits::bounded()).unwrap();
            assert_eq!(next.revision, 1);
            assert_eq!(retained.revision, 4);
            assert_eq!(retained.snapshots.len(), 2 - expected_ids.len());
            if retained.snapshots.len() == 1 {
                assert_eq!(retained.snapshots[0].id, "artwork");
                assert_eq!(retained.snapshots[0].authored_revision, 0);
                assert_eq!(retained.snapshots[0].selection, Selection::Selected);
            }
            let mut reopened = supplied::fixture();
            reopened.state = next;
            run(&reopened, Op::Validate, None, Some(&next_snapshots));
            // Old export cannot be relabeled with the new revision or resurrected after undo.
            assert!(
                bundle::evaluate(
                    &reopened.input(Op::Validate, None, Some(&prior)).unwrap(),
                    &reopened.identity
                )
                .is_err()
            );
        }
    }
    #[test]
    fn noop_rejected_commands_and_reselection_preserve_exact_noncanonical_bytes() {
        let f = supplied::fixture();
        let snapshots: Snapshots = decode(&capture_both(&f), &Limits::bounded()).unwrap();
        let prior = serde_json::to_vec_pretty(&snapshots).unwrap();
        let state = serde_json::to_vec_pretty(&f.state).unwrap();
        for (op, command, disposition) in [
            (Op::Reduce, br#"{"kind":"noop"}"#.as_slice(), "completed"),
            (
                Op::Reduce,
                br#"{"kind":"mapping","mapping":[0,0,2,3]}"#,
                "invalid_input",
            ),
            (
                Op::Reduce,
                br#"{"kind":"rename","title":"x","title":"y"}"#,
                "invalid_input",
            ),
            (
                Op::Snapshot,
                br#"{"kind":"select","id":"artwork"}"#,
                "completed",
            ),
            (
                Op::Snapshot,
                br#"{"kind":"select","id":"missing"}"#,
                "invalid_input",
            ),
            (
                Op::Snapshot,
                br#"{"kind":"capture","id":"artwork","context":"artwork"}"#,
                "invalid_input",
            ),
            (Op::Validate, br#"{"kind":"noop"}"#, "invalid_input"),
            (Op::Project, br#"{"kind":"noop"}"#, "invalid_input"),
            (
                Op::Snapshot,
                br#"{"kind":"rename","title":"x"}"#,
                "invalid_input",
            ),
            (
                Op::Reduce,
                br#"{"kind":"capture","id":"x","context":"artwork"}"#,
                "invalid_input",
            ),
        ] {
            let input = raw_state_input(&f, op, &state, Some(command), Some(&prior));
            let out = bundle::evaluate(&input, &f.identity).unwrap();
            let result = record(&out);
            assert_eq!(result.disposition, disposition);
            assert!(!result.semantic_changed);
            assert!(result.invalidated_snapshots.is_empty());
            assert_eq!(result.state.unwrap().artifact.digest(), sha256(&state));
            assert_eq!(result.snapshot.unwrap().artifact.digest(), sha256(&prior));
            assert!(bundle::decode(&out).unwrap().artifacts.is_empty());
        }
        for op in [Op::Reduce, Op::ClassifyChange, Op::Snapshot] {
            let result = record(&run(&f, op, None, Some(&prior)));
            assert_eq!(result.disposition, "invalid_input");
            assert!(!result.semantic_changed);
        }
    }
    #[test]
    fn forged_payload_basis_ids_identity_selection_and_counters_reject() {
        let f = supplied::fixture();
        let original: Snapshots = decode(&capture_both(&f), &Limits::bounded()).unwrap();
        for mode in 0..10 {
            let mut forged = original.clone();
            match mode {
                0 => forged.snapshots[0].dependency_digest = "0".repeat(64),
                1 => forged.snapshots[0].basis.state_bytes.push(' '),
                2 => forged.snapshots[1].id = forged.snapshots[0].id.clone(),
                3 => {
                    for s in &mut forged.snapshots {
                        s.selection = Selection::Selected;
                    }
                }
                4 => {
                    if let SnapshotPayload::Artwork { svgs } = &mut forged.snapshots[0].payload {
                        svgs[0].text.push_str("<script/>");
                    }
                }
                5 => forged.model.native_provider = Some(binding("different-native", b"different")),
                6 => forged.snapshots[0].authored_revision = 1,
                7 => forged.snapshots[0].basis.state.mapping.swap(0, 1),
                8 => forged.snapshots[0].basis.context = Context::Export,
                _ => {
                    forged.snapshots[0].basis.state_document.schema =
                        binding("different-schema", b"different")
                }
            }
            let bytes = serde_json::to_vec(&forged).unwrap();
            assert!(
                bundle::evaluate(
                    &f.input(Op::Validate, None, Some(&bytes)).unwrap(),
                    &f.identity
                )
                .is_err(),
                "mode {mode}"
            );
        }
        let mut exhausted = original.clone();
        exhausted.revision = MAX_REVISION;
        let bytes = serde_json::to_vec(&exhausted).unwrap();
        let same = run(
            &f,
            Op::Snapshot,
            Some(br#"{"kind":"select","id":"artwork"}"#),
            Some(&bytes),
        );
        assert_eq!(
            record(&same).snapshot.unwrap().artifact.digest(),
            sha256(&bytes)
        );
        let overflow = run(
            &f,
            Op::Snapshot,
            Some(br#"{"kind":"select","id":"export"}"#),
            Some(&bytes),
        );
        assert_eq!(record(&overflow).disposition, "invalid_input");
        let rename = run(
            &f,
            Op::Reduce,
            Some(br#"{"kind":"rename","title":"overflow"}"#),
            Some(&bytes),
        );
        assert_eq!(record(&rename).disposition, "invalid_input");
        assert!(!record(&rename).semantic_changed);
        let mut full = original;
        full.snapshots.truncate(1);
        full.snapshots[0].selection = Selection::Preview;
        for i in 1..32 {
            let mut s = full.snapshots[0].clone();
            s.id = format!("copy-{i}");
            full.snapshots.push(s);
        }
        let bytes = serde_json::to_vec(&full).unwrap();
        let input = f
            .input(
                Op::Snapshot,
                Some(br#"{"kind":"capture","id":"thirty-third","context":"artwork"}"#),
                Some(&bytes),
            )
            .unwrap();
        assert_eq!(
            bundle::evaluate(&input, &f.identity)
                .unwrap_err()
                .disposition,
            regen_state::contracts::Disposition::LimitExceeded
        );
    }
    #[test]
    fn malformed_state_missing_and_forged_resources_fail_admission() {
        let f = supplied::fixture();
        let canonical = serde_json::to_string(&f.state).unwrap();
        for token in [
            "-0",
            "0.0",
            "0e0",
            "-1",
            "9007199254740992",
            "18446744073709551616",
        ] {
            let bytes = canonical.replacen("\"revision\":0", &format!("\"revision\":{token}"), 1);
            let input = raw_state_input(&f, Op::Validate, bytes.as_bytes(), None, None);
            assert!(bundle::evaluate(&input, &f.identity).is_err(), "{token}");
        }
        let mut missing = supplied::fixture();
        missing.state.recipe = binding("absent-recipe", b"missing");
        assert!(
            bundle::evaluate(
                &missing.input(Op::Validate, None, None).unwrap(),
                &missing.identity
            )
            .is_err()
        );
        let mut forged = supplied::fixture();
        let id = forged.state.specimen.id().to_owned();
        let source = forged
            .resources
            .resources
            .iter_mut()
            .find(|r| r.artifact.id() == id)
            .unwrap();
        let old = source.artifact.clone();
        let bytes = forged
            .artifacts
            .iter()
            .find(|(a, _)| a.id() == id)
            .unwrap()
            .1
            .clone();
        source.artifact = ArtifactStorage::capture(
            &id,
            old.role(),
            old.media_type(),
            binding("forged-specimen-schema", b"unrelated"),
            &bytes,
        )
        .unwrap();
        let a = forged
            .artifacts
            .iter_mut()
            .find(|(a, _)| a.id() == id)
            .unwrap();
        a.0 = source.artifact.clone();
        forged.finish();
        assert!(
            bundle::evaluate(
                &forged.input(Op::Validate, None, None).unwrap(),
                &forged.identity
            )
            .is_err()
        );
        let mut changed = supplied::fixture();
        let source_id = changed
            .resources
            .resources
            .iter()
            .find(|r| r.logical_id == "synthetic-geometry")
            .unwrap()
            .artifact
            .id()
            .to_owned();
        changed
            .artifacts
            .iter_mut()
            .find(|(a, _)| a.id() == source_id)
            .unwrap()
            .1
            .push(b' ');
        assert!(
            bundle::evaluate(
                &changed.input(Op::Validate, None, None).unwrap(),
                &changed.identity
            )
            .is_err()
        );
    }
}
