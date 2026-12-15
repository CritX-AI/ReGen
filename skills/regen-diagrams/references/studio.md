# Edit a diagram and its palette in Diagram Studio

Open **Diagram Studio** in a guide assembled with the optional model bundle, or use the standalone example below. An ordinary CLI render or published figure is read-only. Editing requires JavaScript and WebAssembly; the gallery, native preview and source downloads remain readable without them.

## Assemble a local copy

Use a trusted ReGen 2.1 checkout, its pinned Rust toolchain, the `wasm32-unknown-unknown` target, cached locked dependencies and Node. From the checkout, follow `examples/diagram-studio/README.md` for the two offline builds: the `regen-state` native `model_native` example with `diagram-palette` and the WASM library with `builtin-model-wasm,diagram-palette`, both without default features. Keep the actual compiler and Cargo version output in `toolchain.txt`. Select an existing scratch parent outside the checkout as `$WORK` and new child directories.

1. Prepare the model from the selected native and WASM builds:

```sh
target/release/examples/model_native prepare-diagram-palette \
  "$PWD" "$WORK/toolchain.txt" target/wasm32-unknown-unknown/release/regen_state.wasm \
  "$WORK/model"
```

2. Run `node examples/diagram-studio/build.mjs --model-bundle "$WORK/model" --output "$WORK/studio"`. Expect `assembled_unsigned`. A stale sample or inconsistent model needs a fresh preparation, not a replacement thumbnail. For the checkout's guide assembly, pass `--diagram-model-bundle` with the prepared model directory to `scripts/documentation.py` instead.
3. Run `regen inspect --root "$WORK/studio" --inventory inventory.json --layout byte-inventory --entry index.html --session studio`. Open the printed loopback URL. If inventory validation fails, restore the bound package; do not serve arbitrary files. Press Enter to stop the service when finished.

## Edit and save

1. Choose **Browse diagrams**, then **Open** on a card, or import native JSON. Convert Mermaid or PlantUML to native JSON first. The model admits up to 256 KiB of diagram data and 1 MiB of state. For a larger model use the CLI within its own limits.
2. Select a node or edge. Use **Edit current view and selection** for text, size and supported direction. Use **Edit full diagram JSON** for relationships, child views and typed data. **Apply source** validates the complete draft. Rejection preserves it and the last valid preview. **Restore source** returns to the admitted bytes.
3. Under **Design**, pick literal RGB, a harmony or seeded variation. **Color by** selects type, state, assignment, cluster, layer, selection, vicinity or relation. The first matching custom rule overrides automatic mapping; a manual override wins over both. Inspect **Why these colors?** for unused overrides. Check light and dark surfaces. Navigation, zoom and selection do not edit the source.
4. Apply or restore pending source, field, rule and color drafts before exporting. **Export diagram source** downloads all views. **Native exports and study recovery** offers the selected-view SVG or static HTML, a reusable palette and a study containing diagram and palette together. Export the study before replacing the example or reloading. The tab does not write back or autosave.
5. Save the diagram and palette as `review.json` and `exported.palette.json` in a work directory. There, run `regen diagram --input review.json --config exported.palette.json --output inspection`. The palette is `regen.diagram-config/1` with `view: null`. Compare the colors in `inspection/index.html`; a selected-view preview can differ from an unselected image. Reopen the study separately to check recovery.
