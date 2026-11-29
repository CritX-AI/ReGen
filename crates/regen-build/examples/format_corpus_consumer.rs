// SPDX-License-Identifier: Apache-2.0
//! Frozen TA01–TA03 preparation and held native assurance observations.
#[path = "support/format_adversary.rs"]
mod adversary;
#[path = "support/format_cases.rs"]
mod cases;
#[path = "support/format_package.rs"]
mod package;
#[path = "support/format_plan.rs"]
mod plan;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("prepare") if args.len() == 9 => package::prepare(&args[1..])?,
        Some("run") if args.len() == 5 => package::run(&args[1..])?,
        _ => return Err("usage: format_corpus_consumer prepare ROOT NAMED_ROOT SOURCE_ROOT SOURCE_PATHS_JSON LIMITS_JSON NATIVE_BINDINGS_JSON OBSERVER_BINARY NEW_PACKAGE | format_corpus_consumer run ROOT PACKAGE PARENT_REVIEW_JSON NEW_OUTPUT (data paths are confined root-relative; native bindings separately declare absolute runtime members)".into()),
    }
    Ok(())
}
