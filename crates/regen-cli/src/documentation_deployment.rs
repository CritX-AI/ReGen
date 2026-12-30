// SPDX-License-Identifier: Apache-2.0
//! Record the station service from local inputs to deployment and publication.
//! The field projections below measure the artifacts that the native readers accepted.
use super::*;
use regen_formats::{
    measure::record::{Artifact, MeasuredOver, Metric, Part, RuleRow},
    workload_spec::{self, EnvSource, ProjectOptions, SpecFormat},
};

#[path = "documentation_requirements.rs"]
mod guide;

pub(super) const INPUTS: [&str; 4] = [
    "examples/documentation/showcase/local-pod.json",
    "examples/documentation/showcase/local-schema.sqlite.sql",
    "examples/documentation/showcase/service-guide.md",
    "examples/documentation/showcase/regulated.rst",
];
const TITLE: &str = "From a local prototype to production deployments and regulated guides";
const SUMMARY: &str = "ReGen migrates a Podman service from SQLite to PostgreSQL and publishes standard and regulated HTML guides.";

fn bad(message: impl Into<String>) -> Error {
    Error::invalid("docs_showcase", message)
}
fn object(value: &mut Value) -> Result<&mut serde_json::Map<String, Value>> {
    value
        .as_object_mut()
        .ok_or_else(|| bad("expected an object"))
}
fn text(bytes: &[u8]) -> Result<&str> {
    std::str::from_utf8(bytes).map_err(|e| bad(e.to_string()))
}
fn json_value(bytes: &[u8]) -> Result<Value> {
    serde_json::from_slice(bytes).map_err(|e| bad(e.to_string()))
}
fn field<'a>(item: &'a Value, key: &str) -> Result<&'a str> {
    item.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| bad(format!("expected {key} in the recorded projection")))
}
fn list<'a>(item: &'a Value, key: &str) -> Result<&'a [Value]> {
    item.get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| bad(format!("expected {key} list in the recorded projection")))
}
fn convert(from: Profile, to: Profile, bytes: &[u8], limits: &Limits) -> Result<Vec<u8>> {
    let mode = if matches!(from, Profile::SqlSqlite | Profile::SqlPg) && to == Profile::Json {
        "sql-to-json-typed"
    } else {
        regen_formats::conversion_mode(from, to).ok_or_else(|| {
            bad(format!(
                "build the default CLI for {} to {}",
                from.id(),
                to.id()
            ))
        })?
    };
    #[cfg(feature = "sql")]
    let codec = crate::sql::Codec::default();
    let context = regen_formats::Context {
        rst_markup: regen_formats::rst_markup_pair(from, to),
        #[cfg(feature = "sql")]
        sql: regen_formats::sql::Context {
            codec: Some(&codec),
            options: regen_formats::sql::Options {
                strict: true,
                tables: None,
            },
        },
        #[cfg(feature = "html-convert")]
        html: Some(&regen_render::html::conversion::READER),
        needs_configuration: Some(regen_formats::DEFAULT_CERT_NEEDS_CONFIG),
        mapping: (from == Profile::Reqif || to == Profile::Reqif).then_some(guide::MAPPING),
        loss: (from == Profile::Reqif).then_some(guide::LOSS),
        ..Default::default()
    };
    let limits = &Limits {
        memory_bytes: limits.memory_bytes.min(Limits::bounded().memory_bytes),
        ..*limits
    };
    regen_formats::convert_plain(mode, from, to, bytes, &context, limits, &NeverCancel, true)
}

// A coordinate is local to the artifact. Never infer equality from a clipped display label.
struct File {
    layer: trace::Layer,
    kind: Option<&'static str>,
    bytes: Vec<u8>,
    values: Vec<String>,
}
impl File {
    fn new(
        id: &str,
        label: &str,
        position: (u64, u64),
        profile: Profile,
        media: &str,
        unit: &str,
        bytes: Vec<u8>,
    ) -> Self {
        let (rank, lane) = position;
        Self {
            kind: match profile {
                _ if regen_formats::is_workload(profile) => Some("deployment"),
                Profile::RstNeeds | Profile::CertPolicy => Some("requirements"),
                _ => None,
            },
            layer: trace::Layer {
                id: id.into(),
                label: label.into(),
                rank,
                lane,
                role: if rank == 0 { "source" } else { "target" }.into(),
                artifact: trace::LayerArtifact {
                    id: id.into(),
                    profile: Some(profile.id().to_owned()),
                    bytes: bytes.len() as u64,
                    media_type: media.into(),
                    sha256: sha256(&bytes),
                },
                universe: "typed_values".into(),
                unit: unit.into(),
                totals: trace::Totals {
                    elements: 0,
                    listed: 0,
                },
                groups: vec![],
                elements: vec![],
            },
            bytes,
            values: vec![],
        }
    }
    fn add(
        &mut self,
        key: &str,
        label: &str,
        kind: &str,
        value: &str,
        span: Option<trace::Span>,
    ) -> Result<()> {
        if self.values.len() >= 256
            || key.len() > 256
            || self.layer.elements.iter().any(|e| e.address == key)
        {
            return Err(bad(
                "use at most 256 distinct, addressable fields per showcase artifact",
            ));
        }
        self.layer.elements.push(trace::Element {
            address: key.into(),
            label: clip(label, 48),
            role: "value".into(),
            kind: kind.into(),
            text: Some(clip(value, 48)),
            span,
            ..Default::default()
        });
        self.values.push(value.into());
        self.layer.totals.elements += 1;
        self.layer.totals.listed += 1;
        Ok(())
    }
    fn fields_by_address(&self) -> BTreeMap<&str, &str> {
        self.layer
            .elements
            .iter()
            .zip(&self.values)
            .map(|(element, value)| (element.address.as_str(), value.as_str()))
            .collect()
    }
    fn part(&mut self, key: &str, label: &str, kind: &str, start: usize, end: usize) -> Result<()> {
        let part = text(&self.bytes)?
            .get(start..end)
            .ok_or_else(|| bad("invalid section boundaries"))?
            .to_owned();
        self.add(
            key,
            label,
            kind,
            &part,
            Some(trace::Span {
                start: start as u64,
                end: end as u64,
            }),
        )
    }
    fn binding(&self, role: &str) -> Artifact {
        let f = &self.layer.artifact;
        Artifact {
            id: f.id.clone(),
            label: Some(self.layer.label.clone()),
            role: role.into(),
            profile: f.profile.clone(),
            bytes: f.bytes,
            media_type: f.media_type.clone(),
            sha256: f.sha256.clone(),
        }
    }
}
fn rule_rows_from_step(step: &trace::Step, universe: &str) -> Vec<RuleRow> {
    step.rules
        .iter()
        .enumerate()
        .map(|(index, rule)| RuleRow {
            index: index as u64,
            universe: universe.to_owned(),
            source: rule.source_kind.clone(),
            when: clip(&rule.when, 32),
            effect: rule.effect.clone(),
            target: rule.target_kind.clone(),
            code: rule.code.clone(),
            label: clip(&rule.label, 48),
            fired: rule.count,
            inputs: None,
        })
        .collect()
}

fn exercise_metric(step: &trace::Step) -> Metric {
    let fired_rules = step.rules.iter().filter(|rule| rule.count > 0).count() as u64;
    Metric::share(
        "exercise.rules",
        fired_rules,
        step.rules.len() as u64,
        "rules",
    )
    .from(&["rule_table"])
    .step(&step.id)
    .adapter(&step.adapter)
    .parts(step.rules.iter().enumerate().map(|(index, rule)| {
        Part::count(rule.label.clone(), rule.count)
            .with_rule(Some(index))
            .with_note(if rule.count > 0 { "fired" } else { "unfired" })
    }))
}

#[derive(Default)]
struct Study {
    artifacts: Vec<Value>,
    relations: Vec<Value>,
    views: Vec<Value>,
    layers: Vec<trace::Layer>,
    steps: Vec<trace::Step>,
    members: Vec<measure::MemberInput>,
}

struct Route<'a> {
    id: &'a str,
    label: &'a str,
    adapter: &'a str,
    summary: &'a str,
    exclude: Option<&'a str>,
    roundtrip: Option<&'a str>,
}

impl Study {
    fn file(&mut self, file: File) -> Result<()> {
        let l = file.layer;
        let mut item = artifact(
            &l.id,
            &l.label,
            if l.rank == 0 { "input" } else { "output" },
            &l.artifact.media_type,
            &file.bytes,
        )?;
        if let Some(kind) = file.kind {
            object(&mut item)?.insert("kind".into(), json!(kind));
        }
        self.artifacts.push(item);
        self.layers.push(l);
        Ok(())
    }

    // Pair only the field addresses that the two readers actually produced.
    // The schema digest joins the local service as a second input to Compose.
    fn connect(
        &mut self,
        route: Route<'_>,
        source: &File,
        extra: Option<&File>,
        target: &File,
    ) -> Result<()> {
        let Route {
            id,
            label,
            adapter,
            summary,
            exclude,
            roundtrip,
        } = route;
        let mode = match (id, roundtrip) {
            ("configure" | "enrich", None) => "manual",
            ("html-diff", None) => "compare",
            (_, Some(grade)) => grade,
            _ => return Err(bad(format!("missing step mode for {id}"))),
        };
        let mut rules = Vec::<trace::Rule>::new();
        let mut links = Vec::new();
        let mut ends = Vec::new();
        let mut seen = BTreeSet::new();
        let mut carried = 0;
        let mut inputs = Vec::new();
        let mut sources = Vec::new();
        for (index, file) in std::iter::once(source).chain(extra).enumerate() {
            sources.push(file.layer.id.clone());
            inputs.push(file.binding(if index == 0 { "source" } else { "side_input" }));
            for (from, (a, x)) in file.layer.elements.iter().zip(&file.values).enumerate() {
                let Some((to, (b, y))) = target
                    .layer
                    .elements
                    .iter()
                    .zip(&target.values)
                    .enumerate()
                    .find(|(_, (b, _))| a.address == b.address)
                else {
                    if index == 0 {
                        let why = exclude.ok_or_else(|| bad(format!("{id} lost {}", a.address)))?;
                        ends.push(trace::Terminal {
                            element: Some(from as u64),
                            state: "excluded".into(),
                            count: 1,
                            reason: Some(why.into()),
                            policy: Some(id.into()),
                            ..Default::default()
                        });
                    }
                    continue;
                };
                if index == 0 {
                    carried += 1;
                }
                seen.insert(to as u64);
                let mut same = vec!["address".to_owned()];
                if a.kind == b.kind {
                    same.push("class".into());
                }
                if x == y {
                    same.push("value".into());
                    if a.span.is_some() && b.span.is_some() {
                        same.push("lexeme".into());
                    }
                }
                let rule = if let Some(i) = rules.iter().position(|r| {
                    r.source_kind.as_ref() == Some(&a.kind)
                        && r.target_kind.as_ref() == Some(&b.kind)
                }) {
                    i
                } else {
                    let name = if a.kind == b.kind {
                        format!("Carry {}", a.kind)
                    } else {
                        format!("{} to {}", a.kind, b.kind)
                    };
                    rules.push(trace::Rule {
                        label: clip(&name, 48),
                        effect: "mapped".into(),
                        source_kind: Some(a.kind.clone()),
                        target_kind: Some(b.kind.clone()),
                        basis: "table".into(),
                        ..Default::default()
                    });
                    rules.len() - 1
                };
                if let Some(row) = rules.get_mut(rule) {
                    row.count += 1;
                }
                links.push(trace::Link {
                    source: (index > 0).then_some(index as u64),
                    from: from as u64,
                    to: to as u64,
                    rule: rule as u64,
                    same,
                });
            }
        }
        if !ends.is_empty() {
            let rule = rules.len() as u64;
            for end in &mut ends {
                end.rule = Some(rule);
            }
            rules.push(trace::Rule {
                label: clip(exclude.unwrap_or_default(), 48),
                effect: "excluded".into(),
                basis: "table".into(),
                count: ends.len() as u64,
                ..Default::default()
            });
        }
        let starts: Vec<_> = target
            .layer
            .elements
            .iter()
            .enumerate()
            .filter(|(i, _)| !seen.contains(&(*i as u64)))
            .map(|(i, e)| trace::Terminal {
                element: Some(i as u64),
                state: "generated".into(),
                count: 1,
                reason: Some(format!("Added {} in {}", e.label, target.layer.label)),
                ..Default::default()
            })
            .collect();
        let measured = source.layer.totals.elements;
        let unit = &source.layer.unit;
        let mut evidence = vec![];
        if id == "html-diff" {
            if links.iter().any(|l| !l.same.iter().any(|p| p == "lexeme")) || starts.len() != 7 {
                return Err(bad(
                    "regulated HTML must preserve the shared guide and add only the integration heading and six requirements",
                ));
            }
            let diff = encode(
                &json!({"standard":source.layer.artifact,"regulated":target.layer.artifact,
                "unchanged":source.layer.elements.iter().zip(&target.layer.elements).map(|(a,b)|json!({"name":a.label,"source":a.span,"target":b.span})).collect::<Vec<_>>(),
                "added":target.layer.elements.iter().skip(measured as usize).collect::<Vec<_>>() }),
            )?;
            evidence.push(Evidence::of("observations", "html-comparison", &diff));
            self.artifacts.push(artifact(
                "html-comparison",
                "HTML comparison",
                "trace",
                "application/json",
                &diff,
            )?);
        }
        let step = trace::Step {
            id: id.into(),
            label: label.into(),
            adapter: adapter.into(),
            sources,
            target: Some(target.layer.id.clone()),
            disposition: "completed".into(),
            scope: trace::Scope {
                universe: source.layer.universe.clone(),
                measured,
                outside: 0,
                reason: Some(format!("Listed {unit} in {}", source.layer.label)),
            },
            totals: trace::StepTotals {
                links: links.len() as u64,
                carried,
                ended: ends.len() as u64,
                started: starts.len() as u64,
            },
            links,
            starts,
            ends,
            rules,
            bundles: None,
            evidence: evidence.clone(),
        };
        let mut metrics = vec![
            exercise_metric(&step),
            Metric::share("coverage.typed_values", carried, measured, unit)
                .from(&["source_bytes", "output_bytes"])
                .step(id),
            Metric::count("size.target_bytes", target.layer.artifact.bytes, "bytes")
                .from(&["output_bytes"])
                .step(id),
        ];
        if id == "migrate" {
            let count = |kind: &str| {
                source
                    .layer
                    .elements
                    .iter()
                    .filter(|e| e.kind == kind)
                    .count() as u64
            };
            let scalars = count("scalar");
            let columns = source
                .layer
                .elements
                .iter()
                .filter(|e| e.address.contains("/columns/"))
                .count() as u64;
            let constraints = source
                .layer
                .elements
                .iter()
                .filter(|e| e.address.contains("/constraints/"))
                .count() as u64;
            let schema_elements = columns + constraints + count("table");
            // Each source address was matched exactly once or the migration failed.
            metrics.push(
                Metric::share("coverage.scalars", scalars, scalars, "scalars")
                    .from(&["source_bytes", "output_bytes"])
                    .step(id),
            );
            metrics.push(
                Metric::share(
                    "fidelity.structure",
                    schema_elements,
                    schema_elements,
                    "schema elements",
                )
                .by("comparator")
                .from(&["comparison"])
                .step(id)
                .parts(
                    [
                        ("tables", count("table")),
                        ("columns", columns),
                        ("constraints", constraints),
                    ]
                    .map(|(key, n)| Part::share(key, n, n)),
                ),
            );
        }
        if id == "html-diff" {
            metrics.push(
                Metric::share("fidelity.structure", carried, measured, unit)
                    .by("comparator")
                    .from(&["observations"])
                    .step(id),
            );
            metrics.push(
                Metric::count("size.units", step.totals.started, "added blocks")
                    .from(&["observations"])
                    .step(id),
            );
        }
        // A one-way route has no reconstruction to compare with the source.
        if let Some(grade @ ("bytes" | "values")) = roundtrip {
            metrics.push(
                Metric::grade("roundtrip.grade", grade)
                    .by("comparator")
                    .from(&["comparison"])
                    .step(id),
            );
            metrics.push(
                Metric::verdict("roundtrip.source_restored", "pass")
                    .by("comparator")
                    .relation(grade)
                    .from(&["comparison"])
                    .step(id),
            );
        }
        let rows = rule_rows_from_step(&step, &step.scope.universe);
        let fired = rows.iter().map(|r| r.fired).collect();
        let record = Record {
            format: measure::METRICS_FORMAT.into(),
            id: id.into(),
            label: label.into(),
            operation: if id == "html-diff" {
                "compare"
            } else {
                "transform"
            }
            .into(),
            disposition: step.disposition.clone(),
            inputs,
            output: Some(target.binding("output")),
            evidence,
            measured: MeasuredOver {
                universe: step.scope.universe.clone(),
                unit: unit.clone(),
                relation: None,
                denominators: "independent".into(),
                oracle: "none".into(),
            },
            conversion: None,
            implementation: None,
            reference: None,
            metrics,
            kinds: vec![],
            rules: rows,
            timing: None,
            caveats: vec!["no_independent_oracle".into()],
        };
        self.members.push(measure::MemberInput {
            adapter: Some(adapter.into()),
            record,
            table: None,
            fired,
            code: None,
            expectation: None,
            held: false,
            value_sha256: None,
        });
        let mut check = json!({"view":id,"title":format!("{} to {}",source.layer.label,target.layer.label),"outcome":"held","summary":summary,"reversible":mode,
            "measure":{"covered":carried,"total":measured,"unit":unit},
            "facts":[fact("Adapter",adapter),fact("Added",step.totals.started.to_string()),fact("Excluded",step.totals.ended.to_string()),fact("Output SHA-256",&target.layer.artifact.sha256)]});
        if id == "html-diff" {
            object(&mut check)?.insert("evidence".into(), json!("html-comparison"));
        }
        self.relations
            .push(json!({"from":source.layer.id,"to":target.layer.id,"label":label,"check":check}));
        if let Some(file) = extra {
            self.relations
                .push(json!({"from":file.layer.id,"to":target.layer.id,"label":label}));
        }
        let mut rows = Vec::new();
        for r in &step.rules {
            let mut row = json!({
                "label":r.label,"count":r.count,"state":r.effect,
                "source":{"label":r.source_kind.as_deref().unwrap_or("Outside this projection")}
            });
            if let Some(kind) = &r.target_kind {
                object(&mut row)?.insert("target".into(), json!({"label":kind}));
            }
            rows.push(row);
        }
        if id == "html-diff" {
            for e in target.layer.elements.iter().skip(measured as usize) {
                rows.push(json!({"label":"Added","state":"mapped","target":{"label":e.label}}));
            }
        }
        self.views.push(json!({"id":id,"level":"transformation","title":label,"source":source.layer.label,"target":target.layer.label,"unit":unit,"summary":summary,"rules":rows}));
        self.steps.push(step);
        Ok(())
    }

    fn finish(mut self) -> Result<Case> {
        for layer in &mut self.layers {
            if layer.rank > 0 && self.steps.iter().any(|s| s.sources.contains(&layer.id)) {
                layer.role = "intermediate".into();
            }
        }
        let set = measure::set(measure::SetInput {
            title: TITLE.into(),
            members: self.members,
            missing: vec![],
            models: measure::models(),
            adapters: vec![],
            chain: None,
            reference: None,
            caveats: vec![],
        })?
        .to_bytes()?;
        let draft =
            trace::Trace::assemble(TITLE, SUMMARY, Some(sha256(&set)), self.layers, self.steps)?;
        let traced = trace::reduce(
            &draft,
            trace::DEFAULT_MAX_ELEMENTS,
            trace::DEFAULT_PER_STRATUM,
        )?;
        if traced.listing.mode != "complete" {
            return Err(bad("deployment trace exceeds complete listing budget"));
        }
        self.artifacts.push(artifact(
            "metrics",
            "Transformation metrics",
            "evidence",
            METRICS_MEDIA_TYPE,
            &set,
        )?);
        self.artifacts.push(artifact(
            "element-trace",
            "Element trace",
            "evidence",
            TRACE_MEDIA_TYPE,
            &traced.to_bytes()?,
        )?);
        Case::capture(
            json!({"format":"regen.static-showcase/1","title":TITLE,"summary":SUMMARY,"artifacts":self.artifacts,"relations":self.relations,"views":self.views,
            "explore":{"trace":"element-trace","metrics":"metrics"},
            "notes":["The workload checks read the generated manifests. Example image pins identify illustrative inputs. No containers start.",
            "ReqIF carries the requirements appendix. Its generated header and type definitions are excluded on return.",
            "HTML comparison checks each shared block byte for byte after the two writers use the same table whitespace."]}),
        )
    }
}

// Both schemas and row bags come from the dump codecs, including exact float bits.
fn database(file: &mut File, profile: Profile, limits: &Limits) -> Result<Value> {
    let dump = json_value(&convert(profile, Profile::Json, &file.bytes, limits)?)?;
    let schema = dump
        .get("schema")
        .ok_or_else(|| bad("missing dump schema"))?;
    let mut tables = Vec::new();
    for table in list(schema, "tables")? {
        let name = field(table, "table_name")?;
        file.add(&format!("/{name}"), name, "table", name, None)?;
        let mut columns = Vec::new();
        for column in list(table, "columns")? {
            let col = field(column, "name")?;
            let ty = column
                .get("native_type")
                .ok_or_else(|| bad("missing column type"))?;
            let kind = field(
                ty,
                if profile == Profile::SqlSqlite {
                    "declared_type"
                } else {
                    "name"
                },
            )?;
            let key = format!("{name}.{col}");
            let spelling = if profile == Profile::SqlSqlite {
                format!("{col} {kind}")
            } else {
                format!("\"{col}\" {kind}")
            };
            let sql = text(&file.bytes)?;
            let span = sql
                .find(&spelling)
                .filter(|_| sql.matches(&spelling).count() == 1)
                .map(|p| {
                    let end = (p + spelling.len()) as u64;
                    trace::Span {
                        start: end - kind.len() as u64,
                        end,
                    }
                });
            file.add(&format!("/{name}/columns/{col}"), &key, kind, kind, span)?;
            columns.push(json!([col, ty.get("affinity"), column.get("nullable")]));
        }
        let constraints = list(table, "constraints")?;
        for c in constraints {
            let kind = field(c, "kind")?;
            let key = field(c, "name")?;
            let mut fields = list(c, "columns")?
                .iter()
                .map(|v| v.as_str().ok_or_else(|| bad("invalid key column")))
                .collect::<Result<Vec<_>>>()?
                .join(", ");
            if kind == "foreign_key" {
                let table = field(c, "referenced_table")?;
                let referenced = list(c, "referenced_columns")?
                    .iter()
                    .map(|v| v.as_str().ok_or_else(|| bad("invalid referenced column")))
                    .collect::<Result<Vec<_>>>()?
                    .join(", ");
                fields = format!("{fields} → {table}({referenced})");
            }
            file.add(
                &format!("/{name}/constraints/{key}"),
                key,
                kind,
                &fields,
                None,
            )?;
        }
        let rows = list(
            dump.get("rows").ok_or_else(|| bad("missing rows"))?,
            field(table, "id")?,
        )?;
        for (i, row) in rows.iter().enumerate() {
            let cells = row.as_array().ok_or_else(|| bad("expected a typed row"))?;
            if columns.len() != cells.len() {
                return Err(bad("row width differs from schema"));
            }
            for (column, cell) in list(table, "columns")?.iter().zip(cells) {
                let col = field(column, "name")?;
                let kind = field(cell, "t")?;
                let value = field(cell, if kind == "float" { "bits" } else { "v" })?;
                file.add(
                    &format!("/{name}/rows/{i}/{col}"),
                    &format!("{name}[{i}].{col}"),
                    "scalar",
                    value,
                    None,
                )?;
            }
        }
        tables.push(json!([name, columns, constraints, rows]));
    }
    let digest = sha256(&file.bytes);
    file.add("/migration", "Schema SHA-256", "dump digest", &digest, None)?;
    Ok(Value::Array(tables))
}

fn project(from: SpecFormat, to: SpecFormat, bytes: &[u8]) -> Result<Vec<u8>> {
    let result = workload_spec::project_spec(
        from,
        to,
        bytes,
        ProjectOptions {
            public_data: true,
            projection_only: true,
            allow_loss: false,
        },
    )?;
    result.candidate.ok_or_else(|| {
        bad(format!(
            "resolve blocked fields before projecting {}",
            to.as_str()
        ))
    })
}

fn production(local: &[u8], digest: &str, limits: &Limits) -> Result<Vec<u8>> {
    let projected = project(SpecFormat::Pod, SpecFormat::Compose, local)?;
    let mut stack = json_value(&convert(Profile::Yaml, Profile::Json, &projected, limits)?)?;
    let app = stack
        .pointer_mut("/services/collector")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| bad("expected the collector Pod"))?;
    app.remove("volumes");
    app.insert("environment".into(),json!({"DB_DRIVER":"postgresql","PGHOST":"postgres","PGSSLMODE":"verify-full","AUDIT_DAYS":"90","SCHEMA_SHA256":digest}));
    object(&mut stack)?.insert("volumes".into(), json!({"pgdata":{}}));
    object(stack.get_mut("services").ok_or_else(||bad("missing collector service"))?)?.insert("postgres".into(),json!({
        "image":"registry.example.org/stations/postgres@sha256:5be905d47e3500a4d487795824ae900edf33fdcf96ef6cf30d715f0b0305a271",
        "user":"10002","read_only":true,"expose":["5432/tcp"],"volumes":["pgdata:/var/lib/postgresql/data"],
        "command":["postgres","-c","ssl=on"],"restart":"always"
    }));
    convert(Profile::Json, Profile::Yaml, &encode(&stack)?, limits)
}

fn workload(file: &mut File, format: SpecFormat, digest: &str) -> Result<Option<Value>> {
    let spec = workload_spec::parse_spec(format, &file.bytes)?;
    let service = |id: &str| {
        spec.services
            .iter()
            .find(|s| s.id == id)
            .ok_or_else(|| bad(format!("missing service {id}")))
    };
    let app = service("collector")?;
    let setting = |key: &str| match app.env.get(key) {
        Some(EnvSource::Literal { value }) => Ok(value.as_str()),
        _ => Err(bad(format!("missing {key} in collector"))),
    };
    for svc in &spec.services {
        let uid = svc
            .user
            .as_ref()
            .and_then(|u| u.user.as_deref())
            .ok_or_else(|| bad("missing workload UID"))?;
        if uid.parse::<u32>().unwrap_or_default() == 0 || !svc.read_only_rootfs {
            return Err(bad(format!(
                "{} needs a nonzero UID and a read-only root",
                svc.id
            )));
        }
        let mut fields = vec![
            ("image", svc.image.clone()),
            ("uid", uid.into()),
            ("read-only", svc.read_only_rootfs.to_string()),
        ];
        for port in &svc.ports {
            fields.push(("listener", format!("{} / {:?}", port.target, port.scope)));
        }
        for (name, value) in fields {
            file.add(
                &format!("/{}/{name}", svc.id),
                &format!("{} {name}", svc.id),
                name,
                &value,
                None,
            )?;
        }
        for (key, value) in &svc.env {
            if let EnvSource::Literal { value } = value {
                let address = if key == "SCHEMA_SHA256" {
                    "/migration".into()
                } else {
                    format!("/{}/env/{key}", svc.id)
                };
                file.add(&address, key, "setting", value, None)?;
            }
        }
        for m in &svc.mounts {
            file.add(
                &format!("/{}/mount", svc.id),
                &format!("{} volume", svc.id),
                "mount",
                &m.target,
                None,
            )?;
        }
    }
    if format == SpecFormat::Pod {
        if spec.services.len() != 1
            || setting("DB_DRIVER")? != "sqlite"
            || setting("DB_FILE")? != "/data/readings.db"
            || !app.mounts.iter().any(|m| m.target == "/data")
        {
            return Err(bad(
                "expected one local SQLite collector with its /data mount",
            ));
        }
        return Ok(None);
    }
    let db = service("postgres")?;
    if spec.services.len() != 2
        || setting("DB_DRIVER")? != "postgresql"
        || setting("PGHOST")? != db.id
        || db.ports.len() != 1
        || !db.ports.iter().all(|p| {
            p.target == 5432 && p.published.is_none() && p.scope != workload_spec::PortScope::Host
        })
        || !db.args.iter().any(|s| s == "ssl=on")
        || setting("SCHEMA_SHA256")? != digest
        || !spec.services.iter().all(|s| {
            s.image
                .split_once("@sha256:")
                .is_some_and(|(_, d)| d.len() == 64 && d.bytes().all(|b| b.is_ascii_hexdigit()))
        })
    {
        return Err(bad(format!(
            "check the {format:?} PostgreSQL endpoint, TLS, image pins and migration digest"
        )));
    }
    let days = setting("AUDIT_DAYS")?
        .parse::<u32>()
        .map_err(|e| bad(format!("expected an audit day count: {e}")))?;
    Ok(Some(json!({
        "transport":setting("PGSSLMODE")?,
        "database":"internal",
        "images":"sha256",
        "execution":"nonroot-readonly",
        "migration":"verified",
        "audit_days":days
    })))
}

pub(super) fn measure(limits: &Limits, read: &mut Reader<'_>) -> Result<Case> {
    let [pod_path, sql_path, doc_path, req_path] = INPUTS;
    let mut pod = File::new(
        "local-pod",
        "Podman Pod",
        (0, 1),
        Profile::Pod,
        "application/json",
        "fields",
        read(pod_path)?,
    );
    let mut sqlite = File::new(
        "sqlite",
        "SQLite",
        (0, 0),
        Profile::SqlSqlite,
        "application/sql",
        "SQL elements",
        read(sql_path)?,
    );
    let mut pg = File::new(
        "postgres-schema",
        "PostgreSQL",
        (1, 0),
        Profile::SqlPg,
        "application/sql",
        "SQL elements",
        convert(Profile::SqlSqlite, Profile::SqlPg, &sqlite.bytes, limits)?,
    );
    let original = database(&mut sqlite, Profile::SqlSqlite, limits)?;
    database(&mut pg, Profile::SqlPg, limits)?;
    let mut back = File::new(
        "sqlite-return",
        "SQLite return",
        (0, 0),
        Profile::SqlSqlite,
        "application/sql",
        "SQL elements",
        convert(Profile::SqlPg, Profile::SqlSqlite, &pg.bytes, limits)?,
    );
    if original != database(&mut back, Profile::SqlSqlite, limits)? {
        return Err(bad(
            "SQLite schema, affinities, constraints or seed values changed on return",
        ));
    }
    let mut study = Study::default();
    study.artifacts.push(artifact(
        "sqlite-return",
        "Returned SQLite",
        "trace",
        "application/sql",
        &back.bytes,
    )?);
    study.connect(
        Route {
            id: "migrate",
            label: "Migrate",
            adapter: "sql-sqlite-to-pg",
            summary: "Compare declared column types, keys and seed cells. The inverse restores \
                column affinities, nullability, constraints and typed rows.",
            exclude: None,
            roundtrip: Some(reversibility(sqlite.bytes == back.bytes, true)),
        },
        &sqlite,
        None,
        &pg,
    )?;
    let digest = &pg.layer.artifact.sha256;
    workload(&mut pod, SpecFormat::Pod, digest)?;
    let mut compose = File::new(
        "compose",
        "Compose",
        (2, 0),
        Profile::Compose,
        "application/yaml",
        "fields",
        production(&pod.bytes, digest, limits)?,
    );
    let observed = workload(&mut compose, SpecFormat::Compose, digest)?
        .ok_or_else(|| bad("missing Compose checks"))?;
    study.connect(
        Route {
            id: "configure",
            label: "Configure",
            adapter: "pod-to-compose-with-postgresql",
            summary: "The collector keeps its image, listener and process settings. PostgreSQL \
                replaces the SQLite file and volume. The collector binds the migrated \
                dump by SHA-256.",
            exclude: Some("PostgreSQL replaces local SQLite storage"),
            roundtrip: None,
        },
        &pod,
        Some(&pg),
        &compose,
    )?;
    let compose_fields = compose.fields_by_address();
    let mut targets = Vec::new();
    for (id, name, verb, format, profile, media, lane) in [
        (
            "kubernetes",
            "Kubernetes",
            "Cluster",
            SpecFormat::K8s,
            Profile::K8s,
            "application/yaml",
            0,
        ),
        (
            "quadlet",
            "Podman Quadlet",
            "Host",
            SpecFormat::Quadlet,
            Profile::Quadlet,
            "text/plain",
            1,
        ),
    ] {
        let mut file = File::new(
            id,
            name,
            (3, lane),
            profile,
            media,
            "fields",
            project(SpecFormat::Compose, format, &compose.bytes)?,
        );
        if workload(&mut file, format, digest)?.as_ref() != Some(&observed) {
            return Err(bad(format!(
                "{name} differs from Compose on regulated settings"
            )));
        }
        let mut returned = File::new(
            &format!("{id}-return"),
            &format!("Compose from {name}"),
            (2, 0),
            Profile::Compose,
            "application/yaml",
            "fields",
            project(format, SpecFormat::Compose, &file.bytes)?,
        );
        if workload(&mut returned, SpecFormat::Compose, digest)?.as_ref() != Some(&observed) {
            return Err(bad(format!(
                "check the regulated settings in Compose reconstructed from {name}"
            )));
        }
        if returned.fields_by_address() != compose_fields {
            return Err(bad(format!(
                "check the field addresses and values in Compose reconstructed from {name}"
            )));
        }
        study.artifacts.push(artifact(
            &returned.layer.id,
            &returned.layer.label,
            "trace",
            &returned.layer.artifact.media_type,
            &returned.bytes,
        )?);
        study.connect(
            Route {
                id,
                label: verb,
                adapter: &format!("compose-to-{}", profile.id()),
                summary: "Port 5432 stays internal. Reconstructing Compose restores both \
                    services with the same regulated settings and schema digest.",
                exclude: None,
                roundtrip: Some(reversibility(compose.bytes == returned.bytes, true)),
            },
            &compose,
            None,
            &file,
        )?;
        targets.push(file);
    }
    let mut observations = observed;
    object(&mut observations)?.insert(
        "manifests".into(),
        json!(
            std::iter::once(&compose)
                .chain(&targets)
                .map(|f| &f.layer.artifact)
                .collect::<Vec<_>>()
        ),
    );
    object(&mut observations)?.insert("schema_sha256".into(), json!(digest));
    study.artifacts.push(artifact(
        "deployment",
        "Deployment checks",
        "evidence",
        "application/json",
        &encode(&observations)?,
    )?);
    for f in [sqlite, pod, pg, compose].into_iter().chain(targets) {
        study.file(f)?;
    }
    guide::record(
        &mut study,
        read(doc_path)?,
        read(req_path)?,
        &observations,
        limits,
    )?;
    study.finish()
}
