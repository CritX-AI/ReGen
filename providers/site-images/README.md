<!-- SPDX-License-Identifier: Apache-2.0 -->
# Responsive site images

> [!NOTE]
> This package is the image provider in the ReGen suite. For the `regen` command, install [`regen-cli`](../../crates/regen-cli/README.md) with `cargo install --locked regen-cli`. See the [installation guide](https://regen.critx.ai/guide/start/#install).

Use `regen-site-images` to generate JPEG or PNG variants at the widths a site requests. The helper never enlarges an original. For each original, it records the generated files, their dimensions, media types, byte lengths and SHA-256 digests.

## Build the helper

Build the helper from a ReGen checkout. The CLI never links the helper or its codec forks. The optional `diagram-png` feature uses the `png` crate to render diagrams independently. The helper is not published as a registry crate.

```sh
cargo build --locked --release -p regen-site-images
```

Register the resulting executable through the [executable adapter interface](../../docs/agents/adapters.md).

## Check the codec sources

`Cargo.lock` pins the unmodified registry dependencies. For the two local codec forks in `vendor/site-images/`, `source-provenance/` records the original archives, patches and local source digests.

Run both commands from the checkout to check that applying the patches to the pinned archives reproduces the local sources:

```sh
python3 scripts/materialize_upstream.py --suite crates
python3 providers/site-images/source-provenance/regenerate.py --check
```

Without the materialized archives, `--check` verifies the local file and patch digests only.
