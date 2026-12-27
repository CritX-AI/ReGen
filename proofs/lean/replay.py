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

    override = Path(os.environ.get("LAKE_BIN", "")).absolute()
    if executable(override):
        if override.name == "lake":
            return replay(override.parent)
        # check.py invokes "lake" by name, even for a versioned executable.
        with tempfile.TemporaryDirectory(prefix="regen-lake-") as directory:
            (Path(directory) / "lake").symlink_to(override)
            return replay(directory)
    if shutil.which("lake") is not None:
        return replay()

    # Never choose between multiple installations of the pinned distribution.
    version = (root / "lean-toolchain").read_text().strip().split(":v")[-1]
    directory = Path.home() / ".local/state/critx"
    tools = sorted(directory.glob(f"*/lean-{version}-*/bin/lake"))
    if len(tools) != 1 or not executable(tools[0]):
        raise SystemExit(f"Select the Lean {version} distribution with LAKE_BIN or on PATH")
    return replay(tools[0].parent)


if __name__ == "__main__":
    sys.exit(main())
