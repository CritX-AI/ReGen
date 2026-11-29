<!-- SPDX-License-Identifier: Apache-2.0 -->
# regen-cli

ReGen converts documents between formats and records what each conversion
carried over or left out. Install the **`regen`** executable with Rust 1.100.0
or later and a native linker:

```sh
cargo install --locked regen-cli
regen --version
```

`--locked` uses the dependency versions this release was built and tested with.
For ReqIF, Sphinx-Needs and SysML v2, use `cargo install --locked regen-cli --features reqif,rst,sysml-json`.
For XML trees and XHTML, add `--features xhtml` (or `xml` for XML/JSON only). The reader does not fetch or apply a DTD.
The [ReGen guide](https://regen.critx.ai/guide/start/) has worked conversions and reports.

Without a compiler, [install the full executable with cargo-binstall or run the container](https://regen.critx.ai/guide/start/#install-a-prebuilt-executable).

## Start a local project

```sh
regen init --kind site --output my-site
regen run --root my-site
regen preview --root my-site
```

Use `--kind report` for a report project. `init` needs a new directory under an
existing parent; the executable includes its templates, content and styles.
Install with `--no-default-features` for the minimal JSON tool. This leaves out
sites, reports, guide tools, YAML, TOML, JSON Lines, the Markdown formats,
`requirement-set`, `map` and `regen mcp`.

## Work on the guide

Read an existing generated inventory without rebuilding it:

```sh
regen inspect --root /tmp/regen-guide --inventory ASSEMBLY.json \
  --layout regen-guide --session guide-reading
```

To edit the Markdown guide, point `--source-root` at a ReGen checkout:

```sh
regen docs-dev --source-root /path/to/ReGen \
  --output /tmp/new-guide-development --session guide-editing
```

These native services print one `regen.service-ready/1` JSON line with actual
loopback URL/status/entrypoints and private catalog path. Enter stops; EOF does
not. `inspect` serves only the complete byte-bound inventory, not directories.
`docs-dev` watches the source-owned guide selection and original MD/templates/
assets, keeps labelled last-good generations on bad edits, and publishes the
private `editor-session.json` outside HTTP routes.
Attach the private catalog explicitly in the trusted editor; Markdown navigation
opens the original whole document, while precise template navigation stays precise.
No API/source-archive release build, Python server, shell builder or HTML patch is
part of this edit loop. See [documentation](https://regen.critx.ai/guide/agent-documentation/#development-service)
for advanced explicit roots, finite limits, unavailable profiles and build checks.

## Project manifests

`run` and `preview` read only `ROOT/regen.project.json`, or the exact root-relative
file selected with `--project`. ROOT defaults to the operator's current directory,
not a parent discovered by search. All physical bindings are relative to ROOT,
even when the selected manifest lives in a subdirectory. No dotenv, executable,
provider, network or authority settings are admitted.

The bounded 64 KiB versioned manifest is a duplicate-free, closed object:

```json
{
  "format": "regen.project/1",
  "kind": "document",
  "config": null,
  "input": "report.json",
  "template": "report.html",
  "resources": {"report.css.html": "report.css.html"},
  "output": "public"
}
```

Exactly these seven members are required. `kind` is `site`, `document` or `guide`.
A site binds its unchanged native `regen.site-config/1` file with `config` and
requires null `input`/`template`; a document binds input/template and requires
null `config`. `resources` binds at most 128 explicit logical resource names to
physical root-relative files. Site resources not overridden there remain relative
to the site config's parent. Native schemas, namespaces, escaping and trust rules
are unchanged. Symlink/escaping sources, unknown or duplicate controls and
source/output overlaps reject before mutation. Exclusive physical root custody
remains required; see the native host capture limitations.

For a `guide`, set `config` to the `regen.guide-selection/1` file, `input` to null,
`template` to the text edition’s Tera template, and `resources` to its named original
JSON files. The template reads them as `shared.NAME`; an include that names the
same file reads the same captured bytes. `regen run --root .` installs the selected
chapters, packaged page shell and `agents/all.txt` under `output`. It starts no
server. The neutral shell uses system fonts and carries no mark. Only the components
a page selects ship; a diagram or exploration keeps ReGen's component palette and
names Space Grotesk and Exo 2 without shipping the fonts.

For site and document projects, `preview` defaults to `127.0.0.1:0` and prints the **actual** ephemeral loopback
URL after binding. An explicit occupied address fails; no fallback port is chosen.
Only admitted output inventory is served, not a filesystem root. Sources and
private sibling files are not routes. Last-good output is retained at
`public/current`; valid site config edits refresh the declared input closure and
routes. Bad edits keep the prior view, and install/publication uncertainty stops
the session. Press Enter to stop; `--ticks N` bounds the session.
Preview is read-only: it does not inject scripts or grant template trust.

The exact project manifest is frozen for the preview launch. Restart after
changing the root, output, kind, input/config/template path or `resources`
mapping. Editing the manifest in place refuses new generations with
`project_settings_changed` rather than adopting new launch settings. Restore
the original bytes or restart explicitly; selected content/template/style
edits and site-config source/route updates remain supported during the launch.

Starter sites and reports use the ReGen animated mark through
one package-owned presentation controller, with Pause/Play and static
reduced-motion, print, forced-color and no-JavaScript paths. Reading and links
do not need JavaScript. The site's local footer links the full Apache LICENSE,
source/artwork NOTICE and complete font OFL notices. The report embeds all of
those terms in its self-contained HTML. Keep these notices and the separate
artwork rights when sharing generated output.

## Selected reconstruction

```sh
regen roundtrip --from json --via toml --input source.json --output reconstruction
```

The real forward provider output feeds the real inverse provider, both using the
existing format evaluator and staged custody. `--relation json-values` (default)
compares ordered JSON values with exact numeric lexemes, normalizing only JSON
syntax/trivia and string escape spelling. `--relation bytes` requires exact
original/reconstructed bytes, including the native final newline. Null,
unrepresentable values, absent format support or a failed relation refuse without
replacing prior output.

The one accepted install includes `forward.toml`, `reconstructed.json`,
`regen-roundtrip.json`, and each stage's unchanged native inventory/dispositions/
provenance under `forward/` and `inverse/`. The aggregate report binds both actual
stage evaluations and selected relation. Domain validation and independent
implementation equivalence remain explicitly unrun, not green by implication.
Installation receipts remain separately reported by `--json`; the retained
pre-install report never fabricates a later host outcome.

### Reproduce the bytes with `--preformat`

```sh
regen roundtrip --from json --via toml --input source.json --output reconstruction \
  --preformat native --relation bytes
```

`--preformat native` is opt-in. It first writes the input through the JSON
format's own writer, as `regen normalize --format json` does, and starts the
round trip from that formatted input. Conversions into JSON write through the
same writer, so the guarantee is: whenever the reconstruction has the same
values, it has the same bytes as the formatted input. `--relation bytes` then
passes for every input that `--relation json-values` accepts, however the
original was spaced or escaped.

The original file is never rewritten. Its digest stays in `input`, and the
report's `preformat` section records the formatted output, the typed values
the formatting stage kept, whether formatting again changes anything, and both
relations against the original bytes. The install adds `formatted.json` and the
formatting stage's native reports under `preformat/`. Without the option, or
with `--preformat none`, both relations are decided against the original
bytes. `regen convert` has no such option: run `regen normalize` first and
convert its result.

Primary command output is short. `--json` provides native observations;
`--help-expert` (or `help --expert`) retains the complete expert command reference.

## Measure a conversion

```sh
regen measure --from json --to toml --input source.json --output measured --inverse
```

`measure` runs the checked conversion through the same evaluator and installer
as `convert` and installs `regen-metrics.json` beside the result and its format
records. The result line states comparable counts: values, names and
containers carried; how many are the same value, class, place, order and
spelling; whether the declared inverse restored the input; and how many rules
of the conversion's table the input exercised. `--candidate FILE` measures a
supplied output instead of running the conversion (any two formats this build
reads, or a format it cannot read from a supplied element list with
`--input-elements` or `--candidate-elements`; such numbers are stated as
declared), `--reference FILE` adds
agreement with an expected output, `--cases FILE` measures a frozen set, and
`--trace` and `--explore` add the element trace and a self-contained page with
the coverage explorer. `regen rules` prints the rule tables with their table
metrics and analyses a supplied table with `--check`; `regen model` prints a
format model. A refused input exits 3 and installs nothing, as `convert` does.

The record shapes may change between releases. A metric is a development signal for the
measured bytes and never qualification, Domain Acceptance or permission to
publish. Every option and metric:
[transformation metrics](https://regen.critx.ai/guide/agent-metrics/).

`regen trace` prints the element trace of one transformation, or of a chain of
up to 15 conversions named by a `regen.trace-steps/1` file, and installs
nothing. `--detail summary` and `--select PART` print a view of the record of
`rules`, `model`, `measure`, `trace` or `capabilities`: the summary cites the
full record by digest. `regen capabilities` prints what this build offers
(`regen.capabilities/1`): its formats, conversions, features, limits, and every
operation with its command and its tool.

`regen mcp [--root DIR]` (feature `mcp`, in the default build) serves the
operations that have a tool as ten Model Context Protocol tools on stdin and
stdout: `regen_capabilities`, `regen_convert`, `regen_rules`, `regen_model`,
`regen_measure`, `regen_measure_set`, `regen_trace`, `regen_map`, `regen_requirement_set` and `regen_source_index`. Each returns the record
its command prints or installs for the same bytes, or the command's refusal,
and writes nothing; with `--root` a call may name files under that directory:
[MCP server and adapter loop](https://regen.critx.ai/guide/agent-mcp/),
[Commands, MCP tools and skills](https://regen.critx.ai/guide/agent-interfaces/).

## Minimal offline command

From a checkout with the pinned compiler and locked dependencies already installed:

```sh
cargo +1.100.0 build --locked --offline -p regen-cli --no-default-features --bin regen
./target/debug/regen select --input examples/baseline/input.json \
  --pointer /records/0/number --output target/selected
```

Run from the workspace root. `result.json` contains the ordered selection array
`[9007199254740993]`, not an unwrapped or rounded value. `extract-text` accepts
only a selected string and writes its exact decoded UTF-8 bytes. `--json` exposes
full native evaluation/installation observations; ordinary output names the
installed path. Unknown and duplicate arguments reject.

## Select optional commands explicitly

| Feature | Adds |
| --- | --- |
| `jsonl`, `yaml`, `toml`, `markdown`, `frontmatter` | Explicit format normalization/conversion routes |
| `site` | `render` for an ordinary JSON object/template and `site` for explicit page/locale/routing composition |
| `graph` | Read-only graph presentation over supplied data |
| `watch` | Explicit document/site source watch using the same native renderers |
| `watch-http` | Output-only loopback preview; only `preview` implicitly starts a listener |
| `executable` | Explicit local worker registration/transport commands |
| `diagram` | `diagram`; also `measure --explore` |
| `imports` | `requirement-set` and `map` (enabled by default); `reqif`, `rst` and `sysml` add their specification readers |
| `mcp` | `regen mcp`: the operations of `regen capabilities` as ten MCP tools; in the default build; adds no dependency |
| `documentation` | `documentation` for prepared native guide assembly and `docs-dev` for original-source development; selects site/HTTP and the separately labelled Markdown adapter |

All crate features and what they enable: [Feature sets and builds](https://regen.critx.ai/guide/agent-features/).

## Output and recovery

Ordinary transformation commands replace the complete dedicated output directory.
They finish only their own verified new installation receipt. Expert commands
retain receipts, and prior/foreign/uncertain journals require explicit recovery.
Failure before installation preserves the old output; post-effect uncertainty
is still attention, not a success hidden behind a file's existence.

Use `regen --help` from the actual feature-selected binary for its full command
surface and exit codes. The [root guide](https://github.com/CritX-AI/ReGen/blob/main/README.md#quickstart) has normal invocations;
[the baseline](https://regen.critx.ai/guide/agent-cli/) has expert declarations and
the [Build checks](https://regen.critx.ai/guide/agent-qualification/#build-checks) section separates local builds from
publication authority. The local API assembly includes this binary crate's
actual rustdoc page; its stable consumer interface is the executable, not a
promised Rust library facade.
