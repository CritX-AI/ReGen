<!-- SPDX-License-Identifier: Apache-2.0 -->
# Architecture: crates and data flow

One executable, `regen`, composes five library [crates](glossary.md#crate), and every command takes the same path through them: capture the bytes you name, run a provider on them, install the complete result with its records. The figure follows those bytes; select a crate to read what it does there, open it to follow one task.

```regen-diagram
{
  "format": "regen.diagram/1",
  "id": "tasks-through-crates",
  "title": "From your bytes to an installed result",
  "description": "Select a step to read which crate does it; open it to follow one task through the crates.",
  "root": "flow",
  "views": [
    {
      "id": "flow",
      "title": "One path through the crates",
      "description": "Bands are crates, columns the order in which they act. regen-core lies under every band.",
      "layout": {"kind":"data_flow","lanes":[
        {"id":"cli","label":"regen-cli","description":"The regen executable: reads the command, composes the crates, prints one line."},
        {"id":"build","label":"regen-build","description":"Captures inputs, runs providers, installs results."},
        {"id":"providers","label":"regen-formats, regen-render","description":"The providers: parsers, writers, checked conversions and metrics; templates, pages, diagrams and the coverage explorer."},
        {"id":"dev","label":"regen-dev","description":"Watches named files and serves accepted output on loopback."}
      ],"steps":[
        {"id":"read","label":"Read"},
        {"id":"capture","label":"Capture"},
        {"id":"convert","label":"Convert"},
        {"id":"render","label":"Render"},
        {"id":"install","label":"Install"},
        {"id":"serve","label":"Serve"}
      ]},
      "size": "fit",
      "nodes": [
        {"id":"command","label":"Read the command","technical":"regen convert | measure | run","group":"cli","stage":"read","child":"tasks","description":"You name the formats, the input and a new output directory. A feature this build lacks stops here and names itself. Open to see the seven tasks the guide walks through.","data":{"kind":"component","role":"input"}},
        {"id":"capture","label":"Capture exact bytes","technical":"HostRoot::capture","group":"build","stage":"capture","description":"Every input is read once, inside the root, with its length and SHA-256. A file that changes during capture is refused (changed_source, exit 2). Later steps see only these bytes; the limits and identities come from regen-core."},
        {"id":"convert","label":"Convert and measure","technical":"FormatProvider, measure","group":"providers","stage":"convert","focal":true,"child":"convert","description":"Parses with exact numbers, converts under one checked mode, writes the result with three records and, when asked, counts what arrived."},
        {"id":"render","label":"Render pages and figures","technical":"template, site, diagram","group":"providers","stage":"render","child":"site","description":"Fills templates from your data, composes sites and guides, draws diagrams. Every value read is recorded against the bytes it wrote."},
        {"id":"install","label":"Install the whole result","technical":"stage, read back, swap","group":"build","stage":"install","description":"Stages every file, reads it back, then swaps the output directory in one step. A stop earlier leaves the previous output as it was.","data":{"kind":"component","role":"store"}},
        {"id":"preview","label":"Preview on save","technical":"regen preview, docs-dev","group":"dev","stage":"serve","child":"guide","description":"Rebuilds when a named file changes and serves only complete generations; a broken save keeps the last good page.","data":{"kind":"component","role":"optional"}}
      ],
      "edges": [
        {"id":"command-capture","from":"command","to":"capture","label":"PATHS"},
        {"id":"capture-convert","from":"capture","to":"convert","label":"EXACT BYTES"},
        {"id":"capture-render","from":"capture","to":"render","label":"DATA, TEMPLATE"},
        {"id":"convert-install","from":"convert","to":"install","label":"RESULT+RECORDS"},
        {"id":"render-install","from":"render","to":"install","label":"PAGES"},
        {"id":"install-preview","from":"install","to":"preview","label":"GENERATION"}
      ]
    },
    {
      "id": "tasks",
      "title": "What you do with ReGen",
      "description": "An arrow points from a task to one that reuses it.",
      "layout": {"kind":"architecture","direction":"down","groups":[
        {"id":"transform","label":"Transform and check","description":"regen-formats does the reading, writing and counting."},
        {"id":"build","label":"Build","description":"regen-render does the drawing; regen-dev serves the preview."}
      ]},
      "size": "fit",
      "nodes": [
        {"id":"convert","label":"Convert and measure","technical":"regen convert, regen measure","group":"transform","focal":true,"child":"convert","description":"Three crates: regen-cli reads the command, regen-build captures the input and installs the result, regen-formats parses, converts and counts."},
        {"id":"trace","label":"Trace a value","technical":"regen measure --trace --explore","group":"transform","child":"trace","description":"The measured conversion again, with one more record that links every element to the one it became, and a page drawn from that record by regen-render."},
        {"id":"verify","label":"Verify a claim","technical":"regen roundtrip","group":"transform","child":"verify","description":"Two conversions in a row and one comparison under the relation you chose. All files are installed together with the verdict."},
        {"id":"adapter","label":"Add a format","technical":"regen measure --candidate","group":"transform","child":"adapter","description":"Your converter runs outside ReGen and is measured with the same counts as a built-in conversion. When it is ready it joins the same provider registry."},
        {"id":"site","label":"Build a site or report","technical":"regen run, regen preview","group":"build","child":"site","description":"regen-render fills your templates from your data; regen-build installs public/; regen-dev rebuilds on save and serves the preview."},
        {"id":"guide","label":"Write a guide","technical":"regen docs-dev","group":"build","child":"guide","description":"regen-cli turns Markdown into pages and hands them to the site renderer. Fenced diagrams go through the diagram renderer."},
        {"id":"diagram","label":"Draw a diagram","technical":"regen diagram","group":"build","child":"diagram","description":"regen-render checks the book, places the boxes and writes one page. The same renderer draws the figures in a guide."}
      ],
      "edges": [
        {"id":"convert-trace","from":"convert","to":"trace","label":"ADDS A TRACE","relation":"dependency","description":"A trace is the measured conversion with one more record."},
        {"id":"convert-verify","from":"convert","to":"verify","relation":"dependency","description":"A round trip is the forward conversion followed by its inverse."},
        {"id":"convert-adapter","from":"convert","to":"adapter","relation":"dependency","description":"Your converter is measured with the metrics of a built-in conversion."},
        {"id":"site-guide","from":"site","to":"guide","label":"COMPOSES PAGES","relation":"dependency","description":"A guide is composed by the site renderer."},
        {"id":"diagram-guide","from":"diagram","to":"guide","label":"DRAWS FIGURES","relation":"dependency","description":"A regen-diagram fence is drawn by the diagram renderer."}
      ]
    },
    {
      "id": "convert",
      "title": "Convert and measure a document",
      "description": "regen-build frames the work: it captures before the provider runs and installs after. regen-core supplies the identities, limits and record shapes all three share.",
      "layout": {"kind":"data_flow","lanes":[
        {"id":"cli","label":"regen-cli","description":"Reads the command and prints the result."},
        {"id":"build","label":"regen-build","description":"Captures inputs and runs providers."},
        {"id":"formats","label":"regen-formats","description":"Parsers, writers, checked conversions and metrics."},
        {"id":"host","label":"regen-build","description":"Back in regen-build: installs the complete result."}
      ],"steps":[
        {"id":"read","label":"Read"},
        {"id":"capture","label":"Capture"},
        {"id":"convert","label":"Convert"},
        {"id":"measure","label":"Measure"},
        {"id":"install","label":"Install"}
      ]},
      "size": "fit",
      "nodes": [
        {"id":"command","label":"Read the command","technical":"regen measure --from json --to toml","group":"cli","stage":"read","description":"You name both formats; a file name decides nothing. A format this build was compiled without stops here and names the missing feature.","data":{"kind":"component","role":"input"}},
        {"id":"capture","label":"Capture the exact bytes","technical":"HostRoot::capture","group":"build","stage":"capture","description":"Reads the input once, inside the directory you ran the command in, with its length and SHA-256. Every later step works on these bytes. Parent directories, environment variables and the network are never consulted."},
        {"id":"evaluate","label":"Run the plan","technical":"ProviderRegistry, evaluate","group":"build","stage":"convert","description":"One registry holds every provider, built in or your own. The evaluator hands the provider its inputs and a bounded place to write."},
        {"id":"provider","label":"Parse, convert, write","technical":"FormatProvider","group":"formats","stage":"convert","focal":true,"description":"Parses with exact numbers and converts under one checked mode. It writes the result and three records: what was written, what was carried, which bytes came from where. A value with no counterpart stops the run and names its position."},
        {"id":"measure","label":"Count what arrived","technical":"measure::conversion","group":"formats","stage":"measure","description":"Reads the result and its records and counts: carried, same value, same place, rules exercised. Each number names what it was counted over. regen convert leaves this step out.","data":{"kind":"component","role":"optional"}},
        {"id":"install","label":"Install the whole directory","technical":"result.toml, three records, regen-metrics.json","group":"host","stage":"install","description":"Stages every file, reads it back, then swaps the output directory in one step. A refusal earlier leaves your previous output as it was. regen-cli then prints one line; exit 0 means the new directory is complete.","data":{"kind":"component","role":"store"}}
      ],
      "edges": [
        {"id":"to-capture","from":"command","to":"capture","label":"INPUT PATH"},
        {"id":"to-evaluate","from":"capture","to":"evaluate","label":"EXACT BYTES"},
        {"id":"to-provider","from":"evaluate","to":"provider","label":"INVOCATION"},
        {"id":"to-measure","from":"provider","to":"measure","label":"RESULT+RECORDS"},
        {"id":"to-install","from":"measure","to":"install","label":"STAGED FILES"}
      ]
    },
    {
      "id": "trace",
      "title": "Trace a value to its source",
      "description": "Capture and installation work as in Convert and measure.",
      "layout": {"kind":"data_flow","lanes":[
        {"id":"cli","label":"regen-cli"},
        {"id":"formats","label":"regen-formats"},
        {"id":"render","label":"regen-render","description":"Draws pages, figures and the coverage explorer."},
        {"id":"build","label":"regen-build"}
      ],"steps":[
        {"id":"read","label":"Read"},
        {"id":"convert","label":"Convert"},
        {"id":"link","label":"Link"},
        {"id":"draw","label":"Draw"},
        {"id":"install","label":"Install"}
      ]},
      "size": "fit",
      "nodes": [
        {"id":"command","label":"Ask for a trace","technical":"regen measure --inverse --trace --explore","group":"cli","stage":"read","data":{"kind":"component","role":"input"}},
        {"id":"convert","label":"Convert there and back","technical":"FormatProvider, twice","group":"formats","stage":"convert","child":"convert","description":"The measured conversion, then its declared inverse on the output it actually wrote."},
        {"id":"link","label":"Link every element","technical":"measure::trace","group":"formats","stage":"link","focal":true,"description":"One entry for each element of each file: its address, text and byte range, the element it became and the rule that carried it. A long file is listed in groups, and the record says so."},
        {"id":"scene","label":"Lay out the explorer","technical":"explorer::from_records","group":"render","stage":"draw","description":"Fills one scene from the trace and the metrics. The page draws and highlights; every count on it comes from a record. This step needs the diagram feature; without it the command stops with explore_unavailable and the two records hold the same facts.","data":{"kind":"component","role":"optional"}},
        {"id":"install","label":"Install records and page","technical":"regen-trace.json, explore.html","group":"build","stage":"install","description":"explore.html is one file with its script and styles inside, under a policy that loads nothing else.","data":{"kind":"component","role":"store"}}
      ],
      "edges": [
        {"id":"to-convert","from":"command","to":"convert","label":"FORMATS, INPUT"},
        {"id":"to-link","from":"convert","to":"link","label":"UNITS, RECORDS"},
        {"id":"to-scene","from":"link","to":"scene","label":"TRACE"},
        {"id":"trace-install","from":"link","to":"install","label":"TRACE RECORD"},
        {"id":"scene-install","from":"scene","to":"install","label":"ONE PAGE"}
      ]
    },
    {
      "id": "verify",
      "title": "Verify a round-trip claim",
      "description": "You fix the comparison first; the verdict is installed with every file it compared.",
      "layout": {"kind":"data_flow","lanes":[
        {"id":"cli","label":"regen-cli"},
        {"id":"formats","label":"regen-formats"},
        {"id":"check","label":"regen-cli","description":"Back in regen-cli: the comparison."},
        {"id":"build","label":"regen-build","description":"Installs the complete result."}
      ],"steps":[
        {"id":"state","label":"State"},
        {"id":"forward","label":"Forward"},
        {"id":"back","label":"Back"},
        {"id":"compare","label":"Compare"},
        {"id":"install","label":"Install"}
      ]},
      "size": "fit",
      "nodes": [
        {"id":"claim","label":"Fix the claim","technical":"regen roundtrip --relation bytes","group":"cli","stage":"state","description":"You choose what counts as the same before anything runs: json-values or bytes. --preformat native first writes the input in the writer's spelling and compares against that. regen-build captures the original, and it stays identified for the comparison.","data":{"kind":"component","role":"input"}},
        {"id":"forward","label":"Convert to TOML","technical":"json-to-toml-checked","group":"formats","stage":"forward","child":"convert"},
        {"id":"back","label":"Convert back to JSON","technical":"toml-to-json-checked","group":"formats","stage":"back","description":"Reads the TOML that the forward step wrote."},
        {"id":"compare","label":"Compare under the relation","technical":"--relation bytes | json-values","group":"check","stage":"compare","focal":true,"description":"bytes: the two files are identical. json-values: both are written in one spelling and compared, so number digits and member order still count."},
        {"id":"install","label":"Install files and verdict","technical":"regen-roundtrip.json","group":"build","stage":"install","description":"Forward output, reconstruction and verdict arrive together. A comparison that fails says so and leaves the earlier output in place.","data":{"kind":"component","role":"store"}}
      ],
      "edges": [
        {"id":"to-forward","from":"claim","to":"forward","label":"EXACT BYTES"},
        {"id":"to-back","from":"forward","to":"back","label":"ACTUAL TOML"},
        {"id":"to-compare","from":"back","to":"compare","label":"RECONSTRUCTION"},
        {"id":"to-install","from":"compare","to":"install","label":"VERDICT"}
      ]
    },
    {
      "id": "adapter",
      "title": "Add a format and measure your converter",
      "description": "Repeat steps two and three on a fixed set of cases until the counts say what you intend.",
      "layout": {"kind":"data_flow","lanes":[
        {"id":"you","label":"You"},
        {"id":"converter","label":"Your converter","description":"Runs outside ReGen until you register it."},
        {"id":"formats","label":"regen-formats"},
        {"id":"build","label":"regen-build"}
      ],"steps":[
        {"id":"declare","label":"Declare"},
        {"id":"run","label":"Run"},
        {"id":"measure","label":"Measure"},
        {"id":"register","label":"Register"}
      ]},
      "size": "fit",
      "nodes": [
        {"id":"declare","label":"Declare kinds and rules","technical":"regen model --check, regen rules --check","group":"you","stage":"declare","description":"Before code: the kinds of thing your format holds (regen.format-model/1) and what each becomes in the target (regen.adapter-rules/1): carried, refused with a code, or excluded. regen-formats reads both. A table whose rules conflict, or that leaves a kind without a rule, is reported before you write the converter.","data":{"kind":"component","role":"input"}},
        {"id":"run","label":"Run your converter","technical":"your own process","group":"converter","stage":"run","description":"ReGen neither loads nor starts it. You hand over its output as the candidate, with a list of its elements when ReGen cannot read the format.","data":{"kind":"component","role":"external"}},
        {"id":"measure","label":"Measure the pair","technical":"regen measure --candidate","group":"formats","stage":"measure","focal":true,"description":"The counts of a built-in conversion, for your output. A number taken from your own list is marked declared; one the host read itself is marked host. regen mcp, in the default build, serves the same records as tools to an agent."},
        {"id":"register","label":"Join the provider registry","technical":"ProviderRegistry","group":"build","stage":"register","description":"A finished converter is compiled in behind the OperationProvider trait, or registered as a local executable with the executable feature. Either way you register it by name; ReGen searches for nothing.","data":{"kind":"component","role":"boundary"}}
      ],
      "edges": [
        {"id":"to-run","from":"declare","to":"run","label":"ACCEPTED TABLE"},
        {"id":"to-measure","from":"run","to":"measure","label":"CANDIDATE"},
        {"id":"to-register","from":"measure","to":"register","label":"METRICS RECORD"}
      ]
    },
    {
      "id": "site",
      "title": "Build a site or report and preview it",
      "description": "regen-cli reads regen.project.json and composes the rest. A report is the same path with one page and one template.",
      "layout": {"kind":"data_flow","lanes":[
        {"id":"build","label":"regen-build","description":"Captures inputs and runs providers."},
        {"id":"render","label":"regen-render","description":"Templates, pages and their records."},
        {"id":"host","label":"regen-build","description":"Back in regen-build: installs the complete result."},
        {"id":"dev","label":"regen-dev","description":"Watches named files and serves accepted output."}
      ],"steps":[
        {"id":"capture","label":"Capture"},
        {"id":"render","label":"Render"},
        {"id":"install","label":"Install"},
        {"id":"preview","label":"Preview"}
      ]},
      "size": "fit",
      "nodes": [
        {"id":"capture","label":"Capture every listed file","technical":"regen.project.json, site.json","group":"build","stage":"capture","description":"regen run reads exactly the project file in the directory you name. Every data file, template, style and copied file it lists is read once. A file that a template includes and the project does not list stops the build with dependency_incomplete.","data":{"kind":"component","role":"backend"}},
        {"id":"render","label":"Fill the templates","technical":"site::render, template::render","group":"render","stage":"render","focal":true,"description":"Tera fills each template from your JSON. Inserted text is escaped for the place it lands in. The renderer notes which expression read which value."},
        {"id":"install","label":"Install public/","technical":"regen-site.json or regen-render.json","group":"host","stage":"install","description":"The complete build replaces public/ in one step. Its record lists every file with its digest.","data":{"kind":"component","role":"store"}},
        {"id":"preview","label":"Rebuild on save and serve","technical":"watch::Watch, http::serve_bound","group":"dev","stage":"preview","description":"regen preview repeats the build when a listed file changes and serves the result on a loopback address. A build that fails keeps the previous one on screen. The browser can only read: no address rebuilds, writes or runs anything.","data":{"kind":"component","role":"optional"}}
      ],
      "edges": [
        {"id":"to-render","from":"capture","to":"render","label":"EXACT BYTES"},
        {"id":"to-install","from":"render","to":"install","label":"PAGES, RECORD"},
        {"id":"to-preview","from":"install","to":"preview","label":"GENERATION"}
      ]
    },
    {
      "id": "diagram",
      "title": "Draw a diagram",
      "description": "A fence in a guide enters at Check every field with the same renderer.",
      "layout": {"kind":"data_flow","lanes":[
        {"id":"cli","label":"regen-cli"},
        {"id":"build","label":"regen-build","description":"Captures inputs and runs providers."},
        {"id":"render","label":"regen-render"},
        {"id":"host","label":"regen-build","description":"Back in regen-build: installs the complete result."}
      ],"steps":[
        {"id":"read","label":"Read"},
        {"id":"capture","label":"Capture"},
        {"id":"check","label":"Check"},
        {"id":"draw","label":"Draw"},
        {"id":"install","label":"Install"}
      ]},
      "size": "fit",
      "nodes": [
        {"id":"command","label":"Read the command","technical":"regen diagram --input orders.json","group":"cli","stage":"read","data":{"kind":"component","role":"input"}},
        {"id":"capture","label":"Capture the book","technical":"HostRoot::capture","group":"build","stage":"capture"},
        {"id":"check","label":"Check every field","technical":"diagram::decode","group":"render","stage":"check","description":"The format is closed: an unknown field, a missing view or a tenth box in one view is refused with its place. Nothing is shrunk or dropped to make a picture fit."},
        {"id":"draw","label":"Place, route, write the page","technical":"diagram::render","group":"render","stage":"draw","focal":true,"description":"Positions come from the book alone, so the same book gives the same drawing. The page carries its fonts and opens offline."},
        {"id":"install","label":"Install three files","technical":"index.html, diagram-data.json, regen-diagram.json","group":"host","stage":"install","description":"The page, your input unchanged, and a receipt that binds both by digest.","data":{"kind":"component","role":"store"}}
      ],
      "edges": [
        {"id":"to-capture","from":"command","to":"capture","label":"INPUT PATH"},
        {"id":"to-check","from":"capture","to":"check","label":"EXACT BYTES"},
        {"id":"to-draw","from":"check","to":"draw","label":"VALID BOOK"},
        {"id":"to-install","from":"draw","to":"install","label":"PAGE, RECEIPT"}
      ]
    },
    {
      "id": "guide",
      "title": "Write a guide in Markdown",
      "description": "A guide is a site whose pages start as Markdown.",
      "layout": {"kind":"data_flow","lanes":[
        {"id":"cli","label":"regen-cli"},
        {"id":"render","label":"regen-render"},
        {"id":"build","label":"regen-build"},
        {"id":"dev","label":"regen-dev"}
      ],"steps":[
        {"id":"select","label":"Select"},
        {"id":"convert","label":"Convert"},
        {"id":"compose","label":"Compose"},
        {"id":"install","label":"Install"},
        {"id":"preview","label":"Preview"}
      ]},
      "size": "fit",
      "nodes": [
        {"id":"select","label":"Read the page list","technical":"docs/guide-pages.json","group":"cli","stage":"select","description":"The selection names every page with its title, address and the build features its examples use. Pages are read from the root you pass.","data":{"kind":"component","role":"input"}},
        {"id":"markdown","label":"Turn Markdown into HTML","technical":"documentation adapter, pulldown-cmark","group":"cli","stage":"convert","description":"Adds tables, strikethrough and task lists, turns links between files into page addresses, and checks that every target and heading exists."},
        {"id":"figures","label":"Draw fenced figures","technical":"diagram::render_fragment","group":"render","stage":"convert","child":"diagram","description":"A regen-diagram fence becomes a figure, a regen-exploration fence a story and a regen-showcase fence a measured chain from records kept with the examples. Code is coloured by role, and its text stays exact."},
        {"id":"compose","label":"Compose the site","technical":"site::render","group":"render","stage":"compose","focal":true,"child":"site","description":"The page shell is a Tera template and the navigation comes from the selection. This is the renderer behind regen site."},
        {"id":"install","label":"Install a new generation","technical":"HostRoot::install","group":"build","stage":"install","description":"Each successful build is a complete, labelled directory.","data":{"kind":"component","role":"store"}},
        {"id":"preview","label":"Serve the last good build","technical":"service::Session","group":"dev","stage":"preview","description":"regen docs-dev rebuilds on save and keeps serving the last build that worked while an edit is broken."}
      ],
      "edges": [
        {"id":"to-markdown","from":"select","to":"markdown","label":"SOURCES"},
        {"id":"to-figures","from":"markdown","to":"figures","label":"FENCES"},
        {"id":"markdown-compose","from":"markdown","to":"compose","label":"PAGE HTML"},
        {"id":"figures-compose","from":"figures","to":"compose","label":"FRAGMENTS"},
        {"id":"to-install","from":"compose","to":"install","label":"PAGES"},
        {"id":"to-preview","from":"install","to":"preview","label":"GENERATION"}
      ]
    }
  ]
}
```

regen-core takes part in every task: it holds the identities, limits and record shapes the other crates share.

## What each task needs

| Task | Crates at work | Build features | What shapes it |
| --- | --- | --- | --- |
| Convert and measure | cli, build, formats | JSON always; `yaml`, `toml`, `jsonl` in the default build | A value with no counterpart stops the run; three records sit beside every result |
| Trace a value | cli, build, formats, render | `diagram` for `explore.html`, in the default build | The page shows what the records say and computes nothing |
| Verify a claim | cli, build, formats | `toml` | You choose the comparison; a failed one installs nothing new |
| Add a format | your converter, cli, formats, build | The default build, which serves `regen mcp`; `executable` when you want it | Counts over named totals, no overall score; you register, ReGen searches for nothing |
| Build a site or report | cli, build, render, dev | `site`; `watch-http` for the preview | Every file is named; a broken save keeps the last good page |
| Draw a diagram | cli, build, render | `diagram` | A closed format with a size limit per view; same book, same drawing |
| Write a guide | cli, render, build, dev | `documentation` | A guide is a site: one renderer, one installer |

The release archives and image contain the full build.

If an interrupted install leaves a receipt, use the [recovery instructions](agents/installation.md#recover-actions) before writing another output. For a build with several steps, the [plan](agents/operations.md#build-plans-and-dag-rules) names which result each step reads.

Each decision, with what it costs and where the code enforces it, is on [Design decisions and trade-offs](decisions.md).

## Next

[Crates: purpose, design and use](crates.md): each crate on its own, with a quickstart and how it scales from a small project to a large one.
