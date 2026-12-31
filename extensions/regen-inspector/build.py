#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Rebuild the unsigned Firefox add-on from the locked source package."""

import argparse
import hashlib
import os
from pathlib import Path
import subprocess
import tempfile
from zipfile import ZIP_DEFLATED, ZIP_STORED, ZipFile, ZipInfo

ROOT = Path(__file__).resolve().parent
TARGET = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")).resolve()
TRIPLE = "wasm32-unknown-unknown"
MODULE = TARGET / TRIPLE / "release" / "regen_dev_inspector.wasm"
FIREFOX = "regen-dev-inspector-firefox-2.2.0.zip"
EXTENSION = (
    "LICENSE", "NOTICE", "manifest.json", "background.js", "content.js",
    "options.html", "options.js", "resolve.js", "wysiwyg.js",
    "icons/icon-16.png", "icons/icon-32.png", "icons/icon-48.png", "icons/icon-128.png",
)
SOURCES = (
    "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "build.py",
    "src/lib.rs", "src/editor.rs", "src/index.rs", "src/inputs.rs",
    "src/markdown.rs", "src/page.rs", "src/wire.rs", "src/tests.rs",
    "src/tests/editor.rs", "src/tests/editor/precision.rs",
    "test/case.json", "test/markdown.json", "fixtures/guide/source/index.md",
)


def compile_wasm() -> None:
    cargo_home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")).absolute()
    sysroot = subprocess.check_output(["rustc", "--print", "sysroot"], cwd=ROOT, text=True).strip()
    # Generic standard-library code and dependencies include panic locations.
    flags = [
        f"--remap-path-prefix={sysroot}=/rust",
        f"--remap-path-prefix={ROOT}=/src",
        f"--remap-path-prefix={TARGET}=/target",
        f"--remap-path-prefix={cargo_home}/registry/src=/cargo/registry/src",
    ]
    subprocess.run(
        ["cargo", "build", "--locked", "--offline", "--release", "--target", TRIPLE],
        cwd=ROOT, check=True,
        env=dict(os.environ, CARGO_HOME=str(cargo_home), CARGO_TARGET_DIR=str(TARGET),
                 CARGO_ENCODED_RUSTFLAGS="\x1f".join(flags)),
    )


def input_digest() -> bytes:
    """Bind a separate compilation to its source inputs and raw module."""
    digest = hashlib.sha256()
    for path in [*(ROOT / name for name in SOURCES), MODULE]:
        digest.update(hashlib.sha256(path.read_bytes()).digest())
    return digest.digest()


def bindings(directory: Path, target: str) -> dict[str, bytes]:
    subprocess.run(
        ["wasm-bindgen", "--target", target, "--no-typescript", "--out-name", "inspector",
         "--out-dir", str(directory), str(MODULE)],
        cwd=ROOT, check=True, env=dict(os.environ, RAYON_NUM_THREADS="1"),
    )
    return {name: (directory / name).read_bytes() for name in ("inspector.js", "inspector_bg.wasm")}


def write_zip(path: Path, members: dict[str, bytes], *, compressed: bool = False) -> None:
    # Store Firefox entries verbatim so zlib versions cannot affect the ZIP digest.
    method = ZIP_DEFLATED if compressed else ZIP_STORED
    with ZipFile(path, "x") as archive:
        for name in sorted(members):
            info = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            info.create_system = 3
            info.external_attr = 0o100644 << 16
            archive.writestr(info, members[name], compress_type=method, compresslevel=9)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compile-only", action="store_true", help="prepare the raw module for separate packaging")
    args = parser.parse_args()
    try:
        compile_wasm()
        if args.compile_only:
            MODULE.with_suffix(".inputs").write_bytes(input_digest())
            return
        files = {name: (ROOT / "extension" / name).read_bytes() for name in EXTENSION}
        output = ROOT / "dist" / FIREFOX
        output.parent.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=output.parent) as temp:
            stage = Path(temp)
            files.update(bindings(stage, "no-modules"))
            write_zip(stage / FIREFOX, files)
            (stage / FIREFOX).replace(output)
        print(output)
    except (OSError, subprocess.CalledProcessError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
