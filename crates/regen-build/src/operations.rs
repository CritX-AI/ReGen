// SPDX-License-Identifier: Apache-2.0
use crate::Occurrence;
use regen_core::{
    Error, Result,
    contracts::{BuildNodeKind, Limits},
};
use regen_formats::json::{Decimal, Kind, Node, Value};
use std::{
    borrow::Cow,
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet},
};

fn text<'a>(n: &'a Node<'_>, key: &str) -> Result<&'a str> {
    n.field(key)?.string()
}
fn choice(n: &Node<'_>, choices: &[&str]) -> Result<()> {
    if !choices.contains(&n.string()?) {
        return Err(Error::invalid(
            "choice",
            "unknown closed configuration choice",
        ));
    }
    Ok(())
}
pub(crate) fn path<'a>(value: &'a Node<'a>, segments: &Node<'_>) -> Result<Option<&'a Node<'a>>> {
    let mut current = Some(value);
    let segments = segments.array()?;
    if segments.len() > 64 {
        return Err(Error::limit("value path depth"));
    }
    for s in segments {
        match text(s, "kind")? {
            "key" => {
                s.closed(&["kind", "key"])?;
                let key = text(s, "key")?;
                if key.chars().count() > 4096 {
                    return Err(Error::limit("path key scalars"));
                }
                current = current.and_then(|v| v.get(key));
            }
            "index" => {
                s.closed(&["kind", "index"])?;
                let i = s.field("index")?.integer(1_000_000)? as usize;
                current = current.and_then(|v| {
                    if let Kind::Array(a) = &v.kind {
                        a.get(i)
                    } else {
                        None
                    }
                });
            }
            _ => return Err(Error::invalid("path_segment", "unknown value path segment")),
        }
    }
    Ok(current)
}
fn validate_path(n: &Node<'_>) -> Result<()> {
    let segments = n.array()?;
    if segments.len() > 64 {
        return Err(Error::limit("path depth"));
    }
    for s in segments {
        match text(s, "kind")? {
            "key" => {
                s.closed(&["kind", "key"])?;
                if text(s, "key")?.chars().count() > 4096 {
                    return Err(Error::limit("key scalars"));
                }
            }
            "index" => {
                s.closed(&["kind", "index"])?;
                s.field("index")?.integer(1_000_000)?;
            }
            _ => return Err(Error::invalid("path_segment", "unknown path kind")),
        }
    }
    Ok(())
}
pub fn config_name(kind: BuildNodeKind) -> Result<&'static str> {
    Ok(match kind {
        BuildNodeKind::Select => "regen.select-config/1",
        BuildNodeKind::Project => "regen.project-config/1",
        BuildNodeKind::Rename => "regen.rename-config/1",
        BuildNodeKind::Collect => "regen.collect-config/1",
        BuildNodeKind::Order => "regen.order-config/1",
        BuildNodeKind::Index => "regen.index-config/1",
        BuildNodeKind::Resolve => "regen.resolve-config/1",
        BuildNodeKind::Adapter => {
            return Err(Error::new(
                regen_core::contracts::Disposition::Unsupported,
                "unsupported",
                "executable adapters are not in the baseline",
            ));
        }
    })
}
/// Closed fixed-schema admission, not a general JSON Schema interpreter.
pub fn validate_config(kind: BuildNodeKind, n: &Node<'_>) -> Result<()> {
    n.field("format")?.constant(config_name(kind)?)?;
    if kind == BuildNodeKind::Project {
        for field in n.field("fields")?.array()? {
            if text(field, "name")?.chars().count() > 4096 {
                return Err(Error::limit("projection name scalars"));
            }
        }
    }
    if kind == BuildNodeKind::Rename {
        for field in n.field("fields")?.array()? {
            for key in ["source", "destination"] {
                if text(field, key)?.chars().count() > 4096 {
                    return Err(Error::limit("rename field scalars"));
                }
            }
        }
    }
    if kind == BuildNodeKind::Order {
        for key in n.field("keys")?.array()? {
            let b = key.field("comparison")?;
            b.closed(&["id", "version", "sha256"])?;
            if text(b, "id")? != "json-rfc8259-unique-utf8"
                || text(b, "version")? != "1.0.0"
                || text(b, "sha256")? != crate::PROFILES_SHA256
            {
                return Err(Error::new(
                    regen_core::contracts::Disposition::Unsupported,
                    "comparison",
                    "unknown exact scalar comparison profile",
                ));
            }
        }
    }
    match kind {
        BuildNodeKind::Select => {
            n.closed(&["format", "paths", "missing"])?;
            choice(n.field("missing")?, &["reject", "explicit_exclusion"])?;
            let paths = n.field("paths")?.array()?;
            if paths.len() > 1024 {
                return Err(Error::limit("selected paths"));
            }
            for p in paths {
                validate_path(p)?;
            }
        }
        BuildNodeKind::Project => {
            n.closed(&["format", "fields", "unselected"])?;
            n.field("unselected")?.constant("explicit_exclusion")?;
            let fields = n.field("fields")?.array()?;
            if fields.len() > 1024 {
                return Err(Error::limit("projection fields"));
            }
            let mut names = BTreeSet::new();
            for f in fields {
                f.closed(&["name", "source", "missing"])?;
                let name = text(f, "name")?;
                if !names.insert(name) {
                    return Err(Error::invalid(
                        "duplicate_destination",
                        "duplicate projected name",
                    ));
                }
                validate_path(f.field("source")?)?;
                choice(f.field("missing")?, &["reject", "omit_with_disposition"])?;
            }
        }
        BuildNodeKind::Rename => {
            n.closed(&["format", "at", "fields", "collision"])?;
            n.field("collision")?.constant("reject")?;
            validate_path(n.field("at")?)?;
            let fields = n.field("fields")?.array()?;
            if fields.len() > 1024 {
                return Err(Error::limit("rename fields"));
            }
            let mut sources = BTreeSet::new();
            let mut dests = BTreeSet::new();
            for f in fields {
                f.closed(&["source", "destination"])?;
                if !sources.insert(text(f, "source")?) || !dests.insert(text(f, "destination")?) {
                    return Err(Error::invalid(
                        "duplicate_destination",
                        "duplicate rename mapping",
                    ));
                }
            }
        }
        BuildNodeKind::Collect => {
            n.closed(&["format", "input_roles", "order", "flatten", "missing"])?;
            n.field("order")?.constant("invocation_input_order")?;
            n.field("missing")?.constant("reject")?;
            choice(n.field("flatten")?, &["none", "one_sequence_level"])?;
            let roles = n.field("input_roles")?.array()?;
            if roles.len() > 1024 {
                return Err(Error::limit("collect roles"));
            }
            let mut seen = BTreeSet::new();
            for role in roles {
                let role = role.string()?;
                if !regen_core::valid_id(role) || !seen.insert(role) {
                    return Err(Error::invalid(
                        "collect_role",
                        "invalid/duplicate collect role",
                    ));
                }
            }
        }
        BuildNodeKind::Order => {
            n.closed(&["format", "keys", "stable"])?;
            if !matches!(n.field("stable")?.kind, Kind::Bool(true)) {
                return Err(Error::invalid("stable", "stable must be true"));
            }
            let keys = n.field("keys")?.array()?;
            if keys.is_empty() || keys.len() > 32 {
                return Err(Error::limit("sort keys"));
            }
            for k in keys {
                k.closed(&["path", "direction", "missing", "nulls", "comparison"])?;
                validate_path(k.field("path")?)?;
                choice(k.field("direction")?, &["ascending", "descending"])?;
                choice(k.field("missing")?, &["reject", "first", "last"])?;
                choice(k.field("nulls")?, &["first", "last"])?;
                super::wire::binding(k.field("comparison")?)?;
            }
        }
        BuildNodeKind::Index => {
            n.closed(&["format", "key", "duplicate", "missing"])?;
            validate_path(n.field("key")?)?;
            choice(n.field("duplicate")?, &["reject", "ordered_group"])?;
            n.field("missing")?.constant("reject")?;
        }
        BuildNodeKind::Resolve => {
            n.closed(&["format", "references", "missing", "cycles"])?;
            n.field("missing")?.constant("reject")?;
            n.field("cycles")?.constant("reject")?;
            let refs = n.field("references")?.array()?;
            if refs.len() > 1024 {
                return Err(Error::limit("references"));
            }
            let mut ids = BTreeSet::new();
            for r in refs {
                r.closed(&["reference_id", "artifact_id", "path"])?;
                let id = text(r, "reference_id")?;
                if !regen_core::valid_id(id)
                    || !regen_core::valid_id(text(r, "artifact_id")?)
                    || !ids.insert(id)
                {
                    return Err(Error::invalid(
                        "reference_id",
                        "invalid/duplicate reference",
                    ));
                }
                validate_path(r.field("path")?)?;
            }
        }
        BuildNodeKind::Adapter => unreachable!(),
    }
    Ok(())
}

#[derive(Debug)]
pub struct Transformation<'a> {
    pub value: Value<'a>,
    pub sources: Vec<String>,
    pub selected_occurrences: Vec<Occurrence>,
    pub excluded_occurrences: Vec<Occurrence>,
}
fn occurrences(n: &Node<'_>, source: u32, out: &mut Vec<Occurrence>, maximum: u64) -> Result<()> {
    if out.len() as u64 >= maximum {
        return Err(Error::limit("occurrence expansion"));
    }
    out.push(Occurrence {
        source,
        occurrence: n.occurrence,
        start: n.span.start as u64,
        end: n.span.end as u64,
    });
    match &n.kind {
        Kind::Array(a) => {
            for n in a {
                occurrences(n, source, out, maximum)?;
            }
        }
        Kind::Object(o) => {
            for m in o {
                occurrences(&m.value, source, out, maximum)?;
            }
        }
        _ => (),
    }
    Ok(())
}
/// Input tuples are (exact artifact ID, port role, typed value). Source ordinal
/// plus occurrence identifies a value even when separate artifacts have equal bytes.
pub fn apply<'a>(
    kind: BuildNodeKind,
    inputs: &[(&str, &str, &'a Node<'a>)],
    resources: &BTreeMap<&str, &'a Node<'a>>,
    config: &Node<'_>,
    limits: &Limits,
) -> Result<Transformation<'a>> {
    limits.validate()?;
    validate_config(kind, config)?;
    if inputs.len() as u64 > limits.artifacts || resources.len() as u64 > limits.resources {
        return Err(Error::limit("operation input/resource counts"));
    }
    let mut source_ids = BTreeSet::new();
    let mut sources = Vec::new();
    for (id, _, _) in inputs {
        if !regen_core::valid_id(id) || !source_ids.insert(*id) {
            return Err(Error::invalid(
                "source_id",
                "invalid/duplicate source artifact ID",
            ));
        }
        sources.push((*id).to_owned());
    }
    for id in resources.keys() {
        if !regen_core::valid_id(id) || !source_ids.insert(*id) {
            return Err(Error::invalid(
                "source_id",
                "ambiguous resource artifact ID",
            ));
        }
        sources.push((*id).to_owned());
    }
    let maximum = limits
        .expansion_nodes
        .min(limits.memory_bytes / 1024)
        .min(limits.report_bytes / 128);
    let first = || {
        inputs
            .first()
            .map(|(_, _, n)| *n)
            .ok_or_else(|| Error::missing("operation requires an input"))
    };
    if kind != BuildNodeKind::Collect && kind != BuildNodeKind::Resolve && inputs.len() != 1 {
        return Err(Error::invalid(
            "input_cardinality",
            "operation requires exactly one input",
        ));
    }
    let mut selected = Vec::new();
    let value = match kind {
        BuildNodeKind::Select => {
            let input = first()?;
            let mut values = Vec::new();
            for p in config.field("paths")?.array()? {
                if let Some(n) = path(input, p)? {
                    occurrences(n, 0, &mut selected, maximum)?;
                    values.push(Value::Source(n));
                } else if text(config, "missing")? == "reject" {
                    return Err(Error::missing("selected value is absent"));
                }
            }
            Value::Array(values)
        }
        BuildNodeKind::Project => {
            let input = first()?;
            let mut fields = Vec::new();
            for f in config.field("fields")?.array()? {
                if let Some(n) = path(input, f.field("source")?)? {
                    occurrences(n, 0, &mut selected, maximum)?;
                    fields.push((Cow::Owned(text(f, "name")?.to_owned()), Value::Source(n)));
                } else if text(f, "missing")? == "reject" {
                    return Err(Error::missing("projection source is absent"));
                }
            }
            Value::Object(fields)
        }
        BuildNodeKind::Rename => {
            let input = first()?;
            let target = path(input, config.field("at")?)?
                .ok_or_else(|| Error::missing("rename target absent"))?;
            let object = target.object()?;
            occurrences(input, 0, &mut selected, maximum)?;
            let mut mapping = BTreeMap::new();
            for f in config.field("fields")?.array()? {
                let source = text(f, "source")?;
                if !object.iter().any(|m| m.key == source) {
                    return Err(Error::missing("rename source absent"));
                }
                mapping.insert(source, text(f, "destination")?);
            }
            let mut seen = BTreeSet::new();
            let mut fields = Vec::with_capacity(object.len());
            for m in object {
                let key = mapping.get(m.key.as_ref()).copied().unwrap_or(&m.key);
                if !seen.insert(key) {
                    return Err(Error::invalid(
                        "duplicate_destination",
                        "rename destination collides",
                    ));
                }
                let key = if key == m.key.as_ref() {
                    Cow::Borrowed(m.key.as_ref())
                } else {
                    Cow::Owned(key.to_owned())
                };
                fields.push((key, Value::Source(&m.value)));
            }
            replace(input, target.occurrence, Value::Object(fields))
        }
        BuildNodeKind::Collect => {
            let wanted: BTreeSet<_> = config
                .field("input_roles")?
                .array()?
                .iter()
                .map(Node::string)
                .collect::<Result<_>>()?;
            for role in &wanted {
                if !inputs.iter().any(|(_, r, _)| r == role) {
                    return Err(Error::missing(format!("collect role {role} absent")));
                }
            }
            let mut values = Vec::new();
            for (i, (_, role, n)) in inputs.iter().enumerate() {
                if wanted.contains(role) {
                    occurrences(n, i as u32, &mut selected, maximum)?;
                    if text(config, "flatten")? == "one_sequence_level" {
                        for n in n.array()? {
                            values.push(Value::Source(n));
                        }
                    } else {
                        values.push(Value::Source(n));
                    }
                }
            }
            Value::Array(values)
        }
        BuildNodeKind::Order => {
            let input = first()?;
            let records = input.array()?;
            let keys = config.field("keys")?.array()?;
            if (records.len() as u64)
                .checked_mul(keys.len() as u64)
                .is_none_or(|n| n > maximum)
            {
                return Err(Error::limit("sort key expansion"));
            }
            let mut storage = (records.len() as u64)
                .checked_mul(64)
                .ok_or_else(|| Error::limit("sort storage"))?;
            let mut indexed = Vec::with_capacity(records.len());
            for n in records {
                let mut values = Vec::with_capacity(keys.len());
                for k in keys {
                    let value = path(n, k.field("path")?)?;
                    if value.is_none() && text(k, "missing")? == "reject" {
                        return Err(Error::missing("sort key absent"));
                    }
                    let digits = match value.map(|n| &n.kind) {
                        Some(Kind::Number(token)) => token.len() as u64,
                        _ => 0,
                    };
                    storage = storage
                        .checked_add(256)
                        .and_then(|n| digits.checked_mul(3).and_then(|d| n.checked_add(d)))
                        .ok_or_else(|| Error::limit("exact decimal sort storage"))?;
                    if storage > limits.memory_bytes / 8 {
                        return Err(Error::limit("exact decimal sort storage"));
                    }
                    values.push(SortValue::new(value)?);
                }
                indexed.push((n, values));
            }
            indexed.sort_by(|(_, a), (_, b)| {
                for ((a, b), k) in a.iter().zip(b).zip(keys) {
                    let c = a.compare(b, k);
                    if c != Ordering::Equal {
                        return c;
                    }
                }
                Ordering::Equal
            });
            occurrences(input, 0, &mut selected, maximum)?;
            Value::Array(indexed.into_iter().map(|(n, _)| Value::Source(n)).collect())
        }
        BuildNodeKind::Index => {
            let input = first()?;
            let mut groups: Vec<(Cow<'a, str>, Vec<Value<'a>>)> = Vec::new();
            let mut positions = BTreeMap::new();
            if input.array()?.len() as u64 > maximum {
                return Err(Error::limit("index record expansion"));
            }
            for n in input.array()? {
                let key = path(n, config.field("key")?)?
                    .ok_or_else(|| Error::missing("index key absent"))?
                    .string()?;
                if let Some(i) = positions.get(key).copied() {
                    if text(config, "duplicate")? == "reject" {
                        return Err(Error::invalid("duplicate_index", "duplicate index key"));
                    }
                    let group: &mut (Cow<'a, str>, Vec<Value<'a>>) = &mut groups[i];
                    group.1.push(Value::Source(n));
                } else {
                    positions.insert(key, groups.len());
                    groups.push((Cow::Borrowed(key), vec![Value::Source(n)]));
                }
            }
            let grouped = text(config, "duplicate")? == "ordered_group";
            occurrences(input, 0, &mut selected, maximum)?;
            Value::Object(
                groups
                    .into_iter()
                    .map(|(k, mut v)| {
                        (
                            k,
                            if grouped {
                                Value::Array(v)
                            } else {
                                v.remove(0)
                            },
                        )
                    })
                    .collect(),
            )
        }
        BuildNodeKind::Resolve => {
            let mut declared = BTreeMap::new();
            for (i, (id, _, n)) in inputs.iter().enumerate() {
                declared.insert(*id, (i as u32, *n));
            }
            for (i, (id, n)) in resources.iter().enumerate() {
                declared.insert(*id, ((inputs.len() + i) as u32, *n));
            }
            let mut fields = Vec::new();
            for r in config.field("references")?.array()? {
                let id = text(r, "artifact_id")?;
                let (source_ordinal, source) = declared
                    .get(id)
                    .copied()
                    .ok_or_else(|| Error::missing(format!("undeclared reference {id}")))?;
                let n = path(source, r.field("path")?)?
                    .ok_or_else(|| Error::missing("resolved value absent"))?;
                occurrences(n, source_ordinal, &mut selected, maximum)?;
                fields.push((
                    Cow::Owned(text(r, "reference_id")?.to_owned()),
                    Value::Source(n),
                ));
            }
            Value::Object(fields)
        }
        BuildNodeKind::Adapter => {
            return Err(Error::new(
                regen_core::contracts::Disposition::Unsupported,
                "unsupported",
                "adapter host not in baseline",
            ));
        }
    };
    selected.sort_unstable();
    selected.dedup();
    let mut all = Vec::new();
    for (i, (_, _, n)) in inputs.iter().enumerate() {
        occurrences(n, i as u32, &mut all, maximum)?;
    }
    for (i, (_, n)) in resources.iter().enumerate() {
        occurrences(n, (inputs.len() + i) as u32, &mut all, maximum)?;
    }
    let excluded: Vec<_> = all
        .into_iter()
        .filter(|n| selected.binary_search(n).is_err())
        .collect();
    Ok(Transformation {
        value,
        sources,
        selected_occurrences: selected,
        excluded_occurrences: excluded,
    })
}
fn replace<'a>(node: &'a Node<'a>, occurrence: u64, replacement: Value<'a>) -> Value<'a> {
    if node.occurrence == occurrence {
        return replacement;
    }
    // The replacement has one occurrence. Traverse only its ancestor branch.
    match &node.kind {
        Kind::Array(a) => {
            let mut replacement = Some(replacement);
            Value::Array(
                a.iter()
                    .map(|n| {
                        if contains(n, occurrence) {
                            replace(
                                n,
                                occurrence,
                                replacement.take().expect("single source occurrence"),
                            )
                        } else {
                            Value::Source(n)
                        }
                    })
                    .collect(),
            )
        }
        Kind::Object(o) => {
            let mut replacement = Some(replacement);
            Value::Object(
                o.iter()
                    .map(|m| {
                        (
                            Cow::Borrowed(m.key.as_ref()),
                            if contains(&m.value, occurrence) {
                                replace(
                                    &m.value,
                                    occurrence,
                                    replacement.take().expect("single source occurrence"),
                                )
                            } else {
                                Value::Source(&m.value)
                            },
                        )
                    })
                    .collect(),
            )
        }
        _ => Value::Source(node),
    }
}
fn contains(node: &Node<'_>, occurrence: u64) -> bool {
    if node.occurrence == occurrence {
        return true;
    }
    match &node.kind {
        Kind::Array(a) => a.iter().any(|n| contains(n, occurrence)),
        Kind::Object(o) => o.iter().any(|m| contains(&m.value, occurrence)),
        _ => false,
    }
}
enum SortValue<'a> {
    Missing,
    Null,
    Bool(bool),
    Number(Decimal),
    String(&'a str),
}
impl<'a> SortValue<'a> {
    fn new(n: Option<&'a Node<'a>>) -> Result<Self> {
        Ok(match n.map(|n| &n.kind) {
            None => Self::Missing,
            Some(Kind::Null) => Self::Null,
            Some(Kind::Bool(b)) => Self::Bool(*b),
            Some(Kind::Number(n)) => Self::Number(Decimal::from_token(n)),
            Some(Kind::String(s)) => Self::String(s),
            _ => return Err(Error::invalid("sort_type", "sort keys must be scalar")),
        })
    }
    fn compare(&self, other: &Self, key: &Node<'_>) -> Ordering {
        let position = |first: bool| {
            if first {
                Ordering::Less
            } else {
                Ordering::Greater
            }
        };
        let comparison = match (self, other) {
            (Self::Missing, Self::Missing) | (Self::Null, Self::Null) => Ordering::Equal,
            (Self::Missing, _) => {
                return position(text(key, "missing").expect("validated") == "first");
            }
            (_, Self::Missing) => {
                return position(text(key, "missing").expect("validated") != "first");
            }
            (Self::Null, _) => return position(text(key, "nulls").expect("validated") == "first"),
            (_, Self::Null) => return position(text(key, "nulls").expect("validated") != "first"),
            (Self::Bool(a), Self::Bool(b)) => a.cmp(b),
            (Self::Number(a), Self::Number(b)) => a.cmp(b),
            (Self::String(a), Self::String(b)) => a.cmp(b),
            // Closed JSON scalar order: boolean < decimal < string; no coercion.
            (Self::Bool(_), _) | (Self::Number(_), Self::String(_)) => Ordering::Less,
            _ => Ordering::Greater,
        };
        if text(key, "direction").expect("validated") == "descending" {
            comparison.reverse()
        } else {
            comparison
        }
    }
}
