// SPDX-License-Identifier: Apache-2.0
//! Explicit local native corpus preparation and observation. No discovery or review authority.
#[path = "support/corpus_package.rs"]
mod package;
#[path = "support/corpus_transport.rs"]
mod transport;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("prepare") if args.len() == 9 => package::prepare(&args[1..])?,
        Some("run") if args.len() == 5 => package::run(&args[1..])?,
        _ => return Err("usage: corpus_consumer prepare ROOT NAMED_ROOT FIXTURE_ROOT SOURCE_ROOT SOURCE_PATHS_JSON LIMITS_JSON OBSERVER_BINARY NEW_PACKAGE | corpus_consumer run ROOT PACKAGE REVIEW_JSON NEW_OUTPUT (all paths except ROOT are confined relative paths)".into()),
    }
    Ok(())
}
