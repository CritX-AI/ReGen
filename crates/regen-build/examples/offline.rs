// SPDX-License-Identifier: Apache-2.0
//! Explicit-root API consumer with compiled providers; no executor or network.
use regen_build::{baseline, host::HostRoot};
use regen_core::{
    Error, Result,
    contracts::{BuildNodeKind, Limits},
};
use regen_formats::json::Document;
use std::{
    io::{self, Write},
    path::Path,
};
fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os()
        .skip(1)
        .map(|v| {
            v.into_string()
                .map_err(|_| Error::invalid("usage", "arguments must be valid UTF-8"))
        })
        .collect::<Result<_>>()?;
    if args.len() != 9 || !["json", "text"].contains(&args[1].as_str()) || args[7] != "--request" {
        return Err(Error::invalid(
            "usage",
            "offline ROOT json|text INPUT CONFIG DECLARATION OUTPUT DESTINATION --request REQUEST",
        )
        .into());
    }
    let limits = Limits::bounded();
    let host = HostRoot::authorize(Path::new(&args[0]))?;
    let input = host.capture(&args[2], limits.memory_bytes / 8)?;
    let config = host.capture(&args[3], limits.control_bytes)?;
    let declaration = host.capture(&args[4], limits.control_bytes)?;
    let input_document = Document::parse(&input, &limits)?;
    let config_document = Document::parse(&config, &limits)?;
    let declaration_document = Document::parse(&declaration, &limits)?;
    let package = regen_build::host::observe_running_package(limits.stream_bytes)?;
    let descriptor = regen_build::json::with_descriptor(&package, |d| {
        regen_build::descriptor_json(d, limits.control_bytes)
    })?;
    let runtime=serde_json::to_vec(&serde_json::json!({"compiled_package_sha256":package.sha256(),"runtime_custody":"not_independently_qualified","isolation":"trusted_in_process"})).map_err(|e| Error::invalid("application_identity",e.to_string()))?;
    let identity = regen_build::ExecutionIdentity {
        adapter_id: "regen-build",
        version: env!("CARGO_PKG_VERSION"),
        package: &package,
        descriptor: &descriptor,
        runtime_closure: &runtime,
    };
    let (generation, closure, selection, evaluation) = if args[1] == "json" {
        let result = baseline::transform_json(
            BuildNodeKind::Select,
            &[("input", &input_document)],
            &config_document,
            &declaration_document,
            &args[8],
            &identity,
            &limits,
        )?;
        (
            result.generation,
            result.closure,
            serde_json::to_value(result.selection)
                .map_err(|e| Error::invalid("report", e.to_string()))?,
            result.evaluation,
        )
    } else {
        let result = baseline::extract_text(
            &input_document,
            &config_document,
            &declaration_document,
            &args[8],
            &identity,
            &limits,
        )?;
        (
            result.generation,
            result.closure,
            serde_json::to_value(result.selection)
                .map_err(|e| Error::invalid("report", e.to_string()))?,
            result.evaluation,
        )
    };
    let destinations = vec![(
        generation.outputs()[0].metadata.id().to_owned(),
        args[6].clone(),
    )];
    let installed = host.install(&generation, &destinations, &args[5], &limits);
    let installation = match &installed {
        Ok(observation) => serde_json::to_value(observation)
            .map_err(|e| Error::invalid("report", e.to_string()))?,
        Err(error) => {
            serde_json::json!({"outcome":"old","synchronized":false,"error":error.to_string(),"transformation_is_independent":true})
        }
    };
    let inventory: serde_json::Value = serde_json::from_slice(&generation.inventory_json()?)
        .map_err(|e| Error::invalid("inventory", e.to_string()))?;
    let report = serde_json::json!({"transformation":"completed","inventory":inventory,"destinations":[{"artifact_id":destinations[0].0,"relative_path":destinations[0].1}],"closure":closure,"selection":selection,"evaluation":evaluation,"installation":installation,"assurance":"not_claimed"});
    let mut stdout = io::stdout().lock();
    serde_json::to_writer(&mut stdout, &report)
        .map_err(|e| Error::invalid("stdout", e.to_string()))?;
    stdout
        .write_all(b"\n")
        .map_err(|e| Error::invalid("stdout", e.to_string()))?;
    let observation = installed?;
    if !observation.outcome.holds_accepted()
        || !observation.synchronized
        || observation.cleanup_pending
    {
        return Err(Error::invalid(
            "installation_incomplete",
            observation
                .error
                .unwrap_or_else(|| "installation requires recovery".into()),
        )
        .into());
    }
    Ok(())
}
