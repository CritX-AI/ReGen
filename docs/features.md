<!-- SPDX-License-Identifier: Apache-2.0 -->
# Feature sets: choose a build

The default CLI includes every [format profile](formats.md), sites, reports, Markdown guides and diagrams with SVG and PNG export. The [full build](start.md#install-from-an-archive) also includes executable adapters.

## Compare build options

For a smaller executable, start with the tasks you need. For example, a conversion-only build can exchange JSON and TOML without the site renderer. A documentation build includes the renderer because it composes the guide as a site.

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
      "title": "Build choices",
      "description": "An arrow points to a build that contains the other. Open a build to see its features; select a feature for what it adds.",
      "layout": {"kind":"architecture","direction":"right","groups":[{"id":"small","label":"Smaller builds"},{"id":"default","label":"Default"},{"id":"large","label":"Additions"}]},
      "size": "fit",
      "nodes": [
        {"id":"default","label":"Default","technical":"no flags","child":"default","description":"221 packages. All formats, workload review, sites, reports, imports, guides and regen mcp.","group":"default","focal":true},
        {"id":"minimal","label":"Minimal","technical":"--no-default-features","child":"minimal","description":"32 packages. JSON only, with the reshaping and expert commands.","group":"small"},
        {"id":"conversion","label":"Conversion only","technical":"--no-default-features --features yaml,toml,jsonl","child":"conversion","description":"57 packages. JSON, YAML and TOML convert in either direction, as do JSON Lines and JSON arrays. Use roundtrip for pairs with a declared inverse.","group":"small"},
        {"id":"docs","label":"Documentation tools","technical":"--no-default-features --features documentation","child":"docs","description":"154 packages. Includes docs-dev, documentation, inspect, site, render, run, preview, watch, diagram and TOML.","group":"small"},
        {"id":"more","label":"Additions","technical":"--features …","child":"more","description":"Inspect the format features and the executable adapter option.","group":"large"}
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
      "description": "221 packages. All formats, workload review, sites, reports, imports, guides and regen mcp. An arrow reads selects.",
      "layout": {"kind":"architecture","direction":"down","groups":[{"id":"formats","label":"Formats"},{"id":"pages","label":"Pages and figures"},{"id":"run","label":"Serve and extend"}]},
      "size": "fit",
      "nodes": [
        {"id":"json","label":"json","technical":"always","description":"Strict JSON with exact numbers: normalize, convert, measure, rules and model for JSON, select, extract-text and the reshaping commands. Every build has it.","group":"formats"},
        {"id":"yaml","label":"yaml","technical":"YAML 1.2 core","description":"The yaml format; JSON to and from YAML; with toml, YAML to and from TOML.","group":"formats"},
        {"id":"toml","label":"toml","technical":"TOML 1.1","description":"The toml format; JSON to and from TOML; with yaml, TOML to and from YAML.","group":"formats"},
        {"id":"jsonl","label":"jsonl","technical":"JSON Lines","description":"The jsonl format; JSON Lines to and from a JSON array.","group":"formats"},
        {"id":"site","label":"site, scss","technical":"render, site, run","description":"Templates, sites and reports, including Sass and SCSS compilation for sites and component libraries.","group":"pages"},
        {"id":"watch-http","label":"watch, watch-http","technical":"watch, preview, inspect","description":"regen preview, watch --http and inspect: rebuild on save and serve on loopback. Selects watch and site.","group":"run"},
        {"id":"documentation","label":"documentation","child":"docs","technical":"diagram, highlight, fonts","description":"Markdown guides like this one: regen docs-dev and regen documentation. Selects site, diagram, toml, highlight, fonts and watch-http, with exploration, terms and review rendering.","focal":true,"group":"pages"},
        {"id":"imports","label":"imports, workload","technical":"requirement-set, map, workload","description":"Imports specifications and industrial tool reports, plus offline deployment and rollout review across compose, k8s, pod, nixos, and quadlet.","group":"formats"},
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
      "description": "32 packages. JSON only, with the reshaping and expert commands.",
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
      "description": "57 packages. JSON, YAML and TOML convert in either direction, as do JSON Lines and JSON arrays. Use roundtrip for pairs with a declared inverse. An arrow reads selects.",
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
      "description": "154 packages. Includes docs-dev, documentation, inspect, site, render, run, preview, watch, diagram and TOML. An arrow reads selects.",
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
      "title": "Formats, figures and adapters",
      "description": "221 packages. Select executable for local adapters; the default build already includes workload and every format and figure feature shown here.",
      "layout": {"kind":"architecture","direction":"down","groups":[{"id":"formats","label":"Formats"},{"id":"pages","label":"Pages and figures"},{"id":"run","label":"Serve and extend"}]},
      "size": "fit",
      "nodes": [
        {"id":"requirements","label":"Requirements formats","technical":"reqif, rst, sysml, sysml-json","group":"formats","child":"requirements","focal":true,"description":"Select a requirements format for its Cargo feature."},
        {"id":"csv","label":"CSV and TSV tables","technical":"--features csv","description":"Convert a table of text fields to JSON Lines or a JSON array.","group":"formats"},
        {"id":"sql","label":"SQL dumps","technical":"--features sql","description":"Convert PostgreSQL and SQLite text dumps without a database connection; adds the database extension regen-db.","group":"formats"},
        {"id":"html-convert","label":"html-convert","technical":"CommonMark and HTML","description":"Convert CommonMark and supported HTML fragments. Add xhtml to exchange fragments with XHTML documents.","group":"formats"},
        {"id":"executable","label":"executable","technical":"executable-*","description":"Register and run your own converter as a local executable: executable-build, executable-identity, executable-assure, catalog.","group":"run"},
        {"id":"graph","label":"graph","technical":"regen graph","description":"A viewer for a supplied lineage graph.","group":"pages"},
        {"id":"diagram-png","label":"PNG figures","technical":"--features diagram-png","description":"Export a bitmap of each selected view. SVG export is available without this feature.","group":"pages"},
        {"id":"frontmatter","label":"frontmatter","technical":"--features frontmatter","description":"Select Markdown, YAML and TOML together in a smaller build.","group":"formats"},
        {"id":"xml","label":"XML and XHTML","technical":"xml, xhtml","description":"Use xml for XML element trees and JUnit reports. The xhtml feature includes xml and adds XHTML with named character entities.","group":"formats"}
      ],
      "edges": [
      ]
    },
    {
      "id": "requirements",
      "title": "Requirements formats",
      "description": "These formats ship by default. In a smaller build, select the features you need by name.",
      "layout": {"kind":"architecture","direction":"down"},
      "size": "fit",
      "nodes": [
        {"id":"sysml-json","label":"sysml-json","technical":"--features sysml-json","description":"Read Systems Modeling API element arrays and textual requirements."},
        {"id":"reqif","label":"reqif","technical":"ReqIF 1.2","description":"The reqif format and its conversions.","focal":true},
        {"id":"rst","label":"rst","technical":"rst, rst-needs, needs-json","description":"Plain Docutils markup plus the Sphinx-Needs and needs.json requirements profiles."},
        {"id":"sysml","label":"sysml","technical":"SysML v2","description":"The sysml feature reads and writes SysML 2.0 textual requirements. Add sysml-json for API element arrays."}
      ],
      "edges": []
    }
  ]
}
```

A feature badge links to the build option an example needs beyond the default installation.

The `rst` feature enables plain `rst` in Markup and both `rst-needs` and `needs-json` in Requirements. Combine `rst` with `markdown` for CommonMark and AsciiDoc exchange or with `html-convert` for HTML. Add `xhtml` for chains through XHTML and XML.

## Select features with Cargo

Install with `cargo install --locked regen-cli`, or build from a checkout with `cargo build --locked --release -p regen-cli`. Both use the dependency versions tested for this release. Add the same flags to either command. The counts include `regen-cli` and its normal dependencies in the ReGen 2.2 lockfile on Linux x86_64.

| Build | Flags | Packages |
| --- | --- | --- |
| Default | None | 221 |
| With executable adapters | `--features executable` | 221 |
| Full | `--all-features` | 221 |
| Minimal | `--no-default-features` | 32 |
| Conversion only | `--no-default-features --features yaml,toml,jsonl` | 57 |
| Documentation tools | `--no-default-features --features documentation` | 154 |

A missing feature stops the command and tells you what to add. For example, if you see `graph_unavailable`, rebuild with `--features graph`.

## Choose the processing you need

- `site` renders templates and supports [component libraries](agents/component-libraries.md), exact `files`, content addresses and `minify`. A `documentation`-only build needs `scss` for Sass shells. The default CLI includes it. Install [`regen-site-images`](../providers/site-images/README.md) separately for responsive JPEG and PNG.
- `xml` exchanges XML with its JSON tree. `xhtml` includes `xml` and adds named entities. Neither fetches schemas or installs a DTD. Add `html-convert` for CommonMark and HTML or combine it with `xhtml` for [HTML fragment exchange](convert.md#convert-markup-through-xhtml). Guides need neither.
- `sql` streams SQL dumps. `toml` reads TOML 1.1. `sysml-json` includes textual SysML and [API element arrays](agents/formats.md#sysml-v2-element-arrays).
- `evidence-zip` adds complete records and their reader. Plain conversion and summaries work without it. See [Tuning size limits](agents/workload-size.md) for budgets and [Feature sets and builds](agents/features.md) for crate dependencies.
- In 2.2, `workload` ships in the default CLI build and provides [deployment review](deployment.md) across `compose`, `k8s`, `pod`, `nixos`, and `quadlet`, stack obligation reports, and [startup rollout planning](orchestration.md) with observation checks. Select `--features workload` explicitly only when starting from `--no-default-features`. Only `executable` remains outside the default build.
