<!-- SPDX-License-Identifier: Apache-2.0 -->
# Build a site from template and contents

Write the layout once and give each page its own content file and address. In the [bilingual site](../examples/site/site.json), one template builds two pages in each of two languages:

```regen-include
site-pages
```

[Build this example](#add-a-language) from a ReGen checkout or start with the single-language project below. For a single page to send offline, use a [standalone report](report.md).

## Edit and preview

Choose a new directory. If `my-site` already has a [project manifest](reference.md#init-run-preview), skip `init`. The starter's `run` command replaces `public/`; `preview` serves a separate build from `public/current/` on your machine.

```sh
regen init --kind site --output my-site
regen run --root my-site
regen preview --root my-site
```

```text
Created site project in my-site. Next: regen run --root "…/my-site"
Installed public/index.html. Preview: regen preview --root "my-site". …
Watching selected sources. Output: public/current/index.html. Press Enter to stop.
Preview http://127.0.0.1:42549/ (generation watch-…)
```

Open the printed URL. Change `data.heading` in `my-site/home.json`, save and reload. If the build fails, the [preview server](architecture.md#doc-diagram-1-view-site) keeps the last good page. Fix the source and save again. Restart preview after changing `regen.project.json`. Press Enter to stop.

```regen-diagram
{
  "format": "regen.diagram/1",
  "id": "site-loop",
  "title": "From a new project to a live preview",
  "description": "The arrows are the commands you type and the saves you make.",
  "root": "site-loop",
  "views": [
    {
      "id": "site-loop",
      "title": "From a new project to a live preview",
      "description": "The arrows are the commands you type and the saves you make.",
      "layout": {"kind":"state_machine","direction":"right"},
      "size": "fit",
      "nodes": [
        {"id":"begin","label":"No project yet","data":{"kind":"start"}},
        {"id":"created","label":"Project created","technical":"my-site/","description":"Starter content, one template, one stylesheet and site.json. An existing directory is left alone.","data":{"kind":"state","band":"phase"}},
        {"id":"built","label":"Site built","technical":"my-site/public/","description":"Plain files with relative links. Open index.html from disk or copy the directory to a host.","data":{"kind":"state","band":"phase"}},
        {"id":"preview","label":"Preview running","technical":"http://127.0.0.1:PORT/","focal":true,"description":"Serves on your machine only. Picks up content, templates, styles and site.json on save. Restart it after changing regen.project.json.","data":{"kind":"state","band":"phase"}},
        {"id":"updated","label":"Page updated","technical":"reload the browser","data":{"kind":"state","band":"phase"}},
        {"id":"kept","label":"Last good page kept","technical":"broken save","description":"The preview keeps serving the last build that worked. Fix the file and save again.","data":{"kind":"state","band":"wait"}},
        {"id":"stopped","label":"Preview stopped","technical":"built files stay","data":{"kind":"state","band":"cancelled"}}
      ],
      "edges": [
        {"id":"init","from":"begin","to":"created","label":"REGEN INIT"},
        {"id":"run","from":"created","to":"built","label":"REGEN RUN"},
        {"id":"launch","from":"built","to":"preview","label":"REGEN PREVIEW"},
        {"id":"valid","from":"preview","to":"updated","label":"SAVE"},
        {"id":"again","from":"updated","to":"preview","label":"NEXT EDIT"},
        {"id":"invalid","from":"preview","to":"kept","label":"BROKEN SAVE"},
        {"id":"repair","from":"kept","to":"preview","label":"FIX AND SAVE"},
        {"id":"stop","from":"preview","to":"stopped","label":"ENTER"}
      ]
    }
  ]
}
```

Edit the sources outside `public/`. For example, change the footer in `shared.json` to update every page, or change `home.json` to update only the home page.

```text
my-site/
  regen.project.json   what to build and where to put it
  site.json            pages, routes, languages, copied files
  home.json            content of the home page
  guide.json           content of the second page
  shared.json          text every page shares, such as the footer
  language.json        labels for one language
  page.html            the template every page shares
  site.css             colors, system fonts and layout
  components.html      the three-step diagram and table
  reader.js            opens a step inside the diagram
  LICENSE, NOTICE      template terms, linked from the footer
  public/              the built site
```

The header uses `site.title` from `site.json`. To change it, edit the title rather than replacing an image. For an older project, [migrate in a new directory](license.md#what-you-generate).

### Open a source from the browser

To open a page's source in VSCodium, [install the extensions](edit-from-browser.md) and [pair a static site](edit-from-browser.md#prepare-a-static-site). This requires a complete build, not `regen preview`. Review templates and copied assets before opening them ([RG-AoU-2](assumptions.md#ID-RG-AoU-2)). Serve only `public/`; keep the workspace, reports and catalog private.

## Add a page

Save this as `my-site/about.json`. Every page needs a `title` and `description`. The template determines which fields you put in `data`:

```json
{
  "title": "About",
  "description": "Who keeps these notes.",
  "data": {"heading": "About", "sections": [
    {"heading": "Contact", "paragraphs": ["Write to us."]}
  ]}
}
```

Add this entry to `pages` in `my-site/site.json`. File paths are relative to the configuration file. `slug` sets the address; `""` selects the home page.

```json
{"translation_id": "about", "language": "en", "slug": "about", "template": "page.html", "data": "about.json"}
```

Reload the preview and follow **About** in the menu. After stopping preview, run `regen run --root my-site` to install `public/about/index.html`.

### Keep data in TOML or YAML

The default CLI reads `.json`, `.toml`, `.yaml` and `.yml` for page, language and shared data. For other extensions the default is JSON. To override it, name a selected file in `data_formats`:

```json
"pages": [{"translation_id": "rules", "language": "en", "slug": "rules", "template": "page.html", "data": "records.data"}],
"data_formats": {"records.data": "yaml"}
```

The checked conversion to JSON rejects duplicate keys, TOML dates and values JSON cannot represent. With [complete evidence](#keep-a-build-record), page reports trace values back to the original files.

## Use the template

In the starter's [Tera](https://keats.github.io/tera/docs/#templates) template, `{{ page.data.heading }}` renders **About**. ReGen escapes text inserted into HTML.

`page.html` builds its menu from `navigation`. Within each language, pages follow declaration order unless you set `order`. Numbered pages come first, lowest first, with ties by `translation_id`.

| Value | Contents |
| --- | --- |
| `page.title`, `page.description`, `page.data` | The current page's content |
| `project.title` | `site.title` from `site.json` |
| `navigation` | Each page in this language: `id`, `title`, `path`, `media_type` |
| `translation_id` | The current page's ID, for marking it in the menu |
| `alternates` | [Translations](#add-a-language) of this page: `code`, `name`, `path`, `url` |
| `language.code`, `language.direction` | Values for `<html lang dir>` |
| `shared`, `site` | Shared content and the current language's data |
| `assets['name']` | URL of a declared asset |
| `site_root`, `canonical_url` | Home directory and the page's full address |

Declare template includes and imports under `resources` in `regen.project.json` using the [name in the template](report.md#split-the-layout-into-parts). List pages and assets in `site.json`.

### Write a page in another format

By default, each page is HTML. Set `file` to write a different file in the page's directory:

```json
{"translation_id": "agents", "language": "en", "slug": "agents", "file": "all.txt", "template": "agents.txt", "data": "agents.json"}
```

This writes `public/agents/all.txt`; `"slug": ""` would put it at `public/all.txt`. For an unrecognized extension specify the media type, for example `"file": "rules.data", "media_type": "text/csv"`.

Only HTML gets automatic escaping. For XML or SVG use `{{ value | escape_xml }}`; for JSON use `{{ value | json_encode() }}` and produce valid JSON with unique keys. A `.md` page can supply a [generated section of a guide](documentation.md#include-generated-content).

All pages appear in `navigation`. Filter with `{% if item.media_type == "text/html" %}` for an HTML-only menu. The sitemap lists canonical HTML addresses and their translations.

### Share components across sites

To share templates, styles, scripts and state models, declare an external `regen.component-library/1` library with `"libraries":{"ui":null}` in a `regen.project/2` manifest. Bind `ui` to its directory for each build:

```sh
regen run --root my-site --library ui=../my-theme
regen preview --root my-site --library ui=../my-theme
```

Import an exported template such as `ui/actions.html`, or select `"use_components":["ui/theme"]` in `site.json`. ReGen follows template references and `requires`, orders scripts and styles by dependency and installs each active library's notices. A [Markdown guide](documentation.md#use-a-shared-page-template) can use the library's `shell`.

For Sass, map `theme.scss` to `assets/theme.css` or list a library entry. The default CLI's `scss` feature compiles it before compaction and content addressing.

Keep the page readable without scripts. The [component example](agents/component-libraries.md) shows how to run a model in a worker or directly, and how to [set rendering limits](agents/component-libraries.md#set-rendering-limits) such as `--limit max_pages=20000`.

## Add a stylesheet, image or download

Use `assets` for files you link from a template, `files` for [exact copies](#install-a-file-exactly-as-it-is) at fixed paths and `images` for [responsive variants](#generate-responsive-images).

For a download, list the file under `assets` and link it from the template by name:

```json
{"resource": "notes.txt", "destination": "assets/notes.txt"}
```

```html
<a href="{{ assets['notes.txt'] }}">Notes</a>
```

ReGen clones or streams opaque assets such as videos and archives. Copies need enough disk space and file slots, not enough memory to hold each file. Rebuilds can reuse an installed copy when its receipt in `.regen/cache/site/` and its content still match.

A link such as `{{ asset_base }}/icons.svg#star` requires ReGen to read the SVG or HTML file to check the fragment. If the file exceeds that limit, link to it without the fragment.

### Install a file exactly as it is

Use `files` for exact copies such as `_headers` or a page built elsewhere. Keep sources outside the output. Destinations are relative to the site mount:

```json
"files": [
  {"resource": "static/_headers", "destination": "_headers"},
  {"resource": "static/event/index.html", "destination": "de/event/index.html"}
]
```

These files bypass templates, translation and navigation. Use letters, digits, `.`, `-` and `_` in path segments separated by `/`. Stay outside `assets/` and `.regen/`. Destinations must be distinct from pages, assets and `sitemap.xml`, even ignoring case.

## Generate responsive images

Install the matching `regen-site-images` executable and `regen-site-images.descriptor.json` beside `regen` or in `../lib/regen` relative to its directory. In `site.json`, request several widths from one original:

```json
"images": [{
  "name": "gallery",
  "originals": ["media/landscape.jpg"],
  "destination": "assets/gallery/",
  "widths": [480, 960, 1440],
  "output": {"media_type": "image/jpeg", "quality": 85}
}]
```

Give originals distinct filename stems within a recipe. For JPEG, set `background` to a `#rrggbb` color to flatten transparency. For PNG use `{"media_type": "image/png"}`. To offer the original for download, also list it under `assets`.

`images.gallery` lists originals in declaration order with their dimensions after orientation. ReGen never upscales. Use the supplied URLs and actual widths, smallest first:

```html
{% for image in images.gallery %}
<img src="{{ image.variants[0].url }}"
     srcset="{% for v in image.variants %}{{ v.url }} {{ v.width }}w{% if not loop.last %}, {% endif %}{% endfor %}"
     width="{{ image.width }}" height="{{ image.height }}" alt="">
{% endfor %}
```

Set `alt` and `sizes` for your layout. Preview generates the same variants. ReGen can reuse them if the original, settings and helper still match. A failed image build leaves the installed site intact.

## Compact a site build

Set `"minify": {"html": true, "css": true, "js": true}` in `site.json` to compact rendered HTML and declared CSS and JavaScript assets. Omitted keys default to `false`. Exact `files`, previews and live editor builds skip compaction. Asset addresses reflect the final bytes.

ReGen keeps the original when compaction is unsafe, for example with a source map. It warns if a compacted result fails its check. In `regen run --json`, inspect `processing` for unchanged files, discarded results and whitespace decisions.

Leave `minify.html` off if scripts or styles depend on exact whitespace or comments. ReGen preserves inline scripts and styles, attribute values and text in elements such as `pre` and `textarea`. It checks scanned stylesheets for significant whitespace, but cannot see styles from exact files, remote sheets, external `@import` targets or scripts. Scripts on another page may also read comments that compaction removes.

### Give assets addresses that change with their content

Set `"asset_addresses": "content"` in `site.json` to publish assets under `assets/<digest>/…`. A change to any delivered asset's name or bytes changes the address for the whole group, including changes from compaction. Editing page text leaves it intact.

Use `assets['name']` or `asset_base` in templates and relative URLs such as `url(../fonts/text.woff2)` in CSS. Hard-coded `/assets/…` links will break.

## Add a language

From the ReGen checkout root, build the [bilingual example](../examples/site/) directly from its configuration, without a project manifest. Make sure `target/` exists and reserve `target/site-example` for this build:

```sh
regen site --config examples/site/site.json --output target/site-example
```

```text
Installed target/site-example/index.html
```

```text
target/site-example/
  index.html              German home (default language)
  bearbeiten/index.html   German second page
  en/index.html           English home
  en/edit/index.html      English second page
  assets/site.css
```

In [`site.json`](../examples/site/site.json), add each language to `languages` and a row per translation to `pages`. Match translations by `translation_id`, not by slug: `bearbeiten` and `edit` share the ID `edit`. Only nondefault languages get a path prefix.

Each language needs exactly one home page and the same set of IDs. A missing translation stops the build:

```text
regen: site_config: each locale requires exactly one homepage and the complete matching translation IDs
```

## Share it

For the starter, stop preview and set `site.base_url` in `site.json` to your public URL instead of `https://example.invalid/`. This supplies canonical links and the sitemap. Run `regen run --root my-site --verify` to hash the inputs and delivered files before sharing.

Copy `my-site/public/` as a directory, including assets, notices, exact files and `sitemap.xml`. The starter uses relative links. For an inventory with paths, media types, byte counts and SHA-256 digests, add `--json` to the verified build.

The build summary distinguishes reads from reuse:

```text
Inputs: 113 taken by signature, 15 read. Installed files: 113 recognized by identity, 12 read. Copies: 0 cloned, 0 streamed, 113 kept, 0 renamed.
```

An ordinary rebuild still renders and checks every page. On Linux Btrfs it can recognize unchanged inputs by signature and installed files by identity. This can miss damage that leaves metadata intact or timestamps repeated after a clock change. Other filesystems require readback. `--verify`, `--evidence summary` and `--evidence complete` all check the bytes.

Keep `.regen/` and the Unix staging directory `.regen-stage-public.pages/` out of version control and off the server. If an unrelated directory occupies the staging name, move it aside before building.

## Keep a build record

Use `regen run --root my-site --evidence summary` for input and output fingerprints. To trace a page to its template and source values, build a complete record and read its site index:

```sh
regen run --root my-site --evidence complete
regen evidence read my-site/.regen/runs/public/regen-evidence.zip regen-site.json
```

For a mounted site, prefix `regen-site.json` with the mount. The ZIP also contains [`site-processing.json`](agents/run-record.md#site-processing) at its root, recording edits between original and delivered bytes. Keep both summary and archive private.

A complete record can exceed [report, provenance or spool limits](agents/workload-size.md#size-a-site-build) even when the pages fit. Choose `summary` if you only need fingerprints. If you see `site_build_running`, wait for the other build of this output to finish.

## Upgrade an existing site

Update [record readers](agents/run-record.md#control-documents-and-stages) before builders. In `run.json`, `selection.capacity` still sets archive limits. The optional `selection.site_capacity` identifies the build capacity. ReGen 2.1 writes `urn:regen:contract:common:2` and `regen.site-capacity.bounded/2` or `regen.site-capacity.large/2`. It reads `/1` capacities and older records without the field.

For `site` and `run`, replace `--mode quick` with `--evidence none` and `--mode dev` or `--mode full` with `--evidence complete`. Drop `--mode` from `preview`; it takes no evidence option. Keep `mode` in `site.json`: `offline` and `deployed` choose the URL layout. See [evidence selection](agents/run-record.md#names-and-levels) and [build capacities](agents/cli.md#documentation-commands).
