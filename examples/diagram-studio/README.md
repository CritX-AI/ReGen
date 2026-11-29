<!-- SPDX-License-Identifier: Apache-2.0 -->
# Diagram Studio

Explore all fourteen typed native diagram examples, author their source and reusable palettes, and export exact native products. Diagram Studio is a local Rust/WASM application built on the existing `regen.diagram-palette-studio` model. It adds no browser renderer, source validator or color engine; published diagrams remain read-only.

## Use the workbench

1. **Browse diagrams** presents native preview cards for all fourteen families and a fifteenth palette-mapping example. **Open** a card to enter the workbench; **Browse diagrams** brings the gallery back. Opening another book over local changes requires the visible replacement confirmation. Source downloads and both-appearance thumbnails remain available without JavaScript.
2. Click or tap an element to focus it and read its authored description beside the canvas. Double-click, double-tap, Shift+Enter or **More detail** enters its child view or opens the full record. **Edit current view and selection** exposes view title, description, size and supported direction, plus the selected node/edge text. These values come from admitted source, not preview labels. Delta relationship before/after labels belong in the full JSON editor.
3. Use **Edit full diagram JSON** for topology, nesting and layout-specific data. **Apply source** sends the complete text to Rust; **Restore source** returns to exact admitted text. Fields have separate Apply/Restore actions. A no-op field edit never reformats the source.
4. Choose palette **Design** and **Color by**. Open **Fine-tune**, **Adjust individual tones**, **Override an element**, or **Custom rules** when needed. Existing palette pins, harmonies, rules and overrides remain available.
5. **Export diagram source** retains exact native-admitted JSON for the whole book. **Native exports and study recovery** contains exact selected-view SVG, complete static selected-view HTML, reusable palette configuration and the recoverable diagram/palette study.

The gallery and workbench start with the Triadic palette. Choose literal RGB, a harmony (analogous, complementary, split complementary, triadic, tetradic or monochrome), or seeded variation. Color by type, state, assignment, cluster, layer, selection, vicinity or relation. Manual element overrides take precedence over rules.

Selection, view, appearance and display options are reading context. They do not change authored revision or exported palette bytes. Fit, pan, zoom and minimap controls live outside the isolated, no-script camera frame. The camera and minimap show the same native SVG; the browser does not reconstruct its shapes or colors. Compact labels and relation emphasis request a new native projection. Open **Complete native preview and source records** for the original static document and **Why these colors?** for native rule decisions and unused overrides.

Select **Circuit board** in the **Exploded axonometric** example, then choose
**Explore Circuit board: substrate, sensor module and shield**. The finer
exploded view separates the substrate, sensor module and protective sheet.
**Back** or an ancestor breadcrumb restores the selected parent part, camera
and display options. The view index can open a sibling directly; it starts a
new reading path. Shared child views return through the part actually followed.

Navigation and selection use a brief 180 ms outline over native target bounds.
It emphasizes the newly selected part or view without moving diagram geometry
or changing exported bytes. Turn off **Navigation motion** for a static view.
Reduced-motion settings, hidden pages and printing finish the cue immediately;
native selection strokes and breadcrumbs remain. Palette and appearance
adjustments do not trigger navigation motion. This preference stays in page
memory and never enters the diagram or palette export.

Changes remain in this tab. Export a **study** to retain both the diagram and palette before leaving or reloading. There is no automatic storage, source-file write, native store, release permission or external execution. A study may contain private diagram data; export only what you intend to retain or share.

Invalid edits leave the last valid preview intact. Correct the draft or choose the corresponding **Restore** action (or **Restore valid controls** for all pending controls). Unapplied source, structure, rules and element colors block reading-context changes, exports, imports and example replacement, so downloads cannot silently omit drafts. Palette projections retain pending source/structure text. Native source refusals retain the draft and the admitted model state; imports never insert supplied markup into the host document.

Diagram-only Apply/Restore does not discard an invalid palette draft. Correct
that palette input, or use **Restore valid controls** to discard all pending
drafts explicitly. Applying untouched source preserves its original CRLF/LF
bytes even though the browser textarea displays normalized line endings.

## Build the optional local application

Prerequisites: the repository's pinned Rust toolchain and lockfile, its installed `wasm32-unknown-unknown` target, locked dependencies already available for offline builds, and a current Node runtime. The ordinary ReGen CLI does not require WASM.

From the ReGen checkout:

```sh
cargo +1.100.0 build --locked --offline --release -p regen-state \
  --no-default-features --features diagram-palette --example model_native
RUSTFLAGS='-C panic=abort' cargo +1.100.0 build --locked --offline --release \
  -p regen-state --no-default-features \
  --features builtin-model-wasm,diagram-palette --lib --target wasm32-unknown-unknown
```

Retain a toolchain record containing the actual `rustc +1.100.0 -vV` and `cargo +1.100.0 -V` output. Select new output directories outside the checkout:

```sh
target/release/examples/model_native prepare-diagram-palette \
  /absolute/path/to/ReGen /absolute/path/to/toolchain.txt \
  target/wasm32-unknown-unknown/release/regen_state.wasm \
  /absolute/path/to/new-model-bundle
node examples/diagram-studio/build.mjs \
  --model-bundle /absolute/path/to/new-model-bundle \
  --output /absolute/path/to/new-palette-studio
regen inspect --root /absolute/path/to/new-palette-studio \
  --inventory inventory.json --layout byte-inventory \
  --entry index.html --session palette-studio
```

Open the loopback URL printed by `regen inspect`; press Enter in that process to stop it. The service admits the complete selected byte inventory, not an arbitrary directory. OMP documentation-service profiles can manage the same native inspection lifecycle.

The optional `--documentation-href ../diagrams/` adds an explicit **Back to diagram guide** link when the assembled application is mounted at `guide/studio/`. Standalone assembly has no guide link. Only portable relative directory paths, optionally prefixed by `../`, are accepted; schemes, encoded components, query strings and fragments are refused.

The `regen.diagram-studio-package/1` manifest includes `samples` with exact source
`path`, `bytes` and `sha256`, plus `id`, `label`, `description`, native layout
`kind`, `view_count` and bound `previews.light` / `previews.dark` SVG files.
One finite native source selection owns all fifteen examples. Assembly checks
the catalog against the compiled source closure and current example bytes,
then emits escaped card markup and image assets. Thumbnails use the initial
Studio palette; opening a card preserves the current authored palette.

Preparation writes `GALLERY.json`, bound by `PREPARATION.json`, with the exact
model identity, initial configuration, source bindings and native preview
contexts/products. It renders and releases each light/dark preview in turn.
Assembly does not execute a supplied native binary. Reprepare the bundle after
changing an example; an old, missing or inconsistent gallery is refused rather
than replaced by an approximate preview.


Preparation binds the exact model, schemas, source closure, toolchain record, native provider, WASM module, resources and initial native result. The browser checks those observations and requires the initial WASM result to equal the native result. Assembly does not compile, fetch dependencies, sign, install or deploy anything. Its status is `assembled_unsigned`.

The projection retains three byte-bound products: `diagram-palette-config` (`application/json`), `diagram-palette-preview` (`text/html`, complete records), and `diagram-palette-viewport` (`image/svg+xml`, the camera/minimap image). Assembly also retains the initial image as `model/initial-viewport.svg`. `mapping.viewport` declares native pixel width/height, exact hundredth-pixel target boxes, selection boxes and six resolved display options. A selected relationship frames its declared endpoints. Camera state and display choices are retained per view in page memory and cleared when exact imported book text changes.

The optional `presentation` member of `regen.diagram-view/1` is a closed partial object with `labels`, `relations`, `minimap`, `inspector`, `framing`, and `expanded`. Omitted or null members inherit native defaults; a null/omitted presentation means all native defaults. The existing byte-bound context resource carries it; it is not inserted into study state or exported configuration.

## Reuse the result

Keep `diagram.json` and the downloaded palette in a work directory. Output paths are portable paths relative to `--root`:

```sh
regen diagram --root /absolute/path/to/work \
  --input diagram.json --config exported.palette.json --output inspection
```

Exported `regen.diagram-config/1` files contain an explicit palette and `view:null`. The same configuration works with other books; unmatched manual targets remain reported. A palette cannot infer missing workflow state or establish that a described system is deployed.

## Component boundaries

- `regen-render::diagram::palette`: validation, facts, deterministic derivation, contrast and complete selection frames.
- `regen-state/diagram-palette`: closed authoring state, Reduce/Validate/Project and exact export/preview products.
- `crates/regen-state/browser/local-studio.mjs`: observed model transport shared with Logo Studio; model/package identities remain explicit.
- `crates/regen-dev/browser/color-controls.mjs`: shared presentation-only color inputs. FourPart Studio keeps its authenticated write and capture boundaries.
- `web/`: local controls, explicit imports/downloads and interruptible navigation cues. No JavaScript color derivation.

The model admits a 256 KiB diagram and a 1 MiB state; the renderer's tighter geometry/output limits still apply. The complete card gallery, source downloads and prepared initial preview remain readable without JavaScript. Authoring and nested interaction require JavaScript and WASM. Reduced motion removes navigation movement, not controls or information.

## Qualification for intended use

Exercise a prepared application through the actual native inspection service: explicitly load every example family (all fourteen typed examples plus palette mappings), change view and element text, author full source/topology, and verify native preview changes. Refuse malformed source without losing draft, state, reading context or last valid preview; restore and continue. Check unchanged field Apply retains exact whitespace and escapes. While source/structure/rule/override drafts are pending, attempt reading changes, palette changes, imports, replacement and exports to establish retention/blocking.

Capture source, selected-view SVG, selected-view static HTML, palette and study downloads and compare their exact bytes with admitted source/native products. Round-trip the study and reuse palette configuration in the CLI. Exercise mappings, rules, manual overrides, both appearances, keyboard operation, narrow screens, reduced motion and the no-script preview. The existing browser scenario module provides model, camera and workbench scenarios that run against the packaged worker and backend.

Follow the exploded board into its detail and back; compare exact study bytes
and authored revision before/after navigation. Exercise a shared child, direct
view selection, palette input during navigation, parent/child cameras and pending
draft guards. Check the transient cue in normal, reduced-motion and explicit
static modes, and verify that source/palette exports never capture motion.

Focused native regressions cover precedence, complete selection frames, real topology, rewired Delta relations, metadata bounds and contrast against actual diagram surfaces. Qualification targets local diagram/palette authoring, not physical colorimetry, broad browser certification or domain acceptance. Actual BF-cache admission varies; page memory is never a persistence guarantee.
