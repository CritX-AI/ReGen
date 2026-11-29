---
name: regen-convert
description: Converts and normalizes documents with ReGen and measures what a conversion carried, changed and lost, element by element and through a chain. Use for "convert this JSON to TOML", "what does this conversion lose", "measure this conversion", "where did this value go", "trace a requirement".
license: Apache-2.0
---

# ReGen convert

Convert a document between formats with `regen`, then state with counts what arrived, what changed and what ended. Every number names its denominator, basis, scope and checker, and speaks about the measured bytes.

## Interfaces

| Operation | Command | Tool |
| --- | --- | --- |
| What this build reads, converts and admits | `regen capabilities` | `regen_capabilities` |
| Convert a document | `regen convert --from FORMAT --to FORMAT --input FILE --output DIR` | `regen_convert` |
| Normalize a document | `regen normalize --format FORMAT --input FILE --output DIR` | `regen_convert` with `to` equal to `from` |
| Rule table of a conversion | `regen rules --from FORMAT --to FORMAT` | `regen_rules` |
| Locate a unit in the source bytes | `regen source-index --format FORMAT < FILE` | `regen_source_index` |
| Model of a format | `regen model --format FORMAT` | `regen_model` |
| Measure one conversion | `regen measure --from FORMAT --to FORMAT --input FILE --output DIR` | `regen_measure` |
| Follow every element through one conversion | `regen trace --from FORMAT --to FORMAT --input FILE` | `regen_trace` |
| Import a specification and report undeclared scope | `regen requirement-set --format markdown --input FILE` | `regen_requirement_set` |
| Import a tool report with a pinned mapping | `regen map --mapping MAPPING --input REPORT` | `regen_map` |
| Follow every element through a chain | `regen trace --steps STEPS.json` | `regen_trace` with `steps` |
| Install a round trip with both outputs | `regen roundtrip --from json --via toml --input FILE --output DIR` | None: it installs files for a person; `regen_measure` with `inverse` returns the laws |
| Show the coverage explorer to a person | `regen measure --from FORMAT --to FORMAT --input FILE --output DIR --explore` | None: it writes a page for a person |
| Time a conversion | `regen measure --from FORMAT --to FORMAT --input FILE --output DIR --time N` | None: a timing depends on the machine |

In PowerShell, run `cmd /c 'regen source-index --format FORMAT < "FILE"'`, or call `regen_source_index` with `{"file": PATH}` on a server started with `--root`.

Use the tool when the session offers it and either the server has a root or the bytes are small enough to supply exactly: at most 8 KiB of text a model retypes. Otherwise run the command by the path the workspace selects. Both return the same record. A file that will be bound as evidence is written by a command, never retyped by a model. Expect the command when the output exceeds 64 KiB or the record exceeds `max_result_bytes`.

A server started with `--root` reads `{"file": PATH}` under that root and names files as the command does. Supplied bytes are named by role: `input`, `candidate`, `reference`. `regen_model`, `regen_map`, `regen_requirement_set` and `regen_source_index` return whole records; omit `detail` and `select`. Other tools default to a summary (`regen.view/1`); use `detail: "full"` for the record or `select` for named parts. A refusal is the `--json` failure document with `next`, exit 2 to 8 on the command and `isError: true` on the tool.

With `csv` enabled, select `csv` to `jsonl` or `json` for a header-bearing UTF-8 table. Select `jsonl` to `csv` for identically ordered objects of strings. Cells beginning with `=`, `+`, `-`, `@`, a tab or a carriage return are written unchanged; a spreadsheet may evaluate them. Import those cells as text. Measure with `--inverse` on the CSV/JSON Lines pair: byte restoration is against normalized spelling, not every original quote or line ending.

For XML use `xml` in either direction with `json`; the JSON input must be the ordered XML tree, not an arbitrary object. For XHTML enable `xhtml` (selects `xml`). Normalize either profile or convert between them for an XHTML root. A document type is inert; no internal subset, DTD defaults or external lookup. The XML round trip checks ReGen's XML normal form, neither the original spelling nor W3C Canonical XML.

Map Clippy JSON Lines or SARIF 2.1.0 reports. Bind each located file with `--source URI=PATH` (`sources: [{"uri": URI, "artifact": ARTIFACT}]` on `regen_map`), including byte-only SARIF locations; a missing binding is `mapping_source_missing`. For JUnit enable `xml` and bind the test files, or set `junit_line_base = "none"` in the mapping to omit positions. For `raise_limit`, `next.limit` names the budget; see [options](references/options.md).

Use `regen requirement-set --format FORMAT --input FILE` with `markdown`, `reqif`, `rst-needs`, `sysml` or `sysml-json`. Supply `--mapping`, `--needs-config` and `--property` when the input needs them; `--emit report` includes undeclared scope, `--emit set` returns just the set.

`sysml` reads text; `sysml-json` reads API element arrays, not pages. ReGen emits its own element form, unverified in other SysML tools. `--to json` writes the requirements view.

## Fail closed

- For `needs_feature`, report `next.feature`; for an unavailable conversion, report `conversion_profile` and the candidate that `next` requests. Never substitute another format, conversion or mode.
- A refusal installs nothing and leaves an earlier output unchanged. Report its code (the provider's code under `provider_diagnostics` where there is one), its span and `next`; never edit the source to make it pass without saying so.
- `--mode quick` writes no per-unit records: measure nothing from such a run.
- For conversion output over 64 KiB use the CLI. For a result over `max_result_bytes`, follow `next`: `select_less` on tools with views; `raise_limit` on `regen_model`, `regen_map`, `regen_requirement_set` and `regen_source_index`; `use_cli` at the maximum on those four tools.
- Stop at a format, conversion or option this page and its references do not name; read [references/options.md](references/options.md) first.
- `html-convert` reads HTML body fragments. CommonMark passes raw HTML and link destinations through without sanitizing them. If the source of `html-convert` or `xhtml` output is not yours, inspect the output as text or use an isolated browser profile without network access. Report which you did. Do not remove unsupported HTML to make an inverse pass; report the refusal at the supplied bytes.
- A metric is a development signal. It is never qualification, Domain Acceptance or permission to publish.

Use the default data pairs in either direction: JSON and YAML, JSON and TOML, YAML and TOML, or JSON arrays and JSON Lines. Empty arrays write zero records. Check the selected table before promising a byte round trip.

## Steps

1. **Ask the build.** `regen capabilities` or `regen_capabilities` with `detail: "full"`. Read `formats[].read`, `conversions[]` (mode, inverse, rule table), `limits` and `records.per_unit_source_bytes`. `--select conversions` returns that part alone.
2. **Choose the conversion and its options**: the two formats; `--conversion MODE` where two formats do not select one; `--records`, `--mode`, `--capacity`; the resources of a requirements format. [references/options.md](references/options.md).
3. **Convert.** The command installs `result.EXT` and the format records under `--output`, a directory it replaces whole. The tool returns the output inline with its digest and each record by digest; `detail: "full"` or `select` returns the records.
4. **Measure.** `regen measure` runs the same conversion and installs `regen-metrics.json` beside it; add `--inverse` where the conversion declares an inverse. `--detail summary` prints the summary of the installed record.
5. **Read the record** as [below](#reading-a-result); the members are in [references/records.md](references/records.md).
6. **Follow one element.** `regen trace … --select address:/PATH` gives each layer's elements at that address and the rule that carried or ended each; `--select ended` gives every element that ended.
7. **A chain.** One `regen.trace-steps/1` file lists 1 to 15 steps; each step reads what the step before it wrote. `regen trace --steps FILE` traces every element through all of them: [references/chain.md](references/chain.md).
8. **Report** as [below](#report). Hand the installed files on by digest.

## Reading a result

- `disposition` first: `completed`, or the refusal's (`unsupported`, `invalid_input`, `limit_exceeded`).
- Each metric: `value` of `of`, its `unit`, `basis` (`observation`, `table`), `scope` (`input`, `set`, `adapter`) and `checked_by`: `host` recounted it, `producer` is the adapter's own account, `declared` is a supplied list, `comparator` compared two artifacts.
- `caveats` say what the record does not establish (`single_input`, `correlated_parser`, `no_independent_oracle`); they belong in the report.
- `coverage.*` is what arrived; `fidelity.*` how it arrived (value, type, structure, order, lexeme); `loss.units` what was not carried; `roundtrip.*` what the inverse restored; `exercise.rules` which rules the input fired.
- The summary keeps every number and cites the full record by `cite.record.sha256`; `more.select` names the parts that can be asked for.

Worked through on a shipped input: [examples/worked.md](examples/worked.md).

## Report

- The conversion (`conversion` mode), the formats, the input by digest and the build (`cite.build`).
- Each number as a count over its denominator with its checker: "3 of 3 scalar values arrived, counted by the producer over the input". No composite, no "passed".
- What ended, by address and rule; each caveat; each refusal with its code and `next`.
- What was not examined, and why: a missing feature, a quick run, a refused input.

## Related skills

- `regen-adapter-engineering`: a conversion this build lacks, written outside ReGen and measured as a candidate. https://github.com/CritX-AI/ReGen
- `regen-transformation-verification`: an independent oracle and extractor before a record becomes evidence. https://github.com/CritX-AI/ReGen
