<!-- SPDX-License-Identifier: Apache-2.0 -->
# Exploration contract

> **Agent track.** Exact contracts for coding agents and integrators. To get ReGen running, read [Getting started: installing ReGen](../start.md).

Use `regen.exploration/1` to pair a story with an illustration or let a reader follow an investigation. Start with a [text-only moment](#documentation-fence). Add a scene when readers need to inspect a particular location, phase or overlay.

## Scope and ownership

ReGen presents authored moments, qualitative illustrations, choices and teaching prompts. It needs no external teaching corpus. The importer handles external-source capture, rights, domain interpretation, route composition and evidence ledgers. The embedding application controls the cancellation lifetime.

### Observations and boundaries

A choice navigates the authored material. ReGen does not simulate the depicted system, execute the choice or assess competence. Illustrations and supplied source digests provide no operational evidence. Successful rendering establishes neither content completeness nor domain acceptance. See [Evidence and authority](evidence.md).

## Scene reading

A fresh scene fits the complete composition to the available space, with the authored phases and overlays. A saved position restores its camera. The scene sits beside the story when both fit and above it otherwise. **Enter full screen** expands both together, with the boundary above them.

1. Click or tap an anchor to focus its crop. The inspector shows the observation and uncertainty beside the scene or below it on a phone.
2. Double-click, double-tap, press Shift+Enter or choose **More detail** to read the complete record. The camera stays on the anchor.
3. Choose **Back to summary** for the short explanation. **Close** or Escape dismisses the inspector without moving the article.

The minimap shows the current image, declared next-anchor relations and selected crop. A rectangle marks the visible part of a cropped image. Scene options include the native anchor list and overlay selector. Previous and next controls stay with the current brief. Back, Forward, the moments list and the transcript work in both layouts.

Native disclosures separate the story index from the records: static phase and layer images, original identities, captured hashes, source coordinates, anchor points and crops, complete phase records, observations and uncertainties.

### Events and attributes

Both events bubble. If your shell cancels either event, preserve keyboard return, complete no-script and print reading, and unique IDs.

- `regen:exploration-orient`, detail `{target: string | null}`. By default the component focuses the destination and scrolls it into view. Cancellation leaves native selection, history, camera and the reduced-motion-aware highlight cue intact.
- `regen:exploration-detail`, detail `{anchor: string, target: string}`. By default the component reveals and focuses the complete retained anchor record. Cancellation delegates presentation, not content or source identity.

Read `data-rge-current` for the current destination ID. The read-only `data-rge-inspecting` reflects explicit anchor inspection, excluding the authored opening moment. Both attributes describe reading state only. Reconcile them at mount and after navigation, permalink or history restoration. Style and focus `[data-rge-heading]` rather than assuming a heading tag.

## Native consumer

To inspect a standalone exploration, choose a new output directory under an existing parent. Run the example from the repository root with the pinned Rust toolchain and local dependencies:

```sh
cargo +1.100.1 run --locked --offline -p regen-render --no-default-features \
  --features exploration --example exploration_consumer -- \
  examples/exploration/reading.json /absolute/new-exploration-output
```

Open `index.html` locally. The directory also contains `source.json` (exact supplied input), `schema.json`, the stylesheet, controller, licensed local fonts and `render-identity.json`. This last record binds the observed input and output bytes. It is neither a source-authenticity check nor a build-provider or assurance receipt. An I/O failure can leave an incomplete directory. Keep it as counterevidence and choose another fresh destination.

[`reading.json`](../../examples/exploration/reading.json) contains synthetic ReGen teaching material, with no external Atlas story, illustration, fixture or evidence record. To exercise browser boundaries, run the same command with [`viewport.json`](../../examples/exploration/viewport.json) and a fresh destination. Its synthetic scene, [`viewport.svg`](../../examples/exploration/viewport.svg), has a comma-separated 100 × 100 viewBox, square intrinsic dimensions, a 100 × 25 crop, a point on the top edge and two labeled overlays.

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

Use ASCII letters, digits, hyphens or underscores for IDs. Each ID must be unique within its named population. Keep the order of moments even when the underlying investigation allows a reader to revisit a choice.

### Root

- Required: `format` (`regen.exploration/1`), `id`, `title`, `summary`, `boundary`, `moments` (ordered), `exercises`, `comparisons` (either may be empty).
- Optional: `scene` (passive), `investigation` (bounded, cyclic).
- `boundary`: kept visible, including in focused reading. Put synthetic, illustration, uncertainty and blocked-release statements there when applicable. An embedding edition may place the complete common declaration in its persistent footer. Full screen shows the boundary above the scene even when the article uses the footer. Specific evidence gaps and decision limits belong beside the content they qualify.

### Moments

- Required: `id`, `title`, `brief` (concise caption), `detail` (complete detailed account), `clue` (current interpretive cue).
- Optional `phase`, `anchor`, `layer`, `exercise`: each resolves to a declared record. `exercise` places a role-stop prompt in the reading path.
- Optional `technical`: `{label, href}`, a safe departure link.
- If the source separates picture-book and detailed arrays, join by original index before creating moments. Sorting or filtering them independently can pair a caption with the wrong account.

### Scene

- Required: `label`; `width`, `height` (finite, positive); `svg` (exact original UTF-8 bytes); `source` (`{path, bytes, sha256}`: binds those bytes to a safe relative original path); `phases` (`{id, label}` records); `anchors`.
- Optional `layers`: `[{id, label}]`, authored qualitative overlays.
- The original SVG `viewBox` must be `0 0 width height`.
- `source.sha256`: byte identity, not authenticity, authorship, permission to redistribute or accuracy.
- Source without phase or crop definitions: empty `phases` and `anchors`, never invented geometry.

#### Anchors and states

- Anchor: `id`, `label`, `point` (`[x,y]`), `crop` (`[x,y,width,height]`; inside the canvas, contains its point), `states` (exactly one per phase).
- `point`, `crop`: authored illustrative coordinates, not measurements or validated safety envelopes.
- State: `phase`, `title`, `body`, `observation`, `uncertainty`. Optional `next_anchor` and `next_label` appear together. Optional `technical`, as for moments.

#### Layers

- A moment or investigation node may name one `layer`. Its id must resolve in `layers` and corresponds to the original SVG's `data-risk-layer` group. Omitted: base, no overlay.
- Layers: authored hazard, mitigation and evidence-gap annotations, not computed risk, execution results or validated barriers.
- The transcript includes a separately labeled passive image for every layer.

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
- Native disclosures retain positive and negative indications and all feedback.
- Comparison: `{id, title, fields: [{label, value}]}`. Keep every access profile, proposal and qualification or limit field; never reduce it to a winning choice.

## SVG admission

Strict bounded XML syntax and namespace checks precede the native closed SVG DOM policy. Unsupported SVG fails closed.

- Required: literal SVG namespace, correctly spelled elements and attributes, quoted values, balanced tags, supported XML references.
- Refused: wrong namespaces; HTML recovery syntax; dual `href`/`xlink:href`; scripts, event attributes, foreign content; external references and imports; escaped CSS; animation; processing and declaration constructs; source display priority overrides.
- CSS resource scanning: single lowercase buffer; checks cancellation; admits at most the selected edge limit or 16,384 references.
- Expansion and depth are bounded. No source is fetched at runtime.

The renderer percent-encodes an isolated image instead of inserting source SVG or HTML into the host DOM. A source-owned override selects authored `data-phase` and zero-based `data-book-act` groups and disables animation. The browser edits only a detached, admitted SVG before serializing another isolated image. Its intrinsic dimensions follow the full native canvas.

The shared camera pans and zooms locally to frame declared anchor crops while preserving the original world viewBox. The minimap uses the same image with generated camera and anchor geometry.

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

### Switch between story and investigation

Opening the investigation disclosure in story mode shows the introduction and **Start**. It does not activate a node. Choosing **Start** or an option replaces the story moment with the current investigation node in the same reading pane. Return to the story to resume the retained moment. Browser and local history restore one mode at a time with its phase, layer and anchor.

Press the scene to pan with the middle button or scroll with the wheel. Hold Alt, Ctrl or Meta to zoom with the wheel. When the scene fits, the wheel alone zooms. Tap before dragging or pinching on a touch screen. **Fit** restores the complete image. Unavailable controls stay in place, dimmed. The minimap sits beside them unless you turn off **Show minimap**. The diagram [reading controls](diagrams.md#reading-controls) also apply to the scene.

### Static equivalence

- Without JavaScript: all story moments, investigation destinations and feedback are semantic HTML with working fragment links and native disclosures.
- Complete transcript, no-script and print output retain every authored moment and node without duplicating ids.
- Print styles expose the full transcript. The controller alone opens and restores its disclosures around printing: shell print handlers must exclude disclosures inside `[data-rge-exploration]`, keeping standalone and embedded restoration equivalent.
- Mobile overflow stays local to the scene viewport.

## Safety boundaries

Use same-site fragments, relative paths or credential-free `https` destinations. ReGen rejects active, data and protocol-relative links. It also rejects duplicate JSON keys, unknown fields, nulls, unresolved IDs, unreachable or dead-end cycles, invalid crops, changed scene bytes and unsafe active content. Cancellation or output overflow returns an error rather than a truncated fragment.

### Qualification commands

Test scene admission and the guide’s exploration fences:

```sh
cargo +1.100.1 test --locked --offline -p regen-render --no-default-features \
  --features exploration exploration::
cargo +1.100.1 test --locked --offline -p regen-cli --no-default-features \
  --features documentation exploration_fences
```

Then run the [native consumer](#native-consumer) and guide commands with fresh outputs; inspect the composed page:

- Widths 320, 390 and 1440; both appearances; keyboard and direct fragments; back, forward and loops; all feedback; every scene phase and crop; JavaScript disabled; reduced motion; forced colors; print.
- `viewport.json`: top-edge marker before and after the shallow crop; Base scene → first → second overlay with arrow keys; string and array host history state across empty-fragment Back; disclosure states after both print and print cancellation, in the standalone and documentation shells.
