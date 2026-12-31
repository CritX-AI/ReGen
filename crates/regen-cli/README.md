<!-- SPDX-License-Identifier: Apache-2.0 -->
# `regen-cli`

Install `regen` to convert a file, build a site or render a report offline.
Use Rust 1.100.0 or later and a native linker:

```sh
cargo install --locked regen-cli
regen --version
```

`--locked` selects the dependency versions in the package lockfile.
Without a compiler, [install the full executable with cargo-binstall or run the container](https://regen.critx.ai/guide/start/#install-a-prebuilt-executable).

The default ReGen 2.2 installation converts JSON, YAML, TOML, JSON
Lines, CSV, TSV, SQL dumps, CommonMark, AsciiDoc, plain reStructuredText,
HTML fragments, front matter, XML and XHTML. It exchanges requirements across
ReqIF, Sphinx-Needs and SysML v2 text and API arrays.

Use `regen project` to [export repository file bindings](../../docs/formats.md#export-repository-records)
from Foundation 0.4.0 `critx.add-bundle/2` records. The reader also accepts
`critx.add-bundle/1`. Use `regen edit` for surgical changes that preserve
the bytes outside the selected spans.

The `workload` feature reads and writes Compose, Kubernetes, Pod, NixOS OCI,
Podman Quadlet, Ansible, Terraform/OpenTofu HCL, Puppet, Chef and Salt.
The Kubernetes reader accepts YAML streams of up to 256 documents.
Deployment review supports byte-range traces, stack obligations and rollout analysis from
manifests or plans. [`regen map`](../../docs/report-mapping.md) reads compiler,
test, coverage, verification and software inventory reports offline.

The default build also includes sites, reports, guides, graphs and `regen mcp`.
Use `regen diagram` for the [24 native layouts](../../docs/diagram-layouts.md),
`bubble_graph` repository views and generated books at four depths.
Local executable adapters require `--features executable`. XML readers never fetch
or apply a DTD; see the
[ReGen guide](https://regen.critx.ai/guide/start/) for worked conversions and reports.

## Start a local project

```sh
regen init --kind site --output my-site
regen run --root my-site
regen preview --root my-site
```

Choose a new directory under an existing parent for `init`. The executable
includes the templates, content and styles. Use `--kind report` for a report
project. Open the loopback URL printed by `preview` and press Enter to stop.

Both starters use system fonts and include no logos. Edit `site.title` in
`site.json` or `owner` in `report.json` to change the header. The site links
the template's Apache license and notice in the footer. The report embeds
them in `index.html`. Keep these texts when sharing the templates or output.

## Work on the guide

Guide Markdown supports inline `$...$` and display `$$...$$` expressions
through native MathML Core. To include Lean and Rust properties, generate a
[formalization fragment](https://regen.critx.ai/guide/documentation/#include-formalizations)
and declare `generated/formalizations.md` as a guide include.

```sh
regen formalizations --root . --spec docs/formalizations.json --output generated
```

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

Open the loopback URL in the `regen.service-ready/1` line. Press Enter to stop;
closing standard input alone leaves the service running. `inspect` serves only
files in the selected inventory. `docs-dev` keeps the last good pages when a
save fails.

For source navigation, start `docs-dev` with `--evidence complete`. It keeps
`editor-session.json` and source maps outside the served tree. The editor
opens a Markdown file or the precise source span in a template. See
[documentation](https://regen.critx.ai/guide/agent-documentation/#development-service)
for explicit roots, limits, unavailable profiles and build checks.

## Project manifests

`run` and `preview` read `ROOT/regen.project.json` unless you select another
root-relative file with `--project`. ROOT defaults to the current directory;
neither command searches parent directories. File paths stay relative to ROOT
even when the manifest is in a subdirectory. The manifest accepts no dotenv,
executable, provider, network or authority settings.

Use a JSON object of at most 1 MiB with unique keys:

```json
{
  "format": "regen.project/2",
  "kind": "document",
  "config": null,
  "input": "report.json",
  "template": "report.html",
  "resources": {"report.css.html": "report.css.html"},
  "output": "public"
}
```

All seven members are required, including those set to null. Set `kind` first;
it determines which files to supply:

| `kind` | `config` | `input` | `template` |
| --- | --- | --- | --- |
| `document` | null | Document data | Document template |
| `site` | `regen.site-config/1` file | null | null |
| `guide` | `regen.guide-selection/1` file | null | Tera template for the text edition |

`resources` maps logical names to root-relative files, with a default limit of
4,096 resources. Site resources not overridden here stay relative to the site
config's parent. Native schemas, namespaces, escaping and trust rules apply.
Keep exclusive control of the physical root; see the native host capture
limitations. Symlinks, sources outside the root, unknown or duplicate controls
and overlapping source and output paths cause rejection before any write.

A `regen.project/2` project can also set `evidence`, `libraries`, `shell`,
`limits`, and declarative `steps` (for `gsn` and `diagram` generation before site
or guide assembly). Bind an external component library with `--library ui=PATH`
and override one budget with `--limit KEY=VALUE`.

For a guide, name the original JSON files in `resources`. The template reads
them as `shared.NAME`; an include naming the same file reads the same captured
bytes. `regen run --root .` installs the selected chapters, packaged page shell
and `agents/all.txt` under `output` without starting a server. The neutral
shell uses system fonts and carries no mark. Only selected components ship.
Diagrams and explorations keep ReGen's component palette and name Space Grotesk
and Exo 2 without shipping the fonts.

### Preview a site or document

`preview` defaults to `127.0.0.1:0` and prints the assigned loopback URL after
binding. If you request an occupied address, the command fails without choosing
another port. The read-only preview serves only the admitted output inventory;
sources and private sibling files have no routes. It neither injects scripts
nor grants template trust. Press Enter to stop or bound the session with `--ticks N`.

Edit content, templates and styles while the preview runs. Valid site config
edits update the declared sources and routes. A bad edit leaves the previous
view at `public/current`; uncertainty during installation or publication stops
the session.

The preview freezes the exact project manifest at launch. An in-place change
blocks new generations with `project_settings_changed`. Restore the original
bytes or restart to change the root, output, kind, input/config/template path
or `resources` mapping.

To migrate an older starter, initialize the same kind in a new directory.
Copy your content there and merge any changes to templates, routes and
resource bindings. Keep the notices for any assets you retain. See
[generated output](https://regen.critx.ai/guide/license/#what-you-generate).

## Selected reconstruction

```sh
regen roundtrip --from json --via toml --input source.json --output reconstruction
```

The inverse reads the file written by the forward conversion. `--relation json-values` (default)
compares ordered JSON values with exact numeric lexemes, normalizing only JSON
syntax/trivia and string escape spelling. `--relation bytes` requires exact
original/reconstructed bytes, including the native final newline. Null,
unrepresentable values, absent format support or a failed relation refuse without
replacing prior output.

The output contains `forward.toml`, `reconstructed.json` and `regen-roundtrip.json`.
Use `--evidence summary` for counts and digests or `--evidence complete` for
stage records in `regen-evidence.zip`. Read the installation outcome with `--json`.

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
relations against the original bytes. The install adds `formatted.json`. A complete record includes the `preformat/` stage. Without the option, or
with `--preformat none`, both relations are decided against the original
bytes. `regen convert` has no such option: run `regen normalize` first and
convert its result.

## Measure a conversion

```sh
regen measure --from json --to toml --input source.json --output measured --inverse
```

`measure` installs `regen-metrics.json`. Use `convert` to keep the converted
file or `--evidence complete` to retain the measured stages in a ZIP. On a single
input, `measure` exits 3 on refusal and installs nothing; with `--cases`, a
missing case, failed measurement, or unsatisfied `expect` predicate still installs
the set and member records and exits 4.

Read the result line for counts of values, names and containers carried and
how many retained their value, class, place, order or spelling. It also reports
whether the declared inverse restored the input and how many conversion rules
the input exercised. Check the population and selected relation before
comparing two measurements. See [transformation metrics](https://regen.critx.ai/guide/agent-metrics/).

| To measure or inspect | Option |
| --- | --- |
| A supplied output instead of running a conversion | `--candidate FILE` for any two formats this build reads |
| A format the build cannot read | Supply `--input-elements` or `--candidate-elements`; counts from a supplied list are declared |
| Agreement with an expected output | `--reference FILE` |
| A frozen set | `--cases FILE` |
| An element trace or a self-contained coverage explorer | `--trace` or `--explore`, respectively |

`regen trace` prints the element trace of one transformation or a chain of
up to 15 conversions named in a `regen.trace-steps/1` file. It writes a
companion only on request. `regen rules` prints rule tables and their metrics;
use `--check` to analyze a supplied table. `regen model` prints a format model.

## Inspect capabilities and use MCP

`regen capabilities` prints the formats, conversions, features and limits of
this build, plus each operation with its command and tool (`regen.capabilities/2`).
Use `--detail summary` or `--select PART` to request a view of the record from
`rules`, `model`, `measure`, `trace` or `capabilities`. A summary identifies
the full record by digest.

`regen mcp [--root DIR]` (feature `mcp`, enabled by default) serves twelve Model
Context Protocol tools on stdin and stdout: `regen_capabilities`, `regen_convert`,
`regen_edit`, `regen_rules`, `regen_model`, `regen_measure`, `regen_measure_set`, `regen_trace`,
`regen_map`, `regen_requirement_set`, `regen_source_index`, and `regen_workload`
(enabled by default; `--no-default-features --features mcp` returns `workload_unavailable`).

Each tool returns the record its command prints or installs for the same bytes,
or the command's refusal. Tools write no files. With `--root`, a call may name
files under that directory. See [MCP server and adapter loop](https://regen.critx.ai/guide/agent-mcp/)
and [Commands, MCP tools and skills](https://regen.critx.ai/guide/agent-interfaces/).

## Minimal offline command

Install with `--no-default-features` for the minimal JSON tool. This omits
non-JSON formats, sites, reports, graphs, diagrams, guide tools, `requirement-set`,
`map`, `evidence-zip`, and `regen mcp`.

To build it offline, run these commands from the workspace root with the pinned
compiler and locked dependencies already installed:

```sh
cargo +1.100.1 build --locked --offline -p regen-cli --no-default-features --bin regen
./target/debug/regen select --input examples/baseline/input.json \
  --pointer /records/0/number --output target/selected
```

`result.json` contains the ordered selection array
`[9007199254740993]`, not an unwrapped or rounded value. `extract-text` accepts
only a selected string and writes its exact decoded UTF-8 bytes. `--json` exposes
full native evaluation/installation observations; ordinary output names the
installed path. Unknown and duplicate arguments reject.

## Feature flags for custom builds

The default build enables every feature below except `executable`; combine
`--no-default-features --features ...` when building a smaller binary:

| Feature | Adds |
| --- | --- |
| `foundation` | CritX Foundation 0.4.0 and CERT record validation and projection, including ADD bundles (enabled by default) |
| `jsonl`, `yaml`, `toml`, `csv`, `tsv`, `markdown`, `html-convert`, `frontmatter`, `xml`, `xhtml`, `sql`, `reqif`, `rst`, `sysml`, `sysml-json` | Format normalization and conversion routes. The `tsv` feature selects `csv`, which includes TSV. |
| `site`, `scss` | `render` for an ordinary JSON object/template, `site` for page/locale/routing composition, and Sass compilation |
| `graph` | Read-only graph presentation over supplied data (`regen graph`) |
| `watch`, `watch-http` | Document/site source watch and output-only loopback preview (`preview`, `watch --http`, `inspect`) |
| `diagram`, `diagram-png` | `regen diagram` for SVG, interactive HTML, TikZ, CeTZ and text exchange. Generate books at `summary`, `steps`, `structure` or `full` depth. Includes `regen gsn`, `regen formalizations` and `measure --explore`. Add `diagram-png` for PNG export. |
| `imports` | `requirement-set` and `map` for specifications, Clippy, SARIF, JUnit XML, LCOV, Cobertura, LLVM-cov, GCC JSON, Open Test Reporting, CycloneDX 1.6, Kani, CBMC, `telemetry-csv` and `instrumentation-jsonl`. XML readers also need `xml`. Run `regen map --help` for the full list. |
| `workload` | Offline deployment projection, stack obligations, and manifest/plan rollout analysis (enabled by default) |
| `evidence-zip` | Complete run archives (`--evidence complete` and `regen evidence`) |
| `mcp` | `regen mcp`: the operations of `regen capabilities` as twelve MCP tools; adds no dependency |
| `documentation`, `highlight`, `fonts` | `documentation`, `docs-dev`, syntax highlighting, and bundled machine-text fonts |
| `executable` | Local executable adapter registration and transport (`executable-*`, `catalog`); outside the default build |

All crate features and what they enable: [Feature sets and builds](https://regen.critx.ai/guide/agent-features/).

## Output and recovery

Keep unrelated files out of the output directory. Ordinary transformations
replace the entire directory and finish only their own verified new installation
receipt. Expert commands retain receipts. Earlier, foreign or uncertain journals
require explicit recovery.

A failure before installation preserves the old output. If the outcome becomes
uncertain after a write, inspect the native observations with `--json`; the
presence of a file does not establish success.

Use `regen --help` for the commands and exit codes of your build, and
`--help-expert` (or `help --expert`) for the complete expert command reference.
The [root guide](https://github.com/CritX-AI/ReGen/blob/main/README.md#quickstart) has normal invocations;
[the baseline](https://regen.critx.ai/guide/agent-cli/) has expert declarations and
the [Build checks](https://regen.critx.ai/guide/agent-qualification/#build-checks) section separates local builds from
publication authority. The local API assembly includes this binary crate's
actual rustdoc page; its stable consumer interface is the executable, not a
promised Rust library facade.
