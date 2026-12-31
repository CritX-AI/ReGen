#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Run the pinned assessment and executable agreement on the local release."""
from pathlib import Path
import os
import shutil
import subprocess
import sys
import tempfile


def executable(path):
    return path.is_file() and os.access(path, os.X_OK)


def main():
    root = Path(__file__).resolve().parent
    binary = root.parents[1] / "target/release/regen"

    def replay(bin_dir=None):
        environment = os.environ.copy()
        if bin_dir is not None:
            environment["PATH"] = str(bin_dir) + os.pathsep + environment.get("PATH", os.defpath)
        return subprocess.call([sys.executable, root / "check.py", "--regen", binary, *sys.argv[1:]],
                               env=environment)

    raw_override = os.environ.get("LAKE_BIN", "").strip()
    if raw_override:
        override = Path(raw_override).expanduser().absolute()
        if not executable(override):
            raise SystemExit(f"LAKE_BIN is not an executable file: {override}")
        if override.name == "lake":
            return replay(override.parent)
        # check.py invokes "lake" by name, even for a versioned executable.
        with tempfile.TemporaryDirectory(prefix="regen-lake-") as directory:
            (Path(directory) / "lake").symlink_to(override)
            return replay(f"{directory}{os.pathsep}{override.parent}")
    if shutil.which("lake") is not None:
        return replay()

    # Never choose between multiple installations of the pinned distribution.
    version = (root / "lean-toolchain").read_text(encoding="utf-8").strip().split(":v")[-1]
    toolchains = Path.home() / ".elan" / "toolchains"
    tools = [
        candidate
        for candidate in sorted(toolchains.glob(f"*{version}*/bin/lake"))
        if executable(candidate)
    ]
    if len(tools) != 1:
        raise SystemExit(f"Select the Lean {version} distribution with LAKE_BIN or on PATH")
    return replay(tools[0].parent)


if __name__ == "__main__":
    sys.exit(main())
