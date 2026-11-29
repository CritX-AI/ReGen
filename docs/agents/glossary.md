<!-- SPDX-License-Identifier: Apache-2.0 -->
# Glossaries and term help

> **Agent track.** Exact contracts for coding agents and integrators. To get ReGen running, read [Install ReGen and convert a file](../start.md).

**Use this page to:** write or check a `regen.glossary/1` glossary, name it for a guide, read what a build recorded about terms, or embed the matcher, the glossary page and the term component in another renderer.

## Scope and ownership

- ReGen owns the format, the matcher (`regen_render::terms`, feature `terms`, selected by the `regen-cli` feature `documentation`), the guide builder's annotation and generated glossary page, and the browser component `regen-terms.js`.
- A glossary states definitions; annotation applies them to the words a glossary names. It does not check that a text uses a term correctly, and a definition is not domain acceptance.
- Recognition is deterministic and explicit: every surface form is written in the glossary, no inflection rule is applied, and a word two entries could mean is never guessed.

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
| `match` | `auto`: recognised in prose; `explicit`: only through an explicit reference |
| `case` | Optional. `insensitive` (default) or `sensitive`: the term, plurals and aliases match only as written. Abbreviations and their plurals always match as written. State `sensitive` for identifier-like terms (`AoU-6`, `DD-33`, `W5`) |
| `contexts[]` | Optional, `auto` entries only: page globs, a leading `!` excludes ([Contexts](#contexts)) |
| `definition` | One line of plain text for the explanation overlay; may hold inline code between single backticks (never marked) and explicit references `[[id\|text]]`, read left to right, whichever starts first taken whole: code may hold brackets, and a reference's text may hold code |
| `body` | Optional Markdown for the glossary page: no heading, no component fence; links resolve beside the glossary file |
| `domains[]`, `level` | Optional declared domain ids; `basic`, `intermediate` or `specialist`: how specialised the term is |
| `related[]` | Optional entry ids, not itself, each once |
| `source` | Optional `{label, href}`: where it is defined normatively; `https` or relative to the glossary file |
| `instance_of` | Optional concept id, an entry that is not itself an instance (`aou-6` of `assumption-of-use`). An instance's definition is its own statement; it is listed under its concept |

Required: `id`, `term`, `match`, `definition`, `level`; an omitted `forms`, `domains` or `related` is empty. A form is words separated by single spaces with at least one letter or digit, no control character and no `[` or `]`. Within an entry a form appears once.

### Ambiguity

- Two `auto` claims of one form collide when their case-insensitive keys are equal, unless both match as written and are written differently (`Lean` and `LEAN`, both `sensitive`).
- A collision refuses when the two entries can apply on one page, naming the form and both entries: give them contexts that do not overlap, make one `explicit`, or drop the form from one. The decoder decides the overlap exactly from the contexts (a walk of the product of their automata with that of valid paths). A pair it cannot decide within 4,096 explored states is admitted and listed as `undecided_overlaps`; on a page where both apply the form stays unmarked and is reported ([Build record](#build-record)).
- A protected phrase equal to an `auto` form refuses.

### Contexts

- Matched against the page's source path relative to the directory of the glossary file, as the glossary's own relative links are: `case/argument.md` for the page `docs/case/argument.md` of a glossary `docs/glossary.json`; a page outside that directory starts with `../`, which no positive glob without `**` reaches, since `*` and `?` never match a `.` or `..` segment. Moving the glossary with its pages keeps its contexts.
- `/`-separated segments. `**` alone in a segment matches zero or more whole segments, `..` included; inside a segment `*` matches any run of characters and `?` one, never `/` and never a whole `.` or `..` segment; other characters are literal; `[`, `]`, `{`, `}` and `\` are reserved.
- An entry applies on a page that matches at least one positive glob, or any page when it has none, and no `!` glob. One word in two senses: `"contexts": ["!case/**"]` on one entry, `["case/**"]` on the other.

### Limits

Each ceiling is a fixed share of the selected capacity's product bytes (`memory_bytes / 8`); the file's is the Markdown source ceiling. A refusal names the ceiling and the capacity that admits the input: `glossary entries: 2049 is above this capacity's ceiling of 2048; the large capacity admits it (--capacity large)`.

| Ceiling | `bounded` | `large` (documentation default) |
| --- | --- | --- |
| File | 1 MiB | 4 MiB |
| Entries | 2,048 | 8,192 |
| Forms per entry, term included | 32 | 128 |
| One form, title, label, qualifier or source label | 256 bytes | 1,024 bytes |
| Definition, domain description | 1 KiB | 4 KiB |
| Body | 16 KiB | 64 KiB |
| Domains / protected phrases | 64 / 512 | 256 / 2,048 |
| Contexts / related entries per entry | 16 / 64 | 64 / 256 |

## Recognition

- References first: `[[id|text]]` and the Markdown link `[text](term:id)`. A reference starts where `[[` is directly followed by an entry id and `|`; it must then close with `]]`, its text holding a character other than white space and no `[`, `]` or `|`, or the build refuses. Any other `[[` or `]]` is text, so JSON in prose stays as written. A link to an entry anchor of the glossary page (`glossary.md#packet`) is a term reference too. An unknown id refuses.
- Then left to right: where a word may start, the longest form that an applicable entry or a protected phrase claims and that ends on a word boundary wins; scanning resumes after it. Leftmost, then longest.
- Word characters: Unicode `Alphabetic` and `N*`, `_`, combining marks (U+0300–036F, 1AB0–1AFF, 1DC0–1DFF, 20D0–20FF, FE20–FE2F), ZWJ and ZWNJ. A boundary is required only between two word characters: hyphens and apostrophes separate words (`packet-level` marks `packet`; `AoU-12` marks the abbreviation `AoU` where `AoU-12` is no entry).
- A run of Unicode `White_Space` (line breaks and no-break spaces included) is one space of a form.
- Case-insensitive means equal after each character's Unicode lowercase mapping (`char::to_lowercase`, and `toLowerCase` per code point in the browser): no locale and no final-sigma context, so `ΣΊΣΥΦΟΣ` does not match `Σίσυφος`.
- Never marked: a protected phrase, a form inside one, and a winning form that holds one (its whole span stays unmarked and counts as protected); an entry's own forms in its own definition and body.

## Guide option

- `regen documentation --glossary PATH --glossary-page PAGE_ID SOURCE_ROOT PREPARED_INPUT_ROOT STAGE …`: `PATH` below `SOURCE_ROOT`; `PAGE_ID` a page of `pages.json`. Given together or not at all.
- `docs/guide-pages.json` (`regen.guide-selection/1`): optional member `"glossary": {"source": PATH, "page": PAGE_ID}`, read by `docs-dev` and `scripts/documentation.py`. `docs-dev` also takes `--glossary` and `--glossary-page` (for `--inputs-root`); naming it both ways refuses with `docs_selection`. The glossary is a watched source.
- Annotated: paragraphs, list items, table body cells, block quotes and the inline markup inside them. Not: headings, links, image text, table heads, code (fenced, indented, inline), authored raw HTML shown as text, component sources. An explicit reference in a heading, link, image text or table head refuses.
- Markup: `<span class="regen-term" data-term="ID">` (inert: unstyled until term help is on) and `<a class="regen-term-ref" data-term="ID" href="…/glossary/index.html#ID">`. A run with nothing recognised keeps the parser's own rendering.
- Refusal codes: `docs_terms` (references, placement, glossary page), `glossary` (the file), `usage`.

### Glossary page

- The page `--glossary-page` names keeps its route and its Markdown as the introduction; the entries follow in `<section class="regen-glossary">`: an `h2` per domain with entries (anchor: the domain id; in declaration order), then *Other terms* (`other-terms`) for entries without one; entries in file order under their first domain, instances under their concept.
- Each entry is `<div id="ID" data-regen-term-entry="ID">`: the term and qualifier; the definition, annotated, references linking `#ID`; the body; the forms; level, further domains and source; related entries.
- Links to `glossary.md#anchor` keep working where the entry id equals the old anchor, the heading slug of an authored entry: move the entry into the glossary file with that id and drop the authored heading. An authored heading whose anchor an entry or domain also names refuses.
- The generated headings join *On this page*; the source path explorer names the glossary file, its digest and size, retained at `assets/source/PATH`.

### Build record

`adapter.json` gains `glossary` (only with a glossary): `format`, `id`, `title`, `language`, `sha256`, `bytes`, counts (`entries`, `concepts`, `instances`, `auto`, `explicit`, `forms`, `domains`, `protected`), `undecided_overlaps`, `selection`, `page {id, source, route}`, `data`, `matching`, `annotations[] {page, terms, references, protected, entries}` and `diagnostics[] {kind: "ambiguous_form", page, text, entries, occurrences}`. Each `pages[]` record gains `terms`. The guide gains `assets/regen-terms.css`, `regen-terms.js` and `regen-terms-data.js`.

## Term help in the browser

| Mode | Marks | Explanation |
| --- | --- | --- |
| **off** (default) | None; references are ordinary links | None |
| **hints** | A quiet dotted underline in the muted tone; the first marked use of each term on a page, or in a region marked in the browser with `annotate`, is one tab stop (`role="button"`), the others are not | Hover, focus or a press; a second press on the explained term (Enter, Space, click or tap) opens its entry |
| **links** | Every selected use links its entry | Hover or focus; by touch the first press explains and the second follows |

- The explanation is one overlay at the term (popover top layer where supported, `position: fixed`; no reserved space, no layout change): the term with its qualifier, for an abbreviation its expansion (*AoU: assumption of use*), for an instance its concept (*One of the assumptions of use*, from the concept's first plural), the definition as text and **Open in glossary**. `aria-describedby` points to it while shown; Escape, blur and a press elsewhere dismiss it. Pinned on a hints mark by a press, it adds *or press the term again*: the keyboard's way to the entry, as the link itself is outside the tab order.
- Selection, under **Reading options**: mode; experience (new: all levels; some background: intermediate and specialist; expert: specialist); topics known (an entry all of whose domains are known is not marked); first use only, counted per page or per region marked in the browser. On the glossary page each entry offers *Mark as selected*, *Always mark*, *Never mark*. Reset reading options resets term help too.
- Stored in `localStorage` (`regen.terms.v1`), else for the page only. `?terms=off|hints|links` selects a mode for one view without storing it: a page can link its help-enabled view, and a headless browser can capture each mode.
- Muted tokens of the host (`--cx-muted-ink`, `--line-strong`, `--surface`, `--focus`); no transition under `prefers-reduced-motion`; marks plain in print; system colours under `forced-colors`.
- `window.RegenTerms`: `annotate(element)` marks browser-rendered text (the diagram inspector calls it for statements and descriptions) and returns the count; `refresh()`, `mode()`, `setMode(mode, {store})`; `core` holds the matcher. The data is `window.RegenTermsData` (`regen.glossary-data/1`, a static script) or a `<script type="application/json" id="regen-terms-data">` block; the page states `data-regen-terms-glossary` (the glossary page, empty on it) and `data-regen-terms-exclude` (auto entries that do not apply). No network, no `eval`, no inline handlers; text is inserted as text.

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

To adopt it in another renderer: decode once; for each page take `page(path)` with the page's path relative to the glossary's directory; pass every run of prose text (never code, links or headings) to `annotate`, which returns escaped HTML or `None` to keep your own; render the glossary page with `render_page`, giving it your Markdown renderer for bodies and your link resolver for sources; ship `COMPONENT_JS`, `COMPONENT_CSS` and `data_script()`; set the two `data-regen-terms-*` attributes on an ancestor of the article; optionally place an empty `<div data-regen-terms-settings hidden>` in your options form.

## Checks

| Check | Command |
| --- | --- |
| Format, matcher, page and data | `cargo test -p regen-render --features terms` |
| Rust and browser matcher agree | `node --test crates/regen-render/tests/terms/component.test.mjs` against `tests/terms/vectors.json`, which `cargo test -p regen-render --features terms --test terms` holds equal to what the Rust matcher computes for `tests/terms/cases.json` (a stale file refuses, and the recomputed one is written below `CARGO_TARGET_TMPDIR` for review) |
| Guide build, references, page, record, `docs-dev` | `cargo test -p regen-cli --bin regen documentation` |
| Browser | `node crates/regen-render/tests/terms.browser.run.mjs STAGE/guide [SCREENSHOTS]` on the built example; drives headless Chromium without a dependency (`CHROMIUM`, `PROFILE_ROOT`) |

*Observed* on 2026-11-29 with Node 22 and Chromium: the 39 vector tests pass (24 texts, 14 reference cases, one static check); on the example guide the browser check reports `ok` for off by default, hints, the overlay with Escape, abbreviation and instance explanations, the settings, links, the diagram inspector, per-entry choices, print, forced colours and reduced motion, and no script error.
