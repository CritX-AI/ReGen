#!/usr/bin/env python3
"""Install/run an exact staged native workspace gate, never a remote publication.

The repository hook is .githooks/pre-commit. This optional script checks the
staged tree on the current platform; running it does not prepare a release.

Requires preinstalled pinned Rust/Cargo and a populated locked dependency cache.
Only the current native platform is checked.
"""

import argparse
import json
import os
import platform
from pathlib import Path, PurePosixPath
import shutil
import subprocess
import sys
import tempfile
import tomllib

HOOK = '''#!/bin/sh
# ReGen staged-source CI gate; installed by scripts/pre_commit.py.
set -eu
case "$(git symbolic-ref --quiet --short HEAD || true)" in
    main) ;;
    *) exit 0 ;;
esac
PATH="$(git rev-parse --path-format=absolute --git-path regen-hook-tools/bin):$PATH"
export PATH
exec python3 -c 'import subprocess, sys; tree = subprocess.check_output(["git", "write-tree"], text=True).strip(); source = subprocess.check_output(["git", "show", tree + ":scripts/pre_commit.py"]); sys.argv = ["scripts/pre_commit.py", "--tree", tree]; exec(compile(source, "scripts/pre_commit.py", "exec"), {"__name__": "__main__", "__file__": "scripts/pre_commit.py"})'
'''


def git(root, *args):
    return subprocess.check_output(["git", *args], cwd=root)


def export_tree(root, tree, destination):
    """Read blobs directly: checkout filters and export-ignore cannot change the test input."""
    records = git(root, "ls-tree", "-r", "-z", "--full-tree", tree).split(b"\0")
    validated = []
    for record in filter(None, records):
        metadata, raw_name = record.split(b"\t", 1)
        mode, kind, blob = metadata.decode("ascii").split()
        name = raw_name.decode("utf-8")
        path = PurePosixPath(name)
        if mode not in {"100644", "100755"} or kind != "blob":
            raise RuntimeError(f"staged symlink or submodule is not a self-contained input: {name}")
        if path.is_absolute() or path.as_posix() != name or any(part in {"..", ".git"} for part in path.parts) or "\\" in name:
            raise RuntimeError(f"unsafe staged path: {name}")
        if any(part.casefold() in {
            ".hg", ".svn", ".ssh", ".aws", ".netrc", ".npmrc", ".pypirc", ".git-credentials", "credentials.toml",
            "target", "dist", "node_modules", ".regen-dev", ".regen-stage", ".regen-previous", ".regen-upstream", ".regen-engines",
        } or part.casefold().startswith(".env") for part in path.parts):
            raise RuntimeError(f"version control, credentials, build output or local runtime material in staged source: {name}")
        validated.append((name, mode, blob))
    for name, mode, blob in validated:
        output = destination / name
        output.parent.mkdir(parents=True, exist_ok=True)
        output.write_bytes(git(root, "cat-file", "blob", blob))
        output.chmod(int(mode, 8) & 0o777)


def require_same_index(root, tree):
    if git(root, "write-tree").decode().strip() != tree:
        raise RuntimeError("staged files changed during verification; stage the intended changes and retry")


def prerequisites():
    for command in ("cargo", "rustc"):
        if not shutil.which(command):
            raise RuntimeError(f"missing {command}; install the pinned toolchain separately")


def verify(source, root, cache):
    environment = {key: value for key, value in os.environ.items()
                   if not key.startswith("GIT_") and not any(word in key.upper()
                   for word in ("TOKEN", "SECRET", "PASSWORD", "CREDENTIAL", "AUTH"))}
    environment["CARGO_TARGET_DIR"] = str(cache)
    toolchain = tomllib.loads((source / "rust-toolchain.toml").read_text())["toolchain"]["channel"]
    cargo = ["cargo", f"+{toolchain}"]

    def run(*command, cwd=source):
        subprocess.run(list(map(str, command)), cwd=cwd, env=environment, check=True, timeout=3600)

    run(*cargo, "fmt", "--all", "--", "--check")
    if sys.platform == "linux" and platform.machine() == "x86_64":
        # Clippy reads the staged snapshot; Git reads its base from the checkout.
        run(sys.executable, source / "ci/lint-sites.py", "--base", "HEAD", cwd=root)
    else:
        print("Lint sites not checked: the record covers Linux x86_64.")
    run(*cargo, "build", "-p", "regen-cli", "--locked", "--offline")
    binary = cache / "debug" / ("regen.exe" if os.name == "nt" else "regen")
    run(sys.executable, "scripts/native_ci.py", "smoke", "--binary", binary, "--profile", "default")
    environment["REGEN_BIN"] = str(binary)
    run(sys.executable, "-m", "unittest", "discover", "-s", "scripts", "-p", "test_*.py")
    run(*cargo, "test", "--workspace", "--all-targets", "--offline", "--locked")
    run(*cargo, "test", "--doc", "--workspace", "--offline", "--locked")


def install(root):
    configured = subprocess.run(["git", "config", "--get", "core.hooksPath"], cwd=root, stdout=subprocess.PIPE, check=False)
    if configured.returncode != 1:
        raise RuntimeError("core.hooksPath is configured or unreadable; refusing to replace a shared hook setup")
    path = Path(git(root, "rev-parse", "--path-format=absolute", "--git-path", "hooks/pre-commit").decode().strip())
    # An earlier version of this gate (same marker line) is replaced; any other hook is preserved.
    ours = path.exists() and not path.is_symlink() and HOOK.splitlines()[1] in path.read_text().splitlines()[:2]
    if path.is_symlink() or (path.exists() and not ours):
        raise RuntimeError(f"existing pre-commit hook preserved: {path}")
    path.parent.mkdir(parents=True, exist_ok=True)
    if not path.exists() or path.read_text() != HOOK:
        with path.open("w", encoding="utf-8", newline="\n") as output:
            output.write(HOOK)
    path.chmod(0o755)
    print(f"Installed staged-source CI gate: {path}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--install", action="store_true")
    parser.add_argument("--tree", help="Frozen staged tree supplied by the installed hook")
    args = parser.parse_args()
    root = Path(git(Path.cwd(), "rev-parse", "--show-toplevel").decode().strip())
    prerequisites()
    if args.install:
        install(root)
        return
    tree = args.tree or git(root, "write-tree").decode().strip()
    require_same_index(root, tree)
    cache = Path(git(root, "rev-parse", "--path-format=absolute", "--git-path", "regen-pre-commit-target").decode().strip())
    with tempfile.TemporaryDirectory(prefix="regen-pre-commit-") as temporary:
        work = Path(temporary)
        source = work / "source"
        source.mkdir()
        export_tree(root, tree, source)
        import json
        (source / "STAGED-SOURCE.json").write_text(json.dumps({
            "base_commit": git(root, "rev-parse", "HEAD").decode().strip(), "tree": tree
        }), encoding="utf-8")
        verify(source, root, cache)
    require_same_index(root, tree)
    print(f"Local native CI checks passed for staged tree {tree}. Hosted CI runs only after push.")


if __name__ == "__main__":
    try:
        main()
    except (RuntimeError, OSError, subprocess.CalledProcessError) as error:
        print(f"Pre-commit blocked: {error}", file=sys.stderr)
        sys.exit(1)
