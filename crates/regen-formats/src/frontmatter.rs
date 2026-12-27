// SPDX-License-Identifier: Apache-2.0
//! Deterministic two-way conversions for `yaml-frontmatter` and `toml-frontmatter`:
//! cross-frontmatter (`yaml-frontmatter <-> toml-frontmatter`, preserving the CommonMark body
//! byte-for-byte) and structured JSON projection (`{"frontmatter": <object>, "body": "<markdown>"}`).

use crate::{
    Profile,
    rules::Adapter,
    source::{check_cancel, unsupported},
};
#[cfg(any(feature = "yaml", feature = "toml"))]
use crate::{
    markdown::{self, Frontmatter},
    rules::{Effect, HeldBy, RoundTrip, Rule, SPELLING, value},
    source::{Budget, append},
};
#[cfg(any(feature = "yaml", feature = "toml"))]
use regen_core::Error;
use regen_core::{Cancellation, Result, contracts::Limits};

#[cfg(any(feature = "yaml", feature = "toml"))]
const HELD: &[HeldBy] = &[HeldBy {
    test: "frontmatter_bidirectional_conversions_and_refusals",
    file: "crates/regen-formats/src/frontmatter.rs",
    corpus: "YAML and TOML frontmatter CommonMark documents and JSON projections",
}];

#[cfg(any(feature = "yaml", feature = "toml"))]
const fn refuse(code: &'static str, when: &'static str) -> Rule {
    Rule {
        universe: "typed_values",
        source: None,
        when,
        effect: Effect::Refused { code },
    }
}

#[cfg(all(feature = "yaml", feature = "toml"))]
pub const YAML_TO_TOML_FM: Adapter = Adapter {
    id: "yaml-frontmatter-to-toml-frontmatter",
    source: Profile::YamlFrontmatter,
    target: Profile::TomlFrontmatter,
    rules: &[
        value(&[], &[]),
        SPELLING[0],
        SPELLING[1],
        SPELLING[2],
        refuse("frontmatter_*", "missing or non-mapping header"),
        refuse("yaml_toml_*", "unrepresentable YAML value"),
    ],
    round_trip: Some(RoundTrip {
        inverse: "toml-frontmatter-to-yaml-frontmatter",
        preformatted: "document-values",
        otherwise: "document-values",
        except: "YAML non-decimal integers, -0 or non-canonical floats normalize through TOML.",
    }),
    held_by: HELD,
};

#[cfg(all(feature = "yaml", feature = "toml"))]
pub const TOML_TO_YAML_FM: Adapter = Adapter {
    id: "toml-frontmatter-to-yaml-frontmatter",
    source: Profile::TomlFrontmatter,
    target: Profile::YamlFrontmatter,
    rules: &[
        value(&[], &[]),
        SPELLING[0],
        SPELLING[1],
        SPELLING[2],
        refuse("frontmatter_*", "missing header block"),
        refuse("toml_yaml_*", "TOML datetime or -nan"),
    ],
    round_trip: Some(RoundTrip {
        inverse: "yaml-frontmatter-to-toml-frontmatter",
        preformatted: "document-values",
        otherwise: "document-values",
        except: "TOML radix integers, underscores or + signs normalize through YAML.",
    }),
    held_by: HELD,
};

#[cfg(feature = "yaml")]
pub const YAML_FM_TO_JSON: Adapter = Adapter {
    id: "yaml-frontmatter-to-json-checked",
    source: Profile::YamlFrontmatter,
    target: Profile::Json,
    rules: &[
        value(&[], &[]),
        SPELLING[0],
        SPELLING[1],
        SPELLING[2],
        refuse("frontmatter_*", "missing or non-mapping header"),
        refuse("yaml_json_*", "non-JSON YAML scalar"),
    ],
    round_trip: Some(RoundTrip {
        inverse: "json-to-yaml-frontmatter-checked",
        preformatted: "document-values",
        otherwise: "document-values",
        except: "YAML non-decimal integer or float spellings normalize through JSON.",
    }),
    held_by: HELD,
};

#[cfg(feature = "yaml")]
pub const JSON_TO_YAML_FM: Adapter = Adapter {
    id: "json-to-yaml-frontmatter-checked",
    source: Profile::Json,
    target: Profile::YamlFrontmatter,
    rules: &[
        value(&[], &[]),
        SPELLING[0],
        SPELLING[1],
        SPELLING[2],
        refuse("frontmatter_*", "invalid frontmatter JSON shape"),
    ],
    round_trip: Some(RoundTrip {
        inverse: "yaml-frontmatter-to-json-checked",
        preformatted: "bytes",
        otherwise: "json-values",
        except: "",
    }),
    held_by: HELD,
};

#[cfg(feature = "toml")]
pub const TOML_FM_TO_JSON: Adapter = Adapter {
    id: "toml-frontmatter-to-json-checked",
    source: Profile::TomlFrontmatter,
    target: Profile::Json,
    rules: &[
        value(&[], &[]),
        SPELLING[0],
        SPELLING[1],
        SPELLING[2],
        refuse("frontmatter_*", "missing header block"),
        refuse("toml_json_*", "TOML datetime or nonfinite"),
    ],
    round_trip: Some(RoundTrip {
        inverse: "json-to-toml-frontmatter-checked",
        preformatted: "document-values",
        otherwise: "document-values",
        except: "",
    }),
    held_by: HELD,
};

#[cfg(feature = "toml")]
pub const JSON_TO_TOML_FM: Adapter = Adapter {
    id: "json-to-toml-frontmatter-checked",
    source: Profile::Json,
    target: Profile::TomlFrontmatter,
    rules: &[
        value(&[], &[]),
        SPELLING[0],
        SPELLING[1],
        SPELLING[2],
        refuse("frontmatter_*", "invalid frontmatter JSON shape"),
        refuse("json_toml_*", "null or out-of-range integer"),
    ],
    round_trip: Some(RoundTrip {
        inverse: "toml-frontmatter-to-json-checked",
        preformatted: "bytes",
        otherwise: "json-values",
        except: "an integer written -0 in frontmatter returns as 0",
    }),
    held_by: HELD,
};

pub fn tables() -> Vec<&'static Adapter> {
    vec![
        #[cfg(all(feature = "yaml", feature = "toml"))]
        &YAML_TO_TOML_FM,
        #[cfg(all(feature = "yaml", feature = "toml"))]
        &TOML_TO_YAML_FM,
        #[cfg(feature = "yaml")]
        &YAML_FM_TO_JSON,
        #[cfg(feature = "yaml")]
        &JSON_TO_YAML_FM,
        #[cfg(feature = "toml")]
        &TOML_FM_TO_JSON,
        #[cfg(feature = "toml")]
        &JSON_TO_TOML_FM,
    ]
}

#[cfg(any(feature = "yaml", feature = "toml"))]
fn maximum_output(limits: &Limits, budget: &Budget<'_>) -> u64 {
    limits
        .output_bytes
        .min(limits.memory_bytes.saturating_sub(budget.charged()))
}

#[cfg(any(feature = "yaml", feature = "toml"))]
fn assemble_document(
    delimiter: &[u8; 3],
    metadata: &[u8],
    body: &[u8],
    limits: &Limits,
    budget: &mut Budget<'_>,
) -> Result<Vec<u8>> {
    let maximum = maximum_output(limits, budget);
    let mut out = Vec::new();
    append(&mut out, delimiter, maximum)?;
    append(&mut out, b"\n", maximum)?;
    if !metadata.is_empty() {
        append(&mut out, metadata, maximum)?;
        if !metadata.ends_with(b"\n") {
            append(&mut out, b"\n", maximum)?;
        }
    }
    append(&mut out, delimiter, maximum)?;
    append(&mut out, b"\n", maximum)?;
    append(&mut out, body, maximum)?;
    budget.charge_named(out.capacity(), "frontmatter conversion output")?;
    Ok(out)
}

#[cfg(any(feature = "yaml", feature = "toml"))]
fn assemble_json(
    frontmatter_json: &[u8],
    body: &str,
    limits: &Limits,
    budget: &mut Budget<'_>,
) -> Result<Vec<u8>> {
    let maximum = maximum_output(limits, budget);
    let mut out = Vec::new();
    append(&mut out, b"{\"frontmatter\":", maximum)?;
    append(&mut out, frontmatter_json, maximum)?;
    append(&mut out, b",\"body\":", maximum)?;
    crate::json::write_string(&mut out, body, maximum)?;
    append(&mut out, b"}", maximum)?;
    budget.charge_named(out.capacity(), "frontmatter JSON output")?;
    Ok(out)
}

pub fn convert(
    mode: &str,
    source: Profile,
    target: Profile,
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    const MESSAGE: &str = "frontmatter conversion requires the matching yaml or toml feature";
    check_cancel(cancel)?;
    #[cfg(not(any(feature = "yaml", feature = "toml")))]
    {
        let _ = (mode, source, target, bytes, limits);
        Err(unsupported("conversion_profile", MESSAGE, 0))
    }
    #[cfg(any(feature = "yaml", feature = "toml"))]
    match (mode, source, target) {
        #[cfg(all(feature = "yaml", feature = "toml"))]
        (
            "yaml-frontmatter-to-toml-frontmatter",
            Profile::YamlFrontmatter,
            Profile::TomlFrontmatter,
        ) => {
            markdown::check(bytes, Frontmatter::Yaml, limits, cancel)?;
            let Some(delimiters) = markdown::partition(bytes, Frontmatter::Yaml)? else {
                return Err(unsupported(
                    "frontmatter_missing",
                    "supply a YAML frontmatter block delimited by ---",
                    0,
                ));
            };
            let mut budget = Budget::new(limits, cancel, bytes.len() as u64)?;
            let meta_bytes = bytes.get(delimiters.metadata.clone()).unwrap_or_default();
            let yaml_doc = crate::yaml::Document::parse_with_cancel(meta_bytes, limits, cancel)
                .map_err(|mut e| {
                    e.offset = e.offset.map(|n| n + delimiters.metadata.start as u64);
                    e
                })?;
            if !matches!(
                yaml_doc.nodes().get(yaml_doc.root_index()).map(|n| &n.kind),
                Some(crate::yaml::Kind::Mapping(_))
            ) {
                return Err(unsupported(
                    "frontmatter_object",
                    "supply a YAML mapping in frontmatter",
                    delimiters.metadata.start,
                ));
            }
            let toml_bytes = yaml_doc.to_toml_checked(limits, cancel)?;
            let body = bytes.get(delimiters.closing.end..).unwrap_or_default();
            assemble_document(b"+++", &toml_bytes, body, limits, &mut budget)
        }
        #[cfg(all(feature = "yaml", feature = "toml"))]
        (
            "toml-frontmatter-to-yaml-frontmatter",
            Profile::TomlFrontmatter,
            Profile::YamlFrontmatter,
        ) => {
            markdown::check(bytes, Frontmatter::Toml, limits, cancel)?;
            let Some(delimiters) = markdown::partition(bytes, Frontmatter::Toml)? else {
                return Err(unsupported(
                    "frontmatter_missing",
                    "supply a TOML frontmatter block delimited by +++",
                    0,
                ));
            };
            let mut budget = Budget::new(limits, cancel, bytes.len() as u64)?;
            let meta_bytes = bytes.get(delimiters.metadata.clone()).unwrap_or_default();
            let toml_doc = crate::toml::Document::parse_with_cancel(meta_bytes, limits, cancel)
                .map_err(|mut e| {
                    e.offset = e.offset.map(|n| n + delimiters.metadata.start as u64);
                    e
                })?;
            let yaml_bytes = toml_doc.to_yaml_checked(limits, cancel)?;
            let body = bytes.get(delimiters.closing.end..).unwrap_or_default();
            assemble_document(b"---", &yaml_bytes, body, limits, &mut budget)
        }
        #[cfg(feature = "yaml")]
        ("yaml-frontmatter-to-json-checked", Profile::YamlFrontmatter, Profile::Json) => {
            markdown::check(bytes, Frontmatter::Yaml, limits, cancel)?;
            let Some(delimiters) = markdown::partition(bytes, Frontmatter::Yaml)? else {
                return Err(unsupported(
                    "frontmatter_missing",
                    "supply a YAML frontmatter block delimited by ---",
                    0,
                ));
            };
            let mut budget = Budget::new(limits, cancel, bytes.len() as u64)?;
            let meta_bytes = bytes.get(delimiters.metadata.clone()).unwrap_or_default();
            let yaml_doc = crate::yaml::Document::parse_with_cancel(meta_bytes, limits, cancel)
                .map_err(|mut e| {
                    e.offset = e.offset.map(|n| n + delimiters.metadata.start as u64);
                    e
                })?;
            if !matches!(
                yaml_doc.nodes().get(yaml_doc.root_index()).map(|n| &n.kind),
                Some(crate::yaml::Kind::Mapping(_))
            ) {
                return Err(unsupported(
                    "frontmatter_object",
                    "supply a YAML mapping in frontmatter",
                    delimiters.metadata.start,
                ));
            }
            let mut fm_json = yaml_doc.to_json_checked(limits, cancel)?;
            if fm_json.last() == Some(&b'\n') {
                fm_json.pop();
            }
            let body = std::str::from_utf8(bytes.get(delimiters.closing.end..).unwrap_or_default())
                .map_err(|e| {
                    Error::invalid("utf8", "malformed UTF-8 in CommonMark body")
                        .at(delimiters.closing.end + e.valid_up_to())
                })?;
            assemble_json(&fm_json, body, limits, &mut budget)
        }
        #[cfg(feature = "toml")]
        ("toml-frontmatter-to-json-checked", Profile::TomlFrontmatter, Profile::Json) => {
            markdown::check(bytes, Frontmatter::Toml, limits, cancel)?;
            let Some(delimiters) = markdown::partition(bytes, Frontmatter::Toml)? else {
                return Err(unsupported(
                    "frontmatter_missing",
                    "supply a TOML frontmatter block delimited by +++",
                    0,
                ));
            };
            let mut budget = Budget::new(limits, cancel, bytes.len() as u64)?;
            let meta_bytes = bytes.get(delimiters.metadata.clone()).unwrap_or_default();
            let toml_doc = crate::toml::Document::parse_with_cancel(meta_bytes, limits, cancel)
                .map_err(|mut e| {
                    e.offset = e.offset.map(|n| n + delimiters.metadata.start as u64);
                    e
                })?;
            let mut fm_json = toml_doc.to_json_checked(limits, cancel)?;
            if fm_json.last() == Some(&b'\n') {
                fm_json.pop();
            }
            let body = std::str::from_utf8(bytes.get(delimiters.closing.end..).unwrap_or_default())
                .map_err(|e| {
                    Error::invalid("utf8", "malformed UTF-8 in CommonMark body")
                        .at(delimiters.closing.end + e.valid_up_to())
                })?;
            assemble_json(&fm_json, body, limits, &mut budget)
        }
        #[cfg(feature = "yaml")]
        ("json-to-yaml-frontmatter-checked", Profile::Json, Profile::YamlFrontmatter) => {
            json_to_frontmatter(bytes, false, limits, cancel)
        }
        #[cfg(feature = "toml")]
        ("json-to-toml-frontmatter-checked", Profile::Json, Profile::TomlFrontmatter) => {
            json_to_frontmatter(bytes, true, limits, cancel)
        }
        _ => Err(unsupported("conversion_profile", MESSAGE, 0)),
    }
}

#[cfg(any(feature = "yaml", feature = "toml"))]
fn json_to_frontmatter(
    bytes: &[u8],
    to_toml: bool,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    use crate::json::{Document, Kind, Value};
    let doc = Document::parse_with_cancel(bytes, limits, cancel)?;
    let mut budget = Budget::new(
        limits,
        cancel,
        (bytes.len() as u64).saturating_add(doc.storage_bytes()),
    )?;
    let root = doc.root();
    let Kind::Object(members) = &root.kind else {
        return Err(unsupported(
            "frontmatter_root",
            "supply a JSON object with frontmatter and body members",
            root.span.start,
        ));
    };
    if members
        .iter()
        .any(|m| !matches!(m.key.as_ref(), "frontmatter" | "body"))
        || members.len() != 2
    {
        return Err(unsupported(
            "frontmatter_shape",
            "supply a closed JSON object with frontmatter and body members",
            root.span.start,
        ));
    }
    let fm_node = root.field("frontmatter").map_err(|_| {
        unsupported(
            "frontmatter_shape",
            "missing frontmatter member",
            root.span.start,
        )
    })?;
    let body_node = root
        .field("body")
        .map_err(|_| unsupported("frontmatter_shape", "missing body member", root.span.start))?;
    if !matches!(fm_node.kind, Kind::Object(_)) {
        return Err(unsupported(
            "frontmatter_object",
            "supply a JSON object for frontmatter",
            fm_node.span.start,
        ));
    }
    let Kind::String(body) = &body_node.kind else {
        return Err(unsupported(
            "frontmatter_body",
            "supply a JSON string for body",
            body_node.span.start,
        ));
    };
    markdown::check(body.as_bytes(), Frontmatter::None, limits, cancel)?;
    let max_fm = maximum_output(limits, &budget);
    let mut fm_json = Vec::new();
    Value::Source(fm_node).write_json(&mut fm_json, max_fm)?;
    let fm_doc = Document::parse_with_cancel(&fm_json, limits, cancel)?;
    if to_toml {
        #[cfg(feature = "toml")]
        {
            let toml_bytes = crate::toml::from_json_checked(&fm_doc, limits, cancel)?;
            return assemble_document(b"+++", &toml_bytes, body.as_bytes(), limits, &mut budget);
        }
        #[cfg(not(feature = "toml"))]
        return Err(unsupported(
            "toml_feature",
            "TOML frontmatter is not installed",
            0,
        ));
    }
    #[cfg(feature = "yaml")]
    {
        let meta = if matches!(&fm_node.kind, Kind::Object(m) if m.is_empty()) {
            b"{}\n".to_vec()
        } else {
            crate::yaml::from_json_checked(&fm_doc, limits, cancel)?
        };
        assemble_document(b"---", &meta, body.as_bytes(), limits, &mut budget)
    }
    #[cfg(not(feature = "yaml"))]
    Err(unsupported(
        "yaml_feature",
        "YAML frontmatter is not installed",
        0,
    ))
}

#[cfg(all(test, feature = "yaml", feature = "toml"))]
mod tests {
    use super::*;
    use regen_core::NeverCancel;

    #[test]
    fn frontmatter_bidirectional_conversions_and_refusals() -> Result<()> {
        let limits = Limits::bounded();
        let yaml_src = b"---\ntitle: \"Guide\"\nweight: 3\n---\n# Section\n\nKeep *exact* [body](ref) lines.\n";
        let toml_out = convert(
            "yaml-frontmatter-to-toml-frontmatter",
            Profile::YamlFrontmatter,
            Profile::TomlFrontmatter,
            yaml_src,
            &limits,
            &NeverCancel,
        )?;
        assert!(toml_out.starts_with(b"+++\n"));
        assert!(toml_out.ends_with(b"+++\n# Section\n\nKeep *exact* [body](ref) lines.\n"));
        let yaml_back = convert(
            "toml-frontmatter-to-yaml-frontmatter",
            Profile::TomlFrontmatter,
            Profile::YamlFrontmatter,
            &toml_out,
            &limits,
            &NeverCancel,
        )?;
        assert!(yaml_back.ends_with(b"---\n# Section\n\nKeep *exact* [body](ref) lines.\n"));
        assert!(crate::compare(
            Profile::YamlFrontmatter,
            yaml_src,
            &yaml_back,
            &crate::measure::exact_policy(),
            &limits,
            &NeverCancel,
        )?);

        let json_from_yaml = convert(
            "yaml-frontmatter-to-json-checked",
            Profile::YamlFrontmatter,
            Profile::Json,
            yaml_src,
            &limits,
            &NeverCancel,
        )?;
        let json_from_toml = convert(
            "toml-frontmatter-to-json-checked",
            Profile::TomlFrontmatter,
            Profile::Json,
            &toml_out,
            &limits,
            &NeverCancel,
        )?;
        assert_eq!(json_from_yaml, json_from_toml);

        let restored_yaml = convert(
            "json-to-yaml-frontmatter-checked",
            Profile::Json,
            Profile::YamlFrontmatter,
            &json_from_yaml,
            &limits,
            &NeverCancel,
        )?;
        let restored_toml = convert(
            "json-to-toml-frontmatter-checked",
            Profile::Json,
            Profile::TomlFrontmatter,
            &json_from_toml,
            &limits,
            &NeverCancel,
        )?;
        assert_eq!(restored_toml, toml_out);
        assert!(crate::compare(
            Profile::YamlFrontmatter,
            yaml_src,
            &restored_yaml,
            &crate::measure::exact_policy(),
            &limits,
            &NeverCancel,
        )?);

        // Fail-closed refusals
        assert_eq!(
            convert(
                "yaml-frontmatter-to-json-checked",
                Profile::YamlFrontmatter,
                Profile::Json,
                b"# No frontmatter\n",
                &limits,
                &NeverCancel,
            )
            .unwrap_err()
            .code,
            "frontmatter_missing"
        );
        assert_eq!(
            convert(
                "yaml-frontmatter-to-json-checked",
                Profile::YamlFrontmatter,
                Profile::Json,
                b"---\n- item\n---\nbody\n",
                &limits,
                &NeverCancel,
            )
            .unwrap_err()
            .code,
            "frontmatter_object"
        );
        assert_eq!(
            convert(
                "json-to-yaml-frontmatter-checked",
                Profile::Json,
                Profile::YamlFrontmatter,
                br#"{"frontmatter":{},"body":123}"#,
                &limits,
                &NeverCancel,
            )
            .unwrap_err()
            .code,
            "frontmatter_body"
        );
        assert_eq!(
            convert(
                "json-to-toml-frontmatter-checked",
                Profile::Json,
                Profile::TomlFrontmatter,
                br#"{"frontmatter":{"x":null},"body":"hi\n"}"#,
                &limits,
                &NeverCancel,
            )
            .unwrap_err()
            .code,
            "json_toml_null"
        );
        Ok(())
    }
}
