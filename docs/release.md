<!-- SPDX-License-Identifier: Apache-2.0 -->
# ReGen 2.0.0 release notes

These notes describe the 2.0.0 release. For the current commands and migration steps, see [ReGen 2.1](../CHANGELOG.md).

Install the `regen` command with `cargo install --locked regen-cli` using Rust 1.100.0 on a [supported system](start.md#install). `--locked` uses the dependency versions tested for this release.

For the [full build](start.md#install-a-prebuilt-executable), use `cargo binstall --locked regen-cli`, download the archive for your target or run `ghcr.io/critx-ai/regen:v2.0.0`.

Hosted checks run in a Linux x86_64 container with glibc 2.44, on Windows Server 2025 x64 build 26100 and on macOS 27 on Apple silicon. Before release, a maintainer runs the checks on Windows 11 x64 build 26200 or later, outside the hosted workflow.

## What 2.0.0 contains

- [Convert](convert.md) among JSON, YAML and TOML, or between JSON arrays and JSON Lines, or normalize a document within its default format. For JSON Lines and YAML, go through a JSON array. JSON Lines and TOML have no route: TOML needs a table at the root, not an array. Measure coverage or check a round trip: JSON via TOML, YAML or JSON Lines; YAML via JSON or TOML; TOML via YAML; JSON Lines via JSON. With `csv` enabled, ReGen also checks CSV via JSON Lines and JSON Lines via CSV. The default is the source relation: `json-values`, `yaml-values`, `toml-values`, `jsonl-values` or `csv-values`.
- [Convert CommonMark to HTML or back](convert.md) and trace an element's source and output bytes with `html-convert` enabled. CommonMark passes raw HTML and link destinations through without sanitizing them. If the Markdown is not yours, the result is not safe to open as a page.
- [Exchange an XML tree with JSON](agents/formats.md#xml-and-xhtml) or normalize XHTML with the non-default XML and XHTML features.
- [Trace a result to its source](trace.md) in the coverage explorer, from the whole chain down to a single value.
- [Convert CSV tables](formats.md#csv-tables) to JSON or JSON Lines without guessing column types.
- [Convert and check requirements](requirements.md) with the ReqIF, Sphinx-Needs and SysML v2 formats (text or API element arrays) with `reqif`, `rst`, `sysml` and `sysml-json`.
- Build sites, standalone reports and Markdown guides, or draw diagrams from JSON. Current examples: [Build a site from template and contents](site.md), [Rendering standalone reports](report.md), [Write a guide in Markdown](documentation.md) and [Draw and exchange diagrams](diagrams.md).
- The default MCP server has ten tools, including `regen_source_index` for locating nodes in the original source bytes. See [Command reference](reference.md#give-an-agent-the-tools) for the MCP server and five skills.
- [Import a specification](requirement-set.md) with its acceptance conditions or [import a tool report](report-mapping.md) with a mapping for its diagnostics.

Of these capabilities, two paths are supported: building and previewing a starter site or report, and checking a JSON round trip through TOML. For a site or report, use `regen init`, `regen run` and `regen preview`. For the round trip, `regen roundtrip --from json --via toml` checks whether the JSON values or the exact bytes come back. A pass shows that the conversion is reversible under the selected comparison. It does not tell you whether the TOML is what your application needs.

TOML documents, front matter, mappings and TOML configuration use the same nesting limit: at most 64 arrays and inline tables may be open at once. Deeper nesting returns `limit_exceeded`.

Enable `csv`, `frontmatter`, `html-convert`, `xml` and `xhtml` by name when installing with Cargo. `frontmatter` adds no format to the default build. Diagrams use the Triadic palette by default; the guide sets its own colors.

The default CLI lists `imports`, `site`, `watch`, `watch-http`, `documentation`, `yaml`, `toml`, `jsonl`, `markdown`, `diagram`, `mcp`, `highlight` and `fonts` in `regen capabilities`. CommonMark with YAML or TOML front matter is readable by default; `frontmatter` selects those parsers together for a minimal build.

## Included without full qualification

| Feature and status | What you need | What the result does not establish |
| --- | --- | --- |
| Specification imports (`regen requirement-set`): default, implemented for the documented examples | A Markdown table with `ID`, `Shall`, `Acceptance` and `Strength`. For a native requirements format, enable its format feature; supply missing fields with a mapping by native ID and the needs configuration for Sphinx-Needs. | That a mapping captures everything the specification states. |
| Tool report imports (`regen map`): default for Clippy and SARIF, implemented for the documented examples; JUnit XML needs `xml` | Supply the captured report and its TOML mapping. Bind each selected SARIF artifact URI, including byte-only locations. Rows keep reported state and coordinates; the record identifies the driver and line-break rule for each SARIF run with results. For JUnit, bind the stated files or map without positions. | That an omitted state is an open finding, or that the tool ran every test, examined every subject or reported every result. |
| MCP server and five skills: default CLI and source skills, implemented | An MCP host that starts `regen mcp`; to let the tools read files, add `--root` with an absolute directory (a relative root is refused). The five skill folders are under `skills/`. | Behaviour with every host or agent. Each tool returns its command's record. |
| YAML, TOML and JSON Lines conversion: default, implemented for named pairs | A file in the selected profile: JSON, YAML and TOML in either direction; JSON arrays to and from JSON Lines; or the same input and output profile. | Conformance for every input or conversion between arbitrary pairs. |
| JSON operations, format models and rules: default, implemented | A JSON document and the pointer or operation configuration; for models and rules, a profile or pair with a model or rule table. | That a selection is complete for the application or that a rule fired on a particular input. |
| Diagrams (`regen diagram`): default, implemented | A diagram source in the `regen.diagram/1` format. | A rendering verifies neither the data nor its interpretation. |
| Markdown guides (`regen run` with `kind: guide`, `regen documentation`, `docs-dev`): default, implemented | The source pages; for assembly, prepared inputs and a new output stage. For development, a session ID and a dedicated output directory. | Qualification of the API reference, every browser or every reading task. |
| CommonMark and HTML conversion: outside the default build | Enable `html-convert`; supply CommonMark or a UTF-8 HTML body fragment. | Raw HTML and link destinations pass through unsanitized. No GFM extensions, canonical HTML spelling, browser observation or general inverse. The reader differs from the pinned html5lib suite in 14 runs. With scripting off, `selectedcontent` cloning differs in webkit02 cases 45 to 48. See the [divergence list](../crates/regen-render/tests/upstream/html5lib/divergences.json). |
| Direct rendering, site composition and watching: default, implemented | A template and its declared data and resources, or a site configuration and its sources. `watch` needs the source files; `inspect` needs a complete generated inventory. | Behaviour of arbitrary templates, concurrent writers or remote deployments. |
| Expert builds, source identities, inventory verification and recovery: default, implemented | For a build, the plan and its declared inputs under an authorized root; for verification or recovery, the corresponding inventory or installation receipt. | An identity binds bytes; it does not approve the plan, establish authorship or prove filesystem safety. |
| CSV tables: outside the default build | Enable `csv`; supply a UTF-8 comma-separated table with unique, nonempty header names. | No header inference, other separators or typed columns. A byte round trip covers normalized CSV, not original quoting or line ends. ReGen writes cells beginning with `=`, `+`, `-`, `@`, a tab or a carriage return unchanged. A spreadsheet may evaluate them as formulas. Import them as text or neutralize them in the receiving tool; prefixing them here would change the data. |
| XML 1.0: outside the default build | Enable `xml`. Supply a UTF-8 document or the specified JSON tree. | The reader refuses an internal DTD subset and references to externally declared entities. ReGen's XML normal form is neither the original spelling nor W3C Canonical XML; a successful read establishes neither DTD nor schema validity. |
| XHTML: outside the default build | Enable `xhtml`. Supply XML with an XHTML `html` root. | No HTML repair, vocabulary validation, active-content sanitization or browser execution. |
| ReqIF 1.2: outside the default build | Enable `reqif`. Supply UTF-8 ReqIF XML and any mapping or loss policy the conversion requests. | No `.reqifz` support, general tool interoperability or validation of opaque content. |
| reStructuredText with Sphinx-Needs: outside the default build | Enable `rst`; supply the project's needs configuration for its directives and fields. | ReGen does not run Sphinx or expand includes. Preserving directive text does not validate it. |
| SysML v2 text: outside the default build | Enable `sysml`. Supply textual notation and any mapping the target requires. | Opaque members are not semantically validated. |
| SysML v2 API element arrays: outside the default build | Enable `sysml-json`. Supply an element array, not a requirements view or a paginated API response. | A generated array is ReGen's element form of a requirements view. ReGen reads it back; no SysML v2 tool is established to read it as the same model. |
| Measurement, comparison, timing and trace records: default commands | Supply a supported format pair, or candidate bytes and element lists for unreadable formats. An explorer needs `diagram`. | Record shapes may change between releases. No independent verification of supplied lists or proof of domain equivalence. |
| Graph, CommonMark and front matter: implemented for named profiles | The default build reads CommonMark, including YAML or TOML front matter. Add `graph` for `regen graph`; on a minimal build, `frontmatter` selects the three parser features together. A graph view needs a supplied graph. | A rendered graph does not verify the evidence it shows. Named grammar cases do not establish conformance for all inputs. |
| Executable adapters and native asset engines: optional | For CLI workers, enable `executable` and register the worker and its runtime files on the selected host. To embed the native asset engines, enable `native` on the `regen-assets` 2.0.0 registry dependency (Rust 1.100.0). | No automatic engine installation, general sandbox guarantee or engine-owner qualification. |
| Browser observation adapter: integration unavailable with the executable host | It requires Node, a pinned Chromium runtime and a host that admits environment-bound workers. | The host refuses this adapter's descriptor. No supported browser observation run is claimed. |
| Database and state integrations, logo and diagram studios: implemented for selected examples | Embed the library with the store or model you need: `regen-host` features `sqlite` or `yaml`, `regen-db` features `common-relational` or `source-extraction`, `regen-state` features `four-part` or `diagram-palette`. Interactive studio use needs the prepared model bundle and a browser. | No general database interoperability, authenticated service qualification or native/WebAssembly parity outside the checked cases. |
| Managed documentation editing: bounded local observation | A documentation-enabled build, original sources, an editor and its local integration. | No guarantee of desktop URI delivery, browser/OS interoperability or accessibility for every reader. |
| Full API documentation: optional local assembly | The pinned Rust toolchain and dependencies, and a case-sensitive output filesystem. | A guide build alone does not verify the full API assembly or a hosted reference. |
| Full CLI: release archives and `linux/amd64` image | The native suite runs the CLI tests with all features on the three systems. Release checks exercise each unpacked executable and run the Linux archive's executable in the image. | These checks do not qualify other images or every optional feature in isolation. |
| Other Cargo feature combinations: not qualified as a group | Choose a [named build](agents/features.md#named-builds) or select its features on the target you intend to use. | A tested build does not qualify every subset of its features. |

For features outside the default build and for specification and tool report imports, ReGen reads its own inputs and outputs. A measurement or round trip is not an independent oracle and establishes no interoperability with another tool. Record shapes may change between releases. For a worked requirements conversion, see [Convert and check requirements](requirements.md). The [qualification register](agents/qualification.md#deferred-qualification) lists the remaining populations and when to test them.

The Linux **Audit locked dependencies** step in **Native suite checks** uses cargo-deny 0.22.0 for bans, licenses and sources in the locked dependency graph, and cargo-audit for advisories.

## Check your local build

After building the default CLI, run `python3 scripts/native_ci.py smoke --profile default --binary target/release/regen` (on Windows use `target/release/regen.exe`). The result names the version, input identity and workflows exercised.

Before tagging a 2.0.x patch, put the full build of the published 2.0.0 on `PATH`, from its full release archive or `cargo install --locked regen-cli --version 2.0.0 --all-features`. From the checkout root, run:

```sh
cargo build --locked --release -p regen-cli --all-features
python3 ci/compare-conversions.py "$PWD/target/release/regen" > comparison.tsv
```

The comparison passes when it exits 0 and every row reads `passed`. A `failed` row holds the release.

```regen-diagram
{
  "format": "regen.diagram/1",
  "id": "release-path",
  "title": "Check a local build",
  "description": "Select a step for what it produces.",
  "root": "path",
  "views": [
    {
      "id": "path",
      "title": "From source to a checked binary",
      "description": "Select a step for what it produces and the command behind it.",
      "layout": {"kind":"architecture","direction":"right","groups":[{"id":"prepare","label":"Build"},{"id":"check","label":"Check"}]},
      "size": "fit",
      "nodes": [
        {"id":"source","label":"Workspace sources","technical":"Cargo.lock","group":"prepare","data":{"kind":"component","role":"input"}},
        {"id":"binary","label":"Native executable","technical":"cargo build --release","group":"prepare","focal":true,"data":{"kind":"component","role":"store"}},
        {"id":"smoke","label":"CLI smoke","technical":"native_ci.py smoke","group":"check"},
        {"id":"diagrams","label":"Diagram examples","technical":"diagram_smoke.py","group":"check"}
      ],
      "edges": [
        {"id":"source-binary","from":"source","to":"binary"},
        {"id":"binary-smoke","from":"binary","to":"smoke"},
        {"id":"binary-diagrams","from":"binary","to":"diagrams"}
      ]
    }
  ]
}
```

[Build checks](agents/qualification.md#build-checks) lists the commands and expected output.
