# Rebuild ReGen Dev Inspector 2.2.0 for Firefox

Use this source archive to reproduce the **unsigned** Firefox ZIP for self-distribution. Extract it into an empty directory and run the commands below from the directory containing `Cargo.toml`.

## Prepare the build environment

Build on x86-64 Linux rather than an ARM64 host. The following setup commands target Ubuntu 24.04 LTS on x86-64 and adapt directly to other x86-64 Linux distributions. Use Python 3.11 or newer with its standard library, the official Rust 1.100.1 toolchain and wasm-bindgen CLI 0.2.127. Node.js and npm are unnecessary.

Install the system prerequisites if missing:

```sh
sudo apt-get install build-essential pkg-config libssl-dev python3 ca-certificates curl
```

Install [rustup](https://www.rust-lang.org/tools/install) for your user account and put its `bin` directory on `PATH`. Use the default crates.io registry and a clean Cargo configuration without compiler, linker or profile overrides. The `rust-src` component keeps standard-library path remapping identical to the submitted package. Prepare the toolchain and cache the locked packages while online:

```sh
rustup toolchain install 1.100.1 --profile minimal --component clippy,rustfmt,rust-src --target wasm32-unknown-unknown
cargo +1.100.1 install --locked --version '=0.2.127' wasm-bindgen-cli
cargo +1.100.1 fetch --locked --target wasm32-unknown-unknown
```

[wasm-bindgen CLI 0.2.127](https://crates.io/crates/wasm-bindgen-cli/0.2.127) generates the browser bindings. `Cargo.toml` pins [serde_core](https://crates.io/crates/serde_core/1.0.230), [serde_json](https://crates.io/crates/serde_json/1.0.157), [sha2](https://crates.io/crates/sha2/0.11.1) and [wasm-bindgen](https://crates.io/crates/wasm-bindgen/0.2.127). `Cargo.lock` records the crates.io versions and checksums for the dependency graph.

## Build and compare offline

```sh
python3 build.py
sha256sum --check SHA256SUMS
```

`build.py` compiles `src/` for `wasm32-unknown-unknown` in release mode. It remaps build and Cargo paths so the compiler does not embed local directory names in the module. Set `CARGO_TARGET_DIR` to an empty directory to put intermediate files outside the source tree. The default is `target/`.

The script generates `inspector.js` and `inspector_bg.wasm` with wasm-bindgen and copies the files in `extension/` unchanged. These files include `wysiwyg.js`, which converts the edited DOM to Markdown or a quoted string. The ZIP uses fixed entry order, timestamps and permissions, with no compression. `SHA256SUMS` records the digest of the unsigned package.

To compare all bytes with the original submission, place the unsigned ZIP one directory above the extracted sources and run:

```sh
cmp dist/regen-dev-inspector-firefox-2.2.0.zip ../regen-dev-inspector-firefox-2.2.0.zip
```

A successful comparison prints nothing. A signed XPI contains additional signature files and will not match this ZIP.


## Inspect the editing controls

In a paired preview, **Ctrl+click** shows the file, line and element hierarchy above a box that leaves page layout unchanged. **Open in VSCodium** reveals the source. **Alt+click** opens templates directly in VSCodium.

Double-click in the box to edit. Markdown supports bold (**Ctrl+B**), italic (**Ctrl+I**), code (**Ctrl+E**), strikethrough and links (**Ctrl+K**). **Discard** or Escape restores the original DOM. **Approve & Save** (**Ctrl+S** or **Ctrl+Enter**) sends the replacement to the paired editor for verification and saving. Use **Cmd** for editing shortcuts on macOS.
