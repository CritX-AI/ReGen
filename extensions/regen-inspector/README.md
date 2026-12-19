# Build the ReGen inspector extensions

Build the VSCodium extension and both browser add-ons from one Rust reader. The browser scripts in `extension/` use the Firefox manifest by default. Chromium substitutes `chromium/manifest.json`. VSCodium uses the [desktop host](vscode/README.md) and Node.js bindings for the same WebAssembly module.

## Edit a paired preview

**Ctrl+click** content to see a box with the source file, line and element hierarchy. The overlay leaves the page layout unchanged. Choose **Open in VSCodium** to reveal the original. **Alt+click** opens a template directly in the editor.

Double-click in the box to edit in place. Format Markdown with bold (**Ctrl+B**), italic (**Ctrl+I**), inline code (**Ctrl+E**), strikethrough or links (**Ctrl+K**). Choose **Approve & Save** (**Ctrl+S** or **Ctrl+Enter**) to update the verified range or **Discard** (Escape) to restore the page. Use **Cmd** for editing shortcuts on macOS. See [Edit from the browser](../../docs/edit-from-browser.md) for pairing and supported inputs.

## Prepare the build

Use x86-64 Linux, Python 3.11 or later, rustup and a clean Cargo configuration with the default crates.io registry. Run these commands from the ReGen checkout root. If a parent directory supplies Cargo overrides, copy `extensions/regen-inspector` to a clean location and set `src` to that copy. Keep LF line endings. Install `rust-src` before compiling: it determines how Rust maps library paths in the WebAssembly module. Without it, the Firefox ZIP differs from the submitted package.

1. Install the pinned toolchain and WebAssembly target while online. See the [Firefox build instructions](FIREFOX.md) for system prerequisites.

   ```sh
   src=extensions/regen-inspector
   rustup toolchain install 1.100.1 --profile minimal --component clippy,rustfmt,rust-src --target wasm32-unknown-unknown
   ```

2. Install the matching bindings generator. If `wasm-bindgen --version` does not print `wasm-bindgen 0.2.127`, put Cargo's `bin` directory first on `PATH`.

   ```sh
   cargo +1.100.1 install --locked --version '=0.2.127' wasm-bindgen-cli
   wasm-bindgen --version
   ```

3. Cache the locked dependencies for the native tests and WebAssembly build. Use the same `CARGO_HOME` for the offline steps.

   ```sh
   cargo +1.100.1 fetch --locked --manifest-path "$src/Cargo.toml"
   ```

## Build and check offline

1. Choose a separate Cargo target directory and a new package directory under an existing parent. If Cargo reports a missing crate, repeat the fetch step online with the same registry configuration.

   ```sh
   work=$(mktemp -d)
   export CARGO_TARGET_DIR="$work/target"
   python3 -B "$src/package.py" "$work/packages"
   ```

   The package directory contains exactly these files:

   - `critx.regen-2.1.3.vsix`
   - `regen-dev-inspector-chromium-2.1.3.zip`
   - `regen-dev-inspector-firefox-2.1.3.zip`
   - `regen-dev-inspector-firefox-2.1.3-source.zip`

2. Run the native reader tests with the standalone manifest.

   ```sh
   cargo +1.100.1 test --locked --offline --manifest-path "$src/Cargo.toml"
   ```

3. Test multi-origin pairing, workspace discovery, navigation and editing against the packaged editor. Use Node.js 22 or later with IPv4 loopback available. Set `REGEN_VSIX_ROOT` to the absolute path of the extracted `extension` directory.

   ```sh
   unzip -q "$work/packages/critx.regen-2.1.3.vsix" -d "$work/editor"
   REGEN_VSIX_ROOT="$work/editor/extension" node --test "$src/test/pairing.test.js"
   ```

4. Rebuild the unsigned Firefox ZIP from the review archive in a fresh directory. The archive includes the Rust sources, fixtures, browser files, lockfile, toolchain pin, builder and expected digest. It needs no checkout.

   ```sh
   firefox=regen-dev-inspector-firefox-2.1.3
   unzip -q "$work/packages/$firefox-source.zip" -d "$work/reviewer"
   (cd "$work/reviewer" && CARGO_TARGET_DIR="$work/review-target" python3 -B build.py && sha256sum --check SHA256SUMS)
   cmp "$work/reviewer/dist/$firefox.zip" "$work/packages/$firefox.zip"
   ```

   Expect `OK` from `sha256sum` and no output from `cmp`. If the bytes differ, check the tool versions, Cargo overrides and line endings. Compare the unsigned ZIP, not a signed XPI.
