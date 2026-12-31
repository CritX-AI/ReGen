<!-- SPDX-License-Identifier: Apache-2.0 -->
# Tuning size limits

> **Agent track.** Exact contracts for coding agents and integrators. To get ReGen running, read [Getting started: installing ReGen](../start.md).

On a limit failure (CLI exit 5), identify the stage that stopped and compare its reported demand with its allowance. A small input can still produce a deep tree, a large report or a response too big for MCP. Keep the diagnostic code and follow `next` in `--json` or MCP when supplied. If installation is uncertain, [inspect it before retrying](installation.md#recover-actions).

## Find the budget that stopped the job

| What ran out | What to change |
| --- | --- |
| Format storage, units or report bytes | Check the [capacity](#choose-a-capacity) and [which records you need](#choose-what-to-retain-during-conversion). A larger allowance for one stage does not guarantee the next will fit. |
| Markdown source, normalized page or attachment | On a guide project, adjust just the [named rendering limit](#adjust-a-project-limit). Split a long chapter if the whole build is already at capacity. |
| Trace listing or tool response | Request a [smaller view](#fit-a-trace-or-tool-response) or use the CLI for a file. |
| Imported tool report | Use the limit named by `regen map`, for example `--report-bytes 8388608` for an 8 MiB report. The [mapping limits](formats.md#mapping-a-tool-report) are separate from conversion capacity. |
| Nesting or record width | Reshape the input. Neither capacity admits a 65th nested JSON array or a 4,097th CSV or TSV field in a record. Check [depth after conversion](#nesting-can-bind-before-file-size) too. |

Check the selected [reader and writer constraints](formats.md). Split only at complete records or independent modules. Repeat CSV and TSV headers and keep attachments and references with their owners. If links cross a boundary, move it or check the reassembled result. Separate passes cannot establish a whole-file relation.

## Choose a capacity

`--capacity` accepts `bounded` or `large`. Format commands start at `bounded` unless they name a requirements format, which selects `large`. Sites start at `bounded`; guide projects, `documentation`, `docs-dev` and `editor-session` start at `large`.

| Allowance | `bounded` | `large` |
| --- | ---: | ---: |
| Accounted memory for format commands | 256 MiB | 1 GiB |
| Units per artifact for format records | 1,000,000 | 4,000,000 |
| Report bytes for format commands | 16 MiB | 64 MiB |
| Accounted memory for site and guide builds | 1 GiB | 16 GiB |
| Aggregate encoded reports for a site or guide | 16 MiB | 256 MiB |

These are accounting limits, not reserved RAM or process RSS ceilings. If the refused demand fits `large` and the machine has room, repeat the command with `--capacity large`. Keep the same input, comparison, loss policy and required evidence. For example, from a directory containing `input.json`:

```sh
regen convert --from json --to toml --input input.json --output converted --capacity large
```

Check `converted/result.toml` on success. Use a dedicated output directory; a successful run replaces it. If the job already uses `large`, reduce the input or the work requested. A larger budget cannot make an unsupported value representable.

## Adjust a project limit

On `regen run` or `regen preview`, repeat `--limit KEY=VALUE` with different keys. Each value is a positive integer in bytes or counts, without a suffix. The command overrides the project's `limits` for this invocation. For example, to admit a 6 MiB Markdown chapter and up to 12 MiB after normalization under `bounded`, run this from a guide project:

```sh
regen run --root . --capacity bounded --limit markdown_bytes=6291456 --limit normalized_bytes=12582912
```

To keep those settings, add `"limits":{"markdown_bytes":6291456,"normalized_bytes":12582912}` to `regen.project.json` alongside `"format":"regen.project/2"`. This leaves `attachment_bytes` unchanged. The three adapter budgets can exceed their defaults within the input and memory budgets. Direct `docs-dev` and `documentation` take `--capacity`, not `--limit`.

The maximum `report_bytes` is 268,435,456. Set `depth` to lower the rendering depth limit from its maximum of 64. It does not change the fixed [nesting limits of format readers](#nesting-can-bind-before-file-size). See [all rendering keys and bounds](component-libraries.md#set-rendering-limits).

## Fit a trace or tool response

`trace` and `measure --trace` accept `--max-elements` from 16 through 4,096. Lower it to shorten a listing; raise it if the requested listing needs more entries. It does not change the measured population. The trace itself has a separate 4 MiB limit.

For MCP `result_limit`, check `next`. The view and any encoded companion share `max_result_bytes` (1,024 to 8,388,608 bytes). The default is 32,768 bytes, or 8,388,608 when `regen_convert`, `regen_measure`, `regen_measure_set` or `regen_trace` returns `regen-evidence.zip`. An explicit smaller limit still applies. Use `detail: "summary"` or `select` where supported. For a result too large for MCP, use the [corresponding command](interfaces.md).

## Choose what to retain during conversion

For a large conversion, first choose the output you need. With `--output` and `--evidence none`, `convert` and `normalize` open the input directly and stage the result on the destination filesystem. A malformed final row leaves the previous output intact.

CSV, TSV and JSON Lines conversions to CSV, TSV, JSON Lines or JSON keep a record and its header. SQL dump conversion streams rows; ordering can require scratch files. CommonMark streams parser events into the writer and can replay the input for layout. HTML validation can omit the observation ledger, while conversion still needs a parsed structure. Neither markup path promises constant memory for a whole document.

The compact TOML 1.1 reader builds an ordered tree from grammar events and indexes wide tables. Size the tree for keys and nesting as well as file length. The earlier measurements below identify the reader and workload they describe.

`measure` and `trace` count live decisions at `none` and `summary`. For operations that keep evidence, check the [units allowed per artifact](#choose-a-capacity) before splitting requirements. Keep links between modules intact.

`--evidence complete` retains individual records. Writing the ZIP for multi-megabyte inputs remains an open performance question. Plain conversion timings exclude that work; time the complete command on representative inputs before sizing a job.

## Size a site build

Use `regen run --root my-site --evidence summary` for fingerprints. It checks the pages, fragments and delivered files without retaining a source map for each page. If you need source navigation, keep `complete` and select `--capacity large` when the reported demand fits its [evidence budgets](cli.md#choose-rendering-capacity-and-retained-records). If the site still exceeds a budget, reduce the build size. See [Edit from the browser](../edit-from-browser.md).

The first three numeric columns are limits. The last two show measured builds. With `complete`, page reports can exhaust the report budget well before the site reaches its file limit.

| Site capacity | Generated files | Captured sources | Copied files | Largest `none` or `summary` build measured | Largest `complete` build on the measured fixture |
| --- | ---: | ---: | ---: | --- | --- |
| `bounded` (default) | 16,384 | 65,536 | 65,536 | 16,384 pages at both levels | 135 pages; 136 exceeded the 16 MiB report budget |
| `large` | 262,144 | 1,048,576 | 1,048,576 | 32,768 pages at `summary` | 375 pages under the earlier 64 MiB report budget |

The page and copy budgets are separate. A clean default build installed 16,384 pages, 65,536 small copies and the fixed `sitemap.xml`: 81,921 files. A fragment link into a copied SVG was checked without charging it as a generated page. Count each distinct captured input, including a shared data file or template; a page is not a unit of source accounting.

`files` streams exact copies separately from generated pages. Content addressing uses the final asset bytes, after optional `scss` compilation, `minify` and image generation by `regen-site-images`. Set project `limits` or repeat `--limit KEY=VALUE` to change [rendering budgets](component-libraries.md#set-rendering-limits) without changing the evidence level.

### Compare page growth with report growth

The [Linux release workload](../../scripts/measure-site-capacity.py) generates about 25 KB of HTML per page. For bilingual sites of 1,000, 5,000 and 16,384 pages, the largest measured increase in peak RSS between adjacent sizes was 25.2 KiB per additional page at `none` and 25.1 KiB at `summary`. The `large` row gives the build measured, not a run at the contract ceiling.

The complete-record probe uses one language so the workload can grow one page at a time. At 136 pages the `bounded` build needed at least 16,891,649 report bytes (16,777,216 allowed). At 376 pages the `large` build needed at least 67,180,052 bytes under the earlier 67,108,864-byte limit. Both sites completed with `--evidence summary` at the same capacity. The 376-page result does not establish a page limit for the current 256 MiB budget. A different template or source map changes these boundaries.

## File-backed conversion measurements

The Linux release command normalized 23,709 bytes of JSON in 0.011 seconds (median of seven runs), down from 0.044 seconds through the evaluator. A 42,507,807-byte JSON input that previously exceeded snapshot storage normalized in 0.197 seconds at 96 MiB peak RSS.

| Plain command | Input bytes | Seconds | Input MB/s | Peak RSS (MiB) |
| --- | ---: | ---: | ---: | ---: |
| Normalize CSV | 20,391,553 | 0.194 | 152 | 18.1 |
| Normalize JSON Lines | 27,600,489 | 0.351 | 95 | 19.6 |
| Normalize JSON | 13,092,950 | 0.127 | 196 | 40.9 |
| Normalize XML | 8,047,397 | 0.094 | 238 | 31.1 |
| XML to JSON | 8,047,397 | 0.309 | 32 | 148.1 |
| Normalize YAML | 8,350,169 | 0.403 | 24 | 99.8 |
| Normalize TOML | 8,330,377 | Refused for tree storage | Not measured | 69.3 |
| Normalize ReqIF | 10,913,889 | 0.348 | 38 | 126.7 |
| Normalize SysML API JSON | 8,161,670 | 0.148 | 92 | 73.0 |
| CSV to JSON Lines | 1,149,094,377 | 14.222 | 81 | 12.4 |
| JSON Lines to CSV | 1,173,366,210 | 8.746 | 135 | 11.9 |

All table entries used `--capacity bounded --evidence none`. The two conversions above 1 GiB were measured separately and produced the same output bytes as the earlier runs. Seconds are wall time (one run above 1 GiB, otherwise the median of three). Throughput divides decimal input MB by wall time less a fixed 0.060 seconds for startup. RSS is the largest child peak.

Increasing from 100,000 to 1,000,000 rows changed peak RSS by less than 0.6 MiB in either direction. Allow disk space for the output width: the largest CSV produced 2,963,944,144 bytes of JSON Lines. XML to JSON did not reach 50 MB/s on this shape. The TOML reader exhausted its default memory budget before it could write.

## Packed ReqIF exchanges

The 4,000-object sample bundled 500 attachments of 64 KiB each (31.25 MiB total). A separate eight-object sample bundled one 1.0625 GiB attachment in a stored ZIP member. Both ran with `--capacity bounded --evidence none`.

| Packed input bytes | Command | Installed files | Wall seconds | Input MB/s | Peak RSS (MiB) |
| ---: | --- | ---: | ---: | ---: | ---: |
| 33,127,817 | Normalize to `.reqifz` | 1 | 0.556 | 59.7 | 120.3 |
| 33,127,817 | Normalize to `.reqif` with attachments | 501 | 1.432 | 23.2 | 119.9 |
| 33,127,817 | Convert to JSON with attachments | 501 | 1.040 | 31.9 | 119.2 |
| 1,140,852,862 | Normalize to `.reqifz` | 1 | 2.697 | 423.2 | 13.9 |
| 1,140,852,862 | Convert to JSON with attachment | 2 | 1.860 | 613.6 | 13.4 |

Wall time and decimal packed input MB/s are medians of two Linux release runs, including startup and installation. RSS is the higher child peak. SHA-256 checks outside the timed interval verified each copied attachment and byte-identical packed results across repeats. The lower RSS on the larger archive reflects its much smaller XML document.

To repeat the 4,000-object case, generate the packed input and run the benchmark with scratch space on the same filesystem:

```sh
python3 examples/transformations/scale_inputs.py reqif large --seed 1 \
  --attachments 65536 --pack /scratch/large-att.reqifz
python3 examples/transformations/scale.py --binary /absolute/path/to/regen \
  --reqifz /scratch/large-att.reqifz --work /scratch --log /scratch/packed.jsonl
```

The log records input and output digests, including each attachment, and the number of files installed. Use `--targets reqifz reqif json` to select destinations.

## Earlier measurements with the evaluator

The earlier evaluator retained the input and output even when a reader could process one record at a time. Use these results to compare operations on one shape, not to predict the maximum file size for a current plain conversion.

These Linux x86-64 measurements used one all-feature release executable, seed 1 and an 8 GiB process-group limit. Each large normalization ran twice with no capacity or evidence option and a 120 s deadline. The table shows wall time and the larger of the two command-process RSS peaks, rounded to the nearest MiB. It excludes the input generator. A row is a sample of one shape and operation, not a maximum file size.

All normalizations in the table completed at their default capacity, and the HTML fragment converted to CommonMark. In separate runs, the 8,415,081-byte YAML sample normalized in 1.205 to 1.206 s (129 MiB peak RSS). The 8,401,373-byte TOML sample was refused for TOML tree storage at the default capacity; it has no successful throughput measurement at that capacity.

| Source | Large workload | Input bytes | Normalization unless stated | Peak RSS (MiB) |
| --- | --- | ---: | --- | ---: |
| ReqIF | 4,000 objects, seven attribute definitions (five valued on every object), 15,674 relations, eight hierarchy levels | 10,913,889 | 0.712 to 0.715 s | 185 |
| reStructuredText | 10,000 sections | 1,333,271 | 0.274 to 0.280 s | 78 |
| Sphinx-Needs | 10,000 needs | 2,218,439 | 0.678 to 0.683 s | 139 |
| needs JSON | 10,000 needs with 39,674 outgoing links | 2,381,014 | 0.275 to 0.276 s | 75 |
| SysML v2 text | 4,000 requirements, 400 verifications, eight nested packages per group | 711,800 | 0.174 to 0.184 s | 59 |
| SysML v2 API JSON | 16,000 linked API elements | 29,871,559 | 1.273 to 1.330 s | 335 |
| JSON | 50,000 records with nested arrays, booleans and reals | 13,092,950 | 0.325 to 0.326 s | 80 |
| XML | 50,000 mixed-content paragraphs | 8,047,397 | 0.249 to 0.253 s | 55 |
| YAML | 5,000 block-style records with literal text | 1,704,318 | 0.290 to 0.292 s | 53 |
| TOML | 5,000 array-of-table entries | 1,321,900 | 0.287 to 0.298 s | 109 |
| JSON Lines | 100,000 nested records | 27,600,489 | 1.325 to 1.359 s | 150 |
| CSV | 100,000 rows, 24 columns | 20,391,553 | 0.614 to 0.616 s | 114 |
| PostgreSQL dump | 100,000 inserts | 14,416,921 | 1.531 to 1.537 s | 103 |
| SQLite dump | 100,000 inserts | 14,416,921 | 1.612 to 1.655 s | 109 |
| CommonMark | 1,000 sections | 164,132 | 0.059 to 0.061 s | 24 |
| HTML fragment | 1,000 paragraphs | 160,242 | To CommonMark: 0.129 to 0.136 s | 36 |
| XHTML | 1,000 paragraphs | 160,394 | 0.049 s | 18 |
| Markdown with YAML / TOML front matter | 1,000 sections | 164,160 / 164,161 | 0.061 s / 0.061 to 0.064 s | 25 / 25 |

### Compare normalization with conversion

A successful normalization kept **zero evidence bytes** by default. That does not establish that a conversion will fit. Converting the 13.1 MB JSON input to TOML or YAML exceeded a parser storage allowance. An XML file can fit its reader and produce a JSON tree too deep for the target.

Some refusals concern content rather than size. An embedded object reference fits ReqIF but cannot be spelled in a Sphinx-Needs directive. The selected loss policy did not admit the bold text in the ReqIF and Sphinx-Needs examples for SysML API JSON. Neither a larger memory budget nor a different evidence level changes those constraints.

The named conversion can change the outcome. Both SQL dumps exceeded the 16 MiB default allowance for typed JSON. The same 100,000 PostgreSQL and SQLite inserts converted with `sql-to-json-rows` in 1.233 to 1.253 s (107 MiB peak RSS) and 1.178 to 1.253 s (108 MiB), respectively. With an explicit ID and text mapping and the other columns excluded, `jsonl-table-to-requirements` completed for 100,000 string-valued records (29,799,837 bytes) in 0.972 to 1.015 s at 311 MiB. This conversion retains a table; it is not the record-at-a-time JSON Lines writer.

### Account for the size of a requirements view

At the large workload’s shape, 250 SysML requirements plus their verification cases expanded from 44,738 bytes of text to **7,896,074 bytes of API elements**. Those bytes are the product, not a run record. The textual SysML model with 4,000 requirements produced 126,329,906 bytes of API JSON in 5.172 to 5.268 s at 1,332 MiB peak RSS.

Other views were smaller. ReqIF to the requirements view completed for 4,000 objects (10,913,889 to 3,680,781 bytes), and Sphinx-Needs to needs JSON completed for 10,000 needs (2,218,439 to 2,790,751 bytes).

- A generated ReqIF module with 10,001 objects (27,434,482 bytes) normalized in 1.677 to 1.716 s at 469 MiB and converted to the view in 0.850 to 0.873 s at 343 MiB. `measure` and `trace` refused the same file for format storage.
- At 20,000 objects (55,023,614 bytes), conversion to the view completed in 1.805 to 1.897 s at 668 MiB. Normalization was refused while reading back its output: at least 1,162,438,285 bytes needed, 1,073,741,824 allowed.

### Locate the earlier evaluator's first refusal

For CSV, JSON Lines, JSON and SysML API, the first refusal on the sampled shape came from the host's provider sink. Its in-memory allowance was an eighth of the memory budget (33,554,432 bytes at `bounded`, 134,217,728 at `large`). The sampled YAML and TOML inputs reached a reader limit first. These pairs describe the earlier evaluator, not current plain conversion limits.

| Source | Capacity | Last completed | First refused | Refused for |
| --- | --- | ---: | ---: | --- |
| CSV, 24 columns | bounded | 157,860 rows (32,257,373 bytes) | 157,861 rows (32,257,550 bytes) | provider sink acceptance |
| CSV, 24 columns | large | 617,920 rows (126,826,558 bytes) | 617,921 rows (126,826,737 bytes) | provider sink acceptance |
| JSON | bounded | 122,419 records (32,222,476 bytes) | 122,420 records (32,223,639 bytes) | provider sink acceptance |
| JSON | large | 480,047 records (126,689,825 bytes) | 480,048 records (126,690,061 bytes) | provider sink acceptance |
| JSON Lines | bounded | 116,235 records (32,100,514 bytes) | 116,236 records (32,100,760 bytes) | provider sink acceptance |
| JSON Lines | large | 455,799 records (126,209,922 bytes) | 455,800 records (126,210,169 bytes) | provider sink acceptance |
| YAML | bounded | 46,493 records (15,983,548 bytes) | 46,494 records (15,983,863 bytes) | memory_bytes (format storage) |
| YAML | large | 162,320 records (56,070,817 bytes) | 162,321 records (56,071,130 bytes) | memory_bytes (format storage checking the output) |
| TOML | bounded | 11,173 records (2,970,918 bytes) | 11,174 records (2,971,156 bytes) | memory_bytes (TOML tree storage) |
| TOML | large | 44,643 records (11,912,601 bytes) | 44,644 records (11,912,840 bytes) | memory_bytes (TOML tree storage) |
| SysML API, four elements per requirement | bounded | 4,297 requirements (32,089,035 bytes) | 4,298 requirements (32,096,473 bytes) | provider sink acceptance |
| SysML API, four elements per requirement | large | 16,896 requirements (126,198,397 bytes) | 16,897 requirements (126,205,838 bytes) | provider sink acceptance |

With the earlier evaluator, default `normalize` refused a million CSV rows (205,934,228 bytes, 211 MiB peak RSS) and a million JSON Lines records (278,036,247 bytes, 280 MiB) while retaining the input snapshot. The 1,199,719,451-byte CSV and 1,193,456,221-byte JSON Lines files were refused earlier, at host capture. Neither refusal measured a completed streaming conversion.

Width matters even with three rows. The CSV reader accepted 4,096 columns and refused 4,097. A generated 314,056-byte ReqIF file with three objects and 432 attribute definitions, each object valuing all of them, normalized in 0.061 s. The cited tool export itself was not converted. To vary these dimensions separately from the population, pass `--width` and `--count` to the input generator.

## Nesting can bind before file size

These are adjacent depths: the first succeeded twice and the next stopped twice on the same single-chain fixture. A number describes the whole command, not an isolated parser. Extra wrappers in an intermediate view count too.

| Input chain | Command or destination | Last successful depth / first stopped | Diagnostic on the second depth |
| --- | --- | ---: | --- |
| JSON arrays | Normalize, YAML, JSON Lines | 64 / 65 | JSON depth |
| JSON arrays under one object key | TOML | 63 / 64 | JSON depth |
| JSON Lines arrays | Normalize; to JSON | 64 / 65; 63 / 64 | JSON depth, including the output array for JSON |
| YAML flow arrays | Normalize or JSON | 64 / 65 | YAML depth |
| TOML arrays under a key | Normalize or JSON | 63 / 64 | TOML ownership depth |
| XML or XHTML elements | Normalize or exchange XML and XHTML | 64 / 65 | XML element depth |
| XML elements / corresponding JSON tree | XML to JSON or JSON to XML | 31 / 32 | JSON depth |
| Markdown block quotes, with or without front matter | Normalize | 63 / 64 | CommonMark nesting |
| Markdown or HTML block quotes | HTML or CommonMark | 61 / 62 | HTML native tree depth |
| ReqIF hierarchy levels | Normalize or JSON | 28 / 29 | XML element depth |
| RST nested list items | Normalize or JSON | 9 / 10 | JSON depth in the view |
| Nested need directives | Normalize or JSON; to needs JSON | 30 / 31; 64 / 65 | JSON depth; reStructuredText nesting depth |
| needs JSON, arrays inside an object-valued field | Normalize | 58 / 59 | JSON depth |
| Textual SysML packages | Normalize or JSON; to API elements | 30 / 31; 29 / 30 | JSON depth; SysML JSON ownership depth |
| SysML API arrays in an opaque member | Normalize or JSON | 62 / 63 | JSON depth |

CSV cells and the SQL test rows contain scalar fields, not nested collections. A row's field count and its largest cell matter instead.

## Choose capacity and evidence separately

Compare the demand in the diagnostic with the [allowance for the selected capacity](#choose-a-capacity). The host may report only `provider sink acceptance`; some dump limits give the allowance without a total demand. Use `--evidence none` if you need the product without a summary or complete unit table.

The evidence setting determines what you keep. For 128 mixed JSON records (28,126 input bytes) converted to TOML at `bounded`:

| Command | Product bytes | No evidence: seconds / extra bytes | Summary: seconds / extra bytes | Complete: seconds / extra bytes |
| --- | ---: | --- | --- | --- |
| `convert` | 31,073 | 0.045 to 0.049 / 0 | 0.076 to 0.077 / 1,176 | 2.389 to 2.418 / 814,651 |
| `measure` | 10,903 | 2.355 to 2.362 / 0 | 2.395 to 2.418 / 1,176 | 2.455 to 2.531 / 819,717 |
| `trace` | 37,186 on stdout | 2.256 to 2.375 / 0 | 2.351 to 2.482 / 1,174 | 2.586 to 2.633 / 821,681 |
| `roundtrip` | 60,235 | 0.060 to 0.068 / 0 | 0.104 to 0.109 / 1,102 | 4.835 to 4.897 / 1,631,379 |

For this input the complete conversion archive was **29.0 times the input size**. The two-record version (1,326 input bytes) produced a 1,164-byte conversion summary versus 1,176 bytes for 128 records: the summary stores counts rather than a row per unit, though its size still varies slightly with metadata. Use `convert` when the TOML is what you need; `measure` and `trace` still perform the accounting for their own products even with no companion.

### Compare companion sizes across formats

Each conversion ran twice with each evidence level at each capacity. The table gives bytes on disk; `none` kept zero extra bytes throughout. The summary size was the same at both capacities. ZIP sizes can change between builds because the record identifies the executable and its configuration.

| Small input and destination | Input | Result | Summary | Complete, bounded | Complete, large |
| --- | ---: | ---: | ---: | ---: | ---: |
| ReqIF to JSON | 20,287 | 8,074 | 1,097 | 28,841 | 28,824 |
| RST to JSON | 1,697 | 2,201 | 1,088 | 15,498 | 15,472 |
| Sphinx-Needs to needs JSON | 2,190 | 2,867 | 1,091 | 17,114 | 17,113 |
| needs JSON to Sphinx-Needs | 2,501 | 2,025 | 1,091 | 16,327 | 16,311 |
| SysML text to JSON | 2,113 | 2,628 | 1,092 | 16,686 | 16,659 |
| SysML API elements to text | 60,403 | 1,881 | 1,094 | 15,970 | 15,962 |
| JSON to TOML | 2,423 | 2,610 | 1,168 | 75,781 | 75,789 |
| XML to JSON | 2,047 | 4,625 | 1,166 | 91,321 | 91,300 |
| YAML to JSON | 2,864 | 2,404 | 1,168 | 74,527 | 74,511 |
| TOML to JSON | 2,422 | 2,404 | 1,168 | 72,315 | 72,296 |
| JSON Lines to JSON | 2,486 | 2,488 | 1,168 | 72,460 | 72,456 |
| CSV to JSON Lines | 1,650 | 2,032 | 1,164 | 52,669 | 52,657 |
| PostgreSQL to SQLite | 1,864 | 1,964 | 917 | 11,464 | 11,432 |
| SQLite to PostgreSQL | 1,864 | 1,756 | 917 | 11,450 | 11,430 |
| CommonMark to HTML | 1,881 | 2,609 | 1,168 | 65,250 | 65,224 |
| HTML to CommonMark | 1,961 | 2,672 | 1,166 | 70,907 | 70,881 |
| XHTML to XML | 2,047 | 2,047 | 1,166 | 58,412 | 58,397 |
| YAML front matter to itself | 1,909 | 2,874 | 1,166 | 74,210 | 74,200 |
| TOML front matter to itself | 1,910 | 2,873 | 1,166 | 74,181 | 74,169 |

## Repeat a workload measurement

Use an existing scratch directory for `--work` and a new file for `--log`. Linux supplies command-process peak RSS. The JSON Lines log records every sample and the executable digest. A timeout is not a completion time.

`--check-plain` checks the selected large workloads for refusals, tree RSS and throughput. On large default row workloads it also generates the same shape at a million rows, and above 1 GiB for CSV and JSON Lines. Allow scratch disk space for those files. To generate an input without running ReGen, use `python3 examples/transformations/scale_inputs.py reqif large --seed 1`.

To compare times and summary sizes, add `--settings all` and select the evidence operations. For example:

```sh
python3 examples/transformations/scale.py --binary /absolute/path/to/regen \
  --work /tmp --log /tmp/scale.jsonl --formats json --targets toml \
  --sizes small --ops convert --settings all
```

## What the workload sizes mean

The workload classes specify reproducible counts per file, not industry percentiles. This page gives no results for the extreme class. The generators vary references, Unicode, numeric values and long text.

For ReqIF, the generator assigns values to five attribute definitions on every object and includes XHTML lists, tables and object references. Only `--attachments` generates binary attachments, with one reference every eighth object. Add `--pack` to bundle the files. YAML uses block style and a literal block scalar for text. The API JSON generator writes a definition, documentation and two referenced elements per requirement. SQL tests use plain integer and text columns, not every SQL type.

| Source | Small | Typical | Large | Extreme | Unit |
| --- | ---: | ---: | ---: | ---: | --- |
| ReqIF | 8 | 250 | 4,000 | 50,000 | Objects, up to 4,000 per specification |
| RST, Sphinx-Needs, needs JSON | 8 | 1,500 | 10,000 | 50,000 | Sections or needs |
| SysML text / API JSON | 8 | 250 | 4,000 | 100,000 | Requirements; four elements per API requirement |
| JSON, XML | 8 | 2,000 | 50,000 | 500,000 | Records or paragraphs |
| YAML, TOML | 8 | 500 | 5,000 | 50,000 | Records |
| JSON Lines, CSV, both SQL dumps | 8 | 2,205 | 100,000 | 1,000,000 | Rows; CSV has 5, 8, 24 or 56 columns |
| Markdown, front matter, HTML, XHTML | 8 | 100 | 1,000 | 10,000 | Sections or paragraphs |

### Sources for the workload dimensions

- The [project sizing guidance](https://jazz.net/wiki/bin/view/Deployment/RationalRequirementsComposerProjectSizing) for Rational Requirements Composer and Rational DOORS Next Generation 4.x (2014) recommends at most 4,000 artifacts per module and per folder and 50,000 per project, and considers an average of four links per requirement good. These are recommendations for that tool, not limits of ReqIF. A [published test module](https://github.com/strictdoc-project/reqif/tree/b36694051d6b0502682bcd8f83567d4e1f387d1b/tests/integration/performance) has 10,001 objects, five attribute definitions, no relations and one hierarchy level in 19,501,637 bytes. A [tool export](https://github.com/strictdoc-project/reqif/tree/b36694051d6b0502682bcd8f83567d4e1f387d1b/tests/integration/reqif_software/Doors/02_example_from_a_user) has only three objects but 432 attribute definitions and 16 XHTML values. Seven definitions and depths 2, 4, 8 and 16 are benchmark choices, not reported project averages.
- The [Sphinx-Needs performance series](https://sphinx-needs.readthedocs.io/en/latest/performance/script.html) includes 1,500 needs on 30 pages and 10,000 on 100 pages. The synthetic inputs reach four forward links per need. Combining pages in one file tests an exchange or consolidated specification, not a Sphinx site build.
- The [Apollo 11 model](https://github.com/airbus/apollo-11-sysml-v2/tree/6e9c93f) contains 347,529 bytes in 28 SysML files and reaches eight open braces outside comments and quoted names or strings. [OpenSysML's synthetic models](https://github.com/Open-MBEE/OpenSysML/blob/develop/docs/internals/performance.md) range from 250 to 12,000 declared elements in its benchmark and reach 2,354,827 in a fully expanded constellation. A requirement record is not a whole spacecraft; the extreme class is an estimate, not a reproduction of that model.
- A [Kubernetes API schema](https://github.com/kubernetes/kubernetes/blob/v1.32.0/api/openapi-spec/swagger.json) is 3,353,992 bytes and seven object/array levels deep. [XMark in XML and JSON](https://blog.saxonica.com/mike/2022/05/xml-vs-json.html) gives 11,875,066 and 10,464,266 bytes respectively for one mixed-content benchmark. [ConfigMap](https://kubernetes.io/docs/concepts/configuration/configmap/) limits the **data** in one configuration object to 1 MiB, not the size of every YAML or TOML document. Record counts and nested-array depths 2 to 16 are estimates for these data and configuration profiles.
- [NASA's cFE functional requirements](https://github.com/nasa/cFE/blob/main/docs/cFE_FunctionalRequirements.csv) have 596 data rows and four columns in 136,164 bytes, including continuation rows. The [hydraulic test rig data](https://archive.ics.uci.edu/dataset/447/condition+monitoring+of+hydraulic+systems) have 2,205 cycles with 60 to 6,000 samples per sensor per cycle. The chosen CSV widths are much narrower than a wide sensor matrix. [Loghub](https://github.com/logpai/loghub) lists 74,380 events in 9.95 MiB for ZooKeeper and 1,555,005 in 183.37 MiB for Android v1. The row counts transfer to the JSON Lines and SQL tests; the original logs are not claimed to be in either format.
- The [2024 Web Almanac](https://almanac.httparchive.org/en/2024/markup) reports 594 HTML elements at the mobile median and 1,716 at the 90th percentile. Several elements per paragraph make 100 and 1,000 paragraphs useful design points. They are estimates for technical documents, not measured Markdown or XHTML percentiles.
