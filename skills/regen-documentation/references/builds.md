# What each build reads and installs

Use dedicated output directories. Project paths are relative to `--root`; a site configuration resolves its resource names beside itself, while `--source NAME=FILE` resolves `FILE` under the root. A transformation refusal precedes installation. On an installation error, read `installation` in the JSON report and preserve any recovery journal.

| Build | Reads | Installs | Feature |
| --- | --- | --- | --- |
| `regen init --kind site\|report --output DIR` | Nothing | A complete project in a new directory, with `regen.project.json` | `site` |
| `regen run --root DIR` | `DIR/regen.project.json` and what it names | Site: pages, assets, `files` and `sitemap.xml` under `output`. Report: `index.html` and `regen-render.json` | `site` |
| `regen render --input DATA.json --template PAGE.html --output DIR` | One JSON object and one Tera template; `--source NAME=FILE` for each template it includes or imports | `index.html` and `regen-render.json` | `site` |
| `regen site --config SITE.json --output DIR` | A `regen.site-config/1` file and its declared page, language, template, asset and `files` resources | One file per page, declared assets, exact `files` and `sitemap.xml`. A page with `file` writes that filename, such as `all.txt`, as its template renders it | `site` |
| `regen run --root DIR` for `kind: "guide"` | A guide selection, Markdown chapters, declared includes, text template and named JSON originals | HTML pages under `output`, component assets and `agents/all.txt` | `documentation` |
| `regen graph --input FILE --output DIR` | Supplied graph data | `index.html`, `filtered.html`, `graph.svg`, `graph-data.json`, `regen-graph.json` | `graph` (default) |
| `regen watch --input DATA.json --template PAGE.html --output DIR` | As `render`; `--ticks N` bounds the rebuilds, `--http IP:PORT` serves them | `DIR/current/index.html`, the last good build | `watch`; `--http` needs `watch-http` |
| `regen docs-dev --source-root DIR --output NEW_DIR --session ID` | `docs/guide-pages.json` and the Markdown files it lists | Generations under `NEW_DIR`; prints `regen.service-ready/1` with the loopback `url` | `documentation` |
| `regen documentation SOURCE_ROOT PREPARED_INPUT_ROOT NEW_ASSEMBLY_STAGE` | Prepared control files that `docs-dev` or the assembler wrote | The guide tree under the new stage | `documentation` |

Use `regen-diagrams` to author figures and exchange sources. In a guide, prefixed fences render the supported subset; unprefixed `mermaid` and `plantuml` fences show source.

## Capacity and evidence

`--capacity bounded|large` bounds inputs, generated output and working memory. An ordinary site uses `bounded`; guide projects, `docs-dev` and `documentation` start at `large`.

`docs-dev` and `documentation` take `--evidence none` (the default: the guide's pages only) or `--evidence complete` (also the guide's index, page reports, adapter record and native inputs). `documentation` installs those records in the stage; `docs-dev` keeps them privately beside each generation with an editor catalog for source inspection and never serves them. Both refuse `summary` and `--mode`, naming the replacement: `--mode quick` is `--evidence none`, `dev` and `full` are `--evidence complete`.

For `site` or `run` of a site or guide, select `--evidence none|summary|complete`; these commands refuse `--mode`. The option overrides `REGEN_EVIDENCE`, then the project's `evidence` field, then `none`. A saved selection uses `regen.project/2`. The private companion is under `.regen/runs/OUTPUT/`; `none` creates no run directory. To package the delivered files, read `inventory` from `--json`.

## Assets and rebuilds

Prefer native diagrams or the original SVG over a screenshot of a drawing. Check light, dark and print rendering, including text and thin edges at high zoom. Keep an actual bitmap for screenshots and consumers that require one. A bitmap inside an SVG wrapper is still a bitmap.

ReGen clones or streams opaque assets and exact copies. Budget disk space and file slots separately from the memory needed for processing styles, scripts and pages. With `"asset_addresses":"content"`, use `assets['name']` or `asset_base` in templates instead of hard-coded paths. A change to one asset can change the group's address.

On Linux Btrfs, an ordinary rebuild can reuse unchanged inputs by signature and installed copies by identity. This can miss damage that leaves metadata intact. Inspect `trust` in `--json`. Use `--verify`, `--evidence summary` or `--evidence complete` for byte checks; `--evidence none` alone does not request them.

## Looking at a build

If the source of `html-convert` or `xhtml` output is not yours, inspect the output as text or use an isolated browser profile without network access. Report which you did.

- `regen preview --root DIR` serves a site or report under `OUTPUT/current/` without site compaction or evidence. It prints a loopback URL and rebuilds on save. A bad edit keeps the last good output. Restart after a manifest edit. Enter stops the listener. For a guide use `docs-dev`.
- `regen docs-dev` prints `{"format":"regen.service-ready/1", …, "url": …}` and follows saved changes at that URL. If a build fails, keep reading the previous generation and correct the reported source. **Open snapshot** opens a fixed generation instead. Its `editor_session` is null unless the session was started with `--evidence complete`; then it names the private catalog of the generation on screen. If the capacity refuses a generation's records, the session prints so with the quantities and serves the pages without a catalog.
- `regen inspect --root DIR --inventory FILE --layout regen-guide --session ID` serves an assembled guide from its byte inventory.
- Every listener binds to a loopback address. Stop it when the person is done.

## Markdown guides

List chapters in reading order in `docs/guide-pages.json` (`regen.guide-selection/1`). Give each a root-relative `source`, `title`, unique `id` and `slug`; one empty slug marks the entry. Include `supplementary_roots` and `excluded_components`, even when empty. Use the [sample project](../examples/guide/regen.project.json) to build a standalone HTML and text edition without a separate checkout. Live `docs-dev` instead reads that selection and uses the matching ReGen checkout as `--resource-root`.

Links to selected chapters become page links. Other local files, including unselected Markdown, can become exact downloadable attachments. Review them before sharing. Missing files normally stop the build. For an incomplete excerpt only, `"missing_links":"placeholder"` marks missing images and attachments and `regen run --json` reports the occurrences. Missing selected chapters or includes, unsafe paths and case mismatches still refuse. Restore all missing files for a complete guide.

The selection may also name the guide's `title` and `includes`: a page embeds an include with a `regen-include` fence holding its name, and the include is a Markdown file (`{"source": PATH}`, for example a `.md` page a site build wrote) or a template rendered over one JSON, TOML or YAML file (`{"template": PATH, "data": PATH}`). Only the files an include names are read; `adapter.json` records what each page included.

A guide may name one `regen.glossary/1` glossary and the page it fills (the selection's `glossary` member, or `--glossary PATH --glossary-page ID`): terms in prose become inert marks, `[[id|text]]` and Markdown links to `term:ID` link entries, and readers turn term help on under Reading options. A word two entries claim on a page stays unmarked and is listed in `adapter.json` under `glossary.diagnostics`; an unknown reference refuses the build. Contract: `docs/agents/glossary.md`.
