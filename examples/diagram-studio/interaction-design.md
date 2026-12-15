# Diagram studio interaction design

## Mode and scope

Use Diagram Studio to browse examples, edit a diagram and its palette, and export the result. Edits stay in the browser until export. Keep the retention notice beside Export and identify what each download contains: JSON covers every view, static HTML and SVG cover the selected view, and a study includes both source and palette.

The controls send whole-diagram source or explicit palette values to Rust/WASM. The model validates topology, lays out diagrams, derives hues and evaluates rules. The browser presents the results.

## First viewport

Show every supported diagram family in a card gallery. Use the native light and dark images, source description and view count for each example. **Open** moves to the canvas and collapses the gallery; **Browse diagrams** returns to the gallery. Require explicit confirmation before replacing a changed study.

Inside the workbench, the native canvas dominates a narrow editor column.
Current-view/selected-element fields and full-source editing remain disclosures.
On narrow screens, nesting controls remain immediately before the canvas;
metadata and other reading controls follow it. Match the host viewport background
to Mineral without modifying native image bytes.

Use Space Grotesk for hierarchy, Exo 2 for reading and platform monospace only for technical values. Load the captured local font masters and original notices. Inherit Mineral dark/light reading surfaces, flat borders and restrained corners. Categorical mappings may extend the diagram palette. Keep editorial emphasis distinct from colors that encode source states, types and relationships.

## Interaction

Initialize view and element fields from the exact admitted source. Leave that source untouched when fields have not changed. Use the full JSON editor for topology, nesting and layout-specific authoring. **Apply** submits the complete text for admission; **Restore** returns to the admitted text.

If an edit fails, preserve the draft and last valid preview. Pending source, structure, rules or element colors block reading-context changes, replacement, exports and imports. Palette projections must not overwrite pending diagram drafts.

Keep fit, pan, zoom, minimap and contextual controls in the host. The camera is an opaque, scriptless frame with an empty sandbox. It shares the native SVG and world and target geometry with the minimap. Keep native and imported markup out of the host DOM. Changes to labels or relation emphasis request a new native projection without editing the diagram. Each view retains its own camera and display choices until the diagram text changes.

Nested navigation follows native-admitted `node.child` identities. Breadcrumbs
record the actual path rather than inventing a unique parent for shared views.
Returning restores the parent selection, camera and options; a direct view-index
change starts a new path. Draft guards apply to descent and return too.

## Motion and orientation

Mark navigation with one brief, interruptible outline around the native selection bounds or newly opened view. Palette changes do not trigger the cue. Do not animate source geometry, semantic labels or `viewBox`, or use autoplay or continuous decorative motion.

Finish the cue immediately in reduced-motion or static mode, when the document is hidden and when printing. Keep the native selection strokes and breadcrumbs visible.

## Qualification

Exercise the assembled native and WebAssembly models with each diagram family. Check that rejected edits keep the last valid preview, unchanged source retains its exact bytes, and an exported study restores both the diagram and its palette. Check keyboard operation, both appearances, narrow screens and reduced motion.
