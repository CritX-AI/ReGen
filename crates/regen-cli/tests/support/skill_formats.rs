// SPDX-License-Identifier: Apache-2.0
use super::{code_spans, texts};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
/// The features of the default build, from the manifest of `regen-cli`.
fn default_features() -> BTreeSet<&'static str> {
    let graph: BTreeMap<_, _> = include_str!("../../Cargo.toml")
        .lines()
        .filter_map(|line| line.split_once(" = ["))
        .filter_map(|(key, list)| Some((key, list.strip_suffix(']')?)))
        .collect();
    let mut pending = vec!["default"];
    let mut features = BTreeSet::new();
    while let Some(key) = pending.pop() {
        if let Some(list) = graph.get(key) {
            for name in list.split(',').map(|name| name.trim().trim_matches('"')) {
                if graph.contains_key(name) && features.insert(name) {
                    pending.push(name);
                }
            }
        }
    }
    features
}

/// The options table covers all format names. The build names the enabling feature for
/// unreadable formats; readable ones have a profile instead of a `requires` member.
pub(super) fn format_features(record: &Value) -> BTreeMap<&str, (&str, bool)> {
    let defaults = default_features();
    let page = include_str!("../../../../skills/regen-convert/references/options.md");
    let rows = page
        .lines()
        .skip_while(|line| !line.starts_with("| Name | Feature |"))
        .skip(2);
    let mut features = BTreeMap::new();
    for row in rows.take_while(|line| line.starts_with('|')) {
        let mut columns = row.trim_matches('|').split('|').map(str::trim);
        let names = columns.next().unwrap_or_default();
        let feature = columns.next().unwrap_or_default().trim_matches('`');
        let default = columns.next().unwrap_or_default() == "Yes";
        assert_eq!(
            default,
            feature == "none" || defaults.contains(feature),
            "{names}"
        );
        for name in code_spans(names) {
            assert!(
                features.insert(name, (feature, default)).is_none(),
                "duplicate format: {name}"
            );
        }
    }
    if !cfg!(feature = "sql") {
        features.retain(|_, (feature, _)| *feature != "sql");
    }
    let formats = record
        .get("formats")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    assert_eq!(formats.clone().count(), features.len());
    let built = record.get("features").map(texts).unwrap_or_default();
    let default_build = built.iter().all(|feature| defaults.contains(feature))
        && include_str!("../../Cargo.toml")
            .lines()
            .find_map(|line| line.strip_prefix("default = ["))
            .is_some_and(|line| {
                line.trim_end_matches(']')
                    .split(',')
                    .all(|feature| built.contains(&feature.trim().trim_matches('"')))
            });
    formats
        .map(|format| {
            let name = format
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let documented = features.get(name).copied();
            assert!(documented.is_some(), "options table omits {name}");
            let (feature, default) = documented.unwrap_or_default();
            if default_build {
                assert_eq!(
                    Some(default),
                    format.get("read").and_then(Value::as_bool),
                    "{name}"
                );
            }
            let required = format
                .get("requires")
                .and_then(Value::as_str)
                .and_then(|s| s.strip_prefix("feature "))
                .unwrap_or(feature);
            assert_eq!(required, feature, "{name}");
            (name, (required, default))
        })
        .collect()
}
