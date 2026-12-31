<!-- SPDX-License-Identifier: Apache-2.0 -->
# Write a guide in Markdown

Turn a README and a set of Markdown chapters into a guide with navigation, checked links and downloadable sources. [Select your own pages](#document-your-own-project) or try the ReGen guide first.

## Preview this guide

From a ReGen checkout, run `docs-dev` with the default CLI's `documentation` feature. Choose a **new output directory outside the sources** for each session:

```sh
regen docs-dev --source-root . --output /tmp/regen-docs --session docs-1
```

```text
{"format":"regen.service-ready/1","session_id":"docs-1","kind":"development","url":"http://127.0.0.1:43005/", …}
```

Open the printed `url` and edit a selected Markdown file. The live preview updates automatically after a successful save. If an edit breaks the build, the preview shows the error and keeps the last good guide available. Fix the source and save again. Press Enter to stop.

**Open snapshot** opens a static tab that does not follow edits. Navigating to a page from the previous generation returns you to the live preview. An expired snapshot returns a 404 page with a link home. To serve an already built guide, use [inspect](reference.md#docs-dev-and-inspect).

### Search the guide

Press `/` outside an editor to search across the guide. Type a phrase, command option or error code. Results show the page, the section and the matching passage. Exact phrases come first, followed by passages containing all the words. Use the arrow keys to move through results and Enter to open one. Escape clears the search.

The link scrolls to the matching text and highlights it. Copy the address to share the match. The reference guide builds its index from the same pages it renders, including code, tables, included text and glossary entries. The index works offline. A successful preview rebuild refreshes the results; a failed save keeps the last good guide and index together.

### Inspect a live guide

To open the Markdown or template behind a passage in VSCodium, [install the extensions](edit-from-browser.md#install-the-extensions) and [prepare a live guide](edit-from-browser.md#prepare-a-live-guide). Use `docs-dev --evidence complete` for source inspection. The default `none` keeps no editor catalog; `summary` is unavailable.

If a build exceeds the [catalog limit](agents/documentation.md#page-selection), you can still read the pages. Never use an earlier catalog to select their sources.

## Document your own project

For a new guide, create `my-docs/README.md` and `my-docs/docs/guide.md` with a heading and a paragraph each. For an existing project, substitute your own paths and titles. Save this selection as `docs/guide-pages.json` under the project root:

```json
{
  "format": "regen.guide-selection/1",
  "pages": [
    {"source": "README.md", "title": "My project", "slug": "", "id": "p01-home"},
    {"source": "docs/guide.md", "title": "Guide", "slug": "guide", "id": "p02-guide"}
  ],
  "supplementary_roots": [],
  "excluded_components": [".git", "target"]
}
```

`source` is relative to the project root. `title` labels the page in navigation. List pages in reading order. The empty `slug` marks the entry page. To discover other `.md` files, list directories in `supplementary_roots` and names to skip in `excluded_components`.

From the parent of `my-docs`, preview with ReGen's page template. Replace `/path/to/regen-checkout` with your local checkout:

```sh
regen docs-dev --source-root my-docs --output /tmp/my-docs-out --session my-docs-1 \
  --resource-root /path/to/regen-checkout
```

Open the printed URL and follow **Guide**. Set `"title": "My project guide"` at the top level of the selection to replace **Source documentation** in the header and tab. If you have only part of the project, see [Read an incomplete excerpt](#read-an-incomplete-excerpt).

### Build without the ReGen checkout

For a project you distribute, create a plain-text template `docs/agents.txt` for the text edition and save this [guide manifest](agents/cli.md#project-commands) as `regen.project.json`:

```json
{
  "format": "regen.project/2", "kind": "guide",
  "config": "docs/guide-pages.json", "input": null,
  "template": "docs/agents.txt", "resources": {}, "output": "public"
}
```

Run `regen run --root my-docs` to replace the dedicated `public/` directory with the selected pages and `agents/all.txt`. Open `my-docs/public/index.html`. Use `docs-dev` rather than `regen preview` for live guide editing.

### Use a shared page template

To use a [component library](agents/component-libraries.md) for the HTML pages, add `"libraries":{"ui":null}` and `"shell":"ui"` to a `regen.project/2` manifest. From the project root, run `regen run --library ui=../my-theme`. The project template still renders the text edition.

For a chapter that exceeds the Markdown source limit, raise `limits.markdown_bytes` or run `regen run --limit markdown_bytes=33554432` to admit up to 32 MiB. Normalized pages and attachments have [separate limits](agents/component-libraries.md#set-rendering-limits).

## Write pages

Use Markdown with tables, ~~strikethrough~~ and task lists:

```markdown
| Key | Value |
| --- | --- |
| a   | 1     |

- [x] Written
- [ ] Reviewed
```

From `README.md`, link to `[the guide](docs/guide.md)`. ReGen rewrites links to selected pages and checks targets and `#heading` fragments. If a link points to any other local file, including unselected Markdown, ReGen includes its exact bytes as an attachment. Review what you link before sharing.

For diagrams, use a [native diagram block](diagrams.md#put-it-in-a-guide) when readers need interactive views. For a static illustration with selectable text, put a local SVG image on a line of its own, for example `![Order flow](orders.svg)`. Use a bitmap for a screen capture or when the destination requires it. ReGen retains the file you select.

Use `mailto:` for email and `./` to require a file. A reference such as `[hi]: diagram@2x.png` resolves locally first. See the [Markdown profile](agents/documentation.md#markdown-adapter-profile) for supported media and missing-file rules.

Select an agent’s [`SKILL.md`](agents/documentation.md#render-a-skill-page) like any other chapter. The ReGen reader displays the name, license and description above the article and keeps the frontmatter out of the page outline.

To let readers expand optional instructions, put `<details>` and `<summary>Show instructions</summary>` on consecutive lines. Leave a blank line on each side of the Markdown instructions, then close with `</details>`. Use plain text in the summary and omit attributes on both tags.

### Write mathematics

Use `$...$` for an expression in a sentence or table cell and `$$...$$` on its own line for a displayed equation. ReGen compiles a bounded TeX subset to native MathML Core. The browser displays the result without JavaScript.

For example, write `$x_i$` for the observation $x_i$. The arithmetic mean of $n$ observations is

$$\bar{x} = \frac{1}{n}\sum_{i=1}^{n} x_i$$

Use `\mid` for a vertical bar in a table. To show the source literally, use a code span or a fenced block. A malformed expression stops the build at its [source byte range](agents/documentation.md#math-expressions).

### Read an incomplete excerpt

ReGen refuses missing files by default. In 2.1, add `"missing_links": "placeholder"` to the selection to show absent images and attachments as labels and addresses. The guide marks incomplete pages and editions; `regen run --json` lists each occurrence. Restore the files before publication.

A missing selected page or include, unsafe path, unreadable file or case mismatch still stops the build. Match every directory and filename exactly.

### Highlight a note

Start a block quote with `[!NOTE]`, `[!TIP]`, `[!IMPORTANT]`, `[!WARNING]` or `[!CAUTION]` on its own line. The page summary skips these notes.

```markdown
> [!NOTE]
> Keep the generated guide outside the source directory.
```

## Build an interactive example

Use a diagram when readers need to follow links in their own order. Use a guided story when one observation sets up the next.

### Add a diagram

Put a [complete diagram](diagrams.md) in a `regen-diagram` fence for selection, zoom and linked views. For the [portable subset](diagrams.md#exchange-diagrams), use `regen-mermaid` or `regen-plantuml`. Plain `mermaid` and `plantuml` fences show source.

````markdown
```regen-diagram
{"format": "regen.diagram/1", "id": "orders", "title": "Order flow", …}
```
````

### Add a guided story

In a `regen-exploration` fence, give each moment a title, an observation and a clue. This story asks readers to distinguish an observation from its possible causes:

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

The [exploration contract](agents/exploration.md) covers scenes with images, anchors, exercises and comparisons. Readers can use the transcript or move between moments in full screen.

## Include generated content

To keep a table or list in sync with its source, declare it in `docs/guide-pages.json` and use its name in a `regen-include` fence:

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

`source` names Markdown, such as a [page generated by a site build](site.md#write-a-page-in-another-format). A [Tera](https://keats.github.io/tera/docs/#templates) `template` reads one JSON, TOML or YAML file as `data`. The extension or `format` selects the reader. Escape values yourself; the template writes Markdown without automatic escaping.

Links resolve relative to the including page. Headings join its outline; duplicate anchors get a number. Unknown or nested includes stop the build. The [include record](agents/documentation.md#includes) in `adapter.json` identifies the inputs and result by digest.

### Include formalizations

`regen formalizations` groups Lean theorems, Kani harnesses and agreement tests by the unit they describe. It reads source declarations and recorded outcomes without running the proofs. Readers can follow a property across units in the composition diagram and expand each unit to inspect its evidence.

Declare the units and their sources in a [formalization specification](agents/cli.md#formalizations). Generate the fragment before building the guide.

```sh
regen formalizations --root . --spec docs/formalizations.json --output generated
```

Add `"properties": {"source": "generated/formalizations.md"}` to `includes` and place `properties` in a `regen-include` fence. Keep `generated` separate from your inputs. The command replaces that directory on each successful run.

### Link identifiers to their definitions

If a table defines `REQ-1` in its first column, add `defines` to the include. Set `page` to the ID of the page that embeds it:

```json
"includes": {
  "requirements": {
    "source": "build/requirements.md",
    "defines": {"page": "requirements", "kind": "first-cell"}
  }
}
```

Embed `requirements` once on that page. ReGen links `REQ-1` in prose, inline code and table cells to the defining row, even from earlier pages. Select the ID in the row to share its `#ID-REQ-1` address. These links work offline without JavaScript.

Use `list-item` for a list such as `- **REQ-1.** Keep the original.` or `cell-codes` for a group of identifiers written as separate code spans in the first column. Use `[the original](id:REQ-1)` to require a target: an unknown ID stops the build. See [Identifier links](agents/documentation.md#identifier-links) for matching rules and limits.

## Add a glossary

Write terms in `docs/glossary.json`. In `docs/guide-pages.json`, select a glossary page and name its ID with the glossary file:

```json
"glossary": {"source": "docs/glossary.json", "page": "glossary"}
```

The page's Markdown introduces the entries. Each entry has its own anchor and lists the forms to match:

```json
{"id": "assumption-of-use", "term": "assumption of use",
 "forms": {"plural": ["assumptions of use"], "abbreviations": ["AoU"]},
 "match": "auto", "level": "basic",
 "definition": "A condition you must make true before relying on a result."}
```

Term help starts off. Readers can turn on hints or links under **Reading options**.

ReGen rejects automatic terms whose page contexts provably overlap. If it cannot decide that in advance, it leaves ambiguous matches unmarked and reports them. Write `[[assumption-of-use|this assumption]]` to choose a meaning, or restrict matches by page with `contexts`. See the [glossary example](../examples/glossary/README.md) and [matching rules](agents/glossary.md).

## Publish

Before sharing, check the rendered pages and the files they link to. The guide renders balanced disclosures, omits HTML comments and displays other raw HTML as text. Use local files for SVG images so both the renderer and presentation controller can read them. Keep offline links inside the guide's inventory. For links to sibling manuals, build a routed collection at its declared prefix.

For a guide with a public address, set `public_url` in `docs/guide-pages.json` to the site's root URL, ending in `/`. For a standalone guide, the sitemap starts at that address. The ReGen assembly mounts its guide under `guide/`. Leave it out for a local build.

### Assemble the ReGen guide

To assemble ReGen's own static guide with its original sources and link checks, use `scripts/documentation.py`, not `docs-dev`. Check the [assembler prerequisites](agents/documentation.md#prerequisites) and [build commands](agents/documentation.md#generation). The [guide data flow](architecture.md#doc-diagram-1-view-guide) shows which sources the build retains.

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

For a branded reading copy, pass `--guide-library DIR` to `scripts/documentation.py` with a trusted, complete `regen-docs` library. ReGen renders the selected templates in a separate staging tree. `ASSEMBLY.json` identifies the library files. The source archive still contains the original product sources.

### Rebuild only what changed

Keep a cache directory between builds and name it each time:

```sh
python3 scripts/documentation.py --profile guide --cache target/docs-cache --output target/docs-2
```

Choose a new output directory even on a cache hit. The assembler reuses guide and API results when declared sources, toolchain, Cargo settings and ReGen executable match. Steps with undeclared inputs, such as external adapters, always rerun. Built-in steps rely on accurate input declarations ([RG-AoU-5](assumptions.md#ID-RG-AoU-5), [incremental evaluation](agents/operations.md#incremental-evaluation)). Delete the cache to start over.
