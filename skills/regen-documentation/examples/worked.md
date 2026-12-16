# Worked builds on the shipped examples

Work in a new directory with copies of the files named below. The [command examples](commands.json) list the inputs and expected results for the CLI checks. Browser actions require a separate inspection.

## A starter site

```sh
regen init --kind site --output my-site
regen run --root my-site
```

`init` prints `Created site project in my-site.` and the next command; a second `init` into the same directory is refused with `project_exists`, exit 2, and changes nothing. `run` prints `Installed public/index.html.` and the preview command. `my-site/public/` contains the pages, declared assets and `sitemap.xml`.

`regen run --root my-site --evidence summary` also writes `my-site/.regen/runs/public/regen-summary.json`. Use `--evidence complete` for the index and page reports, then `regen evidence read my-site/.regen/runs/public/regen-evidence.zip regen-site.json`.

## A report from data and a template

Run `regen init --kind report --output my-report` and `regen run --root my-report`. Copy `examples/build-report/data.json` beside `my-report/` and use the same template with that second input:

```sh
regen render --input data.json --template my-report/report.html \
  --source components.html=my-report/components.html \
  --source report.css.html=my-report/report.css.html \
  --source fonts.css.html=my-report/fonts.css.html \
  --source brand.html=my-report/brand.html \
  --source licenses.html=my-report/licenses.html \
  --source presentation.js.html=my-report/presentation.js.html \
  --source reader.js=my-report/reader.js --output build-report
```

This installs `build-report/index.html` and `regen-render.json`. Each include needs a `--source` binding. A data file that is not JSON is refused before anything is installed: `original_format_validity`, exit 2.

## A site in two languages

From copies of `examples/site/` (`site.json`, the shared files and the `en/` and `de/` pages):

```sh
regen site --config site.json --output built
```

installs `built/index.html`, the further pages in their own directories (`en/`, `bearbeiten/`), the declared assets and `sitemap.xml`.

## A Markdown guide with two editions

1. Copy the whole `guide/` directory beside this file to a new `my-guide/` directory. Its [project](guide/regen.project.json) selects [one page and an include](guide/docs/guide-pages.json). The include and the plain-text template read the same JSON record.
2. Run `regen run --root my-guide`. Open `my-guide/public/index.html` and `my-guide/public/agents/all.txt`. Both name `summary.html`. Only the HTML page draws the Mermaid diagram.
3. Change `report` in `my-guide/build.json` and run the same command again. Both editions should name the new report. If only one changes, compare `data.report` in the Markdown include with `shared.build.report` in the text template.
4. To preview the Markdown with ReGen's guide shell, run `regen docs-dev --source-root my-guide --resource-root /path/to/regen-checkout --output guide-preview --session guide`. Open the printed URL. For editor integration, follow [the inspection procedure](../references/inspection.md).

## One document, rebuilt on change

```sh
regen watch --input data.json --template page.html --output watched --ticks 1
```

From copies of `examples/document/`: builds once into `watched/current/index.html`, prints `Watch stopped; the last installed files are retained.` and ends. Without `--ticks` it rebuilds on each change until Enter.
