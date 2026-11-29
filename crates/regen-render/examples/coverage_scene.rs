// SPDX-License-Identifier: Apache-2.0
//! Prints the coverage scene of an element trace, of a metrics record or set, or of both.
//! Usage: coverage_scene TRACE.json|- [METRICS.json]. A dash stands for no trace.
use regen_core::{Error, Result};

fn run() -> Result<()> {
    let usage = || Error::invalid("usage", "coverage_scene TRACE.json|- [METRICS.json]");
    let read = |path: std::ffi::OsString| {
        if path == "-" {
            Ok(None)
        } else {
            std::fs::read(path)
                .map(Some)
                .map_err(|error| Error::invalid("coverage_scene_io", error.to_string()))
        }
    };
    let mut args = std::env::args_os().skip(1);
    let trace = read(args.next().ok_or_else(usage)?)?;
    let metrics = match args.next() {
        Some(path) => read(path)?,
        None => None,
    };
    if args.next().is_some() {
        return Err(usage());
    }
    let scene = regen_render::explorer::from_records(trace.as_deref(), metrics.as_deref(), &[])?;
    println!(
        "{}",
        serde_json::to_string(&scene)
            .map_err(|error| Error::invalid("coverage_scene", error.to_string()))?
    );
    Ok(())
}
fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(2);
    }
}
