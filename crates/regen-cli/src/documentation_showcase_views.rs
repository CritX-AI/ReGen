// SPDX-License-Identifier: Apache-2.0
//! Drill-down views of the document-engine showcase. A transformation view is
//! computed from the stage's native disposition records: each record's rule is
//! looked up in the adapter's own table, and a record that no rule covers stops
//! the build. An adapter view is that table, drawn; it holds no sentence of its
//! own about what the adapter does. Each transformation view is held to the
//! metrics record of its step: where the units it draws are not the units the
//! record counts, the build stops, so a view cannot disagree with the record.
use super::*;
use regen_formats::rules::{Adapter, Effect, Rule};

#[derive(Clone, PartialEq)]
enum Seg {
    Key(String),
    Item(usize),
}
/// An address as a reader writes it; `fold` turns every array index into `[*]`.
fn shown(address: &[Seg], fold: bool) -> String {
    let mut text = String::new();
    for seg in address {
        match seg {
            Seg::Key(key) => {
                if !text.is_empty() {
                    text.push('.');
                }
                text.push_str(key);
            }
            Seg::Item(_) if fold => text.push_str("[*]"),
            Seg::Item(index) => text.push_str(&format!("[{index}]")),
        }
    }
    text
}
/// A reader's word for a native type path.
fn word(path: &[&str]) -> String {
    match path {
        [] => "document".to_owned(),
        ["json", "string-key"] => "member name".to_owned(),
        ["toml", "string-key"] => "key".to_owned(),
        ["toml", "finite-float"] => "float".to_owned(),
        [.., last] => last.replace('-', " "),
    }
}
fn rule_label(rule: &Rule) -> String {
    match rule.effect {
        Effect::Mapped { target: [] } | Effect::Rewritten { target: [] } => {
            "one document".to_owned()
        }
        Effect::Mapped { target } | Effect::Rewritten { target } => {
            format!("{} → {}", word(rule.source.unwrap_or(&[])), word(target))
        }
        Effect::Excluded => "excluded".to_owned(),
        Effect::Refused { code } => format!("refused: {code}"),
    }
}
/// Names in order while they fit a row, then a count of the rest.
fn listed(names: &[String]) -> String {
    let mut text = String::new();
    for (index, name) in names.iter().enumerate() {
        if index > 0 && text.chars().count() + name.chars().count() + 2 > 30 {
            return format!("{text}, +{}", names.len() - index);
        }
        if index > 0 {
            text.push_str(", ");
        }
        text.push_str(name);
    }
    clip(&text, 48)
}
fn slug(name: &str) -> String {
    let text: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .take(16)
        .collect();
    text.trim_matches('-').to_owned()
}
/// Every value and member name of a JSON document by its exact span.
fn addresses(
    node: &regen_formats::json::Node<'_>,
    at: &mut Vec<Seg>,
    found: &mut BTreeMap<(usize, usize), (Vec<Seg>, bool)>,
) {
    use regen_formats::json::Kind;
    found.insert((node.span.start, node.span.end), (at.clone(), false));
    match &node.kind {
        Kind::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                at.push(Seg::Item(index));
                addresses(item, at, found);
                at.pop();
            }
        }
        Kind::Object(members) => {
            for member in members {
                at.push(Seg::Key(member.key.to_string()));
                found.insert(
                    (member.key_span.start, member.key_span.end),
                    (at.clone(), true),
                );
                addresses(&member.value, at, found);
                at.pop();
            }
        }
        _ => {}
    }
}

/// One executed stage: its verb, its adapter's table, its disposition records and
/// the JSON document on one of its two sides, which supplies the addresses.
pub(super) struct Stage<'a> {
    pub id: &'a str,
    pub verb: &'a str,
    pub adapter: &'static Adapter,
    pub names: [&'a str; 2],
    pub dispositions: &'a [u8],
    pub json: &'a [u8],
    pub json_is_source: bool,
    pub rules_view: &'a str,
    /// The step's metrics record; the view's unit counts must be the record's.
    pub record: &'a Record,
}
/// One carried typed value: where it sits and which table rule carried it.
struct Unit {
    address: Vec<Seg>,
    key: bool,
    document: bool,
    rule: usize,
}
struct Read {
    units: Vec<Unit>,
    excluded: u64,
    policy: String,
    reason: String,
}
/// The native type path of one unit.
fn types(unit: &Value) -> Option<Vec<&str>> {
    unit["path"]
        .as_array()
        .map(|path| path.iter().filter_map(Value::as_str).collect())
}
fn read(stage: &Stage<'_>, limits: &Limits) -> Result<Read> {
    let bad = |message: &str| {
        Error::invalid(
            "docs_showcase",
            format!("{} dispositions: {message}", stage.id),
        )
    };
    let records: Vec<Value> =
        serde_json::from_slice(stage.dispositions).map_err(|error| bad(&error.to_string()))?;
    let document = regen_formats::json::Document::parse(stage.json, limits)?;
    let mut found = BTreeMap::new();
    addresses(document.root(), &mut Vec::new(), &mut found);
    let mut read = Read {
        units: Vec::new(),
        excluded: 0,
        policy: String::new(),
        reason: String::new(),
    };
    for record in &records {
        let (unit, output) = (
            &record["unit"],
            record["outputs"]
                .as_array()
                .and_then(|outputs| outputs.first()),
        );
        let (Some(universe), Some(path), Some(disposition)) = (
            unit["universe"].as_str(),
            types(unit),
            record["disposition"].as_str(),
        ) else {
            return Err(bad("a record lacks its unit or disposition"));
        };
        let target = output.and_then(types);
        let rule = stage.adapter.observed(universe, &path, target.as_deref())
            .ok_or_else(|| bad(&format!("the {} table has no rule for a {universe} unit of type {path:?} with target {target:?}", stage.adapter.id)))?;
        let index = stage
            .adapter
            .rules
            .iter()
            .position(|candidate| std::ptr::eq(candidate, rule))
            .ok_or_else(|| bad("rule outside its table"))?;
        if universe != "typed_values" {
            if disposition != "excluded" {
                return Err(bad("a spelling unit is not excluded"));
            }
            let policy = record["policy"]["id"]
                .as_str()
                .ok_or_else(|| bad("an exclusion names no policy"))?;
            if !read.policy.is_empty() && read.policy != policy {
                return Err(bad("exclusions name more than one policy"));
            }
            (read.policy, read.reason) = (
                policy.to_owned(),
                record["reason"].as_str().unwrap_or_default().to_owned(),
            );
            read.excluded += 1;
            continue;
        }
        if !matches!(disposition, "mapped" | "passthrough") {
            return Err(bad(
                "a typed value is not carried; this view draws carried values only",
            ));
        }
        if path.is_empty() {
            read.units.push(Unit {
                address: Vec::new(),
                key: false,
                document: true,
                rule: index,
            });
            continue;
        }
        let side = if stage.json_is_source {
            Some(&unit["span"])
        } else {
            output.map(|output| &output["span"])
        };
        let (Some(start), Some(end)) = (
            side.and_then(|side| side["start"].as_u64()),
            side.and_then(|side| side["end"].as_u64()),
        ) else {
            return Err(bad("a typed value has no span on the JSON side"));
        };
        let (address, key) = found
            .get(&(start as usize, end as usize))
            .cloned()
            .ok_or_else(|| bad("a typed value does not address a JSON value or member name"))?;
        read.units.push(Unit {
            address,
            key,
            document: false,
            rule: index,
        });
    }
    if read.units.is_empty() {
        return Err(bad("no typed value"));
    }
    Ok(read)
}
/// Parts that share a rule, by the names a reader sees.
struct Draft {
    rule: usize,
    key: bool,
    names: Vec<String>,
    count: u64,
    opens: Option<String>,
}
fn fold(drafts: &mut Vec<Draft>, unit: &Unit, name: String) {
    match drafts
        .iter_mut()
        .find(|draft| draft.rule == unit.rule && draft.key == unit.key && draft.opens.is_none())
    {
        Some(draft) => {
            draft.count += 1;
            if !draft.names.contains(&name) {
                draft.names.push(name);
            }
        }
        None => drafts.push(Draft {
            rule: unit.rule,
            key: unit.key,
            names: vec![name],
            count: 1,
            opens: None,
        }),
    }
}
/// Everything below `prefix`, array items folded into `[*]`, grouped by rule. Names are relative to `from`.
fn flat(units: &[Unit], prefix: &[Seg], from: usize) -> Vec<Draft> {
    let mut drafts = Vec::new();
    for unit in units.iter().filter(|unit| {
        !unit.document && unit.address.len() > prefix.len() && unit.address.starts_with(prefix)
    }) {
        // A member name is told by itself; a value by its place.
        let name = match (unit.key, unit.address.last()) {
            (true, Some(Seg::Key(key))) => key.clone(),
            _ => shown(&unit.address[from..], true),
        };
        fold(&mut drafts, unit, name);
    }
    drafts
}
fn band(adapter: &Adapter, draft: &Draft, opens: Option<&str>) -> Result<Value> {
    let rule = &adapter.rules[draft.rule];
    let Some(target) = rule.effect.target() else {
        return Err(Error::invalid(
            "docs_showcase",
            "a carried value follows a rule that carries nothing",
        ));
    };
    let (names, source) = (listed(&draft.names), rule.source.unwrap_or(&[]));
    let mut value = json!({"label":rule_label(rule),"state":"mapped","count":draft.count,
        "source":{"label":names,"kind":word(source)},"target":{"label":names,"kind":word(target)}});
    if !rule.when.is_empty() {
        value["detail"] = json!(format!("This rule applies to: {}.", rule.when));
    }
    if let Some(opens) = opens {
        value["opens"] = json!(opens);
    }
    Ok(value)
}
/// The stage as views: the document by its top-level members, each with the rule
/// that carried it, then one view per member whose content needs more than two rows.
pub(super) fn stage_views(stage: &Stage<'_>, limits: &Limits) -> Result<Vec<Value>> {
    let read = read(stage, limits)?;
    let (units, adapter) = (&read.units, stage.adapter);
    let counted = |id: &str| stage.record.metric(id).and_then(|metric| metric.value);
    if counted("coverage.typed_values") != Some(units.len() as u64)
        || counted("loss.units") != Some(read.excluded)
    {
        return Err(Error::invalid(
            "docs_showcase",
            format!(
                "{}: the view and the metrics record count different units",
                stage.id
            ),
        ));
    }
    let mut drafts: Vec<Draft> = Vec::new();
    for unit in units.iter().filter(|unit| unit.document) {
        fold(&mut drafts, unit, "whole document".to_owned());
    }
    for unit in units
        .iter()
        .filter(|unit| !unit.document && unit.address.is_empty())
    {
        fold(&mut drafts, unit, "root".to_owned());
    }
    for unit in units
        .iter()
        .filter(|unit| unit.key && unit.address.len() == 1)
    {
        fold(&mut drafts, unit, shown(&unit.address, true));
    }
    let mut groups: Vec<(String, Vec<Draft>)> = Vec::new();
    for unit in units
        .iter()
        .filter(|unit| !unit.document && !unit.key && unit.address.len() == 1)
    {
        let name = shown(&unit.address, true);
        let inside = flat(units, &unit.address, 0);
        if inside.is_empty() {
            fold(&mut drafts, unit, name);
            continue;
        }
        // A member with content takes its own row; little content follows it here, more opens as a view.
        let opens = (inside.len() > 2).then(|| format!("{}-{}", stage.id, slug(&name)));
        drafts.push(Draft {
            rule: unit.rule,
            key: false,
            names: vec![name.clone()],
            count: 1,
            opens: opens.clone(),
        });
        if opens.is_some() {
            groups.push((name, flat(units, &unit.address, 1)));
        } else {
            drafts.extend(inside);
        }
    }
    let mut rules = drafts
        .iter()
        .map(|draft| band(adapter, draft, draft.opens.as_deref()))
        .collect::<Result<Vec<_>>>()?;
    if read.excluded > 0 {
        rules.push(json!({"label":format!("excluded: {}", read.policy),"state":"excluded","count":read.excluded,
            "source":{"label":"Syntax, punctuation and spacing"},"detail":clip(&read.reason, 200)}));
    }
    let shown_units: u64 = drafts.iter().map(|draft| draft.count).sum();
    let mut views = vec![
        json!({"id":stage.id,"level":"transformation","title":stage.verb,"unit":"units","source":stage.names[0],"target":stage.names[1],"adapter":stage.rules_view,"rules":rules,
        "summary":clip(&format!("{} typed values of {} arrive in {}: {shown_units} are drawn here by member and rule, the rest inside the members that open. {} syntax and spacing units are excluded under {}.",
            units.len(), stage.names[0], stage.names[1], read.excluded, read.policy), 280)}),
    ];
    for (name, drafts) in &groups {
        let inside: u64 = drafts.iter().map(|draft| draft.count).sum();
        views.push(json!({"id":format!("{}-{}", stage.id, slug(name)),"level":"transformation","title":clip(name, 40),"unit":"units",
            "source":clip(&format!("{name} in {}", stage.names[0]), 40),"target":clip(&format!("{name} in {}", stage.names[1]), 40),
            "rules":drafts.iter().map(|draft| band(adapter, draft, None)).collect::<Result<Vec<_>>>()?,
            "summary":clip(&format!("The {inside} typed values inside {name}, grouped by the rule that carried them. Array items are folded into [*]."), 280)}));
    }
    if views.iter().any(|view| {
        view["rules"]
            .as_array()
            .is_none_or(|rules| rules.is_empty() || rules.len() > 12)
    }) {
        return Err(Error::invalid(
            "docs_showcase",
            format!(
                "{}: a view needs 1–12 rules; group the document further",
                stage.id
            ),
        ));
    }
    Ok(views)
}
/// An adapter's table as a view. Rules that keep a type unchanged share one row;
/// units without a counterpart share another, under the policy this run recorded.
pub(super) fn adapter_view(
    id: &str,
    adapter: &'static Adapter,
    names: [&str; 2],
    policy: &str,
) -> Value {
    let kept = |rule: &&Rule| matches!(rule.effect.target(), Some(target) if rule.when.is_empty() && rule.source.is_some_and(|source| word(source) == word(target)));
    let same: Vec<String> = adapter
        .rules
        .iter()
        .filter(kept)
        .map(|rule| word(rule.source.unwrap_or(&[])))
        .collect();
    let mut rules = Vec::new();
    if same.len() > 1 {
        rules.push(json!({"label":"same type","state":"mapped","count":same.len(),"source":{"label":listed(&same)},"target":{"label":listed(&same)}}));
    }
    let (mut carried, mut refused, mut spelling) = (0, 0, Vec::new());
    for rule in adapter.rules {
        let source =
            json!({"label":rule.source.map_or_else(|| "value".to_owned(), word),"kind":rule.when});
        match rule.effect {
            Effect::Mapped { target } | Effect::Rewritten { target } => {
                carried += 1;
                if same.len() > 1 && kept(&rule) {
                    continue;
                }
                rules.push(json!({"label":"carried","state":"mapped","source":source,"target":{"label":word(target)}}));
            }
            Effect::Refused { code } => {
                refused += 1;
                rules.push(json!({"label":format!("refused: {code}"),"state":"refused","source":source,"detail":format!("The conversion stops with {code} and writes no output.")}));
            }
            Effect::Excluded => spelling.push(rule.universe.replace('_', " ")),
        }
    }
    if !spelling.is_empty() {
        rules.push(json!({"label":format!("excluded: {policy}"),"state":"excluded","count":spelling.len(),"source":{"label":listed(&spelling)},
            "detail":format!("No counterpart in {}. A run excludes these units only under a loss policy it selects and records; this run recorded {policy}.", names[1])}));
    }
    let trip = adapter.round_trip.map_or_else(String::new, |trip| format!(" Back through {}: pre-formatted input returns as the same {}, other input as equal values ({}); {}.", trip.inverse, trip.preformatted, trip.otherwise, trip.except));
    json!({"id":id,"level":"adapter","title":clip(&format!("{} to {} rules", names[0], names[1]), 40),"unit":"rules","source":names[0],"target":names[1],"rules":rules,
        "summary":clip(&format!("{}, for any input: {carried} kinds of unit are carried, {refused} refused with a code, spelling has no counterpart.{trip}", adapter.id), 280)})
}
/// The executed refusal: the value the conversion stopped at, and everything it therefore never wrote.
pub(super) fn refusal_view(
    [id, verb, rules_view]: [&str; 3],
    input: &[u8],
    names: [&str; 2],
    rejection: &Value,
    adapter: &'static Adapter,
    record: &Record,
    limits: &Limits,
) -> Result<Value> {
    let bad = |message: &str| Error::invalid("docs_showcase", format!("{id}: {message}"));
    let (Some(code), Some(offset)) = (rejection["code"].as_str(), rejection["offset"].as_u64())
    else {
        return Err(bad("the refusal names no code or offset"));
    };
    let rule = adapter
        .refusal(code)
        .ok_or_else(|| bad("the adapter table does not declare this refusal"))?;
    let document = regen_formats::json::Document::parse(input, limits)?;
    let mut found = BTreeMap::new();
    addresses(document.root(), &mut Vec::new(), &mut found);
    let place = found
        .iter()
        .find(|(span, (_, key))| span.0 as u64 == offset && !key)
        .map(|(_, (address, _))| shown(address, false))
        .ok_or_else(|| bad("the refusal offset addresses no value"))?;
    let mut total = 0u64;
    regen_formats::source_units(
        Profile::Json,
        input,
        "unsupported-input",
        limits,
        &NeverCancel,
        |unit| {
            total += u64::from(*unit.universe == regen_core::contracts::Universe::TypedValues);
            Ok(())
        },
    )?;
    let place = if place.is_empty() {
        "root".to_owned()
    } else {
        place
    };
    if record
        .metric("refusal.unwritten")
        .and_then(|metric| metric.value)
        != Some(total.saturating_sub(1))
    {
        return Err(bad("the view and the metrics record count different units"));
    }
    let mut rules = vec![
        json!({"label":rule_label(rule),"state":"refused","count":1,"source":{"label":clip(&place, 48),"kind":rule.source.map_or_else(String::new, word)},
        "detail":clip(rejection["message"].as_str().unwrap_or(code), 200)}),
    ];
    if total > 1 {
        rules.push(json!({"label":"not written","state":"omitted","count":total - 1,"source":{"label":"Every other typed value"},
            "detail":"The conversion stops at the first refusal, so nothing is written for the values around it."}));
    }
    Ok(
        json!({"id":id,"level":"transformation","title":verb,"unit":"units","source":names[0],"target":names[1],"adapter":rules_view,"rules":rules,
        "summary":clip(&format!("The conversion reaches {place} at byte {offset}, stops with {code} and writes nothing: {} has no output.", names[0]), 280)}),
    )
}
/// A context pointer as a reader writes it, array items folded into `[*]`.
fn pointer_name(pointer: &str) -> String {
    let mut text = String::new();
    for part in pointer.split('/').skip(1) {
        if !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()) {
            text.push_str("[*]");
            continue;
        }
        if !text.is_empty() {
            text.push('.');
        }
        text.push_str(&part.replace("~1", "/").replace("~0", "~"));
    }
    if text.is_empty() {
        "root".to_owned()
    } else {
        text
    }
}
struct RenderGroup {
    name: String,
    kind: String,
    rule: String,
    carried: bool,
    count: u64,
    ranges: Vec<String>,
    places: Vec<String>,
    exact: bool,
    reason: String,
}

fn collect_render_groups(
    id: &str,
    coverage: &Value,
    templates: &[(&str, &str, &[u8])],
) -> Result<Vec<RenderGroup>> {
    let bad = |message: &str| Error::invalid("docs_showcase", format!("{id}: {message}"));
    let mut groups: Vec<RenderGroup> = Vec::new();
    for value in coverage["values"]
        .as_array()
        .ok_or_else(|| bad("the coverage record lists no values"))?
    {
        let (Some(pointer), Some(kind), Some(state)) = (
            value["pointer"].as_str(),
            value["kind"].as_str(),
            value["state"].as_str(),
        ) else {
            return Err(bad("a coverage value lacks its pointer, kind or state"));
        };
        let (mut expressions, mut ranges, mut places, mut exact) =
            (Vec::new(), Vec::new(), Vec::new(), true);
        for output in value["outputs"].as_array().map_or(&[][..], Vec::as_slice) {
            let (span, Some(start), Some(end)) = (
                &output["template"],
                output["start"].as_u64(),
                output["end"].as_u64(),
            ) else {
                return Err(bad("a report range lacks its bounds"));
            };
            let (_, label, bytes) = templates
                .iter()
                .find(|template| span["artifact_id"] == template.0)
                .ok_or_else(|| bad("a report range names an unknown template"))?;
            // The rule is the template expression itself, read from the template at its recorded span.
            let expression = span["start"]
                .as_u64()
                .zip(span["end"].as_u64())
                .and_then(|(from, to)| bytes.get(from as usize..to as usize))
                .and_then(|text| std::str::from_utf8(text).ok())
                .ok_or_else(|| bad("a template span is outside its template"))?
                .to_owned();
            if !expressions.contains(&expression) {
                expressions.push(expression);
            }
            ranges.push(format!("{start}–{end}"));
            if !places.iter().any(|place| place == label) {
                places.push((*label).to_owned());
            }
            exact &= output["read_back"] == true;
        }
        let carried = state == "carried";
        let reason = value["reason"].as_str().unwrap_or_default();
        let rule = if carried {
            clip(&expressions.join(", "), 48)
        } else {
            reason.replace('_', " ")
        };
        if rule.is_empty() {
            return Err(bad(
                "a coverage value has neither a writing expression nor a reason",
            ));
        }
        let name = pointer_name(pointer);
        match groups
            .iter_mut()
            .find(|group| group.name == name && group.rule == rule && group.carried == carried)
        {
            Some(group) => {
                group.count += 1;
                group.ranges.extend(ranges);
                group.exact &= exact;
                for place in places {
                    if !group.places.contains(&place) {
                        group.places.push(place);
                    }
                }
            }
            None => groups.push(RenderGroup {
                name,
                kind: kind.to_owned(),
                rule,
                carried,
                count: 1,
                ranges,
                places,
                exact,
                reason: coverage["reasons"][reason]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
            }),
        }
    }
    Ok(groups)
}

fn render_group_rule(group: &RenderGroup, method: &str) -> Value {
    if !group.carried {
        return json!({
            "label": group.rule,
            "state": "omitted",
            "count": group.count,
            "source": {"label": clip(&group.name, 48), "kind": group.kind},
            "detail": clip(&group.reason, 200)
        });
    }
    let mut ranges = group.ranges.clone();
    if let Some(first) = ranges.first_mut() {
        *first = format!("bytes {first}");
    }
    let place_kind = match group.places.as_slice() {
        [only] => clip(only, 32),
        many => format!("{} templates", many.len()),
    };
    json!({
        "label": group.rule,
        "state": "mapped",
        "count": group.count,
        "source": {"label": clip(&group.name, 48), "kind": group.kind},
        "target": {"label": listed(&ranges), "kind": place_kind},
        "detail": if group.exact {
            format!("Each range reads back as the value's own text ({method}).")
        } else {
            "A written range does not read back as the value's own text.".to_owned()
        }
    })
}

fn template_text_totals(rendered: &regen_render::template::Rendered) -> (u64, u64) {
    use regen_render::template::Observation;
    let kind = |enter: usize| match rendered.observations.get(enter) {
        Some(Observation::Enter { kind, .. }) => Some(*kind),
        _ => None,
    };
    let (mut runs, mut bytes) = (0u64, 0u64);
    for event in &rendered.observations {
        if let Observation::Emit {
            start,
            end,
            occurrences,
            ..
        } = event
            && occurrences.last().and_then(|&enter| kind(enter)) == Some("text")
        {
            runs += 1;
            bytes += (end - start) as u64;
        }
    }
    (runs, bytes)
}

/// The report as a view, from this run's coverage record and template observations:
/// each context value with the template expression that wrote it and the report
/// bytes it wrote, each absent value with its recorded reason, and the bytes the
/// templates wrote themselves.
pub(super) fn render_view(
    [id, verb, rules_view]: [&str; 3],
    names: [&str; 2],
    coverage: &Value,
    templates: &[(&str, &str, &[u8])],
    rendered: &regen_render::template::Rendered,
) -> Result<Value> {
    let bad = |message: &str| Error::invalid("docs_showcase", format!("{id}: {message}"));
    let groups = collect_render_groups(id, coverage, templates)?;
    let method = coverage["read_back"]["method"]
        .as_str()
        .unwrap_or("text")
        .replace('_', " ");
    let mut rules: Vec<Value> = groups
        .iter()
        .filter(|group| group.carried)
        .map(|group| render_group_rule(group, &method))
        .collect();
    rules.extend(
        groups
            .iter()
            .filter(|group| !group.carried)
            .map(|group| render_group_rule(group, &method)),
    );
    let (runs, bytes) = template_text_totals(rendered);
    if runs > 0 {
        rules.push(json!({"label":"template text","state":"mapped","count":runs,"target":{"label":"Markup and labels","kind":format!("{bytes} bytes")},
            "detail":"Report bytes the templates write themselves; no context value contributes to them."}));
    }
    if rules.is_empty() || rules.len() > 12 {
        return Err(bad(
            "the report view needs 1–12 rules; group the context further",
        ));
    }
    let (covered, total) = (
        coverage["measure"]["covered"].as_u64().unwrap_or(0),
        coverage["measure"]["total"].as_u64().unwrap_or(0),
    );
    Ok(
        json!({"id":id,"level":"transformation","title":verb,"unit":"units","source":names[0],"target":names[1],"adapter":rules_view,"rules":rules,
        "summary":clip(&format!("{covered} of {total} scalar values of {} reach {} through the template expressions drawn here, with the report bytes each wrote; {bytes} of {} report bytes are the templates' own text.",
            names[0], names[1], rendered.bytes.len()), 280)}),
    )
}

/// Multi-level report views when a context holds more than 12 expression groups:
/// top-level scalars stay on the main view while repeated sections open sub-views.
pub(super) fn grouped_render_views(
    [id, verb, rules_view]: [&str; 3],
    names: [&str; 2],
    coverage: &Value,
    templates: &[(&str, &str, &[u8])],
    rendered: &regen_render::template::Rendered,
) -> Result<Vec<Value>> {
    let bad = |message: &str| Error::invalid("docs_showcase", format!("{id}: {message}"));
    let groups = collect_render_groups(id, coverage, templates)?;
    let method = coverage["read_back"]["method"]
        .as_str()
        .unwrap_or("text")
        .replace('_', " ");
    let mut top = Vec::new();
    let mut rows = Vec::new();
    let mut files = Vec::new();
    let mut sources = Vec::new();
    let mut omitted = Vec::new();
    for group in groups {
        if !group.carried {
            omitted.push(group);
        } else if group.name.starts_with("rows[*].") {
            rows.push(group);
        } else if group.name.starts_with("files[*].") {
            files.push(group);
        } else if group.name.ends_with("_text") {
            sources.push(group);
        } else {
            top.push(group);
        }
    }
    let mut rules: Vec<Value> = top
        .iter()
        .map(|group| render_group_rule(group, &method))
        .collect();
    let source_names: Vec<String> = sources.iter().map(|group| group.name.clone()).collect();
    let source_list = if source_names.is_empty() {
        "sources".to_owned()
    } else {
        listed(&source_names)
    };
    let mut subviews = Vec::new();
    for (sub_id, title, source_label, target_label, section_label, bucket) in [
        (
            format!("{id}-rows"),
            "Requirement trace",
            "rows[*]",
            "Requirement trace",
            "row expressions",
            &rows,
        ),
        (
            format!("{id}-files"),
            "Artifact inventory",
            "files[*]",
            "Artifact inventory",
            "file expressions",
            &files,
        ),
        (
            format!("{id}-sources"),
            "Generated target files",
            source_list.as_str(),
            "Generated target files",
            "file disclosures",
            &sources,
        ),
    ] {
        if bucket.is_empty() {
            continue;
        }
        let count: u64 = bucket.iter().map(|group| group.count).sum();
        let all_exact = bucket.iter().all(|group| group.exact);
        rules.push(json!({
            "label": format!("{} {section_label}", bucket.len()),
            "state": "mapped",
            "count": count,
            "source": {"label": source_label, "kind": format!("{count} scalars")},
            "target": {"label": target_label, "kind": "HTML section"},
            "detail": if all_exact {
                format!("All {count} values read back from their recorded report byte ranges ({method}).")
            } else {
                "At least one range did not read back as its value.".to_owned()
            },
            "opens": sub_id
        }));
        let sub_rules: Vec<Value> = bucket
            .iter()
            .map(|group| render_group_rule(group, &method))
            .collect();
        if sub_rules.is_empty() || sub_rules.len() > 12 {
            return Err(bad("a grouped render sub-view needs 1–12 rules"));
        }
        subviews.push(json!({
            "id": sub_id,
            "level": "transformation",
            "title": clip(title, 40),
            "unit": "values",
            "source": clip(&format!("{source_label} in {}", names[0]), 40),
            "target": clip(&format!("{target_label} in {}", names[1]), 40),
            "rules": sub_rules,
            "summary": clip(&format!("The {count} scalar values inside {source_label}, with the exact Tera expression and report byte ranges that wrote each one."), 280)
        }));
    }
    rules.extend(
        omitted
            .iter()
            .map(|group| render_group_rule(group, &method)),
    );
    let (runs, bytes) = template_text_totals(rendered);
    if runs > 0 {
        rules.push(json!({
            "label": "template text",
            "state": "mapped",
            "count": runs,
            "target": {"label": "Markup and labels", "kind": format!("{bytes} bytes")},
            "detail": "Report bytes the template writes itself; no context value contributes to them."
        }));
    }
    if rules.is_empty() || rules.len() > 12 {
        return Err(bad(
            "the grouped report view needs 1–12 rules; group the context further",
        ));
    }
    let (covered, total) = (
        coverage["measure"]["covered"].as_u64().unwrap_or(0),
        coverage["measure"]["total"].as_u64().unwrap_or(0),
    );
    let mut views = vec![json!({
        "id": id,
        "level": "transformation",
        "title": verb,
        "unit": "values",
        "source": names[0],
        "target": names[1],
        "adapter": rules_view,
        "rules": rules,
        "summary": clip(&format!("{covered} of {total} scalar values of {} reach {} through observed Tera expressions; open a section row to inspect its expressions and byte ranges. {bytes} of {} bytes are template text.",
            names[0], names[1], rendered.bytes.len()), 280)
    })];
    views.extend(subviews);
    Ok(views)
}
/// The template engine's node rules as a view, with the escaping this run's policy selected.
pub(super) fn template_rules_view(
    id: &str,
    names: [&str; 2],
    policy: &regen_render::template::Policy,
    unread: &str,
) -> Value {
    use regen_render::template::{NODE_RULES, OutputContext, Writes};
    let context = match policy.context {
        OutputContext::HtmlText => "HTML text",
        OutputContext::PlainText => "plain text",
    };
    let mut rules: Vec<Value> = NODE_RULES.iter().map(|rule| {
        let node = match rule.kind { "text" => "template text".to_owned(), "interpolation" => "{{ expression }}".to_owned(), kind => format!("{{% {kind} %}}") };
        let source = json!({"label":node,"kind":if rule.reads { "reads a value" } else { "reads nothing" }});
        match rule.writes {
            Writes::Template => json!({"label":"copied unchanged","state":"mapped","source":source,"target":{"label":"the same bytes"}}),
            Writes::Value => json!({"label":format!("escaped as {context}"),"state":"mapped","source":source,"target":{"label":"the value's text"},
                "detail":format!("The value is looked up in the context by name and written for the {context} context; values are {}.", if policy.trusted_safe { "trusted as safe markup" } else { "never trusted as markup" })}),
            Writes::Nothing => json!({"label":if rule.reads { "decides, writes nothing" } else { "writes nothing itself" },"state":"omitted","source":source,
                "detail":"The node writes no bytes of its own; output comes from the nodes inside it."}),
        }
    }).collect();
    rules.push(json!({"label":"never written","state":"omitted","source":{"label":"a value no node reads"},"detail":clip(unread, 200)}));
    let (carried, silent) = (
        NODE_RULES
            .iter()
            .filter(|rule| rule.writes != Writes::Nothing)
            .count(),
        NODE_RULES
            .iter()
            .filter(|rule| rule.writes == Writes::Nothing)
            .count(),
    );
    json!({"id":id,"level":"adapter","title":"Template rules","unit":"rules","source":names[0],"target":names[1],"rules":rules,
        "summary":format!("What the template engine does with any context: {carried} kinds of node write report bytes, {silent} only steer the nodes inside them, and a value reaches the report only through an expression that reads it.")})
}
/// The comparison as a view: every top-level member of the two documents with the
/// relation that holds between them, decided by the comparison's own function.
pub(super) fn compare_view(
    [id, verb, rules_view]: [&str; 3],
    names: [&str; 2],
    left: &[u8],
    right: &[u8],
    limits: &Limits,
) -> Result<Value> {
    use regen_formats::json::{Document, Kind};
    let (a, b) = (
        Document::parse(left, limits)?,
        Document::parse(right, limits)?,
    );
    let (Kind::Object(first), Kind::Object(second)) = (&a.root().kind, &b.root().kind) else {
        return Err(Error::invalid(
            "docs_showcase",
            "the compared documents are not objects",
        ));
    };
    let equal = |one: &[u8], other: &[u8], relation| {
        crate::format_cli::reconstruction_equal(one, other, relation, limits)
    };
    // Rows in document order, grouped by the relation that holds: identical bytes, equal values, different, or absent.
    let mut groups: Vec<(&str, &str, Vec<String>)> = Vec::new();
    for (place, member) in first.iter().enumerate() {
        let mine = &left[member.value.span.start..member.value.span.end];
        let (label, state) = match second.get(place).filter(|other| other.key == member.key) {
            Some(other) => {
                let theirs = &right[other.value.span.start..other.value.span.end];
                if equal(mine, theirs, "bytes")? {
                    ("identical bytes", "mapped")
                } else if equal(mine, theirs, "json-values")? {
                    ("equal values, other bytes", "mapped")
                } else {
                    ("values differ", "omitted")
                }
            }
            None => ("no member at this place", "omitted"),
        };
        match groups.iter_mut().find(|group| group.0 == label) {
            Some(group) => group.2.push(member.key.to_string()),
            None => groups.push((label, state, vec![member.key.to_string()])),
        }
    }
    let mut rules: Vec<Value> = groups.iter().map(|(label, state, members)| {
        let part = json!({"label":listed(members),"kind":if members.len() == 1 { "member".to_owned() } else { format!("{} members", members.len()) }});
        if *state == "mapped" { json!({"label":label,"state":state,"count":members.len(),"source":part,"target":part}) }
        else { json!({"label":label,"state":state,"count":members.len(),"source":part,"detail":"The comparison found no equal counterpart at the same place in the other document."}) }
    }).collect();
    if second.len() > first.len() {
        rules.push(json!({"label":"only in the second","state":"mapped","count":second.len() - first.len(),"target":{"label":listed(&second[first.len()..].iter().map(|member| member.key.to_string()).collect::<Vec<_>>())}}));
    }
    if rules.is_empty() || rules.len() > 12 {
        return Err(Error::invalid(
            "docs_showcase",
            "the comparison view needs 1–12 rules",
        ));
    }
    let whole = if equal(left, right, "bytes")? {
        "the same bytes"
    } else if equal(left, right, "json-values")? {
        "equal values with other bytes"
    } else {
        "different values"
    };
    Ok(
        json!({"id":id,"level":"transformation","title":verb,"unit":"units","source":names[0],"target":names[1],"adapter":rules_view,"rules":rules,
        "summary":clip(&format!("{} and {} are compared member by member, in order, with the function that decides the round trip; as whole documents they are {whole}.", names[0], names[1]), 280)}),
    )
}
/// The launch branch has its own four-field observation contract. In
/// particular it must never inherit the report's scalar coverage or grade.
pub(super) fn launch_reviews(
    launch: &launch::Launch,
    views: &mut Vec<Value>,
    source: &str,
) -> Result<[Value; 3]> {
    let deployment = source == "design";
    let mapped = |source: &str, label: &str, target: &str| json!({"source":{"label":source},"label":label,"target":{"label":target},"state":"mapped"});
    let projection = &launch.nixos.receipt["projection"];
    let args = projection["args"]
        .as_array()
        .ok_or_else(|| Error::missing("launch arguments"))?;
    let argument = |index: usize| {
        args.get(index)
            .and_then(Value::as_str)
            .ok_or_else(|| Error::missing("release check argument"))
    };
    let mut rules = vec![
        mapped("service.name", "Workload name", "metadata.name"),
        mapped("service.port", "Check argument", argument(1)?),
        mapped("revision", "Exact integer", argument(2)?),
        mapped("regions[0]", "First region", "PUBLIC_REGION"),
    ];
    let name = if deployment {
        rules.extend([
            mapped("image + launch-settings", "Match launch pin", "image"),
            json!({"label":"Template guard","state":"mapped","count":7,"target":{"label":"v1, Pod, main, Never, +3","kind":"passive guards"},
                "detail":"Supplied by launch-pod.json.tera: v1, Pod, main, check-release-routing, --no-activate, PUBLIC_REGION and restartPolicy Never."}),
            json!({"source":{"label":"title, description","kind":"launch-settings"},"label":"Outside Pod JSON","state":"excluded","count":2,
                "detail":"Used by the HTML index branch of launch-pod.json.tera; omitted from ledger.pod.json."}),
        ]);
        "Launch design"
    } else {
        rules.extend([
            mapped("Launch settings","Pinned image","image"),
            json!({"source":{"label":"enabled, owner, title"},"label":"Outside launch","state":"excluded","detail":"Release metadata grants no authority to activate a service."}),
            json!({"source":{"label":"Other regions and routes"},"label":"Outside launch","state":"excluded","detail":"The check selects one region and publishes no network routes."}),
        ]);
        "Rebuilt JSON"
    };
    let mut prepare_view = json!({
        "id":"prepare-pod","level":"transformation","title":"Prepare Pod",
        "source":name,"target":"Pod JSON","unit":"fields","rules":rules,
        "summary":"Render a one-shot release check, not the service. The template supplies the command and disables activation. The image pin comes from the launch settings."
    });
    if deployment {
        prepare_view["adapter"] = json!("rules-pod-template");
    }
    views.push(prepare_view);
    let mut prepare_check = json!({
        "view":"prepare-pod","outcome":"held","title":"Pod matches the routing check",
        "summary":"The Pod carries the service name, port, exact revision and first region into a non-activating check.",
        "facts":[
            {"label":"Workload","value":projection["workload_id"]},
            {"label":"Port argument","value":argument(1)?},
            {"label":"Revision argument","value":argument(2)?},
            {"label":"PUBLIC_REGION","value":projection["env"]["PUBLIC_REGION"]},
            {"label":"Activation guard","value":argument(3)?}
        ]
    });
    if deployment {
        prepare_check["measure"] = json!({"covered":5,"total":5,"unit":"fields"});
        prepare_check["reversible"] = json!("none");
    }
    let prepare =
        json!({"from":source,"to":"launch-pod","label":"Prepare Pod","check":prepare_check});
    let mut branch = |candidate: &regen_formats::workload::Projection,
                      id: &str,
                      target: &str,
                      label: &str,
                      fields: [&str; 4],
                      boundary: &str,
                      adapter: &str,
                      extra_rules: Vec<Value>| {
        let receipt = &candidate.receipt;
        let mut rules = ["metadata.name", "image", "args", "env"]
            .into_iter()
            .zip([
                "Logical name",
                "Image pin",
                "Ordered arguments",
                "Public environment",
            ])
            .zip(fields)
            .map(|((source, rule), output)| mapped(source, rule, output))
            .collect::<Vec<_>>();
        if deployment {
            rules.extend(extra_rules);
        }
        let mut view = json!({"id":id,"level":"transformation","title":label,
            "source":"Pod JSON","target":target,"unit":"launch fields","rules":rules,"summary":boundary});
        if deployment {
            view["adapter"] = json!(adapter);
        }
        views.push(view);
        let exact_reverse = receipt["checks"]["exact_reverse_bytes"] == true;
        let equal_projection = receipt["checks"]["equal_projection"] == true;
        let mut check = json!({
            "view":id,"title":format!("{label} launch fields match"),
            "summary":boundary,
            "outcome":if equal_projection && exact_reverse { "held" } else { "failed" },
            "facts":[
                {"label":"Candidate","value":candidate.candidate_name},
                {"label":"Review","value":receipt["decision"]},
                {"label":"Pod SHA-256","value":receipt["source"]["sha256"]},
                {"label":"Candidate SHA-256","value":receipt["candidate"]["sha256"]},
                {"label":"Reverse Pod SHA-256","value":receipt["checks"]["reverse"]["sha256"]}
            ]
        });
        if candidate.supplement.is_some() {
            check["evidence"] = json!("nixos-module");
        } else if deployment {
            check["evidence"] = json!("quadlet-receipt");
        }
        if deployment {
            check["measure"] = json!({"covered":4,"total":4,"unit":"launch fields"});
            check["reversible"] = json!(if exact_reverse { "bytes" } else { "none" });
        }
        json!({"from":"launch-pod","to":id,"label":label,"check":check})
    };
    let nixos = branch(
        &launch.nixos,
        "nixos-options",
        "NixOS options",
        "NixOS",
        ["containers key", "image", "cmd", "environment"],
        "NixOS OCI options reproduce the Pod bytes; candidate.nix is an unevaluated module fragment with autoStart disabled.",
        "rules-workload-nixos",
        vec![
            json!({"source":{"label":"restartPolicy: Never"},"label":"Passive guard","state":"mapped","target":{"label":"autoStart: false"},
                "detail":"Both profiles disable activation; candidate.nix stays unevaluated."}),
            json!({"source":{"label":"apiVersion, kind, name"},"label":"Fixed Pod guards","state":"excluded","count":3,
                "detail":"Checked as v1, Pod and main; replaced by the NixOS OCI envelope."}),
            json!({"label":"NixOS envelope","state":"mapped","count":2,"target":{"label":"backend, entrypoint"},
                "detail":"Fixed passive NixOS OCI fields: backend = podman and entrypoint = null."}),
        ],
    );
    let quadlet = branch(
        &launch.quadlet,
        "podman-quadlet",
        "Podman Quadlet",
        "Quadlet",
        ["Label", "Image", "Exec", "Environment"],
        "The passive Quadlet reproduces the Pod bytes; the generator and service manager have not run.",
        "rules-workload-quadlet",
        vec![
            json!({"source":{"label":"apiVersion, kind, name, restart"},"label":"Fixed Pod guards","state":"excluded","count":4,
                "detail":"Checked as v1, Pod, main and restartPolicy Never; Quadlet omits [Install] so no unit is enabled."}),
            json!({"label":"Passive section","state":"mapped","count":1,"target":{"label":"[Container]"},
                "detail":"Container-only section header without an [Install] section."}),
        ],
    );
    Ok([prepare, nixos, quadlet])
}

/// Level-2 adapter rule tables for the deployment-review showcase (`critx.workload-spec/2`).
pub(super) fn deployment_adapter_views(
    policy: &regen_render::template::Policy,
    unread: &str,
) -> Vec<Value> {
    let carried = |source: &str, kind: &str, label: &str, target: &str, detail: &str| json!({"label":label,"state":"mapped","source":{"label":source,"kind":kind},"target":{"label":target},"detail":detail});
    let refused = |source: &str, code: &str, detail: &str| json!({"label":format!("refused: {code}"),"state":"refused","source":{"label":source},"detail":detail});
    vec![
        json!({
            "id":"rules-compose-k8s","level":"adapter","title":"Compose to Kubernetes rules",
            "unit":"rules","source":"Compose YAML","target":"Kubernetes YAML",
            "summary":"critx.workload-spec/2 Compose-to-Kubernetes projection: emits apps/v1 Deployment plus v1 Service, maps probes and securityContext, and refuses unpinned tags or inline secrets.",
            "rules":[
                carried("services.<id>.image","@sha256: pin","preserved","Deployment.containers[0].image","Requires an explicit registry and lowercase 64-hex SHA-256 digest pin."),
                carried("services.<id>.ports","host:container/proto","reconstructed","Service.ports + containerPort","Splits published ports across v1 Service and containerPort."),
                carried("services.<id>.volumes","named/bind/tmpfs","reconstructed","volumeMounts + Pod volumes","Maps named volumes to PVC claims, tmpfs to emptyDir Memory, and preserves readOnly."),
                carried("user + read_only + cap_drop","hardening","preserved","container.securityContext","Carries runAsUser/Group, runAsNonRoot, readOnlyRootFilesystem, allowPrivilegeEscalation=false, and drop ALL."),
                carried("healthcheck + limits","probe + limits","reconstructed","readinessProbe + resources.limits","Maps exec healthcheck and timings to readinessProbe and CPU/memory limits."),
                refused("unpinned :latest tag","sha256_pin_required","Mutable image tags fail closed before emitting any Kubernetes manifest."),
                refused("inline credential or Secret data","inline_secret_forbidden","Secret literals and Kubernetes Secret data/stringData fail closed without echoing.")
            ]
        }),
        json!({
            "id":"rules-compose-terraform","level":"adapter","title":"Compose to Terraform HCL rules",
            "unit":"rules","source":"Compose YAML","target":"Terraform HCL",
            "summary":"critx.workload-spec/2 Compose-to-Terraform projection: emits tofu fmt-exact kreuzwerker/docker HCL2 and refuses provisioners, external data sources, unpinned tags, or inline secrets.",
            "rules":[
                carried("services.<id>.image","@sha256: pin","preserved","docker_container.<id>.image","Carries the exact SHA-256 pinned image reference."),
                carried("ports + volumes + tmpfs","mappings","preserved","ports / volumes / mounts blocks","Maps published ports, named/bind volumes, and tmpfs mounts to typed HCL2 blocks."),
                carried("user + read_only + cap_drop","hardening","preserved","user / read_only / security_opts / capabilities","Carries non-root UID/GID, read_only, no-new-privileges, and capabilities.drop."),
                carried("healthcheck + limits + restart","probe + resources","preserved","healthcheck / cpus / memory / restart","Maps healthcheck block, CPU string, MiB integer memory limit, and restart policy."),
                refused("replicas > 1 on single host","blocked","Single-host docker_container cannot satisfy multi-replica surge obligations without --allow-loss."),
                refused("provisioner or unpinned tag","imperative_provisioner_forbidden","Imperative local-exec/remote-exec provisioners and unpinned image tags fail closed.")
            ]
        }),
        json!({
            "id":"rules-compose-ansible","level":"adapter","title":"Compose to Ansible rules",
            "unit":"rules","source":"Compose YAML","target":"Ansible Playbook",
            "summary":"Order Podman tasks by dependency and retain health conditions in labels.",
            "rules":[
                carried("image and user","service","preserved","podman_container","Each task carries its pinned image, user and hardening."),
                carried("expose and ports","listeners","mapped","expose and ports","Only cert-gate publishes its HTTPS verification listener."),
                carried("depends_on","gates","reconstructed","tasks and labels","Task order alone cannot establish readiness."),
                carried("healthcheck and limits","resources","mapped","healthcheck, cpus and memory","Read back probe commands, timings and limits for each service.")
            ]
        }),
        json!({
            "id":"rules-terraform-compose","level":"adapter","title":"Terraform to Compose rules",
            "unit":"rules","source":"Terraform HCL","target":"Rebuilt Compose",
            "summary":"Read each docker_container resource and compare the rebuilt service values and startup waves with the original.",
            "rules":[
                carried("image and user","service","preserved","image and user","Restore all three image pins and non-root identities."),
                carried("ports and labels","listeners","reconstructed","ports and expose","Retain internal listeners separately from the published port."),
                carried("volumes and mounts","storage","mapped","volumes and tmpfs","Restore named volume access and temporary filesystems."),
                carried("depends_on and labels","startup","reconstructed","service_healthy","Order alone cannot restore the health condition. The label retains it."),
                carried("memory and cpus","limits","mapped","deploy.resources.limits","Restore MiB and CPU limits and compare the aggregate budget.")
            ]
        }),
        json!({
            "id":"rules-compose-nixos","level":"adapter","title":"Compose to NixOS OCI rules",
            "unit":"rules","source":"Compose YAML","target":"NixOS OCI",
            "summary":"critx.workload-spec/2 Compose-to-NixOS projection: emits virtualisation.oci-containers JSON plus an unevaluated candidate.nix fragment and blocks multi-replica obligations.",
            "rules":[
                carried("services.<id>.image","@sha256: pin","preserved","containers.<id>.image","Carries the exact SHA-256 pinned image reference."),
                carried("ports + volumes","mappings","preserved","containers.<id>.{ports,volumes}","Preserves published ports, mount paths, and :ro flags directly."),
                carried("read_only + cap_drop + limits","hardening + limits","reconstructed","containers.<id>.extraOptions","Encodes --read-only, --cap-drop=ALL, --security-opt=no-new-privileges, --cpus, and --memory."),
                carried("healthcheck","CMD + timings","reconstructed","extraOptions --health-*","Encodes healthcheck command, interval, timeout, retries, and start period as Podman flags."),
                carried("restart","restart policy","reconstructed","autoStart + systemd.services","Maps restart policy to autoStart and systemd.services.podman-<id>.serviceConfig.Restart."),
                refused("replicas > 1 on single host","blocked","Multi-replica or rolling-surge requirements block unless --allow-loss is explicitly supplied."),
                refused("unpinned :latest tag","sha256_pin_required","Mutable image tags fail closed with zero candidate bytes written.")
            ]
        }),
        json!({
            "id":"rules-compose-quadlet","level":"adapter","title":"Compose to Quadlet rules",
            "unit":"rules","source":"Compose YAML","target":"Podman Quadlet",
            "summary":"critx.workload-spec/2 Compose-to-Quadlet projection: writes complete [Unit], [Container], and [Service] directives for offline review without enabling or activating systemd units.",
            "rules":[
                carried("services.<id>.image","@sha256: pin","preserved","[Container] Image=","Carries the exact SHA-256 pinned image reference."),
                carried("ports + volumes + tmpfs","mappings","preserved","PublishPort= / Volume= / Tmpfs=","Preserves host ports, read-only volume mounts, and tmpfs paths."),
                carried("user + hardening","security","preserved","User=/Group=/ReadOnly=/DropCapability=","Maps container hardening directly into native Quadlet systemd directives."),
                carried("healthcheck","CMD + timings","preserved","HealthCmd= + Notify=healthy","Maps healthcheck command, interval, timeout, retries, and start period directly."),
                carried("limits + restart","resources + service","reconstructed","PodmanArgs= + [Service] Restart=","Places CPU/memory limits in PodmanArgs= and restart policy in [Service]; omits [Install] for non-always services."),
                refused("replicas > 1 on single host","blocked","Single-host Quadlet cannot satisfy multi-replica surge obligations without --allow-loss."),
                refused("unpinned :latest tag","sha256_pin_required","Mutable image tags fail closed before emitting any Quadlet file.")
            ]
        }),
        template_rules_view(
            "rules-template",
            ["Verification cell data and template", "Review report"],
            policy,
            unread,
        ),
        json!({
            "id":"rules-compose-csv","level":"adapter","title":"Compose to CSV service rules",
            "unit":"rules","source":"Compose YAML","target":"Service CSV",
            "summary":"compose-to-csv-checked / csv-to-compose-checked: exchanges one RFC 4180 row per service with scalar summary columns and canonical spec JSON for lossless round trips.",
            "rules":[
                carried("service + image + ports","identity + network","preserved","service,image,ports","Writes service ID, SHA-256 pinned image, and semicolon-joined port mappings."),
                carried("user + read_only + restart","hardening + lifecycle","preserved","user,read_only,restart","Writes UID:GID identity, read_only boolean, and restart policy."),
                carried("cpus + memory + depends_on","budget + waves","preserved","cpus,memory,depends_on","Writes resource limits and health-gated dependency edges."),
                carried("ServiceSpec + stack volumes","full specification","preserved","spec JSON cell","Retains probes, mounts, command arguments, and stack declarations for exact inverse reconstruction."),
                refused("contradictory scalar vs spec","workload_row_mismatch","Mismatched scalar columns and embedded spec JSON fail closed.")
            ]
        }),
        json!({
            "id":"rules-compose-inventory","level":"adapter","title":"CritX CERT inventory rules",
            "unit":"rules","source":"Generated artifacts","target":"critx.inventory/1",
            "summary":"Binds every generated deployment target, table, policy trace, and HTML report by portable path, byte length, and lowercase SHA-256 digest for offline critx-cert audit verification.",
            "rules":[
                carried("portable sibling path","file key","preserved","entries[*].key","Sorts portable relative paths lexicographically without parent traversal."),
                carried("exact UTF-8 byte count","size binding","preserved","entries[*].byte_len","Records the exact byte count of each installed showcase artifact."),
                carried("SHA-256 hex digest","content binding","preserved","entries[*].sha256","Binds lowercase 64-hex SHA-256 content digests checked by critx-cert audit."),
                refused("duplicate or unsafe path","foundation_schema","Non-portable paths, unsorted keys, or invalid digests fail closed.")
            ]
        }),
        json!({
            "id":"rules-surgical-edit","level":"adapter","title":"Surgical PII redaction rules",
            "unit":"rules","source":"Gate policy JSON","target":"Redacted policy JSON",
            "summary":"regen.surgical-edit/1: splices targeted JSON pointers in original UTF-8 coordinates, replaces sensitive fields with salted SHA-256 commitments, and restores exact bytes with private openings.",
            "rules":[
                carried("untouched UTF-8 spans","byte preservation","preserved","identical prefix and suffix bytes","Preserves surrounding formatting, key order, and whitespace byte for byte."),
                carried("/operator_contact","salted commitment","reconstructed","REDACTED:sha256:<digest>","Replaces the sensitive preimage with a salted SHA-256 commitment and records 1 withheld hunk."),
                carried("private openings + trace","byte reversal","preserved","restored original bytes","Verifies segment hashes and restores the exact original UTF-8 document when openings are supplied."),
                refused("tampered span or commitment","edit_mismatch","Modified untouched spans or mismatched opening preimages fail closed.")
            ]
        }),
    ]
}

/// What the selected relation tells apart, found by running the comparison on one
/// pair of documents per property: the same value spelled two ways.
pub(super) fn relation_rules_view(id: &str, limits: &Limits) -> Result<Value> {
    let mut rules = Vec::new();
    for (property, left, right) in [
        (
            "spacing and line breaks",
            r#"{"a":[1,2]}"#,
            "{ \"a\" : [ 1,\n 2 ] }",
        ),
        (
            "string escape spelling",
            r#"{"a":"\u0041"}"#,
            r#"{"a":"A"}"#,
        ),
        ("number spelling", r#"{"a":1.0}"#, r#"{"a":1.00}"#),
        ("member order", r#"{"a":1,"b":2}"#, r#"{"b":2,"a":1}"#),
        ("value", r#"{"a":1}"#, r#"{"a":2}"#),
    ] {
        let same = crate::format_cli::reconstruction_equal(
            left.as_bytes(),
            right.as_bytes(),
            "json-values",
            limits,
        )?;
        let bytes = crate::format_cli::reconstruction_equal(
            left.as_bytes(),
            right.as_bytes(),
            "bytes",
            limits,
        )?;
        if bytes {
            return Err(Error::invalid(
                "docs_showcase",
                "a relation witness pair has identical bytes",
            ));
        }
        let pair = format!(
            "{} and {}",
            left,
            right.split_whitespace().collect::<Vec<_>>().join(" ")
        );
        rules.push(if same { json!({"label":"ignored","state":"mapped","source":{"label":property},"target":{"label":"still equal"},"detail":clip(&format!("{pair} are equal under json-values; their bytes differ."), 200)}) }
            else { json!({"label":"tells apart","state":"omitted","source":{"label":property},"detail":clip(&format!("{pair} are different under json-values."), 200)}) });
    }
    Ok(
        json!({"id":id,"level":"adapter","title":"Comparison rules","unit":"rules","source":"A difference in","target":"Under json-values","rules":rules,
        "summary":"What the json-values relation tells apart, found by comparing one pair of documents per property. Byte identity is checked first and tells every pair here apart."}),
    )
}
