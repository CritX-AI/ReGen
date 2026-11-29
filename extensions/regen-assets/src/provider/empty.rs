// SPDX-License-Identifier: Apache-2.0
use super::*;

/// Only a completed, single-input independent extraction can attest a zero.
/// Source/lexical/syntax/value roots and explicit path/grammar obligations are
/// nonempty; program branches come exclusively from actual native events.
pub(super) fn emit(
    context: &InvocationContext<'_>,
    sink: &mut dyn OutputSink,
    declarations: &[Declaration],
    selected: Option<&[Universe]>,
    has_branches: bool,
) -> Result<()> {
    let Some(selected) = selected else {
        return Ok(());
    };
    if !declarations.iter().any(|d| d.role == "empty-inventories") {
        return Ok(());
    }
    let [input] = context.invocation.inputs else {
        return Err(Error::invalid(
            "empty_inventory_binding",
            "one exact extraction input required",
        ));
    };
    let mut report = Stream::begin(
        find(declarations, "empty-inventories")?,
        sink,
        context.invocation.limits.report_bytes,
        context.cancellation,
    )?;
    report.write(b"{\"format\":\"regen.empty-source-inventories/1\",\"artifact\":")?;
    report.json(input)?;
    report.write(b",\"configuration\":")?;
    report.json(context.invocation.operation.config.artifact)?;
    report.write(b",\"universes\":[")?;
    if selected.contains(&Universe::ProgramBranches) && !has_branches {
        report.write(b"{\"universe\":\"program_branches\",\"universe_version\":\"1.0.0\"}")?;
    }
    report.write(b"]}")?;
    report.finish()
}
