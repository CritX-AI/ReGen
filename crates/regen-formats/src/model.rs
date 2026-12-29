// SPDX-License-Identifier: Apache-2.0
//! Format models, as data: the typed-value kinds a profile's extractor emits,
//! each with its format-neutral class. A model is a declaration, like a rule
//! table. The test below holds each compiled model to the extractor: every
//! typed-value path the extractor emits on the example corpus and on the
//! witnesses is a kind of the model, and every kind has a witness. Profiles
//! without an entry here have no declared model; metrics that need one say so.
use crate::Profile;
use serde::{Deserialize, Serialize};

pub const FORMAT: &str = "regen.format-model/2";
pub const SCHEMA_BYTES: &[u8] = include_bytes!("../contracts/format-model.schema.json");
/// The closed class vocabulary of `regen.transformation-metrics/1`.
pub const CLASSES: [&str; 11] = [
    "document", "map", "sequence", "name", "string", "number", "boolean", "null", "datetime",
    "markup", "other",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Kind {
    /// Type path joined by `/`; `document` for the empty path.
    pub kind: String,
    pub class: String,
    pub universe: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    pub format: String,
    pub profile: String,
    pub kinds: Vec<Kind>,
}
/// YAML appends native occurrence and alias ordinals to a typed unit's path.
/// Keep them in unit identities, but not in the type shared by occurrences.
pub(crate) fn type_path<S: AsRef<str>>(path: &[S]) -> &[S] {
    match path {
        [format, _, rest @ ..]
            if format.as_ref() == "yaml"
                && !rest.is_empty()
                && rest.iter().all(|n| {
                    !n.as_ref().is_empty() && n.as_ref().bytes().all(|b| b.is_ascii_digit())
                }) =>
        {
            path.split_at(2).0
        }
        _ => path,
    }
}
/// The kind name of one typed-value type path.
pub fn kind_id<S: AsRef<str>>(path: &[S]) -> String {
    let path = type_path(path);
    if path.is_empty() {
        "document".to_owned()
    } else {
        path.iter().map(AsRef::as_ref).collect::<Vec<_>>().join("/")
    }
}
const JSON: [(&str, &str); 8] = [
    ("document", "document"),
    ("json/object", "map"),
    ("json/array", "sequence"),
    ("json/string-key", "name"),
    ("json/string", "string"),
    ("json/number", "number"),
    ("json/boolean", "boolean"),
    ("json/null", "null"),
];
#[cfg(feature = "toml")]
const TOML: &[(&str, &str)] = &[
    ("document", "document"),
    ("toml/table", "map"),
    ("toml/inline-table", "map"),
    ("toml/array", "sequence"),
    ("toml/string-key", "name"),
    ("toml/string", "string"),
    ("toml/integer", "number"),
    ("toml/finite-float", "number"),
    ("toml/infinity", "number"),
    ("toml/nan", "number"),
    ("toml/boolean", "boolean"),
    ("toml/offset-datetime", "datetime"),
    ("toml/local-datetime", "datetime"),
    ("toml/local-date", "datetime"),
    ("toml/local-time", "datetime"),
];
/// The model this build declares for a profile, where it declares one.
pub fn declared(profile: Profile) -> Option<Model> {
    declared_beside(profile, None)
}
/// The typed-value model of a profile when read beside the other side of a conversion.
#[must_use]
pub fn declared_beside(profile: Profile, peer: Option<Profile>) -> Option<Model> {
    #[cfg(not(feature = "html-convert"))]
    let _ = peer;
    #[cfg(all(feature = "rst", feature = "markdown"))]
    if matches!(profile, Profile::Rst | Profile::CommonMark)
        && peer.is_some_and(|other| crate::rst_markup_pair(profile, other))
    {
        return Some(Model {
            format: FORMAT.to_owned(),
            profile: profile.id().to_owned(),
            kinds: crate::asciidoc::KINDS
                .iter()
                .filter(|(kind, _)| {
                    !kind.ends_with("/hard-break")
                        && (profile == Profile::Rst || !kind.starts_with("asciidoc/table"))
                })
                .map(|(kind, class)| Kind {
                    kind: kind.replace(
                        "asciidoc/",
                        if profile == Profile::Rst {
                            "rst/"
                        } else {
                            "commonmark/"
                        },
                    ),
                    class: (*class).to_owned(),
                    universe: "typed_values".to_owned(),
                })
                .collect(),
        });
    }
    let kinds = match profile {
        p if p == Profile::Json || crate::is_foundation(p) || crate::is_cert(p) => JSON.as_slice(),
        #[cfg(feature = "sql")]
        Profile::SqlPg | Profile::SqlSqlite => &[("document", "document")],
        #[cfg(feature = "csv")]
        Profile::Csv => &[
            ("document", "document"),
            ("csv/table", "sequence"),
            ("csv/record", "map"),
            ("csv/name", "name"),
            ("csv/field", "string"),
        ],
        #[cfg(feature = "csv")]
        Profile::Tsv => &[
            ("document", "document"),
            ("tsv/table", "sequence"),
            ("tsv/record", "map"),
            ("tsv/name", "name"),
            ("tsv/field", "string"),
        ],
        #[cfg(feature = "jsonl")]
        Profile::Jsonl => &[
            ("document", "document"),
            ("jsonl/ordered-record-stream", "sequence"),
            JSON[1],
            JSON[2],
            JSON[3],
            JSON[4],
            JSON[5],
            JSON[6],
            JSON[7],
        ],
        #[cfg(feature = "yaml")]
        Profile::Yaml => &[
            ("document", "document"),
            ("yaml/mapping", "map"),
            ("yaml/sequence", "sequence"),
            ("yaml/string", "string"),
            ("yaml/integer", "number"),
            ("yaml/float", "number"),
            ("yaml/boolean", "boolean"),
            ("yaml/null", "null"),
            ("yaml/alias-expansion", "other"),
        ],
        #[cfg(feature = "markdown")]
        Profile::AsciiDoc => crate::asciidoc::KINDS,
        #[cfg(feature = "html-convert")]
        Profile::Html => crate::html_conversion::tables::HTML,
        #[cfg(feature = "html-convert")]
        Profile::CommonMark if matches!(peer, Some(Profile::Html | Profile::AsciiDoc)) => {
            crate::html_conversion::tables::MD
        }
        #[cfg(feature = "xml")]
        Profile::Xml | Profile::Xhtml if profile.available() => crate::xml::inventory::KINDS,
        #[cfg(feature = "toml")]
        Profile::Toml => TOML,
        #[cfg(feature = "workload")]
        p if crate::is_workload(p) && profile.available() => crate::workload_spec::profile::KINDS,
        #[cfg(feature = "reqif")]
        Profile::Reqif if profile.available() => {
            <crate::reqif::Reqif as crate::requirements::view::Format>::KINDS
        }
        #[cfg(feature = "rst")]
        Profile::Rst | Profile::RstNeeds if profile.available() => {
            <crate::rst::RstNeeds as crate::requirements::view::Format>::KINDS
        }
        #[cfg(feature = "rst")]
        Profile::NeedsJson if profile.available() => {
            <crate::needs_json::NeedsJson as crate::requirements::view::Format>::KINDS
        }
        #[cfg(feature = "requirements")]
        Profile::SysmlJson if profile.available() => crate::requirements::kinds::SYSML_JSON,
        #[cfg(feature = "sysml")]
        Profile::Sysml if profile.available() => {
            <crate::sysml::Sysml as crate::requirements::view::Format>::KINDS
        }
        _ => return None,
    };
    Some(Model {
        format: FORMAT.to_owned(),
        profile: profile.id().to_owned(),
        kinds: kinds
            .iter()
            .map(|(kind, class)| Kind {
                kind: (*kind).to_owned(),
                class: (*class).to_owned(),
                universe: "typed_values".to_owned(),
            })
            .collect(),
    })
}
impl Model {
    /// Read a supplied model; closed data only.
    pub fn parse(bytes: &[u8]) -> regen_core::Result<Self> {
        let model: Self = serde_json::from_slice(bytes).map_err(|error| {
            regen_core::Error::invalid(
                "format_model",
                format!("not a closed regen.format-model/2 document: {error}"),
            )
        })?;
        model.validate()?;
        Ok(model)
    }
    pub fn validate(&self) -> regen_core::Result<()> {
        let bad = |message: String| Err(regen_core::Error::invalid("format_model", message));
        if !matches!(self.format.as_str(), FORMAT | "regen.format-model/1") {
            return bad(format!("format must be {FORMAT}"));
        }
        if self.profile.is_empty() || self.profile.chars().count() > 64 {
            return bad("a model needs a profile of 1 to 64 characters".to_owned());
        }
        if self.kinds.is_empty() || self.kinds.len() > 64 {
            return bad("a model declares 1 to 64 kinds".to_owned());
        }
        for (index, kind) in self.kinds.iter().enumerate() {
            if kind.kind.is_empty() || kind.kind.chars().count() > 64 {
                return bad(format!("kind {index} needs a name of 1 to 64 characters"));
            }
            if !CLASSES.contains(&kind.class.as_str()) || kind.universe != "typed_values" {
                return bad(format!(
                    "kind {index} needs a known class and the typed_values universe"
                ));
            }
            if self
                .kinds
                .iter()
                .take(index)
                .any(|other| other.kind == kind.kind)
            {
                return bad(format!("kind {} is declared twice", kind.kind));
            }
        }
        Ok(())
    }
    pub fn class(&self, kind: &str) -> Option<&str> {
        self.kinds
            .iter()
            .find(|entry| entry.kind == kind)
            .map(|entry| entry.class.as_str())
    }
}

#[test]
fn commonmark_pair_model_requires_the_html_reader() {
    assert_eq!(
        declared_beside(Profile::CommonMark, Some(Profile::Html)).is_some(),
        cfg!(feature = "html-convert")
    );
}

#[cfg(all(test, feature = "toml"))]
mod tests {
    use super::*;
    use regen_core::{
        NeverCancel,
        contracts::{Limits, Universe},
    };
    use std::collections::BTreeSet;

    fn kinds(profile: Profile, source: &[u8], seen: &mut BTreeSet<String>) {
        // Input the format itself rejects still yields the units read before the rejection; only accepted input is a witness.
        let mut found = BTreeSet::new();
        if crate::source_units(
            profile,
            source,
            "source",
            &Limits::bounded(),
            &NeverCancel,
            |unit| {
                if *unit.universe == Universe::TypedValues {
                    found.insert(kind_id(
                        &unit.path.iter().map(|part| part.0).collect::<Vec<_>>(),
                    ));
                }
                Ok(())
            },
        )
        .is_ok()
        {
            seen.extend(found);
        }
    }
    fn corpus(extension: &str, seen: &mut BTreeSet<String>, profile: Profile) {
        let directory = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/transformations/inputs"
        );
        let mut read = 0;
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|found| found == extension) {
                kinds(profile, &std::fs::read(&path).unwrap(), seen);
                read += 1;
            }
        }
        assert!(read > 0, "the example corpus holds .{extension} inputs");
    }
    #[test]
    fn each_declared_model_is_what_the_extractor_emits() {
        let witnesses: &[(Profile, &str, &[&[u8]])] = &[
            #[cfg(feature = "yaml")]
            (Profile::Yaml, "yaml", &[b"a: &s [true, 1, 2.0, null, x]\nb: *s"]),
            #[cfg(feature = "jsonl")]
            (Profile::Jsonl, "jsonl", &[br#"{"s":[true,null,0,"x"]}"#]),
            (Profile::Json, "json", &[br#"{"a":[1,"s",true,null,{}]}"#]),
            (Profile::Toml, "toml", &[b"a = 1\nb = 2.5\nc = inf\nd = nan\ne = true\nf = \"s\"\ng = [1]\nh = {x = 1}\ni = 1979-05-27T07:32:00Z\nj = 1979-05-27T07:32:00\nk = 1979-05-27\nl = 07:32:00\n[t]\nm = 1\n"]),
        ];
        for &(profile, extension, inputs) in witnesses {
            let model = declared(profile).expect("a declared model");
            model.validate().unwrap();
            let mut seen = BTreeSet::new();
            corpus(extension, &mut seen, profile);
            for input in inputs {
                kinds(profile, input, &mut seen);
            }
            let declared: BTreeSet<String> =
                model.kinds.iter().map(|kind| kind.kind.clone()).collect();
            assert_eq!(
                seen.difference(&declared).collect::<Vec<_>>(),
                Vec::<&String>::new(),
                "{}: the extractor emits kinds the model does not declare",
                model.profile
            );
            assert_eq!(
                declared.difference(&seen).collect::<Vec<_>>(),
                Vec::<&String>::new(),
                "{}: declared kinds without a witness",
                model.profile
            );
        }
        // Every TOML document the checked conversion writes stays inside the TOML model.
        let (toml, mut seen) = (declared(Profile::Toml).unwrap(), BTreeSet::new());
        let directory = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/transformations/inputs"
        );
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|found| found != "json") {
                continue;
            }
            let bytes = std::fs::read(&path).unwrap();
            let Ok(parsed) = crate::json::Document::parse(&bytes, &Limits::bounded()) else {
                continue;
            };
            if let Ok(output) =
                crate::toml::from_json_checked(&parsed, &Limits::bounded(), &NeverCancel)
            {
                kinds(Profile::Toml, &output, &mut seen);
            }
        }
        assert!(!seen.is_empty() && seen.iter().all(|kind| toml.class(kind).is_some()));
    }
    #[test]
    fn supplied_models_are_closed_and_checked() {
        let text = serde_json::to_vec(&declared(Profile::Json).unwrap()).unwrap();
        assert_eq!(
            Model::parse(&text).unwrap(),
            declared(Profile::Json).unwrap()
        );
        assert!(declared(Profile::CommonMark).is_none());
        for broken in [
            r#"{"format":"regen.format-model/2","profile":"x","kinds":[{"kind":"a","class":"map","universe":"typed_values"}],"extra":1}"#,
            r#"{"format":"regen.format-model/2","profile":"x","kinds":[{"kind":"a","class":"blob","universe":"typed_values"}]}"#,
            r#"{"format":"regen.format-model/2","profile":"x","kinds":[{"kind":"a","class":"map","universe":"typed_values"},{"kind":"a","class":"map","universe":"typed_values"}]}"#,
            r#"{"format":"regen.format-model/3","profile":"x","kinds":[{"kind":"a","class":"map","universe":"typed_values"}]}"#,
        ] {
            assert_eq!(
                Model::parse(broken.as_bytes()).unwrap_err().code,
                "format_model",
                "{broken}"
            );
        }
    }
}
