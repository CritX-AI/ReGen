<!-- SPDX-License-Identifier: Apache-2.0 -->
# Build a site from JSON and a template

One template serves the home page and editing guide in two languages. These are the sources in the [example site](../examples/site/site.json):

```regen-include
site-pages
```

Start a smaller site of your own:

```sh
regen init --kind site --output my-site
regen run --root my-site
regen preview --root my-site
```

```text
Created site project in my-site. Next: regen run --root "…/my-site"
Installed public/index.html. Preview: regen preview --root "my-site"
Watching selected sources. Output: public/current/index.html. Press Enter to stop.
Preview http://127.0.0.1:42549/ (generation watch-…)
```

The site you are reading is one such build. The [site and preview data flow](architecture.md#doc-diagram-1-view-site) shows how a finished generation reaches the preview server.

## Edit and preview

Open the printed URL. Edit `home.json`, save, reload. A broken edit keeps the last good page on screen. Press Enter to stop; the built files stay.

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

```text
my-site/
  regen.project.json   what to build and where to put it
  site.json            pages, routes, languages, copied files
  home.json            content of the home page
  guide.json           content of the second page
  shared.json          text every page shares, such as the footer
  language.json        labels for one language
  page.html            the template every page shares
  site.css             the look
  public/              the built site
```

**Words → `*.json`. Layout → `page.html`. Look → `site.css`. Pages and files → `site.json`.** Edit sources and rebuild; the next build replaces `public/`. `init` creates a new directory and leaves an existing one alone.

## Add a page

Write the content, for example `about.json`:

```json
{
  "title": "About",
  "description": "Who keeps these notes.",
  "data": {"heading": "About", "sections": [
    {"heading": "Contact", "paragraphs": ["Write to us."]}
  ]}
}
```

Name it in the `pages` list of `site.json`:

```json
{"translation_id": "about", "language": "en", "slug": "about", "template": "page.html", "data": "about.json"}
```

Run `regen run --root my-site`. The page is `public/about/index.html`, and the navigation picks it up. `slug` is the address; `""` is the home page. `title` and `description` are required; everything under `data` is yours and reaches the template as `page.data`.

**Every file is named in `site.json`.** ReGen reads exactly the files you list, so add each new page and stylesheet there.

## Add a stylesheet, image or download

List the file under `assets` and link it from the template by its name:

```json
{"resource": "notes.txt", "destination": "assets/notes.txt"}
```

```html
<a href="{{ assets['notes.txt'] }}">Notes</a>
```

## Write a page in another format

A page is HTML unless it names another file. Give it a `file`, and its template writes that file in the page's directory:

```json
{"translation_id": "agents", "language": "en", "slug": "agents", "file": "all.txt", "template": "agents.txt", "data": "agents.json"}
```

The page is `public/agents/all.txt`; with `"slug": ""` it is `public/all.txt`. The extension names the media type (`.txt`, `.md`, `.json`, `.xml`, `.csv`, `.tsv`, `.svg`, `.yaml`, `.toml`, `.css`, `.js`, `.ics` and a few more). Any other name needs `"media_type"`, such as `"file": "rules.data", "media_type": "text/csv"`.

**Only HTML pages are processed as HTML.** Every other page is written exactly as the template renders it: nothing is escaped unless the template says so (`{{ value | escape_xml }}` for XML and SVG, `{{ value | json_encode() }}` for JSON), and no link check or source comment is added. A `.json` page must still be valid JSON with unique keys, or the build stops. The page has the same context as the others, is listed in `navigation` with its `media_type`, has its own page report and is recorded with its media type in `regen-site.json`; `sitemap.xml` lists the HTML pages only. Show only the HTML pages in a menu with `{% if item.media_type == "text/html" %}`.

## Keep data in TOML or YAML

Page, language and shared data can be JSON, TOML or YAML. The extension decides (`.json`, `.toml`, `.yaml` or `.yml`); name the format for any other file name in `data_formats`:

```json
"pages": [{"translation_id": "rules", "language": "en", "slug": "rules", "template": "page.html", "data": "rules.toml"}],
"data_formats": {"records.data": "yaml"}
```

ReGen reads TOML and YAML with its own readers and the same checked conversion to JSON that `regen convert` uses: a duplicate key, a TOML date or a value JSON cannot hold stops the build and names the file. Templates see the same values either way. `regen-site.json` records the original file with its digest and media type, and each value's origin in the page reports is its place in that file.

## Use the template

`page.html` is a [Tera](https://keats.github.io/tera/docs/#templates) template. The starter already uses the values you need most:

| Value | Contents |
| --- | --- |
| `page.title`, `page.description`, `page.data` | The current page's data |
| `project.title` | `site.title` from `site.json` |
| `navigation` | Every page of this language: `id`, `title`, `path`, `media_type` |
| `translation_id` | The current page's id, for marking it in the navigation |
| `alternates` | The same page in the other languages: `code`, `name`, `path`, `url` |
| `language.code`, `language.direction` | For `<html lang dir>` |
| `shared`, `site` | `shared.json` and the current language's data file |
| `assets['name']` | Link to a copied file |
| `site_root`, `canonical_url` | Link to the home directory; the page's full address |

In an HTML page, text is HTML-escaped when it is inserted; other pages escape only what the template escapes. Navigation lists pages in `translation_id` order.

## Add a language

The [bilingual example](../examples/site/) builds German and English from one template:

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

In [`site.json`](../examples/site/site.json), each language has an entry under `languages` and its own row per page. Rows with the same `translation_id` are translations of each other, so the slugs can differ (`bearbeiten`, `edit`). The default language sits at the root; the others get their code as a prefix.

**Same `translation_id` in every language.** A page that is missing in one language stops the build:

```text
regen: site_config: each locale requires exactly one homepage and the complete matching translation IDs
```

## Share it

Copy `public/` to your host, or open `public/index.html` directly. The starter links stay relative, so the site works from any directory. `preview` serves on your own machine only. `public/regen-site.json` lists every file of the build with its digest, the same kind of record you [traced](trace.md) for a conversion.

## Next

[Build a one-file report](report.md): the same data and template idea, delivered as a single self-contained page.

Options for `run`, `preview` and `site` are in [Commands, options and formats](reference.md#init-run-preview).
