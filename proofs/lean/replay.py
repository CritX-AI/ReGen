#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Run the pinned assessment and executable agreement on the local release."""
from pathlib import Path
import os
import shutil
import subprocess
import sys


def main():
    root = Path(__file__).resolve().parent
    environment = os.environ.copy()
    # CritX hosts may unpack the pinned distribution in private runner state
    # without setting a global elan default. Never choose between installations.
    if shutil.which("lake") is None:
        version = (root / "lean-toolchain").read_text().strip().split(":v")[-1]
        directory = Path.home() / ".local/state/critx"
        tools = list(directory.glob(f"white-rabbit-22.*/lean-{version}-*/bin/lake"))
        if len(tools) != 1:
            raise SystemExit(f"Select the Lean {version} distribution on PATH")
        environment["PATH"] = str(tools[0].parent) + os.pathsep + os.environ.get("PATH", "")
    binary = root.parents[1] / "target/release/regen"
    return subprocess.call([sys.executable, root / "check.py", "--regen", binary, *sys.argv[1:]],
                           env=environment)


if __name__ == "__main__":
    sys.exit(main())
