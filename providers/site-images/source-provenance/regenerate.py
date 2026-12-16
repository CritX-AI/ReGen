#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Reproduce the exact site image codec trees from pinned registry archives.

Materialize the archives with `python3 scripts/materialize_upstream.py --suite crates`.
Use --check to verify the local file and patch digests without writing. When
the crates directory is present (or REGEN_UPSTREAM_DIR is set), --check also
reconstructs the deltas from the pristine archives.

Without --check, the archives are required. Only the patches and derived
manifest fields are updated; archive pins and omission lists stay fixed.
"""
import argparse
import difflib
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import tarfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
VENDOR = ROOT / "vendor" / "site-images"
MANIFEST = HERE / "manifest.json"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def shipped_files(archive, root):
    files = {}
    with tarfile.open(archive, "r:gz") as source:
        for member in source:
            path = PurePosixPath(member.name)
            if path.parts[:1] != (root,) or ".." in path.parts:
                raise ValueError(f"unexpected archive path: {archive.name}/{member.name}")
            if member.isdir():
                continue
            relative = path.relative_to(root).as_posix()
            if not member.isfile() or relative == "." or relative in files:
                raise ValueError(f"unexpected archive member: {archive.name}/{member.name}")
            with source.extractfile(member) as stream:
                files[relative] = stream.read()
    return files


def vendored_files(root):
    files = {}
    for path in root.rglob("*"):
        if path.is_symlink():
            raise ValueError(f"vendored source is a link: {path}")
        if not path.is_dir():
            files[path.relative_to(root).as_posix()] = path.read_bytes()
    return files


def source_delta(root, original, local):
    patch = bytearray()
    for path in sorted(original):
        before, after = original[path], local[path]
        if before == after:
            continue
        filename = f"{root}/{path}".encode()
        for line in difflib.diff_bytes(
            difflib.unified_diff, before.splitlines(keepends=True), after.splitlines(keepends=True),
            b"a/" + filename, b"b/" + filename,
        ):
            patch.extend(line)
            if not line.endswith(b"\n"):
                patch.extend(b"\n\\ No newline at end of file\n")
    return bytes(patch)


def tree_binding(files):
    return b"".join(f"{name}\0{sha256}\n".encode() for name, sha256 in files)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    check = parser.parse_args().check
    recorded = MANIFEST.read_bytes()
    manifest = json.loads(recorded)
    roots = {f"{p['name']}-{p['upstream']}" for p in manifest["packages"]}
    if {p.name for p in VENDOR.iterdir() if p.is_dir()} != roots:
        raise ValueError("vendored package directories differ from the provenance manifest")
    if any(VENDOR.glob("*.crate")):
        raise ValueError("registry archives belong outside the vendor directory")
    upstream = os.environ.get("REGEN_UPSTREAM_DIR")
    materialized = Path(upstream) if upstream else ROOT / ".regen-upstream"
    reconstruct = not check or bool(upstream) or (materialized / "crates").exists()
    entries = []
    for package in manifest["packages"]:
        root = f"{package['name']}-{package['upstream']}"
        if (VENDOR / root).is_symlink():
            raise ValueError(f"vendored package is a link: {root}")
        local = vendored_files(VENDOR / root)
        fork = package["patch"]
        path = HERE / fork["path"]
        if reconstruct:
            archive = materialized / package["archive"]
            if not archive.is_file():
                raise ValueError(f"pinned registry archive is not materialized: {archive}; "
                                 "run python3 scripts/materialize_upstream.py --suite crates")
            data = archive.read_bytes()
            if len(data) != package["bytes"] or digest(data) != package["sha256"]:
                raise ValueError(f"upstream archive binding differs: {archive.name}")
            original = shipped_files(archive, root)
            for name in package["omitted"]:
                del original[name]
            if original.keys() != local.keys():
                raise ValueError(f"vendored file set differs: {root}: {sorted(original.keys() ^ local.keys())}")
            patch = source_delta(root, original, local)
            if check and path.read_bytes() != patch:
                raise ValueError(f"vendored patch differs: {root}")
            if not check:
                path.write_bytes(patch)
        else:
            patch = path.read_bytes()
        sha256 = digest(patch)
        if check and sha256 != fork["sha256"]:
            raise ValueError(f"vendored patch digest differs: {root}")
        fork["sha256"] = sha256
        files = [(name, digest(data)) for name, data in sorted(local.items())]
        fork["tree_sha256"] = digest(tree_binding(files))
        entries.extend((f"{root}/{name}", sha256) for name, sha256 in files)
    entries.sort()
    tree = manifest["vendor_tree"]
    tree["files"] = len(entries)
    tree["sha256"] = digest(tree_binding(entries))
    tree["entries"] = [{"path": name, "sha256": sha256} for name, sha256 in entries]
    reproduced = (json.dumps(manifest, indent=2) + "\n").encode()
    if check:
        if recorded != reproduced:
            raise ValueError("vendored file digests differ from the provenance manifest")
        basis = "pinned archives and local file digests" if reconstruct else "local file and patch digests only"
        print(f"Verified {len(roots)} vendored codec trees against {basis}")
    else:
        MANIFEST.write_bytes(reproduced)


if __name__ == "__main__":
    main()
