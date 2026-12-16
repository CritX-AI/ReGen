<!-- SPDX-License-Identifier: Apache-2.0 -->
# Crates and interfaces

> **Agent track.** Exact contracts for coding agents and integrators. To get ReGen running, read [Getting started: installing ReGen](../start.md).

Choose a crate by the interface your application calls. For example, `regen-state` evaluates a model, while `regen-host` commits a change to a store. If you only need the `regen` program, install `regen-cli` with `cargo install --locked regen-cli` or choose a [prebuilt executable](../start.md#install).

## The workspace

Follow the arrows from a caller to its dependencies. Dashed arrows require a feature. Open a crate to see its interfaces; the [dependency table](#dependencies-between-crates) includes direct edges omitted from the overview. For a task-oriented example, see [Architecture: crates and data flow](../architecture.md).

```regen-diagram
{
  "format": "regen.diagram/1",
  "id": "crate-map",
  "title": "The ReGen workspace",
  "description": "Select a crate to read its role, then open its view for its interfaces.",
  "root": "workspace",
  "views": [
    {
      "id": "workspace",
      "title": "Ten registry crates in three sets",
      "description": "An arrow reads depends on. Dashed: only with a feature. The overview omits some transitive paths.",
      "layout": {"kind":"architecture","direction":"down","groups":[
        {"id":"linked","label":"Linked into regen","description":"The crates the regen executable is built from."},
        {"id":"embed","label":"State and storage","description":"The site feature selects regen-state. Applications can add regen-host for storage."},
        {"id":"ext","label":"Extensions","description":"Leaf crates under extensions/."}
      ]},
      "size": "fit",
      "nodes": [
        {"id":"cli","label":"regen-cli","technical":"the regen executable","group":"linked","focal":true,"child":"cli","description":"Parses the command line, selects features and composes the crates below. It adds commands and no library semantics."},
        {"id":"dev","label":"regen-dev","technical":"watch and preview","group":"linked","child":"dev","description":"Watches named sources, admits complete generations and serves them read-only on a loopback address."},
        {"id":"render","label":"regen-render","technical":"templates, sites, diagrams","group":"linked","child":"render","description":"Tera templates, HTML, site composition, diagrams, graphs and the coverage explorer, each behind a feature. Used by site rendering, graph and diagram output, HTML conversion, highlighting and fonts."},
        {"id":"build","label":"regen-build","technical":"evaluate and install","group":"linked","child":"build","description":"The provider registry and evaluator, staged installation and recovery, assurance experiments, executable adapters."},
        {"id":"formats","label":"regen-formats","technical":"parsers, writers, metrics","group":"linked","child":"formats","description":"Source-bound JSON, JSON Lines, YAML, TOML, front matter, CSV, CommonMark and HTML, XML and XHTML, and requirements formats, the checked conversions, rule tables, format models and transformation metrics."},
        {"id":"core","label":"regen-core","technical":"identities and contracts","group":"linked","child":"core","description":"Byte identities, frozen borrowed contracts, limits, the provider trait and the embedded schemas. Every crate depends on it."},
        {"id":"host","label":"regen-host","technical":"current-state storage","group":"embed","child":"host","description":"Expected-head transactions over a memory, file or SQLite store, with native authentication observations."},
        {"id":"state","label":"regen-state","technical":"pure state models","group":"embed","child":"state","description":"A pure reducer, validator and projector with one model source for native code and WebAssembly."},
        {"id":"extensions","label":"Two extensions","technical":"assets, db","group":"ext","child":"extensions","description":"regen-assets and regen-db."}
      ],
      "edges": [
        {"id":"cli-dev","from":"cli","to":"dev","relation":"dependency"},
        {"id":"cli-render","from":"cli","to":"render","relation":"dependency","optional":true,"description":"With site, graph, diagram, html-convert, highlight or fonts."},
        {"id":"cli-state","from":"cli","to":"state","relation":"dependency","optional":true,"description":"With site, including the default build."},
        {"id":"cli-db","from":"cli","to":"extensions","relation":"dependency","optional":true,"description":"The sql feature selects regen-db only."},
        {"id":"dev-build","from":"dev","to":"build","relation":"dependency"},
        {"id":"build-core","from":"build","to":"core","relation":"dependency"},
        {"id":"build-formats","from":"build","to":"formats","relation":"dependency","optional":true,"description":"With the json feature, which regen-cli always selects."},
        {"id":"render-formats","from":"render","to":"formats","relation":"dependency"},
        {"id":"formats-core","from":"formats","to":"core","relation":"dependency"},
        {"id":"host-state","from":"host","to":"state","relation":"dependency"},
        {"id":"state-render","from":"state","to":"render","relation":"dependency","optional":true,"description":"With four-part or diagram-palette."},
        {"id":"state-formats","from":"state","to":"formats","relation":"dependency"}
      ]
    },
    {
      "id": "extensions",
      "title": "The two extension crates",
      "description": "Both depend on regen-core. The sql feature links regen-db into regen.",
      "layout": {"kind":"architecture","direction":"down","groups":[
        {"id":"ext","label":"Extensions"},
        {"id":"base","label":"Workspace crates they use"}
      ]},
      "size": "fit",
      "nodes": [
        {"id":"assets","label":"regen-assets","technical":"asset providers","group":"ext","child":"assets","description":"Opaque copy, and CSS, JavaScript and Sass transforms through engines you supply."},
        {"id":"db","label":"regen-db","technical":"typed database snapshots","group":"ext","child":"db","description":"A typed snapshot codec and a schema and row comparator. No SQL driver."},
        {"id":"build","label":"regen-build","technical":"executable","group":"base","child":"build","description":"With its executable feature."},
        {"id":"formats","label":"regen-formats","technical":"json","group":"base","child":"formats","description":"With its json feature."}
      ],
      "edges": [
        {"id":"assets-build","from":"assets","to":"build","relation":"dependency","optional":true,"description":"With the native feature."},
        {"id":"assets-formats","from":"assets","to":"formats","relation":"dependency"},
        {"id":"db-formats","from":"db","to":"formats","relation":"dependency","optional":true,"description":"With the source-extraction feature."}
      ]
    },
    {
      "id": "core",
      "title": "regen-core: identities and contracts",
      "description": "No feature and no dependency on another ReGen crate.",
      "layout": {"kind":"architecture","direction":"down","groups":[
        {"id":"apart","label":"Standalone modules"}
      ]},
      "size": "fit",
      "nodes": [
        {"id":"hash","label":"Identify bytes","technical":"sha256, StreamHasher","description":"SHA-256 over raw bytes. A digest names one exact byte string, never a file name or a normalised form."},
        {"id":"storage","label":"Hold an identity","technical":"ArtifactStorage","description":"capture observes supplied bytes; verify checks bytes against the retained identity. BindingStorage holds an id, version and digest. Both own what the borrowed contract views point at."},
        {"id":"contracts","label":"Frozen record shapes","technical":"contracts::*","focal":true,"description":"Borrowed declarations every crate shares: ArtifactRef, Invocation, BuildPlan, OutputDeclaration, UnitRef, Diagnostic, Disposition, AdapterDescriptor, EvaluationPolicy, and the Db* shapes that regen-db encodes."},
        {"id":"schemas","label":"Embedded schemas","technical":"COMMON_SCHEMA_BYTES","description":"The common schema, the profile catalog (PROFILES_BYTES) and the two measurement record schemas are compiled in. A schema id never authorizes a fetch."},
        {"id":"limits","label":"Ceilings and cancellation","technical":"Limits, Cancellation","description":"Limits::bounded() gives the ceilings; validate() rejects zero and anything above them. A caller selects smaller bounds.","data":{"kind":"component","role":"input"}},
        {"id":"io","label":"Read and write by handle","technical":"ArtifactReader, OutputSink","description":"A provider reads bounded ranges from supplied handles and writes declared streams. BorrowedReader serves immutable slices. No provider chooses a path.","data":{"kind":"component","role":"boundary"}},
        {"id":"provider","label":"The provider trait","technical":"OperationProvider","description":"Two methods: descriptor() and invoke(context, sink). InvocationContext carries the frozen invocation, a reader and a cancellation.","data":{"kind":"component","role":"boundary"}},
        {"id":"capacity","label":"Named capacities","technical":"capacity::SiteCapacity","group":"apart","description":"bounded and large for site and documentation generation, the renderers and the format commands, and the modes full, dev and quick. Each capacity selects a set of Limits; capacity::admitting names the one that admits a refused input."},
        {"id":"graph","label":"Typed graph data","technical":"graph::Graph","group":"apart","description":"Validates capability, artifact and domain graph data. A graph describes supplied occurrences; it runs and grants nothing."}
      ],
      "edges": [
        {"id":"hash-storage","from":"hash","to":"storage","label":"DIGEST"},
        {"id":"storage-contracts","from":"storage","to":"contracts","label":"BORROWED VIEW"},
        {"id":"schemas-contracts","from":"schemas","to":"contracts","description":"The common schema defines these shapes."},
        {"id":"contracts-provider","from":"contracts","to":"provider","label":"INVOCATION"},
        {"id":"io-provider","from":"io","to":"provider","description":"A provider receives a reader and a sink."},
        {"id":"limits-provider","from":"limits","to":"provider","description":"A provider receives its bounds and a cancellation."}
      ]
    },
    {
      "id": "formats",
      "title": "regen-formats: parsers, writers, metrics",
      "description": "Every format is a feature. json is the base the others select.",
      "layout": {"kind":"architecture","direction":"down"},
      "size": "fit",
      "nodes": [
        {"id":"requirements","label":"Requirements view","technical":"requirements::view","description":"One view of items, links and documents that each requirements format implements through the Format trait: ReqIF, reStructuredText with needs, needs.json, SysML v2."},
        {"id":"profile","label":"Name a profile","technical":"Profile","description":"id() gives the profile id and available() says whether this build compiled the format in. A requirements profile answers available() once its feature is selected and its implementation is present."},
        {"id":"json","label":"Read JSON exactly","technical":"json::Document","description":"Unique member names, exact decimal tokens and a byte range for every value. No serde_json::Value on the data path."},
        {"id":"entry","label":"Four entry points","technical":"source_units, serialize, compare, render_markdown","focal":true,"description":"source_units streams the source inventory to a visitor; serialize writes the profile's one spelling; compare evaluates a selected equivalence; render_markdown gives CommonMark HTML."},
        {"id":"provider","label":"Join a registry","technical":"provider::FormatProvider","description":"with_descriptor builds the descriptor for the exact embedding. FormatProvider::new(descriptor, profile) is the OperationProvider you register in regen-build.","data":{"kind":"component","role":"boundary"}},
        {"id":"rules","label":"Rule tables as data","technical":"rules::Table","description":"rules::all and rules::adapter give the compiled tables. Table::parse, conflicts and check analyse a supplied one. Conversions never consult a table.","data":{"kind":"component","role":"input"}},
        {"id":"model","label":"Format models","technical":"model::Model","description":"model::declared(profile) gives the kinds a profile's extractor emits, each with a format-neutral class."},
        {"id":"measure","label":"Measure a transformation","technical":"measure::conversion, pair, set","description":"conversion for one executed conversion, pair for a supplied candidate, set for a frozen population, trace for the element trace, agreement and laws for references and round trips."}
      ],
      "edges": [
        {"id":"profile-entry","from":"profile","to":"entry","label":"SELECTS"},
        {"id":"json-entry","from":"json","to":"entry","description":"json is the base feature every other format selects."},
        {"id":"entry-provider","from":"entry","to":"provider","label":"WRAPPED AS"},
        {"id":"provider-measure","from":"provider","to":"measure","label":"RECORDS"},
        {"id":"rules-measure","from":"rules","to":"measure","description":"Rule metrics are read against a table."},
        {"id":"model-measure","from":"model","to":"measure","description":"Kind metrics are read against a model."},
        {"id":"requirements-profile","from":"requirements","to":"profile","label":"ADDS PROFILES","optional":true}
      ]
    },
    {
      "id": "build",
      "title": "regen-build: evaluate and install",
      "description": "The evaluator needs no parser. json and executable are separate features.",
      "layout": {"kind":"architecture","direction":"down","groups":[
        {"id":"feature","label":"Behind a feature"}
      ]},
      "size": "fit",
      "nodes": [
        {"id":"capture","label":"Authorize a root, capture","technical":"host::HostRoot","description":"authorize selects a root you control. capture reads one file below it. observe_package reads the running executable for its package identity."},
        {"id":"registry","label":"Register providers","technical":"ProviderRegistry","description":"register(node, provider, identity, limits), then bind_node for each plan node. Compiled and executable providers resolve by full identity through this one registry.","data":{"kind":"component","role":"boundary"}},
        {"id":"evaluate","label":"Evaluate a plan","technical":"evaluate","focal":true,"description":"evaluate(plan, request_id, reader, registry, cancel) returns an Evaluation with its accepted generation, or a failure with the provider's diagnostics."},
        {"id":"staging","label":"Stage declared outputs","technical":"StagingSink","description":"Accepts only declared streams within their bounds. A failed, duplicate or unfinished stream poisons the whole generation."},
        {"id":"accepted","label":"Accept a generation","technical":"AcceptedGeneration","description":"The complete inventory of one evaluation: every declared output present and identified."},
        {"id":"install","label":"Install and observe","technical":"HostRoot::install","description":"Stages, reads back and replaces the destination tree. InstallObservation says old, new or uncertain; recover acts on a retained journal."},
        {"id":"assurance","label":"Assurance experiments","technical":"assurance::evaluate_bound","description":"Runs precommitted forward, extractor, inverse and comparator stages through the same registry and evaluator."},
        {"id":"executable","label":"Local executable adapters","technical":"executable::Registration","group":"feature","description":"Feature executable. An explicit registration with a pinned runtime closure and framed transport, entered with register_executable.","data":{"kind":"component","role":"boundary"}}
      ],
      "edges": [
        {"id":"capture-evaluate","from":"capture","to":"evaluate","description":"The evaluator reads the captured bytes, exactly."},
        {"id":"registry-evaluate","from":"registry","to":"evaluate","label":"PROVIDERS"},
        {"id":"evaluate-staging","from":"evaluate","to":"staging","label":"STREAMS"},
        {"id":"staging-accepted","from":"staging","to":"accepted","label":"COMPLETE SET"},
        {"id":"accepted-install","from":"accepted","to":"install","label":"GENERATION"},
        {"id":"assurance-evaluate","from":"assurance","to":"evaluate","description":"An experiment runs its stages through the same evaluator."},
        {"id":"executable-registry","from":"executable","to":"registry","optional":true,"description":"register_executable enters an executable adapter into the same registry."}
      ]
    },
    {
      "id": "render",
      "title": "regen-render: templates, sites, diagrams",
      "description": "html is the base feature: site, graph, diagram and exploration each select it.",
      "layout": {"kind":"architecture","direction":"down","groups":[
        {"id":"profiles","label":"Profiles of RenderProvider","description":"provider::RenderProvider is an ordinary OperationProvider with the profiles Context, Tera and Html. There is no renderer registry of its own."},
        {"id":"composed","label":"Composed behind a feature"}
      ]},
      "size": "fit",
      "nodes": [
        {"id":"encode","label":"Encode for the place","technical":"encode::encode","group":"profiles","description":"Profile Context: HTML text, JSON, CSS string, JavaScript string or module, plain text. The caller selects the context; a file extension selects nothing."},
        {"id":"template","label":"Tera, observed","technical":"template::render","group":"profiles","description":"Profile Tera, feature tera. The vendored Tera reports which expression read which value at its own parser and call stack."},
        {"id":"html","label":"Parse and compare HTML","technical":"html::parse","group":"profiles","description":"Profile Html, feature html. The vendored html5ever tokenizer and tree builder with a ledger of original source positions; compare and minify work on its tree. html::validate gives the same verdict without the ledger, for format validators."},
        {"id":"site","label":"Compose a site","technical":"site::render","group":"composed","focal":true,"description":"Feature site, which selects html and tera. plan_outputs declares every page, then render writes them: routes, languages, navigation and copied files."},
        {"id":"diagram","label":"Draw diagrams","technical":"diagram::render","group":"composed","description":"With the diagram feature, decode and validate check the diagram. Use render for standalone output or render_fragment for a figure on a page."},
        {"id":"showcase","label":"Showcase and explorer","technical":"showcase, explorer","group":"composed","description":"Feature diagram. showcase::render_fragment shows computed artifacts; explorer::from_records fills the coverage scene from a trace and metrics."},
        {"id":"graph","label":"Present a graph","technical":"graph::render","group":"composed","description":"Feature graph. HTML and SVG for supplied regen.graph/1 data."},
        {"id":"exploration","label":"Stories and scenes","technical":"exploration","group":"composed","description":"Feature exploration. exploration::render_fragment gives a read-only guided story for a documentation page."}
      ],
      "edges": [
        {"id":"template-site","from":"template","to":"site","label":"FILLED PAGES"},
        {"id":"html-site","from":"html","to":"site","label":"PARSED PAGES"},
        {"id":"diagram-showcase","from":"diagram","to":"showcase","label":"PALETTE"}
      ]
    },
    {
      "id": "dev",
      "title": "regen-dev: watch and preview",
      "description": "Without a feature: capture, watch and an in-memory read-only view. HTTP is a feature.",
      "layout": {"kind":"architecture","direction":"down"},
      "size": "fit",
      "nodes": [
        {"id":"watch","label":"Watch named sources","technical":"watch::Watch","description":"Sources lists the files to poll; a Builder builds and a Publisher publishes. There is no filesystem watcher: polling is bounded."},
        {"id":"generation","label":"Admit a generation","technical":"Generation","description":"Generation::admit: only a complete installed inventory, read back, becomes a generation the view may serve."},
        {"id":"view","label":"Answer GET and HEAD","technical":"View::respond","focal":true,"description":"Serves accepted output and a status document, and keeps the last good generation when a build fails. It has no route that rebuilds, writes or authenticates."},
        {"id":"http","label":"Serve on loopback","technical":"http","description":"Feature http: Axum, Hyper and Tokio. http::bind, then http::serve_bound; HTTP/1 only, no TLS."},
        {"id":"directory","label":"Publish to a directory","technical":"directory","description":"directory::DirectoryPublisher: an explicit export of the accepted output for a server you configure yourself."},
        {"id":"service","label":"Documentation sessions","technical":"service::Session","description":"The inspection and development profiles behind regen inspect and regen docs-dev. service_run::run needs http; byte_inventory needs inspection."},
        {"id":"editor","label":"Editor catalog","technical":"editor","description":"Feature editor. editor::create writes a private catalog that maps generated pages back to their sources, kept outside every served route.","data":{"kind":"component","role":"store"}}
      ],
      "edges": [
        {"id":"watch-generation","from":"watch","to":"generation","label":"BUILT OUTPUT"},
        {"id":"generation-view","from":"generation","to":"view","label":"ACCEPTED"},
        {"id":"view-http","from":"view","to":"http","label":"RESPONSES"},
        {"id":"watch-directory","from":"watch","to":"directory","description":"An export of the accepted output."},
        {"id":"service-http","from":"service","to":"http","description":"A session answers through the same transport."},
        {"id":"service-editor","from":"service","to":"editor","description":"A development session writes the editor catalog."}
      ]
    },
    {
      "id": "cli",
      "title": "regen-cli: the regen executable",
      "description": "Command families. An arrow points from a family to the one it reuses.",
      "layout": {"kind":"architecture","direction":"down","groups":[
        {"id":"transform","label":"Transform and measure"},
        {"id":"render","label":"Render and preview"},
        {"id":"expert","label":"Release and expert"}
      ]},
      "size": "fit",
      "nodes": [
        {"id":"json","label":"JSON operations","technical":"select, extract-text, project, …","group":"transform","description":"Always built. The seven baseline operations of regen-build over one JSON document."},
        {"id":"formats","label":"Format commands","technical":"normalize, convert, roundtrip","group":"transform","focal":true,"description":"JSON always; another format with its feature. One conversion path through the provider registry."},
        {"id":"measure","label":"Measuring commands","technical":"rules, model, measure, trace, capabilities","group":"transform","description":"Run the same conversion and read the records it wrote; trace follows every element, also through a chain; capabilities says what the build offers. measure --explore needs diagram."},
        {"id":"mcp","label":"MCP server","technical":"regen mcp","group":"transform","description":"Feature mcp, in the default build. Ten tools over supplied bytes or files under a root the operator fixes; input schemas in contracts/mcp/."},
        {"id":"commands","label":"Rendering commands","technical":"render, site, watch, graph, diagram","group":"render","description":"site for render and site, watch and watch-http for watch, graph and diagram for theirs."},
        {"id":"project","label":"Project commands","technical":"init, run, preview","group":"render","description":"Starter projects from starters/. run needs site; preview needs watch-http."},
        {"id":"docs","label":"Documentation commands","technical":"docs-dev, documentation, inspect","group":"render","description":"Feature documentation: the Markdown adapter, fenced figures, the showcase and the development service."},
        {"id":"expert","label":"Expert commands","technical":"build, transform, recover, …","group":"expert","description":"Explicit plans, declarations and receipts: build, transform, verify-inventory, recover, identity, and the executable-* commands with the executable feature."}
      ],
      "edges": [
        {"id":"formats-measure","from":"formats","to":"measure","label":"SAME PATH","relation":"dependency"},
        {"id":"measure-mcp","from":"measure","to":"mcp","label":"SAME RECORDS","relation":"dependency"},
        {"id":"commands-project","from":"commands","to":"project","label":"RUN, PREVIEW","relation":"dependency"},
        {"id":"commands-docs","from":"commands","to":"docs","label":"SITE, FIGURES","relation":"dependency"},
        {"id":"json-expert","from":"json","to":"expert","label":"FULL CONTROLS","relation":"dependency"}
      ]
    },
    {
      "id": "state",
      "title": "regen-state: pure state models",
      "description": "No persistence, clock or authentication. Built as a Rust library and as a WebAssembly module.",
      "layout": {"kind":"architecture","direction":"down"},
      "size": "fit",
      "nodes": [
        {"id":"contracts","label":"Frozen model shapes","technical":"contracts","description":"ModelIdentity, ModelCall, ModelResult, Head and Snapshot, borrowed like the regen-core contracts."},
        {"id":"pure","label":"The model trait","technical":"PureModel","description":"identity() and evaluate(call, reader, cancel, sink). A model validates, reduces and projects; it commits nothing.","data":{"kind":"component","role":"boundary"}},
        {"id":"wire","label":"Strict wire and bundles","technical":"wire, bundle","description":"Closed owning storage with strict JSON. bundle::encode, decode and evaluate frame one call the same way for native code and WebAssembly."},
        {"id":"registry","label":"Register observed bytes","technical":"Registry::register","focal":true,"description":"Compares each model, schema, toolchain and dependency binding with the Observations the host supplies. evaluate then runs exactly the registered identity."},
        {"id":"models","label":"Supplied models","technical":"TwoChannel, Logo","description":"example::TwoChannel and logo::Logo always; four_part and diagram_palette behind their features."},
        {"id":"store","label":"Current-state wire","technical":"store","description":"StateEnvelope, Command, RequestWindow, MutationReceipt and CommittedState, built on Head and Snapshot; revisions::head_sha256 hashes a head. Storage itself lives in regen-host."},
        {"id":"wasm","label":"The same model in a browser","technical":"cdylib, regen_call","description":"The model compiles to a WebAssembly library without imports. browser-host packages the JavaScript transport for an asset inventory."}
      ],
      "edges": [
        {"id":"contracts-pure","from":"contracts","to":"pure","label":"SHAPES"},
        {"id":"pure-registry","from":"pure","to":"registry","label":"MODEL"},
        {"id":"wire-registry","from":"wire","to":"registry","description":"A decoded call enters the registry."},
        {"id":"models-registry","from":"models","to":"registry","description":"Each supplied model is registered like any other."},
        {"id":"models-wasm","from":"models","to":"wasm","description":"The same model source compiles to WebAssembly."}
      ]
    },
    {
      "id": "host",
      "title": "regen-host: current-state storage",
      "description": "No HTTP, scheduler or effect. JSON files always; YAML and SQLite are features.",
      "layout": {"kind":"architecture","direction":"down"},
      "size": "fit",
      "nodes": [
        {"id":"auth","label":"Native authentication","technical":"Authentication","description":"The embedding host checks real principal, session and clock observations. A string from a request never becomes a NativeObservation.","data":{"kind":"component","role":"boundary"}},
        {"id":"models","label":"Admitted models","technical":"model::Models","description":"An admitted regen-state Registry with its resources and reader. Validation, reduction, project and snapshot are ordinary registered calls."},
        {"id":"host","label":"One host, one store","technical":"Host<B: Store>","focal":true,"description":"initialize, read, mutate, reconcile, resolve_uninstalled, export and import. A mutation names the head it expects."},
        {"id":"store","label":"The store trait","technical":"backend::Store","description":"transaction and reconcile under the native lock. Memory is the built-in store and is not durable.","data":{"kind":"component","role":"boundary"}},
        {"id":"file","label":"JSON and YAML files","technical":"file::FileStore","description":"JSON always; YAML with the yaml feature.","data":{"kind":"component","role":"store"}},
        {"id":"sqlite","label":"SQLite","technical":"sqlite::Sqlite","description":"Feature sqlite, with a bundled, pinned rusqlite.","data":{"kind":"component","role":"store"}},
        {"id":"engine","label":"Bridge to an engine","technical":"engine::Bridge","description":"Owning storage for the common Engine* wire and a bridge to an engine you bind: snapshot, submit, reconcile, next. No scheduler and no replay.","data":{"kind":"component","role":"boundary"}}
      ],
      "edges": [
        {"id":"auth-host","from":"auth","to":"host","description":"Every call carries a native authentication observation."},
        {"id":"models-host","from":"models","to":"host","description":"The host validates and reduces through admitted models."},
        {"id":"host-store","from":"host","to":"store","label":"TRANSACTION"},
        {"id":"store-file","from":"store","to":"file","description":"A store implementation."},
        {"id":"store-sqlite","from":"store","to":"sqlite","optional":true,"description":"A store implementation, with the sqlite feature."}
      ]
    },
    {
      "id": "assets",
      "title": "regen-assets: asset providers",
      "description": "Opaque copy without a feature. Engines for CSS, JavaScript and Sass are yours to supply.",
      "layout": {"kind":"architecture","direction":"down"},
      "size": "fit",
      "nodes": [
        {"id":"language","label":"Select the language","technical":"Language","description":"Copy, Css, Javascript, Scss or Sass, chosen by the constructor and never from a file name.","data":{"kind":"component","role":"input"}},
        {"id":"inventory","label":"Plan an inventory","technical":"inventory::Config","description":"FilePlan and ResourcePlan declare every file and prerequisite; source_units lists the source inventory.","data":{"kind":"component","role":"input"}},
        {"id":"engine","label":"Bring an engine","technical":"Engine, EngineSession","description":"The two traits a CSS, JavaScript or Sass engine implements. Copy needs none.","data":{"kind":"component","role":"boundary"}},
        {"id":"provider","label":"The asset provider","technical":"AssetProvider::new","focal":true,"description":"AssetProvider::new(descriptor, language, engine) is an ordinary OperationProvider for a regen-build registry.","data":{"kind":"component","role":"boundary"}},
        {"id":"native","label":"Native engine host","technical":"native::NativeEngine","description":"Feature native. Runs pinned esbuild and Dart Sass workers through regen-build's executable host. Nothing is downloaded or built."}
      ],
      "edges": [
        {"id":"language-provider","from":"language","to":"provider","label":"SELECTS"},
        {"id":"inventory-provider","from":"inventory","to":"provider","description":"The provider's configuration."},
        {"id":"engine-provider","from":"engine","to":"provider","description":"The engine evaluates CSS, JavaScript and Sass."},
        {"id":"native-engine","from":"native","to":"engine","label":"IMPLEMENTS","optional":true}
      ]
    },
    {
      "id": "db",
      "title": "regen-db: typed database snapshots",
      "description": "A codec and a comparator. It opens no database.",
      "layout": {"kind":"architecture","direction":"down"},
      "size": "fit",
      "nodes": [
        {"id":"profiles","label":"Semantic profiles","technical":"PG, SQLITE, COMMON","description":"regen.db.pg-relational/1 and regen.db.sqlite-relational/1. The common profile needs the common-relational feature and an explicit selection.","data":{"kind":"component","role":"input"}},
        {"id":"codec","label":"Encode and decode tables","technical":"codec::encode_table","description":"encode_table, decode_table, logical_inventory and verify_package. Canonical typed text; integers never pass through floating point."},
        {"id":"compare","label":"Compare schemas and rows","technical":"compare::schemas, rows","description":"A typed comparison selected separately from the codec."},
        {"id":"providers","label":"Two providers","technical":"provider::*","focal":true,"description":"CodecProvider and ComparatorProvider are ordinary OperationProviders. The wire shapes are regen-core's Db* contracts.","data":{"kind":"component","role":"boundary"}},
        {"id":"extract","label":"Source extraction","technical":"provider::SourceExtractor","description":"Feature source-extraction. Source inventories and complete codec reports for an assurance experiment.","data":{"kind":"component","role":"optional"}}
      ],
      "edges": [
        {"id":"profiles-codec","from":"profiles","to":"codec","description":"The profile selects the type policy."},
        {"id":"codec-providers","from":"codec","to":"providers","label":"CODEC"},
        {"id":"compare-providers","from":"compare","to":"providers","description":"ComparatorProvider."},
        {"id":"extract-providers","from":"extract","to":"providers","optional":true,"description":"With the source-extraction feature."}
      ]
    }
  ]
}
```

### Linked into regen, or embedded by you

Use [Feature sets and builds](features.md) to identify the features your command needs. A standalone helper can participate in a build without becoming a dependency of the executable.

| Crate | In the `regen` executable | Target |
| --- | --- | --- |
| `regen-core` | Always | Library |
| `regen-formats` | Always, with `json`; each further format by feature | Library |
| `regen-build` | Always, with `json`; `executable` by feature | Library |
| `regen-dev` | Always, with `editor`; `refresh`, `http` and `inspection` by feature | Library |
| `regen-render` | With `site` (default), `graph`, `diagram`, `html-convert`, `highlight` or `fonts` | Library |
| `regen-cli` | Is the executable | Binary `regen` |
| `regen-state` | With `site` (default) | Library, also built as a WebAssembly module (`rlib`, `cdylib`) |
| `regen-host` | Never | Library |
| `regen-assets` | Never | Library |
| `regen-db` | With `sql` | Library |
| `regen-site-images` | Never | Standalone helper binary and library, built from a checkout |

`cargo tree --offline --locked -e normal -p regen-cli` lists the closure of a build; add `--no-default-features` or `--features NAMES` for another one.

### Vendored forks

These forks sit outside the workspace. The ten publishable crates use the versions listed below.

| Package | Version | Selected by |
| --- | --- | --- |
| `regen-vendor-granit-parser` | `2.0.0-regen.3` | `regen-formats/yaml` |
| `regen-vendor-serde-saphyr` | `2.0.0-regen.2` | `regen-formats/yaml` |
| `regen-vendor-html5ever` | `0.40.1-regen.2` | `regen-render/html` via html5ever |
| `regen-vendor-markup5ever` | `0.40.0-regen.2` | `regen-render/html` via html5ever |
| `regen-vendor-pest` | `2.9.4-regen.2` | `regen-render/tera` via Tera |
| `regen-vendor-pest-derive` | `2.9.4-regen.2` | `regen-render/tera` via Tera |
| `regen-vendor-pest-generator` | `2.9.4-regen.2` | `regen-render/tera` via Tera |
| `regen-vendor-pest-meta` | `2.9.4-regen.2` | `regen-render/tera` via Tera |
| `regen-vendor-tera` | `1.20.1-regen.3` | `regen-render/tera` via Tera |

`regen-site-images` and its two forks, `regen-vendor-image` and `regen-vendor-zune-jpeg`, are built from the checkout only. See the [site image helper](../../providers/site-images/README.md).

The [browser observation adapter](../../extensions/regen-browser/README.md) runs on Node, not as a Rust crate. It is separate from the [browser inspector for VSCodium](../edit-from-browser.md).

## Dependencies between crates

Each row lists the direct dependencies in a crate's manifest, excluding development dependencies. Read **Used by** to find callers affected by a change. Workspace dependents take every crate with `default-features = false`.

| Crate | Always depends on | With a feature | Used by |
| --- | --- | --- | --- |
| `regen-core` | No ReGen crate | None | Every crate |
| `regen-formats` | core | None | build (`json`), render, dev (`editor`, `inspection`, `ordinary`), cli, state, host, assets, db (`source-extraction`) |
| `regen-build` | core | formats (`json`) | dev, cli, assets (`native`) |
| `regen-render` | core, formats | None | cli (`site`, `graph`, `diagram`, `html-convert`, `highlight`, `fonts`), state (`four-part`, `diagram-palette`) |
| `regen-dev` | core, build | formats (`editor`, `inspection`, `ordinary`) | cli |
| `regen-cli` | core, formats, build, dev | render, state (`site`), db (`sql`) | Nothing |
| `regen-state` | core, formats | render (`four-part`, `diagram-palette`) | host, cli (`site`) |
| `regen-host` | core, state, formats | None | None |
| `regen-assets` | core, formats | build (`native`) | None |
| `regen-db` | core | formats (`source-extraction`) | cli (`sql`) |

## Crate by crate

The tables pair the entry points in each crate's `src/lib.rs` or executable with the features in its `Cargo.toml`, the contracts it owns and the tests that exercise them. See [Crates](../crates.md) for quickstarts and [Architecture and integration](architecture.md) for ownership and integration order.

### `regen-core`

| | |
| --- | --- |
| Role | Byte identities and the frozen contracts every crate shares |
| Call | `sha256`, `StreamHasher`; `ArtifactStorage::{capture, verify}`, `BindingStorage`; traits `OperationProvider`, `ArtifactReader`, `OutputSink`, `Cancellation`; `InvocationContext`, `BorrowedReader`, `BoundedBytes`, `ByteLedger`; `Limits::{bounded, validate}`; `coordinates`; modules `contracts`, `graph`, `capacity`, `unit_identity` |
| Owns | `crates/regen-core/contracts/`: `common.schema.json` (`common:1`) and `common-v2.schema.json` (`common:2`), `profiles.json`, `empty-inventories.schema.json`, the compact carrier schemas, `transformation-metrics.schema.json` and `element-trace.schema.json` |
| Features | None |
| Tests | `crates/regen-core/tests/`: `graph.rs`, `limits.rs`, `measure_contracts.rs` |
| Page | [`regen-core`](../../crates/regen-core/README.md) |

### `regen-formats`

| | |
| --- | --- |
| Role | Source-bound parsers, writers, extractors and comparators, the checked conversions, and the metrics over them |
| Call | `Profile::{id, available}`; `source_units`, `serialize`, `compare`, `render_markdown`; `json::Document`; `provider::{FormatProvider, with_descriptor}`; `rules::{all, adapter, Table}`; `model::{declared, Model}`; `measure::{conversion, pair, refusal, set, agreement}`, `measure::trace`, `measure::laws`; `source_index` |
| Owns | `crates/regen-formats/contracts/`: `config`, `results`, `conversion` and `loss` schemas, `commonmark-html-policy.json`, `csv-profile.json` (`csv-rfc4180-header-utf8`), `html-profile.json` (`whatwg-html-body-fragment-utf8-noscript`), `xml-profiles.json` (`xml10-ns10-utf8` and `xhtml10-entities-utf8`), `requirements/sysml-api-profile.json` (`sysml20-api-20250201-elements`), and the measuring inputs `adapter-rules`, `format-model`, `measure-cases`, `element-list`, `rule-trace`; `requirements/` holds the requirements contracts |
| Features | One per format: [format features](features.md#regen-formats) |
| Tests | `crates/regen-formats/tests/`: per-format regressions, `profiles.rs`, `measure.rs`, `measure_pairs.rs`, `upstream.rs` against the pinned suites, `upstream_pins.rs`; unit tests beside `rules.rs` and `model.rs` hold tables and models to the code |
| Page | [`regen-formats`](../../crates/regen-formats/README.md); profiles and conversions: [Format profiles and providers](formats.md) |

### `regen-build`

| | |
| --- | --- |
| Role | Parser-independent provider registry and evaluator, staged acceptance, host installation and recovery, assurance experiments; optional executable adapters |
| Call | `host::HostRoot::{authorize, capture, observe_package, install, recover}`; `ProviderRegistry::{register, bind_node, register_executable}`; `evaluate`; `DeclarationStorage`, `StagingSink`, `AcceptedGeneration`, `PayloadStore`; `PackageIdentity`, `ExecutionIdentity`; `assurance::evaluate_bound`; with `json`: `baseline`, `wire::with_plan`, `json::with_registry`, `verify_inventory_json`; with `executable`: `executable::{Registration, ExecutableProvider, catalog}` |
| Owns | No schema directory: plans, declarations and reports use the `regen-core` common schema. Defined in code: the installation journal `regen.installation/2`, the registration `regen.local-executable/2` |
| Features | `json`, `executable`: [features](features.md#regen-build) |
| Tests | `crates/regen-build/tests/`: `dag.rs`, `baseline.rs`, `compiled.rs`, `assurance*.rs`, `executable.rs` with its Python fixtures, `verification.rs`, `native_memory.rs` |
| Page | [`regen-build`](../../crates/regen-build/README.md); [Operations](operations.md), [Installation and recovery](installation.md), [Assurance experiments](assurance.md), [Executable adapters](adapters.md) |

### `regen-render`

| | |
| --- | --- |
| Role | Templates, HTML, site composition, diagrams, graphs, guided stories and the coverage explorer, each behind a feature |
| Call | `provider::{RenderProvider, Profile}`; `encode::encode`; `syntax::highlight`; `SourceSpan::bind`; with `tera`: `template::{render, source_units, validate_source}`; with `html`: `html::{parse, validate, validity_reservation, fragment_identifiers, compare, minify}`; with `site`: `site::{plan_outputs, render}`; with `diagram`: `diagram::{decode, validate, render, render_fragment, render_fragment_with_context}`, `diagram::provider::{with_descriptor, with_descriptor_for}`, `showcase::render_fragment`, `explorer::from_records`; with `graph`: `graph::{render, product_maximum, Sizes}`, `graph::provider::{with_descriptor, with_descriptor_for}`; with `exploration`: `exploration::render_fragment`; `viewport::{COMPONENT_CSS, COMPONENT_JS, Context}`; with `terms`: `terms::{Glossary::decode, Glossary::page, Page::annotate, Glossary::render_page, Glossary::data_script, references}`; with `review`: `review::render` |
| Owns | `crates/regen-render/contracts/`: `config`, `results`, `escaping`, `domain` and the HTML policy schemas; `site*.schema.json`; `diagram*.schema.json` with the palette contracts; `graph*.schema.json`; `exploration.schema.json`; `glossary.schema.json`; `viewport-context`, `static-showcase` and `coverage-scene` schemas |
| Features | `html`, `tera`, `site`, `graph`, `diagram`, `exploration`, `terms`, `review`: [features](features.md#regen-render) |
| Tests | `crates/regen-render/tests/`: HTML, template, site and graph regressions, the upstream html5lib, Tera and CommonMark suites, and browser checks in `*.browser.mjs`; unit tests in `src/diagram/tests.rs` |
| Page | [`regen-render`](../../crates/regen-render/README.md); [Diagram contract](diagrams.md), [Exploration contract](exploration.md), [Glossaries and term help](glossary.md) |

### `regen-dev`

| | |
| --- | --- |
| Role | Watch, accepted generations and a read-only view for preview and documentation sessions |
| Call | `View::{new, respond, status}`; `Generation::admit`; `watch::{Watch, Builder, Publisher, Sources, Cancel}`; `directory::DirectoryPublisher`; `service::{Session, Inventory}`; with `http`: `http::{bind, serve_bound}`, `service_run::run`; with `inspection`: `service_inventory::{byte_inventory, artifact_inventory}`; with `editor`: `editor::create`; with `ordinary`: `ordinary::OrdinaryBuilder` |
| Owns | The status document at `/__regen/status.json` |
| Features | `refresh`, `http`, `inspection`, `editor`, `ordinary`: [features](features.md#regen-dev). The watch loop that drives `OrdinaryBuilder` is an executable example (`--features ordinary --example ordinary`), not a library function. |
| Tests | `crates/regen-dev/tests/`: `behavior.rs`, `ordinary.rs`, `client.test.cjs`; unit tests in `src/*_tests.rs` |
| Page | [`regen-dev`](../../crates/regen-dev/README.md) |

### `regen-cli`

| | |
| --- | --- |
| Role | The executable `regen`: feature selection and composition of the crates above. No library target |
| Call | The commands in the [CLI contract](cli.md); `regen mcp`, in the default build: [Commands, MCP tools and skills](interfaces.md) |
| Owns | `crates/regen-cli/contracts/mcp/`: the ten closed tool input schemas; `crates/regen-cli/starters/`: the site and report starter projects that `regen init` writes |
| Features | The product features: [the `regen` executable](features.md#the-regen-executable) |
| Tests | `crates/regen-cli/tests/`: `simple.rs`, `formats.rs`, `measure.rs`, `measure_candidate.rs`, `compact_records.rs`, `capabilities.rs`, `views.rs`, `trace_chain.rs`, `mcp.rs`, `mcp_parity.rs`, `skills.rs`, `site.rs`, `projects.rs`, `graph.rs`, `offline.rs`; unit tests in `src/*_tests.rs` |
| Page | [`regen-cli`](../../crates/regen-cli/README.md) |

### `regen-state`

| | |
| --- | --- |
| Role | A pure reducer, validator and projector. One model source for native code and WebAssembly |
| Call | `contracts::{PureModel, ModelIdentity, ModelCall, ModelResult, Head, Snapshot}`; `Registry::{register, evaluate}` with `Observations`; `wire`, `bundle::{encode, decode, evaluate}`; `store::{StateEnvelope, Command, MutationReceipt, CommittedState}`; `revisions::head_sha256`; `capacity::CapacityProfile`; the models `example::TwoChannel` and `logo::Logo` |
| Owns | `crates/regen-state/contracts/`: `state`, `command`, `projection`, `snapshot` and `model-capacity` schemas, `model.json`, `numeric.json`, and one set each under `logo/`, `four-part/` and `diagram-palette/` |
| Features | `builtin-model-wasm` (default), `model-capacity-large`, `browser-host`, `four-part`, `diagram-palette`: [features](features.md#regen-state) |
| Tests | `crates/regen-state/tests/`: `model.rs`, `boundaries.rs`, `logo.rs`, `four_part*.rs`, `diagram_palette.rs`, and the browser runners `browser.test.mjs`, `capacity_profiles.mjs` |
| Page | [`regen-state`](../../crates/regen-state/README.md) |

### `regen-host`

| | |
| --- | --- |
| Role | Current-state transactions over one store, with native authentication observations |
| Call | `Host::{initialize, read, mutate, reconcile, resolve_uninstalled, export, import}`; traits `Authentication` and `backend::Store`; `backend::Memory`, `file::FileStore`; `model::Models`; `engine::Bridge`; with `sqlite`: `sqlite::Sqlite` |
| Owns | No schema directory: it stores the frozen `regen-state` wire inside a closed storage envelope (`storage::Stored`) |
| Features | `yaml`, `sqlite`: [features](features.md#regen-host) |
| Tests | `crates/regen-host/tests/`: `current_state.rs`, `engine.rs` |
| Page | [`regen-host`](../../crates/regen-host/README.md) |

### `regen-assets`

| | |
| --- | --- |
| Role | Asset providers: opaque copy, and CSS, JavaScript and Sass transforms through engines you supply |
| Call | `AssetProvider::new(descriptor, language, engine)`; `Language`; traits `Engine`, `EngineSession`; `inventory::{Config, source_units}`; with `native`: `native::NativeEngine` |
| Owns | `extensions/regen-assets/contracts/`: `config.schema.json`, `result.schema.json`, `source-loss.json` |
| Features | `native`: [features](features.md#extensions) |
| Tests | `extensions/regen-assets/tests/`: `inventory.rs`, `provider.rs`, `ordinary_host.rs`, `native.rs`, `upstream_native.rs`, `upstream_pins.rs`; `conformance/` holds the grammar seeds |
| Page | [`regen-assets`](../../extensions/regen-assets/README.md) |

### `regen-db`

| | |
| --- | --- |
| Role | A typed database snapshot codec and a schema and row comparator. It opens no database |
| Call | `provider::{CodecProvider, ComparatorProvider}`; `codec::{encode_table, decode_table, logical_inventory, verify_package}`; `compare::{schemas, rows}`; `table_id`, `logical_digest`; the profile ids `PG`, `SQLITE`, `COMMON`; with `source-extraction`: `provider::SourceExtractor` |
| Owns | `extensions/regen-db/contracts/`: `config`, `result` and `validator-config` schemas, `profiles.json`, `codec-spec.md`. The wire shapes are the `Db*` definitions of the `regen-core` common schema |
| Features | `common-relational`, `source-extraction`: [features](features.md#extensions) |
| Tests | `extensions/regen-db/tests/`: `codec.rs`, `policy.rs`, `provider.rs` |
| Page | [`regen-db`](../../extensions/regen-db/README.md) |

## Add a crate or a format

For a new format, add a feature and module to `regen-formats` and a variant to `Profile`. Document the selection in [format features](features.md#regen-formats) and the contract in [profiles](formats.md#profiles). Register the provider in the existing `ProviderRegistry`.

For a capability with its own dependencies, add a leaf crate that depends on `regen-core` and implements `OperationProvider`. Link it into the executable only through a `regen-cli` feature. Follow the [integration order](architecture.md#integration-order) to reuse the registry, evaluator and installer.
