<!-- SPDX-License-Identifier: Apache-2.0 -->
# Feature sets and builds

> **Agent track.** Exact contracts for coding agents and integrators. To get ReGen running, read [Install ReGen and convert a file](../start.md).

**Use this page to:** choose the features of a `regen` build or of a library crate, and see what each one links.

Read from each crate's `Cargo.toml`. Package counts are the normal-edge closure on Linux x86_64, the `regen-cli` package included: `cargo tree --offline --locked -e normal -p regen-cli --prefix none --no-dedupe`, unique lines. Which crate owns which interface: [Crates and interfaces](crates.md).

## Named builds

Start with `cargo install --locked regen-cli` to install `regen`, or `cargo build --locked --release -p regen-cli` to build from a checkout. Both use the dependency versions tested for this release and accept the feature flags below.

The release archives and linux/amd64 image contain the full build.

| Build | Flags | Commands | Packages |
| --- | --- | --- | --- |
| Default | None | Site and report workflows, documentation, JSON/YAML/TOML conversion, measurement, imports and MCP. The requirements formats need additional features. | 153 |
| Full | `--all-features` | Every CLI feature | 153 |
| Minimal | `--no-default-features` | The JSON operations, `normalize`, `convert`, `measure`, `rules` and `model` for JSON, the expert commands | 29 |
| Conversion only | `--no-default-features --features yaml,toml,jsonl` | JSON, YAML and TOML in either direction; JSON Lines to and from JSON arrays; `roundtrip` for declared inverses | 54 |
| Documentation tools | `--no-default-features --features documentation` | `docs-dev`, `documentation`, `inspect`, and with them `site`, `render`, `run`, `preview`, `watch`, `diagram` and TOML | 137 |
| With executable adapters | `--features executable` | Default, with `executable-build`, `executable-identity`, `executable-assure`, `catalog` | 153 |
| With graphs | `--features graph` | Default, with `regen graph` | 153 |
| With front matter | `--features frontmatter` | Selects the Markdown, YAML and TOML parsers together (already in the default build) | 153 |
| With CSV tables | `--features csv` | Header-bearing CSV, conversion to JSON or JSON Lines, and JSON Lines to CSV | 153 |
| With CommonMark and HTML conversion | `--features html-convert` | Convert between Markdown and the supported HTML fragment profile. | 153 |
| With XML and XHTML | `--features xhtml` | Exchange XML with JSON and read XHTML. Use `xml` for XML alone, including JUnit report mappings. | 153 |
| With the requirements formats | `--features reqif,rst,sysml-json` | Default, with the formats `reqif`, `rst`, `rst-needs`, `needs-json`, `sysml`, `sysml-json` and their conversions; `regen capabilities` lists them | 153 |

- A command whose feature is missing refuses before any file is read, exit 3, and names what to add (*observed* on a default build): `regen: graph_unavailable: graph requires an explicitly graph-enabled regen binary; rebuild regen-cli with --features graph`. Codes: [feature selection](cli.md#feature-selection).
- Features are additive. Nothing is acquired at run time: rebuild to change what a binary can do.
- No addition to the default build in this table adds a package. `mcp`, in the default build, and `executable` select no dependency: the MCP protocol is written over `serde_json` and the standard library. `graph` and the requirements features select packages the default build already links.

## What each feature selects

```regen-diagram
{
  "format": "regen.diagram/1",
  "id": "feature-map",
  "title": "Features of the regen executable",
  "description": "Select a feature to read what it adds, then open its view.",
  "root": "default",
  "views": [
    {
      "id": "default",
      "title": "What the default regen build selects",
      "description": "An arrow reads selects. JSON, the JSON operations and the editor catalog are in every build.",
      "layout": {"kind":"architecture","direction":"down"},
      "size": "fit",
      "nodes": [
        {"id":"default","label":"default","technical":"cargo build -p regen-cli","focal":true,"description":"The default build selects site, watch-http, documentation, yaml, toml, jsonl, imports and mcp. Together they link 153 packages; a build with none of them links 29."},
        {"id":"documentation","label":"documentation","technical":"docs-dev, documentation","child":"documentation","description":"The Markdown adapter, diagram, highlight, fonts, fenced figures and the development service. Open for the rendering features."},
        {"id":"watch-http","label":"watch-http, watch","technical":"preview, inspect, watch --http","child":"preview","description":"The loopback HTTP server over the watch loop."},
        {"id":"site","label":"site","technical":"render, site, run","child":"rendering","description":"Templates and site composition from regen-render."},
        {"id":"yaml","label":"yaml","technical":"the yaml format","child":"formats","description":""},
        {"id":"toml","label":"toml","technical":"the toml format","child":"formats","description":"The toml format; JSON to and from TOML; with yaml, TOML to and from YAML."},
        {"id":"jsonl","label":"jsonl","technical":"the jsonl format","child":"formats","description":""},
        {"id":"imports","label":"imports, markdown","technical":"requirement-set, map","description":"Specification and report imports. Selects Markdown, TOML, YAML and JSON Lines."},
        {"id":"outside","label":"Outside the default","technical":"executable, graph, …","child":"optional","data":{"kind":"component","role":"optional"},"description":"Enable the features you need by name, including graph, the requirements formats, csv, frontmatter, html-convert, xml and xhtml."}
      ],
      "edges": [
        {"id":"d-documentation","from":"default","to":"documentation","relation":"dependency"},
        {"id":"d-watch-http","from":"default","to":"watch-http","relation":"dependency"},
        {"id":"d-imports","from":"default","to":"imports","relation":"dependency"},
        {"id":"d-site","from":"default","to":"site","relation":"dependency"},
        {"id":"d-yaml","from":"default","to":"yaml","relation":"dependency"},
        {"id":"d-toml","from":"default","to":"toml","relation":"dependency"},
        {"id":"d-jsonl","from":"default","to":"jsonl","relation":"dependency"}
      ]
    },
    {
      "id": "documentation",
      "title": "What documentation selects",
      "description": "The largest feature: 137 packages on its own.",
      "layout": {"kind":"architecture","direction":"down"},
      "size": "fit",
      "nodes": [
        {"id":"documentation","label":"documentation","technical":"regen-cli","focal":true,"description":"regen docs-dev and regen documentation."},
        {"id":"site","label":"site","technical":"regen-cli","child":"rendering","description":"The guide is composed by the site renderer."},
        {"id":"diagram","label":"diagram, highlight, fonts","technical":"regen-cli","child":"rendering","description":"Diagram fences, the showcase and the coverage explorer; highlight styles fenced code and fonts supplies the Terminess subset."},
        {"id":"watch-http","label":"watch-http","technical":"regen-cli","child":"preview","description":"The development service answers over loopback HTTP."},
        {"id":"toml","label":"toml","technical":"regen-cli","child":"formats","description":"The showcase on the first page runs a JSON to TOML conversion."},
        {"id":"exploration","label":"exploration","technical":"regen-render","description":"regen-exploration fences."},
        {"id":"editor","label":"editor","technical":"regen-dev","description":"The private editor catalog. regen-cli selects it in every build."},
        {"id":"cmark","label":"pulldown-cmark","technical":"0.13.6","data":{"kind":"component","role":"external"},"description":"The Markdown parser of the documentation adapter. The adapter is separate from the commonmark format of regen-formats, which the markdown feature selects."}
      ],
      "edges": [
        {"id":"doc-site","from":"documentation","to":"site","relation":"dependency"},
        {"id":"doc-diagram","from":"documentation","to":"diagram","relation":"dependency"},
        {"id":"doc-watch","from":"documentation","to":"watch-http","relation":"dependency"},
        {"id":"doc-toml","from":"documentation","to":"toml","relation":"dependency"},
        {"id":"doc-exploration","from":"documentation","to":"exploration","relation":"dependency"},
        {"id":"doc-editor","from":"documentation","to":"editor","relation":"dependency"},
        {"id":"doc-cmark","from":"documentation","to":"cmark","relation":"dependency"}
      ]
    },
    {
      "id": "preview",
      "title": "What watch-http selects",
      "description": "watch alone rebuilds without a server; watch-http adds the loopback listener.",
      "layout": {"kind":"architecture","direction":"down"},
      "size": "fit",
      "nodes": [
        {"id":"watch-http","label":"watch-http","technical":"regen-cli","focal":true,"description":"regen preview, regen inspect and watch --http."},
        {"id":"watch","label":"watch","technical":"regen-cli","description":"regen watch: rebuild one document when a named file changes."},
        {"id":"site","label":"site","technical":"regen-cli","child":"rendering","description":"The watch loop rebuilds through the site renderer."},
        {"id":"refresh","label":"refresh","technical":"regen-dev","description":"The built-in client for a disposable page. No runtime."},
        {"id":"http","label":"http","technical":"regen-dev","description":"The HTTP/1 loopback transport."},
        {"id":"inspection","label":"inspection","technical":"regen-dev","description":"Loaders for a complete byte inventory, for regen inspect."},
        {"id":"runtime","label":"axum, hyper, tokio","technical":"0.8.9, 1.11.0, 1.54.1","data":{"kind":"component","role":"external"},"description":"Exact pins, default features off. regen-cli also names tokio itself with rt, net and time."}
      ],
      "edges": [
        {"id":"wh-watch","from":"watch-http","to":"watch","relation":"dependency"},
        {"id":"wh-http","from":"watch-http","to":"http","relation":"dependency"},
        {"id":"wh-inspection","from":"watch-http","to":"inspection","relation":"dependency"},
        {"id":"watch-site","from":"watch","to":"site","relation":"dependency"},
        {"id":"watch-refresh","from":"watch","to":"refresh","relation":"dependency"},
        {"id":"http-runtime","from":"http","to":"runtime","relation":"dependency"}
      ]
    },
    {
      "id": "rendering",
      "title": "What the rendering features select",
      "description": "Features of regen-render. The regen-cli features site, graph and diagram each select the one of the same name.",
      "layout": {"kind":"architecture","direction":"down"},
      "size": "fit",
      "nodes": [
        {"id":"site","label":"site","technical":"regen-render","focal":true,"description":"Routes, languages and composition. Also selects the package url 2.5.9."},
        {"id":"diagram","label":"diagram","technical":"regen-render","description":"Diagram books, the showcase and the coverage explorer."},
        {"id":"graph","label":"graph","technical":"regen-render","description":"Graph presentation. Outside the default build."},
        {"id":"exploration","label":"exploration","technical":"regen-render","description":"Guided stories. Selected by documentation. Also selects the package url 2.5.9."},
        {"id":"tera","label":"tera","technical":"regen-render","description":"Templates."},
        {"id":"html","label":"html","technical":"regen-render","description":"The HTML parser for site, graph, diagram and exploration."},
        {"id":"vtera","label":"regen-vendor-tera","technical":"1.20.1-regen.2","data":{"kind":"component","role":"external"},"description":"The vendored Tera with its pest parser crates, default features off."},
        {"id":"vhtml","label":"regen-vendor-html5ever","technical":"0.40.1-regen.1","data":{"kind":"component","role":"external"},"description":"The vendored html5ever with markup5ever."}
      ],
      "edges": [
        {"id":"site-tera","from":"site","to":"tera","relation":"dependency"},
        {"id":"site-html","from":"site","to":"html","relation":"dependency"},
        {"id":"diagram-html","from":"diagram","to":"html","relation":"dependency"},
        {"id":"graph-html","from":"graph","to":"html","relation":"dependency"},
        {"id":"exploration-html","from":"exploration","to":"html","relation":"dependency"},
        {"id":"tera-vtera","from":"tera","to":"vtera","relation":"dependency"},
        {"id":"html-vhtml","from":"html","to":"vhtml","relation":"dependency"}
      ]
    },
    {
      "id": "formats",
      "title": "What the format features select",
      "description": "Features of regen-formats. Each regen-cli format feature selects the one of the same name.",
      "layout": {"kind":"architecture","direction":"down"},
      "size": "fit",
      "nodes": [
        {"id":"frontmatter","label":"frontmatter","technical":"yaml-frontmatter, toml-frontmatter","description":"Available when Markdown and the corresponding metadata parser are selected, including in the default build."},
        {"id":"markdown","label":"markdown","technical":"commonmark","description":"Included through imports in the default build."},
        {"id":"yaml","label":"yaml","technical":"yaml","description":""},
        {"id":"toml","label":"toml","technical":"toml","description":""},
        {"id":"jsonl","label":"jsonl","technical":"jsonl","description":""},
        {"id":"json","label":"json","technical":"in every regen build","focal":true,"description":"Strict JSON, the provider, the rule tables, the format models and the metrics. It adds no package."},
        {"id":"cmark","label":"pulldown-cmark","technical":"0.13.6","data":{"kind":"component","role":"external"},"description":""},
        {"id":"yamlforks","label":"Two vendored YAML crates","technical":"granit-parser, serde-saphyr","data":{"kind":"component","role":"external"},"description":"regen-vendor-granit-parser 2.0.0-regen.2 and regen-vendor-serde-saphyr 2.0.0-regen.1."},
        {"id":"tomlcrates","label":"toml, toml_edit","technical":"1.1.8, 0.24.1","data":{"kind":"component","role":"external"},"description":""}
      ],
      "edges": [
        {"id":"fm-markdown","from":"frontmatter","to":"markdown","relation":"dependency"},
        {"id":"fm-yaml","from":"frontmatter","to":"yaml","relation":"dependency"},
        {"id":"fm-toml","from":"frontmatter","to":"toml","relation":"dependency"},
        {"id":"markdown-json","from":"markdown","to":"json","relation":"dependency"},
        {"id":"yaml-json","from":"yaml","to":"json","relation":"dependency"},
        {"id":"toml-json","from":"toml","to":"json","relation":"dependency"},
        {"id":"jsonl-json","from":"jsonl","to":"json","relation":"dependency"},
        {"id":"markdown-cmark","from":"markdown","to":"cmark","relation":"dependency"},
        {"id":"yaml-forks","from":"yaml","to":"yamlforks","relation":"dependency"},
        {"id":"toml-crates","from":"toml","to":"tomlcrates","relation":"dependency"}
      ]
    },
    {
      "id": "requirements",
      "title": "The requirements format features",
      "description": "Requirements features of regen-formats. The regen-cli features reqif, rst, sysml and sysml-json select the format features of the same name.",
      "layout": {"kind":"architecture","direction":"down"},
      "size": "fit",
      "nodes": [
        {"id":"reqif","label":"reqif","technical":"ReqIF 1.2","description":""},
        {"id":"rst","label":"rst","technical":"reStructuredText, needs.json","description":"reStructuredText with Sphinx-Needs directives and the needs exchange file."},
        {"id":"sysml","label":"sysml","technical":"SysML v2 textual notation","description":""},
        {"id":"requirements","label":"requirements","technical":"the shared view","focal":true,"description":"Items, links and documents that each requirements format reads into."},
        {"id":"toml","label":"toml","technical":"regen-formats","child":"formats","description":"rst selects toml as well."},
        {"id":"json","label":"json","technical":"regen-formats","child":"formats","description":""}
      ],
      "edges": [
        {"id":"reqif-requirements","from":"reqif","to":"requirements","relation":"dependency"},
        {"id":"rst-requirements","from":"rst","to":"requirements","relation":"dependency"},
        {"id":"sysml-requirements","from":"sysml","to":"requirements","relation":"dependency"},
        {"id":"rst-toml","from":"rst","to":"toml","relation":"dependency"},
        {"id":"requirements-json","from":"requirements","to":"json","relation":"dependency"}
      ]
    },
    {
      "id": "optional",
      "title": "Features outside the default build",
      "description": "Add each by name: cargo build --locked -p regen-cli --features NAME.",
      "layout": {"kind":"architecture","direction":"down"},
      "size": "fit",
      "nodes": [
        {"id":"executable","label":"executable","technical":"executable-build, executable-assure","description":"Explicit local executable adapters. It selects regen-build's executable feature and adds no package."},
        {"id":"graph","label":"graph","technical":"regen graph","child":"rendering","description":"Selects regen-render's graph feature."},
        {"id":"requirements","label":"reqif, rst, sysml, sysml-json","technical":"requirements formats","child":"requirements","description":"Four optional features. Each selects the regen-formats feature of the same name."},
        {"id":"buildexec","label":"executable","technical":"regen-build","description":"The registration and framed transport of a local worker process."}
      ],
      "edges": [
        {"id":"executable-build","from":"executable","to":"buildexec","relation":"dependency"}
      ]
    }
  ]
}
```

## The regen executable

`crates/regen-cli/Cargo.toml`. In every build: `regen-core`, `regen-formats` with `json`, `regen-build` with `json`, `regen-dev` with `editor`.

| Feature | Selects | Adds |
| --- | --- | --- |
| `default` | `site`, `watch-http`, `documentation`, `yaml`, `toml`, `jsonl`, `mcp`, `imports` | The product build |
| `imports` | `ctrlc`, `markdown`, `toml`, `yaml`, `jsonl`, `regen-formats/requirement-set` and `regen-formats/report-map` | `requirement-set`, `map` |
| `jsonl` | `regen-formats/jsonl` | JSON Lines to and from a JSON array |
| `yaml` | `regen-formats/yaml`, `regen-render/yaml` with `site` | JSON to and from YAML; with `toml`, YAML to and from TOML; YAML site data |
| `toml` | `regen-formats/toml`, `regen-render/toml` with `site` | JSON to and from TOML; with `yaml`, TOML to and from YAML; TOML site data and include data |
| `markdown` | `regen-formats/markdown` | The `commonmark` format |
| `html-convert` | `markdown`, `regen-render/html-convert`, `regen-formats/html-convert` | Measured CommonMark and HTML conversions |
| `frontmatter` | `regen-formats/frontmatter` | `yaml-frontmatter`, `toml-frontmatter` |
| `csv` | `jsonl`, `regen-formats/csv` | The `csv` table format |
| `xml` | `regen-formats/xml` | XML 1.0 and its checked JSON tree |
| `xhtml` | `xml`, `regen-formats/xhtml` | XML with an XHTML root and named entities |
| `reqif` | `regen-formats/reqif` | The `reqif` format |
| `rst` | `regen-formats/rst` | The `rst`, `rst-needs` and `needs-json` formats |
| `sysml-json` | `sysml`, `regen-formats/sysml-json` | SysML API element arrays and textual requirements |
| `sysml` | `regen-formats/sysml` | The `sysml` format |
| `site` | `regen-render` with `site` | `render`, `site`, `run`, `site-descriptor`, `site-build` |
| `graph` | `regen-render` with `graph` | `graph` |
| `diagram` | `regen-render` with `diagram` | `diagram`; `measure --explore` |
| `watch` | `site`, `regen-dev/refresh` | `watch` |
| `watch-http` | `watch`, `regen-dev/http`, `regen-dev/inspection`, `tokio` | `watch --http`, `preview`, `inspect` |
| `highlight` | `regen-render/highlight` | Syntax classes for fenced code and the shared token stylesheet |
| `fonts` | `regen-render/fonts` | The Terminess subset and its `@font-face` rules |
| `documentation` | `site`, `diagram`, `toml`, `highlight`, `fonts`, `watch-http`, `regen-render/exploration`, `regen-render/terms`, `regen-render/review`, `regen-dev/editor`, `pulldown-cmark`, `toml` | `docs-dev`, `documentation` |
| `executable` | `regen-build/executable` | `executable-build`, `executable-identity`, `executable-assure`, `catalog` |
| `mcp` | Nothing | `regen mcp`: ten tools, in the default build |

## regen-formats

`crates/regen-formats/Cargo.toml`. No default feature. One row for each format; a new format adds a row here and in [profiles](formats.md#profiles).

| Feature | Selects | Adds | State |
| --- | --- | --- | --- |
| `default` | Nothing | No additional features | Implemented |
| `json` | Nothing | Strict JSON, the provider, `rules`, `model`, `measure` | Implemented |
| `jsonl` | `json` | JSON Lines | Implemented |
| `yaml` | `json`, the vendored `granit-parser` and `serde-saphyr` | YAML 1.2 core, string keys | Implemented |
| `toml` | `json`, `toml`, `toml_edit`, `toml_parser` | TOML 1.1 | Implemented |
| `markdown` | `json`, `pulldown-cmark` | CommonMark 0.31.2 | Implemented |
| `html-convert` | `markdown`; the embedding supplies the HTML reader | CommonMark and body-fragment conversions | Implemented |
| `frontmatter` | `markdown`, `yaml`, `toml` | YAML or TOML metadata with a CommonMark body | Implemented |
| `csv` | `jsonl` | UTF-8 comma-separated tables with a header | Implemented |
| `xml` | `json` | XML with namespaces; no external resolver | Implemented |
| `xhtml` | `xml` | XHTML root check and built-in named character entities | Implemented |
| `requirements` | `json` | The shared requirements view | Implemented |
| `reqif` | `requirements` | ReqIF 1.2 | Implemented |
| `rst` | `requirements`, `toml` | reStructuredText, with Sphinx-Needs directives, and `needs.json` | Implemented |
| `sysml-json` | `sysml` | Systems Modeling API element arrays | Implemented |
| `sysml` | `requirements` | SysML v2 textual notation | Implemented |
| `requirement-set` | `requirements`, `markdown` | Specification imports | Implemented |
| `report-map` | `toml`, `yaml`, `jsonl` | Tool report mappings | Implemented |

`Profile::available()` in [`lib.rs`](../../crates/regen-formats/src/lib.rs) answers for each profile; with its feature each requirements profile is available. `regen-cli` passes the features through as `reqif`, `rst`, `sysml` and `sysml-json`, outside the default build. What each reads and writes: [Requirements formats](formats.md#requirements-formats).

## regen-build

`crates/regen-build/Cargo.toml`. No default feature: the registry, evaluator, staging, installation and assurance need no parser.

| Feature | Selects | Adds |
| --- | --- | --- |
| `default` | Nothing | No additional features |
| `json` | `regen-formats/json` | `baseline`, `json`, `operations`, `text`, `wire`, `verification`: the JSON provider, the seven operations, the JSON plan decoder |
| `executable` | Nothing | `executable`: registration and framed transport of a local worker |

## regen-render

`crates/regen-render/Cargo.toml`. No default feature: `encode`, `syntax` and the provider's `Context` profile need none.

| Feature | Selects | Adds |
| --- | --- | --- |
| `default` | Nothing | No additional features |
| `html` | The vendored `html5ever` | `html` |
| `tera` | The vendored `tera` | `template`; with `html` also `template_measure` |
| `site` | `html`, `tera`, `url` | `site` |
| `graph` | `html` | `graph` |
| `diagram` | `html` | `diagram`, `showcase`, `explorer`, `viewport` |
| `exploration` | `html`, `url` | `exploration`, `viewport` |
| `html-convert` | `html`, `regen-formats/html-convert`, `pulldown-cmark` | The native body-fragment reader and checked Markdown inverse |
| `toml` | `regen-formats/toml` | TOML site data |
| `yaml` | `regen-formats/yaml` | YAML site data |
| `highlight` | Nothing | Syntax classes and their shared stylesheet |
| `fonts` | Nothing | Terminess font resources and CSS |
| `terms` | Nothing | `terms`: the `regen.glossary/1` format, its matcher, the glossary page and the term component ([Glossaries and term help](glossary.md)) |
| `review` | `pulldown-cmark` | [Review page and studio templates](../../crates/regen-render/README.md#review-pages) |

## regen-dev

`crates/regen-dev/Cargo.toml`. No default feature: capture, watch, the in-memory view and the directory publisher need none.

| Feature | Selects | Adds |
| --- | --- | --- |
| `default` | Nothing | No additional features |
| `refresh` | Nothing | The client for a disposable page |
| `http` | `axum`, `hyper`, `hyper-util`, `tokio` | `http`, `service_run`: the loopback HTTP/1 transport |
| `inspection` | `regen-formats/json` | `service_inventory` |
| `editor` | `regen-formats/json` | `editor` |
| `ordinary` | `regen-build/json`, `regen-formats/json` | `ordinary`: a runnable JSON consumer |

## regen-state

`crates/regen-state/Cargo.toml`. The one library with a default feature. Workspace dependents take it with `default-features = false`.

| Feature | Selects | Adds |
| --- | --- | --- |
| `default` | `builtin-model-wasm` | The built-in WebAssembly model interface |
| `builtin-model-wasm` (default) | Nothing | On `wasm32` targets, the module that exports the model interface |
| `model-capacity-large` | Nothing | The large capacity profile as the compiled one |
| `browser-host` | Nothing | The JavaScript transport sources as bytes, on native targets |
| `four-part` | `regen-render` with `tera` and `html` | The `four_part` model and its projection |
| `diagram-palette` | `regen-render` with `diagram` | The `diagram_palette` model |

## regen-host

`crates/regen-host/Cargo.toml`. No default feature: memory and JSON file stores need none.

| Feature | Selects | Adds |
| --- | --- | --- |
| `default` | Nothing | No additional features |
| `yaml` | `regen-formats/yaml`, the vendored `serde-saphyr` | YAML as a file store format |
| `sqlite` | `rusqlite`, bundled | `sqlite` |

## Extensions

No default feature in either crate.

| Crate | Feature | Selects | Adds |
| --- | --- | --- | --- |
| `regen-assets` | `default` | Nothing | No additional features |
| `regen-assets` (Rust 1.100.0) | `native` | `regen-build` with `executable` | `native`: the engine host for pinned esbuild and Dart Sass workers |
| `regen-db` | `default` | Nothing | No additional features |
| `regen-db` | `common-relational` | Nothing | The common relational profile |
| `regen-db` | `source-extraction` | `regen-formats` | `provider::SourceExtractor` |

## regen-core

| Feature | Selects | Adds |
| --- | --- | --- |
| `default` | Nothing | No additional features |

## regen-allocation-tests

| Feature | Selects | Adds |
| --- | --- | --- |
| `graph` | `regen-render/graph` | Graph allocation tests |

## Check a selection

```sh
cargo tree --offline --locked -e features -p regen-cli
cargo tree --offline --locked -e normal -p regen-cli --no-default-features --features yaml,toml,jsonl
cargo metadata --offline --locked --format-version 1 --no-deps
```

The first prints which feature of which package selects which; the second the packages of one build; the third every package's feature table as JSON. None of them builds anything.
