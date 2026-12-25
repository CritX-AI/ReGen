// SPDX-License-Identifier: Apache-2.0
//! One selection, resource policy and step report for files and inline calls.
use super::*;
use regen_core::Cancellation;
use regen_formats::route::chain::{Chain, Input};

/// The ceiling for both conversion and trace step lists.
pub(crate) const MAX_HOPS: usize = 15;

pub(crate) enum Plan {
    Direct(Route),
    Via(Chain),
}

pub(super) fn name(profile: Profile) -> &'static str {
    format_name(profile).unwrap_or_else(|| profile.id())
}

pub(crate) fn available() -> impl Iterator<Item = Value> {
    FORMATS.iter().flat_map(|&(from, source)| {
        FORMATS.iter().filter_map(move |&(to, target)| {
            let chain = Chain::select(source, target)?;
            let via = chain.via().map(format_name).collect::<Option<Vec<_>>>()?;
            Some(json!({"from":from,"to":to,"via":via}))
        })
    })
}

fn suggestion(source: Profile, target: Profile) -> Option<String> {
    let chain = Chain::select(source, target)?;
    let via = chain
        .via()
        .map(format_name)
        .collect::<Option<Vec<_>>>()?
        .join(",");
    Some(format!(
        "regen convert --from {} --via {via} --to {} --input FILE --output DIR --evidence none",
        name(source),
        name(target)
    ))
}

/// Only an unnamed missing direct conversion can suggest an indirect one.
/// Measurement still asks for a candidate, and a provider failure is final.
pub(crate) fn advise(document: &mut Value, formats: &[&str], via: bool) {
    if document
        .pointer("/diagnostics/0/code")
        .and_then(Value::as_str)
        != Some("conversion_profile")
    {
        return;
    }
    if via {
        set(
            document,
            "next",
            json!({"action":"fix_input","command":"regen capabilities --select chains"}),
        );
    } else if let [from, to] = formats
        && let (Ok(source), Ok(target)) = (profile(from), profile(to))
        && let Some(command) = suggestion(source, target)
    {
        set(
            document,
            "next",
            json!({"action":"fix_input","via":"auto","command":command}),
        );
    }
}

pub(crate) fn select(
    source: Profile,
    target: Profile,
    named: Option<&str>,
    via: Option<&str>,
) -> Result<Plan> {
    let Some(via) = via else {
        return selected_route(named, source, target)
            .map(Plan::Direct)
            .map_err(|mut error| {
                if named.is_none()
                    && let Some(command) = suggestion(source, target)
                {
                    error.message =
                        format!("no direct conversion; for the checked chain use {command}");
                }
                error
            });
    };
    if named.is_some() {
        return Err(Error::invalid(
            "usage",
            "choose --via or --conversion, not both",
        ));
    }
    let invalid = || {
        Error::invalid(
            "usage",
            "--via takes auto or 1 to 14 distinct intermediate format names separated by commas, without spaces or repeated endpoints",
        )
    };
    if source == target || via.split(',').take(MAX_HOPS).count() >= MAX_HOPS {
        return Err(invalid());
    }
    let mut via_profiles = Vec::new();
    if via != "auto" {
        for (index, part) in via.split(',').enumerate() {
            if part.is_empty()
                || part.contains(char::is_whitespace)
                || via.split(',').take(index).any(|previous| previous == part)
            {
                return Err(invalid());
            }
            let intermediate = profile(part)?;
            if [source, target].contains(&intermediate) || via_profiles.contains(&intermediate) {
                return Err(invalid());
            }
            via_profiles.push(intermediate);
        }
    }
    if via == "auto"
        && (regen_formats::is_foundation(source)
            || regen_formats::is_foundation(target)
            || regen_formats::is_cert(source)
            || regen_formats::is_cert(target))
        && let Some(route) = Route::select(None, source, target)
        && route.plain().is_some()
    {
        return Ok(Plan::Direct(route));
    }
    if via == "auto"
        && Route::select(None, source, target)
            .and_then(Route::plain)
            .is_some()
    {
        return Err(Error::invalid(
            "usage",
            "these formats have a direct conversion; omit --via",
        ));
    }
    let resolved = if via == "auto" {
        Chain::select(source, target)
    } else {
        Chain::select_explicit(source, target, &via_profiles)
    };
    resolved
        .filter(|chain| chain.via().all(|p| format_name(p).is_some()))
        .map(Plan::Via)
        .ok_or_else(|| {
            Error::new(
                Disposition::Unsupported,
                "conversion_profile",
                "no approved chain for this selection; see regen capabilities --select chains",
            )
        })
}

pub(crate) fn level(
    via: Option<&str>,
    selected: Result<evidence::Level>,
) -> Result<evidence::Level> {
    if via.is_some()
        && match &selected {
            Ok(level) => level.recording.is_some(),
            Err(error) => error.code == "evidence_zip_unavailable",
        }
    {
        return Err(Error::new(
            Disposition::Unsupported,
            "chain_evidence",
            "--via requires --evidence none; use regen trace --steps STEPS.json for an element trace",
        ));
    }
    selected
}

pub(crate) fn options(
    chain: &Chain,
    resources: [bool; 3],
    strict: bool,
    input: Option<&str>,
    destination: Option<&str>,
) -> Result<()> {
    if input.is_some_and(packed_path) || destination.is_some_and(packed_path) {
        return Err(Error::new(
            Disposition::Unsupported,
            "chain_packed",
            "--via does not read or write .reqifz attachments; use a direct ReqIF conversion or supply the unpacked document",
        ));
    }
    if strict && !matches!(chain.endpoints().0, Profile::SqlPg | Profile::SqlSqlite) {
        return Err(Error::invalid("usage", "--strict requires a dump source"));
    }
    chain.resources(resources)
}

/// Reserve the dump codec's report while the next reader works. The codec
/// uses its in-memory sorter on both transports, never a scratch directory.
pub(crate) struct Budget<'a> {
    pub working: Limits,
    capacity: &'a Limits,
}

pub(crate) fn budget<'a>(chain: &Chain, limits: &'a Limits) -> Budget<'a> {
    let mut working = *limits;
    if chain
        .steps()
        .iter()
        .any(|route| route.model() == Model::SqlTables)
    {
        working.memory_bytes = working.memory_bytes.saturating_sub(limits.report_bytes);
    }
    Budget {
        working,
        capacity: limits,
    }
}

pub(crate) fn input_limit(
    chain: &Chain,
    resources: &BoundResources,
    limits: &Limits,
) -> Result<u64> {
    chain.input_limit(
        limits,
        resources
            .0
            .iter()
            .flatten()
            .map(|r| r.capacity() as u64)
            .sum(),
    )
}

pub(crate) struct Product {
    pub bytes: Vec<u8>,
    pub record: Value,
    #[cfg(feature = "sql")]
    pub sql: Option<Value>,
}

fn step(index: usize, route: &Route) -> Value {
    let (mode, source, target) = route.key();
    json!({"step":index + 1,"from":name(source),"to":name(target),"mode":mode})
}

fn layer(profile: Profile, bytes: usize, digest: &str) -> Value {
    json!({"format":name(profile),"profile":profile.id(),"bytes":bytes,"sha256":digest})
}

fn record(chain: &Chain, inputs: &[Input], resources: &BoundResources) -> Value {
    let steps: Vec<_> = chain
        .steps()
        .iter()
        .enumerate()
        .map(|(i, r)| step(i, r))
        .collect();
    let layers: Vec<_> = chain
        .steps()
        .iter()
        .zip(inputs)
        .map(|(route, input)| layer(route.key().1, input.bytes, &input.sha256))
        .collect();
    let supplied: Vec<_> = regen_formats::RESOURCE_ROLES
        .into_iter()
        .zip(resources.supplied())
        .filter_map(|(role, bytes)| {
            bytes.map(|b| json!({"role":role,"bytes":b.len(),"sha256":sha256(b)}))
        })
        .collect();
    json!({"via":chain.via().map(name).collect::<Vec<_>>(),"steps":steps,"layers":layers,"resources":supplied})
}

/// Append the final binding once the installer or the inline response has
/// computed it. A stopped conversion never names a candidate as its output.
pub(crate) fn complete(record: &mut Value, target: Profile, length: usize, digest: &str) {
    if let Some(Value::Array(layers)) = record.get_mut("layers") {
        layers.push(layer(target, length, digest));
    }
}

pub(crate) struct Failure {
    pub cause: Error,
    pub document: Value,
}

pub(crate) fn execute(
    chain: &Chain,
    input: Vec<u8>,
    resources: &BoundResources,
    budget: Budget<'_>,
    cancel: &dyn Cancellation,
) -> std::result::Result<Product, Box<Failure>> {
    // A native reader may be needed only in the middle, e.g. Markdown to XML.
    let profiles = chain
        .steps()
        .iter()
        .map(|r| Some(r.key().1))
        .chain([Some(chain.endpoints().1)]);
    let context = resources.context(profiles);
    #[cfg(feature = "sql")]
    let codec = sql::Codec::default();
    #[cfg(feature = "sql")]
    let context = regen_formats::Context {
        sql: regen_formats::sql::Context {
            codec: Some(&codec),
            ..context.sql
        },
        ..context
    };
    let mut working = budget.working;
    for resource in resources.0.iter().flatten() {
        working.memory_bytes = working
            .memory_bytes
            .saturating_sub((resource.capacity() - resource.len()) as u64);
    }
    let converted = chain
        .convert(input, &context, &working, cancel)
        .map_err(|stopped| {
            let index = stopped.step - 1;
            let route = chain.steps().get(index);
            let (cause, mut document) =
                plain::refusal(stopped.error, budget.capacity, route.map(|r| (index, r)));
            if let Some(route) = route {
                set(&mut document, "where", step(index, route));
            }
            set(
                &mut document,
                "chain",
                record(chain, &stopped.inputs, resources),
            );
            Box::new(Failure { cause, document })
        })?;
    Ok(Product {
        bytes: converted.bytes,
        record: record(chain, &converted.inputs, resources),
        #[cfg(feature = "sql")]
        sql: codec.summary.into_inner(),
    })
}

pub(super) fn install(
    chain: &Chain,
    root: &HostRoot,
    args: &Args,
    destination: &str,
    level: &evidence::Level,
    limits: &Limits,
) -> Result<(Value, u8)> {
    let path = args.get("--input")?;
    options(
        chain,
        RESOURCE_OPTIONS.map(|flag| args.values.contains_key(flag)),
        args.values.contains_key("--strict"),
        Some(path),
        Some(destination),
    )?;
    #[cfg(feature = "imports")]
    let cancel = &interrupt::command()?;
    #[cfg(not(feature = "imports"))]
    let cancel = &NeverCancel;
    let budget = budget(chain, limits);
    let resources = BoundResources::capture(args, &budget.working, |path, maximum| {
        root.capture(path, maximum)
    })?;
    regen_formats::source::check_cancel(cancel)?;
    let input = root.capture(path, input_limit(chain, &resources, &budget.working)?)?;
    let mut product = match execute(chain, input, &resources, budget, cancel) {
        Ok(product) => product,
        Err(failure) if args.json => return Ok((failure.document, error_code(&failure.cause))),
        Err(failure) => {
            if let Some(inner) = failure
                .document
                .pointer("/provider_diagnostics/0/diagnostics/0")
            {
                notice!(
                    "regen: conversion: {}: {}",
                    inner["code"].as_str().unwrap_or_default(),
                    inner["message"].as_str().unwrap_or_default()
                );
            }
            return Err(failure.cause);
        }
    };
    drop(resources);
    let mut report = json!({"disposition":"completed","transformation":"completed"});
    let (source, target) = chain.endpoints();
    let initial = match root.install_converted(
        args.get("--output")?,
        destination,
        &product.bytes,
        limits,
        &Interruption,
        cancel,
    ) {
        Ok(Ok((observation, digest, length))) => {
            complete(&mut product.record, target, product.bytes.len(), &digest);
            plain::describe(
                ("chain", source, target),
                destination,
                &mut report,
                args,
                limits,
                length,
                &digest,
            )?;
            set(&mut report, "chain", product.record);
            #[cfg(feature = "sql")]
            if let Some(summary) = product.sql
                && let Some(convenience) = report.get_mut("convenience")
            {
                set(convenience, "sql", summary);
            }
            observation
        }
        Ok(Err(error)) => return Err(error),
        Err(error)
            if matches!(
                error.disposition,
                Disposition::LimitExceeded | Disposition::Cancelled
            ) =>
        {
            return Err(error.in_phase(regen_core::contracts::DiagnosticPhase::Installation));
        }
        Err(error) => installation(Err(error)),
    };
    finish(
        Delivery {
            report,
            companion: None,
            destinations: vec![json!({"artifact_id":"result","relative_path":destination})],
            initial,
        },
        root,
        args,
        destination,
        level,
        limits,
    )
}

#[cfg(all(test, feature = "sql", feature = "yaml"))]
mod tests {
    use super::*;
    use regen_formats::source;

    #[test]
    fn chain_sql_advice_accounts_for_the_report_at_both_capacities() -> Result<()> {
        let chain = Chain::select(Profile::Yaml, Profile::SqlPg)
            .ok_or_else(|| Error::missing("SQL chain"))?;
        let bound = BoundResources::supplied_chain([None, None, None], false);
        for (capacity, mib) in [
            (Limits::bounded(), 240),
            (Limits::native_documentation(), 960),
        ] {
            let mut budget = budget(&chain, &capacity);
            assert_eq!(budget.working.memory_bytes, mib << 20);
            // Exercise the real reservations without allocating hundreds of MiB.
            let error = source::Budget::new(&budget.working, &NeverCancel, (mib << 20) + 1)
                .err()
                .ok_or_else(|| Error::missing("storage refusal"))?;
            let (cause, _) = plain::refusal(error, budget.capacity, None);
            if mib == 240 {
                assert!(
                    cause
                        .message
                        .contains("--capacity large allows 1,006,632,960 bytes")
                );
            } else {
                assert!(!cause.message.contains("--capacity large"));
            }
            let error = source::admit(b"x", &budget.working, (960 << 20) + 1 - 4096, &NeverCancel)
                .err()
                .ok_or_else(|| Error::missing("parser refusal"))?;
            let (cause, _) = plain::refusal(error, budget.capacity, None);
            assert!(!cause.message.contains("--capacity large"));
            // Leave 4096 bytes for the first parser: one byte short for "x".
            let held = budget.working.memory_bytes - chain.input_limit(&budget.working, 0)?;
            budget.working.memory_bytes = held + 4096;
            let failure = execute(&chain, b"x".to_vec(), &bound, budget, &NeverCancel)
                .err()
                .ok_or_else(|| Error::missing("chain admission"))?;
            let message = failure.cause.diagnostic_message();
            assert!(
                message.contains("4,097 bytes needed, 4,096 bytes allowed"),
                "{message}"
            );
            assert_eq!(message.contains("fits --capacity large"), mib == 240);
            assert_eq!(
                failure.document.pointer("/diagnostics/0/message"),
                Some(&json!(message))
            );
        }
        Ok(())
    }
}
