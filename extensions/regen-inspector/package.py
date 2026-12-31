#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Build the unsigned editor and browser extensions and the Firefox review sources offline."""

import argparse
import hashlib
import os
from pathlib import Path
import subprocess
import tempfile

import build

CHROMIUM = "regen-dev-inspector-chromium-2.2.0.zip"
VSIX = "critx.regen-2.2.0.vsix"
HOST = (
    "LICENSE", "NOTICE.md", "README.md", "package.json", "icon.png",
    "extension.js", "bridge.js", "local.js", "navigation.js",
)


def require_version(tool: str, version: str) -> None:
    found = subprocess.check_output([tool, "--version"], cwd=build.ROOT, encoding="utf-8").strip()
    if found.split()[:2] != [tool, version]:
        raise ValueError(f"found {found}; install {tool} {version} and check PATH")


def review_sources(firefox: Path, browser: dict[str, bytes]) -> None:
    sources = {name: (build.ROOT / name).read_bytes() for name in build.SOURCES}
    sources["README.md"] = (build.ROOT / "FIREFOX.md").read_bytes()
    sources.update({"extension/" + name: browser[name] for name in build.EXTENSION})
    with firefox.open("rb") as archive:
        digest = hashlib.file_digest(archive, "sha256").hexdigest()
    sources["SHA256SUMS"] = f"{digest}  dist/{firefox.name}\n".encode("ascii")
    build.write_zip(firefox.with_stem(firefox.stem + "-source"), sources, compressed=True)


def assemble(work: Path, stage: Path) -> None:
    # Use the reviewer's compiler flags, path remapping and ZIP metadata for both builds.
    build.compile_wasm()
    browser = {name: (build.ROOT / "extension" / name).read_bytes() for name in build.EXTENSION}
    browser.update(build.bindings(work / "browser", "no-modules"))
    firefox = stage / build.FIREFOX
    build.write_zip(firefox, browser)
    review_sources(firefox, browser)
    browser["manifest.json"] = (build.ROOT / "chromium/manifest.json").read_bytes()
    build.write_zip(stage / CHROMIUM, browser, compressed=True)

    host = build.ROOT / "vscode"
    editor = {
        "[Content_Types].xml": (host / "content-types.xml").read_bytes(),
        "extension.vsixmanifest": (host / "extension.vsixmanifest").read_bytes(),
    }
    editor.update({"extension/" + name: (host / name).read_bytes() for name in HOST})
    editor.update({"extension/kernel/" + name: browser[name] for name in ("LICENSE", "NOTICE", "wysiwyg.js")})
    node = build.bindings(work / "node", "nodejs")
    editor.update({"extension/kernel/" + name: data for name, data in node.items()})
    build.write_zip(stage / VSIX, editor, compressed=True)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="new directory under an existing parent")
    output = parser.parse_args().output
    if output.exists() or output.is_symlink() or not output.parent.is_dir():
        parser.error(f"choose a new directory under an existing parent: {output}")
    if not os.environ.get("CARGO_TARGET_DIR") or build.TARGET.is_relative_to(output.resolve()):
        parser.error("set CARGO_TARGET_DIR to a separate build directory outside the output")
    try:
        os.environ["RUSTUP_AUTO_INSTALL"] = "0"
        require_version("rustc", "1.100.1")
        require_version("wasm-bindgen", "0.2.127")
        with tempfile.TemporaryDirectory(dir=output.parent) as temp:
            work = Path(temp).resolve()
            stage = work / "packages"
            stage.mkdir()
            assemble(work, stage)
            stage.rename(output)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
