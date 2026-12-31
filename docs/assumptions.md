<!-- SPDX-License-Identifier: Apache-2.0 -->
# Assumptions of use

Before relying on a conversion, check how the receiving application reads the result and which inputs you trust. For a build or a qualification claim, also check the conditions under which you produced and tested it. Cite each applicable assumption by its `RG-AoU` identifier.

```regen-include
assumptions
```

## The receiving application interprets the file as intended

For [RG-AoU-1](#ID-RG-AoU-1), check the values and types in the application that will use them. A spreadsheet can evaluate a [CSV or TSV cell](formats.md#csv-and-tsv-tables) as a formula even when ReGen preserved its text exactly. A successful [round trip](verify.md) checks the selected relation using ReGen’s readers and writers, not the spreadsheet’s interpretation.

## You trust the inputs as your own

For [RG-AoU-2](#ID-RG-AoU-2), review the sources, templates, configuration and any raw markup they carry before opening or publishing the result. ReGen bounds its reads but does not sanitize the content. The same markup can behave differently depending on how you build the page:

- HTML templates preserve authored markup and escape ordinary substituted text. ReGen refuses substitutions inside scripts or styles. Attribute substitutions require approved quoted attributes and safe addresses. A site’s [explicit trust setting](agents/cli.md#render-and-site) can let `safe` bypass escaping. See [Rendering standalone reports](report.md) and [Build a site from template and contents](site.md).
- Non-HTML templates escape only what the template requests. Exact copies preserve scripts and SVG as supplied.
- [CommonMark-to-HTML conversion](convert.md) passes raw HTML and link destinations through. XML and XHTML escape text and attribute values but preserve elements. ReqIF can carry XHTML and tool extensions.
- The [Markdown guide builder](documentation.md#publish) renders balanced, attribute-free `details` blocks with plain-text summaries. It omits HTML comments and escapes other raw HTML.

## You control the host and working roots

For [RG-AoU-3](#ID-RG-AoU-3), run the build on a host you control. Give each job its own stable source tree and dedicated output directory. Stop other writers, including sync jobs that could replace the output’s parent, until installation or recovery finishes. ReGen replaces the whole output directory.

If `changed_source` identifies an input, stop the writer and retry with a stable copy. If an interrupted install left a journal beside `out`, inspect it before rebuilding:

```sh
regen recover --root . --output out --action observe --json
```

Keep the journal and both trees intact until you know which version to retain. Use the [recovery actions](agents/installation.md#recover-actions) allowed by the observed state. A visible file alone does not establish a completed installation.

## You select the rules and code that run

For [RG-AoU-4](#ID-RG-AoU-4), match the requested formats and mode against `regen capabilities --select conversions`. Review the mapping, loss policy and templates separately.

For example, the [ReqIF to SysML conversion](requirements.md#choose-what-may-be-dropped) stops at `req_loss_unselected` when the header has no counterpart. Check what the consumer needs before permitting that exclusion. If the header must survive, retain the ReqIF source and reject that conversion.

Input data cannot authorize a different reader or program. Compiled providers run with the host’s privileges. For a [local executable](agents/adapters.md#registration-and-identity), check its path, arguments and runtime files against the approved registration. If any member changes, stop and review the new bytes before registering them.

## You declare the inputs to reusable steps

[RG-AoU-5](#ID-RG-AoU-5) applies when a host enables [incremental evaluation](agents/operations.md#incremental-evaluation). Suppose a compiled provider reads a locale from the environment to format a date. If the host omits the locale from the declaration, changing it can leave the reuse key unchanged. ReGen can then return a correctly hashed result in the wrong language.

Declare the environment values the provider reads and identify any toolchain it depends on. Change the locale alone and compare the result with a fresh evaluation without reuse. Inspect `nodes[].memo` to see which steps ran again. If the results disagree or you cannot account for every input, disable reuse and regenerate the affected output.

## Your fixtures represent the claim

For [RG-AoU-6](#ID-RG-AoU-6), compare the [qualification fixtures](qualification.md#read-the-assurance-case) with the formats, sizes and boundary conditions in your workload. For example, a single row of simple fields does not test a [CSV or TSV reader](formats.md#csv-and-tsv-tables) on a quoted newline or a malformed final row.

Write the expected outcomes first. Check that the newline stays inside one field and that a final row with too few fields produces `csv_width` without replacing the previous output.

Record expected refusals separately from failures and untested cases. Investigate any difference from the expected outcome. If a case is missing, test it or narrow the claim to the cases you checked.
