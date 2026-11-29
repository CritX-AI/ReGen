// SPDX-License-Identifier: Apache-2.0
//! Host side of the explicit memo: the identities every memoised node keys on.
use regen_build::{
    host::HostRoot,
    memo::{InputDeclaration, Memo, MemoContext},
};
use regen_core::{Error, Result, contracts::BuildPlan};

const MAX_EXECUTABLE: u64 = 1 << 32;

/// SHA-256 of the bytes of the running `regen` executable.
pub(crate) fn executable_sha256() -> Result<String> {
    Ok(regen_build::host::observe_running_package(MAX_EXECUTABLE)?
        .sha256()
        .to_owned())
}

/// The executable identity and compile-time feature selection of this binary.
pub(crate) fn context() -> Result<MemoContext> {
    Ok(MemoContext {
        executable_sha256: executable_sha256()?,
        features: crate::capabilities::compiled_features(),
        toolchain: None,
    })
}

/// A memo for a build plan, declaring every node pure: this host asserts
/// that its compiled built-in providers read nothing beyond their
/// plan-declared inputs, configuration and resources. The evaluator does not
/// check that assertion. Executable providers are never memoised by the
/// evaluator, whatever is declared here.
pub(crate) fn for_plan(
    root: &HostRoot,
    relative: &str,
    output: &str,
    plan: &BuildPlan<'_>,
) -> Result<Memo> {
    let overlaps = |a: &str, b: &str| {
        a == b || a.starts_with(&format!("{b}/")) || b.starts_with(&format!("{a}/"))
    };
    if overlaps(relative, output) {
        return Err(Error::invalid(
            "usage",
            "--memo-cache and --output must be disjoint",
        ));
    }
    let mut memo = Memo::new(root.memo_store(relative)?, context()?);
    for node in plan.nodes {
        memo.declare(node.id.0, InputDeclaration::pure());
    }
    Ok(memo)
}
