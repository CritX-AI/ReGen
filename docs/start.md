<!-- SPDX-License-Identifier: Apache-2.0 -->
# Install ReGen and convert a file

Install `regen`, convert a file, then read what it wrote.

```sh
regen convert --from json --to toml --input input.json --output out
```

## Install

ReGen 2.0.0 is built and tested with Rust 1.100.0 on these targets:

| System | Rust target |
| --- | --- |
| Linux x86_64, glibc 2.44 or later | `x86_64-unknown-linux-gnu` |
| Windows 11 x64, build 26200 or later | `x86_64-pc-windows-msvc` |
| macOS 27 or later on Apple silicon | `aarch64-apple-darwin` |

To build from source, install [rustup](https://rustup.rs) and a native linker: on Windows, install Visual Studio Build Tools with the Desktop development with C++ workload and Windows SDK; on macOS, install the Xcode command-line tools (`xcode-select --install`); on Linux, install a C toolchain such as GCC or Clang.

Run `cargo install --locked regen-cli` to install `regen` from crates.io with the dependency versions this release was built and tested with. For XML and XHTML, add `--features xhtml`. For ReqIF, Sphinx-Needs and SysML v2 text and API arrays, use `cargo install --locked regen-cli --features reqif,rst,sysml-json`.

To build from a checkout instead, run `git clone https://github.com/CritX-AI/ReGen` and `cd ReGen` in either shell. The first release build can take several minutes while Cargo downloads and compiles the dependencies.

In a POSIX shell:

```sh
cargo build --locked --release -p regen-cli
export PATH="$PWD/target/release:$PATH"
regen --version
```

In Windows PowerShell 5.1 or PowerShell 7 on Windows:

```powershell
cargo build --locked --release -p regen-cli
$env:Path = "$PWD\target\release;$env:Path"
regen --version
```

Either shell prints:

```text
regen 2.0.0
```

Add `--offline` when the locked dependencies are already on your machine. The default build converts JSON, JSON Lines, YAML and TOML and includes sites, reports, preview, diagrams and the documentation tools. For a smaller one, see [Feature sets: choose a build](features.md).

### Install a prebuilt executable

Install [cargo-binstall](https://github.com/cargo-bins/cargo-binstall), then run `cargo binstall --locked regen-cli`. On a target without an archive, cargo-binstall compiles the default build from source.

### Install from an archive

Download the full build for your target and `SHA256SUMS` from the [release](https://github.com/CritX-AI/ReGen/releases/tag/v2.0.0). Compare the digest for your archive with its line in `SHA256SUMS`: run `sha256sum FILE` on Linux, `shasum -a 256 FILE` on macOS or `Get-FileHash FILE -Algorithm SHA256` in PowerShell, replacing `FILE` with the archive name.

If the digests match, unpack the archive and open the `regen-2.0.0-TARGET` directory. Add that directory to `PATH` with `export PATH="$PWD:$PATH"` or, in PowerShell, `$env:Path = "$PWD;$env:Path"`. The macOS executable is not signed or notarized. A browser download is quarantined; after checking the digest, run `xattr -d com.apple.quarantine regen` in the unpacked directory. Run `regen --version`.

### Run the container

The linux/amd64 image contains the full build on Debian 13. For a conversion in a directory containing `input.json`, run either command:

```sh
docker run --rm --network=none --user "$(id -u):$(id -g)" -v "$PWD:/work:Z" ghcr.io/critx-ai/regen:v2.0.0 convert --from json --to toml --input input.json --output out
podman run --rm --network=none --userns=keep-id --user "$(id -u):$(id -g)" -v "$PWD:/work:Z" ghcr.io/critx-ai/regen:v2.0.0 convert --from json --to toml --input input.json --output out
```

`--user` runs ReGen with your user and group IDs so it can write to the mounted directory; `--userns=keep-id` preserves those IDs in Podman. See [container mounts and users](agents/cli.md#container-mounts-and-users).

In a workflow with the input in the current directory:

```yaml
- name: Convert input to TOML
  run: docker run --rm --network=none --user "$(id -u):$(id -g)" -v "$PWD:/work:Z" ghcr.io/critx-ai/regen:v2.0.0 convert --from json --to toml --input input.json --output out
```

## Convert a file

In a POSIX shell:

```sh
echo '{"name": "Delta", "number": 9007199254740993, "enabled": false}' > input.json
regen convert --from json --to toml --input input.json --output out
cat out/result.toml
```

In PowerShell, write UTF-8 without a byte-order mark. Windows PowerShell 5.1 uses UTF-16 for `>` redirection.

```powershell
[IO.File]::WriteAllText((Join-Path $PWD 'input.json'), '{"name": "Delta", "number": 9007199254740993, "enabled": false}' + "`n")
regen convert --from json --to toml --input input.json --output out
Get-Content out/result.toml
```

```text
Installed out/result.toml
"name" = "Delta"
"number" = 9007199254740993
"enabled" = false
```

The large number arrives digit for digit.

**`--output` is a directory, and ReGen replaces all of it.** Give each command its own output directory and keep your sources somewhere else.

## Read what it wrote

```text
out/
  result.toml                your document as TOML
  format-inventory.json      the file written, with its SHA-256
  format-dispositions.json   every part of the input: carried over or left out
  format-provenance.json     which output bytes came from which input bytes
```

These records travel with every result. They are how ReGen answers the questions the rest of this guide asks: was everything carried, can you get the original back, and where did each byte come from.

Run the command again and you get the same bytes:

```sh
regen convert --from json --to toml --input input.json --output again
if command -v sha256sum >/dev/null 2>&1; then sha256sum out/result.toml again/result.toml; else shasum -a 256 out/result.toml again/result.toml; fi
```

```text
Installed again/result.toml
bdfde7078713df141a0617b366447ce394f461aed904e7f41893c08fec8167b0  out/result.toml
bdfde7078713df141a0617b366447ce394f461aed904e7f41893c08fec8167b0  again/result.toml
```

In PowerShell:

```powershell
regen convert --from json --to toml --input input.json --output again
Get-FileHash -Algorithm SHA256 -Path out/result.toml, again/result.toml | ForEach-Object { $_.Hash.ToLowerInvariant() }
```

```text
Installed again/result.toml
bdfde7078713df141a0617b366447ce394f461aed904e7f41893c08fec8167b0
bdfde7078713df141a0617b366447ce394f461aed904e7f41893c08fec8167b0
```

Both files have the same SHA-256 digest.

## See a transformation

Follow a larger JSON file through TOML and back, compare the two JSON files, and see why the writer refuses a separate file containing `null`. The summary counts the outcomes; selecting a result or its step in the drawing opens the same detail. Start at [Format](#doc-showcase-1~level-format) to see the first output, or select Render to see which value the report leaves out. **Explore coverage** follows a value through the steps; **Trace raw bytes** opens the files behind them.

```regen-showcase
{"producer":"document-engine","layout":"stack"}
```

## Next

[Convert between formats](convert.md): the other format pairs, and what happens when a value has no counterpart.

Building ReGen into a tool or an agent? The exact contracts and limits are in the [agent track](agents/README.md).
