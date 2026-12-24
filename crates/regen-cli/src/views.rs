// SPDX-License-Identifier: Apache-2.0
//! Views of a record, the same on the command line (`--detail`, `--select`)
//! and in `regen mcp` (`detail`, `select`): a view is a parameter of the
//! operation, computed here from the record's own bytes and from nothing else.
//!
//! - `full` is the record, byte for byte.
//! - `summary` (`regen.view/1`) is the record without its long parts: every
//!   number stays with its denominator, basis, scope and checker, and nothing
//!   that says what the record does not establish is cut. It names the full
//!   record by digest under `cite` and what can be asked for under `more`.
//! - `select` returns named parts of the full record: members by name, metrics
//!   by id, and in a trace the elements under an address with what each step
//!   did to them.
#![cfg_attr(not(feature = "mcp"), allow(dead_code))]
use super::*;
use serde_json::{Map, Value, json};

pub(super) const FORMAT: &str = "regen.view/1";
const METRICS: &str = "regen.transformation-metrics/1";
const SET: &str = "regen.transformation-metrics-set/1";
const TRACE: &str = "regen.element-trace/1";
const RULES: &str = "regen.rule-tables/1";
const ENVELOPE: &str = "regen.mcp-measure/1";
/// What `regen_measure_set` returns: the set and every measured member's result.
const SET_ENVELOPE: &str = "regen.mcp-measure-set/1";
/// What a summary leaves out of each metric: how it was derived. Its value, denominator, unit, state, basis, scope and checker stay.
const METRIC_DETAIL: [&str; 5] = ["question", "form", "from", "anchor", "parts"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Detail {
    Summary,
    Full,
}
pub(super) struct View {
    pub(super) detail: Detail,
    pub(super) select: Vec<String>,
}
impl View {
    /// `absent` is the frontend's default: the full record on the command line, the summary in the server.
    pub(super) fn parse(detail: Option<&str>, select: &[String], absent: Detail) -> Result<Self> {
        let detail = match detail {
            None => absent,
            Some("summary") => Detail::Summary,
            Some("full") => Detail::Full,
            Some(_) => return Err(Error::invalid("usage", "--detail requires summary or full")),
        };
        if select.len() > 16
            || select
                .iter()
                .any(|selector| selector.is_empty() || selector.len() > 128)
        {
            return Err(Error::invalid(
                "usage",
                "--select takes at most 16 selectors of 1 to 128 bytes",
            ));
        }
        Ok(Self {
            detail,
            select: select.to_vec(),
        })
    }
    /// The record itself is asked for.
    pub(super) fn whole(&self) -> bool {
        self.detail == Detail::Full && self.select.is_empty()
    }
}
fn encoded(document: &Value) -> Result<Vec<u8>> {
    serde_json::to_vec(document)
        .map_err(|_| Error::invalid("internal_result", "the view cannot be encoded"))
}
fn items(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}
fn without(value: &Value, dropped: &[&str]) -> Value {
    value.as_object().map_or_else(
        || value.clone(),
        |members| {
            Value::Object(
                members
                    .iter()
                    .filter(|(name, _)| !dropped.contains(&name.as_str()))
                    .map(|(name, member)| (name.clone(), member.clone()))
                    .collect(),
            )
        },
    )
}
fn each(value: &Value, reduce: impl Fn(&Value) -> Value) -> Value {
    Value::Array(items(value).iter().map(reduce).collect())
}
fn brief(metrics: &Value) -> Value {
    each(metrics, |metric| without(metric, &METRIC_DETAIL))
}
/// The items whose `field` is `wanted`, or begins with it where `wanted` ends in a dot.
fn picked(array: &Value, field: &str, wanted: &str) -> Value {
    Value::Array(
        items(array)
            .iter()
            .filter(|item| {
                item[field].as_str().is_some_and(|found| {
                    found == wanted || (wanted.ends_with('.') && found.starts_with(wanted))
                })
            })
            .cloned()
            .collect(),
    )
}

/// The view of `record`, which `operation` returned. A record this module has no summary for is returned whole.
pub(super) fn of(record: &[u8], view: &View, operation: &str, limits: &Limits) -> Result<Vec<u8>> {
    if view.whole() {
        return Ok(record.to_vec());
    }
    let value: Value = serde_json::from_slice(record)
        .map_err(|_| Error::invalid("internal_result", "the record is not JSON"))?;
    // A 2.1 product is viewed as its 2.0 form is: the same members, the run's metadata left out.
    let format = match value
        .get("format")
        .and_then(Value::as_str)
        .unwrap_or_default()
    {
        "regen.transformation-metrics/2" => METRICS,
        "regen.transformation-metrics-set/2" => SET,
        "regen.element-trace/2" => TRACE,
        other => other,
    };
    if format == SET_ENVELOPE {
        // The set's view, with each member's result by id, length and digest under `member_records`; the full
        // reply holds them whole.
        let set = encoded(value.get("metrics_set").unwrap_or(&Value::Null))?;
        let mut viewed: Value =
            serde_json::from_slice(&of(&set, view, "regen.measure-set", limits)?).map_err(
                |error| Error::invalid("internal_result", format!("the view is not JSON: {error}")),
            )?;
        let members: Vec<Value> = items(value.get("members").unwrap_or(&Value::Null))
            .iter()
            .map(|member| {
                let record = encoded(member.get("metrics").unwrap_or(&Value::Null))?;
                Ok(json!({"id":member.get("id"),"bytes":record.len(),"sha256":sha256(&record)}))
            })
            .collect::<Result<_>>()?;
        if let Some(object) = viewed.as_object_mut() {
            object.insert("member_records".into(), Value::Array(members));
        }
        return encoded(&viewed);
    }
    if format == ENVELOPE {
        if !view.select.is_empty() {
            return Err(Error::invalid(
                "view_select",
                "select applies to one record; ask for the parts of a trace with regen trace",
            ));
        }
        let part = |name: &str, operation: &str| -> Result<Value> {
            if value[name].is_null() {
                return Ok(Value::Null);
            }
            serde_json::from_slice(&of(&encoded(&value[name])?, view, operation, limits)?)
                .map_err(|_| Error::invalid("internal_result", "the view is not JSON"))
        };
        return encoded(
            &json!({"format":ENVELOPE,"metrics":part("metrics", "regen.measure")?,"trace":part("trace", "regen.trace")?}),
        );
    }
    // What a citation needs: the operation, the record by format and digest, its inputs by key and digest, and the build.
    let cited = |artifact: &Value| json!({"id":artifact["id"],"sha256":artifact["sha256"]});
    let inputs: Vec<Value> = match format {
        METRICS => items(&value["inputs"])
            .iter()
            .chain(items(&value["evidence"]))
            .map(cited)
            .collect(),
        TRACE => items(&value["layers"])
            .iter()
            .filter(|layer| layer["role"] == "source")
            .map(|layer| cited(&layer["artifact"]))
            .collect(),
        served::CONVERSION_FORMAT => vec![cited(&value["input"])],
        _ => Vec::new(),
    };
    let cite = json!({"operation":operation,"record":{"format":value.get("format"),"sha256":sha256(record),"bytes":record.len()},"inputs":inputs,
        "build":{"version":env!("CARGO_PKG_VERSION"),"package_sha256":capabilities::package_sha256(limits)?}});
    if !view.select.is_empty() {
        return encoded(
            &json!({"format":FORMAT,"view":"select","cite":cite,"selected":select(&value, format, &view.select)?}),
        );
    }
    let Some((reduced, omitted)) = summary(&value, format) else {
        return Ok(record.to_vec());
    };
    encoded(
        &json!({"format":FORMAT,"view":"summary","cite":cite,"record":reduced,"omitted":omitted,"more":{"detail":"full","select":selectors(format, &value)}}),
    )
}
/// The selectors a record of `format` answers, as the summary names them.
fn selectors(format: &str, record: &Value) -> &'static [&'static str] {
    match format {
        METRICS => &[
            "metric:ID",
            "metric:PREFIX.",
            "metrics",
            "kinds",
            "rules",
            "evidence",
            "inputs",
            "output",
        ],
        SET => &[
            "member:ID",
            "metric:ID",
            "members",
            "metrics",
            "adapters",
            "population",
            "records",
        ],
        TRACE => &[
            "address:PREFIX",
            "kind:KIND",
            "ended",
            "layers",
            "steps",
            "listing",
        ],
        RULES => &["table:ID", "tables", "without_table"],
        capabilities::FORMAT => &[
            "operations",
            "formats",
            "conversions",
            "chains",
            "resources",
            "evidence",
            "records",
            "schemas",
            "limits",
        ],
        served::CONVERSION_FORMAT if record.get("chain").is_some() => {
            if record.get("sql").is_some() {
                &["output", "sql", "evidence", "chain"]
            } else {
                &["output", "evidence", "chain"]
            }
        }
        served::CONVERSION_FORMAT => &[
            "output",
            #[cfg(feature = "sql")]
            "sql",
            "evidence",
        ],
        _ => &[],
    }
}
/// The record without its long parts, and what was left out, by member and count.
fn summary(value: &Value, format: &str) -> Option<(Value, Value)> {
    let count = |member: &str| items(&value[member]).len();
    Some(match format {
        METRICS => {
            let mut reduced = without(value, &["kinds", "rules"]);
            reduced["metrics"] = brief(&value["metrics"]);
            (
                reduced,
                json!({"kinds":count("kinds"),"rules":count("rules"),"of_each_metric":METRIC_DETAIL}),
            )
        }
        SET => {
            let mut reduced = without(value, &["records"]);
            reduced["metrics"] = brief(&value["metrics"]);
            reduced["members"] = each(&value["members"], |member| without(member, &["headline"]));
            reduced["adapters"] = each(&value["adapters"], |adapter| {
                let mut kept = json!({"id":adapter["id"],"source":adapter["source"],"target":adapter["target"]});
                if adapter["metrics"].is_array() {
                    kept["metrics"] = brief(&adapter["metrics"]);
                }
                kept
            });
            (
                reduced,
                json!({"records":count("records"),"of_each_member":["headline"],"of_each_metric":METRIC_DETAIL}),
            )
        }
        TRACE => {
            let mut reduced = value.clone();
            reduced["layers"] = each(&value["layers"], |layer| {
                without(layer, &["elements", "groups"])
            });
            reduced["steps"] = each(&value["steps"], |step| {
                let mut kept = without(step, &["links", "bundles", "evidence"]);
                // The rules that carried or ended something, and what ended or started, as counts.
                kept["rules"] = Value::Array(
                    items(&step["rules"])
                        .iter()
                        .filter(|rule| rule["count"].as_u64().is_some_and(|count| count > 0))
                        .map(|rule| without(rule, &["basis", "when", "general", "site", "detail"]))
                        .collect(),
                );
                for terminal in ["ends", "starts"] {
                    kept[terminal] =
                        each(&step[terminal], |end| without(end, &["reason", "policy"]));
                }
                kept
            });
            let listed = |member: &str, part: &str| {
                items(&value[member])
                    .iter()
                    .map(|item| items(&item[part]).len())
                    .sum::<usize>()
            };
            (
                reduced,
                json!({"elements":listed("layers", "elements"),"links":listed("steps", "links")}),
            )
        }
        RULES => {
            let mut reduced = value.clone();
            reduced["tables"] = each(&value["tables"], |report| {
                json!({"id":report["table"]["id"],"source":report["table"]["source"],"target":report["table"]["target"],"rules":items(&report["table"]["rules"]).len(),
                "sha256":report["sha256"],"metrics":brief(&report["metrics"]),"conflicts":report["conflicts"],"caveats":report["caveats"]})
            });
            (
                reduced,
                json!({"of_each_table":["table"],"of_each_metric":METRIC_DETAIL}),
            )
        }
        capabilities::FORMAT => {
            // The operations a server of this build reaches, and the rest as counts by class.
            let mut reduced = without(
                value,
                &[
                    "schemas",
                    "resources",
                    "evidence",
                    "records",
                    "chains",
                    "package_sha256",
                ],
            );
            let (reached, other): (Vec<&Value>, Vec<&Value>) = items(&value["operations"])
                .iter()
                .partition(|operation| !operation["mcp"].is_null());
            reduced["operations"] = Value::Array(
                reached
                    .into_iter()
                    // The levels each operation takes are in the full record, beside the evidence member.
                    .map(|operation| {
                        without(
                            operation,
                            &["deterministic", "class", "evidence", "formats"],
                        )
                    })
                    .collect(),
            );
            let mut classes = Map::new();
            for operation in &other {
                let class = operation["class"].as_str().unwrap_or_default();
                classes.insert(
                    class.to_owned(),
                    json!(classes.get(class).and_then(Value::as_u64).unwrap_or(0) + 1),
                );
            }
            reduced["other_operations"] = Value::Object(classes);
            // Formats and conversions as counts, so the summary has one size whatever a build compiles in; the
            // instructions of `regen mcp` name the formats read, and `formats` and `conversions` select them in full.
            let formats = items(&value["formats"]);
            let read = formats
                .iter()
                .filter(|format| format["read"] == true)
                .count();
            reduced["formats"] = json!({"read":read,"unavailable":formats.len() - read});
            let conversions = items(&value["conversions"]);
            let counted = |keep: &dyn Fn(&Value) -> bool| {
                conversions
                    .iter()
                    .filter(|conversion| keep(conversion))
                    .count()
            };
            reduced["conversions"] = json!({"normalize":counted(&|conversion| conversion["mode"] == "same-profile"),"between_formats":counted(&|conversion| conversion["mode"] != "same-profile"),
                "with_rule_table":counted(&|conversion| conversion["rule_table"] == true)});
            (
                reduced,
                json!({"operations":other.len(),"formats":formats.len(),"conversions":conversions.len(),"chains":count("chains"),"schemas":count("schemas"),"resources":count("resources")}),
            )
        }
        // A conversion's record holds its output and the level it kept; its summary is the record, and a
        // companion travels beside it, not in it.
        served::CONVERSION_FORMAT => (value.clone(), json!({})),
        _ => return None,
    })
}
/// The named parts of the full record. A selector the record does not answer is refused and not repeated.
fn select(value: &Value, format: &str, wanted: &[String]) -> Result<Value> {
    let mut selected = Map::new();
    for selector in wanted {
        let (name, argument) = selector
            .split_once(':')
            .map_or((selector.as_str(), None), |(name, argument)| {
                (name, Some(argument))
            });
        let found = match (format, name, argument) {
            (METRICS | SET, "metric", Some(id)) => picked(&value["metrics"], "id", id),
            (SET, "member", Some(id)) => {
                json!({"member":picked(&value["members"], "id", id),"record":picked(&value["records"], "id", id)})
            }
            (RULES, "table", Some(id)) => Value::Array(
                items(&value["tables"])
                    .iter()
                    .filter(|report| report["table"]["id"] == id)
                    .cloned()
                    .collect(),
            ),
            (TRACE, "address", Some(prefix)) => followed(value, |element| {
                element["address"]
                    .as_str()
                    .is_some_and(|address| address.starts_with(prefix))
            }),
            (TRACE, "kind", Some(kind)) => followed(value, |element| element["kind"] == kind),
            (TRACE, "ended", None) => each(
                &value["steps"],
                |step| json!({"id":step["id"],"totals":step["totals"],"ends":step["ends"]}),
            ),
            (_, member, None)
                if member != "format" && !format.is_empty() && value.get(member).is_some() =>
            {
                value[member].clone()
            }
            _ => {
                return Err(Error::invalid(
                    "view_select",
                    "a selector names no part of this record; the summary lists the selectors under more.select",
                ));
            }
        };
        selected.insert(selector.clone(), found);
    }
    Ok(Value::Object(selected))
}
/// The listed elements a trace holds that `matches`, each with its index in its layer, and what every step did to
/// them: the links that carried them with the rule of each, and where they ended or started. A sampled listing
/// says so: an element that is not listed is not shown to be absent.
fn followed(trace: &Value, matches: impl Fn(&Value) -> bool) -> Value {
    let mut hit: BTreeMap<String, Vec<u64>> = BTreeMap::new();
    let mut layers = Vec::new();
    for layer in items(&trace["layers"]) {
        let found: Vec<Value> = items(&layer["elements"])
            .iter()
            .enumerate()
            .filter(|(_, element)| matches(element))
            .map(|(at, element)| {
                let mut element = element.clone();
                element["at"] = json!(at);
                element
            })
            .collect();
        if found.is_empty() {
            continue;
        }
        hit.insert(
            layer["id"].as_str().unwrap_or_default().to_owned(),
            found
                .iter()
                .filter_map(|element| element["at"].as_u64())
                .collect(),
        );
        layers.push(
            json!({"id":layer["id"],"label":layer["label"],"role":layer["role"],"elements":found}),
        );
    }
    let mut steps = Vec::new();
    for step in items(&trace["steps"]) {
        let (first, target) = (step["sources"][0].as_str(), step["target"].as_str());
        let on = |layer: Option<&str>, index: &Value| {
            layer
                .and_then(|layer| hit.get(layer))
                .zip(index.as_u64())
                .is_some_and(|(found, index)| found.contains(&index))
        };
        let by = |entry: &Value| {
            let mut entry = entry.clone();
            let rule = entry["rule"]
                .as_u64()
                .and_then(|index| step["rules"].get(index as usize));
            entry["by"] = rule.map_or(
                Value::Null,
                |rule| json!({"label":rule["label"],"effect":rule["effect"]}),
            );
            entry
        };
        let links: Vec<Value> = items(&step["links"])
            .iter()
            .filter(|link| {
                on(link["source"].as_str().or(first), &link["from"]) || on(target, &link["to"])
            })
            .map(by)
            .collect();
        let ends: Vec<Value> = items(&step["ends"])
            .iter()
            .filter(|end| on(end["source"].as_str().or(first), &end["element"]))
            .map(by)
            .collect();
        let starts: Vec<Value> = items(&step["starts"])
            .iter()
            .filter(|start| on(target, &start["element"]))
            .map(by)
            .collect();
        if links.is_empty() && ends.is_empty() && starts.is_empty() {
            continue;
        }
        steps.push(json!({"id":step["id"],"sources":step["sources"],"target":step["target"],"links":links,"ends":ends,"starts":starts}));
    }
    json!({"listing":trace["listing"]["mode"],"layers":layers,"steps":steps})
}
