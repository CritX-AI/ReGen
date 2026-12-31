// SPDX-License-Identifier: Apache-2.0
//! Test support shared by the measurement packages: a checker for the closed
//! subset of JSON Schema the two measurement contracts use, and the native
//! cross-reference rules their descriptions name. It refuses a schema keyword
//! it does not implement, so a contract cannot grow a rule this checker skips.
#![allow(dead_code)]
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub type Check = Result<(), String>;
fn fail<T>(at: &str, message: impl std::fmt::Display) -> Result<T, String> {
    Err(format!("{at}: {message}"))
}

fn pattern_matches(pattern: &str, text: &str) -> Result<bool, String> {
    regex::Regex::new(pattern)
        .map(|re| re.is_match(text))
        .map_err(|e| e.to_string())
}
fn resolve<'a>(root: &'a Value, reference: &str) -> Result<&'a Value, String> {
    let mut node = root;
    for part in reference
        .strip_prefix("#/")
        .ok_or_else(|| format!("unsupported reference {reference}"))?
        .split('/')
    {
        node = node
            .get(part)
            .ok_or_else(|| format!("unresolved reference {reference}"))?;
    }
    Ok(node)
}
const KEYWORDS: [&str; 27] = [
    "$schema",
    "$id",
    "$defs",
    "$ref",
    "title",
    "description",
    "oneOf",
    "anyOf",
    "if",
    "then",
    "else",
    "const",
    "enum",
    "type",
    "required",
    "additionalProperties",
    "properties",
    "minItems",
    "maxItems",
    "uniqueItems",
    "items",
    "minLength",
    "maxLength",
    "pattern",
    "minimum",
    "maximum",
    "not",
];
/// Every keyword of the schema is one this checker implements, every reference resolves and every object is closed.
pub fn schema_loads(schema: &Value) -> Check {
    fn walk(root: &Value, node: &Value, at: &str) -> Check {
        let object = node
            .as_object()
            .ok_or_else(|| format!("{at}: a schema node is an object"))?;
        for (key, value) in object {
            if !KEYWORDS.contains(&key.as_str()) {
                return fail(at, format!("unsupported keyword {key}"));
            }
            match key.as_str() {
                "$ref" => {
                    resolve(root, value.as_str().ok_or_else(|| format!("{at}: $ref"))?)?;
                }
                "$defs" | "properties" => {
                    for (name, child) in value.as_object().ok_or_else(|| format!("{at}: {key}"))? {
                        walk(root, child, &format!("{at}/{name}"))?;
                    }
                }
                "oneOf" | "anyOf" => {
                    for (index, child) in value
                        .as_array()
                        .ok_or_else(|| format!("{at}: {key}"))?
                        .iter()
                        .enumerate()
                    {
                        walk(root, child, &format!("{at}/{key}[{index}]"))?;
                    }
                }
                "items" | "not" | "if" | "then" | "else" => {
                    walk(root, value, &format!("{at}/{key}"))?
                }
                "pattern" => {
                    pattern_matches(value.as_str().ok_or_else(|| format!("{at}: pattern"))?, "")?;
                }
                "type" => {
                    if !matches!(
                        value.as_str(),
                        Some("object" | "array" | "string" | "integer" | "null")
                    ) {
                        return fail(at, format!("unsupported type {value}"));
                    }
                }
                "additionalProperties" if value != &Value::Bool(false) => {
                    return fail(at, "additionalProperties must be false");
                }
                _ => {}
            }
        }
        if object.get("type").and_then(Value::as_str) == Some("object")
            && object.get("additionalProperties") != Some(&Value::Bool(false))
        {
            return fail(at, "an object schema is closed");
        }
        Ok(())
    }
    walk(schema, schema, "#")
}
/// Validate `value` against `schema` (the whole document, whose root is the instance schema).
pub fn conforms(schema: &Value, value: &Value) -> Check {
    check(schema, schema, value, "$")
}
fn check(root: &Value, node: &Value, value: &Value, at: &str) -> Check {
    if let Some(reference) = node.get("$ref").and_then(Value::as_str) {
        check(root, resolve(root, reference)?, value, at)?;
    }
    if let Some(excluded) = node.get("not")
        && check(root, excluded, value, at).is_ok()
    {
        return fail(at, "matches an excluded value");
    }
    if let Some(condition) = node.get("if") {
        if check(root, condition, value, at).is_ok() {
            if let Some(then_branch) = node.get("then") {
                check(root, then_branch, value, at)?;
            }
        } else if let Some(else_branch) = node.get("else") {
            check(root, else_branch, value, at)?;
        }
    }
    for key in ["oneOf", "anyOf"] {
        if let Some(options) = node.get(key).and_then(Value::as_array) {
            let passed = options
                .iter()
                .filter(|option| check(root, option, value, at).is_ok())
                .count();
            if (key == "oneOf" && passed != 1) || passed == 0 {
                let first = options
                    .iter()
                    .find_map(|option| check(root, option, value, at).err())
                    .unwrap_or_default();
                return fail(at, format!("{key} matched {passed} ({first})"));
            }
        }
    }
    if let Some(expected) = node.get("const")
        && expected != value
    {
        return fail(at, format!("is not {expected}"));
    }
    if let Some(allowed) = node.get("enum").and_then(Value::as_array)
        && !allowed.contains(value)
    {
        return fail(at, format!("{value} is not in the enumeration"));
    }
    let integer = value.as_u64().is_some() || value.as_i64().is_some();
    match node.get("type").and_then(Value::as_str) {
        Some("object") if !value.is_object() => return fail(at, "is not an object"),
        Some("array") if !value.is_array() => return fail(at, "is not an array"),
        Some("string") if !value.is_string() => return fail(at, "is not a string"),
        Some("integer") if !integer => return fail(at, "is not an integer"),
        Some("null") if !value.is_null() => return fail(at, "is not null"),
        _ => {}
    }
    if let Some(object) = value.as_object() {
        for name in node
            .get("required")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            if !object.contains_key(name) {
                return fail(at, format!("misses {name}"));
            }
        }
        let properties = node.get("properties").and_then(Value::as_object);
        if node.get("additionalProperties") == Some(&Value::Bool(false))
            && let Some(name) = object
                .keys()
                .find(|name| properties.is_none_or(|known| !known.contains_key(*name)))
        {
            return fail(at, format!("unknown member {name}"));
        }
        for (name, child) in properties.into_iter().flatten() {
            if let Some(member) = object.get(name) {
                check(root, child, member, &format!("{at}.{name}"))?;
            }
        }
    }
    if let Some(items) = value.as_array() {
        let count = items.len() as u64;
        if node
            .get("minItems")
            .and_then(Value::as_u64)
            .is_some_and(|minimum| count < minimum)
            || node
                .get("maxItems")
                .and_then(Value::as_u64)
                .is_some_and(|maximum| count > maximum)
        {
            return fail(at, format!("holds {count} items"));
        }
        if node.get("uniqueItems") == Some(&Value::Bool(true))
            && items
                .iter()
                .map(Value::to_string)
                .collect::<BTreeSet<_>>()
                .len()
                != items.len()
        {
            return fail(at, "repeats an item");
        }
        if let Some(child) = node.get("items") {
            for (index, item) in items.iter().enumerate() {
                check(root, child, item, &format!("{at}[{index}]"))?;
            }
        }
    }
    if let Some(text) = value.as_str() {
        let length = text.chars().count() as u64;
        if node
            .get("minLength")
            .and_then(Value::as_u64)
            .is_some_and(|minimum| length < minimum)
            || node
                .get("maxLength")
                .and_then(Value::as_u64)
                .is_some_and(|maximum| length > maximum)
        {
            return fail(at, format!("has length {length}"));
        }
        if let Some(pattern) = node.get("pattern").and_then(Value::as_str)
            && !pattern_matches(pattern, text)?
        {
            return fail(at, format!("{text:?} does not match {pattern}"));
        }
    }
    if integer {
        let number = value
            .as_i64()
            .map_or(i128::from(value.as_u64().unwrap_or(0)), i128::from);
        if node
            .get("minimum")
            .and_then(Value::as_i64)
            .is_some_and(|minimum| number < i128::from(minimum))
            || node
                .get("maximum")
                .and_then(Value::as_i64)
                .is_some_and(|maximum| number > i128::from(maximum))
        {
            return fail(at, format!("{number} is out of range"));
        }
    }
    Ok(())
}

fn number(value: &Value, name: &str) -> u64 {
    value.get(name).and_then(Value::as_u64).unwrap_or(0)
}
fn list<'a>(value: &'a Value, name: &str) -> &'a [Value] {
    value
        .get(name)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}
fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value.get(name).and_then(Value::as_str).unwrap_or("")
}
fn unique<'a>(at: &str, ids: impl Iterator<Item = &'a str>) -> Check {
    let mut seen = BTreeSet::new();
    for id in ids {
        if !seen.insert(id) {
            return fail(at, format!("repeats the id {id}"));
        }
    }
    Ok(())
}
/// The value rules of a metric list; `rules` is the rule table the metrics may point into.
pub fn metrics_hold(at: &str, metrics: &[Value], rules: Option<usize>) -> Check {
    for metric in metrics {
        let at = format!("{at} {}", text(metric, "id"));
        let has = |name: &str| metric.get(name).is_some();
        match text(metric, "form") {
            "share" => {
                if !(has("value") && has("of") && has("unit")) {
                    return fail(&at, "a share has value, of and unit");
                }
                if number(metric, "value") > number(metric, "of") {
                    return fail(&at, "value exceeds of");
                }
                if number(metric, "of") == 0 && text(metric, "state") != "not_applicable" {
                    return fail(&at, "a share over nothing is not_applicable");
                }
            }
            "count" => {
                if !(has("value") && has("unit"))
                    && !matches!(
                        text(metric, "state"),
                        "unsupported" | "unknown" | "not_run" | "not_applicable"
                    )
                {
                    return fail(&at, "a count has value and unit");
                }
            }
            "verdict" => {
                if !has("state") {
                    return fail(&at, "a verdict has state");
                }
            }
            "grade" => {
                if !has("grade") && !has("state") {
                    return fail(&at, "a grade has grade");
                }
            }
            other => return fail(&at, format!("unknown form {other}")),
        }
        if text(metric, "state") == "unsupported" && !has("reason") {
            return fail(&at, "an unsupported metric says why");
        }
        if let (Some(rule), Some(count)) = (
            metric
                .get("anchor")
                .and_then(|anchor| anchor.get("rule"))
                .and_then(Value::as_u64),
            rules,
        ) && rule as usize >= count
        {
            return fail(&at, "the anchor names a rule outside the table");
        }
        for part in list(metric, "parts") {
            if part.get("of").is_some() && number(part, "value") > number(part, "of") {
                return fail(
                    &at,
                    format!("part {} exceeds its denominator", text(part, "key")),
                );
            }
            if let (Some(rule), Some(count)) = (part.get("rule").and_then(Value::as_u64), rules)
                && rule as usize >= count
            {
                return fail(
                    &at,
                    format!("part {} names a rule outside the table", text(part, "key")),
                );
            }
        }
    }
    Ok(())
}
fn rules_hold(at: &str, rules: &[Value]) -> Check {
    for (index, rule) in rules.iter().enumerate() {
        if number(rule, "index") != index as u64 {
            return fail(at, format!("rule {index} is out of table order"));
        }
    }
    Ok(())
}
/// The native rules of one `regen.transformation-metrics/1` record.
pub fn record_holds(record: &Value) -> Check {
    let at = format!("record {}", text(record, "id"));
    let rules = record.get("rules").and_then(Value::as_array);
    metrics_hold(&at, list(record, "metrics"), rules.map(Vec::len))?;
    rules_hold(&at, list(record, "rules"))?;
    unique(
        &at,
        list(record, "inputs")
            .iter()
            .chain(record.get("output").filter(|output| !output.is_null()))
            .map(|artifact| text(artifact, "id")),
    )?;
    unique(
        &at,
        list(record, "evidence")
            .iter()
            .map(|evidence| text(evidence, "id")),
    )?;
    unique(
        &at,
        list(record, "kinds").iter().map(|kind| text(kind, "kind")),
    )?;
    for kind in list(record, "kinds") {
        let parts: u64 = [
            "mapped",
            "passthrough",
            "consumed",
            "excluded",
            "failed",
            "unknown",
        ]
        .iter()
        .map(|name| number(kind, name))
        .sum();
        // A unit no record assigns a disposition to (a value a template never reads) is in the total only.
        if parts > number(kind, "total") {
            return fail(
                &at,
                format!(
                    "kind {} counts more dispositions than units",
                    text(kind, "kind")
                ),
            );
        }
    }
    for metric in list(record, "metrics") {
        if let Some(step) = metric
            .get("anchor")
            .and_then(|anchor| anchor.get("step"))
            .and_then(Value::as_str)
            && step != text(record, "id")
        {
            return fail(
                &at,
                format!("{} is anchored on another step", text(metric, "id")),
            );
        }
    }
    if text(record, "disposition") != "completed" && !record["output"].is_null() {
        return fail(&at, "a transformation that did not complete has no output");
    }
    Ok(())
}
/// The native rules of a record of either format.
pub fn metrics_document_holds(document: &Value) -> Check {
    if text(document, "format") == "regen.transformation-metrics/1" {
        return record_holds(document);
    }
    let members = list(document, "members");
    unique(
        "set members",
        members.iter().map(|member| text(member, "id")),
    )?;
    unique(
        "set adapters",
        list(document, "adapters")
            .iter()
            .map(|adapter| text(adapter, "id")),
    )?;
    let population = &document["population"];
    let counted: u64 = [
        "completed",
        "refused",
        "invalid",
        "failed",
        "held",
        "missing",
    ]
    .iter()
    .map(|name| number(population, name))
    .sum();
    if counted != number(population, "cases") || number(population, "cases") != members.len() as u64
    {
        return fail(
            "set population",
            "the outcomes do not add up to the cases and members",
        );
    }
    let mut cursor = 0;
    for record in list(document, "records") {
        record_holds(record)?;
        // Inline records follow member order and repeat the member's identity.
        let Some(offset) = members[cursor..]
            .iter()
            .position(|member| text(member, "id") == text(record, "id"))
        else {
            return fail(
                "set records",
                format!(
                    "{} is not a member, or is out of member order",
                    text(record, "id")
                ),
            );
        };
        let member = &members[cursor + offset];
        cursor += offset + 1;
        if member["disposition"] != record["disposition"] || member["label"] != record["label"] {
            return fail(
                "set records",
                format!("{} disagrees with its member", text(record, "id")),
            );
        }
    }
    for member in members {
        metrics_hold(
            &format!("member {}", text(member, "id")),
            list(member, "headline"),
            None,
        )?;
    }
    for adapter in list(document, "adapters") {
        let at = format!("adapter {}", text(adapter, "id"));
        let rules = list(adapter, "rules");
        metrics_hold(&at, list(adapter, "metrics"), Some(rules.len()))?;
        rules_hold(&at, rules)?;
        if number(&adapter["table"], "rules") != rules.len() as u64 {
            return fail(&at, "the table size is not the number of rules");
        }
    }
    metrics_hold("set", list(document, "metrics"), None)
}
/// The native rules of a `regen.element-trace/1` document.
pub fn trace_holds(trace: &Value) -> Check {
    let layers: BTreeMap<&str, &Value> = list(trace, "layers")
        .iter()
        .map(|layer| (text(layer, "id"), layer))
        .collect();
    unique(
        "layers",
        list(trace, "layers").iter().map(|layer| text(layer, "id")),
    )?;
    unique(
        "steps",
        list(trace, "steps").iter().map(|step| text(step, "id")),
    )?;
    let (mut listed, mut total, mut links_listed, mut links_total) = (0, 0, 0, 0);
    for layer in list(trace, "layers") {
        let at = format!("layer {}", text(layer, "id"));
        let (elements, groups) = (list(layer, "elements"), list(layer, "groups"));
        if number(&layer["totals"], "listed") != elements.len() as u64
            || number(&layer["totals"], "elements") < elements.len() as u64
        {
            return fail(&at, "the totals do not cover the listed elements");
        }
        listed += elements.len() as u64;
        total += number(&layer["totals"], "elements");
        let mut seen = BTreeSet::new();
        for element in elements {
            if !seen.insert((text(element, "address"), text(element, "role"))) {
                return fail(
                    &at,
                    format!(
                        "repeats the element {} {}",
                        text(element, "role"),
                        text(element, "address")
                    ),
                );
            }
            if element["group"]
                .as_u64()
                .is_some_and(|group| group as usize >= groups.len())
            {
                return fail(&at, "an element names a group outside the layer");
            }
            if let Some(span) = element.get("span").filter(|span| !span.is_null())
                && !(number(span, "start") <= number(span, "end")
                    && number(span, "end") <= number(&layer["artifact"], "bytes"))
            {
                return fail(
                    &at,
                    format!(
                        "the span of {} lies outside the artifact",
                        text(element, "address")
                    ),
                );
            }
        }
        for (index, group) in groups.iter().enumerate() {
            if group["parent"]
                .as_u64()
                .is_some_and(|parent| parent as usize >= groups.len() || parent as usize == index)
            {
                return fail(&at, "a group names a parent outside the layer");
            }
            if group
                .get("element")
                .and_then(Value::as_u64)
                .is_some_and(|element| element as usize >= elements.len())
            {
                return fail(&at, "a group names an element outside the layer");
            }
            if number(group, "listed") > number(group, "elements") {
                return fail(
                    &at,
                    format!("group {} lists more than it holds", text(group, "label")),
                );
            }
        }
    }
    for step in list(trace, "steps") {
        let at = format!("step {}", text(step, "id"));
        let mut sources = Vec::new();
        for id in list(step, "sources") {
            sources.push(
                *layers
                    .get(id.as_str().unwrap_or(""))
                    .ok_or_else(|| format!("{at}: unknown source layer {id}"))?,
            );
        }
        let target = match step["target"].as_str() {
            Some(id) => Some(
                *layers
                    .get(id)
                    .ok_or_else(|| format!("{at}: unknown target layer {id}"))?,
            ),
            None => None,
        };
        if let Some(target) = target
            && !sources.iter().all(|source| {
                number(source, "rank") < number(target, "rank")
                    || text(source, "role") == "side_input"
            })
        {
            return fail(&at, "a source layer does not precede the target");
        }
        let rules = list(step, "rules");
        let effect = |rule: &Value| {
            rule.as_u64()
                .and_then(|index| rules.get(index as usize))
                .map(|rule| text(rule, "effect"))
        };
        let source = |item: &Value| {
            sources
                .get(number(item, "source") as usize)
                .copied()
                .ok_or_else(|| format!("{at}: unknown source index"))
        };
        let mut counts: BTreeMap<u64, u64> = BTreeMap::new();
        let mut carried = BTreeSet::new();
        for link in list(step, "links") {
            let target = target.ok_or_else(|| format!("{at}: a link needs a target layer"))?;
            if number(link, "from") as usize >= list(source(link)?, "elements").len()
                || number(link, "to") as usize >= list(target, "elements").len()
            {
                return fail(&at, "a link names an element outside its layer");
            }
            if effect(&link["rule"]) != Some("mapped") {
                return fail(&at, "a link follows a rule that does not carry");
            }
            *counts.entry(number(link, "rule")).or_default() += 1;
            if number(link, "source") == 0 {
                carried.insert(number(link, "from"));
            }
        }
        let mut bundled = 0;
        for bundle in list(step, "bundles") {
            let target = target.ok_or_else(|| format!("{at}: a bundle needs a target layer"))?;
            if number(bundle, "from_group") as usize >= list(source(bundle)?, "groups").len()
                || number(bundle, "to_group") as usize >= list(target, "groups").len()
            {
                return fail(&at, "a bundle names a group outside its layer");
            }
            if effect(&bundle["rule"]) != Some("mapped") {
                return fail(&at, "a bundle follows a rule that does not carry");
            }
            *counts.entry(number(bundle, "rule")).or_default() += number(bundle, "count");
            bundled += number(bundle, "count");
        }
        let (mut ended, mut started, mut ended_elements) = (0, 0, 0);
        for (side, terminal) in list(step, "ends")
            .iter()
            .map(|end| (true, end))
            .chain(list(step, "starts").iter().map(|start| (false, start)))
        {
            if ["element", "group", "units"]
                .iter()
                .filter(|name| terminal.get(**name).is_some())
                .count()
                != 1
            {
                return fail(
                    &at,
                    "a terminal is about exactly one of element, group and units",
                );
            }
            let layer = if side {
                Some(source(terminal)?)
            } else {
                target
            };
            if let Some(layer) = layer {
                if terminal.get("element").is_some_and(|element| {
                    element.as_u64().unwrap_or(u64::MAX) as usize >= list(layer, "elements").len()
                }) {
                    return fail(&at, "a terminal names an element outside its layer");
                }
                if terminal.get("group").is_some_and(|group| {
                    group.as_u64().unwrap_or(u64::MAX) as usize >= list(layer, "groups").len()
                }) {
                    return fail(&at, "a terminal names a group outside its layer");
                }
            } else if terminal.get("units").is_none() {
                return fail(&at, "a start needs a target layer");
            }
            if !terminal["rule"].is_null() {
                if !matches!(effect(&terminal["rule"]), Some("excluded" | "refused")) {
                    return fail(&at, "a terminal follows a rule that carries");
                }
                *counts.entry(number(terminal, "rule")).or_default() += number(terminal, "count");
            }
            if side {
                ended += number(terminal, "count");
                if terminal.get("units").is_none() && number(terminal, "source") == 0 {
                    ended_elements += number(terminal, "count");
                }
            } else {
                started += number(terminal, "count");
            }
        }
        for (index, rule) in rules.iter().enumerate() {
            if text(rule, "effect") != "silent"
                && number(rule, "count") != counts.get(&(index as u64)).copied().unwrap_or(0)
            {
                return fail(
                    &at,
                    format!(
                        "rule {index} ({}) counts {} but {} units follow it",
                        text(rule, "label"),
                        number(rule, "count"),
                        counts.get(&(index as u64)).copied().unwrap_or(0)
                    ),
                );
            }
            if let Some(site) = rule.get("site").filter(|site| !site.is_null()) {
                let layer = layers
                    .get(text(site, "layer"))
                    .ok_or_else(|| format!("{at}: a rule site names an unknown layer"))?;
                if number(site, "element") as usize >= list(layer, "elements").len() {
                    return fail(&at, "a rule site names an element outside its layer");
                }
            }
        }
        let totals = &step["totals"];
        if number(totals, "links") != list(step, "links").len() as u64 + bundled {
            return fail(&at, "the link total is not listed plus bundled links");
        }
        let own_bundles = list(step, "bundles")
            .iter()
            .any(|bundle| number(bundle, "source") == 0);
        if number(totals, "carried") < carried.len() as u64
            || (!own_bundles && number(totals, "carried") != carried.len() as u64)
        {
            return fail(&at, "the carried total disagrees with the links");
        }
        if number(totals, "ended") != ended || number(totals, "started") != started {
            return fail(
                &at,
                "the ended or started total disagrees with the terminals",
            );
        }
        let scope = &step["scope"];
        if number(scope, "measured") + number(scope, "outside")
            != number(&sources[0]["totals"], "elements")
        {
            return fail(
                &at,
                "measured and outside do not add up to the source layer",
            );
        }
        if number(scope, "measured") != number(totals, "carried") + ended_elements {
            return fail(&at, "measured is not carried plus ended elements");
        }
        links_listed += list(step, "links").len() as u64;
        links_total += number(totals, "links");
    }
    let listing = &trace["listing"];
    if (
        number(listing, "elements_listed"),
        number(listing, "elements_total"),
        number(listing, "links_listed"),
        number(listing, "links_total"),
    ) != (listed, total, links_listed, links_total)
    {
        return fail(
            "listing",
            "the listing does not state what the layers and steps hold",
        );
    }
    if text(listing, "mode") == "complete" && (listed != total || links_listed != links_total) {
        return fail("listing", "a complete listing lists everything");
    }
    if text(listing, "mode") == "sampled" && listing.get("per_stratum").is_none() {
        return fail("listing", "a sampled listing states per_stratum");
    }
    Ok(())
}
/// A trace and the set computed in the same run name the same transformations.
pub fn trace_matches_set(trace: &Value, set: &Value, set_sha256: &str) -> Check {
    if trace["metrics_sha256"].as_str() != Some(set_sha256) {
        return fail("trace", "metrics_sha256 is not the digest of the set");
    }
    let steps: Vec<&str> = list(trace, "steps")
        .iter()
        .map(|step| text(step, "id"))
        .collect();
    let members: Vec<&str> = list(set, "members")
        .iter()
        .map(|member| text(member, "id"))
        .collect();
    if steps != members {
        return fail("trace", "the steps are not the members of the set");
    }
    Ok(())
}
