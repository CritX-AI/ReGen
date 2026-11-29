// SPDX-License-Identifier: Apache-2.0
//! Explicit retained-fixture consumer; not a provider or qualification authority.
//! Usage: conformance <cases.json> <explicit-fixture-root>.
//! Streams the complete manifest, retains one case, checks exact input/oracle
//! bindings, and never derives expected HTML from the renderer under test.
#[path = "../tests/common/mod.rs"]
mod common;
use regen_core::{Error, NeverCancel, Result, contracts::*};
use regen_formats::Profile;
use serde::{
    Deserialize, Serialize,
    de::{self, DeserializeSeed, IgnoredAny, MapAccess, SeqAccess, Visitor},
};
use std::{
    fmt,
    io::{Read, Write},
    path::{Component, Path},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileBinding {
    path: String,
    bytes: u64,
    sha256: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    id: String,
    #[serde(default)]
    profile: Option<String>,
    #[serde(default)]
    input: Option<FileBinding>,
    #[serde(default)]
    oracle: Option<FileBinding>,
    #[serde(default)]
    expected_disposition: Option<String>,
    #[serde(default, rename = "expected")]
    _expected: Option<IgnoredAny>,
    #[serde(default, rename = "expected_dimensions")]
    _dimensions: Option<IgnoredAny>,
    #[serde(default, rename = "purpose")]
    _purpose: Option<IgnoredAny>,
    #[serde(default, rename = "result")]
    _result: Option<IgnoredAny>,
    #[serde(default, rename = "source")]
    _source: Option<IgnoredAny>,
    #[serde(default, rename = "stimulus")]
    _stimulus: Option<IgnoredAny>,
}
#[derive(Serialize)]
struct Observation<'a> {
    case_id: &'a str,
    profile: &'a str,
    input_sha256: &'a str,
    expected_disposition: &'a str,
    actual_disposition: Disposition,
    format_expectation_match: bool,
    original_leaf_bytes: u64,
    source_unit_count: u64,
    serializer_disposition: Option<Disposition>,
    correlated_normalized_relation: Option<bool>,
    independent_expected_html: Option<bool>,
    normalized_expected_html: Option<bool>,
    error_code: Option<&'a str>,
}
fn main() {
    if let Err(error) = run() {
        eprintln!("{}: {}", error.code, error.message);
        std::process::exit(1);
    }
}
fn read(path: &Path, maximum: u64) -> Result<Vec<u8>> {
    let file =
        std::fs::File::open(path).map_err(|e| Error::invalid("fixture_open", e.to_string()))?;
    let mut bytes = Vec::new();
    file.take(maximum + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| Error::invalid("fixture_read", e.to_string()))?;
    if bytes.len() as u64 > maximum {
        return Err(Error::limit("fixture bytes"));
    }
    Ok(bytes)
}
fn artifact(root: &Path, node: &FileBinding, limits: &Limits) -> Result<Vec<u8>> {
    if node.bytes > limits.stream_bytes || !regen_core::valid_digest(&node.sha256) {
        return Err(Error::invalid(
            "fixture_binding",
            "invalid artifact length/digest",
        ));
    }
    if node.bytes > limits.memory_bytes / 8 {
        return Err(Error::limit("fixture artifact memory admission"));
    }
    if !Path::new(&node.path)
        .components()
        .all(|component| matches!(component, Component::Normal(_)))
    {
        return Err(Error::invalid(
            "fixture_path",
            "manifest path must be explicit relative components",
        ));
    }
    let bytes = read(&root.join(&node.path), node.bytes)?;
    if bytes.len() as u64 != node.bytes || regen_core::sha256(&bytes) != node.sha256 {
        return Err(Error::invalid(
            "fixture_identity",
            "retained input/oracle differs from its predeclared binding",
        ));
    }
    Ok(bytes)
}
fn selected(id: &str, case_id: &str) -> Result<Option<Profile>> {
    Ok(Some(match id {
        "json-rfc8259-unique-utf8" => Profile::Json,
        "yaml12-core-single-string-keys" => Profile::Yaml,
        "toml11" => Profile::Toml,
        "jsonl-utf8-any-value" => Profile::Jsonl,
        "commonmark0312" => Profile::CommonMark,
        // Fixed CASE configurations, selected before source is read. Unknown
        // cases require their own explicit configuration, never content guesses.
        "commonmark0312-frontmatter" => match case_id {
            "GRAM-commonmark0312-frontmatter-toml" => Profile::TomlFrontmatter,
            "GRAM-commonmark0312-frontmatter-yaml"
            | "GRAM-commonmark0312-frontmatter-unterminated"
            | "GRAM-commonmark0312-frontmatter-empty" => Profile::YamlFrontmatter,
            _ => {
                return Err(Error::missing(
                    "frontmatter case lacks independently selected YAML/TOML configuration",
                ));
            }
        },
        _ => return Ok(None),
    }))
}
struct Runner<'a> {
    root: &'a Path,
    limits: Limits,
    output: &'a mut dyn Write,
    selected: u64,
    mismatches: u64,
    unrelated: u64,
}
impl Runner<'_> {
    fn case(&mut self, case: Case) -> Result<()> {
        let Some(profile_id) = case.profile.as_deref() else {
            self.unrelated += 1;
            return Ok(());
        };
        let Some(profile) = selected(profile_id, &case.id)? else {
            self.unrelated += 1;
            return Ok(());
        };
        self.selected += 1;
        let input = case
            .input
            .as_ref()
            .ok_or_else(|| Error::missing("selected case lacks input binding"))?;
        let bytes = artifact(self.root, input, &self.limits)?;
        let expected = case
            .expected_disposition
            .as_deref()
            .ok_or_else(|| Error::missing("selected case lacks expected disposition"))?;
        let mut end = 0u64;
        let mut units = 0u64;
        let extracted = regen_formats::source_units(
            profile,
            &bytes,
            "fixture-input",
            &self.limits,
            &NeverCancel,
            |unit| {
                units += 1;
                if *unit.universe == Universe::LexicalTrivia {
                    let span = unit.span.ok_or_else(|| {
                        Error::invalid("fixture_leaf", "lexical leaf lacks original interval")
                    })?;
                    if span.start != end
                        || span.end < span.start
                        || (span.start == span.end && !bytes.is_empty())
                    {
                        return Err(Error::invalid(
                            "fixture_partition",
                            "original leaves are not a nonoverlapping partition",
                        ));
                    }
                    end = span.end;
                }
                Ok(())
            },
        );
        let actual = extracted
            .as_ref()
            .err()
            .map_or(Disposition::Completed, |error| error.disposition);
        let format_match = matches!(
            (expected, actual),
            ("completed", Disposition::Completed)
                | ("invalid_input", Disposition::InvalidInput)
                | ("unsupported", Disposition::Unsupported)
                | ("limit_exceeded", Disposition::LimitExceeded)
                | (
                    "implementation_defined",
                    Disposition::Completed | Disposition::InvalidInput
                )
        );
        let mut error = extracted.err();
        let mut serializer_disposition = None;
        let mut relation = None;
        let mut independent_html = None;
        let mut normalized_html = None;
        if actual == Disposition::Completed {
            if end != bytes.len() as u64 {
                return Err(Error::invalid(
                    "fixture_partition",
                    "source interval was not fully inventoried",
                ));
            }
            match regen_formats::serialize(
                profile,
                &bytes,
                &self.limits,
                &NeverCancel,
                bytes.ends_with(b"\n"),
            ) {
                Ok(output) => {
                    serializer_disposition = Some(Disposition::Completed);
                    match regen_formats::compare(
                        profile,
                        &bytes,
                        &output,
                        &common::policy(),
                        &self.limits,
                        &NeverCancel,
                    ) {
                        Ok(equal) => relation = Some(equal),
                        Err(value) => {
                            serializer_disposition = Some(value.disposition);
                            error = Some(value);
                        }
                    }
                    if let Some(oracle) = &case.oracle {
                        let expected_html = artifact(self.root, oracle, &self.limits)?;
                        independent_html = Some(
                            regen_formats::render_markdown(
                                profile,
                                &bytes,
                                &self.limits,
                                &NeverCancel,
                            )? == expected_html,
                        );
                        normalized_html = Some(
                            regen_formats::render_markdown(
                                profile,
                                &output,
                                &self.limits,
                                &NeverCancel,
                            )? == expected_html,
                        );
                    }
                }
                Err(value) => {
                    serializer_disposition = Some(value.disposition);
                    error = Some(value);
                }
            }
        }
        if !format_match
            || relation == Some(false)
            || independent_html == Some(false)
            || normalized_html == Some(false)
            || (actual == Disposition::Completed
                && serializer_disposition != Some(Disposition::Completed))
        {
            self.mismatches += 1;
        }
        serde_json::to_writer(
            &mut self.output,
            &Observation {
                case_id: &case.id,
                profile: profile.id(),
                input_sha256: &input.sha256,
                expected_disposition: expected,
                actual_disposition: actual,
                format_expectation_match: format_match,
                original_leaf_bytes: end,
                source_unit_count: units,
                serializer_disposition,
                correlated_normalized_relation: relation,
                independent_expected_html: independent_html,
                normalized_expected_html: normalized_html,
                error_code: error.as_ref().map(|error| error.code),
            },
        )
        .map_err(|e| Error::invalid("fixture_report", e.to_string()))?;
        self.output
            .write_all(b"\n")
            .map_err(|e| Error::invalid("fixture_report", e.to_string()))?;
        Ok(())
    }
}
struct Cases<'a, 'b>(&'a mut Runner<'b>);
impl<'de> DeserializeSeed<'de> for Cases<'_, '_> {
    type Value = ();
    fn deserialize<D: de::Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> std::result::Result<(), D::Error> {
        deserializer.deserialize_seq(self)
    }
}
impl<'de> Visitor<'de> for Cases<'_, '_> {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("complete retained case sequence")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> std::result::Result<(), A::Error> {
        while let Some(case) = sequence.next_element::<Case>()? {
            self.0.case(case).map_err(de::Error::custom)?;
        }
        Ok(())
    }
}
struct Manifest<'a, 'b>(&'a mut Runner<'b>);
impl<'de> DeserializeSeed<'de> for Manifest<'_, '_> {
    type Value = ();
    fn deserialize<D: de::Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> std::result::Result<(), D::Error> {
        deserializer.deserialize_map(self)
    }
}
impl<'de> Visitor<'de> for Manifest<'_, '_> {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("closed retained case manifest")
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> std::result::Result<(), A::Error> {
        let mut seen = [false; 4];
        while let Some(key) = map.next_key::<String>()? {
            let index = match key.as_str() {
                "format" => 0,
                "cases" => 1,
                "actual_results" => 2,
                "case_matching" => 3,
                _ => {
                    return Err(de::Error::unknown_field(
                        &key,
                        &["format", "cases", "actual_results", "case_matching"],
                    ));
                }
            };
            if std::mem::replace(&mut seen[index], true) {
                return Err(de::Error::custom("duplicate manifest field"));
            }
            match index {
                0 => {
                    if map.next_value::<String>()? != "regen.case-manifest/1" {
                        return Err(de::Error::custom("wrong retained manifest format"));
                    }
                }
                1 => map.next_value_seed(Cases(&mut *self.0))?,
                _ => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        if !seen[0] || !seen[1] {
            return Err(de::Error::custom("missing retained manifest format/cases"));
        }
        Ok(())
    }
}
fn run() -> Result<()> {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len() != 3 {
        return Err(Error::invalid(
            "arguments",
            "usage: conformance <cases.json> <explicit-fixture-root>",
        ));
    }
    let limits = Limits::bounded();
    let file = std::fs::File::open(Path::new(&args[1]))
        .map_err(|e| Error::invalid("fixture_open", e.to_string()))?;
    let mut input = std::io::BufReader::new(file.take(limits.memory_bytes / 4 + 1));
    let stdout = std::io::stdout();
    let mut output = stdout.lock();
    let mut runner = Runner {
        root: Path::new(&args[2]),
        limits,
        output: &mut output,
        selected: 0,
        mismatches: 0,
        unrelated: 0,
    };
    let mut deserializer = serde_json::Deserializer::from_reader(&mut input);
    Manifest(&mut runner)
        .deserialize(&mut deserializer)
        .map_err(|e| Error::invalid("fixture_manifest", e.to_string()))?;
    deserializer
        .end()
        .map_err(|e| Error::invalid("fixture_manifest", e.to_string()))?;
    if input.get_ref().limit() == 0 {
        return Err(Error::limit("retained case manifest bytes"));
    }
    writeln!(runner.output, "{{\"selected_cases\":{},\"unrelated_cases\":{},\"mismatches\":{},\"qualification\":\"not_established\"}}", runner.selected, runner.unrelated, runner.mismatches).map_err(|e| Error::invalid("fixture_report", e.to_string()))?;
    if runner.selected == 0 || runner.mismatches != 0 {
        return Err(Error::invalid(
            "fixture_mismatch",
            "empty/mismatching retained consumer corpus; no qualification established",
        ));
    }
    Ok(())
}
