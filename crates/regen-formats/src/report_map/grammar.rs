// SPDX-License-Identifier: Apache-2.0
//! Compile every selector before reading rows, including those with no matches.
use super::*;
use ::toml::Spanned;
use serde::Deserialize;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mapping {
    source: Spanned<String>,
    junit_line_base: Option<Field>,
    junit_implicit_pass: Option<Spanned<String>>,
    dialect: Spanned<String>,
    rows: Spanned<String>,
    fields: BTreeMap<String, Field>,
    completion: Option<Field>,
    completed_subjects: Option<Field>,
    omissions: Option<Field>,
    locations: Option<Locations>,
    regions: Option<Regions>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Regions {
    rows: Spanned<String>,
    physical_location: Spanned<String>,
    column_kind: Field,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Locations {
    rows: Spanned<String>,
    file: Field,
    byte_start: Field,
    byte_end: Field,
}
type Field = Spanned<::toml::Value>;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Options {
    select: String,
    #[serde(default)]
    optional: bool,
    #[serde(default)]
    translate: Option<BTreeMap<String, String>>,
}
#[derive(Debug)]
pub(super) enum Literal {
    String(String),
    Bool(bool),
    Number(String),
    Null,
}
#[derive(Debug)]
pub(super) enum Step {
    Key(String),
    Each,
    Filter(String, Literal),
}
#[derive(Debug)]
pub(super) struct Path {
    pub line: usize,
    pub steps: Vec<Step>,
}
#[derive(Debug)]
pub(super) struct Slot {
    pub path: Path,
    pub run_relative: bool,
    pub kind: String,
    pub optional: bool,
    pub translate: Option<BTreeMap<String, String>>,
}
#[derive(Debug)]
pub(super) struct Plan {
    pub source: String,
    pub source_line: usize,
    pub junit_line_base: Option<(usize, usize)>,
    #[cfg(feature = "xml")]
    pub junit_implicit_pass: bool,
    pub dialect: String,
    pub rows: Path,
    pub fields: BTreeMap<String, Slot>,
    pub sites: Option<(Path, BTreeMap<String, Slot>)>,
    pub regions: Option<(Path, Path, Slot)>,
    pub run: BTreeMap<String, Slot>,
}
struct Compiler<'a> {
    lines: Vec<usize>,
    limits: &'a MapLimits,
}
impl Compiler<'_> {
    fn line(&self, start: usize) -> usize {
        1 + self.lines.partition_point(|&i| i < start)
    }
    fn path(&self, mut s: &str, line: usize, root: bool) -> Result<Path> {
        let bad = || {
            fault(
                "mapping_selector",
                line,
                None,
                "invalid selector; use $, .key, [*] or [key=scalar]",
            )
        };
        if root {
            s = s.strip_prefix('$').ok_or_else(bad)?;
        } else if s.starts_with('$') || s.is_empty() {
            return Err(bad());
        }
        let mut steps = Vec::new();
        let key = |s: &str| {
            s.bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                .count()
        };
        while !s.is_empty() {
            if steps.len() >= self.limits.steps {
                return Err(limit(line, None, MapLimit::Steps));
            }
            if let Some(rest) = s.strip_prefix("[*]") {
                steps.push(Step::Each);
                s = rest;
            } else if let Some(rest) = s.strip_prefix('[') {
                let n = key(rest);
                if n == 0 {
                    return Err(bad());
                }
                let literal = rest[n..].strip_prefix('=').ok_or_else(bad)?;
                if !literal.starts_with([
                    '\"', '-', '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 't', 'f', 'n',
                ]) {
                    return Err(bad());
                }
                let mut de = serde_json::Deserializer::from_str(literal).into_iter::<Value>();
                let value = de.next().transpose().map_err(|_| bad())?.ok_or_else(bad)?;
                let value = match value {
                    Value::String(text) => Literal::String(text),
                    Value::Bool(b) => Literal::Bool(b),
                    Value::Number(_) => Literal::Number(literal[..de.byte_offset()].into()),
                    Value::Null => Literal::Null,
                    _ => return Err(bad()),
                };
                s = literal[de.byte_offset()..]
                    .strip_prefix(']')
                    .ok_or_else(bad)?;
                steps.push(Step::Filter(rest[..n].into(), value));
            } else {
                let rest = if !root && steps.is_empty() {
                    s.strip_prefix('.').unwrap_or(s)
                } else {
                    s.strip_prefix('.').ok_or_else(bad)?
                };
                let n = key(rest);
                if n == 0 {
                    return Err(bad());
                }
                steps.push(Step::Key(rest[..n].into()));
                s = &rest[n..];
            }
        }
        Ok(Path { line, steps })
    }
    // None permits either a row selector or a $-prefixed SARIF run selector.
    fn slot(&self, f: Field, root: Option<bool>) -> Result<Slot> {
        let line = self.line(f.span().start);
        let (s, optional, translate) = match f.into_inner() {
            ::toml::Value::String(s) => (s, false, None),
            table => {
                let o: Options = table.try_into().map_err(|e: ::toml::de::Error| {
                    fault("mapping_field", line, None, e.message())
                })?;
                (o.select, o.optional, o.translate)
            }
        };
        let (path, kind) = s.rsplit_once(':').ok_or_else(|| {
            fault(
                "mapping_selector",
                line,
                None,
                "selection needs :string, :integer or :boolean",
            )
        })?;
        let collection =
            root.is_none() && matches!(kind, "strings" | "suppressions" | "fingerprints");
        if !(matches!(kind, "string" | "integer" | "boolean") || collection)
            || (translate.is_some() && kind != "string")
        {
            return Err(fault(
                "mapping_selector",
                line,
                None,
                "invalid scalar type or enum translation",
            ));
        }
        Ok(Slot {
            run_relative: root.is_none() && path.starts_with('$'),
            path: self.path(path, line, root.unwrap_or_else(|| path.starts_with('$')))?,
            kind: kind.into(),
            optional,
            translate,
        })
    }
}
pub(super) fn compile(
    bytes: &[u8],
    limits: &MapLimits,
    bounds: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Plan> {
    if bytes.len() > limits.mapping_bytes {
        return Err(limit(1, None, MapLimit::MappingBytes));
    }
    let c = Compiler {
        lines: bytes
            .iter()
            .enumerate()
            .filter_map(|(i, &b)| (b == b'\n').then_some(i))
            .collect(),
        limits,
    };
    // Apply TOML's native nesting and storage checks before deserializing the closed grammar.
    let doc = crate::toml::Document::parse_with_cancel(bytes, bounds, cancel).map_err(|e| {
        let line = c.line(e.offset.unwrap_or(0) as usize);
        context(e, line, None)
    })?;
    let m: Mapping = ::toml::from_str(doc.source()).map_err(|e| {
        fault(
            "mapping_grammar",
            c.line(e.span().map_or(0, |s| s.start)),
            None,
            e.message(),
        )
    })?;
    let source_line = c.line(m.source.span().start);
    if !matches!(
        m.source.get_ref().as_str(),
        "json" | "sarif@2.1.0" | "jsonl" | "toml" | "yaml" | "junit"
    ) {
        return Err(fault(
            "mapping_source",
            source_line,
            None,
            "source must be json, jsonl, toml, yaml, sarif@2.1.0 or junit",
        ));
    }
    if m.source.get_ref() == "junit" && !cfg!(feature = "xml") {
        return Err(context(
            Error::new(
                regen_core::contracts::Disposition::Unsupported,
                "xml_unavailable",
                "enable the xml feature to read JUnit XML",
            ),
            source_line,
            None,
        ));
    }
    let junit_line_base = match (m.source.get_ref().as_str(), m.junit_line_base) {
        ("junit", Some(base)) if base.get_ref().as_str() == Some("none") => None,
        ("junit", Some(base)) if matches!(base.get_ref().as_integer(), Some(0 | 1)) => Some((
            usize::from(base.get_ref().as_integer() == Some(1)),
            c.line(base.span().start),
        )),
        ("junit", _) => {
            return Err(fault(
                "mapping_grammar",
                source_line,
                None,
                "set junit_line_base to 0, 1, or \"none\" to map without positions",
            ));
        }
        (_, Some(base)) => {
            return Err(fault(
                "mapping_grammar",
                c.line(base.span().start),
                None,
                "use junit_line_base only with source = 'junit'",
            ));
        }
        (_, None) => None,
    };
    if !matches!(m.dialect.get_ref().as_str(), "sarif@2.1.0" | "junit") {
        return Err(fault(
            "mapping_dialect",
            c.line(m.dialect.span().start),
            None,
            "use sarif@2.1.0 or junit",
        ));
    }
    if let Some(pass) = &m.junit_implicit_pass
        && (m.source.get_ref() != "junit"
            || m.dialect.get_ref() != "junit"
            || pass.get_ref() != "passed")
    {
        return Err(fault(
            "mapping_grammar",
            c.line(pass.span().start),
            None,
            "use junit_implicit_pass = 'passed' only with JUnit source and dialect",
        ));
    }
    let rows = c.path(m.rows.get_ref(), c.line(m.rows.span().start), true)?;
    let fields: BTreeMap<_, _> = m
        .fields
        .into_iter()
        .map(|(k, f)| {
            if k.is_empty()
                || !k
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            {
                return Err(fault(
                    "mapping_field",
                    c.line(f.span().start),
                    None,
                    "field keys must match [A-Za-z0-9_-]+",
                ));
            }
            let slot = c.slot(f, (m.source.get_ref() != "sarif@2.1.0").then_some(false))?;
            if m.dialect.get_ref() == "sarif@2.1.0" {
                let required = match k.as_str() {
                    "rule" | "kind" | "level" | "baselineState" | "text" => Some("string"),
                    "arguments" => Some("strings"),
                    "suppressions" => Some("suppressions"),
                    "partialFingerprints" => Some("fingerprints"),
                    _ => None,
                };
                if let Some(kind) = required.filter(|&kind| slot.kind != kind) {
                    return Err(fault(
                        "mapping_selector",
                        slot.path.line,
                        None,
                        &format!("use :{kind} for the {k} result slot"),
                    ));
                }
            }
            Ok((k, slot))
        })
        .collect::<Result<_>>()?;
    if let Some(pass) = &m.junit_implicit_pass
        && !fields.get("outcome").is_some_and(|s| {
            s.kind == "string" && matches!(s.path.steps.as_slice(), [Step::Key(k)] if k == "kind")
        })
    {
        return Err(fault(
            "mapping_grammar",
            c.line(pass.span().start),
            None,
            "junit_implicit_pass needs an outcome slot selecting kind:string in [fields]",
        ));
    }
    if m.source.get_ref() == "junit" && (m.locations.is_some() || m.regions.is_some()) {
        return Err(fault(
            "mapping_grammar",
            source_line,
            None,
            "JUnit binds testcase file and line; omit locations and regions",
        ));
    }
    let sites = m
        .locations
        .map(|l| {
            let path = c.path(l.rows.get_ref(), c.line(l.rows.span().start), false)?;
            let mut slots = BTreeMap::new();
            for (k, f, kind) in [
                ("file", l.file, "string"),
                ("byte_start", l.byte_start, "integer"),
                ("byte_end", l.byte_end, "integer"),
            ] {
                let s = c.slot(f, Some(false))?;
                if s.kind != kind || s.optional {
                    return Err(fault(
                        "mapping_selector",
                        s.path.line,
                        None,
                        "invalid location slot type or optionality",
                    ));
                }
                slots.insert(k.into(), s);
            }
            Ok((path, slots))
        })
        .transpose()?;
    let regions = m
        .regions
        .map(|r| {
            let line = c.line(r.rows.span().start);
            if sites.is_some() {
                return Err(fault(
                    "mapping_grammar",
                    line,
                    None,
                    "choose locations or regions, not both",
                ));
            }
            let unit = c.slot(r.column_kind, Some(true))?;
            if unit.kind != "string" {
                return Err(fault(
                    "mapping_selector",
                    unit.path.line,
                    None,
                    "column_kind needs a string selector",
                ));
            }
            Ok((
                c.path(r.rows.get_ref(), line, false)?,
                c.path(
                    r.physical_location.get_ref(),
                    c.line(r.physical_location.span().start),
                    false,
                )?,
                unit,
            ))
        })
        .transpose()?;
    let mut run = BTreeMap::new();
    for (key, field) in [
        ("completion", m.completion),
        ("completed_subjects", m.completed_subjects),
        ("omissions", m.omissions),
    ] {
        if let Some(f) = field {
            let slot = c.slot(f, Some(true))?;
            if key == "completion" && slot.optional {
                return Err(fault(
                    "mapping_cardinality",
                    slot.path.line,
                    None,
                    "completion requires exactly one value",
                ));
            }
            run.insert(key.into(), slot);
        }
    }
    Ok(Plan {
        source: m.source.into_inner(),
        source_line,
        junit_line_base,
        #[cfg(feature = "xml")]
        junit_implicit_pass: m.junit_implicit_pass.is_some(),
        dialect: m.dialect.into_inner(),
        rows,
        fields,
        sites,
        run,
        regions,
    })
}
