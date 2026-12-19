// SPDX-License-Identifier: Apache-2.0
//! Pinned samples and round-trip checks for both `ReqIF` suites.
use regen_core::{
    NeverCancel,
    contracts::{Disposition, Limits},
};
use regen_formats::reqif::{self, Reqif};
use regen_formats::requirements::view::Format;
use regen_formats::{Context, Profile};
use serde_json::Value;
use std::path::{Component, Path, PathBuf};

/// The suite of the test target that includes this file.
pub(crate) fn suite() -> &'static str {
    if matches!(
        env!("CARGO_CRATE_NAME"),
        "upstream_reqif_tools" | "reqif_tools_engines"
    ) {
        "reqif-tools"
    } else {
        "reqif"
    }
}
fn root() -> PathBuf {
    std::env::var_os("REGEN_UPSTREAM_DIR").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.regen-upstream"),
        PathBuf::from,
    )
}
/// A run that binds no resource.
fn none() -> Context<'static> {
    Context::default()
}
/// The pinned `.reqif` files of the suite, each verified against its pin; and the number of `.reqifz` archives.
#[expect(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "J-TEST: malformed case pins or missing materialized files must fail the suite"
)]
pub(crate) fn samples() -> (Vec<(String, Vec<u8>)>, usize) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/upstream-requirements")
        .join(suite())
        .join("cases.json");
    let manifest: Value = serde_json::from_slice(
        &std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display())),
    )
    .unwrap();
    assert_eq!(manifest["format"], "regen.case-manifest/1");
    let (mut found, mut archives) = (Vec::new(), 0);
    for case in manifest["cases"].as_array().unwrap() {
        assert_eq!(case["profile"], Profile::Reqif.id());
        let (name, bytes, digest) = (
            case["input"]["path"].as_str().unwrap(),
            case["input"]["bytes"].as_u64().unwrap(),
            case["input"]["sha256"].as_str().unwrap(),
        );
        assert!(
            Path::new(name)
                .components()
                .all(|part| matches!(part, Component::Normal(_))),
            "{name}"
        );
        if name.ends_with(".reqifz") {
            archives += 1;
            continue;
        }
        let read = std::fs::read(root().join(name)).unwrap_or_else(|error| panic!("{name}: the pinned file is not materialized under {}: {error}; run python3 scripts/materialize_upstream.py", root().display()));
        assert_eq!(
            (read.len() as u64, regen_core::sha256(&read).as_str()),
            (bytes, digest),
            "{name}: not the pinned bytes"
        );
        found.push((
            case["source"]["upstream_path"].as_str().unwrap().to_owned(),
            read,
        ));
    }
    (found, archives)
}
fn policy() -> regen_core::contracts::EquivalencePolicy<'static> {
    use regen_core::contracts::*;
    EquivalencePolicy {
        id: &Binding {
            id: &Id("reqif-upstream-values"),
            version: &Version("1.0.0"),
            sha256: &Digest("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
        },
        object_order: EquivalencePolicyObjectOrder::Significant,
        number: EquivalencePolicyNumber::ExactSpelling,
        negative_zero: EquivalencePolicyNegativeZero::Distinct,
        nan: EquivalencePolicyNan::KindEqual,
        unicode: EquivalencePolicyUnicode,
        absence: EquivalencePolicyAbsence,
        record_order: EquivalencePolicyRecordOrder,
        multiplicity: EquivalencePolicyMultiplicity,
        trivia: EquivalencePolicyTrivia::Ignored,
        datetime: EquivalencePolicyDatetime::TypedComponents,
        allowed_losses: &[],
    }
}
/// The reader's outcome on one file, and the laws of the profile where it accepts: the normal form with the JSON of the view.
#[expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "J-TEST: each accepted sample must satisfy all applicable round-trip laws"
)]
pub(crate) fn outcome(
    bytes: &[u8],
    limits: &Limits,
) -> Result<(Vec<u8>, Option<Vec<u8>>), regen_core::Error> {
    let view = Reqif::to_view(bytes, &none(), limits, &NeverCancel)?;
    let normal =
        Reqif::serialize(bytes, &none(), limits, &NeverCancel).expect("what is read is written");
    assert!(
        Reqif::from_view(&view, &none(), limits, &NeverCancel).unwrap() == normal,
        "the writer from the view"
    );
    assert!(
        Reqif::serialize(&normal, &none(), limits, &NeverCancel).unwrap() == normal,
        "normalization is idempotent"
    );
    assert!(
        Reqif::compare(bytes, &normal, &none(), &policy(), limits, &NeverCancel).unwrap(),
        "the normal form holds the same values"
    );
    let json = match reqif::to_json_checked(bytes, &none(), limits, &NeverCancel) {
        Ok(json) => {
            assert!(
                reqif::from_json_checked(&json, &none(), limits, &NeverCancel).unwrap_or_else(
                    |error| panic!(
                        "the JSON does not return: {}: {}",
                        error.code, error.message
                    )
                ) == normal,
                "JSON and back is the normal form"
            );
            assert!(
                reqif::to_json_checked(&normal, &none(), limits, &NeverCancel).unwrap() == json,
                "the JSON of the normal form"
            );
            Some(json)
        }
        // The one refusal of the conversion: a real that JSON has no number for.
        Err(error) => {
            assert_eq!(
                (error.code, error.disposition),
                ("reqif_json_nonfinite", Disposition::Unsupported)
            );
            None
        }
    };
    Ok((normal, json))
}
