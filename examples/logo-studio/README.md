<!-- SPDX-License-Identifier: Apache-2.0 -->
# Logo Studio

A graphical authoring example backed by the Rust model in `regen-state` and its import-free WASM ABI. Rust owns shape, palette, role placement, names, projections and snapshots; JavaScript owns controls, presentation and byte transport.

The four ribbons of the **Cut Aperture** study are editable. The reference marks are not. Assembly uses the public marks in `assets/brand/` by default. To use your own, pass `--brand-root DIR`, with `mark.svg` for a dark ground, `mark-light.svg` for a light ground and `NOTICE.txt` containing their rights and attribution. Assembly copies all three without modification and records their lengths and SHA-256 digests.

## Prepare and assemble

Requirements: the pinned Rust toolchain, installed `wasm32-unknown-unknown` target, Node, Python for a local static server, and the locked Cargo dependencies. To prepare for an offline build, run `cargo fetch --locked` while online.

Build from the ReGen root:

```sh
cargo +1.100.0 build --locked --offline --release -p regen-state --example model_native
RUSTFLAGS='-C panic=abort -C link-arg=-zstack-size=65536 -C link-arg=--initial-memory=1048576 -C link-arg=--max-memory=67108864 -C link-arg=--no-entry -C link-arg=--export-memory' \
  cargo +1.100.0 build --locked --offline --release -p regen-state --lib --target wasm32-unknown-unknown
```

Record the actual compiler/Cargo versions, commands and target/flags in a caller-owned `toolchain.txt`. Select fresh directories outside the checkout. Keep the same actual native executable for preparation and later native readback:

```sh
target/release/examples/model_native prepare-logo . /absolute/path/to/toolchain.txt \
  target/wasm32-unknown-unknown/release/regen_state.wasm /absolute/path/to/new-model-bundle
node examples/logo-studio/build.mjs \
  --model-bundle /absolute/path/to/new-model-bundle \
  --output /absolute/path/to/new-studio-directory
python3 -m http.server 57721 --bind 127.0.0.1 \
  --directory /absolute/path/to/new-studio-directory
```

Open `http://127.0.0.1:57721/`. Serve only the output directory. Assembly refuses an existing output directory. A partial failed assembly remains for inspection; choose a new directory after correcting its inputs. Preparation retains actual source/toolchain/dependency/native/WASM bytes, exact schemas and the initial native call/result. The browser compares that native result byte-for-byte with real WASM execution before enabling edits. Subsequent calls run in the existing five-second dedicated model worker. Trap/deadline failure closes that worker; there is no silent fallback or replay.

The unsigned manifest binds the selected resources. A manifest packaged beside its files is not an independent signature or proof of source-to-binary correspondence. Keep the build observation with the resulting package. The branded package includes the original font licenses and selected-asset provenance; it grants no artwork license or publication authority.

## Authoring semantics

| Operation | Behavior |
| --- | --- |
| Shape | Integer weight 6–18, aperture 16–40, cut 4–20 and twist −20–20. A changed shape advances authored and geometry revisions and invalidates every dependent snapshot. |
| Palette | Four explicit sRGB `#RRGGBB` inks. Hex letter case alone is a no-op and preserves original bytes and selected snapshots. Palette edits do not move physical roles. A changed color advances authored and palette revisions and invalidates dependent snapshots. |
| Placement | A permutation of the four role indices. A duplicate/missing role rejects. Placement changes ink assignment, not palette values or corporate artwork. |
| Name | At most 64 Unicode scalars/256 UTF-8 bytes, no control characters. Renaming invalidates signature snapshots only; mark/avatar snapshots remain. Empty name is a real supported state. |
| Capture | Saves one of `mark`, `avatar`, `signature` as a preview with exact dependency revisions and SVG bytes. At most 32 current snapshots. |
| Select | Selects one existing snapshot, demoting the previous selection. Changes snapshot state only, never authored state, acceptance or native effect authority. |
| Import/reset | Explicitly opens an authored study through Rust validation, clears its separate snapshot collection and preserves the previous study on rejection. No automatic browser persistence. |
| View tailoring | Context, density, filtering, details, theme and finite light playback are presentation-only. Draft inputs survive those changes. |

No-op edits preserve original state and snapshot byte identity. Rejected commands return the original bound state with no proposed domain outputs. `classify_change` reports change/invalidations without emitting proposed state. Snapshot admission rejects stale/future bases, modified SVG, foreign model identity, repeated IDs and multiple selections.

Exports are static transparent SVG with escaped text and no script, URL fetch, event handlers or animation. Contextual placement changes the study's presentation, not the canonical brand marks. Signature text references Space Grotesk; the SVG does **not** embed the font or outline its glyphs, so an isolated image/export may use a fallback. The package supplies licensed fonts for its interface; it does not claim print/engraving, optical small-size or colorimetric qualification.

## Reuse

- `crates/regen-state/src/logo.rs` owns the model; `contracts/logo/` holds its exact schemas and numeric policy.
- `crates/regen-state/browser/local-studio.mjs` composes the existing model worker, observed-byte admission and result framing. Logo and Diagram Studio select their own package format and model identity; the client does not implement geometry, palette or snapshot rules.
- `crates/regen-dev/browser/view-tailoring.mjs` is dependency-free, presentation-only navigation/filter/density/detail behavior. `mountViewTailoring` accepts a DOM root and optional initial state/change callback; `dispose` removes its listeners. Optional native `details[data-view-disclosure]` groups start collapsed at 800px and below, open on wider layouts, and preserve their child controls/drafts. It performs no storage, network or model operation and does not replace a product's tab/lens controller.
- `brand-pack.mjs` selects a finite named resource list. It does not search the input directory.
- `skills/regen-logo-studio/SKILL.md` guides context-sensitive graphical work; the adapter and transformation-verification skills are bundled beside it.

## Four-part model resources

`four-part/` supplies a synthetic four-tile descriptor, SVG and CSS templates, and a source map for the generic `regen-state` model enabled by the `four-part` feature. The `four_part` and `four_part_projection` tests use the descriptor and templates directly. The Cut Aperture logo study is a separate model: it shares the `PureModel` interface and native/WASM transport, but generates its own ribbon geometry and SVG without these resources.

To prepare the inventory and initial state for the [native four-part replay](../../crates/regen-state/README.md#verification), run from the ReGen root:

```sh
python3 examples/logo-studio/prepare_resources.py \
  "$PWD/examples/logo-studio/four-part/four-part-demo.json" \
  /absolute/path/to/new-four-part-resources
```

Pass the resulting `resource-inventory.json` and `initial-state.json` to `model_native prepare-four-part` (build the example with `--features four-part`). It builds the initial call bundle used by `four_part_fixtures`. Logo Studio assembly does not need this preparation.

## Check it

```sh
cargo +1.100.0 test --locked --offline -p regen-state --test logo --test model --test boundaries
python3 -B -m unittest discover -s scripts -p test_prepare_resources.py
```

The logo regressions exercise invalid/no-op custody, context-specific invalidation, classification without mutation, forged snapshots, exhausted revisions, independent palette/placement and inert text. Then use the actual assembled page: edit all four control groups, capture/select, rename with a mark and signature present, reject duplicate roles, import/export, change view without losing drafts, and inspect desktop/narrow/light/dark/reduced-motion behavior. Preserve the exact exported bytes and native/WASM/build identities. The Studio keeps authored state in browser memory until you export it.
