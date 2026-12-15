# Conformance cases

Run the CLI against synthetic inputs and compare its output with independently written expectations. Each run uses a fresh directory. In a chain, the next command reads the preceding command's installed output, so the runner can detect changes to earlier results as well as errors in the final one.

The runner and fixtures use Apache-2.0 (see [LICENSE](../../LICENSE)). The upstream conformance suites are separate.

## Run the library

Use Python 3.9+ (standard library only) and an already built `regen` binary.
See the [build instructions](../../docs/reference.md#builds) for feature choices.
The runner uses only the binary you supply. It never calls Cargo, downloads
data, starts a server or updates an expectation.

Run the default `core` group from the repository root:

```sh
REGEN="$(pwd)/target/debug/regen"  # or the absolute path to your installed binary
scratch="$(mktemp -d)"
python3 examples/transformations/run.py --binary "$REGEN" --work-dir "$scratch"
```

### Choose groups for your binary

The library has **108 cases**: 35 `core`, 24 `formats`, one `csv`, two `xml`, two `html-convert`, four `measure`, six
`candidate`, one `candidate-mcp`, three `site`, six `graph`, two `sysml-json` (element array to view and back) and 22 `requirements-projects`
(for a binary with `reqif,rst,sysml`: the conversion chains under
[`inputs/requirements/projects/`](inputs/requirements/projects/)). The default `core` group includes both the collect → order → index →
resolve and multi-key order → index → resolve chains.

Repeat `--group` to combine groups. `--group site` alone runs its three cases.
Each group includes its own intermediates and runs in manifest order. Selecting
an unavailable feature fails with the CLI diagnostic; the runner never skips a
case based on feature detection.

The synthetic requirements files supply fixed inputs and measurements for the conversion checks. Follow the [satellite round trip](../../docs/requirements.md) to compare a ReqIF export with the reconstructed document.

With `--features html-convert`, add `--group html-convert`. The group renders [a short article](inputs/article.md), checks its [HTML bytes](expected/article.html), and reconstructs the article through HTML under the CommonMark value relation.

With `--features csv`, add `--group csv` to convert the [CSV table](inputs/test-records.csv) to [JSON Lines](expected/test-records.jsonl) and back. Both groups replay the measurements and element trace shown in the [format guide](../../docs/formats.md).

With `--features xml`, add `--group xml` to convert the [namespaced note](inputs/note.xml) to [its ordered JSON tree](expected/note-tree.json) and back to [its XML normal form](expected/note.xml). The JSON string at `/children/1/children/1/comment` carries `source note`. The document type and `xmlns:n` binding return in XML; the comment and `layout` instruction do not.

### Run rendering, conversion and measurement cases

For a binary built with the optional `site` feature, add the maintained rendering examples:

```sh
python3 examples/transformations/run.py --binary "$REGEN" \
  --work-dir "$scratch" --group core --group site
```

For a binary with `yaml,toml,jsonl`, add the 24 normalization/conversion and rejection cases:

```sh
python3 examples/transformations/run.py --binary "$REGEN" \
  --work-dir "$scratch" --group core --group formats
```

For the same binary, add the four transformation-metrics cases (`regen measure`,
contract `regen.transformation-metrics/1`):

```sh
python3 examples/transformations/run.py --binary "$REGEN" \
  --work-dir "$scratch" --group measure
```

The six `candidate` cases measure a candidate adapter for a format ReGen cannot
read. [`candidate/ini_to_json.py`](candidate/ini_to_json.py) is that candidate: a
script outside the product that converts INI to JSON and writes its own element
list (`regen.element-list/1`) and rule trace (`regen.rule-trace/1`). Its outputs
are kept under [`inputs/ini/`](inputs/ini/) beside the authored model, rule table
and reference, and the first two cases run the script again and compare. The
default binary is enough; `candidate-mcp` repeats one measurement through
`regen mcp` and needs a binary built with `--features mcp`:

```sh
python3 examples/transformations/run.py --binary "$REGEN" \
  --work-dir "$scratch" --group candidate --group candidate-mcp
```

### Inspect the run and diagnose a failure

`--work-dir` selects an existing scratch **parent**, not an installation directory.
Every run allocates a fresh `regen-transformations-*` child and copies only the
source/configuration files it needs. Omitting it uses the system temporary
directory. Scratch cannot be inside `examples/`. ReGen installs only under that
fresh child's `out/`; stdout/stderr are saved under `logs/`. The runner prints the
exact ordinary CLI command and its working directory. All scratch is retained on
both success and failure; remove the printed directory yourself when finished.
Nothing replaces your chosen parent or an earlier run.

After each success or expected rejection, the runner checks every copied input,
configuration, example and earlier installed output against its retained bytes.
Later steps may read those files but must not change or remove them. This check
is independent of the CLI reports.

Each invocation has a 30-second deadline and no retries. The first failure stops
the chain, reports the case, command/log paths or the first differing byte offset,
and exits nonzero. Expected rejection cases require the exact exit status and
diagnostic code and must not create their output directory. A pass prints the
case count; it is an observation of these cases, not an exhaustive conformance
or qualification result.

### A direct CLI smoke, without the runner

This exercises the same authored pointer expectation with an ordinary command;
all generated files stay in a caller-selected scratch root:

```sh
REGEN="$(pwd)/target/debug/regen"
scratch="$(mktemp -d)"
cp examples/transformations/inputs/pointers.json "$scratch/input.json"
"$REGEN" select --root "$scratch" --input input.json \
  --pointer '/a~1b/~0tag/01' --output selected
cmp examples/transformations/expected/pointer-array.json \
  "$scratch/selected/result.json"
```

To replay any chained step, use the working directory and command printed by the
runner. Its short paths (`inputs/`, `configs/`, `examples/`, `out/`) are ordinary
root-relative CLI paths, not a new configuration language. Existing successful
outputs can be reinstalled through the normal CLI, but the runner itself always
uses a new scratch child. Installation/recovery diagnostics remain authoritative;
the runner does not clean a recovery journal or retry a failed installation.

### Measurement files

`measurement-files.tar.xz` holds one `regen-evidence.zip` for each of the 22 measurements. To place the ZIPs beside their `regen-metrics.json` files, run `tar -xJf examples/transformations/measurement-files.tar.xz -C examples/transformations` in a disposable copy of the repository. Use `regen evidence list FILE` to find a member and `regen evidence read FILE PATH` to read it. To verify the packet without unpacking it into your checkout, run `python3 -B examples/transformations/measurements.py --verify --binary "$REGEN"` with a 2.1 reader built with `evidence-zip`.

The 22 records were measured on 2026-12-15 on Linux x86_64 with a build of commit 1b5c706 (Rust 1.100.1). In each companion's `manifest.json`, `producer.version` and `producer.sha256` match `reported_version` and `executable_sha256` in the [build record](measurement-build.json). These measurements supersede the 2.0.0 records, whose files were not kept as a complete set.

At the freeze, measure again with the release executable. From the repository root run `python3 -B examples/transformations/measurements.py --binary "$REGEN" --commit "$BUILD_COMMIT" --rust-version "$BUILD_RUST_VERSION"`, using its source commit and compiler version from the release build. The command replaces all 22 records, the packet, the showcase files, the build record and its guide and case references. No prose or expected output needs a manual edit. Regenerate the normal guide indexes after the source pages change.

## Cases and intended results

[`cases.json`](cases.json) lists the invocations in execution order. The runner
passes `args` unchanged to the selected binary and appends `--output out/<id> --json`.
Paths in `checks` are relative to that case's output.

| Check | What must match |
| --- | --- |
| `bytes` | Every byte of the expected file. |
| `json` | Member order, duplicate members, number lexemes and decoded Unicode. Only formatting and escape spelling may differ. |
| `contains` | Every UTF-8 fragment in the specified JSON array. |
| `same_as` | The source explicitly copied into scratch. |
| `metrics` | Each listed member (`value`, `of`, `state`, `grade`, `relation`, `scope`, `checked_by`) of each metric ID in the JSON array of expectations. |

The expected counts come from the input bytes, not a run. The runner uses
Python's standard JSON reader without converting number tokens to floating point.

### JSON operations and named sources

| Cases | Real operation / observable behavior |
| --- | --- |
| `baseline-number` | `select` reuses [the maintained baseline input](../baseline/input.json); `[9007199254740993]`, not a rounded floating-point value. |
| `pointer-array` | `select /a~1b/~0tag/01` decodes slash/tilde escapes once; `01` is an object key, not an array index. The selected array is wrapped in Select's ordered result array. |
| `pointer-empty-key`, `pointer-root` | `/` selects an empty member name; the empty pointer selects the whole root. These are distinct. |
| `unicode-text`, `empty-text` | `extract-text` yields exact decoded UTF-8 including CRLF, or a zero-byte file for an empty string. No added newline. |
| `project`, `rename` | `project` distinguishes false, null, empty string/list/object and omission of an absent member; `rename` consumes that actual result and renames fields without changing their values. |
| `collect` | Primary input first, then extra IDs in lexical order (`alpha`, `echo`, `zeta`), despite a deliberately different flag order. `echo` and `zeta` bind the same physical bytes as distinct occurrences; neither is deduplicated. |
| `order` | Consumes actual collection output. Null ranks first, missing ranks last, `-0` before positive values, `2` and `2.0` numerically tied in stable occurrence order, and a value beyond the IEEE-754 exact-integer boundary remains exact. |
| `index` | Consumes actual ordered output. Explicit `ordered_group` keeps every duplicate and its occurrence order. Group keys appear in first-encounter order, including singleton groups. |
| `resolve` | Consumes the actual index as the primary `input` resource and an explicitly bound `catalog`; references return three repeated records, false, null and a Unicode label. No filesystem lookup is inferred from data. |
| `reject-pointer-escape`, `reject-leading-zero-index` | Invalid `~2` and array index `01` reject with `pointer_escape` / `pointer_index`, exit 2, and no installed output. |

### Format conversion and measurement

| Cases | Real operation / observable behavior |
| --- | --- |
| `normalize-json`, `normalize-jsonl` (`formats` group) | Normalize syntax while preserving exact JSON number spellings, Unicode and repeated JSONL records. |
| `yaml-to-json` (`formats` group) | Expand an anchor into two distinct occurrences, preserving the large integer, false, null and Unicode. |
| `json-to-toml`, `toml-to-json` (`formats` group) | Convert the explicit representable subset to TOML, then feed that actual output back to JSON. Check scalar values and final JSON values/order/number lexemes without pinning incidental whitespace. |
| `measure-json-to-toml`, `measure-normalize-json` (`measure` group) | Measure the conversion while running it. Three values, three names and one container carried; each the same value, class, place and spelling; 51 of 59 source bytes reappear verbatim; restored to the byte through the declared inverse; 9 of 16 rules exercised. Normalizing changes bytes, not values (`roundtrip.grade` is `values`) and is stable when repeated. Metrics are development signals, not qualification. |
| `measure-candidate-toml` (`measure` group) | Pair mode: measure a supplied output instead of running the adapter. The host finds the same elements at the same addresses; nothing is a producer's claim, and no exclusion is counted without a record of it (6 of 16 rules). |
| `measure-reject-toml-null` (`measure` group) | A refused input exits 3 with `json_toml_null`, installs nothing, and the `--json` failure document carries the refusal's metrics record. |

### Candidate adapter and reference checks

| Cases | Real operation / observable behavior |
| --- | --- |
| `candidate-ini-script`, `candidate-ini-script-limits` (`candidate` group) | Run the candidate script on the two INI inputs and compare its output, element list and rule trace with the kept files, byte for byte. |
| `candidate-ini-pair` (`candidate` group) | Measure `service.ini` against the script's JSON from the supplied element list. Counted by hand from the 104 bytes: 16 elements, 14 carried (the empty `note` and its key are left out), 4 of 5 values, 6 of 7 names, 3 of 3 containers; 10 of 10 the same value, 2 of 10 the same spelling. Every number that rests on the list is `checked_by: declared`; `accounting.reconciled` stays `unknown`. |
| `candidate-ini-rules` (`candidate` group) | Add the candidate's rule table, its rule trace and the INI model: 11 rules, 10 of 10 source kinds addressed, 6 of 8 JSON kinds reachable, three kind collapses, 10 of 11 rules exercised by the trace (the float rule is not), stated as the producer's. |
| `candidate-ini-reference` (`candidate` group) | Add an authored reference that keeps `"note": ""`: 14 of 16 reference elements agree, an independent signal for what the candidate's own table calls an exclusion. Without a rule trace rule exercise is `unsupported`. |
| `candidate-ini-set` (`candidate` group) | Both INI inputs as a frozen set: 2 of 2 accepted, 11 of 11 rules exercised across the set; the population digest includes each supplied list. |
| `candidate-ini-mcp` (`candidate-mcp` group) | The `candidate-ini-rules` measurement through `regen mcp` (`regen_measure`): the record is the one the command installs, byte for byte. |

### Documents, sites and graphs

| Cases | Real operation / observable behavior |
| --- | --- |
| `document-context`, `document` (`site` group) | Project the maintained [document data](../document/data.json), then render it with its [existing template](../document/page.html). Check the real heading, greeting, escaped text and final section. No copied document template or invented document schema. |
| `site` (`site` group) | Render the maintained [bilingual site](../site/site.json). Check all four localized pages, cross-language relative links, relative CSS links and exact copied stylesheet bytes. |
| `graph*` (`graph` group) | Consume the public graph producer below; inspect its actual installed report with `project`/`select`. Check repeated occurrences, unavailable prerequisite closure, unknown/failed findings, a zero-hop boundary and a directed unreachable path. |

Rendering checks compare meaningful fragments instead of freezing CSS whitespace,
report hashes, executable identity or unrelated template layout. Link fragments
include Tera's native `&#x2F;` escaping of `/`; the resulting HTML links still
use ordinary slashes. The runner compares the site stylesheet byte for byte with
its maintained source.

### Ordering, spelling and rejection boundaries

| Cases | Real operation / observable behavior |
| --- | --- |
| `pointer-decomposed`, `pointer-precomposed`, `pointer-emoji` | Unicode member names remain scalar-exact: decomposed/precomposed keys differ, `~01` decodes once to literal `~1`, `~1` selects `/`, and an emoji key followed by an empty key retains `-0`. |
| `order-descending` | Missing first and null last are independent of descending scalar order. Strings, exact numbers and booleans are not coerced; `1e±4000`, a large integer, signed zero, stable numeric ties and repeated missing/null occurrences remain intact. |
| `order-multikey`, `index-multikey`, `resolve-multikey` | Sort by group then descending exact rank; `2.0`/`2` ties retain all three occurrences, including two byte-identical records. Actual outputs feed the index and named-catalog resolution, not hand-substituted expected inputs. |
| `collect-nested`, `select-nested` | Explicit no-flatten collection preserves empty arrays, null, nested arrays and repeated physical inputs. Primary first, then lexical source IDs; the next real `select` consumes the nested result. |
| `rename-swap` | Simultaneous nested `a`↔`b` rename avoids a transient collision while preserving unselected outer fields, null, signed zero, large integer and repeated numerical values. |
| Additional `reject-*` core cases | An absent convenience-pointer selection rejects as invalid (`pointer_missing`, exit 2); it is not a missing resource. Configured projection/index required paths and undeclared resolve resources use `dependency_incomplete`, exit 4, per the existing operation API. Duplicate projection/rename/index destinations, non-array input and compound sort keys reject as invalid. An unstable-sort config rejects; an unbound comparison digest rejects as unsupported. Exact diagnostic, exit and no installed output are required. |
| `signed-floats-to-toml`, `signed-floats-to-json`, `yaml-radix-to-json` | Actual chained conversion preserves float signed zero, an exact large integer and decimal precision beyond binary64. YAML radix integers convert exactly; plain `yes` remains a string, as does quoted `null`. |
| Additional `reject-*` format cases | Checked conversion refuses JSON null, signed64 integer overflow, float overflow, array root, TOML datetime and both YAML/TOML nonfinite numbers. Normalization rejects duplicate YAML keys and blank/multiline/BOM JSONL records without repair or installed output. |

The pointer fixture also preserves `-0`, `1.00e+2`, `1e4000`, false/null/empty
values, emoji and **both** decomposed `e` + U+0301 and precomposed U+00E9.
Compare these without Unicode normalization or a binary floating-point round trip.

Exact-byte expectations for core JSON operations use compact JSON with **no
final LF**. The two structured JSON checks allow formatting differences.
Format normalization and conversion add the declared final LF.
`expected/text.txt` ends in CRLF; `expected/empty.txt` is zero bytes.

### Optional graph producer and smoke

For the graph cases, run the public
[`graph_consumer`](../../crates/regen-render/examples/graph_consumer.rs) example
separately. It performs a small byte operation and records the observed graph.
Use that graph rather than constructing evidence for the JSON chain. The producer
requires a new output directory; this example also routes Cargo output to scratch:

```sh
REGEN="$(pwd)/target/debug/regen"  # must already have the graph feature
scratch="$(mktemp -d)"
CARGO_TARGET_DIR="$scratch/cargo" cargo +1.100.1 run --locked --offline \
  -p regen-render --no-default-features --features graph \
  --example graph_consumer -- "$scratch/graph-producer"
python3 examples/transformations/run.py --binary "$REGEN" \
  --work-dir "$scratch" --group graph \
  --graph-input "$scratch/graph-producer/input-0.json"
```

`input-0.json` is the producer's **source** graph (`graph-source` in its
`source-inventory.json`), not rendered graph HTML or a ReGen output used as an
oracle. The runner copies it to `graph-source.json` before invoking the selected
real `regen graph` command. Checked-in graph expectations were authored from the
producer's declared A/B/C/seed relationships, not from rendered output.

The graph group runs six cases. Selecting `C` displays `A`, `B`, `C`, hides one
node, but still reports required occurrences `A`, `B`, `C`, `seed` and unavailable
`seed`. It preserves the producer's coverage `unknown` and roundtrip `failed`
findings, never upgrading them to success. A zero-hop A→C request reports
`hop_bound`; C→A reports `unreachable`. The source graph is copied byte-for-byte.
The producer is illustrative observation, not independently qualified evidence,
and this library does not claim an automatic graph exporter for the JSON chain.

## Extend by adding one case

1. Add a small synthetic input to `inputs/`, or refer to a maintained public
   example already copied by the runner. Keep licenses/provenance explicit here
   when adding externally authored material; do not copy private data.
2. If needed, add an ordinary existing CLI configuration to `configs/`.
   [`order.json`](configs/order.json) pins the current public
   [`profiles.json`](../../crates/regen-core/contracts/profiles.json) digest.
   If that catalog intentionally changes, review the comparison contract and
   update the pin; do not weaken or substitute it at runtime.
3. Independently work out the intended result and write it under `expected/`.
   Preserve deliberate number tokens, Unicode and line endings. Never redirect
   a ReGen run into an expected file and never add an “accept actual” mode.
4. Append a case in the appropriate group after its prerequisite cases. Use the
   next command's `--input out/<earlier-id>/result.json` for a real chain.
   Every success case has at least one output check. A rejection instead declares
   its exact `exit` and `diagnostic`; the runner also requires no installed output.
5. Run the selected group against a real binary, inspect the saved outputs/logs,
   and separately decide whether the behavior is correct.

## Focused integration checks and limits

Run the core command above, then formats, site and graph with their corresponding
compiled features. Inspect retained command reports and output bytes; an omitted
feature is a build selection error, not a failed format oracle. A source-only
syntax check that does not create a Python cache is:

```sh
python3 -c 'import ast, pathlib; ast.parse(pathlib.Path("examples/transformations/run.py").read_text())'
```

These cases supplement the Rust tests and upstream conformance fixtures.
They sample sort policies, types, collisions, duplicates and missing resources.
They do not cover hostile resource-limit cases, recovery fault injection or
report identity stability. The rendering and site cases use the existing
producers without starting a browser, so they cannot assess layout or
accessibility. Format semantics and graph evidence require separate qualification.
