<!-- SPDX-License-Identifier: Apache-2.0 -->
# Glossaries and term help

> **Agent track.** Exact contracts for coding agents and integrators. To get ReGen running, read [Getting started: installing ReGen](../start.md).

When a word has two meanings in a guide, give each sense its own entry in `regen.glossary/1`. Use page contexts if the senses occur on different pages. If they share a page, make at least one sense explicit and link to it by ID.

## Scope and ownership

The author supplies definitions and every surface form to recognize. ReGen applies no inflection rules and never guesses between two entries. A match identifies a spelling in context; it does not verify correct usage or establish domain acceptance.

The `regen-cli` feature `documentation` selects `terms` for the `regen_render::terms` matcher. ReGen owns the format, guide annotation, generated glossary page and browser component `regen-terms.js`.

## Format

`regen.glossary/1`: closed JSON ([schema](../../crates/regen-render/contracts/glossary.schema.json), `urn:regen:glossary:1`). Unknown members, duplicate member names, `null`, numbers and booleans refuse. The example is [`examples/glossary/docs/glossary.json`](../../examples/glossary/docs/glossary.json).

| Member | Rule |
| --- | --- |
| `format`, `id`, `title`, `language` | `regen.glossary/1`; an id (below); one line; a language tag such as `en` |
| `domains[]` | Optional, ordered: `{id, label, description?}`. Groups on the glossary page and the reader's familiar-topic filter |
| `protected[]` | Optional: phrases never marked, nor anything inside them (`trust roots` keeps `roots` unmarked there), nor a longer form that holds one. Matched case-insensitively |
| `entries[]` | At least one |

Entry:

| Member | Rule |
| --- | --- |
| `id` | Page anchor: `[a-z0-9][a-z0-9-]*`, at most 64 bytes. Entries and domains share one namespace |
| `term` | Canonical form, sentence case |
| `qualifier` | Optional sense, shown as *element (of an argument)* |
| `forms` | Optional: `plural[]`, `abbreviations[]`, `abbreviation_plurals[]`, `aliases[]`, each optional; every form written out |
| `match` | `auto`: recognized in prose; `explicit`: only through an explicit reference |
| `case` | Optional. `insensitive` (default) or `sensitive`: the term, plurals and aliases match only as written. Abbreviations and their plurals always match as written. State `sensitive` for identifier-like terms (`AoU-6`, `DD-33`, `W5`) |
| `contexts[]` | Optional, `auto` entries only: page globs, a leading `!` excludes ([Contexts](#contexts)) |
| `definition` | One line of plain text for the explanation overlay; may hold inline code between single backticks (never marked) and explicit references `[[id\|text]]`, read left to right, whichever starts first taken whole: code may hold brackets, and a reference's text may hold code |
| `body` | Optional Markdown for the glossary page: no heading, no component fence; links resolve beside the glossary file |
| `domains[]`, `level` | Optional declared domain IDs; `basic`, `intermediate` or `specialist`: how specialized the term is |
| `related[]` | Optional entry ids, not itself, each once |
| `source` | Optional `{label, href}`: where it is defined normatively; `https` or relative to the glossary file |
| `instance_of` | Optional concept id, an entry that is not itself an instance (`aou-6` of `assumption-of-use`). An instance's definition is its own statement; it is listed under its concept |

Required: `id`, `term`, `match`, `definition`, `level`; an omitted `forms`, `domains` or `related` is empty. A form is words separated by single spaces with at least one letter or digit, no control character and no `[` or `]`. Within an entry a form appears once.

### Contexts

For a glossary at `docs/glossary.json`, the page `docs/case/argument.md` has the context path `case/argument.md`. Relative links and contexts both start at the glossary's directory, so moving the glossary and its pages together preserves the matches.

For two senses of one word, set `"contexts": ["!case/**"]` on one entry and `["case/**"]` on the other. The first applies outside `case/`, the second inside it. A page must match at least one positive glob if there are any, and no `!` glob.

- Separate segments with `/`. A segment consisting of `**` matches zero or more whole segments, including `..`. A page outside the glossary directory starts with `../`; positive globs without `**` cannot reach it.
- Within a segment, `*` matches any run of characters and `?` matches one. Neither matches `/` or a whole `.` or `..` segment. Other characters are literal except the reserved `[`, `]`, `{`, `}` and `\`.

### Ambiguity

Two `auto` forms collide when their case-insensitive keys are equal, unless both require exact case and differ in spelling (`Lean` and `LEAN`, both `sensitive`). ReGen rejects a protected phrase equal to an `auto` form.

If colliding entries can apply on the same page, the decoder names the form and both entries and refuses the glossary. Give the entries disjoint contexts, make one `explicit` or remove the shared form from one entry.

The decoder checks context overlap by walking the product of the two context automata and the automaton for valid paths. If it cannot decide within 4,096 explored states, it admits the pair and lists it in `undecided_overlaps`. On a page where both apply, it leaves the form unmarked and reports the ambiguity in the [build record](#build-record).

### Limits

The glossary file can use 1/32 of the [product budget](cli.md#choose-rendering-capacity-and-retained-records), the same share as a Markdown source. Each other limit scales with the file limit. A refusal names the ceiling and any capacity that admits the input, as in `glossary entries: 2049 is above this capacity's ceiling of 2048; the large capacity admits it (--capacity large)`.

| Ceiling | `bounded` | `large` (documentation default) |
| --- | --- | --- |
| File | 1 MiB | 16 MiB |
| Entries | 2,048 | 32,768 |
| Forms per entry, term included | 32 | 512 |
| One form, title, label, qualifier or source label | 256 bytes | 4,096 bytes |
| Definition, domain description | 1 KiB | 16 KiB |
| Body | 16 KiB | 256 KiB |
| Domains / protected phrases | 64 / 512 | 1,024 / 8,192 |
| Contexts / related entries per entry | 16 / 64 | 256 / 1,024 |

## Recognition

ReGen resolves explicit references before scanning for automatic matches. Use `[[id|text]]`, the Markdown link `[text](term:id)` or a link to the entry anchor on the glossary page (`glossary.md#packet`). An unknown ID stops the build.

Only `[[` immediately followed by an entry ID and `|` starts a reference. Close it with `]]`. Its text must contain at least one non-whitespace character and no `[`, `]` or `|`. Other `[[` or `]]` sequences remain literal, so JSON in prose stays as written.

The matcher scans left to right. At each possible word start, it chooses the longest applicable form or protected phrase ending on a word boundary, then resumes after it.

- Word characters: Unicode `Alphabetic` and `N*`, `_`, combining marks (U+0300–036F, 1AB0–1AFF, 1DC0–1DFF, 20D0–20FF, FE20–FE2F), ZWJ and ZWNJ. A boundary is required only between two word characters: hyphens and apostrophes separate words (`packet-level` marks `packet`; `AoU-12` marks the abbreviation `AoU` where `AoU-12` is no entry).
- A run of Unicode `White_Space` (line breaks and no-break spaces included) is one space of a form.
- Case-insensitive means equal after each character's Unicode lowercase mapping (`char::to_lowercase`, and `toLowerCase` per code point in the browser): no locale and no final-sigma context, so `ΣΊΣΥΦΟΣ` does not match `Σίσυφος`.
- Never marked: a protected phrase, a form inside one, and a winning form that holds one (its whole span stays unmarked and counts as protected); an entry's own forms in its own definition and body.

## Guide option

- `regen documentation --glossary PATH --glossary-page PAGE_ID SOURCE_ROOT PREPARED_INPUT_ROOT STAGE …`: `PATH` below `SOURCE_ROOT`; `PAGE_ID` a page of `pages.json`. Given together or not at all.
- `docs/guide-pages.json` (`regen.guide-selection/1`): optional member `"glossary": {"source": PATH, "page": PAGE_ID}`, read by `docs-dev` and `scripts/documentation.py`. `docs-dev` also takes `--glossary` and `--glossary-page` (for `--inputs-root`); naming it both ways refuses with `docs_selection`. The glossary is a watched source.
- Annotated: paragraphs, list items, table body cells, block quotes and the inline markup inside them. Not: headings, links, image text, table heads, code (fenced, indented, inline), authored raw HTML shown as text, component sources. An explicit reference in a heading, link, image text or table head refuses.
- In a table body cell, write `[[id|text]]` as in a paragraph. The bar after the id belongs to the reference. Other bars separate cells unless escaped as `\|`. Use inline code to show a reference literally.
- Markup: `<span class="regen-term" data-term="ID">` (inert: unstyled until term help is on) and `<a class="regen-term-ref" data-term="ID" href="…/glossary/index.html#ID">`. A run with nothing recognized keeps the parser's own rendering.
- Refusal codes: `docs_terms` (references, placement, glossary page), `glossary` (the file), `usage`.

### Glossary page

- The page `--glossary-page` names keeps its route and its Markdown as the introduction; the entries follow in `<section class="regen-glossary">`: an `h2` per domain with entries (anchor: the domain id; in declaration order), then *Other terms* (`other-terms`) for entries without one; entries in file order under their first domain, instances under their concept.
- Each entry is `<div id="ID" data-regen-term-entry="ID">`: the term and qualifier; the definition, annotated, references linking `#ID`; the body; the forms; level, further domains and source; related entries.
- Links to `glossary.md#anchor` keep working where the entry id equals the old anchor, the heading slug of an authored entry: move the entry into the glossary file with that id and drop the authored heading. An authored heading whose anchor an entry or domain also names refuses.
- The generated headings join *On this page*; the source path explorer names the glossary file, its digest and size, retained at `assets/source/PATH`.

### Build record

With a glossary, `adapter.json` gains a `glossary` record. To investigate an unmarked form, compare the affected page's `annotations` with `diagnostics`.

| Record fields | What to inspect |
| --- | --- |
| `format`, `id`, `title`, `language`, `sha256`, `bytes` | Identity of the supplied glossary |
| `entries`, `concepts`, `instances`, `auto`, `explicit`, `forms`, `domains`, `protected` | Counts by category |
| `undecided_overlaps`, `selection`, `page {id, source, route}`, `data`, `matching` | Context decisions, selected page and matching data |
| `annotations[] {page, terms, references, protected, entries}` | Matches and references per page |
| `diagnostics[] {kind: "ambiguous_form", page, text, entries, occurrences}` | Competing entries and the number of unmarked occurrences |

Each `pages[]` record gains `terms`. The guide gains `assets/regen-terms.css`, `regen-terms.js` and `regen-terms-data.js`.

## Term help in the browser

| Mode | Marks | Explanation |
| --- | --- | --- |
| **off** (default) | None; references are ordinary links | None |
| **hints** | A quiet dotted underline in the muted tone; the first marked use of each term on a page, or in a region marked in the browser with `annotate`, is one tab stop (`role="button"`), the others are not | Hover, focus or a press; a second press on the explained term (Enter, Space, click or tap) opens its entry |
| **links** | Every selected use links its entry | Hover or focus; by touch the first press explains and the second follows |

The overlay shows the term, qualifier, plain-text definition and **Open in glossary**. An abbreviation expands in place (*AoU: assumption of use*). An instance names its concept using the first plural (*One of the assumptions of use*). Pressing a hint pins the explanation and adds *or press the term again*. The link itself is outside the tab order. Escape, blur or a press elsewhere dismisses the overlay.

### Select which terms to explain

Under **Reading options**, choose the mode, experience, known topics and whether to mark only the first use per page or browser-annotated region. New readers see all levels; readers with some background see intermediate and specialist terms; experts see specialist terms. An entry with all its domains marked known gets no mark. Each glossary entry offers *Mark as selected*, *Always mark* and *Never mark*.

Settings persist in `localStorage` (`regen.terms.v1`) when available and otherwise apply only to the page. Resetting reading options also resets term help. Use `?terms=off|hints|links` to link or capture one mode without changing the saved setting.

### Annotate browser-rendered text

`window.RegenTerms` exposes `annotate(element)`, `refresh()`, `mode()` and `setMode(mode, {store})`; `core` holds the matcher. `annotate(element)` marks text and returns the count. The diagram inspector uses it for statements and descriptions.

Supply `window.RegenTermsData` (`regen.glossary-data/1`, a static script) or a `<script type="application/json" id="regen-terms-data">` block. Set `data-regen-terms-glossary` to the glossary page, empty on that page, and `data-regen-terms-exclude` to the automatic entries that do not apply. The component inserts text as text, without network requests, `eval` or inline handlers.

The single overlay uses `position: fixed` and the popover top layer where supported. It reserves no space and leaves the layout unchanged. While visible, `aria-describedby` points to it. The component uses the host's `--cx-muted-ink`, `--line-strong`, `--surface` and `--focus` tokens, disables transitions under `prefers-reduced-motion`, prints marks as plain text and uses system colors under `forced-colors`.

## Rust interface

`regen_render::terms`, feature `terms`, no dependency:

```rust
Glossary::decode(bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<Glossary>
Glossary::{id, title, language, domains, protected, entries, entry, sha256, bytes, concept, instances, undecided, summary}
Glossary::applies(&self, id: &str, path: &str) -> bool
Glossary::page(&self, path: &str) -> Page<'_>                 // path relative to the glossary's directory
Page::scan(&self, text: &str) -> Vec<Found<'_>>          // byte ranges: Term, Protected, Ambiguous, Own
Page::annotate(&self, text: &str, links: &Links<'_>, record: &mut Record) -> Result<Option<String>>
Page::annotate_own(&self, text, links, record, own: &str) -> Result<Option<String>>
Page::excluded(&self) -> Vec<&str>
Glossary::render_page(&self, page: &Page<'_>, parts: PageParts<'_>) -> Result<RenderedPage>
Glossary::data(&self) -> Value; Glossary::data_script(&self) -> Result<String>
references(text: &str) -> Result<Vec<Piece<'_>>>; inlines(definition: &str) -> Result<Vec<Inline<'_>>>
GlossaryLimits::of(limits: &Limits) -> GlossaryLimits
FORMAT, DATA_FORMAT, SCHEMA, COMPONENT_JS, COMPONENT_CSS
```

To integrate the matcher in another renderer:

1. Decode once. For each page, call `page(path)` with the page's path relative to the glossary directory.
2. Pass each prose run to `annotate`, skipping code, links and headings. Use the returned escaped HTML or keep your own rendering for `None`.
3. Call `render_page` with your Markdown renderer for entry bodies and your link resolver for sources.
4. Ship `COMPONENT_JS`, `COMPONENT_CSS` and `data_script()`. Set the two `data-regen-terms-*` attributes on an ancestor of the article. To include settings, put an empty `<div data-regen-terms-settings hidden>` in the options form.

## Checks

| Check | Command |
| --- | --- |
| Format, matcher, page and data | `cargo test -p regen-render --features terms` |
| Rust and browser matcher agree | `node --test crates/regen-render/tests/terms/component.test.mjs` against `tests/terms/vectors.json`, which `cargo test -p regen-render --features terms --test terms` holds equal to what the Rust matcher computes for `tests/terms/cases.json` (a stale file refuses, and the recomputed one is written below `CARGO_TARGET_TMPDIR` for review) |
| Guide build, references, page, record, `docs-dev` | `cargo test -p regen-cli --bin regen documentation` |
| Browser | `node crates/regen-render/tests/terms.browser.run.mjs STAGE/guide [SCREENSHOTS]` on the built example; drives headless Chromium without a dependency (`CHROMIUM`, `PROFILE_ROOT`) |

*Observed* on 2026-11-29 with Node 22 and Chromium: the 39 vector tests pass (24 texts, 14 reference cases, one static check); on the example guide the browser check reports `ok` for off by default, hints, the overlay with Escape, abbreviation and instance explanations, the settings, links, the diagram inspector, per-entry choices, print, forced colours and reduced motion, and no script error.
