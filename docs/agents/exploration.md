<!-- SPDX-License-Identifier: Apache-2.0 -->
# Exploration contract

> **Agent track.** Exact contracts for coding agents and integrators. To get ReGen running, read [Install ReGen and convert a file](../start.md).

**Use this page to:** author, embed or admit a `regen.exploration/1` story, scene or investigation; look up fields, bounds, events and refusals.

## Scope and ownership

- `regen.exploration/1`: authored stories, qualitative illustrations, investigations, teaching prompts. The reader follows the ordered story, inspects an anchor, revisits a choice or reads the complete transcript.
- ReGen owns the component; it does not simulate the depicted system, execute choices or assess competence.
- Importers own external-source capture, rights, domain interpretation, route composition, evidence ledgers. Applications own cancellation lifetime.
- Not renderer prerequisites: an external teaching corpus.

## Observations and boundaries

Record-specific boundaries sit beside their field or product. General rules: [Evidence and authority](evidence.md).

- Illustrations, supplied source digests: not operational evidence.
- Rendering success: not content completeness or domain acceptance.

## Scene reading

- Fresh scene: complete original composition fitted to available space; authored phases and overlays still apply. Saved reading positions retain their camera.
- Click or tap an anchor: focuses its supplied crop; shows observation and uncertainty without leaving the canvas.
- Double-click, double-tap, Shift+Enter or **More detail**: full record; the current anchor keeps its selected camera.
- **Back to summary**: closes the full record and restores the anchor's short explanation.
- Native disclosures, separate from the story: static phase and layer images, all original identities, captured hashes, source coordinates, anchor points and crops, complete phase records, full observation and uncertainty records.
- Point markers open observation and uncertainty beside the scene (below it on a phone). **Close** or Escape dismisses the inspector without moving the article.
- Minimap: current image, declared next-anchor relations and selected crop. A rectangle marks the visible part of a cropped image.
- Scene options: native anchor list, overlay selector. Story index: a further disclosure. Previous and next controls stay with the current brief.
- The scene sits beside the story when the component has room for both, and above it otherwise.
- **Enter full screen** on the scene frame expands the scene and story together, with the boundary above them. The current moment sits beside the scene on wide screens and below it on narrow screens. Back, Forward, the moments list and the transcript work in both layouts.

## Events and attributes

Both events bubble and are cancelable.

- `regen:exploration-orient`, detail `{target: string | null}`. Default: focus the destination and scroll it into view. Canceling does not cancel native selection, history, camera or the reduced-motion-aware highlight cue.
- `regen:exploration-detail`, detail `{anchor: string, target: string}`. Default: reveal and focus the complete retained anchor record. Canceling delegates presentation, not content or source identity.
- A canceling shell must retain keyboard return, complete no-script and print reading, and unique ids.
- `data-rge-inspecting`: read-only; reflects explicit anchor inspection. The authored opening moment is not one.
- `data-rge-current`: current destination id.
- Both attributes: reading projections without authority; a shell can reconcile them at mount and after navigation, permalink and history restoration.
- `[data-rge-heading]`: emitted heading elements; style and focus these, not an assumed heading tag.

## Native consumer

From the repository root, with the pinned Rust toolchain and local dependencies:

```sh
cargo +1.100.0 run --locked --offline -p regen-render --no-default-features \
  --features exploration --example exploration_consumer -- \
  examples/exploration/reading.json /absolute/new-exploration-output
```

- Output directory must not exist; its parent must.
- I/O failure: may leave an incomplete new directory. Retain it as counterevidence, not a product; choose a different fresh destination.
- Products: `index.html` (open locally), `source.json` (exact supplied input), `schema.json`, stylesheet, controller, local licensed fonts, `render-identity.json`.
- `render-identity.json`: rendering observation binding input and output bytes. Not a build-provider receipt, source-authenticity check or assurance receipt.
- [`reading.json`](../../examples/exploration/reading.json): original, synthetic ReGen teaching content; no external Atlas story, illustration, fixture or evidence record.
- [`viewport.json`](../../examples/exploration/viewport.json): scene-bearing browser boundary exercise; same command, another fresh output directory.
- [`viewport.svg`](../../examples/exploration/viewport.svg): its original scene, synthetic: comma-separated 100 × 100 viewBox, square intrinsic dimensions, 100 × 25 crop, a point on the top edge, two labelled overlays.

## Documentation fence

The native documentation producer recognizes `regen-exploration` fences. Minimal fence, no image or external dependency:

```regen-exploration
{
  "format": "regen.exploration/1",
  "id": "reading-example",
  "title": "Read an observation",
  "summary": "An authored teaching moment, not a simulation.",
  "boundary": "Synthetic illustration. Acceptance and operational release are not established.",
  "moments": [
    {
      "id": "observe",
      "title": "Keep the observation bounded",
      "brief": "A record reports a changed condition.",
      "detail": "The record does not establish why it changed.",
      "clue": "Observation and explanation are different."
    }
  ],
  "exercises": [],
  "comparisons": []
}
```

Generate the source-owned guide with a fresh external output:

```sh
python3 scripts/documentation.py --profile guide --output /absolute/new-guide-output
```

- The `documentation` feature includes exploration.
- Every fence receives a unique page-local scope.
- Original fence bytes are admitted before normalization: JSON projection cannot erase duplicate keys.
- Fences per page, failure on a malformed or over-budget component, shell resources, `technical` link policy: [Component fences](documentation.md#component-fences).

## Rust embedding

Select `regen-render`'s optional `exploration` feature:

```rust
use regen_core::{NeverCancel, contracts::Limits};
use regen_render::exploration;

let html = exploration::render_fragment(
    include_bytes!("../examples/exploration/reading.json"),
    "unique-page-local-scope",
    &Limits::bounded(),
    &NeverCancel,
)?;
```

- `exploration::render_fragment`: convenience form, heading level 3.
- `exploration::render_fragment_with_context(bytes, scope, &context, heading_level, limits, cancel)`: takes the closed `viewport::Context` of diagram [Display options](diagrams.md#display-options).
- `heading_level`: the component title's semantic depth, 1 through 4; child headings remain within H6. Choose 2 when the embedding document's H1 introduces this story.
- `decode`: the same bounded admission without rendering.
- `DATA_SCHEMA`: the exact closed schema, [`exploration.schema.json`](../../crates/regen-render/contracts/exploration.schema.json).
- `viewport::COMPONENT_CSS/JS`, `exploration::COMPONENT_CSS/JS`: the owning shell registers each once, viewport controller first, supplies the brand fonts and gives each fragment a unique scope.
- Context: as for diagrams, with `views["scene"]` as the view override and resolved scene options on the canvas; reader controls combine on top. Unknown view names fail admission.
- No ambient filesystem, network, environment or credential access inside these APIs.
- Authored strings are plain text, not HTML. Omit optional properties; never set them to `null`.
- Standalone Rust consumers own their final safe relative link destinations.

## Reading model

Ids: ASCII letters, digits, hyphens or underscores; unique within each named population.

### Root

- Required: `format` (`regen.exploration/1`), `id`, `title`, `summary`, `boundary`, `moments` (ordered), `exercises`, `comparisons` (either may be empty).
- Optional: `scene` (passive), `investigation` (bounded, cyclic).
- `boundary`: kept visible, including in focused reading. Put synthetic, illustration, uncertainty and blocked-release statements there when applicable. An embedding edition may place the complete common declaration in its persistent footer. Full screen shows the boundary above the scene even when the article uses the footer. Specific evidence gaps and decision limits belong beside the content they qualify.

### Moments

- Required: `id`, `title`, `brief` (concise caption), `detail` (complete detailed account), `clue` (current interpretive cue).
- Optional `phase`, `anchor`, `layer`, `exercise`: each resolves to a declared record. `exercise` places a role-stop prompt in the reading path.
- Optional `technical`: `{label, href}`, a safe departure link.
- Keep authored order. Importing separate picture-book and detailed arrays: join by original index before creating moments; never sort or filter them independently.

### Scene

- Required: `label`; `width`, `height` (finite, positive); `svg` (exact original UTF-8 bytes); `source` (`{path, bytes, sha256}`: binds those bytes to a safe relative original path); `phases` (`{id, label}` records); `anchors`.
- Optional `layers`: `[{id, label}]`, authored qualitative overlays.
- The original SVG `viewBox` must be `0 0 width height`.
- `source.sha256`: byte identity, not authenticity, authorship, permission to redistribute or accuracy.
- Source without phase or crop definitions: empty `phases` and `anchors`, never invented geometry.

### Anchors and states

- Anchor: `id`, `label`, `point` (`[x,y]`), `crop` (`[x,y,width,height]`; inside the canvas, contains its point), `states` (exactly one per phase).
- `point`, `crop`: authored illustrative coordinates, not measurements or validated safety envelopes.
- State: `phase`, `title`, `body`, `observation`, `uncertainty`. Optional `next_anchor` and `next_label` appear together. Optional `technical`, as for moments.

### Layers

- A moment or investigation node may name one `layer`. Its id must resolve in `layers` and corresponds to the original SVG's `data-risk-layer` group. Omitted: base, no overlay.
- Layers: authored hazard, mitigation and evidence-gap annotations, not computed risk, execution results or validated barriers.
- The transcript includes every layer's separately labelled passive image.

### Investigation

- Required: `title`, `intro`, `start` (declared start node), `nodes`.
- Node, required: `id`, `title`, `narrative`, `consequence`, `gap`, `mitigation`, `kind`, `risk`, `options`. Optional `phase`, `anchor`, `layer`, `technical`, as for moments.
- `kind`: `decision`, `consequence`, `gap`, `checkpoint` or `debrief`.
- `risk`: exactly `hazard`, `exposure`, `barrier`, `evidence`.
- `options`: each `{id, label, next, kind}`, with a stable within-node id and a plain classification id. Only a debrief may have none.
- Cycles are allowed, including recovery and restart choices: not the diagram child-view DAG contract. Every node must be reachable from the declared start and have a path to a debrief.
- All nodes, options, gaps and risk fields remain in the semantic transcript.

### Exercises and comparisons

- Exercise: `{id, title, prompt, choices}`. Choice: `{id, label, feedback, indication, selected}`.
- `indication`: `appropriate` or `adequate`.
- `selected`: the source-authored teaching indication, not browser selection. No score or authenticated role is created.
- Positive and negative indications and every feedback stay in ordinary native disclosures.
- Comparison: `{id, title, fields: [{label, value}]}`. Keep every access profile, proposal and qualification or limit field; never reduce it to a winning choice.

## SVG admission

Strict bounded XML syntax and namespace checks precede the native closed SVG DOM policy. Unsupported SVG fails closed.

- Required: literal SVG namespace, correctly spelled elements and attributes, quoted values, balanced tags, supported XML references.
- Refused: wrong namespaces; HTML recovery syntax; dual `href`/`xlink:href`; scripts, event attributes, foreign content; external references and imports; escaped CSS; animation; processing and declaration constructs; source display priority overrides.
- CSS resource scanning: single lowercase buffer; checks cancellation; admits at most the selected edge limit or 16,384 references.
- Host DOM: source SVG or HTML is never inserted; the renderer percent-encodes an isolated image.
- Phase selection: a source-owned override selects authored `data-phase` and zero-based `data-book-act` groups and disables animation.
- Camera: the shared camera frames declared anchor crops through physical local pan and zoom and preserves the original world viewBox.
- The browser edits only a detached admitted SVG before serializing another isolated image; derived intrinsic dimensions follow the full native canvas. The minimap uses that same image plus safe generated camera and anchor geometry.
- Expansion and depth are bounded. No source is fetched at runtime.

## Admission limits

- Input: at most 1 MiB and at most `control_bytes`/`memory_bytes / 32`
- SVG bytes: 512 KiB
- Text string: 16,384 Unicode characters; source bytes and output have additional tighter selected limits
- Technical link `href`: at most 2,048 bytes under every capacity
- Id: 1–64 characters
- Scene `width`, `height`: 10,000
- Moments, exercises, anchors, comparisons, investigation nodes: 64 each
- Phases, states, layers: 16 each
- Answers per exercise, choices per investigation node: 4
- Fields per comparison: 32
- History positions: 256
- Investigation transitions per reading session: 1,024
- Output: bounded writer capped by `output_bytes` and `memory_bytes / 4`
- Selected native unit, node, edge, depth and expansion budgets also apply

## Navigation and history

- Controller state is presentation only: previous and next moments, direct navigation, investigation choices, local Back/Forward, selected phase, anchor and layer, whole-scene reset, complete-transcript mode, per-phase and per-anchor cameras.
- A scoped browser-history record preserves the host's unrelated state; opaque non-object host state stays unchanged.
- Fragment URLs, browser Back/Forward, direct links and technical departure and return restore reading position, camera and bounded local trail.
- The fragment carries explicit positions. Returning to the initial empty fragment restores the initial reading snapshot without replacing host state.
- At the history limit, Back and the complete transcript remain available; open a new tab for a fresh reading history.
- Focus follows explicit destination navigation only. Changing the overlay keeps keyboard focus on its native selector while cueing the updated illustration.
- Story, local Back/Forward, transcript, layer and whole-scene actions share one cancellable 180 ms cue. `?motion=static`, reduced motion or a hidden document suppresses or cancels it. Nothing depends on it for meaning.
- Absent: autoplay, localStorage or cookie tracking, network requests, hidden execution.

Modes:

- Focused story and investigation are exclusive.
- Story mode, investigation disclosure opened: offers the introduction and a Start action, not an implicitly active node.
- Explicit Start or choice: the current investigation node replaces the story moment in the same reading pane beside the scene. Return to story resumes the retained current moment.
- Browser and local history restore the selected mode with its phase, layer and anchor context.

Viewport:

- Press the scene to zoom with the wheel or pan with the middle button. Tap before dragging or pinching on a touch screen. The diagram [reading controls](diagrams.md#reading-controls) also apply to the scene.
- **Fit** restores the complete image after zooming. Unavailable controls stay in place, dimmed. The minimap sits beside them unless you turn off **Show minimap**.

## Static equivalence

- Without JavaScript: all story moments, investigation destinations and feedback are semantic HTML with working fragment links and native disclosures.
- Complete transcript, no-script and print output retain every authored moment and node without duplicating ids.
- Print styles expose the full transcript. The controller alone opens and restores its disclosures around printing: shell print handlers must exclude disclosures inside `[data-rge-exploration]`, keeping standalone and embedded restoration equivalent.
- Mobile overflow stays local to the scene viewport.

## Safety boundaries

- Links: only same-site fragment or relative paths and credential-free `https` destinations. Active, data and protocol-relative links fail.
- Admission rejects duplicate JSON keys, unknown fields, nulls, unresolved ids, unreachable or dead-end cycles, invalid crops, changed scene bytes and unsafe active content.
- Cancellation or output overflow returns an error, not a truncated fragment.

## Qualification commands

**Check it.** Test scene admission and the guide’s exploration fences:

```sh
cargo +1.100.0 test --locked --offline -p regen-render --no-default-features \
  --features exploration exploration::
cargo +1.100.0 test --locked --offline -p regen-cli --no-default-features \
  --features documentation exploration_fences
```

Then run the [native consumer](#native-consumer) and guide commands with fresh outputs; inspect the composed page:

- Widths 320, 390 and 1440; both appearances; keyboard and direct fragments; back, forward and loops; all feedback; every scene phase and crop; JavaScript disabled; reduced motion; forced colors; print.
- `viewport.json`: top-edge marker before and after the shallow crop; Base scene → first → second overlay with arrow keys; string and array host history state across empty-fragment Back; disclosure states after both print and print cancellation, in the standalone and documentation shells.
