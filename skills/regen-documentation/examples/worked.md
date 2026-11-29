# Worked builds on the shipped examples

Each command runs in a new directory holding copies of the files it names; `examples/commands.json` runs every one against the built binary and checks the lines and files below.

## A starter site

```sh
regen init --kind site --output my-site
regen run --root my-site
```

`init` prints `Created site project in my-site.` and the next command; a second `init` into the same directory is refused with `project_exists`, exit 2, and changes nothing. `run` prints `Installed public/index.html.` and the preview command, and installs `my-site/public/` with `index.html`, `sitemap.xml`, the page reports and `regen-site.json`.

`regen run --root my-site --mode quick` prints `Tailored build (--mode quick): not a complete build; do not verify, assemble or publish it (default: --mode full).` and writes `regen-tailored-build.txt` beside the pages.

## A report from data and a template

Copy `examples/build-report/` to a scratch directory and copy `crates/regen-render/src/graph/reader.js` into it as `reader.js`. From that directory:

```sh
regen render --input data.json --template page.html \
  --source components.html=components.html --source theme.html=theme.html \
  --source reader.js=reader.js --output build-report
```

installs `build-report/index.html` and `regen-render.json`. The template includes `components.html` and `theme.html` by logical name; each is supplied with `--source`, since a template never finds files by itself. A data file that is not JSON is refused before anything is installed: `original_format_validity`, exit 2.

## A site in two languages

From copies of `examples/site/` (`site.json`, the shared files and the `en/` and `de/` pages):

```sh
regen site --config site.json --output built
```

installs `built/index.html`, the further pages in their own directories (`en/`, `bearbeiten/`), `sitemap.xml` and `regen-site.json`.

## A diagram

```sh
regen diagram --input deployment.json --output diagram
```

From a copy of `examples/diagrams/structured/deployment.json`: `diagram/index.html`, `diagram-data.json` (the input's bytes) and `regen-diagram.json` (`regen.diagram-results/1`).

## One document, rebuilt on change

```sh
regen watch --input data.json --template page.html --output watched --ticks 1
```

From copies of `examples/document/`: builds once into `watched/current/index.html`, prints `Watch stopped; the last installed files are retained.` and ends. Without `--ticks` it rebuilds on each change until Enter.
