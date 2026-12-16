<!-- SPDX-License-Identifier: Apache-2.0 -->
# Evidence and authority

> **Agent track.** Exact contracts for coding agents and integrators. To get ReGen running, read [Getting started: installing ReGen](../start.md).

Before reporting that a conversion preserved a value, identify the input population, the relation checked and the result for that run. A byte-perfect reconstruction can still hide an incorrect forward mapping.

Check the receiving application's interpretation ([RG-AoU-1](../assumptions.md#ID-RG-AoU-1)) separately from whether you trust the content for publication ([RG-AoU-2](../assumptions.md#ID-RG-AoU-2)). The [run record contract](run-record.md) describes the optional 2.1 summary and complete ZIP.

## Four questions for any report

| Question | Read | Never infer it from |
| --- | --- | --- |
| What happened? | Invocation, exact source/resource/output closure, diagnostics, terminal transport disposition | A file existing at the destination |
| What was checked? | Selected parser, comparator, policy, original-unit denominator, property verdicts, host byte observations | The presence of a report |
| What remains unknown or lost? | Unknown origins, excluded units, normalization, source-carrying reconstruction, unrun dimensions (`unknown`, `unsupported`, `not_run`) | A missing failure |
| Who may act? | A separate native authority decision | An inventory, graph, assurance result or rendered HTML |

## What each record establishes

A record describes one run over the bytes it binds. A passing case does not cover the grammar. No row establishes qualification, acceptance, authority to publish or the truth of the content.

### Execution, conversion and reconstruction

| Record or check | Establishes | Does not establish |
| --- | --- | --- |
| Artifact identity | These exact bytes (whitespace included) were bound in this invocation | That a same-named file elsewhere has them |
| `--json` evaluation | What this run read, selected, excluded, produced and installed | `independent_semantics`, `round_trip` (both `not_run`), `input_isolation` (`not_enforced`) |
| `installation_initial`, `installation` | Install observation and final completion: `outcome`, `synchronized`, `cleanup_pending`, `recovery`, `error` | Durability beyond the host's limits; absence of earlier recovery state ([installation](installation.md)) |
| `format-inventory.json` (`regen.outputs/1`) | Outputs written, `inverse_mode`, `disclosure_state`, `source_carrying_codec` | Semantic correctness |
| `format-dispositions.json` | Per input unit (`source_bytes`, `syntax`, `lexical_trivia`, `typed_values`): `mapped`, `passthrough` or `excluded`, policy, reason; denominator retained | Authorization of an exclusion; correctness of mapped units |
| `format-provenance.json` (`regen.provenance/1`) | Edges from output units to source units, with operation | Field-level equivalence where the reason is normalization |
| `forward_format_validity`, `reconstruction_format_validity` | Bytes parse under the selected profile | Semantic or safety qualification |
| `regen-roundtrip.json` `relation` | Selected relation (`json-values`, `bytes`) holds or fails between compared input and reconstruction from the actual forward output | `forward_domain_validation`, `independent_implementation_equivalence` (`not_run`); see its `scope` |
| `regen-roundtrip.json` `preformat` | Input was first written by the format's writer; original identified by `input.sha256`; `typed_values.kept/total`; `original_relations` | Byte identity with the original |
| Byte equality | Byte passthrough | Typed, domain or branch preservation |
| Successful reconstruction | An inverse exists for this output | That the forward transform preserved meaning: a wrong but invertible transform reconstructs perfectly; carry-original support alone enables exact reconstruction |

### Measurements, traces and selection

| Record or check | Establishes | Does not establish |
| --- | --- | --- |
| Coverage counts (`covered/total`) | Unit accounting | Correctness, full preservation |
| `regen-metrics.json`, `regen-metrics-set.json` (`regen.transformation-metrics/2`, `regen.transformation-metrics-set/2`; shapes may change between releases) | Counts over named denominators for the bound bytes, each with its `basis`, `scope` and `checked_by`; `host` numbers were recomputed from the artifacts, `producer` numbers are the adapter's own records ([by family](metrics.md#what-a-metric-establishes)) | A property of an adapter or a format from a sample; independence, since the host reads with the formats' own parsers (`correlated_parser`); a composite score; qualification, Domain Acceptance or permission to publish |
| Supplied element list, rule trace (`regen.element-list/1`, `regen.rule-trace/1`; shapes may change between releases) | What the caller says an artifact holds, bound to it by digest, and which rule the candidate says each element followed; the host checked structure, number lexemes and spans and reports the byte runs no listed leaf covers | That the list is complete or its kinds and decoded strings right; every metric over it is `checked_by: declared`, `accounting.reconciled` stays `unknown`, and a rule trace is the candidate's own account (`producer`) |
| `regen-trace.json` (`regen.element-trace/2`; shapes may change between releases) | Which listed element was linked to which, under which rule, with exact totals; a projection of the dispositions, provenance and rule table it names by digest | Evidence beyond those records; single unlisted elements where `listing` is `sampled` or `grouped` |
| Rule table, format model (`regen rules`, `regen model`) | What the table and model declare, and the table metrics read from them | That the conversion follows the table: `held_by` names the tests, and whether they ran is a release receipt |
| `regen mcp` tool result | The record the matching command writes for the supplied bytes, or for the files under the server's root | State, authority, or anything the command's record does not |
| Coverage explorer (`explore.html`, showcase `explore`) | A presentation of the trace and metrics records | Anything computed by the page: it computes nothing |
| `select` result | One ordered result array, exact lexeme | An unwrapped scalar; anything about the rest of the document |
| `project` selection record | Selected and excluded occurrences with byte ranges, `explicit_exclusion`, `lexical_loss` | Whole-document preservation; redaction (source and support payloads still hold the rest); authorization of the loss |
| Source coordinates | Where a value came from in the bound source | That the record describes a real or safe system |

### Presentation, inspection and assurance

| Record or check | Establishes | Does not establish |
| --- | --- | --- |
| `regen-render.json` | Template lookups, insertions, branches and loops that ran | Truth of rendered statements; visual readiness |
| `regen-site.json`, page reports, offline packet | Native site resources, routes, payload digests, local link/resource closure | Deployment, access control; anything outside the native site |
| `regen-diagram.json` | See [diagram contract](diagrams.md) | That an architecture is deployed, a task complete, a control effective, a migration authorized |
| `regen graph` products | Supplied graph drawn; raw input copy; receipts | Verification of referenced external bytes; supplied failure/unknown findings never become passes |
| Showcase `check`, `render-coverage` | What the producer computed in that generation ([documentation producer](documentation.md)) | The browser runs no check; member names, containers and JSON syntax are outside render coverage |
| `LINKS.json` | Every local reference occurrence and its outcome | Browser behavior, search, script controls, external targets |
| `regen inspect` | Served bytes equal the selected inventory | Semantic validity under the owning format |
| Assurance dimension | That precommitted dimension's verdict ([assurance](assurance.md)) | Any dimension not selected or not run |
| Authored test or command | An executable interface exists | That it ran or passed ([qualification](qualification.md)) |

### Metrics are development signals

Report each number with its denominator, `basis`, `scope` and `checked_by`. When comparing adapters, keep these distinctions:

- A number observed on inputs is about those inputs. "Restored on these inputs" is a supported sentence; "lossless", "bijective" and "complete for the format" are not.
- No composite score exists. Quality, effectivity and efficiency are separate questions, and a metric that rises while another falls is a trade to report.
- `unknown`, `unsupported` and `not_run` are never a pass, and a share over an empty denominator is `not_applicable`.
- A passing or complete metric is not qualification, Domain Acceptance or permission to publish. Those remain the separate records below.

## Separate records

An execution observation, a Claim, Domain Acceptance and external publication or release authority are four records. Rendering or inventorying one grants none of the others.

| Action | Authority | ReGen's part |
| --- | --- | --- |
| Accept a result for a domain | Domain Acceptance by the responsible owner | Supplies observations |
| Publish or deploy | Site or release owner | Generates files; deploys nothing |
| Share a report or packet | Content owner | A reference in HTML neither authenticates its target nor grants permission to share it |
| Execute what a diagram, graph or guide shows | Execution owner | Read-only presentation; a selected node is not a request |

## Choosing the comparison

| Question | Needed |
| --- | --- |
| Did original bytes return? | Byte comparison; whitespace changes fail it even when values agree |
| Did selected normalized values agree? | Explicit equivalence profile and comparator; state what normalization ignores |
| Was reconstruction possible because source was carried? | Declared primary/support payloads and source-carrying disclosure; unknown disclosure stays unknown |
| Did the forward transform preserve meaning? | Independent semantic/contextual checks and a forward-domain oracle |
| May this be accepted or released? | A separate decision |

For JSON through TOML, `regen roundtrip` checks the selected byte or value relation. `regen measure --inverse` reports `roundtrip.source_restored` and `roundtrip.grade` beside the fidelity shares ([transformation metrics](metrics.md)). No `reverse` command derives an inverse from an arbitrary output.

Use an [assurance experiment](assurance.md) to examine source carrying and forward meaning. Acceptance and release still require a separate decision.

## Refusal instead of substitution

A refused transformation leaves previous output in place. ReGen does not invent a value, stringify it, round it or supply a default to make the transformation succeed. See the [CLI contract](cli.md) and [formats](formats.md) for diagnostic codes.

- Missing required projection path, invalid pointer, duplicate key, unsafe source/output overlap.
- Value without a counterpart: JSON `null` to TOML; TOML datetime or nonfinite number to JSON.
- Site: missing translation, invalid route, missing template prerequisite, rejected source.
- Report: missing include, data the renderer cannot represent exactly.
- Graph: unknown ID, cycle, incompatible selection/configuration.

If installation is uncertain or a journal remains, inspect the [installation state](installation.md). Do not automatically retry, adopt or clean up. Keep the original expectation when evaluating a refusal; changing it to match the result hides a missing capability.

## Generated site and report products

| Product | Facts |
| --- | --- |
| Starter site | Local assets; footer links the Apache license, NOTICE and OFL font notices, which travel with the site |
| Starter report | One `index.html` embedding styles, fonts, the unchanged ReGen mark, optional presentation controller, complete source/artwork/font notices; readable with JavaScript off |
| Animated mark | Plays only while visible and the document is active; Pause/Play with remembered preference; static under reduced motion, forced colors, print or no JavaScript |
| `preview` | Injects no refresh script |
| Site configuration | `offline` mode selects local links; `https://example.invalid/` is example metadata, not a destination |
| Build-report example | The template renders the three steps and table supplied in JSON. The author supplies the source path and SHA-256; rendering does not verify them. Keep the licenses with embedded fonts and never use Tera `safe` on unreviewed HTML. |

Before sharing: copy only generated output, never private source material, credentials or confidential evidence.

## Acceptance examples

Specify the expected product and the rejection case before running the workflow. These examples describe criteria, not run results.

| Workflow | Accept when | Reject case |
| --- | --- | --- |
| Bilingual site | Four pages read offline; language links reach the translation; edit pages link home; CSS bytes equal the authored stylesheet; a shared navigation label changes all intended pages | Missing translation keeps last good output |
| Offline report | Each node reaches its ledger entry; every original edge inspectable; supplied text escaped; readable without network, narrow and on paper | Missing include keeps last good report |
| Exact review packet | Identifier is the exact integer; `enabled` is Boolean `false`; excluded material visible in observations | Missing required path keeps previous packet |
| JSON/TOML relation | Reconstruction equals `{"number":9007199254740993,"enabled":false,"name":"Delta"}` under the selected relation; `-0.0`, `0.0`, `1.0000000000000000001` pass without binary64 rounding | `null` rejects; chain stops |
| Assurance integration | A retained case whose byte reconstruction succeeds while a deliberately wrong forward mapping fails its independent domain relation | Missing checkers stay `unknown`, `unsupported` or `not_run` |

Curated cases: [`examples/transformations/cases.json`](../../examples/transformations/cases.json); runner: [example library](../../examples/transformations/README.md).
