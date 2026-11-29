# Render a reusable build report

This synthetic example renders a self-contained HTML progress report with an
inline dependency diagram, per-packet evidence, release gates and source bindings.
It uses the existing ReGen document renderer, Tera macros/includes and supplied
JSON. It does not need a site configuration or a separate HTML generator.

Build the CLI from the repository root with the pinned toolchain and optional
`site` capability, then run:

```sh
cargo +1.100.0 build --locked --offline -p regen-cli --no-default-features \
  --features site --bin regen
./target/debug/regen render --input examples/build-report/data.json \
  --template examples/build-report/page.html \
  --source components.html=examples/build-report/components.html \
  --source theme.html=examples/build-report/theme.html \
  --source reader.js=crates/regen-render/src/graph/reader.js \
  --output target/build-report --json
```

Open `target/build-report/index.html`. It works without JavaScript or network
resources. Select a node to read its evidence inside the frame; **Close** or
Escape returns to the node. Without script the link leads to the ledger. Native details controls expose the original edge
ledger. Screen styling follows the browser’s dark/light preference and includes
print rules. The synthetic statuses are illustrative, not qualification results.

## Reuse the source

- `data.json` supplies the direct template context. Replace the fictional scope,
  statuses, evidence, full original edge list and geometry with your own data.
- `components.html` owns the sequence and evidence-ledger macros. Supply it under
  that exact logical name; imports do not discover files automatically.
- `theme.html` is the shared static stylesheet, included in the document.
- `page.html` composes the report. An optional explicitly supplied `fonts.html`
  may contain static CSS with embedded fonts; retain their licenses in the
  optional `font_licenses` data. System fonts work without that resource.

Each graph has a globally unique `id`, a `viewbox` with matching numeric `width` and `height` for the frame, `nodes`, displayed `edges` and
`original_edges`. Nodes carry globally unique IDs, status/evidence text,
dependencies, supplied path/label coordinates and original `members`. Edges
carry prerequisite/dependent IDs plus supplied line and arrow paths. The small
fixture shows the full field structure. ReGen renders these values; graph
layout and the truth of status claims remain the data author’s responsibility.
Keep all original edges in the ledger when folding nodes for presentation.

Interpolation stays escaped. Quoted SVG `x`/`y` values are admitted only for
`text`/`tspan`; the example does not use trusted `safe`, dynamic CSS or scripts.
Static template resources are authored source, not arbitrary untrusted HTML.

Regenerate after edits; do not modify the generated HTML. Installation replaces
the **entire output directory**, so keep unrelated files outside it. Missing
required template resources refuse generation rather than producing a partial
page. `regen-render.json` retains the native template observations; `--json`
returns the evaluation and staged-installation record. Rendering validates the
selected source/resource and insertion contracts, not release qualification,
evidence authenticity or permission to publish.
