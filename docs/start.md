<!-- SPDX-License-Identifier: Apache-2.0 -->
# Getting started: installing ReGen

Install `regen`, convert a JSON configuration to TOML and check that a large integer keeps every digit in `out/result.toml`. Use a scratch directory or fresh checkout. These examples overwrite `input.json` and replace the entire `out/` and `again/` directories.

```sh
regen convert --from json --to toml --input input.json --output out
```

## Install

Install a [prebuilt executable](#install-a-prebuilt-executable), unpack a [release archive](#install-from-an-archive) or run the [Linux container](#run-the-container). To select individual features, [build `regen-cli` with Cargo](#build-with-cargo).

For ReGen 2.1, check the [platform targets and outstanding release checks](agents/qualification.md#build-checks). The table records the 2.0.0 baseline. It does not establish which systems can run a 2.1 archive.

| Rust target | Systems tested for ReGen 2.0.0 (Rust 1.100.0) | Library requirements of the 2.0.0 archive |
| --- | --- | --- |
| `x86_64-unknown-linux-gnu` | Linux x86_64 with glibc 2.44 | The 2.0.0 executable imports symbols through `GLIBC_2.39` and needs `libc.so.6`, `libm.so.6` and `libgcc_s.so.1`. The release check allows no symbol newer than `GLIBC_2.41`. |
| `x86_64-pc-windows-msvc` | Windows 11 x64 (build 26200 baseline); hosted checks on Windows Server 2025 x64 (build 26100) | No separate library floor recorded. |
| `aarch64-apple-darwin` | macOS 27 on Apple silicon | No separate library floor recorded. |

The symbol floor describes imports, not additional tested systems. See [archive checks](agents/qualification.md#build-checks).

### Build with Cargo

Install [rustup](https://rustup.rs) and a native linker for your system:

- Windows: Visual Studio Build Tools with the Desktop development with C++ workload and Windows SDK.
- macOS: the Xcode command-line tools (`xcode-select --install`).
- Linux: a C toolchain such as GCC or Clang.

`cargo install --locked regen-cli` installs the latest crates.io version with its tested dependencies. Archives and images can appear before crates; check `regen --version`. Add `--features xhtml` for XML and XHTML or `--features reqif,rst,sysml-json` for ReqIF, Sphinx-Needs and SysML v2 text and API arrays.

To build from a checkout instead, run `git clone https://github.com/CritX-AI/ReGen` and `cd ReGen` in either shell. The first release build can take several minutes while Cargo downloads and compiles the dependencies. Add `--offline` when the locked dependencies are already on your machine.

In a POSIX shell:

```sh
cargo build --locked --release -p regen-cli
export PATH="$PWD/target/release:$PATH"
regen --version
```

In PowerShell on Windows:

```powershell
cargo build --locked --release -p regen-cli
$env:Path = "$PWD\target\release;$env:Path"
regen --version
```

Either shell prints:

```text
regen 2.1.0
```

Check `regen capabilities` in the same shell. The default build converts JSON, JSON Lines, YAML and TOML and includes sites, reports, preview, diagrams and the documentation tools. For a smaller build, see [Feature sets: choose a build](features.md).

Once `target/release` leads `PATH`, `cargo install` will not replace the executable you run. To add features, repeat the build command with `--features xhtml` or the list you need.

### Install a prebuilt executable

Install [cargo-binstall](https://github.com/cargo-bins/cargo-binstall), then run `cargo binstall --locked regen-cli`. It selects the archive of the newest `regen-cli` on crates.io. On a target without an archive, cargo-binstall compiles the default build from source.

### Install from an archive

1. Download the full build for your target and `SHA256SUMS` from the [release](https://github.com/CritX-AI/ReGen/releases/tag/v2.1.0).
2. Compare the digest for your archive with its line in `SHA256SUMS`. Run `sha256sum FILE` on Linux, `shasum -a 256 FILE` on macOS or `Get-FileHash FILE -Algorithm SHA256` in PowerShell, replacing `FILE` with the archive name.
3. If the digests match, unpack the archive and open the `regen-2.1.0-TARGET` directory. The macOS executable is not signed or notarized. For a quarantined browser download, run `xattr -d com.apple.quarantine regen` in the unpacked directory after checking the digest.
4. Add that directory to `PATH` with `export PATH="$PWD:$PATH"` or, in PowerShell, `$env:Path = "$PWD;$env:Path"`. Run `regen --version`.

### Run the container

The `linux/amd64` image contains the full build on Debian 13. For a conversion in a directory containing `input.json`, run either command:

```sh
docker run --rm --network=none --user "$(id -u):$(id -g)" -v "$PWD:/work:Z" ghcr.io/critx-ai/regen:v2.1.0 convert --from json --to toml --input input.json --output out
podman run --rm --network=none --userns=keep-id --user "$(id -u):$(id -g)" -v "$PWD:/work:Z" ghcr.io/critx-ai/regen:v2.1.0 convert --from json --to toml --input input.json --output out
```

`--user` runs ReGen with your user and group IDs so it can write to the mounted directory; `--userns=keep-id` preserves those IDs in Podman. See [container mounts and users](agents/cli.md#container-mounts-and-users).

In a workflow with the input in the current directory:

```yaml
- name: Convert input to TOML
  run: docker run --rm --network=none --user "$(id -u):$(id -g)" -v "$PWD:/work:Z" ghcr.io/critx-ai/regen:v2.1.0 convert --from json --to toml --input input.json --output out
```

## Convert a file

These examples assume `REGEN_EVIDENCE` is unset.

In a POSIX shell:

```sh
echo '{"name": "Delta", "number": 9007199254740993, "enabled": false}' > input.json
regen convert --from json --to toml --input input.json --output out
cat out/result.toml
```

In PowerShell, use `WriteAllText` to write UTF-8 without a byte-order mark. The encoding of `>` redirection depends on the shell version.

```powershell
[IO.File]::WriteAllText((Join-Path $PWD 'input.json'), '{"name": "Delta", "number": 9007199254740993, "enabled": false}' + "`n")
regen convert --from json --to toml --input input.json --output out
Get-Content out/result.toml
```

```text
Installed out/result.toml. Evidence none from the default: no record kept.
"name" = "Delta"
"number" = 9007199254740993
"enabled" = false
```

The large integer arrives digit for digit. Check how the receiving application reads it ([RG-AoU-1](assumptions.md#ID-RG-AoU-1)) and review the content before publishing ([RG-AoU-2](assumptions.md#ID-RG-AoU-2)).

## Read what it wrote

By default, the command writes only `out/result.toml`. Add `--evidence complete` to keep the conversion record beside it:

```text
out/
  result.toml                your document as TOML
  regen-evidence.zip         the file written with its SHA-256, every part of the input
                             carried over or left out, and which output bytes came
                             from which input bytes
```

`--evidence summary` keeps counts and digests in `regen-summary.json` instead. To check coverage or reconstruction, [measure the conversion](verify.md). The metrics are a separate product.

### Compare two runs

Repeat the conversion in `again/` and compare the SHA-256 digests of the two TOML files:

```sh
regen convert --from json --to toml --input input.json --output again
if command -v sha256sum >/dev/null 2>&1; then sha256sum out/result.toml again/result.toml; else shasum -a 256 out/result.toml again/result.toml; fi
```

```text
Installed again/result.toml. Evidence none from the default: no record kept.
bdfde7078713df141a0617b366447ce394f461aed904e7f41893c08fec8167b0  out/result.toml
bdfde7078713df141a0617b366447ce394f461aed904e7f41893c08fec8167b0  again/result.toml
```

In PowerShell:

```powershell
regen convert --from json --to toml --input input.json --output again
Get-FileHash -Algorithm SHA256 -Path out/result.toml, again/result.toml | ForEach-Object { $_.Hash.ToLowerInvariant() }
```

```text
Installed again/result.toml. Evidence none from the default: no record kept.
bdfde7078713df141a0617b366447ce394f461aed904e7f41893c08fec8167b0
bdfde7078713df141a0617b366447ce394f461aed904e7f41893c08fec8167b0
```

Both files have the same SHA-256 digest. This comparison checks that repeating the conversion produced the same bytes. To check what came back from TOML, compare the reconstructed JSON with the input.

## See a transformation

Follow a larger JSON file through TOML and back. Select [Format](#doc-showcase-1~level-format) for the first output or **Render** for the value the report omits. A separate input with `null` shows a refusal. Choose **Explore** to follow a value or compare counts, and **Trace raw bytes** to inspect the files.

```regen-showcase
{"producer":"document-engine","layout":"stack"}
```

See [supported conversions](convert.md#supported-conversions) for other pairs and the [agent track](agents/README.md) for integration contracts.
