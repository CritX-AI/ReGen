// SPDX-License-Identifier: Apache-2.0
//! Generates real ABI replay inputs from an explicitly supplied native initial bundle.
//! Running this executable observes native results; merely shipping it establishes no pass.
mod corpus {
    use regen_core::{ArtifactStorage, BindingStorage, Error, Result};
    use regen_state::{
        bundle,
        capacity::CapacityProfile,
        contracts::ModelCallOperation as Op,
        example::{MAX_REVISION, ResultRecord},
        four_part::*,
        wire,
    };
    use serde::Serialize;
    use std::{collections::BTreeMap, fs, path::Path};
    const PROFILE: CapacityProfile = CapacityProfile::LargeV1;
    #[derive(Serialize)]
    struct Case {
        name: String,
        operation: i32,
        status: i32,
        input: String,
        expected: Option<String>,
    }
    struct Corpus {
        call: wire::Call,
        resources: BTreeMap<String, Vec<u8>>,
        cases: Vec<Case>,
    }
    fn document(id: &str, schema: &BindingStorage, bytes: &[u8]) -> Result<wire::Document> {
        Ok(wire::Document {
            artifact: ArtifactStorage::capture(
                id,
                "model-input",
                "application/json",
                schema.clone(),
                bytes,
            )?,
            schema: schema.clone(),
        })
    }
    impl Corpus {
        fn input(
            &self,
            op: Op,
            state: &[u8],
            command: Option<&[u8]>,
            prior: Option<&[u8]>,
        ) -> Result<Vec<u8>> {
            let mut call = self.call.clone();
            call.operation = op;
            call.state = document("corpus-state", &call.model.state_schema, state)?;
            call.command = command
                .map(|b| document("corpus-command", &call.model.command_schema, b))
                .transpose()?;
            call.prior_snapshot = prior
                .map(|b| document("corpus-snapshots", &call.model.snapshot_schema, b))
                .transpose()?;
            let mut artifacts: Vec<(&str, &[u8])> = self
                .resources
                .iter()
                .map(|(id, b)| (id.as_str(), b.as_slice()))
                .collect();
            artifacts.push((call.state.artifact.id(), state));
            if let (Some(d), Some(b)) = (&call.command, command) {
                artifacts.push((d.artifact.id(), b));
            }
            if let (Some(d), Some(b)) = (&call.prior_snapshot, prior) {
                artifacts.push((d.artifact.id(), b));
            }
            bundle::encode_with_profile(
                &serde_json::to_vec(&call).map_err(wire::json_error)?,
                &artifacts,
                PROFILE,
            )
        }
        #[expect(
            clippy::too_many_arguments,
            reason = "J-TEST: fixture writer; each argument is one recorded expectation"
        )]
        fn save(
            &mut self,
            dir: &Path,
            name: &str,
            input: Vec<u8>,
            expected_status: i32,
            disposition: Option<&str>,
            changed: bool,
            invalidated: &[&str],
        ) -> Result<Vec<u8>> {
            let frame = bundle::decode_with_profile(&input, PROFILE)?;
            let call: wire::Call = wire::decode(frame.metadata)?;
            let operation = match call.operation {
                Op::Validate => 1,
                Op::Reduce => 2,
                Op::Project => 3,
                Op::Snapshot => 4,
                Op::ClassifyChange => 5,
            };
            let evaluated = bundle::evaluate_with_profile(&input, &self.call.model, PROFILE);
            let (status, output) = match evaluated {
                Ok(output) => (0, output),
                Err(e) => (bundle::status(&e) as i32, Vec::new()),
            };
            assert_eq!(status, expected_status, "{name}: ABI status");
            if let Some(disposition) = disposition {
                let result: ResultRecord =
                    wire::decode(bundle::decode_with_profile(&output, PROFILE)?.metadata)?;
                assert_eq!(result.disposition, disposition, "{name}");
                assert_eq!(result.semantic_changed, changed, "{name}");
                assert_eq!(result.invalidated_snapshots, invalidated, "{name}");
                if !changed || call.operation == Op::ClassifyChange {
                    let state = result.state.as_ref().expect("retained state");
                    assert!(state.artifact.with_view(|a| call.state.artifact.matches(a)));
                    assert_eq!(state.schema, call.state.schema);
                    if (call.operation != Op::Snapshot || disposition != "completed")
                        && let (Some(a), Some(b)) = (&result.snapshot, &call.prior_snapshot)
                    {
                        assert!(a.artifact.with_view(|a| b.artifact.matches(a)));
                    }
                }
            }
            let input_name = format!("{name}.in");
            fs::write(dir.join(&input_name), &input).map_err(io)?;
            let expected = if status == 0 {
                let file = format!("{name}.expected");
                fs::write(dir.join(&file), &output).map_err(io)?;
                Some(file)
            } else {
                None
            };
            self.cases.push(Case {
                name: name.into(),
                operation,
                status,
                input: input_name,
                expected,
            });
            Ok(output)
        }
        fn edit(
            &mut self,
            dir: &Path,
            name: &str,
            state: &State,
            command: &Command,
            expected: Option<&State>,
        ) -> Result<Vec<u8>> {
            let input = self.input(
                Op::Reduce,
                &serde_json::to_vec_pretty(state).map_err(wire::json_error)?,
                Some(&serde_json::to_vec(command).map_err(wire::json_error)?),
                None,
            )?;
            let out = self.save(
                dir,
                name,
                input,
                0,
                Some("completed"),
                expected.is_some(),
                &[],
            )?;
            if let Some(expected) = expected {
                let next: State = decode(
                    &emitted(&out, "state")?.expect("changed state"),
                    &self.call.limits,
                )?;
                assert_eq!(&next, expected, "{name}");
            } else {
                assert!(
                    bundle::decode_with_profile(&out, PROFILE)?
                        .artifacts
                        .is_empty(),
                    "{name}: no domain outputs"
                );
            }
            Ok(out)
        }
    }
    fn io(e: std::io::Error) -> Error {
        Error::invalid("fixture_io", e.to_string())
    }
    fn emitted(bytes: &[u8], role: &str) -> Result<Option<Vec<u8>>> {
        let frame = bundle::decode_with_profile(bytes, PROFILE)?;
        let result: ResultRecord = wire::decode(frame.metadata)?;
        let doc = match role {
            "state" => result.state,
            "projection" => result.projection,
            "snapshot" => result.snapshot,
            _ => None,
        };
        Ok(doc.and_then(|d| {
            frame
                .artifacts
                .iter()
                .find(|(id, _)| *id == d.artifact.id())
                .map(|(_, b)| b.to_vec())
        }))
    }
    fn permutations() -> Vec<[u8; 4]> {
        let mut out = Vec::new();
        for a in 0..4 {
            for b in 0..4 {
                for c in 0..4 {
                    for d in 0..4 {
                        let m = [a, b, c, d];
                        if valid_mapping(&m) {
                            out.push(m);
                        }
                    }
                }
            }
        }
        out
    }
    fn seeded_oracle(base: Colors, seed: &str, amplitude: u8) -> Colors {
        let mut bytes = b"regen.four-part.palette/1\0".to_vec();
        bytes.extend_from_slice(&(seed.len() as u32).to_be_bytes());
        bytes.extend_from_slice(seed.as_bytes());
        for rgb in base {
            bytes.extend_from_slice(&rgb);
        }
        bytes.push(amplitude);
        let digest = regen_core::sha256(&bytes);
        let mut out = base;
        for i in 0..12 {
            let r =
                i64::from(u16::from_str_radix(&digest[4 * i..4 * i + 4], 16).expect("hex digest"));
            let n = (2 * r - 65535) * i64::from(amplitude);
            let delta = (-255i64..=255)
                .min_by_key(|q| ((q * 65535 - n).abs(), -q.abs()))
                .expect("nonempty lattice");
            out[i / 3][i % 3] = (i64::from(base[i / 3][i % 3]) + delta).clamp(0, 255) as u8;
        }
        out
    }
    pub fn run(identity_path: &Path, initial_path: &Path, dir: &Path) -> Result<()> {
        let identity: wire::Identity = wire::decode(&fs::read(identity_path).map_err(io)?)?;
        supported(&identity)?;
        let initial = fs::read(initial_path).map_err(io)?;
        let frame = bundle::decode_with_profile(&initial, PROFILE)?;
        let call: wire::Call = wire::decode(frame.metadata)?;
        if call.model != identity {
            return Err(wire::mismatch());
        }
        let state_bytes = frame
            .artifacts
            .iter()
            .find(|(id, _)| *id == call.state.artifact.id())
            .ok_or_else(|| Error::invalid("fixture_state", "Initial state absent"))?
            .1;
        let initial_state: State = decode(state_bytes, &call.limits)?;
        let resources = call
            .resources
            .resources
            .iter()
            .map(|r| {
                let bytes = frame
                    .artifacts
                    .iter()
                    .find(|(id, _)| *id == r.artifact.id())
                    .ok_or_else(|| Error::invalid("fixture_resource", "Missing supplied resource"))?
                    .1;
                Ok((r.artifact.id().to_owned(), bytes.to_vec()))
            })
            .collect::<Result<BTreeMap<_, _>>>()?;
        let mut c = Corpus {
            call,
            resources,
            cases: Vec::new(),
        };
        fs::create_dir(dir).map_err(io)?;
        let original = State {
            revision: 0,
            ..initial_state
        };
        let initial_bytes = serde_json::to_vec_pretty(&original).map_err(wire::json_error)?;
        let input = c.input(Op::Validate, &initial_bytes, None, None)?;
        c.save(dir, "validate", input, 0, Some("completed"), false, &[])?;
        let mut changed_count = 0;
        let mut noop_count = 0;
        for (index, mapping) in permutations().into_iter().enumerate() {
            let state = State {
                mapping,
                ..original.clone()
            };
            c.edit(
                dir,
                &format!("mapping-{index}-noop"),
                &state,
                &Command::Mapping { mapping },
                None,
            )?;
            let mapped = State {
                revision: 1,
                mapping,
                ..original.clone()
            };
            c.edit(
                dir,
                &format!("mapping-{index}-replace"),
                &original,
                &Command::Mapping { mapping },
                (mapping != original.mapping).then_some(&mapped),
            )?;
            let input = c.input(
                Op::Project,
                &serde_json::to_vec(&state).map_err(wire::json_error)?,
                None,
                None,
            )?;
            let out = c.save(
                dir,
                &format!("placement-{index}-seven-views"),
                input,
                0,
                Some("completed"),
                false,
                &[],
            )?;
            let projection: Projection = decode(
                &emitted(&out, "projection")?.expect("projection"),
                &c.call.limits,
            )?;
            assert_eq!(projection.export.mapping, mapping);
            assert_eq!(projection.svgs.len(), 7);
            assert_eq!(projection.export.authored_revision, 0);
            for role in 0..4 {
                for part in 0..4 {
                    let holder = mapping.iter().position(|r| *r == role).expect("bijection");
                    let mut expected = mapping;
                    expected.swap(holder, usize::from(part));
                    let next = State {
                        revision: 1,
                        mapping: expected,
                        ..state.clone()
                    };
                    let changed = holder != usize::from(part);
                    c.edit(
                        dir,
                        &format!("exchange-{index}-{role}-{part}"),
                        &state,
                        &Command::Exchange { role, part },
                        changed.then_some(&next),
                    )?;
                    if changed {
                        changed_count += 1;
                        let inverse = State {
                            revision: 2,
                            ..state.clone()
                        };
                        c.edit(
                            dir,
                            &format!("inverse-{index}-{role}-{part}"),
                            &next,
                            &Command::Exchange {
                                role,
                                part: holder as u8,
                            },
                            Some(&inverse),
                        )?;
                    } else {
                        noop_count += 1;
                    }
                    c.edit(
                        dir,
                        &format!("repeat-{index}-{role}-{part}"),
                        if changed { &next } else { &state },
                        &Command::Exchange { role, part },
                        None,
                    )?;
                }
            }
            // Reset uses the explicitly supplied specimen default, never a guessed identity map.
            let specimen_resource = c
                .call
                .resources
                .resources
                .iter()
                .find(|r| r.artifact.id() == state.specimen.id())
                .expect("specimen resource");
            let specimen: Specimen = decode(
                c.resources
                    .get(specimen_resource.artifact.id())
                    .expect("specimen bytes"),
                &c.call.limits,
            )?;
            let reset = State {
                revision: 1,
                mapping: specimen.default_mapping,
                ..state.clone()
            };
            let changed = mapping != specimen.default_mapping;
            c.edit(
                dir,
                &format!("reset-{index}"),
                &state,
                &Command::ResetMapping {},
                changed.then_some(&reset),
            )?;
            c.edit(
                dir,
                &format!("reset-repeat-{index}"),
                if changed { &reset } else { &state },
                &Command::ResetMapping {},
                None,
            )?;
        }
        assert_eq!((noop_count, changed_count), (96, 288));
        #[derive(Serialize)]
        struct NumericVector {
            base: Colors,
            seed: String,
            amplitude: u8,
            expected_colors: Colors,
        }
        let mut numeric_vectors = Vec::new();
        for (i, seed) in ["A", "é", "e\u{301}", "种子", "🦀", "  exact  "]
            .into_iter()
            .enumerate()
        {
            for amplitude in [0u8, 1, 127, 255] {
                for (b, base) in [
                    [[0; 3]; 4],
                    [[255; 3]; 4],
                    [[0, 127, 255], [255, 128, 0], [1, 254, 128], [100, 200, 50]],
                ]
                .into_iter()
                .enumerate()
                {
                    let palette = PaletteRecipe::Seeded {
                        base,
                        seed: seed.into(),
                        amplitude,
                    };
                    assert_eq!(
                        palette_colors(&palette),
                        seeded_oracle(base, seed, amplitude)
                    );
                    numeric_vectors.push(NumericVector {
                        base,
                        seed: seed.into(),
                        amplitude,
                        expected_colors: seeded_oracle(base, seed, amplitude),
                    });
                    let next = State {
                        revision: 1,
                        palette,
                        ..original.clone()
                    };
                    let cmd = Command::SeedPalette {
                        base,
                        seed: seed.into(),
                        amplitude,
                    };
                    c.edit(
                        dir,
                        &format!("seed-{i}-{amplitude}-{b}"),
                        &original,
                        &cmd,
                        Some(&next),
                    )?;
                    c.edit(
                        dir,
                        &format!("seed-repeat-{i}-{amplitude}-{b}"),
                        &next,
                        &cmd,
                        None,
                    )?;
                    let input = c.input(
                        Op::Project,
                        &serde_json::to_vec(&next).map_err(wire::json_error)?,
                        None,
                        None,
                    )?;
                    let out = c.save(
                        dir,
                        &format!("seed-project-{i}-{amplitude}-{b}"),
                        input,
                        0,
                        Some("completed"),
                        false,
                        &[],
                    )?;
                    let projection: Projection = decode(
                        &emitted(&out, "projection")?.expect("projection"),
                        &c.call.limits,
                    )?;
                    assert_eq!(
                        projection.export.roles.each_ref().map(|r| r.color.clone()),
                        seeded_oracle(base, seed, amplitude)
                            .each_ref()
                            .map(color_hex)
                    );
                }
            }
        }
        for (name, cmd) in [
            ("duplicate", r#"{"kind":"rename","title":"a","title":"b"}"#),
            ("unknown", r#"{"kind":"noop","extra":1}"#),
            ("fraction", r#"{"kind":"exchange","role":1.0,"part":0}"#),
            ("exponent", r#"{"kind":"exchange","role":1e0,"part":0}"#),
            ("negative-zero", r#"{"kind":"exchange","role":-0,"part":0}"#),
            ("negative", r#"{"kind":"exchange","role":-1,"part":0}"#),
            ("overflow", r#"{"kind":"exchange","role":256,"part":0}"#),
            ("wrong-part", r#"{"kind":"exchange","role":0,"part":4}"#),
            ("non-bijection", r#"{"kind":"mapping","mapping":[0,0,2,3]}"#),
            (
                "empty-seed",
                r#"{"kind":"seed_palette","base":[[0,0,0],[0,0,0],[0,0,0],[0,0,0]],"seed":"","amplitude":0}"#,
            ),
            (
                "whitespace-seed",
                r#"{"kind":"seed_palette","base":[[0,0,0],[0,0,0],[0,0,0],[0,0,0]],"seed":"  ","amplitude":0}"#,
            ),
            ("control-title", r#"{"kind":"rename","title":"bad\n"}"#),
            ("xml-fffe-title", r#"{"kind":"rename","title":"\ufffe"}"#),
            ("xml-ffff-title", r#"{"kind":"rename","title":"\uffff"}"#),
            ("surrogate", r#"{"kind":"rename","title":"\ud800"}"#),
            ("nonfinite", r#"{"kind":"exchange","role":NaN,"part":0}"#),
            (
                "capture-in-reduce",
                r#"{"kind":"capture","id":"wrong-op","context":"artwork"}"#,
            ),
        ] {
            let input = c.input(Op::Reduce, &initial_bytes, Some(cmd.as_bytes()), None)?;
            c.save(dir, name, input, 0, Some("invalid_input"), false, &[])?;
        }
        for (i, title) in [
            "".to_owned(),
            "🦀".repeat(64),
            "é".repeat(64),
            "  e\u{301}  ".into(),
            "<script>&\"'".into(),
        ]
        .into_iter()
        .enumerate()
        {
            let changed = title != original.title;
            let next = State {
                revision: 1,
                title: title.clone(),
                ..original.clone()
            };
            c.edit(
                dir,
                &format!("title-{i}"),
                &original,
                &Command::Rename { title },
                changed.then_some(&next),
            )?;
        }
        for (name, cmd) in [
            (
                "title-overlong",
                Command::Rename {
                    title: "🦀".repeat(65),
                },
            ),
            (
                "seed-overlong",
                Command::SeedPalette {
                    base: [[0; 3]; 4],
                    seed: "🦀".repeat(65),
                    amplitude: 0,
                },
            ),
        ] {
            let input = c.input(
                Op::Reduce,
                &initial_bytes,
                Some(&serde_json::to_vec(&cmd).map_err(wire::json_error)?),
                None,
            )?;
            c.save(dir, name, input, 0, Some("invalid_input"), false, &[])?;
        }
        for (i, token) in [
            "-0",
            "1.0",
            "1e0",
            "-1",
            "256",
            "18446744073709551616",
            "true",
            "null",
        ]
        .into_iter()
        .enumerate()
        {
            let command = format!(
                "{{\"kind\":\"palette\",\"colors\":[[{token},0,0],[0,0,0],[0,0,0],[0,0,0]]}}"
            );
            let input = c.input(Op::Reduce, &initial_bytes, Some(command.as_bytes()), None)?;
            c.save(
                dir,
                &format!("channel-token-{i}"),
                input,
                0,
                Some("invalid_input"),
                false,
                &[],
            )?;
            let command = format!(
                "{{\"kind\":\"seed_palette\",\"base\":[[0,0,0],[0,0,0],[0,0,0],[0,0,0]],\"seed\":\"explicit\",\"amplitude\":{token}}}"
            );
            let input = c.input(Op::Reduce, &initial_bytes, Some(command.as_bytes()), None)?;
            c.save(
                dir,
                &format!("amplitude-token-{i}"),
                input,
                0,
                Some("invalid_input"),
                false,
                &[],
            )?;
        }
        let canonical = serde_json::to_string(&original).map_err(wire::json_error)?;
        for (i, token) in [
            "-0",
            "0.0",
            "0e0",
            "-1",
            "9007199254740992",
            "18446744073709551616",
            "true",
            "null",
        ]
        .into_iter()
        .enumerate()
        {
            let bytes = canonical.replacen("\"revision\":0", &format!("\"revision\":{token}"), 1);
            let input = c.input(Op::Validate, bytes.as_bytes(), None, None)?;
            c.save(
                dir,
                &format!("state-revision-token-{i}"),
                input,
                1,
                None,
                false,
                &[],
            )?;
        }
        for (name, bytes) in [
            (
                "state-bom",
                [b"\xef\xbb\xbf".as_slice(), canonical.as_bytes()].concat(),
            ),
            (
                "state-unknown",
                format!("{},\"extra\":true}}", &canonical[..canonical.len() - 1]).into_bytes(),
            ),
            (
                "state-duplicate",
                format!("{},\"revision\":0}}", &canonical[..canonical.len() - 1]).into_bytes(),
            ),
        ] {
            let input = c.input(Op::Validate, &bytes, None, None)?;
            c.save(dir, name, input, 1, None, false, &[])?;
        }
        let exhausted = State {
            revision: MAX_REVISION,
            ..original.clone()
        };
        c.edit(
            dir,
            "revision-max-noop",
            &exhausted,
            &Command::Noop {},
            None,
        )?;
        let exchange = serde_json::to_vec(&Command::Exchange {
            role: original.mapping[0],
            part: 1,
        })
        .map_err(wire::json_error)?;
        let input = c.input(
            Op::Reduce,
            &serde_json::to_vec(&exhausted).map_err(wire::json_error)?,
            Some(&exchange),
            None,
        )?;
        c.save(
            dir,
            "revision-overflow",
            input,
            0,
            Some("invalid_input"),
            false,
            &[],
        )?;
        let before = State {
            revision: MAX_REVISION - 1,
            ..original.clone()
        };
        let mut last = State {
            revision: MAX_REVISION,
            ..original.clone()
        };
        last.mapping.swap(0, 1);
        c.edit(
            dir,
            "revision-last",
            &before,
            &Command::Exchange {
                role: original.mapping[0],
                part: 1,
            },
            Some(&last),
        )?;
        snapshots(&mut c, dir, &original, &initial_bytes)?;
        // Exact hard failures: wrong model identity, forged source binding, missing resource and capacity.
        let mut forged = original.clone();
        forged.recipe = BindingStorage::new("absent-recipe", "1.0.0", "0".repeat(64))?;
        let input = c.input(
            Op::Validate,
            &serde_json::to_vec(&forged).map_err(wire::json_error)?,
            None,
            None,
        )?;
        c.save(dir, "forged-recipe", input, 1, None, false, &[])?;
        for (name, configure, status) in [
            ("model-mismatch", 0, 5),
            ("report-capacity", 1, 3),
            ("output-capacity", 2, 3),
            ("resource-missing", 3, 1),
        ] {
            let input = c.input(Op::Validate, &initial_bytes, None, None)?;
            let frame = bundle::decode_with_profile(&input, PROFILE)?;
            let mut call: wire::Call = wire::decode(frame.metadata)?;
            if configure == 0 {
                call.model.native_provider = Some(BindingStorage::new(
                    "forged-native",
                    "1.0.0",
                    "0".repeat(64),
                )?);
            }
            if configure == 1 {
                call.limits.report_bytes = 1;
            }
            let mut replaced = Vec::new();
            if configure == 2 {
                call.limits.output_bytes = 1;
                for resource in call
                    .resources
                    .resources
                    .iter_mut()
                    .filter(|r| r.artifact.role() == "output-declaration")
                {
                    let bytes = frame
                        .artifacts
                        .iter()
                        .find(|(id, _)| *id == resource.artifact.id())
                        .expect("declaration bytes")
                        .1;
                    let mut declaration: regen_state::Declaration = wire::decode(bytes)?;
                    declaration.maximum_bytes = 1;
                    let bytes = serde_json::to_vec(&declaration).map_err(wire::json_error)?;
                    resource.artifact = ArtifactStorage::capture(
                        resource.artifact.id(),
                        resource.artifact.role(),
                        resource.artifact.media_type(),
                        resource.artifact.profile().clone(),
                        &bytes,
                    )?;
                    replaced.push((resource.artifact.id().to_owned(), bytes));
                }
                call.resources.closure_sha256 =
                    call.resources.with_view(regen_state::resource_closure)??;
            }
            let artifacts = frame
                .artifacts
                .iter()
                .enumerate()
                .filter(|(i, _)| configure != 3 || *i != 0)
                .map(|(_, (id, bytes))| {
                    (
                        *id,
                        replaced
                            .iter()
                            .find(|(changed, _)| changed == id)
                            .map_or(*bytes, |(_, bytes)| bytes.as_slice()),
                    )
                })
                .collect::<Vec<_>>();
            let input = bundle::encode_with_profile(
                &serde_json::to_vec(&call).map_err(wire::json_error)?,
                &artifacts,
                PROFILE,
            )?;
            c.save(dir, name, input, status, None, false, &[])?;
        }
        fs::write(
            dir.join("cases.json"),
            serde_json::to_vec(&c.cases).map_err(wire::json_error)?,
        )
        .map_err(io)?;
        fs::write(
            dir.join("numeric-vectors.json"),
            serde_json::to_vec(&numeric_vectors).map_err(wire::json_error)?,
        )
        .map_err(io)?;
        Ok(())
    }
    fn snapshots(c: &mut Corpus, dir: &Path, state: &State, bytes: &[u8]) -> Result<()> {
        let mut prior = None;
        for (id, context) in [("artwork", Context::Artwork), ("export", Context::Export)] {
            let cmd = serde_json::to_vec(&Command::Capture {
                id: id.into(),
                context,
            })
            .map_err(wire::json_error)?;
            let input = c.input(Op::Snapshot, bytes, Some(&cmd), prior.as_deref())?;
            let out = c.save(
                dir,
                &format!("capture-{id}"),
                input,
                0,
                Some("completed"),
                false,
                &[],
            )?;
            prior = emitted(&out, "snapshot")?;
        }
        let both = prior.expect("two captures");
        let input = c.input(
            Op::Snapshot,
            bytes,
            Some(br#"{"kind":"select","id":"artwork"}"#),
            Some(&both),
        )?;
        let out = c.save(dir, "select", input, 0, Some("completed"), false, &[])?;
        let selected = emitted(&out, "snapshot")?.expect("selected");
        let input = c.input(
            Op::Snapshot,
            bytes,
            Some(br#"{"kind":"select","id":"artwork"}"#),
            Some(&selected),
        )?;
        let out = c.save(dir, "select-noop", input, 0, Some("completed"), false, &[])?;
        assert!(
            bundle::decode_with_profile(&out, PROFILE)?
                .artifacts
                .is_empty()
        );
        for (name, command, ids) in [
            (
                "rename-export-only",
                Command::Rename {
                    title: "renamed".into(),
                },
                vec!["export"],
            ),
            (
                "mapping-both",
                Command::Exchange {
                    role: state.mapping[0],
                    part: 1,
                },
                vec!["artwork", "export"],
            ),
            (
                "same-color-seed-export-only",
                Command::SeedPalette {
                    base: palette_colors(&state.palette),
                    seed: "explicit".into(),
                    amplitude: 0,
                },
                vec!["export"],
            ),
            (
                "palette-both",
                Command::Palette {
                    colors: palette_colors(&state.palette).map(|rgb| rgb.map(|v| 255 - v)),
                },
                vec!["artwork", "export"],
            ),
        ] {
            let cmd = serde_json::to_vec(&command).map_err(wire::json_error)?;
            let input = c.input(Op::ClassifyChange, bytes, Some(&cmd), Some(&selected))?;
            let out = c.save(
                dir,
                &format!("classify-{name}"),
                input,
                0,
                Some("completed"),
                true,
                &ids,
            )?;
            assert!(
                bundle::decode_with_profile(&out, PROFILE)?
                    .artifacts
                    .is_empty()
            );
            let input = c.input(Op::Reduce, bytes, Some(&cmd), Some(&selected))?;
            let out = c.save(dir, name, input, 0, Some("completed"), true, &ids)?;
            let changed = emitted(&out, "state")?.expect("changed state");
            let snapshots = emitted(&out, "snapshot")?.expect("invalidated snapshots");
            let admitted: Snapshots = decode(&snapshots, &c.call.limits)?;
            assert_eq!(admitted.revision, 4);
            assert_eq!(admitted.snapshots.len(), 2 - ids.len());
            let input = c.input(Op::Validate, &changed, None, Some(&snapshots))?;
            c.save(
                dir,
                &format!("reopen-{name}"),
                input,
                0,
                Some("completed"),
                false,
                &[],
            )?;
        }
        for (name, op, cmd) in [
            (
                "snapshot-noop",
                Op::Reduce,
                br#"{"kind":"noop"}"#.as_slice(),
            ),
            (
                "duplicate-capture",
                Op::Snapshot,
                br#"{"kind":"capture","id":"artwork","context":"artwork"}"#,
            ),
            (
                "unknown-select",
                Op::Snapshot,
                br#"{"kind":"select","id":"absent"}"#,
            ),
            (
                "edit-in-snapshot",
                Op::Snapshot,
                br#"{"kind":"rename","title":"x"}"#,
            ),
            ("command-in-validate", Op::Validate, br#"{"kind":"noop"}"#),
            ("command-in-project", Op::Project, br#"{"kind":"noop"}"#),
        ] {
            let input = c.input(op, bytes, Some(cmd), Some(&selected))?;
            let out = c.save(
                dir,
                name,
                input,
                0,
                Some(if name == "snapshot-noop" {
                    "completed"
                } else {
                    "invalid_input"
                }),
                false,
                &[],
            )?;
            assert!(
                bundle::decode_with_profile(&out, PROFILE)?
                    .artifacts
                    .is_empty()
            );
        }
        let snapshots: Snapshots = decode(&selected, &c.call.limits)?;
        for mode in 0..7 {
            let mut forged = snapshots.clone();
            match mode {
                0 => {
                    forged.snapshots[0].dependency_digest = "0".repeat(64);
                }
                1 => {
                    forged.snapshots[0].basis.state_bytes.push(' ');
                }
                2 => {
                    forged.snapshots[0].id = forged.snapshots[1].id.clone();
                }
                3 => {
                    for s in &mut forged.snapshots {
                        s.selection = regen_state::example::Selection::Selected;
                    }
                }
                4 => {
                    if let SnapshotPayload::Artwork { svgs } = &mut forged.snapshots[0].payload {
                        svgs[0].text.push_str("<script/>");
                    }
                }
                5 => {
                    forged.model.native_provider =
                        Some(BindingStorage::new("forged", "1.0.0", "0".repeat(64))?);
                }
                _ => {
                    forged.snapshots[0].authored_revision = 1;
                }
            }
            let input = c.input(
                Op::Validate,
                bytes,
                None,
                Some(&serde_json::to_vec(&forged).map_err(wire::json_error)?),
            )?;
            c.save(
                dir,
                &format!("forged-snapshot-{mode}"),
                input,
                if mode == 5 { 5 } else { 1 },
                None,
                false,
                &[],
            )?;
        }
        let mut exhausted = snapshots.clone();
        exhausted.revision = MAX_REVISION;
        let prior = serde_json::to_vec(&exhausted).map_err(wire::json_error)?;
        let input = c.input(
            Op::Snapshot,
            bytes,
            Some(br#"{"kind":"select","id":"artwork"}"#),
            Some(&prior),
        )?;
        c.save(
            dir,
            "snapshot-max-noop",
            input,
            0,
            Some("completed"),
            false,
            &[],
        )?;
        let input = c.input(
            Op::Snapshot,
            bytes,
            Some(br#"{"kind":"select","id":"export"}"#),
            Some(&prior),
        )?;
        c.save(
            dir,
            "snapshot-counter-overflow",
            input,
            0,
            Some("invalid_input"),
            false,
            &[],
        )?;
        let mut full = snapshots;
        full.snapshots.truncate(1);
        full.snapshots[0].selection = regen_state::example::Selection::Preview;
        for i in 1..32 {
            let mut s = full.snapshots[0].clone();
            s.id = format!("artwork-{i}");
            full.snapshots.push(s);
        }
        let input = c.input(
            Op::Snapshot,
            bytes,
            Some(br#"{"kind":"capture","id":"thirty-third","context":"artwork"}"#),
            Some(&serde_json::to_vec(&full).map_err(wire::json_error)?),
        )?;
        c.save(dir, "snapshot-count-limit", input, 3, None, false, &[])?;
        Ok(())
    }
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 3 {
        return Err(
            "four_part_fixtures IDENTITY_JSON INITIAL_INPUT_BUNDLE NEW_OUTPUT_DIRECTORY".into(),
        );
    }
    corpus::run(
        std::path::Path::new(&args[0]),
        std::path::Path::new(&args[1]),
        std::path::Path::new(&args[2]),
    )?;
    Ok(())
}
