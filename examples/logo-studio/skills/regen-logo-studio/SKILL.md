---
name: regen-logo-studio
description: Operates, extends or reviews the local ReGen logo Studio, its authored Cut Aperture model, contextual vector snapshots and reusable presentation tailoring. Use for "open the logo Studio", "change the Cut Aperture", "export the logo SVG", "review the Studio page".
license: Apache-2.0
---

# ReGen logo Studio

Edit the Cut Aperture study, export a static SVG or check the packaged Studio. Work from a ReGen checkout; the CLI has no Studio subcommand.

## Interfaces

| Operation | Command | Tool |
| --- | --- | --- |
| Build the native model example | `cargo build --locked --offline --release -p regen-state --example model_native` | None: a Cargo build |
| Prepare the model bundle | `target/release/examples/model_native prepare-logo . TOOLCHAIN.txt WASM NEW_BUNDLE` | None: local files |
| Assemble the Studio page | `node examples/logo-studio/build.mjs --model-bundle DIR --output NEW_DIR` | None: local files |
| Serve the assembled page | `python3 -m http.server 57721 --bind 127.0.0.1 --directory NEW_DIR` | None: local files |
| Run the logo regressions | `cargo test --locked --offline -p regen-state --test logo --test model --test boundaries` | None: a Cargo test |

## Fail closed

Load the model from the assembled package. Let Rust validate imported JSON and generate SVG. Never insert an imported string as HTML or recreate geometry in JavaScript. Keep the font licenses, artwork notices and reference marks intact.

## Assemble and edit

Follow `examples/logo-studio/README.md` for the WASM build and bundle. Serve a fresh output directory on loopback. `LocalStudioModel.open` loads the model through the 2.1 runtime with seven bound files. Keep build provenance in the offline bundle.

Read the [model](references/model.md) before changing controls. Apply geometry, palette, mapping and name drafts separately. A rejection preserves accepted state and the draft. Export authored JSON separately from snapshots. Capture creates a preview; Select chooses one without restoring old state. Use fresh IDs for up to 32 captures. Geometry, palette and mapping invalidate dependent captures; a rename invalidates signatures.

## Check the page

Compare visible vectors, revisions and downloaded SVG with the [model output](references/reuse-and-svg.md). Test rejected import, export and reimport, capture and select, keyboard operation, narrow screens, reduced motion and missing model recovery. Report the browser, files, observations and remaining gaps. Stop the server.

## Related skills

- `regen-diagrams`: drawing native diagrams, exchanging Mermaid and PlantUML, and tracing GSN cases. https://github.com/CritX-AI/ReGen
- `regen-documentation`: building sites, reports and guides with ReGen. https://github.com/CritX-AI/ReGen
