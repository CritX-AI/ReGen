// SPDX-License-Identifier: Apache-2.0
//! The SysML v2 profile on the pinned release files (`tests/upstream-requirements/sysml`, SysML v2
//! Release 2026-09.1, EPL-2.0): a conformance receipt with fixed counts. The suite is pinned, not
//! carried, and awaits the owner's provenance review; this target is its only reader, so dropping the
//! suite removes one pin and this file. The test is ignored by default and reported as not run:
//! `python3 scripts/materialize_upstream.py --suite sysml`, then run it with `--ignored`.
//!
//! What it establishes on files ReGen did not write: the tokenizer is total over them, the member
//! skimmer delimits them, and which members stay opaque. It does not establish that an item, a text or
//! a reference is read as SysML defines it: that is the agreement with the reference engine, where the
//! Pilot Implementation's full name resolution checks every reference this profile resolved.
#![cfg(feature = "sysml")]
use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::{
    Context,
    requirements::view::{Content, Format, Node, View},
    sysml::{self, Sysml, lex},
};
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

fn root() -> PathBuf {
    std::env::var_os("REGEN_UPSTREAM_DIR").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.regen-upstream"),
        PathBuf::from,
    )
}
fn cases() -> Vec<(String, String, Vec<u8>)> {
    let manifest: serde_json::Value = serde_json::from_slice(
        &std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/upstream-requirements/sysml/cases.json"),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(manifest["format"], "regen.case-manifest/1");
    manifest["cases"].as_array().unwrap().iter().map(|case| {
        let (path, group) = (case["input"]["path"].as_str().unwrap(), case["group"].as_str().unwrap());
        assert!(Path::new(path).components().all(|part| matches!(part, Component::Normal(_))) && case["profile"] == "sysml20-textual-requirements", "{path}");
        let bytes = std::fs::read(root().join(path)).unwrap_or_else(|error| panic!("{path}: pinned upstream file is not materialized under {}: {error}; run python3 scripts/materialize_upstream.py --suite sysml", root().display()));
        assert_eq!((bytes.len() as u64, regen_core::sha256(&bytes).as_str()), (case["input"]["bytes"].as_u64().unwrap(), case["input"]["sha256"].as_str().unwrap()), "{path}");
        (path.to_owned(), group.to_owned(), bytes)
    }).collect()
}
fn opaque(view: &View) -> usize {
    fn walk(nodes: &[Node]) -> usize {
        nodes
            .iter()
            .map(|node| {
                usize::from(matches!(node.content, Content::Opaque(_))) + walk(&node.outline)
            })
            .sum()
    }
    view.documents
        .iter()
        .map(|document| walk(&document.outline))
        .sum()
}
/// Files, tokens, files read, items, links, opaque units, opaque units that may hold a requirement.
/// Observed on 2026-11-11 over files whose digests are the pins'. Two links in 309 files is the honest result:
/// the models import, specialize and declare subjects throughout, so nearly every relation stays an opaque unit.
const RECEIPT: [usize; 7] = [310, 128_849, 310, 1338, 2, 2540, 73];
/// The files the profile refuses, with their codes: none. The specification's Annex A model declares `requirement <'1'>`
/// in two specifications; a short name is unique in its namespace, not in a file, so an item whose short name repeats
/// is keyed by its qualified name.
const REFUSED: [(&str, &str); 0] = [];

#[test]
#[ignore = "upstream suite sysml is pinned, not carried, and awaits provenance review: run python3 scripts/materialize_upstream.py --suite sysml, then this test with --ignored"]
fn the_pinned_release_tokenizes_and_is_delimited() {
    let (limits, cancel, context) = (Limits::bounded(), NeverCancel, Context::default());
    let (mut receipt, mut refused, mut links_by_type) = (
        [0usize; 7],
        BTreeMap::<&'static str, Vec<String>>::new(),
        BTreeMap::<String, usize>::new(),
    );
    for (path, _, bytes) in cases() {
        receipt[0] += 1;
        // Totality: every pinned file tokenizes, and tokens with trivia are its bytes.
        let mut covered = 0;
        let lexed = lex::lex(&bytes, &limits, &cancel, |span, _| {
            covered += span.len();
            Ok(())
        })
        .unwrap_or_else(|error| {
            panic!(
                "{path}: {} at {:?}: {}",
                error.code, error.offset, error.message
            )
        });
        assert_eq!(
            covered
                + lexed
                    .tokens
                    .iter()
                    .map(|token| (token.end - token.start) as usize)
                    .sum::<usize>(),
            bytes.len(),
            "{path}"
        );
        receipt[1] += lexed.tokens.len();
        match Sysml::to_view(&bytes, &context, &limits, &cancel) {
            Err(error) => refused
                .entry(error.code)
                .or_default()
                .push(format!("{path} at {:?}", error.offset)),
            Ok(view) => {
                receipt[2] += 1;
                receipt[3] += view.items.len();
                receipt[4] += view.links.len();
                receipt[5] += opaque(&view);
                receipt[6] += sysml::opaque_requirements(&view).len();
                for link in &view.links {
                    *links_by_type.entry(link.kind.value.clone()).or_default() += 1;
                }
                // What is read is carried: the canonical spelling is a fixed point with equal values, and the JSON pair returns it.
                let normal = Sysml::serialize(&bytes, &context, &limits, &cancel)
                    .unwrap_or_else(|error| panic!("{path}: {}: {}", error.code, error.message));
                assert_eq!(
                    Sysml::serialize(&normal, &context, &limits, &cancel).unwrap(),
                    normal,
                    "{path}: normalize.idempotent"
                );
                assert!(
                    regen_formats::measure::laws::values_equal(
                        regen_formats::Profile::Sysml,
                        &bytes,
                        &normal,
                        &limits,
                        &cancel
                    )
                    .unwrap(),
                    "{path}: sysml-values"
                );
                let json = Sysml::to_json(&bytes, &context, &limits, &cancel).unwrap();
                assert_eq!(
                    Sysml::from_json(&json, &context, &limits, &cancel).unwrap_or_else(
                        |error| panic!("{path}: {}: {}", error.code, error.message)
                    ),
                    normal,
                    "{path}: json round trip"
                );
            }
        }
    }
    println!(
        "sysml receipt: files {}, tokens {}, read {}, items {}, links {}, opaque {}, opaque with a requirement keyword {}; links {links_by_type:?}; refused {:?}",
        receipt[0],
        receipt[1],
        receipt[2],
        receipt[3],
        receipt[4],
        receipt[5],
        receipt[6],
        refused
            .iter()
            .map(|(code, files)| (code, files.len()))
            .collect::<Vec<_>>()
    );
    for (code, files) in &refused {
        for file in files {
            println!("  {code}: {file}");
        }
    }
    assert_eq!(receipt, RECEIPT);
    assert_eq!(
        refused
            .iter()
            .flat_map(|(code, files)| files.iter().map(|file| (*code, file.as_str())))
            .collect::<Vec<_>>(),
        REFUSED
    );
    assert_eq!(links_by_type, BTreeMap::from([("derives".to_owned(), 2)]));
}
