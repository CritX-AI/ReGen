// SPDX-License-Identifier: Apache-2.0
//! Local current-state administration; no network or owner-acceptance authority.
#[path = "support/current_state.rs"]
mod consumer;
// Shared native model registration also serves mutation/reconciliation consumers.
#[expect(
    dead_code,
    reason = "J-TEST: shared with the current_state test, which uses the request helpers"
)]
mod support;

fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    consumer::run(
        std::env::args_os().skip(1).collect(),
        &mut std::io::stdout().lock(),
    )
}
