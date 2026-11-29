<!-- SPDX-License-Identifier: Apache-2.0 -->

# Build a one-file report

Select [Render](#doc-showcase-1~level-render) to open the report made from the routing file. Compare the service routes in the page with the input; the measures show which field the template never read.

```regen-showcase
{"producer":"document-engine","layout":"stack"}
```

What if the reader needs one file to open offline? A report project works like a site with a single page: one JSON file for the content, one HTML template for the layout, one `index.html` out with its styles and fonts inside.

```sh
regen init --kind report --output my-report
regen run --root my-report
regen preview --root my-report
```

```text
Created report project in my-report. Next: regen run --root "…/my-report"
Installed public/index.html. Preview: regen preview --root "my-report"
```

## Edit and preview

Open `my-report/public/index.html`, or the URL that `preview` prints. As with a site, `preview` rebuilds on save and keeps the last good page.

```text
my-report/
  regen.project.json   what to build and where to put it
  report.json          the content
  report.html          the layout
  report.css.html      styles, included by the layout
  brand.html           header mark, included by the layout
  licenses.html        notices, included by the layout
  public/index.html    the report
```

**Words → `report.json`. Layout → `report.html`.** Rebuild after editing; each build replaces `public/`.

## Put your own data in

Every top-level key of `report.json` is a value in the template:

```json
{"title": "Q3 review", "owner": "Platform team", "sections": [
  {"heading": "What changed", "paragraphs": ["Two services moved."]}
]}
```

```html
<h1>{{ title }}</h1>
{% for section in sections %}
<h2>{{ section.heading }}</h2>
{% for paragraph in section.paragraphs %}<p>{{ paragraph }}</p>{% endfor %}
{% endfor %}
```

Templates are [Tera](https://keats.github.io/tera/docs/#templates). Text is HTML-escaped when it is inserted, so `Q3 <review>` appears as written.

## Split the layout into parts

Put the part in its own file and include it:

```html
{% include "note.html" %}
```

Then name it under `resources` in `regen.project.json`:

```json
"resources": {
  "report.css.html": "report.css.html",
  "note.html": "note.html"
}
```

The left side is the name the template uses; the right side is the file. **Every included file is listed.** ReGen reads exactly what you name; a missing entry stops the build and says which one:

```text
… "code":"dependency_incomplete" … "required static include has no declared candidate: [\"note.html\"]"
```

## Render without a project

For one-off documents, pass the files directly:

```sh
regen render --input examples/document/data.json \
  --template examples/document/page.html --output target/document-example
```

```text
Installed target/document-example/index.html
```

Includes go on the command line as `--source NAME=FILE`. The [build-report example](../examples/build-report/README.md) uses shared macros and a theme this way, and draws a dependency diagram from its data:

```sh
regen render --input examples/build-report/data.json \
  --template examples/build-report/page.html \
  --source components.html=examples/build-report/components.html \
  --source theme.html=examples/build-report/theme.html \
  --source reader.js=crates/regen-render/src/graph/reader.js \
  --output target/build-report
```

Copy [`components.html`](../examples/build-report/components.html) to reuse its sequence and ledger macros in your own report.

## Share it

Send `public/index.html`. It needs no network, no server and no JavaScript, and it prints. Read it through first: the report shows what you wrote, as you wrote it.

Two files go in; your reader gets one page.

```regen-diagram
{
  "format": "regen.diagram/1",
  "id": "report-flow",
  "title": "From your data to one file",
  "description": "You write two files; your reader gets one.",
  "root": "report-flow",
  "views": [
    {
      "id": "report-flow",
      "title": "From your data to one file",
      "description": "You write two files; your reader gets one.",
      "layout": {"kind":"data_flow","lanes":[{"id":"you","label":"You"},{"id":"regen","label":"ReGen"},{"id":"reader","label":"Your reader"}],"steps":[{"id":"write","label":"Write"},{"id":"render","label":"Render"},{"id":"keep","label":"Keep"},{"id":"read","label":"Read"}]},
      "size": "fit",
      "nodes": [
        {"id":"sources","label":"Write data and layout","technical":"report.json + report.html","description":"Every top-level key of report.json is a value in the template. Included parts are listed in regen.project.json.","group":"you","stage":"write","data":{"kind":"component","role":"input"}},
        {"id":"render","label":"Render the report","technical":"regen run","description":"Text is HTML-escaped when it is inserted. A missing include stops the build and keeps the previous report.","group":"regen","stage":"render","focal":true},
        {"id":"products","label":"One file and its record","technical":"index.html + regen-render.json","description":"index.html carries its styles and fonts. regen-render.json records what the template read.","group":"regen","stage":"keep","data":{"kind":"component","role":"store"}},
        {"id":"review","label":"Read offline or print","technical":"no network, no server","group":"reader","stage":"read","data":{"kind":"component","role":"external"}}
      ],
      "edges": [
        {"id":"source","from":"sources","to":"render","label":"TWO FILES"},
        {"id":"output","from":"render","to":"products","label":"ONE PAGE"},
        {"id":"reading","from":"products","to":"review","label":"MAIL OR PRINT","relation":"read"}
      ]
    }
  ]
}
```

To have someone check a reported value, send the page with `report.json` and `public/regen-render.json` from the same build. The render record shows which template expression read which value in `report.json`; the reader can compare it with the value on the page.

## Next

[Write a guide in Markdown](documentation.md): give your results a place beside the instructions.

Options for `run`, `preview`, `render` and `watch` are in [Commands, options and formats](reference.md#render-site-watch).
