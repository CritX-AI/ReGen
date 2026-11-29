// SPDX-License-Identifier: Apache-2.0
use crate::inventory::{FilePlan, ResourcePlan};
use crate::*;

fn unit(
    input: &ArtifactRef<'_>,
    occurrence: &mut u64,
    path: &[&str],
    emit: &mut impl FnMut(&UnitRef<'_>) -> Result<()>,
) -> Result<()> {
    let mut hash = regen_core::StreamHasher::new();
    hash.update(b"regen.asset-obligation/1\0");
    hash.update(input.id.0.as_bytes());
    hash.update(input.sha256.0.as_bytes());
    hash.update(&occurrence.to_le_bytes());
    for part in path {
        hash.update(&(part.len() as u64).to_le_bytes());
        hash.update(part.as_bytes());
    }
    let id = format!("u-{}", hash.finish());
    let texts: [Text<'_>; 4] = std::array::from_fn(|i| Text(path.get(i).copied().unwrap_or("")));
    let refs: [&Text<'_>; 4] = std::array::from_fn(|i| &texts[i]);
    emit(&UnitRef {
        id: &Id(&id),
        universe: &Universe::DomainObligations,
        universe_version: &Version("1.0.0"),
        span: None,
        occurrence: &Count(*occurrence),
        path: &refs[..path.len()],
    })?;
    *occurrence += 1;
    Ok(())
}
pub(super) fn obligations(
    input: &ArtifactRef<'_>,
    plan: &FilePlan,
    language: Language,
    mut emit: impl FnMut(&UnitRef<'_>) -> Result<()>,
) -> Result<()> {
    let mut occurrence = 1u64;
    let mut unit = |path: &[&str]| unit(input, &mut occurrence, path, &mut emit);
    // Source denominators must also be obtainable by independently bound Index
    // contexts. Output decisions and operation-owner identity belong to the
    // bound asset inventory, not additional invented original-source units.
    unit(&["asset", "source-path", &plan.path])?;
    unit(&[
        "asset",
        "grammar",
        match language {
            Language::Copy => "opaque",
            Language::Css => "css",
            Language::Javascript => "javascript",
            Language::Scss => "scss",
            Language::Sass => "sass",
        },
    ])?;
    for notice in &plan.notices {
        unit(&["asset", "license-notice", notice])?;
    }
    for dependency in &plan.dependencies {
        unit(&[
            "asset",
            "dependency",
            &dependency.request,
            &dependency.target,
        ])?;
    }
    Ok(())
}
pub(super) fn resource_obligations(
    input: &ArtifactRef<'_>,
    plan: &ResourcePlan,
    mut emit: impl FnMut(&UnitRef<'_>) -> Result<()>,
) -> Result<()> {
    let mut occurrence = 1u64;
    unit(
        input,
        &mut occurrence,
        &["asset", "source-path", &plan.logical_id],
        &mut emit,
    )?;
    unit(
        input,
        &mut occurrence,
        &["asset", "grammar", &plan.syntax],
        &mut emit,
    )?;
    for edge in &plan.dependencies {
        unit(
            input,
            &mut occurrence,
            &["asset", "dependency", &edge.request, &edge.target],
            &mut emit,
        )?;
    }
    Ok(())
}
