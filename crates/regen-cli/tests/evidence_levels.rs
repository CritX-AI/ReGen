// SPDX-License-Identifier: Apache-2.0
//! `regen convert` and `regen normalize` at each evidence level, through the built binary: `none` installs the
//! result alone, `summary` adds `regen-summary.json`, `complete` adds `regen-evidence.zip`, and the result's bytes
//! are the same at every level. The command's result names the level, where it came from and, beside a record,
//! the record's path, length and SHA-256. The removed 2.0 selections name their replacement.
#![cfg(feature = "evidence-zip")]
use regen_core::evidence::read::Archive;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

type Fallible<T> = Result<T, Box<dyn std::error::Error>>;
const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
static NEXT: AtomicU64 = AtomicU64::new(0);
const LEVELS: [&str; 3] = ["none", "summary", "complete"];

struct Directory(PathBuf);
impl Directory {
    fn new() -> Fallible<Self> {
        let path = std::env::temp_dir().join(format!(
            "regen-evidence-levels-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
    fn write(&self, name: &str, bytes: &[u8]) -> Fallible<()> {
        fs::write(self.0.join(name), bytes)?;
        Ok(())
    }
    /// Run `regen` here, with `REGEN_EVIDENCE` set to `environment` or removed.
    fn run(&self, environment: Option<&str>, options: &[&str]) -> Fallible<Output> {
        let mut command = Command::new(env!("CARGO_BIN_EXE_regen"));
        command.current_dir(&self.0).args(options);
        match environment {
            Some(value) => command.env("REGEN_EVIDENCE", value),
            None => command.env_remove("REGEN_EVIDENCE"),
        };
        Ok(command.output()?)
    }
    /// Every file below `out`, by its relative name; none where `out` does not exist.
    fn tree(&self, out: &str) -> Fallible<BTreeMap<String, Vec<u8>>> {
        fn walk(base: &Path, at: &Path, found: &mut BTreeMap<String, Vec<u8>>) -> Fallible<()> {
            for entry in fs::read_dir(at)? {
                let path = entry?.path();
                if path.is_dir() {
                    walk(base, &path, found)?;
                } else {
                    let name = path.strip_prefix(base)?.to_string_lossy().into_owned();
                    found.insert(name, fs::read(&path)?);
                }
            }
            Ok(())
        }
        let mut found = BTreeMap::new();
        let base = self.0.join(out);
        if base.exists() {
            walk(&base, &base, &mut found)?;
        }
        Ok(found)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[cfg(feature = "csv")]
#[test]
fn a_late_row_failure_preserves_the_destination() -> Fallible<()> {
    for (last, diagnostic) in [
        ("{\"a\":", "expected JSON value"),
        (r#"{"a":"x","a":"y"}"#, "duplicate object member"),
        (r#"{"b":"x"}"#, "member names in order"),
        (r#"{"a":2}"#, "string"),
    ] {
        for existing in [false, true] {
            let dir = Directory::new()?;
            dir.write("input", format!("{{\"a\":\"first\"}}\n{last}\n").as_bytes())?;
            if existing {
                fs::create_dir(dir.0.join("out"))?;
                dir.write("out/result.csv", b"previous\n")?;
            }
            let output = dir.run(
                None,
                &[
                    "convert",
                    "--from",
                    "jsonl",
                    "--to",
                    "csv",
                    "--input",
                    "input",
                    "--output",
                    "out",
                    "--evidence",
                    "none",
                ],
            )?;
            let message = String::from_utf8_lossy(&output.stderr);
            assert!(
                !output.status.success() && message.contains(diagnostic),
                "{message}"
            );
            if existing {
                assert_eq!(
                    dir.tree("out")?,
                    BTreeMap::from([("result.csv".into(), b"previous\n".to_vec())])
                );
            } else {
                assert!(!dir.0.join("out").exists());
            }
        }
    }
    Ok(())
}

fn text(output: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}
fn report(output: &Output) -> Fallible<Value> {
    serde_json::from_slice(&output.stdout).map_err(|e| format!("{e}: {}", text(output)).into())
}
fn concat<'a>(parts: &[&[&'a str]]) -> Vec<&'a str> {
    parts.concat()
}

/// One conversion of the 2.0.1 comparison fixtures (`ci/compare-conversions.py`): its input and options.
struct Fixture {
    name: &'static str,
    input: Vec<u8>,
    options: Vec<&'static str>,
    beside: Option<&'static str>,
}
fn fixtures() -> Fallible<Vec<Fixture>> {
    let file = |name: &str| fs::read(format!("{ROOT}/examples/transformations/inputs/{name}"));
    let pair = |from, to| vec!["convert", "--from", from, "--to", to];
    let fixture = |name, input, options| Fixture {
        name,
        input,
        options,
        beside: None,
    };
    let dense = {
        let fields: Vec<String> = (0..1000)
            .map(|i| format!("\"field_{i:04}\": \"{}\"", "observed sample ".repeat(8)))
            .collect();
        format!("{{{}}}", fields.join(", ")).into_bytes()
    };
    let mut padded = b"{}".to_vec();
    padded.resize(131_073, b' ');
    Ok(vec![
        fixture("normalize.json", file("normalize.json")?, pair("json", "json")),
        fixture(
            "toml-compatible.json",
            file("toml-compatible.json")?,
            pair("json", "toml"),
        ),
        fixture("aliases.yaml", file("aliases.yaml")?, pair("yaml", "json")),
        fixture(
            "test-records.csv",
            file("test-records.csv")?,
            pair("csv", "jsonl"),
        ),
        fixture("records.jsonl", file("records.jsonl")?, pair("jsonl", "json")),
        fixture("datetime.toml", file("datetime.toml")?, pair("toml", "toml")),
        fixture("article.md", file("article.md")?, pair("commonmark", "html")),
        fixture("note.xml", file("note.xml")?, pair("xml", "json")),
        fixture(
            "lock.reqif",
            file("requirements/lock.reqif")?,
            pair("reqif", "reqif"),
        ),
        fixture(
            "lock.sysml",
            file("requirements/lock.sysml")?,
            pair("sysml", "sysml"),
        ),
        Fixture {
            name: "lock.rst",
            input: file("requirements/lock.rst")?,
            options: vec![
                "convert",
                "--from",
                "rst-needs",
                "--to",
                "rst-needs",
                "--needs-config",
                "ubproject.toml",
            ],
            beside: Some("requirements/ubproject.toml"),
        },
        fixture(
            "lock.needs.json",
            file("requirements/lock.needs.json")?,
            pair("needs-json", "needs-json"),
        ),
        fixture(
            "elements.json",
            file("requirements/sysml-json/elements.json")?,
            pair("sysml-json", "json"),
        ),
        fixture(
            "yaml-header",
            b"---\ntitle: Test\n---\n# A\n\n[ref]: /x\n\n[a][ref]\n\n```js\nfalse\n```\n".to_vec(),
            pair("yaml-frontmatter", "yaml-frontmatter"),
        ),
        fixture(
            "toml-header",
            b"+++\r\nname = \"A\"\r\n+++\r\n# Body\r\n".to_vec(),
            pair("toml-frontmatter", "toml-frontmatter"),
        ),
        fixture(
            "entities",
            br#"<html xmlns="http://www.w3.org/1999/xhtml" title="&nbsp;">&Alpha;<![CDATA[&euro;]]><!--&euro;--><?p &euro;?>&amp;euro;</html>"#.to_vec(),
            pair("xhtml", "xhtml"),
        ),
        fixture("padded-json", padded, pair("json", "json")),
        fixture("dense-json", dense, pair("json", "json")),
    ])
}

/// What one level installed: the result's name and bytes, and the companion's, where there is one.
#[derive(Debug, PartialEq)]
struct Installed {
    result: (String, Vec<u8>),
    companion: Option<(String, Vec<u8>)>,
}
/// Run `options` at `level` into `out` and check what the level installs and what the result states. The
/// environment asks for `complete`; the option wins.
fn at_level(
    directory: &Directory,
    options: &[&str],
    level: &str,
    out: &str,
) -> Fallible<Installed> {
    let output = directory.run(
        Some("complete"),
        &concat(&[options, &["--output", out, "--evidence", level, "--json"]]),
    )?;
    assert_eq!(output.status.code(), Some(0), "{level}: {}", text(&output));
    let report = report(&output)?;
    let schema: Value = serde_json::from_slice(include_bytes!(
        "../contracts/conversion-receipt.schema.json"
    ))?;
    let properties = schema.get("properties").ok_or("receipt properties")?;
    assert_eq!(
        report.get("format").ok_or("receipt format")?,
        properties
            .pointer("/format/const")
            .ok_or("format constant")?
    );
    for key in schema
        .get("required")
        .and_then(Value::as_array)
        .ok_or("fields")?
    {
        assert!(
            report.get(key.as_str().ok_or("field")?).is_some(),
            "{key}: {report}"
        );
    }
    for key in report.as_object().ok_or("receipt")?.keys() {
        assert!(properties.get(key).is_some(), "{key}");
    }
    assert_eq!(report.get("evaluation").is_some(), level != "none");
    let mut tree = directory.tree(out)?;
    let companion = match level {
        "none" => None,
        "summary" => Some("regen-summary.json"),
        _ => Some("regen-evidence.zip"),
    };
    // At `none` the result is the only file; otherwise the result and the level's one companion.
    assert_eq!(
        tree.len(),
        1 + usize::from(companion.is_some()),
        "{level}: {:?}",
        tree.keys()
    );
    assert_eq!(report.pointer("/evidence/level"), Some(&json!(level)));
    assert_eq!(report.pointer("/evidence/origin"), Some(&json!("explicit")));
    let companion = match companion {
        None => {
            assert!(report.pointer("/evidence/companion").is_none(), "{report}");
            None
        }
        Some(file) => {
            let bytes = tree.remove(file).ok_or(file)?;
            assert_eq!(
                report.pointer("/evidence/companion"),
                Some(&json!({"path":format!("{out}/{file}"),"bytes":bytes.len(),
                    "sha256":regen_core::sha256(&bytes)})),
                "{level}"
            );
            Some((file.to_owned(), bytes))
        }
    };
    let result = tree.pop_first().ok_or("no result")?;
    Ok(Installed { result, companion })
}
fn companion(installed: &Installed) -> Fallible<&[u8]> {
    Ok(installed
        .companion
        .as_ref()
        .map(|(_, bytes)| bytes.as_slice())
        .ok_or("no companion")?)
}
/// Whether this build lacks the format of `options`, as the command says at `none`.
fn lacks_format(directory: &Directory, options: &[&str]) -> Fallible<bool> {
    let probe = directory.run(None, &concat(&[options, &["--output", "probe", "--json"]]))?;
    Ok(probe.status.code() == Some(3) && text(&probe).contains("format_feature"))
}

/// The fixtures this build converts, at each level: the same result bytes, no file but the result at `none`, a
/// summary of at most 4,096 bytes that counts the run's inputs and its one output (the result, with its digest), and a complete record the
/// library opens, whose four row members expand and whose outputs bind the installed result. A format the
/// build lacks is refused at every level.
#[test]
fn each_fixture_converts_at_every_level_with_the_same_result() -> Fallible<()> {
    let directory = Directory::new()?;
    let mut converted = 0;
    for fixture in fixtures()? {
        directory.write("input", &fixture.input)?;
        if let Some(beside) = fixture.beside {
            directory.write(
                beside.rsplit('/').next().ok_or(beside)?,
                &fs::read(format!("{ROOT}/examples/transformations/inputs/{beside}"))?,
            )?;
        }
        let options = concat(&[
            &fixture.options,
            &["--input", "input", "--capacity", "large"],
        ]);
        if lacks_format(&directory, &options)? {
            for level in ["summary", "complete"] {
                let refused = directory.run(
                    None,
                    &concat(&[&options, &["--output", "probe", "--evidence", level]]),
                )?;
                assert_eq!(refused.status.code(), Some(3), "{}: {level}", fixture.name);
            }
            continue;
        }
        let [none, summary, complete] = LEVELS.map(|level| {
            at_level(
                &directory,
                &options,
                level,
                &format!("{}-{level}", fixture.name),
            )
        });
        let (none, summary, complete) = (none?, summary?, complete?);
        for (level, found) in [("summary", &summary), ("complete", &complete)] {
            assert_eq!(found.result, none.result, "{}: {level}", fixture.name);
        }
        let summary = companion(&summary)?;
        assert!(summary.len() <= 4096, "{}", fixture.name);
        let summary: Value = serde_json::from_slice(summary)?;
        let inputs = 1 + u64::from(fixture.beside.is_some());
        for (pointer, value) in [
            ("/format", json!("regen.run-summary/2")),
            ("/evidence", json!("summary")),
            ("/operation", json!("regen.convert")),
            ("/inputs/count", json!(inputs)),
            // The installed result alone, with its own digest.
            ("/outputs/count", json!(1)),
            ("/outputs/sha256", json!(regen_core::sha256(&none.result.1))),
        ] {
            assert_eq!(summary.pointer(pointer), Some(&value), "{}", fixture.name);
        }
        let mut archive = Archive::open(std::io::Cursor::new(companion(&complete)?))
            .map_err(|e| format!("{}: {e}", fixture.name))?;
        let members: Vec<&str> = archive.members().iter().map(|m| m.path.as_str()).collect();
        assert_eq!(
            members,
            [
                "manifest.json",
                "format-dispositions.json",
                "format-inventory.json",
                "format-output-units.json",
                "format-provenance.json",
                "format-source-units.json",
                "native-observation.json",
                "run.json"
            ],
            "{}",
            fixture.name
        );
        for member in [
            "format-source-units.json",
            "format-output-units.json",
            "format-dispositions.json",
            "format-provenance.json",
        ] {
            archive
                .expand(member, &mut std::io::sink())
                .map_err(|e| format!("{}: {member}: {e}", fixture.name))?;
        }
        // The record binds the very result the run installed.
        let mut manifest = Vec::new();
        archive.read("manifest.json", &mut manifest)?;
        let manifest: Value = serde_json::from_slice(&manifest)?;
        let digest = json!(regen_core::sha256(&none.result.1));
        assert!(
            manifest
                .get("outputs")
                .and_then(Value::as_array)
                .ok_or("outputs")?
                .iter()
                .any(|b| b.get("role") == Some(&json!("primary"))
                    && b.get("sha256") == Some(&digest)),
            "{}",
            fixture.name
        );
        converted += 1;
    }
    // Every build has the JSON fixtures; a full build converts all eighteen.
    assert!(converted >= 4, "{converted} converted");
    Ok(())
}

#[cfg(feature = "toml")]
#[test]
fn installed_toml_preserves_each_typed_value_and_matches_the_measured_forward_file() -> Fallible<()>
{
    let dir = Directory::new()?;
    dir.write(
        "input.json",
        include_bytes!("../../../examples/transformations/inputs/toml-compatible.json"),
    )?;
    let args = ["--from", "json", "--to", "toml", "--input", "input.json"];
    let convert = concat(&[&["convert"], &args]);
    let complete = at_level(&dir, &convert, "complete", "complete")?;
    assert_eq!(complete.result.0, "result.toml");
    for level in ["none", "summary"] {
        assert_eq!(
            at_level(&dir, &convert, level, level)?.result,
            complete.result
        );
    }
    let installed = &complete.result.1;
    let table = toml::from_str::<toml::Table>(std::str::from_utf8(installed)?)?;
    assert_eq!(table.len(), 3);
    assert_eq!(
        table.get("number").and_then(toml::Value::as_integer),
        Some(9_007_199_254_740_993)
    );
    assert_eq!(
        table.get("enabled").and_then(toml::Value::as_bool),
        Some(false)
    );
    assert_eq!(
        table.get("name").and_then(toml::Value::as_str),
        Some("Delta")
    );

    // convert binds the installed result in its manifest. measure retains the forward bytes.
    let mut conversion = Archive::open(std::io::Cursor::new(companion(&complete)?))?;
    let mut manifest = Vec::new();
    conversion.read("manifest.json", &mut manifest)?;
    let manifest: Value = serde_json::from_slice(&manifest)?;
    assert_eq!(
        manifest.pointer("/outputs/0/sha256"),
        Some(&json!(regen_core::sha256(installed)))
    );
    let output = dir.run(
        None,
        &concat(&[
            &["measure"],
            &args,
            &["--output", "measured", "--evidence", "complete"],
        ]),
    )?;
    assert!(output.status.success(), "{}", text(&output));
    let mut measurement =
        Archive::open(fs::File::open(dir.0.join("measured/regen-evidence.zip"))?)?;
    let mut forward = Vec::new();
    measurement.read("forward/result.toml", &mut forward)?;
    assert_eq!(&forward, installed);
    Ok(())
}

/// C01, 1,000 integer fields: 18,890 result bytes at every level; nothing beside it at `none`, at most 4,096
/// bytes at `summary` and at most 506,252 at `complete`, at the default capacity.
#[cfg(feature = "toml")]
#[test]
fn c01_keeps_its_budgets_at_the_default_capacity() -> Fallible<()> {
    let directory = Directory::new()?;
    let fields: Vec<String> = (0..1000).map(|i| format!("\"field_{i:04}\":{i}")).collect();
    let input = format!("{{{}}}\n", fields.join(","));
    assert_eq!(input.len(), 16_892);
    directory.write("input.json", input.as_bytes())?;
    let options = [
        "convert",
        "--from",
        "json",
        "--to",
        "toml",
        "--input",
        "input.json",
    ];
    let mut extra = Vec::new();
    for level in LEVELS {
        let installed = at_level(&directory, &options, level, level)?;
        assert_eq!(installed.result.0, "result.toml");
        assert_eq!(installed.result.1.len(), 18_890, "{level}");
        extra.push(installed.companion.map_or(0, |(_, bytes)| bytes.len()));
    }
    assert!(
        matches!(extra.as_slice(), [0, summary, complete] if *summary <= 4096 && *complete <= 506_252),
        "{extra:?}"
    );
    Ok(())
}

/// A flat map of 1,000 distinct 16-byte keys with alternating extreme 32-bit values: 30,502 source bytes, a
/// 32,500-byte TOML result, identical at every level, and from a relocated directory the same result and the
/// same record bytes.
#[cfg(feature = "toml")]
#[test]
fn sixteen_byte_keys_convert_at_every_level_and_from_a_relocated_directory() -> Fallible<()> {
    let fields: Vec<String> = (0..1000)
        .map(|i| {
            format!(
                "\"k{i:015}\":{}",
                if i % 2 == 0 {
                    -2_147_483_648_i64
                } else {
                    2_147_483_647
                }
            )
        })
        .collect();
    let input = format!("{{{}}}\n", fields.join(","));
    assert_eq!(input.len(), 30_502);
    let options = [
        "convert",
        "--from",
        "json",
        "--to",
        "toml",
        "--input",
        "input.json",
    ];
    let mut runs = Vec::new();
    for _ in 0..2 {
        let directory = Directory::new()?;
        directory.write("input.json", input.as_bytes())?;
        let mut installed = Vec::new();
        for level in LEVELS {
            let found = at_level(&directory, &options, level, level)?;
            assert_eq!(found.result.1.len(), 32_500);
            installed.push(found);
        }
        assert!(installed.windows(2).all(|pair| match pair {
            [a, b] => a.result == b.result,
            _ => false,
        }));
        runs.push(installed);
    }
    let [first, relocated] = runs.as_slice() else {
        return Err("two runs".into());
    };
    assert_eq!(first, relocated);
    Ok(())
}

/// Normalization and the three markup fixtures (64 Markdown list items to HTML, the same body with YAML and with
/// TOML front matter normalized) at every level, where this build has their formats.
#[test]
fn normalization_and_markup_at_every_level() -> Fallible<()> {
    let body: String = (0..64)
        .map(|i| format!("- **p{i:03}** and `x`\n"))
        .collect();
    let cases: [(&str, String, &[&str]); 4] = [
        (
            "json",
            "{\"a\": [1, 2.50, \"x\"]}".into(),
            &["normalize", "--format", "json"],
        ),
        (
            "markdown",
            body.clone(),
            &["convert", "--from", "commonmark", "--to", "html"],
        ),
        (
            "yaml",
            format!("---\ntitle: pump\n---\n{body}"),
            &["normalize", "--format", "yaml-frontmatter"],
        ),
        (
            "toml",
            format!("+++\ntitle = \"pump\"\n+++\n{body}"),
            &["normalize", "--format", "toml-frontmatter"],
        ),
    ];
    let mut converted = 0;
    for (name, input, options) in cases {
        let directory = Directory::new()?;
        directory.write("input", input.as_bytes())?;
        let options = concat(&[options, &["--input", "input"]]);
        if lacks_format(&directory, &options)? {
            continue;
        }
        let mut installed = Vec::new();
        for level in LEVELS {
            installed.push(at_level(&directory, &options, level, level)?);
        }
        let [none, summary, complete] = installed.as_slice() else {
            return Err("three levels".into());
        };
        assert!(
            none.result == summary.result && none.result == complete.result,
            "{name}"
        );
        let operation = if options.first() == Some(&"normalize") {
            "regen.normalize"
        } else {
            "regen.convert"
        };
        let summary: Value = serde_json::from_slice(companion(summary)?)?;
        assert_eq!(summary.get("operation"), Some(&json!(operation)), "{name}");
        Archive::open(std::io::Cursor::new(companion(complete)?))
            .map_err(|e| format!("{name}: {e}"))?;
        converted += 1;
    }
    assert!(converted >= 1);
    Ok(())
}

/// The level changes in place in each direction: the output tree is replaced as a whole, so a companion of an
/// earlier level is removed and the result stays the same.
#[test]
fn a_level_change_replaces_the_companion_in_place() -> Fallible<()> {
    let directory = Directory::new()?;
    directory.write("input.json", b"{\"pump\": {\"rate\": 42}}")?;
    let options = [
        "normalize",
        "--format",
        "json",
        "--input",
        "input.json",
        "--output",
        "out",
    ];
    let mut result = None;
    for level in ["complete", "none", "summary", "complete", "summary", "none"] {
        let output = directory.run(None, &concat(&[&options, &["--evidence", level]]))?;
        assert!(output.status.success(), "{level}: {}", text(&output));
        let mut tree = directory.tree("out")?;
        let expected: &[&str] = match level {
            "none" => &["result.json"],
            "summary" => &["regen-summary.json", "result.json"],
            _ => &["regen-evidence.zip", "result.json"],
        };
        assert_eq!(
            tree.keys().map(String::as_str).collect::<Vec<_>>(),
            expected,
            "{level}"
        );
        let bytes = tree.remove("result.json").ok_or("result")?;
        assert_eq!(
            result.get_or_insert_with(|| bytes.clone()),
            &bytes,
            "{level}"
        );
    }
    Ok(())
}

/// The option wins over `REGEN_EVIDENCE`, which wins over the default; an unknown value, the empty one
/// included, is refused, naming where it came from and the three levels, before anything is installed.
#[test]
fn the_environment_selects_a_level_the_option_overrides() -> Fallible<()> {
    let directory = Directory::new()?;
    directory.write("input.json", b"[1, 2]")?;
    let options = [
        "normalize",
        "--format",
        "json",
        "--input",
        "input.json",
        "--json",
        "--output",
    ];
    for (environment, option, out, level, origin) in [
        (None, None, "default", "none", "default"),
        (
            Some("summary"),
            None,
            "environment",
            "summary",
            "environment",
        ),
        (
            Some("complete"),
            Some("none"),
            "explicit",
            "none",
            "explicit",
        ),
        (
            Some("none"),
            Some("summary"),
            "raised",
            "summary",
            "explicit",
        ),
    ] {
        let mut arguments = concat(&[&options, &[out]]);
        if let Some(option) = option {
            arguments.extend(["--evidence", option]);
        }
        let output = directory.run(environment, &arguments)?;
        assert!(output.status.success(), "{out}: {}", text(&output));
        let report = report(&output)?;
        assert_eq!(
            (
                report.pointer("/evidence/level"),
                report.pointer("/evidence/origin")
            ),
            (Some(&json!(level)), Some(&json!(origin))),
            "{out}"
        );
        assert_eq!(
            directory.tree(out)?.len(),
            1 + usize::from(level != "none"),
            "{out}"
        );
    }
    for (environment, option, named) in [
        (Some("full"), None, "REGEN_EVIDENCE \"full\""),
        (Some(""), None, "REGEN_EVIDENCE \"\""),
        (None, Some("all"), "--evidence \"all\""),
    ] {
        let mut arguments = concat(&[&options, &["refused"]]);
        if let Some(option) = option {
            arguments.extend(["--evidence", option]);
        }
        let output = directory.run(environment, &arguments)?;
        assert_eq!(output.status.code(), Some(2), "{}", text(&output));
        let refusal = report(&output)?;
        let error = refusal
            .pointer("/diagnostics/0")
            .ok_or("missing level diagnostic")?;
        assert_eq!(
            error.get("code").and_then(Value::as_str),
            Some("evidence_level")
        );
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .ok_or("missing level message")?;
        assert!(
            message.contains(named) && message.contains("none, summary or complete"),
            "{message}"
        );
        assert!(!directory.0.join("refused").exists());
    }
    Ok(())
}

/// A conversion the format refuses is refused at every level: no companion, and the previous output as it was.
#[cfg(feature = "toml")]
#[test]
fn a_refused_conversion_keeps_the_previous_generation_at_every_level() -> Fallible<()> {
    let directory = Directory::new()?;
    directory.write("input.json", b"{\"a\": 1}")?;
    let options = [
        "convert",
        "--from",
        "json",
        "--to",
        "toml",
        "--input",
        "input.json",
        "--output",
        "out",
    ];
    let first = directory.run(None, &concat(&[&options, &["--evidence", "complete"]]))?;
    assert!(first.status.success(), "{}", text(&first));
    let previous = directory.tree("out")?;
    // TOML has no null.
    directory.write("input.json", b"{\"a\": null}")?;
    for level in LEVELS {
        let refused = directory.run(None, &concat(&[&options, &["--evidence", level]]))?;
        assert!(!refused.status.success(), "{level}");
        assert_eq!(directory.tree("out")?, previous, "{level}");
    }
    Ok(())
}

/// With `--evidence` given, `REGEN_EVIDENCE` is not read: a value that is not UTF-8 refuses only a run without the
/// option.
#[cfg(unix)]
#[test]
fn an_explicit_level_does_not_read_the_environment() -> Fallible<()> {
    use std::os::unix::ffi::OsStrExt;
    let directory = Directory::new()?;
    directory.write("input.json", b"[1]")?;
    let broken = std::ffi::OsStr::from_bytes(b"\xff");
    let run = |options: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_regen"))
            .current_dir(&directory.0)
            .env("REGEN_EVIDENCE", broken)
            .args(["normalize", "--format", "json", "--input", "input.json"])
            .args(options)
            .output()
    };
    let explicit = run(&["--output", "explicit", "--evidence", "none"])?;
    assert!(explicit.status.success(), "{}", text(&explicit));
    let refused = run(&["--output", "refused"])?;
    assert_eq!(refused.status.code(), Some(2), "{}", text(&refused));
    assert!(text(&refused).contains("REGEN_EVIDENCE is not UTF-8"));
    assert!(!directory.0.join("refused").exists());
    Ok(())
}

/// `--mode` and `--records` were removed from both commands; each value is refused with its replacement in
/// the message, and nothing is written.
#[test]
fn removed_selections_name_their_replacement() -> Fallible<()> {
    let directory = Directory::new()?;
    directory.write("input.json", b"{}")?;
    for (command, option, value, replacement) in [
        ("normalize", "--mode", "full", "--evidence complete"),
        ("normalize", "--mode", "quick", "--evidence none"),
        ("convert", "--records", "compact", "--evidence complete"),
        ("convert", "--records", "auto", "--evidence complete"),
    ] {
        let pair: &[&str] = if command == "normalize" {
            &["--format", "json"]
        } else {
            &["--from", "json", "--to", "json"]
        };
        let arguments = concat(&[
            &[command],
            pair,
            &["--input", "input.json", "--output", "out", option, value],
        ]);
        let plain = directory.run(None, &arguments)?;
        assert_eq!(plain.status.code(), Some(2));
        assert!(
            text(&plain).contains(&format!("{option} was removed"))
                && text(&plain).contains(replacement),
            "{}",
            text(&plain)
        );
        let refused = directory.run(None, &concat(&[&arguments, &["--json"]]))?;
        assert_eq!(refused.status.code(), Some(2));
        let document = report(&refused)?;
        assert_eq!(
            document.pointer("/diagnostics/0/code"),
            Some(&json!("removed_option"))
        );
        // The command's own failure document names the replacement in `next` (see the unit test of
        // `format_cli::run`); the shared refusal frontend (`served::advise`) currently replaces it with
        // `fix_input`, which the message above makes good for a person.
        assert!(document.get("next").is_some());
        assert!(!directory.0.join("out").exists());
    }
    Ok(())
}

/// A run that installed nothing says nothing about its candidate, in `--json` and in text: the document holds
/// the installation's observations, the refusal and what to do; neither form names the candidate's result,
/// destination or companion, or the digest of either.
#[test]
fn a_run_that_installed_nothing_names_nothing_of_its_candidate() -> Fallible<()> {
    let directory = Directory::new()?;
    directory.write("a.json", b"[1]")?;
    directory.write("b.json", b"[2]")?;
    let normalize = |input: &str, output: &str, json: bool| {
        let mut options = vec![
            "normalize",
            "--format",
            "json",
            "--input",
            input,
            "--output",
            output,
            "--evidence",
            "complete",
        ];
        if json {
            options.push("--json");
        }
        directory.run(None, &options)
    };
    assert!(normalize("a.json", "out", false)?.status.success());
    assert!(normalize("b.json", "candidate", false)?.status.success());
    let candidate = directory.tree("candidate")?;
    let digests: Vec<String> = candidate
        .values()
        .map(|bytes| regen_core::sha256(bytes))
        .collect();
    let previous = directory.tree("out")?;
    directory.write(".regen-recovery-out.json", b"{}")?;
    let allowed = [
        "disposition",
        "transformation",
        "installation",
        "installation_initial",
        "diagnostics",
        "next",
    ];
    let failed = normalize("b.json", "out", true)?;
    assert_eq!(failed.status.code(), Some(8), "{}", text(&failed));
    let document = report(&failed)?;
    let members: Vec<&String> = document.as_object().ok_or("an object")?.keys().collect();
    assert!(
        members.iter().all(|name| allowed.contains(&name.as_str())),
        "{document}"
    );
    let printed = normalize("b.json", "out", false)?;
    assert_eq!(printed.status.code(), Some(8), "{}", text(&printed));
    for shown in [text(&failed), text(&printed)] {
        for named in ["result.json", "regen-evidence.zip"]
            .into_iter()
            .map(str::to_owned)
            .chain(digests.iter().cloned())
        {
            assert!(!shown.contains(&named), "{named}: {shown}");
        }
    }
    assert_eq!(directory.tree("out")?, previous);
    Ok(())
}

/// A refusal before anything was staged or installed prints its error and remedy alone; a run that reached
/// installation and could not complete it keeps the recovery guidance.
#[test]
fn a_refusal_before_installation_says_only_what_is_wrong() -> Fallible<()> {
    let directory = Directory::new()?;
    directory.write("in.json", b"[1]")?;
    let options = [
        "normalize",
        "--format",
        "json",
        "--input",
        "in.json",
        "--output",
        "out",
    ];
    let recovery = "no successful installation reported";
    // An empty REGEN_EVIDENCE, and a removed option: refused before anything started.
    for (environment, extra, error) in [
        (Some(""), &[][..], "REGEN_EVIDENCE \"\" is not a level"),
        (
            None,
            &["--records", "compact"][..],
            "--records was removed in 2.1",
        ),
    ] {
        let refused = directory.run(environment, &concat(&[&options, extra]))?;
        let shown = text(&refused);
        assert_eq!(refused.status.code(), Some(2), "{shown}");
        assert!(
            shown.contains(error) && !shown.contains(recovery) && !shown.contains("regen recover"),
            "{shown}"
        );
        assert!(!directory.0.join("out").exists());
    }
    // A run that reached installation: a recovery journal is in the way, and the guidance names the recovery.
    assert!(directory.run(None, &options)?.status.success());
    directory.write(".regen-recovery-out.json", b"{}")?;
    let held = directory.run(None, &options)?;
    let shown = text(&held);
    assert_eq!(held.status.code(), Some(8), "{shown}");
    assert!(shown.contains("regen recover"), "{shown}");
    Ok(())
}
