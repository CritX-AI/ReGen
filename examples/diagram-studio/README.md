<!-- SPDX-License-Identifier: Apache-2.0 -->
# Diagram Studio

Open an example, edit a view or palette and export the result from the local Rust/WASM workbench. Export a **study** to keep both the diagram and palette after you close the tab. Published diagrams remain read-only.

Diagram Studio uses the `regen.diagram-palette-studio` model for validation and color selection. If you are starting from a checkout, [build the optional local application](#build-the-optional-local-application) first.

## Use the workbench

**Browse diagrams** shows fourteen packaged layout examples and a palette-mapping example. The [layout guide](../../docs/diagram-layouts.md) covers 24 native layouts in ReGen 2.2.

Choose **Open** on a card to enter the workbench. Use **Browse diagrams** to return to the gallery. If you have local changes, confirm replacement before opening another diagram. Both light and dark thumbnails and source downloads remain available without JavaScript.

Click or tap an element to focus it and read its description beside the canvas. To enter a child view, double-click, double-tap, press Shift+Enter or choose **Open** followed by the child's title. For an element without a child view, **More detail** opens the full record.

### Follow a part into a child view

Select **Circuit board** in the **Exploded axonometric** example, then choose
**Open Circuit board: substrate, sensor module and shield**. The finer
exploded view separates the substrate, sensor module and protective sheet.
**Back** or an ancestor breadcrumb restores the selected parent part, camera
and display options. The view index can open a sibling directly; it starts a
new reading path. Shared child views return through the part actually followed.

Selection, view, appearance and display options do not change the authored revision or exported palette bytes. Fit, pan, zoom and minimap controls sit outside the isolated, scriptless camera frame. The camera and minimap show the same native SVG. Compact labels and relation emphasis request a new native projection; the browser does not reconstruct shapes or colors. **Complete native preview and source records** opens the original static document.

Navigation and selection use a brief 180 ms outline over native target bounds.
It emphasizes the newly selected part or view without moving diagram geometry
or changing exported bytes. Turn off **Navigation motion** for a static view.
Reduced-motion settings, hidden pages and printing finish the cue immediately;
native selection strokes and breadcrumbs remain. Palette and appearance
adjustments do not trigger navigation motion. This preference stays in page
memory and never enters the diagram or palette export.

### Edit the diagram and palette

**Edit current view and selection** shows the view title, description, size, supported direction and selected node or edge text. The fields use admitted source, not preview labels. Their separate Apply and Restore actions leave unchanged source formatting intact.

Use **Edit full diagram JSON** for topology, nesting, layout-specific data and Delta relationship before/after labels. **Apply source** sends the complete text to Rust; **Restore source** returns to the exact admitted text. Applying untouched source preserves its original CRLF/LF bytes even when the browser displays normalized line endings.

The gallery and workbench start with the Triadic palette. Under **Design**, choose literal RGB, a harmony (analogous, complementary, split complementary, triadic, tetradic or monochrome), or seeded variation. Use **Color by** to select type, state, assignment, cluster, layer, selection, vicinity or relation.

Use **Fine-tune**, **Adjust individual tones**, **Override an element**, or **Custom rules** to refine the palette. Existing pins, harmonies, rules and overrides remain available. Manual element overrides take precedence over rules. **Why these colors?** shows native rule decisions and unused overrides.

### Resolve drafts and export

A rejected edit preserves the draft, admitted model state and last valid preview. Unapplied source, structure, rules and element colors block reading-context changes, exports, imports and example replacement. Palette projections preserve pending diagram text. Applying or restoring the diagram leaves an invalid palette draft in place. Correct the input, use its **Restore** action or choose **Restore valid controls** to discard all pending drafts.

**Export diagram source** saves the exact native-admitted JSON for every view. **Native exports and study recovery** offers the selected view as exact SVG or complete static HTML, a reusable palette configuration and the recoverable diagram/palette study. Imports never insert supplied markup into the host document.

Export before leaving or reloading. The tab does not save changes automatically, write source files, use a native store, grant release permission or execute external tools. A study may contain private diagram data; export only what you intend to retain or share.

## Build the optional local application

Prerequisites: the repository's pinned Rust toolchain and lockfile, its installed `wasm32-unknown-unknown` target, locked dependencies already available for offline builds, and a current Node runtime. The ordinary ReGen CLI does not require WASM.

From the ReGen checkout:

```sh
cargo +1.100.1 build --locked --offline --release -p regen-state \
  --no-default-features --features diagram-palette --example model_native
RUSTFLAGS='-C panic=abort' cargo +1.100.1 build --locked --offline --release \
  -p regen-state --no-default-features \
  --features builtin-model-wasm,diagram-palette --lib --target wasm32-unknown-unknown
```

Retain a toolchain record containing the actual `rustc +1.100.1 -vV` and `cargo +1.100.1 -V` output. Select new output directories outside the checkout:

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

### Check the prepared gallery and model

The `regen.diagram-studio-package/1` manifest includes `samples` with exact source
`path`, `bytes` and `sha256`, plus `id`, `label`, `description`, native layout
`kind`, `view_count` and bound `previews.light` / `previews.dark` SVG files.
The catalog includes the fourteen packaged layout examples and the
palette-mapping example. Assembly checks the catalog against the compiled
source closure and current example bytes,
then emits escaped card markup and image assets. Thumbnails use the initial
Studio palette; opening a card preserves the current authored palette.

Preparation writes `GALLERY.json`, bound by `PREPARATION.json`, with the exact
model identity, initial configuration, source bindings and native preview
contexts/products. It renders and releases each light/dark preview in turn.
Assembly does not execute a supplied native binary. Reprepare the bundle after
changing an example; an old, missing or inconsistent gallery is refused rather
than replaced by an approximate preview.

Preparation binds the exact model, schemas, source closure, toolchain record, native provider, WASM module, resources and initial native result. The browser checks those observations and requires the initial WASM result to equal the native result. Assembly does not compile, fetch dependencies, sign, install or deploy anything. Its status is `assembled_unsigned`.

### Distinguish preview products from study state

The projection retains three byte-bound products: `diagram-palette-config` (`application/json`), `diagram-palette-preview` (`text/html`, complete records), and `diagram-palette-viewport` (`image/svg+xml`, the camera/minimap image). Assembly also retains the initial image as `model/initial-viewport.svg`. `mapping.viewport` declares native pixel width/height, exact hundredth-pixel target boxes, selection boxes and six resolved display options. A selected relationship frames its declared endpoints. Camera state and display choices are retained per view in page memory and cleared when exact imported diagram text changes.

The optional `presentation` member of `regen.diagram-view/1` is a closed partial object with `labels`, `relations`, `minimap`, `inspector`, `framing`, and `expanded`. Omitted or null members inherit native defaults; a null/omitted presentation means all native defaults. The existing byte-bound context resource carries it; it is not inserted into study state or exported configuration.

## Reuse the result

Keep `diagram.json` and the downloaded palette in a work directory. Output paths are portable paths relative to `--root`:

```sh
regen diagram --root /absolute/path/to/work \
  --input diagram.json --config exported.palette.json --output inspection
```

Exported `regen.diagram-config/1` files contain an explicit palette and `view:null`. The same configuration works with other diagrams; unmatched manual targets remain reported. A palette cannot infer missing workflow state or establish that a described system is deployed.

## Component boundaries

- `regen-render::diagram::palette`: validation, facts, deterministic derivation, contrast and complete selection frames.
- `regen-state/diagram-palette`: closed authoring state, Reduce/Validate/Project and exact export/preview products.
- `crates/regen-state/browser/local-studio.mjs`: observed model transport shared with Logo Studio; model/package identities remain explicit.
- `crates/regen-dev/browser/color-controls.mjs`: shared presentation-only color inputs. FourPart Studio keeps its authenticated write and capture boundaries.
- `web/`: local controls, explicit imports/downloads and interruptible navigation cues. No JavaScript color derivation.

The model admits a 256 KiB diagram and a 1 MiB state; the renderer's tighter geometry/output limits still apply. The complete card gallery, source downloads and prepared initial preview remain readable without JavaScript. Authoring and nested interaction require JavaScript and WASM. Reduced motion removes navigation movement, not controls or information.

## Qualification for intended use

Use the native inspection service to open the fourteen packaged layout examples and the palette-mapping example. Change view and element text, edit the full source and topology, and check the native preview. Apply unchanged fields and compare the exact whitespace and escapes.

Submit malformed source. Check that the draft, state, reading context and last valid preview survive rejection, then restore and continue. With source, structure, rule or override drafts pending, try reading and palette changes, imports, replacement and exports. Check which actions block and which preserve drafts.

Capture source, selected-view SVG, selected-view static HTML, palette and study downloads and compare their exact bytes with admitted source/native products. Round-trip the study and reuse palette configuration in the CLI. Exercise mappings, rules, manual overrides, both appearances, keyboard operation, narrow screens, reduced motion and the no-script preview. The existing browser scenario module provides model, camera and workbench scenarios that run against the packaged worker and backend.

Follow the exploded board into its detail and back; compare exact study bytes
and authored revision before/after navigation. Exercise a shared child, direct
view selection, palette input during navigation, parent/child cameras and pending
draft guards. Check the transient cue in normal, reduced-motion and explicit
static modes, and verify that source/palette exports never capture motion.

Focused native regressions cover precedence, complete selection frames, real topology, rewired Delta relations, metadata bounds and contrast against actual diagram surfaces. Qualification targets local diagram/palette authoring, not physical colorimetry, broad browser certification or domain acceptance. Actual BF-cache admission varies; page memory is never a persistence guarantee.
