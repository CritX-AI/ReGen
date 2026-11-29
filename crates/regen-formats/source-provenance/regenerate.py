#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Generate format pristine-to-vendor source artifacts; never execute gates.

The unmodified registry archives are pinned in manifest.json (download URL, size,
SHA-256) and not carried in the repository. Materialize them first:
    python3 scripts/materialize_upstream.py --suite crates
With --check nothing is written: the patch and manifest are regenerated in
memory and compared with the recorded ones; a difference exits unsuccessfully.
"""
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import shutil
import subprocess
import sys
import tarfile
import tempfile


def digest(data):
    return hashlib.sha256(data).hexdigest()


def main():
    check = sys.argv[1:] == ["--check"]
    if sys.argv[1:] and not check:
        raise SystemExit("usage: regenerate.py [--check]")
    provenance = Path(__file__).resolve().parent
    repository = provenance.parents[2]
    materialized = Path(os.environ.get("REGEN_UPSTREAM_DIR") or repository / ".regen-upstream")
    vendor = repository / "vendor" / "regen-formats"
    manifest_path = provenance / "manifest.json"
    manifest = json.loads(manifest_path.read_bytes())
    files = []
    with tempfile.TemporaryDirectory(prefix="regen-formats-delta-") as temporary:
        root = Path(temporary)
        original = root / "original"
        instrumented = root / "instrumented"
        original.mkdir()
        instrumented.mkdir()
        for package in manifest["packages"]:
            name = package["name"]
            archive = materialized / package["archive"]
            if not archive.is_file():
                raise SystemExit(f"pinned registry archive is not materialized: {package['archive']}; "
                                 "run python3 scripts/materialize_upstream.py --suite crates")
            if digest(archive.read_bytes()) != package["sha256"]:
                raise ValueError(f"pristine archive binding differs: {name}")
            destination = original / name
            destination.mkdir()
            with tarfile.open(archive, "r:gz") as source:
                for member in source:
                    path = PurePosixPath(member.name)
                    if path.is_absolute() or ".." in path.parts or not path.parts:
                        raise ValueError(f"unsafe pristine member: {member.name}")
                    if path.parts[0] != f"{name}-{package['upstream']}":
                        raise ValueError(f"unexpected pristine prefix: {member.name}")
                    relative = Path(*path.parts[1:])
                    target = destination / relative
                    if member.isdir():
                        target.mkdir(parents=True, exist_ok=True)
                    elif member.isfile():
                        target.parent.mkdir(parents=True, exist_ok=True)
                        with source.extractfile(member) as stream:
                            target.write_bytes(stream.read())
                        target.chmod(member.mode & 0o777)
                    else:
                        raise ValueError(f"nonregular pristine member: {member.name}")
            source_root = vendor / name
            if not source_root.is_dir():
                raise ValueError(f"vendor source is missing: {name}")
            tracked = subprocess.check_output(["git", "ls-files", "-z", "--", "."], cwd=source_root)
            for name_bytes in filter(None, tracked.split(b"\0")):
                relative = Path(os.fsdecode(name_bytes))
                path = source_root / relative
                if path.is_symlink():
                    raise ValueError(f"vendor source link is not admitted: {name}/{relative}")
                if path.is_file():
                    target = instrumented / name / relative
                    target.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copyfile(path, target)
                    shutil.copymode(path, target)
                    files.append({"path": f"{name}/{relative.as_posix()}", "sha256": digest(path.read_bytes())})
        result = subprocess.run(
            ["git", "-c", "core.autocrlf=false", "diff", "--no-index", "--binary", "--no-ext-diff", "--no-textconv", "original", "instrumented"],
            cwd=root, stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=False,
        )
        if result.returncode not in (0, 1):
            raise RuntimeError(result.stderr.decode("utf-8", errors="replace"))
        patch = result.stdout
    manifest["patch"]["sha256"] = digest(patch)
    files.sort(key=lambda item: item["path"])
    binding = b"".join(item["path"].encode("utf-8") + b"\0" + item["sha256"].encode("ascii") + b"\n" for item in files)
    manifest["vendor_tree"] = {
        "files": len(files), "sha256": digest(binding),
        "binding": "SHA256 of sorted UTF-8 package-relative path, NUL, lowercase file SHA256, LF records for tracked files under vendor/regen-formats; reconstruction requires a Git checkout",
        "entries": files,
    }
    text = (json.dumps(manifest, ensure_ascii=False, indent=2) + "\n").encode("utf-8")
    report = {"patch_sha256": digest(patch), "vendor_files": len(files), "vendor_tree_sha256": digest(binding), "manifest_sha256": digest(text), "source_artifact_generation_only": True}
    if check:
        reproduced = (provenance / manifest["patch"]["path"]).read_bytes() == patch and manifest_path.read_bytes() == text
        print(json.dumps({**report, "check": "reproduced" if reproduced else "differs"}, sort_keys=True))
        raise SystemExit(0 if reproduced else 1)
    (provenance / manifest["patch"]["path"]).write_bytes(patch)
    manifest_path.write_bytes(text)
    print(json.dumps(report, sort_keys=True))


if __name__ == "__main__":
    main()
