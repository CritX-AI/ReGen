---
name: regen-logo-studio
description: Operates, extends or reviews the local ReGen logo Studio, its authored Cut Aperture model, contextual vector snapshots and reusable presentation tailoring. Use for "open the logo Studio", "change the Cut Aperture", "export the logo SVG", "review the Studio page".
license: Apache-2.0
---

# ReGen logo Studio

Use the large vector workbench for a deliberate shape, palette and placement study over the Rust model of `regen-state`. It does not regenerate or redesign CritX corporate masters.

## Interfaces

| Operation | Command | Tool |
| --- | --- | --- |
| Build the native model example | `cargo build --locked --offline --release -p regen-state --example model_native` | None: a Cargo build |
| Prepare the model bundle | `target/release/examples/model_native prepare-logo . TOOLCHAIN.txt WASM NEW_BUNDLE` | None: it writes a bundle for the page |
| Assemble the Studio page | `node examples/logo-studio/build.mjs --model-bundle DIR --output NEW_DIR` | None: it writes a page for a person |
| Serve the assembled page | `python3 -m http.server 57721 --bind 127.0.0.1 --directory NEW_DIR` | None: a person opens it in a browser |
| Run the logo regressions | `cargo test --locked --offline -p regen-state --test logo --test model --test boundaries` | None: a Cargo test |

The `regen` command has no Studio operation and the server has no Studio tool: the page is assembled outside `regen` and runs the model in the browser. The example README, `examples/logo-studio/README.md` in the ReGen source, gives the sequence with the WASM build.

## Fail closed

- Render and export the Rust-produced SVG unchanged; never implement the model's formulas in page code or add a JavaScript geometry engine.
- Browser checks here are for the packaged Studio and its model SVG. A browser preview is never engine or host write authority. Never fabricate revisions, hashes, projection geometry or accepted results.
- Never accept or insert imported SVG or strings as HTML; JSON is accepted by Rust first.
- Keep the packaged font licenses and artwork notices. Never build or fetch dependencies silently.
- Run the relevant builds, regressions and browser checks without asking.
- Source inspection, artifact production and selection establish no trademark right, design acceptance, accessibility certification, signing, qualification or deployment authority.

## Purpose and boundaries

Assembly uses the public marks in `assets/brand/`. For different reference marks, pass `--brand-root DIR` with `mark.svg` for a dark ground, `mark-light.svg` for a light ground and `NOTICE.txt` with their rights and attribution. The Studio copies those files unchanged and records their SHA-256 digests. Dark and light themes change the workbench, not the authored colors.

The `regen` CLI has no Studio command. The page is assembled by `node examples/logo-studio/build.mjs --model-bundle PREPARED_LOGO_MODEL --output NEW_DIRECTORY` from a model bundle that the `model_native prepare-logo` example writes, then served from that new directory as static files; the example README gives the sequence.

The authored model, its four integer controls, the path of its ribbons and the mark, avatar and signature variants: [references/model.md](references/model.md). Paths are relative to the caller-selected ReGen source root, never to this installed skill. Read the example README and `examples/logo-studio/web/` before changing behaviour; `crates/regen-state/src/logo.rs` and its `contracts/logo/` schemas own the exact semantics.

## State and interaction

The page (`examples/logo-studio/web/main.mjs`) imports `LocalStudioModel` from `./local-studio.mjs`, which the packager copies from `crates/regen-state/browser/local-studio.mjs` (dynamic import is used so missing bindings have readable recovery). Open the package with `LocalStudioModel.open('./studio-manifest.json', {packageFormat:'regen.logo-studio-package/1', modelId:'regen.logo.cut-aperture'})`; use only accepted `state`, `projection`, and `snapshots` getters. Controls call `apply({kind:'geometry',geometry})`, `apply({kind:'palette',colors})`, `apply({kind:'mapping',mapping})`, and `apply({kind:'rename',name})`. Capture/select call `capture(id,context)` / `select(id)`. Import raw UTF-8 bytes through `importState(Uint8Array)`; export through `exportState()`. Never fabricate revisions, hashes, projection geometry or accepted results.

Authored name, geometry, colors and mapping are distinct from presentation theme, context, finite light motion, filters, density and disclosure visibility. Each control group remains a draft until Apply/Rename. A failed command preserves both accepted model state and the user's draft. JSON import/reset explicitly replaces authored drafts after acceptance. No browser storage or automatic download; JSON exports authored state only, not snapshot history.

Snapshots retain exact model SVG and dependency revisions. Capture creates a preview, not a selection; only Select changes the selected record. Shape/palette/mapping changes invalidate all dependent snapshots; rename invalidates signature snapshots. Let the actual returned record determine visible entries. Do not simulate invalidation. Selection does not restore an old authored state. IDs must be fresh model-valid IDs; the model permits at most 32 records. Readback exposes exact accepted authored JSON, projection and snapshot record separately.

Presentation tailoring and the SVG trust boundary: [references/reuse-and-svg.md](references/reuse-and-svg.md).

## Browser acceptance and evidence

Exercise the packaged model: HTTP load plus explicit missing-model/no-script recovery; keyboard-only controls; all geometry endpoints and rejected duplicate mapping; palette/name edits; mark/avatar/signature projections; JSON export → edit → import roundtrip; capture/preview/select and dependency invalidation; rejected import with unchanged accepted state; filter-empty recovery with drafts/selection intact; native hash Back/Forward; compact/details toggles; dark/light at 320px and 200% text; reduced motion, stop/hidden-page behavior, forced colors, print and downloaded SVG inspection. Compare visible vectors/readback revisions with the actual model results. Inspect contrast and overflow in the rendered surface, not only CSS declarations.

Report exact exercised checks and remaining limits. The finite 3.6-second light pass surrounds still geometry, has manual stop, cancels when hidden and is absent under reduced motion; exports remain static. Source inspection, artifact production and local selection establish neither trademark rights, design acceptance, accessibility certification, signing, release qualification nor deployment authority.

## Related skills

- `regen-documentation`: building pages with `regen` itself: sites, reports, diagrams, guides. https://github.com/CritX-AI/ReGen
