<!-- SPDX-License-Identifier: Apache-2.0 -->

# Rendering standalone reports

Send a review as one HTML page that opens and prints offline. The report starter embeds its styles and uses the reader's system fonts. For several pages with shared navigation and translations, [build a site](site.md).

The [verification-cell showcase](deployment.md#from-legacy-ansible-to-multi-target-deployment) audits an existing legacy Ansible playbook against six frozen release requirements, catches an unpinned `cert-gate:latest` image fail-closed, hardens the stack in Compose, and projects it to Kubernetes cluster manifests and Podman Quadlet systemd units. Follow `REQ-REL-2` from `cert-gate`'s `8443:8443/tcp` listener across Kubernetes, Podman Quadlet, the CSV service table, and the generated `critx-cert-policy/1` rules, then open [Rebuild](#doc-showcase-1~level-reconstruct) to compare the hardened Compose values with the reconstruction from Quadlet.

Open [Report](#doc-showcase-1~level-render) to inspect the Tera expressions and measured HTML byte ranges. Download **Trace report** alongside **CERT policy** (`cell-policy.txt`) and **CERT inventory** (`release-inventory.txt`) to keep all six requirement rows, multi-target disposition counts, redacted TOML gate policy, source manifests, and SHA-256 bindings together.

```regen-showcase
{"producer":"deployment-review","layout":"stack"}
```

## Edit and preview

Start a report in a new directory. If `my-report` already has a [project manifest](reference.md#init-run-preview) with `"kind": "document"`, skip `init`. If you only have data and a template, [render them directly](#render-without-a-project).

```sh
regen init --kind report --output my-report
regen run --root my-report
regen preview --root my-report
```

```text
Created report project in my-report. Next: regen run --root "…/my-report"
Installed public/index.html. Preview: regen preview --root "my-report"
```

Open the printed URL. Edit `title` in `my-report/report.json`, save and reload. A bad edit leaves the last good page available. Restart preview if you change `regen.project.json`.

Edit the files beside `regen.project.json`. The starter keeps the finished report and its rendering record together in `public/`:

```text
my-report/
  regen.project.json   what to build and where to put it
  report.json          the content
  report.html          the layout
  report.css.html      styles, included by the layout
  components.html      three-step graph and table
  reader.js            opens a step inside the graph
  licenses.html        template license and source notice
  public/
    index.html         the report
    regen-render.json  rendering observations linked from the report
```

Preview writes to `public/current/`. Press Enter to stop, then run `regen run --root my-report` to replace `public/` with the finished report.

Set `owner` in `report.json` to change the name in the header. For an older project, [migrate in a new directory](license.md#what-you-generate).

## Put your own data in

A report takes one JSON object. Its keys are available directly in [Tera](https://keats.github.io/tera/docs/#templates): use `{{ title }}`, not the site's `{{ page.title }}`. For example, change these fields in `report.json`, keeping the other fields the starter uses:

```json
{"title": "Q3 review", "owner": "Platform team", "sections": [
  {"heading": "What changed", "paragraphs": ["Two services moved."]}
]}
```

The corresponding part of `report.html` reads each section in order:

```html
<h1>{{ title }}</h1>
{% for section in sections %}
<h2>{{ section.heading }}</h2>
{% for paragraph in section.paragraphs %}<p>{{ paragraph }}</p>{% endfor %}
{% endfor %}
```

ReGen escapes substituted text, so `Q3 <review>` appears as written. Review the template's own markup and scripts before opening or sharing the result ([RG-AoU-2](assumptions.md#ID-RG-AoU-2)).

### Calculate with integers

Integer literals and JSON integers range from −9,223,372,036,854,775,808 through
18,446,744,073,709,551,615. Arithmetic within that range is exact for integer
operands and integer results. For example, `{{ 9223372036854775809 + -9223372036854775808 }}`
renders `1`. Comparisons between integers use their exact values, including
when one is negative and the other exceeds the signed range.

ReGen stops rendering if any integer operation produces an out-of-range result,
even if a later operation would bring it back into range. Division and remainder
refuse a zero divisor. Remainder follows quotient truncation toward zero:
`{{ -7 % 3 }}` renders `-1`. Fractional division and arithmetic with floating-point
operands use binary64; for example, `{{ 7 / 2 }}` renders `3.5`.

### Split the layout into parts

Save a reusable note as `note.html` beside `report.html` and include it in the layout:

```html
{% include "note.html" %}
```

Add the name to `resources` in `regen.project.json`. Keep the other starter entries. Each key is the name the template uses; its value is the project-relative path:

```json
"resources": {
  "report.css.html": "report.css.html",
  "note.html": "note.html"
}
```

Declare every include, import and parent template. An undeclared dependency stops the build:

```text
… "code":"dependency_incomplete" … "required static include has no declared candidate: [\"note.html\"]"
```

### Reuse a report layout

The [build-report example](../examples/build-report/README.md) uses the starter layout with different data. From the checkout root, create a separate project and replace its sample data:

```sh
regen init --kind report --output build-report
cp examples/build-report/data.json build-report/report.json
regen run --root build-report
```

Open `build-report/public/index.html`. The [same macro](../crates/regen-cli/starters/shared/components.html) now compares [German and English page routes](site.md#add-a-language) instead of the starter's diagram review. Edit `graph.nodes` for the three steps and `graph.headers` and `graph.rows` for the table.

The data supplies the source path and digest; rendering does not verify them.

## Render without a project

If you already have data and a template, pass them directly to `regen render`. To try the example from a ReGen checkout, make sure `target/` exists. The command replaces `target/document-example`:

```sh
regen render --input examples/document/data.json \
  --template examples/document/page.html --output target/document-example
```

```text
Installed target/document-example/index.html
```

For each dependency, pass `--source NAME=FILE` using the exact template name and a root-relative file path. For repeated edits without a manifest, use [watch](reference.md#render-site-watch).

## Share it

Send `public/index.html` for reading or printing. To keep the **Rendering record** link in the header working, include `regen-render.json` beside it. A report build always writes this record and takes no `--evidence` option.

```regen-diagram
{
  "interactive": false,
  "format": "regen.diagram/1",
  "id": "report-flow",
  "title": "From your data to one file",
  "description": "Share the page alone or include the rendering record.",
  "root": "report-flow",
  "views": [
    {
      "id": "report-flow",
      "title": "From your data to one file",
      "description": "Share the page alone or include the rendering record.",
      "layout": {"kind":"data_flow","lanes":[{"id":"you","label":"You"},{"id":"regen","label":"ReGen"},{"id":"reader","label":"Your reader"}],"steps":[{"id":"write","label":"Write"},{"id":"render","label":"Render"},{"id":"keep","label":"Keep"},{"id":"read","label":"Read"}]},
      "size": "fit",
      "nodes": [
        {"id":"sources","label":"Write data and layout","technical":"report.json + report.html","description":"Every top-level key of report.json is a value in the template. Included parts are listed in regen.project.json.","group":"you","stage":"write","data":{"kind":"component","role":"input"}},
        {"id":"render","label":"Render the report","technical":"regen run","description":"Text is HTML-escaped when it is inserted. A missing include stops the build and keeps the previous report.","group":"regen","stage":"render","focal":true},
        {"id":"products","label":"One file and its record","technical":"index.html + regen-render.json","description":"index.html carries its styles and uses system fonts. regen-render.json records what the template read.","group":"regen","stage":"keep","data":{"kind":"component","role":"store"}},
        {"id":"review","label":"Read offline or print","technical":"no network, no server","group":"reader","stage":"read","data":{"kind":"component","role":"external"}}
      ],
      "edges": [
        {"id":"source","from":"sources","to":"render","label":"INPUTS"},
        {"id":"output","from":"render","to":"products","label":"ONE PAGE"},
        {"id":"reading","from":"products","to":"review","label":"MAIL OR PRINT","relation":"read"}
      ]
    }
  ]
}
```

To review individual values, use `report.json` and `public/regen-render.json` from the same build. The [rendering observations](agents/evidence.md#what-each-record-establishes) identify the expression that read a value. Compare the input with the printed result. Check both files for confidential data and share them only with an authorized reader.
