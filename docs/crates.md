<!-- SPDX-License-Identifier: Apache-2.0 -->
# Crates: purpose, design and use

To embed a converter, start with `regen-formats`. To run providers and install their results, use `regen-build`. If you only need the `regen` program, run `cargo install --locked regen-cli` or choose a [prebuilt executable](start.md#install).

## Choose a crate

Select a crate for its role, then open **Use** for a quickstart and examples. The diagram covers the CLI and nine libraries. The eleventh product [crate](glossary.md#crate), the optional [image provider](../providers/site-images/README.md), runs separately from `regen`.

```regen-diagram
{
  "format": "regen.diagram/1",
  "id": "crate-first",
  "title": "The crates of ReGen",
  "description": "Select a crate to read its role; open it for purpose, design, quickstart, limits and use.",
  "root": "workspace",
  "views": [
    {
      "id": "workspace",
      "title": "The CLI and nine libraries",
      "description": "Arrows show selected dependencies. Dashed arrows require a feature. The separate image provider and test package are not shown.",
      "layout": {"kind":"architecture","direction":"down","groups":[{"id":"linked","label":"Command and providers","description":"The main CLI and provider crates."},{"id":"embed","label":"State and storage","description":"The site feature also links regen-state."},{"id":"ext","label":"Extensions","description":"The sql feature also links regen-db."}]},
      "size": "fit",
      "nodes": [
        {"id":"cli","label":"regen-cli","technical":"the regen executable","group":"linked","child":"cli","description":"Reads the command line, selects the compiled features and composes the crates below. It adds commands, not library meaning.","focal":true},
        {"id":"dev","label":"regen-dev","technical":"watch and preview","group":"linked","child":"dev","description":"Watches named sources, admits complete generations and serves them read-only on a loopback address."},
        {"id":"render","label":"regen-render","technical":"templates, sites, diagrams","group":"linked","child":"render","description":"Tera templates, HTML, site composition, diagrams, graphs, guided stories and the coverage explorer, each behind a feature."},
        {"id":"build","label":"regen-build","technical":"evaluate and install","group":"linked","child":"build","description":"The provider registry and evaluator, staged installation and recovery, assurance experiments, executable adapters."},
        {"id":"formats","label":"regen-formats","technical":"parsers, writers, metrics","group":"linked","child":"formats","description":"Source-bound JSON, JSON Lines, YAML, TOML, front matter, CSV, CommonMark and HTML, XML and XHTML, and requirements formats, the checked conversions, rule tables, format models and transformation metrics."},
        {"id":"core","label":"regen-core","technical":"identities and contracts","group":"linked","child":"core","description":"Byte identities, frozen borrowed contracts, limits, the provider trait and the embedded schemas. Every crate depends on it."},
        {"id":"host","label":"regen-host","technical":"current-state storage","group":"embed","child":"host","description":"Expected-head transactions over a memory, file or SQLite store, with native authentication observations."},
        {"id":"state","label":"regen-state","technical":"pure state models","group":"embed","child":"state","description":"A pure reducer, validator and projector with one model source for native code and WebAssembly."},
        {"id":"extensions","label":"Two extensions","technical":"assets, db","group":"ext","child":"extensions","description":"Embed regen-assets for asset providers or regen-db for snapshots and SQL dumps. The CLI uses regen-db with sql."}
      ],
      "edges": [
        {"id":"cli-dev","from":"cli","to":"dev","relation":"dependency"},
        {"id":"cli-render","from":"cli","to":"render","relation":"dependency","optional":true},
        {"id":"cli-formats","from":"cli","to":"formats","relation":"dependency"},
        {"id":"dev-build","from":"dev","to":"build","relation":"dependency"},
        {"id":"build-core","from":"build","to":"core","relation":"dependency"},
        {"id":"build-formats","from":"build","to":"formats","relation":"dependency","optional":true},
        {"id":"render-formats","from":"render","to":"formats","relation":"dependency"},
        {"id":"formats-core","from":"formats","to":"core","relation":"dependency"},
        {"id":"host-state","from":"host","to":"state","relation":"dependency"},
        {"id":"state-render","from":"state","to":"render","relation":"dependency","optional":true,"description":"With four-part or diagram-palette."},
        {"id":"state-formats","from":"state","to":"formats","relation":"dependency"}
      ]
    },
    {
      "id": "cli",
      "title": "regen-cli",
      "description": "Purpose, design, limits; under Use a quickstart and use in small and large projects.",
      "layout": {"kind":"tree","root":"cli","direction":"down"},
      "size": "fit",
      "nodes": [
        {"id":"cli","label":"regen-cli","focal":true,"description":"Select a facet to read it; Use opens how to start and how it scales."},
        {"id":"cli-purpose","label":"Purpose","technical":"one executable","description":"Gives every operation of ReGen a command: convert, measure, trace, build a site or guide, draw, serve an agent over MCP."},
        {"id":"cli-design","label":"Design","technical":"parse, compose, print","description":"Selects an operation and its inputs, then presents the result as text or structured data. The same tables name commands, help text and MCP tools."},
        {"id":"cli-limits","label":"Limits","technical":"rebuild to add","description":"A missing feature stops the command with exit 3 and names the feature to add. Give each installing command a dedicated output directory."},
        {"id":"cli-use","label":"Use","technical":"start, small, large","description":"How to start, and how the crate serves a small and a large project."},
        {"id":"cli-quick","label":"Quickstart","technical":"cargo install --locked regen-cli","description":"Run cargo install --locked regen-cli to use the tested dependency versions, then regen --help. The default build includes sites, reports and regen mcp; the requirements formats are opt-in."},
        {"id":"cli-small","label":"In a small project","technical":"one command","description":"Run regen convert or regen run from a shell or a Makefile; nothing else to install."},
        {"id":"cli-large","label":"In a large project","technical":"pinned binary per pipeline","description":"Pin one build per pipeline and record its regen capabilities digest; give agents the same build through regen mcp and the skills."}
      ],
      "edges": [
        {"id":"cli-purpose","from":"cli","to":"cli-purpose"},
        {"id":"cli-design","from":"cli","to":"cli-design"},
        {"id":"cli-limits","from":"cli","to":"cli-limits"},
        {"id":"cli-use","from":"cli","to":"cli-use"},
        {"id":"cli-use-quick","from":"cli-use","to":"cli-quick"},
        {"id":"cli-use-small","from":"cli-use","to":"cli-small"},
        {"id":"cli-use-large","from":"cli-use","to":"cli-large"}
      ]
    },
    {
      "id": "dev",
      "title": "regen-dev",
      "description": "Purpose, design, limits; under Use a quickstart and use in small and large projects.",
      "layout": {"kind":"tree","root":"dev","direction":"down"},
      "size": "fit",
      "nodes": [
        {"id":"dev","label":"regen-dev","focal":true,"description":"Select a facet to read it; Use opens how to start and how it scales."},
        {"id":"dev-purpose","label":"Purpose","technical":"live preview","description":"Rebuilds a site, report or guide when a named file changes and serves the result while you edit."},
        {"id":"dev-design","label":"Design","technical":"accepted generations only","description":"A build becomes visible only after it installed completely; a failed save leaves the last good generation in place and says so."},
        {"id":"dev-limits","label":"Limits","technical":"loopback, read-only","description":"Serves on 127.0.0.1 and offers no rebuild, upload or command route."},
        {"id":"dev-use","label":"Use","technical":"start, small, large","description":"How to start, and how the crate serves a small and a large project."},
        {"id":"dev-quick","label":"Quickstart","technical":"regen preview","description":"regen preview in a project made by regen init; regen docs-dev --source-root . --output /tmp/regen-docs --session docs-1 for a Markdown guide, with a new output directory outside the source."},
        {"id":"dev-small","label":"In a small project","technical":"one preview","description":"Keep regen preview open beside the editor."},
        {"id":"dev-large","label":"In a large project","technical":"embed the watcher","description":"Embed watch and the directory publisher in your own host."}
      ],
      "edges": [
        {"id":"dev-purpose","from":"dev","to":"dev-purpose"},
        {"id":"dev-design","from":"dev","to":"dev-design"},
        {"id":"dev-limits","from":"dev","to":"dev-limits"},
        {"id":"dev-use","from":"dev","to":"dev-use"},
        {"id":"dev-use-quick","from":"dev-use","to":"dev-quick"},
        {"id":"dev-use-small","from":"dev-use","to":"dev-small"},
        {"id":"dev-use-large","from":"dev-use","to":"dev-large"}
      ]
    },
    {
      "id": "render",
      "title": "regen-render",
      "description": "Purpose, design, limits; under Use a quickstart and use in small and large projects.",
      "layout": {"kind":"tree","root":"render","direction":"down"},
      "size": "fit",
      "nodes": [
        {"id":"render","label":"regen-render","focal":true,"description":"Select a facet to read it; Use opens how to start and how it scales."},
        {"id":"render-purpose","label":"Purpose","technical":"pages from data","description":"Turns JSON and templates into pages, sites and reports, and draws diagrams like this one."},
        {"id":"render-design","label":"Design","technical":"one feature per renderer","description":"html, tera, site, graph, diagram and exploration select only what they need. Every value a template reads is recorded with the bytes it wrote."},
        {"id":"render-limits","label":"Limits","technical":"bounded views","description":"A diagram view holds at most 9 components and 12 relationships; a larger picture is split into views you open from it."},
        {"id":"render-use","label":"Use","technical":"start, small, large","description":"How to start, and how the crate serves a small and a large project."},
        {"id":"render-quick","label":"Quickstart","technical":"regen render","description":"regen render --input data.json --template page.html --output out; regen diagram --input diagram.json --output figure."},
        {"id":"render-small","label":"In a small project","technical":"one report","description":"One template and one data file give one index.html to mail or print."},
        {"id":"render-large","label":"In a large project","technical":"embed fragments","description":"Call diagram::render_fragment or showcase::render_fragment from your own pages and load the shared viewport resources once."}
      ],
      "edges": [
        {"id":"render-purpose","from":"render","to":"render-purpose"},
        {"id":"render-design","from":"render","to":"render-design"},
        {"id":"render-limits","from":"render","to":"render-limits"},
        {"id":"render-use","from":"render","to":"render-use"},
        {"id":"render-use-quick","from":"render-use","to":"render-quick"},
        {"id":"render-use-small","from":"render-use","to":"render-small"},
        {"id":"render-use-large","from":"render-use","to":"render-large"}
      ]
    },
    {
      "id": "build",
      "title": "regen-build",
      "description": "Purpose, design, limits; under Use a quickstart and use in small and large projects.",
      "layout": {"kind":"tree","root":"build","direction":"down"},
      "size": "fit",
      "nodes": [
        {"id":"build","label":"regen-build","focal":true,"description":"Select a facet to read it; Use opens how to start and how it scales."},
        {"id":"build-purpose","label":"Purpose","technical":"run and install","description":"Captures inputs, runs providers in plan order and installs complete results, or nothing."},
        {"id":"build-design","label":"Design","technical":"one registry, one installer","description":"Built-in and custom providers share a ProviderRegistry. HostRoot stages and checks products, replaces the output and journals the installation for recovery."},
        {"id":"build-limits","label":"Limits","technical":"no scheduler","description":"Runs one plan at a time in the calling process; it is not a durable job queue. An interrupted install is reported as uncertain until regen recover observes it."},
        {"id":"build-use","label":"Use","technical":"start, small, large","description":"How to start, and how the crate serves a small and a large project."},
        {"id":"build-quick","label":"Quickstart","technical":"regen-build features json","description":"Depend with features [\"json\"]; HostRoot::authorize a root, capture, evaluate, install. From a shell: any regen command."},
        {"id":"build-small","label":"In a small project","technical":"through regen","description":"You use it through every regen command without noticing it."},
        {"id":"build-large","label":"In a large project","technical":"your providers","description":"Register compiled providers or local executables in the same registry and drive plans from your own host."}
      ],
      "edges": [
        {"id":"build-purpose","from":"build","to":"build-purpose"},
        {"id":"build-design","from":"build","to":"build-design"},
        {"id":"build-limits","from":"build","to":"build-limits"},
        {"id":"build-use","from":"build","to":"build-use"},
        {"id":"build-use-quick","from":"build-use","to":"build-quick"},
        {"id":"build-use-small","from":"build-use","to":"build-small"},
        {"id":"build-use-large","from":"build-use","to":"build-large"}
      ]
    },
    {
      "id": "formats",
      "title": "regen-formats",
      "description": "Purpose, design, limits; under Use a quickstart and use in small and large projects.",
      "layout": {"kind":"tree","root":"formats","direction":"down"},
      "size": "fit",
      "nodes": [
        {"id":"formats","label":"regen-formats","focal":true,"description":"Select a facet to read it; Use opens how to start and how it scales."},
        {"id":"formats-purpose","label":"Purpose","technical":"read, convert, count","description":"Reads each format with exact numbers and source positions, converts under checked rules and counts what a conversion carried."},
        {"id":"formats-design","label":"Design","technical":"profiles, not file names","description":"Each format is a named Profile behind its own feature; a value with no counterpart stops the conversion with a code and a position instead of being guessed."},
        {"id":"formats-limits","label":"Limits","technical":"named pairs only","description":"JSON, YAML and TOML convert in either direction, as do JSON Lines and JSON arrays. For all checked pairs, including CSV, markup and requirements formats, run regen capabilities --select conversions. Supply a candidate to measure other pairs."},
        {"id":"formats-use","label":"Use","technical":"start, small, large","description":"How to start, and how the crate serves a small and a large project."},
        {"id":"formats-quick","label":"Quickstart","technical":"regen convert, regen measure","description":"regen convert --from json --to toml --input input.json --output out; add regen measure to count."},
        {"id":"formats-small","label":"In a small project","technical":"one conversion","description":"Add --evidence complete to keep regen-evidence.zip beside the converted configuration file."},
        {"id":"formats-large","label":"In a large project","technical":"frozen case sets","description":"Measure a converter on up to 256 cases with regen measure --cases and track the counts per change."}
      ],
      "edges": [
        {"id":"formats-purpose","from":"formats","to":"formats-purpose"},
        {"id":"formats-design","from":"formats","to":"formats-design"},
        {"id":"formats-limits","from":"formats","to":"formats-limits"},
        {"id":"formats-use","from":"formats","to":"formats-use"},
        {"id":"formats-use-quick","from":"formats-use","to":"formats-quick"},
        {"id":"formats-use-small","from":"formats-use","to":"formats-small"},
        {"id":"formats-use-large","from":"formats-use","to":"formats-large"}
      ]
    },
    {
      "id": "core",
      "title": "regen-core",
      "description": "Purpose, design, limits; under Use a quickstart and use in small and large projects.",
      "layout": {"kind":"tree","root":"core","direction":"down"},
      "size": "fit",
      "nodes": [
        {"id":"core","label":"regen-core","focal":true,"description":"Select a facet to read it; Use opens how to start and how it scales."},
        {"id":"core-purpose","label":"Purpose","technical":"shared ground","description":"Holds the identities, limits and record shapes every other crate agrees on."},
        {"id":"core-design","label":"Design","technical":"no I/O","description":"Owns no filesystem, network, parser or runtime; the default feature set is empty."},
        {"id":"core-limits","label":"Limits","technical":"ceilings, not promises","description":"The selected contract bounds each operation. Limits::validate checks the requested limits against those bounds."},
        {"id":"core-use","label":"Use","technical":"start, small, large","description":"How to start, and how the crate serves a small and a large project."},
        {"id":"core-quick","label":"Quickstart","technical":"default-features = false","description":"Depend on regen-core; identify bytes with sha256, choose Limits::bounded() and implement OperationProvider for your own step."},
        {"id":"core-small","label":"In a small project","technical":"never directly","description":"It arrives with every other crate."},
        {"id":"core-large","label":"In a large project","technical":"your provider seam","description":"Implement OperationProvider and the reader and sink traits to join your code to the registry without a second contract."}
      ],
      "edges": [
        {"id":"core-purpose","from":"core","to":"core-purpose"},
        {"id":"core-design","from":"core","to":"core-design"},
        {"id":"core-limits","from":"core","to":"core-limits"},
        {"id":"core-use","from":"core","to":"core-use"},
        {"id":"core-use-quick","from":"core-use","to":"core-quick"},
        {"id":"core-use-small","from":"core-use","to":"core-small"},
        {"id":"core-use-large","from":"core-use","to":"core-large"}
      ]
    },
    {
      "id": "host",
      "title": "regen-host",
      "description": "Purpose, design, limits; under Use a quickstart and use in small and large projects.",
      "layout": {"kind":"tree","root":"host","direction":"down"},
      "size": "fit",
      "nodes": [
        {"id":"host","label":"regen-host","focal":true,"description":"Select a facet to read it; Use opens how to start and how it scales."},
        {"id":"host-purpose","label":"Purpose","technical":"keep current state","description":"Stores the current state of a regen-state model with transactions that name the head they expect."},
        {"id":"host-design","label":"Design","technical":"one store, expected head","description":"read, mutate and reconcile go through Host over a Store; a stale head is refused, never merged."},
        {"id":"host-limits","label":"Limits","technical":"no server","description":"Brings no HTTP, session or scheduler; your application supplies authentication observations."},
        {"id":"host-use","label":"Use","technical":"start, small, large","description":"How to start, and how the crate serves a small and a large project."},
        {"id":"host-quick","label":"Quickstart","technical":"features [\"sqlite\"]","description":"Depend on regen-host, pick backend::Memory, file::FileStore or sqlite::Sqlite and call Host::initialize."},
        {"id":"host-small","label":"In a small project","technical":"a JSON file store","description":"FileStore keeps one JSON file per state."},
        {"id":"host-large","label":"In a large project","technical":"SQLite storage","description":"Persist current state in SQLite."}
      ],
      "edges": [
        {"id":"host-purpose","from":"host","to":"host-purpose"},
        {"id":"host-design","from":"host","to":"host-design"},
        {"id":"host-limits","from":"host","to":"host-limits"},
        {"id":"host-use","from":"host","to":"host-use"},
        {"id":"host-use-quick","from":"host-use","to":"host-quick"},
        {"id":"host-use-small","from":"host-use","to":"host-small"},
        {"id":"host-use-large","from":"host-use","to":"host-large"}
      ]
    },
    {
      "id": "state",
      "title": "regen-state",
      "description": "Purpose, design, limits; under Use a quickstart and use in small and large projects.",
      "layout": {"kind":"tree","root":"state","direction":"down"},
      "size": "fit",
      "nodes": [
        {"id":"state","label":"regen-state","focal":true,"description":"Select a facet to read it; Use opens how to start and how it scales."},
        {"id":"state-purpose","label":"Purpose","technical":"models that run anywhere","description":"Describes a state, its commands and its projection once, and runs the same model natively and in the browser."},
        {"id":"state-design","label":"Design","technical":"pure functions","description":"A model is a reducer, validator and projector without storage or effects; regen-host stores what it returns."},
        {"id":"state-limits","label":"Limits","technical":"no persistence","description":"Holds nothing between calls; capacity profiles bound every document."},
        {"id":"state-use","label":"Use","technical":"start, small, large","description":"How to start, and how the crate serves a small and a large project."},
        {"id":"state-quick","label":"Quickstart","technical":"contracts::PureModel","description":"Implement PureModel, register it in Registry and evaluate commands against a snapshot."},
        {"id":"state-small","label":"In a small project","technical":"the logo Studio","description":"The logo Studio runs its model this way in the browser."},
        {"id":"state-large","label":"In a large project","technical":"native and WASM parity","description":"Ship one model to a native host and a browser client and compare their outputs byte for byte."}
      ],
      "edges": [
        {"id":"state-purpose","from":"state","to":"state-purpose"},
        {"id":"state-design","from":"state","to":"state-design"},
        {"id":"state-limits","from":"state","to":"state-limits"},
        {"id":"state-use","from":"state","to":"state-use"},
        {"id":"state-use-quick","from":"state-use","to":"state-quick"},
        {"id":"state-use-small","from":"state-use","to":"state-small"},
        {"id":"state-use-large","from":"state-use","to":"state-large"}
      ]
    },
    {
      "id": "extensions",
      "title": "Two extension crates",
      "description": "Both depend on regen-core. The CLI links regen-db when you enable sql.",
      "layout": {"kind":"architecture","direction":"down","groups":[{"id":"ext","label":"Extensions"}]},
      "size": "fit",
      "nodes": [
        {"id":"assets","label":"regen-assets","technical":"CSS, JavaScript, Sass","group":"ext","child":"assets","description":"Asset providers: opaque copy, and CSS, JavaScript and Sass transforms through engines you supply."},
        {"id":"db","label":"regen-db","technical":"snapshots and SQL dumps","group":"ext","child":"db","description":"Reads and writes typed snapshots and supported SQL dumps, and compares schemas and rows. It opens no database."}
      ],
      "edges": [
      ]
    },
    {
      "id": "assets",
      "title": "regen-assets",
      "description": "Purpose, design, limits; under Use a quickstart and use in small and large projects.",
      "layout": {"kind":"tree","root":"assets","direction":"down"},
      "size": "fit",
      "nodes": [
        {"id":"assets","label":"regen-assets","focal":true,"description":"Select a facet to read it; Use opens how to start and how it scales."},
        {"id":"assets-purpose","label":"Purpose","technical":"assets as providers","description":"Copies assets byte for byte or transforms CSS, JavaScript and Sass as ordinary providers."},
        {"id":"assets-design","label":"Design","technical":"engines you supply","description":"The copy route needs nothing; transforms run pinned esbuild and Dart Sass workers through the native feature."},
        {"id":"assets-limits","label":"Limits","technical":"no downloads","description":"Installs and fetches no engine; you register the worker."},
        {"id":"assets-use","label":"Use","technical":"start, small, large","description":"How to start, and how the crate serves a small and a large project."},
        {"id":"assets-quick","label":"Quickstart","technical":"AssetProvider::new","description":"AssetProvider::new(descriptor, Language::Copy, None) and register it like any provider."},
        {"id":"assets-small","label":"In a small project","technical":"copy assets","description":"Copy images and fonts into a site with their digests."},
        {"id":"assets-large","label":"In a large project","technical":"pinned toolchains","description":"Transform styles and scripts with pinned engines and keep their source inventories."}
      ],
      "edges": [
        {"id":"assets-purpose","from":"assets","to":"assets-purpose"},
        {"id":"assets-design","from":"assets","to":"assets-design"},
        {"id":"assets-limits","from":"assets","to":"assets-limits"},
        {"id":"assets-use","from":"assets","to":"assets-use"},
        {"id":"assets-use-quick","from":"assets-use","to":"assets-quick"},
        {"id":"assets-use-small","from":"assets-use","to":"assets-small"},
        {"id":"assets-use-large","from":"assets-use","to":"assets-large"}
      ]
    },
    {
      "id": "db",
      "title": "regen-db",
      "description": "Purpose, design, limits; under Use a quickstart and use in small and large projects.",
      "layout": {"kind":"tree","root":"db","direction":"down"},
      "size": "fit",
      "nodes": [
        {"id":"db","label":"regen-db","focal":true,"description":"Select a facet to read it; Use opens how to start and how it scales."},
        {"id":"db-purpose","label":"Purpose","technical":"compare tables","description":"Encodes typed snapshots, compares schemas and rows, and exchanges SQL dumps."},
        {"id":"db-design","label":"Design","technical":"codec and comparator","description":"Separate providers for encoding and comparison. The sql-pg and sql-sqlite features add dump codecs."},
        {"id":"db-limits","label":"Limits","technical":"opens no database","description":"Supply captured rows or a text dump. A dump does not establish database consistency."},
        {"id":"db-use","label":"Use","technical":"start, small, large","description":"How to start, and how the crate serves a small and a large project."},
        {"id":"db-quick","label":"Quickstart","technical":"CodecProvider","description":"Encode a snapshot with codec::encode_table and compare two with compare::rows."},
        {"id":"db-small","label":"In a small project","technical":"one table diff","description":"Compare two exported tables before and after a migration."},
        {"id":"db-large","label":"In a large project","technical":"migration evidence","description":"Keep typed snapshots of each release and compare them per table."}
      ],
      "edges": [
        {"id":"db-purpose","from":"db","to":"db-purpose"},
        {"id":"db-design","from":"db","to":"db-design"},
        {"id":"db-limits","from":"db","to":"db-limits"},
        {"id":"db-use","from":"db","to":"db-use"},
        {"id":"db-use-quick","from":"db-use","to":"db-quick"},
        {"id":"db-use-small","from":"db-use","to":"db-small"},
        {"id":"db-use-large","from":"db-use","to":"db-large"}
      ]
    }
  ]
}
```

The workspace also contains one test-only package, `regen-allocation-tests`. The [browser adapter](../extensions/regen-browser/README.md) uses Node and sits outside the Cargo workspace. Nine [vendored forks](agents/crates.md#vendored-forks) also sit outside the workspace and are published with the product crates.

## Embed a library

Each of the nine libraries is available as a registry dependency. Set `default-features = false` and name the features you need. For example, to convert between JSON and TOML:

```toml
[dependencies]
regen-formats = { version = "2.1.0", default-features = false, features = ["json", "toml"] }
```

For a model that runs in the browser, see how the [Logo Studio example](../examples/logo-studio/README.md) uses `regen-state`. Build it locally and use its [`regen-logo-studio` skill](../examples/logo-studio/skills/regen-logo-studio/SKILL.md) to operate it.

Compare [feature sets](features.md) or look up a crate’s [interfaces, schemas and tests](agents/crates.md).
