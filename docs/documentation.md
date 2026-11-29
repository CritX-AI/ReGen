<!-- SPDX-License-Identifier: Apache-2.0 -->
# Write a guide in Markdown

The guide you are reading is made from Markdown files, one JSON file that lists the pages, and `regen docs-dev`, which rebuilds on every save.

```sh
regen docs-dev --source-root . --output /tmp/regen-docs --session docs-1
```

```text
{"format":"regen.service-ready/1","session_id":"docs-1","kind":"development","url":"http://127.0.0.1:43005/", …}
```

## Preview this guide

Follow the [guide data flow](architecture.md#doc-diagram-1-view-guide) to see how Markdown, templates and diagrams become these pages.

Run the command from a ReGen checkout and open the `url`. Edit a Markdown file, save, reload. A broken edit keeps the last good page and shows what went wrong. Press Enter to stop.

**`--output` must be a new directory outside your sources.** Use a fresh one per session.

## Document your own project

Add `docs/guide-pages.json` to your project:

```json
{
  "format": "regen.guide-selection/1",
  "pages": [
    {"source": "README.md", "title": "My project", "slug": "", "id": "home"},
    {"source": "docs/guide.md", "title": "Guide", "slug": "guide", "id": "guide"}
  ],
  "supplementary_roots": [],
  "excluded_components": [".git", "target"]
}
```

| Field | Meaning |
| --- | --- |
| `source` | The Markdown file, relative to the project root |
| `title` | The name in the navigation |
| `slug` | The address; `""` is the first page |
| `id` | A stable name; the navigation is sorted by it |
| `supplementary_roots` | Directories whose other `.md` files are added as extra pages |
| `excluded_components` | Directory and file names to skip inside those roots |

For a guide you distribute with your own project, a [`kind: guide` manifest](agents/cli.md#project-commands) builds the selected pages and `agents/all.txt` with `regen run`. It needs no copy of the reference shell.

To preview the pages with the reference shell instead, run `docs-dev` with the resource root of your ReGen checkout:

```sh
regen docs-dev --source-root my-docs --output /tmp/my-docs-out --session my-docs-1 \
  --resource-root /path/to/regen-checkout
```

**Order pages with their `id`.** `p01-install` comes before `p02-usage`.

The guide's name in the header and the browser tab is "Source documentation" until you give it one:

```json
"title": "My project guide"
```


## Write pages

Plain Markdown, plus tables, ~~strikethrough~~ and task lists:

```markdown
| Key | Value |
| --- | --- |
| a   | 1     |

- [x] Written
- [ ] Reviewed
```

Link to another page by its file, as you would on GitHub: `[the guide](docs/guide.md)`. ReGen turns the link into the page's address and checks that the target and its `#heading` exist. A link to any other file in the project becomes a download of that exact file; images, video, captions, PDF and JSON open as themselves.

A reference such as `[full size][hi]` with `[hi]: diagram@2x.png` links to the local file. A bare email address becomes a mail link only if no local target matches. A missing target ending in `.md`, `.txt` or one of the guide’s media extensions (`.svg`, `.png`, `.jpg`, `.jpeg`, `.gif`, `.webp`, `.webm`, `.mp4`, `.vtt`, `.json`, `.pdf`, all lowercase) is a missing-file error instead. Use `mailto:` to force mail or `./` to require a file.

Code in `json`, `toml`, `yaml`, `sh`, `console`, `rust`, `html` and `tera` fences is coloured by role. Colour never changes the text: copies and downloads stay exact.

Each page offers its original Markdown as a download, and headings get stable anchors. Readers who use a screen reader get named tables and named checkboxes without extra markup.

## Add a diagram

Put a diagram book in a `regen-diagram` fence and it renders in place, with selection, zoom and linked detail views. The next page shows the format.

````markdown
```regen-diagram
{"format": "regen.diagram/1", "id": "orders", "title": "Order flow", …}
```
````

## Add a guided story

A `regen-exploration` fence renders a short sequence of moments a reader steps through:

```regen-exploration
{
  "format": "regen.exploration/1",
  "id": "reading-example",
  "title": "Read an observation",
  "summary": "Two moments a reader steps through.",
  "boundary": "A teaching example with invented content.",
  "moments": [
    {
      "id": "observe",
      "title": "Start with what the record says",
      "brief": "A record reports a changed condition.",
      "detail": "The record states the change and when it was seen.",
      "clue": "Read the observation before the explanation."
    },
    {
      "id": "explain",
      "title": "Then ask why",
      "brief": "Two causes fit the record.",
      "detail": "Each cause predicts something different for the next reading.",
      "clue": "Pick the check that tells them apart."
    }
  ],
  "exercises": [],
  "comparisons": []
}
```

On a scene frame, **Enter full screen** shows the picture beside the current moment, or above it on a narrow screen. Follow the story, choose a moment from the list or open the transcript without leaving full screen. Scenes with images, anchors, exercises and comparisons are described in the [exploration contract](agents/exploration.md).

## Include generated content

A table of rules, a list built from a record: write it once as data, and include it in a page. Declare each include in `docs/guide-pages.json`, then name it in a `regen-include` fence where it belongs:

```json
"includes": {
  "rule-table": {"source": "build/rules.md"},
  "rule-list": {"template": "templates/rules.md.tera", "data": "rules.toml"}
}
```

````markdown
## Rules

```regen-include
rule-list
```
````

`source` names a Markdown file, such as a `.md` page your [site build](site.md#write-a-page-in-another-format) wrote. `template` names a [Tera](https://keats.github.io/tera/docs/#templates) template that writes Markdown from one data file, which it sees as `data`; the data is JSON, TOML or YAML by its extension, or by `"format"`. The template escapes nothing unless it says so. Either way the fragment is read as Markdown of the page it lands in: its links resolve from that page and its headings join the page's contents.

**Only the files an include names are read**, and only when a page uses the include. An unknown name or an include inside an included fragment stops the build; a heading anchor the page already uses gets a number, as repeated headings do. `adapter.json` records each include a page used with the digests of what it read and wrote.

## Add a glossary

A glossary defines the terms your pages use, so a reader who does not know one can look it up where it stands. Write the terms in `docs/glossary.json` and name it, with the page it fills, in `docs/guide-pages.json`:

```json
"glossary": {"source": "docs/glossary.json", "page": "glossary"}
```

The page `glossary` keeps its Markdown as the introduction; every entry follows it with its own anchor, so `[packet](glossary.md#packet)` links the entry. Each entry states every form it is written in:

```json
{"id": "assumption-of-use", "term": "assumption of use",
 "forms": {"plural": ["assumptions of use"], "abbreviations": ["AoU"]},
 "match": "auto", "level": "basic",
 "definition": "A condition you must make true before relying on a result."}
```

The guide opens dark. Choose **Light** under **Reading options** for a light page. Your choice stays in this tab when storage is available. **Reset reading options** returns to dark.

Readers turn term help on under **Reading options**: *hints* underlines the terms quietly and explains one on hover or focus; *links* makes every use a link to its entry. They can skip topics they know, keep only the first use on a page or mark single terms on the glossary page. Off is the default, so nothing changes for a reader who does not need it.

Where a word could mean two terms, write `[[assumption-of-use|this assumption]]` to say which, or give each sense the pages it applies on with `"contexts": ["case/**"]` and `["!case/**"]`. ReGen never guesses: a word two terms claim on one page stays plain, and the build lists it. Numbered items such as `AoU-6` are entries with `"case": "sensitive"` and `"instance_of"` their concept. The [glossary example](../examples/glossary/README.md) shows all of it; the rules are in [Glossaries and term help](agents/glossary.md).

## Publish

The guide displays raw HTML in Markdown as text. Use a local file for an SVG image: the renderer accepts percent-encoded SVG data URLs, while the presentation controller accepts base64 SVG data URLs. An offline guide cannot link to an inventory outside its tree. For links to a sibling manual, build a routed collection at its declared prefix; it is not a standalone offline guide.

`docs-dev` is for writing. To produce the static guide with its sources and a complete link check, use the repository's assembler, `scripts/documentation.py`; the [documentation producer](agents/documentation.md) page has the commands and their prerequisites.

```regen-diagram
{
  "format": "regen.diagram/1",
  "id": "guide-flow",
  "title": "From Markdown to a published guide",
  "description": "Pages, originals and records travel in one directory.",
  "root": "guide-flow",
  "views": [
    {
      "id": "guide-flow",
      "title": "From Markdown to a published guide",
      "description": "Pages, originals and records travel in one directory.",
      "layout": {"kind":"architecture","direction":"right"},
      "size": "fit",
      "nodes": [
        {"id":"source","label":"Write Markdown pages","technical":"docs/*.md + docs/guide-pages.json","description":"Plain Markdown with tables and task lists. guide-pages.json lists each page with its title and address. regen docs-dev previews every save.","data":{"kind":"component","role":"input"}},
        {"id":"producer","label":"Assemble the guide","technical":"scripts/documentation.py --profile guide","focal":true,"description":"Builds the static guide into a new directory. Checks every link and heading anchor."},
        {"id":"pages","label":"Pages to read","technical":"guide/","description":"Navigation, a page outline and live diagrams.","data":{"kind":"component","role":"store"}},
        {"id":"originals","label":"Exact originals","technical":"downloads + source.tar.gz","description":"Each page offers its Markdown as a download.","data":{"kind":"component","role":"store"}},
        {"id":"records","label":"Source and link records","technical":"SOURCE.json + LINKS.json","description":"Every source with its digest; every link with its check result.","data":{"kind":"component","role":"store"}},
        {"id":"mount","label":"Serve the directory","technical":"any path, for example /regen/","description":"Links are relative, so the whole directory works wherever you copy it.","data":{"kind":"component","role":"external"}}
      ],
      "edges": [
        {"id":"capture","from":"source","to":"producer"},
        {"id":"read","from":"producer","to":"pages"},
        {"id":"retain","from":"producer","to":"originals"},
        {"id":"record","from":"producer","to":"records"},
        {"id":"mount-pages","from":"pages","to":"mount"},
        {"id":"mount-originals","from":"originals","to":"mount"},
        {"id":"mount-records","from":"records","to":"mount"}
      ]
    }
  ]
}
```

For a guide with a public address, set `public_url` in `docs/guide-pages.json` to the site's root URL, ending in `/`. The ReGen guide uses that address for its shared links and their preview image. Leave it out for a local build.

### Rebuild only what changed

Keep a cache directory between builds and name it each time:

```sh
python3 scripts/documentation.py --cache target/docs-cache --output target/docs-2
```

The API pages and the guide come from the cache when nothing they are built from changed, and are rebuilt otherwise. The output is still a new directory, byte for byte what a fresh build writes from the same inputs. Delete the cache directory to start over.

"Changed" means a change to what the build declares as its inputs: the sources, the toolchain, the Cargo settings and the ReGen executable. A step whose inputs ReGen cannot declare, such as an external adapter program, always runs again. For built-in steps ReGen trusts its own declaration of what they read ([details](agents/operations.md#incremental-evaluation)).

## Next

[Draw a diagram from JSON](diagrams.md): the figures in this guide, and how to write your own.

Options for `docs-dev` and `inspect` are in [Commands, options and formats](reference.md#docs-dev-and-inspect).
