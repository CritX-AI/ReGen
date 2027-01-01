<!-- SPDX-License-Identifier: Apache-2.0 -->
# Command reference

Choose a command by the result you need. Run `regen --help` for common commands or `regen --help-expert` for full syntax and recovery options. Use `regen capabilities` to [check your build](#ask-the-build-what-it-offers) before choosing a conversion or [registering the MCP server](#give-an-agent-the-tools).

## Commands

| Command | Task | Result |
| --- | --- | --- |
| [`capabilities`](#ask-the-build-what-it-offers) | Check what this build supports | Operations, formats, tools, features and limits |
| [`init`](#init-run-preview) | Create a site or report project | A new project directory |
| [`run`](#init-run-preview) | Build the project | The manifest’s `output` directory |
| [`preview`](#init-run-preview) | Build a site or document, serve it locally and rebuild on save | `public/current/` |
| [`convert`](#convert-and-normalize) | Convert one format into another | `result.EXT` and any requested companion |
| [`normalize`](#convert-and-normalize) | Rewrite a document in the same format | `result.EXT` and any requested companion |
| [`roundtrip`](#roundtrip) | Compare a reconstruction with the input | `forward.EXT`, `reconstructed.EXT`, `regen-roundtrip.json` |
| [`workload`](#workload) | [Compare projections and derive policies](deployment-audit.md), identify missing stack obligations or [plan startup waves](orchestration.md) | JSON review; optional inert candidate directory for launch comparison only |
| [`measure`](verify.md) | Count what was carried, kept the same and restored | `regen-metrics.json` for one conversion, plus any requested trace, explorer or companion |
| [`trace`](trace.md) | Follow elements through a conversion or chain | Element trace on standard output |
| [`source-index`, `map`](report-mapping.md) | Locate source nodes or import tool findings | Byte ranges or mapped findings |
| [`requirement-set`](requirement-set.md) | Import a specification | Requirements and their source locations |
| [`select`, `extract-text`](#select-and-extract-text) | Select one value by JSON Pointer | `result.json` or `result.txt` |
| [`project`, `rename`, `collect`, `order`, `index`, `resolve`](#reshape-json) | Reshape JSON using a configuration file | `result.json` |
| [`render`](#render-site-watch) | Render one document from JSON and a template | `index.html`, `regen-render.json` |
| [`site`](#render-site-watch) | Build a site from a site configuration | Pages, assets, `sitemap.xml` |
| [`watch`](#render-site-watch) | Rebuild one document when its files change | `current/index.html` |
| [`diagram`](#diagram) | Draw or exchange a diagram | Offline HTML, an image, a figure for print or diagram source |
| [`formalizations`](documentation.md#include-formalizations) | Connect Lean and Rust properties to recorded results | A guide fragment, a composition diagram and structured records |
| [`gsn`](assurance-cases.md#follow-a-claim-into-another-case) | Trace linked assurance cases | An offline page and its records |
| [`docs-dev`, `inspect`](#docs-dev-and-inspect) | Preview a Markdown guide or serve an existing build | A local URL |
| [`editor-session`](edit-from-browser.md#prepare-a-static-site) | Check a complete site build against its sources | A private catalog on standard output |

The [CLI contract](agents/cli.md) covers `graph`, `transform`, `build`, `verify-inventory`, `recover`, `identity`, `catalog` and the `executable-*` commands, with limits and refusal codes. See the [changelog](../CHANGELOG.md) for version changes.

### Shared options

| Option | Meaning | Default |
| --- | --- | --- |
| `--root DIR` | The directory all other paths are relative to | The current directory |
| `--input FILE` | The source document | Required |
| `--output DIR` | Where results go; **replaced as a whole** | Required |
| `--json` | Print a structured result or refusal | Off; some commands always print JSON |

Keep the inputs and outputs of a file-writing command inside `--root`. Create the parent of `--output` first. Use a separate directory for each result. A refusal before installation leaves earlier output in place. If installation itself fails, check the [exit code](#exit-codes) before retrying.

For `site` or `run` of a site or guide, `--evidence summary` or `--evidence complete` keeps records under `.regen/runs/OUTPUT/`, outside the delivery. The default is `none`. Use `--json` for the installed inventory. A report project accepts `--capacity` and `--limit`, but no evidence selection.

`--capacity bounded` and `--capacity large` set limits on inputs, memory and generated output. Sites start bounded; guide projects, `documentation`, `docs-dev` and `editor-session` start large. For a size refusal, see [Tuning size limits](agents/workload-size.md).

`changed_source` means the named file changed while ReGen was reading it, so ReGen cannot use that read for the record. Wait until the editor, generator or build writing that file has finished, then run again.

## Convert and normalize

Use the `input.json` from [your first conversion](start.md#convert-a-file) for the conversion, round trip and pointer examples.

```sh
regen convert --from json --to toml --input input.json --output out
regen normalize --format json --input input.json --output tidy
```

Run `regen capabilities` to list the profiles in your build. The [supported conversions table](convert.md#supported-conversions) groups direct conversions, checked chains and normalizations by source and target.

For [Markdown with front matter](convert.md#markdown-with-front-matter), select the header syntax explicitly; both profiles normalize the whole file. For [HTML and XHTML](convert.md#convert-markup-through-xhtml), convert between a body fragment and an XHTML document directly.

Use `--via auto` for an advertised [chain](convert.md#convert-through-an-intermediate-format) or `--via json` for a JSON intermediate. Omit `--via` for direct conversion. `normalize` needs a writer for that same profile. A missing direct route returns `conversion_profile`. A value the target format lacks stops the conversion and names the value: JSON `null` to TOML (`json_toml_null`), a TOML date to JSON (`toml_json_datetime`).

### SQL representations

The default build converts `sql-pg` and `sql-sqlite` dumps into each other or to and from JSON (`sql` feature). Add `--strict` to refuse omitted statements or clauses, and use `--conversion` to select the representation:

- Typed JSON: `sql-to-json-typed` and `json-typed-to-sql` are the defaults.
- Plain rows: `sql-to-json-rows`. Export the table mapping with `sql-to-toml-mapping`; use `json-rows-to-sql` with `--mapping tables.toml` to go back.
- Dump to dump uses `sql-pg-to-sqlite` or `sql-sqlite-to-pg` by default. Use `--conversion sql-pg-to-sqlite-explicit-keys` to require explicit values for single-column integer primary keys in SQLite. ReGen streams rows and sorts them in a private temporary directory. Use this route for tables too large to read as JSON (at most 1,000,000 JSON values per file). See [SQL dumps](formats.md#sql-dumps) for types and limits.

### Conversion records

For a direct conversion, `--evidence` selects what to keep (`REGEN_EVIDENCE` if omitted). With `--via`, only `none` is valid. To inspect intermediate results, [trace the chain](convert.md#trace-a-chain).

| File | Level | Contents |
| --- | --- | --- |
| `result.toml`, `result.json`, … | Every level | The converted document |
| `regen-summary.json` | `summary` | Counts by outcome, input and output digests, and producer information |
| `regen-evidence.zip` | `complete` | The run record: parser bindings, what was written with its digest, every part of the input as `mapped` or `excluded`, and which output bytes came from which input bytes |

`none` is the default and keeps the result alone. In the record, JSON, YAML, TOML, JSON Lines, CSV, TSV, XML, XHTML and the requirements formats keep compact rows; CommonMark and the front-matter formats keep a row for each part. `--records` and `--mode` were removed from `convert` and `normalize` in 2.1; each is refused and names the level that replaces it.

JSON output is compact: no spaces after `,` and `:`. Numbers keep their digits.

### Roundtrip

Use `roundtrip` to check a conversion in both directions. Choose what has to match: values or bytes.

```sh
regen roundtrip --from json --via toml --input input.json --output trip
```

| Option | Meaning | Default |
| --- | --- | --- |
| `--from FORMAT --via FORMAT` | Choose a pair with a declared inverse in `regen capabilities` or a requirements pair with conversions in both directions. CSV and TSV each support the other delimiter, JSON and JSON Lines. Other supported routes include JSON via YAML or TOML, XML via XHTML, CommonMark via HTML and HTML via XHTML. For TOML via JSON, select `--relation toml-values`. Unsupported pairs exit 3 with `roundtrip_profile`. | Required |
| `--relation FORMAT-values` | Same source values, order and number spelling | `document-values` for CommonMark and HTML; otherwise the source relation (`json-values`, `yaml-values`, `toml-values`, `jsonl-values`, `csv-values`, `tsv-values`, `xml-values`, `xhtml-values`, or the requirements profile's `-values`). |
| `--relation bytes` | Identical file | |
| `--preformat native` | Write the input in the writer's spelling first and compare against that | Off |

A match prints `Roundtrip RELATION: pass.` and exits 0. A mismatch reports `roundtrip_relation_failed`, writes nothing and exits 2. Packed `.reqifz` inputs exit 3 with `chain_packed`; use direct conversion to keep attachments or supply an unpacked `.reqif` file for `roundtrip`. See [Check round trip, coverage and reversibility](verify.md).

To give a JSON consumer the projection checked against a TOML policy, use the installed `checked/forward.json`:

```sh
regen roundtrip --from toml --via json --relation toml-values --input policy.toml --output checked
```

That file has the same bytes as `regen convert --from toml --to json` on the same input. The check compares ordered keys and array items, scalar types, and exact TOML number spellings, including signed float zero. It does not check comments or source bytes, and does not declare a general inverse for TOML to JSON.

Dates, times and nonfinite floats are refused. A number spelling that does not survive reconstruction, such as a leading `+` or an integer digit separator, fails the comparison. Refusals and mismatches leave prior output intact. Use `--json` for the diagnostic code and first affected path. See the [roundtrip command contract](agents/cli.md#roundtrip).

### Workload

`regen workload` ships in the default 2.2 build (add `--features workload` only when building with `--no-default-features`). It projects and reviews public deployment manifests across ten formats — Compose YAML (`compose`), multi-document Kubernetes YAML (`k8s`), standalone Pod JSON (`pod`), NixOS `virtualisation.oci-containers` (`nixos`), Podman Quadlet (`quadlet`), Ansible playbooks (`ansible`), Terraform/OpenTofu HCL2 (`terraform`), Puppet manifests (`puppet`), Chef recipes (`chef`), and SaltStack SLS (`salt`) — without evaluating Nix, invoking Terraform/Ruby/Salt, querying a registry, applying a unit, or contacting a cluster.

Project a hardened Compose or Puppet service to Kubernetes, Terraform, or Quadlet with byte-span element tracing, or compare canonical `critx.public-workload/1` launch files:

```sh
regen workload --from compose --to terraform --input examples/deployment/source.compose.yaml \
  --output review-tf --trace review-tf/element-trace.json \
  --public-data --ack-projection-only --json
regen workload --from puppet --to quadlet --input examples/deployment/source.pp \
  --trace trace.json --public-data --ack-projection-only --json
regen workload --from pod --to quadlet --input examples/deployment/source.pod.json \
  --output review-quadlet --public-data --ack-projection-only
regen workload --from pod --to quadlet --input examples/deployment/source.pod.json \
  --verify review-quadlet --public-data --ack-projection-only
```

Omit `--output` to inspect the receipt on stdout. `--trace FILE` emits a `regen.element-trace/1` record with exact UTF-8 byte spans across both source and candidate (pass `--trace DIR/element-trace.json` with `--output DIR` and `--verify DIR` to bundle and verify it). `--output` requires a new directory outside any generator or synchronization path; `--verify` recalculates and compares the entire directory; `--candidate FILE` compares a separately supplied target without writing files. Extended projections emit `critx.workload-review/2` with a four-tier disposition ledger (`preserved`, `reconstructed`, `context_only`, `blocked`) and fail closed with exit `4` whenever obligations are blocked unless `--allow-loss` is passed explicitly for partial review. Mutable image tags fail closed with `sha256_pin_required`; embedded credentials, Kubernetes `Secret` `data`/`stringData` payloads, imperative CM/IaC host hooks (`shell`, `provisioner`, `exec`, `ruby_block`, `cmd.run`), and unrendered templates fail closed without echoing secret bytes.

The [profile and stack contract](agents/cli.md#workload-review) defines exact schemas and inspection limits. With `--input STACK --launch POD`, a valid detached stack inventory reports unresolved obligations for each target, supplies diagram source, and returns exit `4`.

For [orchestration review](orchestration.md), analyze a multi-service manifest directly in any of the ten formats with `--rollout` or supply a frozen startup plan with `--plan`:

```sh
regen workload --rollout examples/deployment/source.compose.yaml --from compose \
  --public-data --ack-projection-only --json
regen workload --plan examples/deployment/plan.json \
  --observations examples/deployment/observations.json \
  --public-data --ack-projection-only --json
```

Check `status`: `proposal` means startup waves are feasible; `supported` means all supplied observation rows match. Manifest rollout reviews also report `key_dictionary`, `condition_dictionary`, `port_conflicts`, `mount_conflicts`, and formal `rollout_availability` capacity bounds. See the [startup plan contract](agents/cli.md#startup-plan-review) for refusals and limits.

## Read and reshape JSON

### Select and extract-text

Use the `input.json` from [your first conversion](start.md#convert-a-file) to extract a number and a name:

```sh
regen select --input input.json --pointer /number --output picked
regen extract-text --input input.json --pointer /name --output name
```

`select` writes the value inside a one-element list: `[9007199254740993]`. `extract-text` writes a string to `result.txt` without JSON quotes. It refuses any other value. The pointer is a [JSON Pointer](https://www.rfc-editor.org/rfc/rfc6901): `''` is the whole document, `/a/0` the first element of `a`, `~1` a `/` inside a name and `~0` a `~`.

### Reshape JSON

Run the commands that use `examples/` from a ReGen checkout with an existing `target/` directory.

```sh
regen project --input examples/baseline/input.json \
  --config examples/baseline/project.json --output target/packet
```

| Command | Result | Example configuration |
| --- | --- | --- |
| `project` | Copies named fields into a new object | [`project.json`](../examples/baseline/project.json) |
| `rename` | Renames members of an object | [`rename.json`](../examples/transformations/configs/rename.json) |
| `collect` | Gathers records from several documents into one list | [`collect.json`](../examples/transformations/configs/collect.json) |
| `order` | Sorts records, keeping exact numbers | [`order.json`](../examples/transformations/configs/order.json) |
| `index` | Groups records by a key | [`index.json`](../examples/transformations/configs/index.json) |
| `resolve` | Replaces references with values from named documents | [`resolve.json`](../examples/transformations/configs/resolve.json) |

`collect` and `resolve` take more documents as `--source NAME=FILE`. The [example library](../examples/transformations/README.md) chains these commands and lists the expected results.

## Build and preview pages

### Init, run, preview

Create a project with `init`. Use `run` to build it once or `preview` to serve it while you edit.

```sh
regen init --kind site --output my-site
regen run --root my-site
regen preview --root my-site
```

| Option | Meaning | Default |
| --- | --- | --- |
| `init --kind site\|report` | Which starter to create | Required |
| `init --output DIR` | The new project directory; must not exist | Required |
| `--project FILE` | Use another project file | `regen.project.json` in the root |
| `preview --http IP:PORT` | Where to serve | A free port on `127.0.0.1` |
| `preview --ticks N` | Stop after N checks, for scripts | Runs until you press Enter |

The project file names what to build:

```json
{
  "format": "regen.project/2",
  "kind": "site",
  "config": "site.json",
  "input": null,
  "template": null,
  "resources": {
    "components.html": "components.html",
    "reader.js": "reader.js"
  },
  "output": "public"
}
```

A site sets `config`; a report (`"kind": "document"`) sets `input` and `template`. `resources` maps each include name to its file. A `guide` manifest names a chapter selection and a plain-text template; `run` builds both editions and `preview` does not serve them.

Restart `preview` after changing the project file. It picks up changes to content, templates, styles and `site.json` while it runs. A broken save prints its cause and leaves the last good version available. Preview skips site compaction and keeps no evidence.

### Render, site, watch

Use `render` for a single document and `site` for a collection of pages. Use `watch` to rebuild a single document after each change. Run these examples from a ReGen checkout with an existing `target/` directory.

```sh
regen render --input examples/document/data.json \
  --template examples/document/page.html --output target/document-example
regen site --config examples/site/site.json --output target/site-example
regen watch --input examples/document/data.json \
  --template examples/document/page.html --output target/document-watch
```

| Option | Meaning |
| --- | --- |
| `render --input DATA.json --template FILE.html` | The data and the [Tera](https://keats.github.io/tera/docs/#templates) template; top-level keys are template values |
| `site --config SITE.json` | The site configuration; its file paths are relative to that file |
| `--source NAME=FILE` | A file the template includes, under the name the template uses |
| `watch --http IP:PORT` | Also serve the document locally |
| `watch --ticks N` | Stop after N checks |

Use a project file with `run` and `preview` for a recurring build. See [Build a site from template and contents](site.md) and [Rendering standalone reports](report.md).

### Docs-dev and inspect

Use `docs-dev` to rebuild a guide on save or `inspect` to serve a fixed inventory. From the checkout root, choose a new session directory outside the sources:

```sh
regen docs-dev --source-root . --output /tmp/regen-docs --session docs-1
```

| Option | Meaning | Default |
| --- | --- | --- |
| `--source-root DIR` | The project with `docs/guide-pages.json` | Required |
| `--output NEW_DIR` | A new directory for this session | Required |
| `--session ID` | A name for this session | Required |
| `--resource-root DIR` | Where the page shell comes from | The source root |
| `--http IP:PORT` | Where to serve | A free port on `127.0.0.1` |
| `--evidence none\|complete` | `complete` adds source inspection: each version keeps its records privately and `editor_session` names its catalog | `none`: pages only |

Both commands print a JSON line with the `url` to open. Press Enter to stop serving. `regen inspect --root DIR --inventory FILE --layout regen-guide --session ID` serves an already generated guide exactly as listed in its inventory. See [Write a guide in Markdown](documentation.md).

## Diagram

Use `diagram` for both [editable exchange](diagrams.md#support-matrix) and rendering. Save the [order diagram](diagrams.md#write-a-diagram) as `orders.json` first.

```sh
regen diagram --input orders.json --output orders
```

| Option | Meaning |
| --- | --- |
| `--from regen\|mermaid\|plantuml` | Read a native JSON diagram (default) or a [supported text diagram](diagrams.md#exchange-diagrams) |
| `--from trace\|workload\|rollout\|repo-graph` | Generate a book from a trace, a workload or rollout review, or a repository graph. Rollout steps include the startup schedule and total float. |
| `--from requirements\|metrics\|measurement` | Generate requirement trace rows, a Sankey of source dispositions or a timing diagram of declared limits. See [input records](diagrams.md#generate-diagrams-from-traces-and-deployments). |
| `--depth summary\|steps\|structure\|full` | Choose generated views. The default `full` includes both step and structure details where available. |
| `--to html\|tikz\|cetz` | Write one offline page (default), or figure source and a preview document per view |
| `--to svg\|png` | Write one static vector image or bitmap per view (both included in the default build) |
| `--projection topology` | Export directed connections from a linked view to Mermaid or PlantUML. Check `diagram-exchange.json` for renamed IDs and omitted details. |
| `--to regen\|mermaid\|plantuml` | Write a complete diagram (`diagram-data.json`) or one view (`diagram.mmd` or `diagram.puml`) |
| `--view ID` | Open HTML on this view or export just this view; omit for `--to regen` |
| `--config FILE` | [Appearance, palette and starting view](diagram-styling.md) for rendering; excludes `--view` and source output |

The [24 native layouts](diagram-layouts.md#choose-a-layout) share one book format. Text export selects `portable-graph`, `flowchart`, `flat-state-machine`, `uml-class`, `sequence`, `er-diagram` or `sankey` from the chosen view. Only Mermaid supports Sankey quantities. Use `--projection topology` to discard them explicitly for PlantUML. The exchange report identifies the projection and UTF-8 byte ranges for text elements.

ReGen replaces the entire output directory on the next export. Export to a dedicated directory, copy `figure.tex` or `figure.typ` into the paper's tree, then edit that copy. See [Use a figure in a paper](diagrams.md#use-a-figure-in-a-paper).

## Exit codes

| Code | Meaning |
| --- | --- |
| 0 | Completed successfully |
| 2 | Invalid input or usage |
| 3 | Unsupported in this build or for these formats |
| 4 | A needed file was not declared, a measurement expectation failed, or a workload review found a mismatch or blocked route |
| 5 | A size or count limit was exceeded; see [Tuning size limits](agents/workload-size.md) |
| 6 | Cancelled |
| 7 | A host or provider failure |
| 8 | The output directory is in an old or uncertain state |

After exit 8, or whenever a message mentions recovery, run the command it prints (`regen recover --root DIR --output DIR --action observe --json`) and read the result before building into that directory again. The steps are in [installation and recovery](agents/installation.md).

## Builds

Install with `cargo install --locked regen-cli`, or build from a checkout with `cargo build --locked --release -p regen-cli`. Each uses its own lockfile. Both accept the same feature flags:

| You need | Build with |
| --- | --- |
| Format profiles, deployment and orchestration review (`workload`), diagram targets, graph viewer, site and guide builders, `mcp` | Default features |
| Local executable adapters (`executable-identity`, `executable-build`, `executable-assure`, `catalog`) | `--features executable` |
| Smallest binary, JSON only | `--no-default-features`; add individual features such as `--features toml`, `--features frontmatter`, or `--features workload` as needed |

A command that is not in your build says so and names the feature. See [Feature sets: choose a build](features.md) to compare builds.

### Ask the build what it offers

```sh
regen capabilities
```

Check `operations` for the command, MCP tool and required feature, `conversions` for direct pairs and `chains` for intermediate formats. An unavailable operation names the feature it needs.

```regen-diagram
{
  "format": "regen.diagram/1",
  "id": "ways-in",
  "title": "Commands, MCP tools and skills",
  "description": "Open One operation for the command and tool choices, or A skill for the five task guides.",
  "root": "ways",
  "views": [
    {
      "id": "ways",
      "title": "One operation, three ways in",
      "description": "A command and a tool call the same function. A skill tells an agent which to call and how to read the result.",
      "layout": {"kind":"architecture","direction":"right","groups":[{"id":"in","label":"Ways in"},{"id":"core","label":"The regen executable"},{"id":"out","label":"What comes back"}]},
      "size": "fit",
      "nodes": [
        {"id":"shell","label":"A command","technical":"regen convert …","group":"in","description":"Run a command from a shell, script or CI job. Use --output for files and --json for structured results.","data":{"kind":"component","role":"input"}},
        {"id":"mcp","label":"An MCP tool","technical":"regen mcp: 12 tools","group":"in","description":"An agent host can call capabilities, convert, rules, model, measure, measure_set, trace, requirement_set, map, source_index and workload. Tools return data without installing files.","data":{"kind":"component","role":"input"}},
        {"id":"skill","label":"A skill","technical":"skills/regen-*","group":"in","child":"skills","description":"A task guide names the operations, their order, how to read a record and what to report.","data":{"kind":"component","role":"external"}},
        {"id":"ops","label":"One operation","technical":"regen capabilities","group":"core","focal":true,"child":"operations","description":"Check the command and tool for an operation in this build, its formats, conversions and limits."},
        {"id":"record","label":"The same record","technical":"CLI and structuredContent","group":"out","description":"Compare the same view for the same input bytes, names and parameters. Tools usually return a summary by default. A refused operation returns the command’s failure document.","data":{"kind":"component","role":"store"}}
      ],
      "edges": [
        {"id":"shell-ops","from":"shell","to":"ops","label":"CALLS"},
        {"id":"mcp-ops","from":"mcp","to":"ops","label":"CALLS"},
        {"id":"skill-shell","from":"skill","to":"shell","label":"NAMES"},
        {"id":"skill-mcp","from":"skill","to":"mcp","label":"NAMES"},
        {"id":"ops-record","from":"ops","to":"record","label":"RETURNS"}
      ]
    },
    {
      "id": "operations",
      "title": "The operations",
      "description": "Select an operation for its command and tool. Use a command to install files.",
      "layout": {"kind":"architecture","direction":"down","groups":[{"id":"tool","label":"Command and tool","description":"Return a record; the tool installs nothing."},{"id":"write","label":"Command only","description":"Install files locally."}]},
      "size": "fit",
      "nodes": [
        {"id":"caps","label":"What this build offers","technical":"regen capabilities","group":"tool","description":"Tool regen_capabilities. The version, executable digest, compiled features, formats, conversions, limits and operations."},
        {"id":"convert","label":"Convert or normalize","technical":"regen convert | normalize","group":"tool","focal":true,"description":"Tool regen_convert. Set from and to to the same writable format to normalize."},
        {"id":"rules","label":"Rule tables and models","technical":"regen rules | model","group":"tool","description":"Tools regen_rules and regen_model. Look up or check conversion rules and format models."},
        {"id":"measure","label":"Measure","technical":"regen measure [--cases]","group":"tool","description":"Tools regen_measure and regen_measure_set. Count what one conversion or a set of up to 256 cases carried, kept and restored."},
        {"id":"trace","label":"Locate and trace elements","technical":"regen source-index | trace","group":"tool","description":"Tool regen_source_index locates nodes in source bytes. Tool regen_trace follows elements through one conversion or a chain of up to 15."},
        {"id":"imports","label":"Specifications and tool reports","technical":"regen requirement-set | map","group":"tool","description":"Tools regen_requirement_set and regen_map."},
        {"id":"roundtrip","label":"Round trip","technical":"regen roundtrip","group":"write","description":"Compare under the relation you choose and install both files and the verdict."},
        {"id":"pages","label":"Sites, reports, guides","technical":"regen run | render | documentation","group":"write","description":"Build pages from data and templates or from Markdown. Use regen preview or docs-dev to watch for changes."},
        {"id":"diagram","label":"Diagrams","technical":"regen diagram, regen gsn","group":"write","description":"Draw a diagram or trace linked assurance cases in one offline page."}
      ],
      "edges": []
    },
    {
      "id": "skills",
      "title": "Five skills",
      "description": "An arrow points to the skill that takes over a task.",
      "layout": {"kind":"architecture","direction":"right","groups":[{"id":"s","label":"skills/"}]},
      "size": "fit",
      "nodes": [
        {"id":"conv","label":"regen-convert","technical":"convert, measure, trace","group":"s","focal":true,"description":"Convert, normalize, measure and trace documents or follow a requirement across formats."},
        {"id":"docs","label":"regen-documentation","technical":"sites, reports, guides","group":"s","description":"Build sites, reports and Markdown guides. Pair a preview with the browser and editor extensions."},
        {"id":"adapter","label":"regen-adapter-engineering","technical":"providers, adapters","group":"s","description":"Implement or review a provider or adapter and measure it on a frozen set."},
        {"id":"verify","label":"regen-transformation-verification","technical":"round trip, coverage","group":"s","description":"Check a transformation, coverage, loss or round trip against independent expectations."},
        {"id":"diagrams","label":"regen-diagrams","technical":"diagram, gsn","group":"s","description":"Draw native diagrams, exchange Mermaid and PlantUML subsets, and trace linked assurance cases."}
      ],
      "edges": [
        {"id":"conv-adapter","from":"conv","to":"adapter","label":"NEW FORMAT"},
        {"id":"conv-verify","from":"conv","to":"verify","label":"TO EVIDENCE"},
        {"id":"docs-conv","from":"docs","to":"conv","label":"PAGE DATA"},
        {"id":"adapter-verify","from":"adapter","to":"verify"},
        {"id":"diagrams-docs","from":"diagrams","to":"docs","label":"EMBED"}
      ]
    }
  ]
}
```

## Give an agent the tools

Register the absolute path to your `regen` executable in the agent host. Include `--root` only to let the server read files under that directory. Otherwise, supply the bytes in each call.

```json
{
  "mcpServers": {
    "regen": {
      "command": "/absolute/path/to/regen",
      "args": ["mcp", "--root", "/absolute/path/to/project"]
    }
  }
}
```

Copy the [skills](agents/interfaces.md#skills) you need from `skills/` into your agent’s skill directory. A skill explains when to use a command or tool and how to interpret the result. The [operation table](agents/interfaces.md#operations) pairs commands with MCP tools.

### Work with local files

Use the CLI to install output, start a preview or [open a source in VSCodium](edit-from-browser.md). An MCP tool returns data to the host without writing files or starting a listener. With `--root`, you can pass `{"file":"input.json"}` to read `input.json` under that directory. Without it, send the file contents. See [MCP input files](agents/mcp.md) for accepted artifact forms.

### Hand evidence to a reviewer

Share the input, output and measurement record [from the same run](verify.md#hand-a-conversion-to-a-reviewer). Use the CLI to retain the original bytes. Include the command, executable version and comparison rule so the reviewer can distinguish a value match from a byte match.
