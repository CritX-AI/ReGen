// SPDX-License-Identifier: Apache-2.0
//! The ReqIF profile on pinned upstream samples: files this package did not write. Nothing upstream
//! is carried; the tests read a materialization (`scripts/materialize_upstream.py`; `.regen-upstream/`
//! or `REGEN_UPSTREAM_DIR`) of the cases `tests/upstream-requirements/SUITE/cases.json` pins, and are
//! ignored without one: not run is not passed.
//!
//! Two suites share this file. `upstream_reqif` reads `reqif` (the per-element samples and command
//! fixtures of the `strictdoc-project/reqif` library); `tests/upstream_reqif_tools.rs` includes this
//! file as a module and reads `reqif-tools` (exports of requirements tools and Eclipse RMF builds),
//! so that suite is one pin and one file.
//!
//! Each path has an observed outcome. Accepted files must also satisfy the profile laws.
//! The schema and parser comparisons live in the separate engine test targets.
//! The suites pin `.reqif` files only. A `.reqifz` archive is outside this profile and would be counted, not read.
#![cfg(feature = "reqif")]
#[path = "common/reqif.rs"]
mod upstream;
use regen_core::contracts::{Disposition, Limits};
use std::collections::BTreeMap;
use upstream::{outcome, samples, suite};

fn code(result: &Result<(Vec<u8>, Option<Vec<u8>>), regen_core::Error>) -> &'static str {
    match result {
        Ok(_) => "accepted",
        Err(error) => {
            assert!(
                matches!(
                    error.disposition,
                    Disposition::InvalidInput | Disposition::LimitExceeded
                ),
                "{error:?}"
            );
            error.code
        }
    }
}

#[test]
#[ignore = "reads materialized upstream files: run python3 scripts/materialize_upstream.py, then this test with --ignored"]
fn pinned_samples_are_read_or_refused() -> serde_json::Result<()> {
    let ((samples, archives), limits) = (samples(), Limits::bounded());
    let mut expected: BTreeMap<String, String> = serde_json::from_str(match suite() {
        "reqif" => include_str!("reqif_outcomes.json"),
        "reqif-tools" => include_str!("reqif-tools_outcomes.json"),
        _ => unreachable!(),
    })?;
    assert_eq!(archives, 0);
    for (name, bytes) in &samples {
        let result = outcome(bytes, &limits);
        assert_eq!(
            expected.remove(name).as_deref(),
            Some(code(&result)),
            "{name}"
        );
    }
    assert!(expected.is_empty(), "missing samples: {expected:?}");
    Ok(())
}
