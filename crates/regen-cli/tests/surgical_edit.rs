// SPDX-License-Identifier: Apache-2.0
//! File-level checks exercise the installer and public/private boundary.
#![expect(
    clippy::indexing_slicing,
    reason = "J-TEST: direct field assertions on the fixed JSON witnesses"
)]
use serde_json::{Value, json};
use std::{fs, path::PathBuf, process::Command};

type Fallible<T = ()> = Result<T, Box<dyn std::error::Error>>;
struct Area(PathBuf);
impl Area {
    fn new(name: &str) -> Fallible<Self> {
        let dir = std::env::temp_dir().join(format!("regen-edit-{name}-{}", std::process::id()));
        fs::create_dir(&dir)?;
        Ok(Self(dir))
    }
    #[cfg(any(
        feature = "foundation",
        all(feature = "markdown", feature = "workload")
    ))]
    fn restored(&self, fmt: &str, original: &str) -> Fallible {
        let dir = format!("restore-{fmt}");
        self.run(
            0,
            &[
                "reverse",
                "--input",
                &format!("{fmt}/in"),
                "--trace",
                &format!("{fmt}/edit-trace.json"),
                "--output",
                &dir,
            ],
        )?;
        assert_eq!(self.read(&format!("{dir}/in"))?, original);
        Ok(())
    }
    fn put(&self, path: &str, data: &str) -> Fallible {
        fs::write(self.0.join(path), data)?;
        Ok(())
    }
    fn read(&self, path: &str) -> Fallible<String> {
        Ok(fs::read_to_string(self.0.join(path))?)
    }
    fn json(&self, path: &str) -> Fallible<Value> {
        Ok(serde_json::from_str(&self.read(path)?)?)
    }
    fn run(&self, code: i32, args: &[&str]) -> Fallible<Value> {
        let out = Command::new(env!("CARGO_BIN_EXE_regen"))
            .current_dir(&self.0)
            .arg("edit")
            .args(args)
            .arg("--json")
            .output()?;
        assert_eq!(
            out.status.code(),
            Some(code),
            "{args:?} {} {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        Ok(serde_json::from_slice(&out.stdout)?)
    }
    fn public(&self, path: &str) -> Fallible {
        for entry in fs::read_dir(self.0.join(path))? {
            let text = fs::read_to_string(entry?.path())?;
            assert!(!text.contains("private-name") && !text.contains("private-email"));
            for s in [
                "private-name",
                r#""private-name""#,
                "private-email",
                r#""private-email""#,
            ] {
                assert!(!text.contains(&regen_core::sha256(s.as_bytes())));
            }
        }
        Ok(())
    }
}
impl Drop for Area {
    fn drop(&mut self) {
        let _cleanup = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn chain_redact_and_open() -> Fallible {
    let a = Area::new("chain")?;
    let original =
        "{  \"name\" : \"private-name\", \"email\":\"private-email\", \"n\": [ 1, 2 ] }\r\n";
    a.put("source", original)?;
    let opts = [
        "--input",
        "source",
        "--output",
        "first",
        "--format",
        "json",
        "--redact",
        "/name",
        "--set",
        r#"/email="public""#,
        "--pii",
        "/email",
        "--remove",
        "/n/0",
        "--hide-original-digest",
    ];
    assert_eq!(
        a.run(2, &opts)?["diagnostics"][0]["code"],
        "openings_path_required"
    );
    let mut op = opts.to_vec();
    op.extend(["--openings", "first/leak"]);
    assert_eq!(
        a.run(2, &op)?["diagnostics"][0]["code"],
        "openings_inside_output"
    );
    assert!(!a.0.join("first").exists());
    op.pop();
    op.push("private");
    a.run(0, &op)?;
    a.public("first")?;
    let edited = a.read("first/source")?;
    let trace = a.json("first/edit-trace.json")?;
    assert!(trace["original"].get("sha256").is_none());
    assert_eq!(
        a.json("first/source")?["name"]["critx-wire.withheld"]["commitment"],
        trace["hunks"][0]["before_commitment"]
    );
    let vault = a.json("private")?;
    let salt = vault["hunks"][0]["before"]["salt"].as_str().ok_or("salt")?;
    let hex = format!("{salt}{}", regen_core::sha256(br#""private-name""#));
    let bytes = (0..128)
        .step_by(2)
        .map(|i| u8::from_str_radix(hex.get(i..i + 2).unwrap_or_default(), 16))
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(
        trace["hunks"][0]["before_commitment"],
        format!("sha256:{}", regen_core::sha256(&bytes))
    );
    let args = [
        "verify",
        "--trace",
        "first/edit-trace.json",
        "--original",
        "source",
        "--edited",
        "first/source",
    ];
    let result = a.run(0, &args)?;
    assert_eq!(result["withheld_hunks"], 2);
    assert_eq!(result["original_checked"], false);
    let mut private = args.to_vec();
    private.extend(["--openings", "private"]);
    assert_eq!(a.run(0, &private)?["reversal_checked"], true);
    a.run(
        0,
        &[
            "apply",
            "--input",
            "first/source",
            "--output",
            "second",
            "--format",
            "json",
            "--predecessor-trace",
            "first/edit-trace.json",
            "--canonical",
            "--insert",
            "/n/-=3",
        ],
    )?;
    a.run(
        0,
        &[
            "reverse",
            "--trace",
            "second/edit-trace.json",
            "--input",
            "second/source",
            "--output",
            "back",
        ],
    )?;
    assert_eq!(a.read("back/source")?, edited);
    let mut back = vec![
        "--reverse",
        "--input",
        "back/source",
        "--trace",
        "first/edit-trace.json",
        "--output",
        "restored",
    ];
    a.run(2, &back)?;
    back.extend(["--openings", "private"]);
    a.run(0, &back)?;
    assert_eq!(a.read("restored/source")?, original);
    let mut tampered = vault;
    tampered["hunks"][0]["before_utf8"] = json!("fake");
    a.put("private", &tampered.to_string())?;
    a.run(1, &private)?;
    let mut forged = trace;
    forged["unchanged_segments"][0]["bytes"] = json!(0);
    a.put("first/edit-trace.json", &forged.to_string())?;
    a.run(1, &args)?;
    Ok(())
}
#[test]
fn later_redaction_and_tamper_checks() -> Fallible {
    let a = Area::new("scrub")?;
    let source = r#"{ "a/b":"private-name", "x":true }"#;
    a.put("in", source)?;
    a.run(
        0,
        &[
            "--format",
            "json",
            "--input",
            "in",
            "--output",
            "raw",
            "--set",
            "/a~1b=123",
            "--set",
            "/x=false",
        ],
    )?;
    a.run(
        0,
        &[
            "redact-trace",
            "--trace",
            "raw/edit-trace.json",
            "--openings",
            "vault",
            "--output",
            "clean",
            "--pointer",
            "/a~1b",
            "--hide-original-digest",
        ],
    )?;
    a.public("clean")?;
    a.run(
        0,
        &[
            "reverse",
            "--input",
            "raw/in",
            "--output",
            "original",
            "--trace",
            "clean/edit-trace.json",
            "--openings",
            "vault",
        ],
    )?;
    assert_eq!(a.read("original/in")?, source);
    a.put("raw/in", "{}")?;
    a.run(
        1,
        &[
            "verify",
            "--trace",
            "clean/edit-trace.json",
            "--edited",
            "raw/in",
        ],
    )?;
    let mut bad = a.json("raw/edit-trace.json")?;
    bad["hunks"][1]["pointer"] = json!("/a~1b");
    a.put("bad", &bad.to_string())?;
    a.run(
        1,
        &[
            "redact-trace",
            "--trace",
            "bad",
            "--openings",
            "vault2",
            "--output",
            "bad-out",
            "--pointer",
            "/a~1b",
        ],
    )?;
    let overlap = a.run(
        2,
        &[
            "--input", "in", "--format", "json", "--output", "bad-out", "--set", "/x=1",
            "--remove", "/x",
        ],
    )?;
    assert_eq!(overlap["diagnostics"][0]["code"], "overlapping_edits");
    assert!(!a.0.join("bad-out").exists());
    Ok(())
}
#[cfg(all(feature = "toml", feature = "yaml"))]
#[test]
fn structured_trivia_and_inline_tables() -> Fallible {
    let a = Area::new("structured")?;
    for (fmt, source) in [
        (
            "toml",
            "# comment\r\n[db]\r\nport  =  80   # note\r\nother = { v = 1, keep = 2 }\r\n",
        ),
        (
            "yaml",
            "# comment\r\ndb:\r\n  port: 80   # note\r\n  other: { v: 1, keep: 2 }\r\n",
        ),
    ] {
        a.put("in", source)?;
        a.run(
            0,
            &[
                "--format",
                fmt,
                "--input",
                "in",
                "--output",
                fmt,
                "--set",
                "/db/port=90",
                "--set",
                "/db/other/v=4",
            ],
        )?;
        assert_eq!(
            a.read(&format!("{fmt}/in"))?,
            source.replace("80", "90").replace('1', "4")
        );
        a.run(
            0,
            &[
                "reverse",
                "--input",
                &format!("{fmt}/in"),
                "--output",
                &format!("{fmt}-back"),
                "--trace",
                &format!("{fmt}/edit-trace.json"),
            ],
        )?;
        assert_eq!(a.read(&format!("{fmt}-back/in"))?, source);
    }
    a.put("in", "[[a]]\nx=1\n[b]\ny=9\n[[a]]\nx=2\n")?;
    a.run(
        2,
        &[
            "--format", "toml", "--input", "in", "--output", "blocked", "--remove", "/a",
        ],
    )?;
    Ok(())
}
#[cfg(feature = "foundation")]
#[test]
fn schema_is_checked_after_the_last_splice() -> Fallible {
    let a = Area::new("schema")?;
    for (fmt, id, invalid) in [
        ("plan", "critx.plan/1", "/revision=0"),
        (
            "add-bundle",
            "critx.add-bundle/1",
            "/authority_boundary/release_authorized=true",
        ),
        ("packet", "critx-wire.packet/1", "/roots=[]"),
    ] {
        let text = include_str!("../../regen-formats/tests/fixtures/foundation.jsonl")
            .lines()
            .find(|line| {
                line.contains(&format!(r#""format":"{id}""#))
                    && serde_json::from_str::<Value>(line).is_ok_and(|v| v["format"] == id)
            })
            .ok_or("fixture")?;
        a.put("in", text)?;
        a.run(
            2,
            &[
                "--format",
                fmt,
                "--input",
                "in",
                "--output",
                fmt,
                "--set",
                r#"/id="new""#,
                "--set",
                invalid,
            ],
        )?;
        assert!(!a.0.join(fmt).exists());
        a.run(
            0,
            &[
                "--format",
                fmt,
                "--input",
                "in",
                "--output",
                fmt,
                "--set",
                r#"/id="new""#,
            ],
        )?;
        assert_eq!(a.json(&format!("{fmt}/in"))?["id"], "new");
        a.restored(fmt, text)?;
    }
    Ok(())
}
#[cfg(all(feature = "markdown", feature = "workload"))]
#[test]
fn anchored_utf8_and_exact_spans() -> Fallible {
    let a = Area::new("anchors")?;
    for (fmt, input, old, new) in [
        ("commonmark", "# Ω\n\nblue\n", "blue", "green"),
        (
            "terraform",
            include_str!("../../../examples/deployment/source.tf"),
            "reviewer",
            "operator",
        ),
    ] {
        a.put("in", input)?;
        let start = input.find(old).ok_or("missing anchor")?;
        let op = if fmt == "commonmark" {
            json!({"op":"anchored_replace","expect_text":old,"replacement":new})
        } else {
            json!({"op":"replace_span","start":start,"end":start+old.len(),"expect_sha256":regen_core::sha256(old.as_bytes()),"replacement":new})
        };
        a.put(
            "patch",
            &json!({"format":"regen.edit-patch/1","operations":[op]}).to_string(),
        )?;
        a.run(
            0,
            &[
                "--format", fmt, "--input", "in", "--output", fmt, "--patch", "patch",
            ],
        )?;
        assert_eq!(a.read(&format!("{fmt}/in"))?, input.replacen(old, new, 1));
        a.restored(fmt, input)?;
    }
    a.put("in", "aaa")?;
    a.put("patch",r#"{"format":"regen.edit-patch/1","ops":[{"op":"anchored_replace","expect_text":"aa","replacement":"x"}]}"#)?;
    a.run(
        2,
        &[
            "--format",
            "commonmark",
            "--input",
            "in",
            "--output",
            "stopped",
            "--patch",
            "patch",
        ],
    )?;
    Ok(())
}

#[test]
fn canonical_markers_keep_the_preimage_pointer() -> Fallible {
    let a = Area::new("canonical")?;
    let original = r#"{ "z":"private-name", "a":"private-email" }"#;
    a.put("in", original)?;
    let args = [
        "--format",
        "json",
        "--input",
        "in",
        "--redact",
        "/z",
        "--canonical",
        "--openings",
        "vault",
        "--output",
        "masked",
    ];
    let mut both = args.to_vec();
    both.extend(["--redact", "/a"]);
    assert_eq!(
        a.run(2, &both)?["diagnostics"][0]["code"],
        "canonical_marker_order"
    );
    assert!(!a.0.join("vault").exists());
    a.run(0, &args)?;
    let proof = a.json("masked/disclosure.json")?;
    assert_eq!(proof["omissions"][0]["pointer"], "/z");
    assert_eq!(
        proof["omissions"][0]["commitment"],
        a.json("masked/in")?["z"]["critx-wire.withheld"]["commitment"]
    );
    a.run(
        0,
        &[
            "reverse",
            "--input",
            "masked/in",
            "--trace",
            "masked/edit-trace.json",
            "--openings",
            "vault",
            "--output",
            "clear",
        ],
    )?;
    assert_eq!(a.read("clear/in")?, original);
    #[cfg(feature = "foundation")]
    {
        let inv = r#"{"entries":[{"byte_len":3,"key":"src/a","sha256":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"}],"format":"critx.inventory/1"}"#;
        a.put("in", inv)?;
        a.run(
            0,
            &[
                "--format",
                "critx-inventory",
                "--input",
                "in",
                "--set",
                r#"/entries/0/key="src/b""#,
                "--output",
                "alias-edit",
            ],
        )?;
        assert_eq!(
            a.json("alias-edit/edit-trace.json")?["target_format"],
            "inventory"
        );
        a.restored("alias-edit", inv)?;
    }
    Ok(())
}
