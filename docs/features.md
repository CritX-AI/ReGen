<!-- SPDX-License-Identifier: Apache-2.0 -->
# Feature sets: choose a build

A `regen` build contains what its Cargo features select, nothing more. The default build includes sites, reports, guide builds and round trips over declared pairs; a smaller build is one flag away, and anything outside the default is added at build time. Open a build to see its features; select a feature for the commands it adds.

Enable `html-convert` for measured CommonMark and HTML conversions. This feature selects the native Markdown writer and HTML reader; it is not required to render a guide.

The [full build](start.md#install-a-prebuilt-executable) in the release archives and container includes every CLI feature.

```regen-diagram
{
  "format": "regen.diagram/1",
  "id": "feature-sets",
  "title": "Feature sets of the regen executable",
  "description": "Select a build for its size; open it for its features.",
  "root": "builds",
  "views": [
    {
      "id": "builds",
      "title": "Five build choices",
      "description": "An arrow points to a build that contains the other. Open a build to see its features; select a feature for what it adds.",
      "layout": {"kind":"architecture","direction":"right","groups":[{"id":"small","label":"Smaller builds"},{"id":"default","label":"Default"},{"id":"large","label":"Additions"}]},
      "size": "fit",
      "nodes": [
        {"id":"default","label":"Default","technical":"no flags","child":"default","description":"153 packages. Sites, reports, imports, guides and regen mcp: cargo build --locked --release -p regen-cli","group":"default","focal":true},
        {"id":"minimal","label":"Minimal","technical":"--no-default-features","child":"minimal","description":"29 packages. JSON only, with the reshaping and expert commands.","group":"small"},
        {"id":"conversion","label":"Conversion only","technical":"--no-default-features --features yaml,toml,jsonl","child":"conversion","description":"54 packages. JSON, YAML and TOML convert in either direction, as do JSON Lines and JSON arrays. Use roundtrip for pairs with a declared inverse.","group":"small"},
        {"id":"docs","label":"Documentation tools","technical":"--no-default-features --features documentation","child":"docs","description":"137 packages. docs-dev, documentation, inspect and with them site, render, run, preview, watch, diagram and TOML.","group":"small"},
        {"id":"more","label":"Additions","technical":"--features …","child":"more","description":"Each adds to the default build without a new package.","group":"large"}
      ],
      "edges": [
        {"id":"minimal-conversion","from":"minimal","to":"conversion"},
        {"id":"conversion-default","from":"conversion","to":"default","label":"CONTAINED IN"},
        {"id":"docs-default","from":"docs","to":"default"},
        {"id":"default-more","from":"default","to":"more"}
      ]
    },
    {
      "id": "default",
      "title": "Default: no flags",
      "description": "153 packages. Sites, reports, imports, guides and regen mcp: cargo build --locked --release -p regen-cli An arrow reads selects.",
      "layout": {"kind":"architecture","direction":"down","groups":[{"id":"formats","label":"Formats"},{"id":"pages","label":"Pages and figures"},{"id":"run","label":"Serve and extend"}]},
      "size": "fit",
      "nodes": [
        {"id":"json","label":"json","technical":"always","description":"Strict JSON with exact numbers: normalize, convert, measure, rules and model for JSON, select, extract-text and the reshaping commands. Every build has it.","group":"formats"},
        {"id":"yaml","label":"yaml","technical":"YAML 1.2 core","description":"The yaml format; JSON to and from YAML; with toml, YAML to and from TOML.","group":"formats"},
        {"id":"toml","label":"toml","technical":"TOML 1.1","description":"The toml format; JSON to and from TOML; with yaml, TOML to and from YAML.","group":"formats"},
        {"id":"jsonl","label":"jsonl","technical":"JSON Lines","description":"The jsonl format; JSON Lines to and from a JSON array.","group":"formats"},
        {"id":"site","label":"site","technical":"render, site, run","description":"Templates, sites and reports: regen render, site, run and init.","group":"pages"},
        {"id":"watch-http","label":"watch, watch-http","technical":"watch, preview, inspect","description":"regen preview, watch --http and inspect: rebuild on save and serve on loopback. Selects watch and site.","group":"run"},
        {"id":"documentation","label":"documentation","child":"docs","technical":"diagram, highlight, fonts","description":"Markdown guides like this one: regen docs-dev and regen documentation. Selects site, diagram, toml, highlight, fonts and watch-http, with exploration, terms and review rendering.","focal":true,"group":"pages"},
        {"id":"imports","label":"imports, markdown","technical":"requirement-set, map","description":"Imports specifications and tool reports. Selects Markdown, YAML, TOML and JSON Lines; the default build reads both front matter formats.","group":"formats"},
        {"id":"mcp","label":"mcp","technical":"regen mcp","description":"The MCP tools on standard input and output. Adds no dependency.","group":"run"}
      ],
      "edges": [
        {"id":"documentation-site","from":"documentation","to":"site","relation":"dependency"},
        {"id":"documentation-toml","from":"documentation","to":"toml","relation":"dependency"},
        {"id":"documentation-watch-http","from":"documentation","to":"watch-http","relation":"dependency"},
        {"id":"watch-http-site","from":"watch-http","to":"site","relation":"dependency"},
        {"id":"yaml-json","from":"yaml","to":"json","relation":"dependency"},
        {"id":"toml-json","from":"toml","to":"json","relation":"dependency"},
        {"id":"jsonl-json","from":"jsonl","to":"json","relation":"dependency"}
      ]
    },
    {
      "id": "minimal",
      "title": "Minimal: --no-default-features",
      "description": "29 packages. JSON only, with the reshaping and expert commands.",
      "layout": {"kind":"architecture","direction":"down","groups":[{"id":"formats","label":"Formats"}]},
      "size": "fit",
      "nodes": [
        {"id":"json","label":"json","technical":"always","description":"Strict JSON with exact numbers: normalize, convert, measure, rules and model for JSON, select, extract-text and the reshaping commands. Every build has it.","focal":true,"group":"formats"}
      ],
      "edges": [
      ]
    },
    {
      "id": "conversion",
      "title": "--no-default-features --features yaml,toml,jsonl",
      "description": "54 packages. JSON, YAML and TOML convert in either direction, as do JSON Lines and JSON arrays. Use roundtrip for pairs with a declared inverse. An arrow reads selects.",
      "layout": {"kind":"architecture","direction":"down","groups":[{"id":"formats","label":"Formats"}]},
      "size": "fit",
      "nodes": [
        {"id":"json","label":"json","technical":"always","description":"Strict JSON with exact numbers: normalize, convert, measure, rules and model for JSON, select, extract-text and the reshaping commands. Every build has it.","group":"formats"},
        {"id":"yaml","label":"yaml","technical":"YAML 1.2 core","description":"The yaml format; JSON to and from YAML; with toml, YAML to and from TOML.","group":"formats"},
        {"id":"toml","label":"toml","technical":"TOML 1.1","description":"The toml format; JSON to and from TOML; with yaml, TOML to and from YAML.","focal":true,"group":"formats"},
        {"id":"jsonl","label":"jsonl","technical":"JSON Lines","description":"The jsonl format; JSON Lines to and from a JSON array.","group":"formats"}
      ],
      "edges": [
        {"id":"yaml-json","from":"yaml","to":"json","relation":"dependency"},
        {"id":"toml-json","from":"toml","to":"json","relation":"dependency"},
        {"id":"jsonl-json","from":"jsonl","to":"json","relation":"dependency"}
      ]
    },
    {
      "id": "docs",
      "title": "--no-default-features --features documentation",
      "description": "137 packages. docs-dev, documentation, inspect and with them site, render, run, preview, watch, diagram and TOML. An arrow reads selects.",
      "layout": {"kind":"architecture","direction":"down","groups":[{"id":"formats","label":"Formats"},{"id":"pages","label":"Pages and figures"},{"id":"run","label":"Serve and extend"}]},
      "size": "fit",
      "nodes": [
        {"id":"json","label":"json","technical":"always","description":"Strict JSON with exact numbers: normalize, convert, measure, rules and model for JSON, select, extract-text and the reshaping commands. Every build has it.","group":"formats"},
        {"id":"documentation","label":"documentation","technical":"docs-dev, documentation","description":"Markdown guides like this one: regen docs-dev and regen documentation. Selects site, diagram, toml, highlight, fonts and watch-http, with exploration, terms and review rendering.","focal":true,"group":"pages"},
        {"id":"site","label":"site","technical":"render, site, run","description":"Templates, sites and reports: regen render, site, run and init.","group":"pages"},
        {"id":"highlight","label":"highlight","technical":"fenced code","description":"Syntax classes and the shared token stylesheet.","group":"pages"},
        {"id":"fonts","label":"fonts","technical":"machine text","description":"The Terminess subset and its font rules.","group":"pages"},
        {"id":"diagram","label":"diagram","technical":"regen diagram","description":"regen diagram and measure --explore, the coverage explorer page.","group":"pages"},
        {"id":"toml","label":"toml","technical":"TOML 1.1","description":"The toml format; JSON to and from TOML; with yaml, TOML to and from YAML.","group":"formats"},
        {"id":"watch-http","label":"watch, watch-http","technical":"watch, preview, inspect","description":"regen preview, watch --http and inspect: rebuild on save and serve on loopback. Selects watch and site.","group":"run"}
      ],
      "edges": [
        {"id":"documentation-site","from":"documentation","to":"site","relation":"dependency"},
        {"id":"documentation-diagram","from":"documentation","to":"diagram","relation":"dependency"},
        {"id":"documentation-toml","from":"documentation","to":"toml","relation":"dependency"},
        {"id":"documentation-watch-http","from":"documentation","to":"watch-http","relation":"dependency"},
        {"id":"watch-http-site","from":"watch-http","to":"site","relation":"dependency"},
        {"id":"toml-json","from":"toml","to":"json","relation":"dependency"}
      ]
    },
    {
      "id": "more",
      "title": "Additions: --features …",
      "description": "Each adds to the default build without a new package. An arrow reads selects.",
      "layout": {"kind":"architecture","direction":"down","groups":[{"id":"formats","label":"Formats"},{"id":"pages","label":"Pages and figures"},{"id":"run","label":"Serve and extend"}]},
      "size": "fit",
      "nodes": [
        {"id":"requirements","label":"Requirements formats","technical":"reqif, rst, sysml, sysml-json","group":"formats","child":"requirements","focal":true,"description":"Select a requirements format for its Cargo feature."},
        {"id":"csv","label":"CSV tables","technical":"--features csv","description":"Convert a table of text fields to JSON Lines or a JSON array.","group":"formats"},
        {"id":"html-convert","label":"html-convert","technical":"CommonMark and HTML","description":"Measure CommonMark to HTML and representable HTML fragments back to Markdown.","group":"formats"},
        {"id":"executable","label":"executable","technical":"executable-*","description":"Register and run your own converter as a local executable: executable-build, executable-identity, executable-assure, catalog.","group":"run"},
        {"id":"graph","label":"graph","technical":"regen graph","description":"A viewer for a supplied lineage graph.","group":"pages"},
        {"id":"frontmatter","label":"frontmatter","technical":"--features frontmatter","description":"Select Markdown, YAML and TOML together in a smaller build.","group":"formats"},
        {"id":"xml","label":"xml","technical":"--features xml","description":"Read XML element trees and JUnit reports.","group":"formats"},
        {"id":"xhtml","label":"xhtml","technical":"--features xhtml","description":"Read XML and XHTML with named character entities.","group":"formats"}
      ],
      "edges": [
      ]
    },
    {
      "id": "requirements",
      "title": "Requirements formats",
      "description": "Add --features NAME to the install or build command.",
      "layout": {"kind":"architecture","direction":"down"},
      "size": "fit",
      "nodes": [
        {"id":"sysml-json","label":"sysml-json","technical":"--features sysml-json","description":"Read Systems Modeling API element arrays and textual requirements."},
        {"id":"reqif","label":"reqif","technical":"ReqIF 1.2","description":"The reqif format and its conversions.","focal":true},
        {"id":"rst","label":"rst","technical":"rst, rst-needs, needs-json","description":"reStructuredText with Sphinx-Needs directives and needs.json."},
        {"id":"sysml","label":"sysml","technical":"SysML v2","description":"The sysml feature reads and writes SysML 2.0 textual requirements. Add sysml-json for API element arrays."}
      ],
      "edges": []
    }
  ]
}
```

Install with `cargo install --locked regen-cli`, or build from a checkout with `cargo build --locked --release -p regen-cli`. Both use the dependency versions tested for this release. Add the same flags to either command:

| Build | Flags | Packages |
| --- | --- | --- |
| Default | nothing | 153 |
| Full | `--all-features` | 153 |
| Minimal | `--no-default-features` | 29 |
| Conversion only | `--no-default-features --features yaml,toml,jsonl` | 54 |
| Documentation tools | `--no-default-features --features documentation` | 137 |
| Default with additions | `--features executable,graph,csv,html-convert,xml,xhtml,reqif,rst,sysml,sysml-json`, any subset | 153 |

Choose `xml` for XML and its JSON tree; `xhtml` includes `xml` and adds the XHTML character entities. Neither installs a DTD or fetches a schema.

A command whose feature is missing stops before it reads a file and names what to add, for example `graph_unavailable`.

Page badges identify the additions used by the examples: blue for formats, green for pages and figures, and rust for executable adapters. Select a badge to see what the feature enables.

## Next

[Format profiles: what ReGen reads](formats.md): what each format build reads and which conversions it checks.

Every feature of every crate, and what each selects: [Feature sets and builds](agents/features.md) in the agent track.

The non-default `sysml-json` feature adds the [SysML v2 element array profile](agents/formats.md#sysml-v2-element-arrays) and its textual counterpart.
