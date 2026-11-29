# What each build reads and installs

Paths are relative to the root (`--root`, default the current directory). Every build replaces its output directory whole and refuses before installing when anything is wrong. The contracts in full: `docs/agents/cli.md` of the ReGen source, sections "Project commands", "Render and site", "Watch", "Graph", "Diagram" and "Documentation commands".

| Build | Reads | Installs | Feature |
| --- | --- | --- | --- |
| `regen init --kind site\|report --output DIR` | Nothing | A complete project in a new directory, with `regen.project.json` | `site` |
| `regen run --root DIR` | `DIR/regen.project.json` and what it names | The project's output (`public/`): `index.html`, the page reports and `regen-site.json` (site) or `regen-render.json` (report) | `site` |
| `regen render --input DATA.json --template PAGE.html --output DIR` | One JSON object and one Tera template; `--source NAME=FILE` for each template it includes or imports | `index.html` and `regen-render.json` | `site` |
| `regen site --config SITE.json --output DIR` | A `regen.site-config/1` file and the page, language and resource files it names, beside it unless `--source NAME=FILE` says otherwise; data in JSON, TOML or YAML (by extension, or `data_formats`) | `index.html`, one directory a language and page (a page with `file` writes that file, such as `all.txt`, as its template renders it), `sitemap.xml`, `offline-packet.json`, `regen-site.json` | `site` |
| `regen diagram --input SOURCE.json --output DIR` | A `regen.diagram/1` file of at most 1 MiB; `--config`, `--view` | `index.html`, `diagram-data.json` (the input's bytes), `regen-diagram.json` | `diagram` |
| `regen graph --input FILE --output DIR` | Supplied graph data | `index.html`, `filtered.html`, `graph.svg`, `graph-data.json`, `regen-graph.json` | `graph`, outside the default build |
| `regen watch --input DATA.json --template PAGE.html --output DIR` | As `render`; `--ticks N` bounds the rebuilds, `--http IP:PORT` serves them | `DIR/current/index.html`, the last good build | `watch`; `--http` needs `watch-http` |
| `regen docs-dev --source-root DIR --output NEW_DIR --session ID` | `docs/guide-pages.json` and the Markdown files it lists | Generations under `NEW_DIR`; prints `regen.service-ready/1` with the loopback `url` | `documentation` |
| `regen documentation SOURCE_ROOT PREPARED_INPUT_ROOT NEW_ASSEMBLY_STAGE` | Prepared control files that `docs-dev` or the assembler wrote | The guide tree under the new stage | `documentation` |

## Capacity and mode

`run`, `preview`, `site`, `docs-dev` and `documentation` take:

- `--capacity bounded` (16 MiB of reports, 256 MiB of accounted memory; the default of `run`, `preview` and `site`) or `large` (64 MiB and 1 GiB, the most any build admits; the default of `docs-dev` and `documentation`). `regen-site.json` records the capacity used.
- `--mode full` (the default, complete), `dev` (no rendering trace in the page reports) or `quick` (no page reports). A tailored build prints `Tailored build (--mode quick): not a complete build; do not verify, assemble or publish it`, writes `regen-tailored-build.txt` and states its mode on every page.

## Looking at a build

If the source of `html-convert` or `xhtml` output is not yours, inspect the output as text or use an isolated browser profile without network access. Report which you did.

- `regen preview --root DIR` builds the project, prints the loopback address and rebuilds on each save; a bad edit keeps the last good output and shows the error. Enter stops it.
- `regen docs-dev` prints `{"format":"regen.service-ready/1", …, "url": …}` and serves the guide as it is written.
- `regen inspect --root DIR --inventory FILE --layout regen-guide --session ID` serves an assembled guide from its byte inventory.
- Every listener binds to a loopback address. Stop it when the person is done.

## Markdown guides

A guide is Markdown files and one `regen.guide-selection/1` file, `docs/guide-pages.json`, that lists them with a title, a slug and an id; the navigation is sorted by id. `docs/documentation.md` of the ReGen source is the guide to writing one; `docs/agents/documentation.md` holds the Markdown profile, the page selection and the limits.

The selection may also name the guide's `title` and `includes`: a page embeds an include with a `regen-include` fence holding its name, and the include is a Markdown file (`{"source": PATH}`, for example a `.md` page a site build wrote) or a template rendered over one JSON, TOML or YAML file (`{"template": PATH, "data": PATH}`). Only the files an include names are read; `adapter.json` records what each page included.

A guide may name one `regen.glossary/1` glossary and the page it fills (the selection's `glossary` member, or `--glossary PATH --glossary-page ID`): terms in prose become inert marks, `[[id|text]]` and Markdown links to `term:ID` link entries, and readers turn term help on under Reading options. A word two entries claim on a page stays unmarked and is listed in `adapter.json` under `glossary.diagnostics`; an unknown reference refuses the build. Contract: `docs/agents/glossary.md`.
