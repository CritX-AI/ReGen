# Diagram studio interaction design

## Mode and scope

Browse examples, edit a diagram and its palette, and export the result. Edits stay in the browser until export.

## First viewport

Lead browsing with a card gallery of actual native light/dark diagram images,
not icons or placeholder artwork. Every supported family is visible, with its
source description and view count. Open moves to the canvas and collapses the
gallery; Browse diagrams remains the return path. A changed study requires
explicit replacement confirmation.

Inside the workbench, the native canvas dominates a narrow editor column.
Current-view/selected-element fields and full-source editing remain disclosures.
On narrow screens, nesting controls remain immediately before the canvas;
metadata and other reading controls follow it. The local-only retention
boundary stays beside Export. The host viewport ground matches Mineral without
modifying native image bytes.

Use Space Grotesk for hierarchy, Exo 2 for reading and platform monospace only for technical values. Load the captured local font masters and original notices. Inherit Mineral dark/light reading surfaces, flat borders and restrained corner treatment. Semantic diagram colors may extend the palette because the user explicitly requested categorical mappings; editorial emphasis remains distinct from source state/type/relationship meaning.

## Interaction

Controls marshal whole-book source or explicit palette values to Rust/WASM. The browser does not validate topology, lay out diagrams, derive hues or evaluate rules. View/element fields initialize from exact admitted source. Unchanged fields do not serialize or rewrite that source. The full JSON editor owns topology, nesting and layout-specific authoring; Apply admits the complete text, Restore returns to admitted text. Rejected edits preserve drafts and the last valid preview. Dirty source, structure, rules or element colors block reading-context changes, replacement and all exports/imports; palette projections must not overwrite pending diagram drafts.

The camera remains an opaque, scriptless frame with an empty sandbox. Fit, pan, zoom, minimap and contextual controls live in the host. The frame and minimap consume the same native SVG product and native world/target geometry; no native or imported markup enters the host DOM. Labels and relation emphasis are non-authoring native projection inputs, not host recoloring or shape reconstruction. Each view retains its own camera/display choices; changed book text clears those reader cameras. Exact JSON source covers every view; static HTML/SVG represent only the selected view. A study contains both source and palette and says so beside the action.

Nested navigation follows native-admitted `node.child` identities. Breadcrumbs
record the actual path rather than inventing a unique parent for shared views.
Returning restores the parent selection, camera and options; a direct view-index
change starts a new path. Draft guards apply to descent and return too.

## Motion and orientation

Use one brief, interruptible outline cue over native selection bounds or the newly opened view. It acknowledges navigation rather than fading every palette projection. Do not animate source geometry, semantic labels or `viewBox`. Reduced motion, explicit static mode, hidden-document and print modes complete immediately while retaining native selection strokes and breadcrumbs. No autoplay or continuous decorative motion.

## Qualification

Exercise the assembled native and WebAssembly models with each diagram family. Check that rejected edits keep the last valid preview, unchanged source retains its exact bytes, and an exported study restores both the diagram and its palette. Check keyboard operation, both appearances, narrow screens and reduced motion.
