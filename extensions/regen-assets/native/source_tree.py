# SPDX-License-Identifier: Apache-2.0
"""Exact source archive custody; links are metadata, never implicit byte reads."""
from collections import deque
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import shutil
import stat
import tarfile

FORMAT = "regen.original-implementation-source/2"
MAX_FILES = 100000
MAX_BYTES = 2 * 1024 * 1024 * 1024
MAX_FILE = 256 * 1024 * 1024


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def relative(value):
    if not isinstance(value, str) or not value or "\\" in value or "\0" in value:
        raise ValueError("invalid source member path")
    path = PurePosixPath(value)
    if not path.parts or path.is_absolute() or path.as_posix() != value or any(part in {".", ".."} for part in path.parts):
        raise ValueError("noncanonical source member path")
    return path


def validate_links(directories, files, links):
    known = set(directories) | set(files) | set(links)
    for name in known:
        for parent in relative(name).parents:
            if parent.as_posix() in links:
                raise ValueError("source entry beneath a link parent")
    for target in links.values():
        if (not isinstance(target, str) or not target or target.startswith("/")
                or "\\" in target or "\0" in target or len(target.encode()) > 4096):
            raise ValueError("invalid source link target")
    for name, target in links.items():
        stack = list(relative(name).parent.parts)
        queue = deque(target.split("/"))
        expansions = 0
        seen = set()
        while queue:
            part = queue.popleft()
            if part in {"", "."}:
                continue
            if part == "..":
                if not stack:
                    raise ValueError("source link escapes its selected root")
                stack.pop()
                continue
            stack.append(part)
            current = "/".join(stack)
            if current in links:
                state = (current, tuple(queue))
                expansions += 1
                if state in seen or expansions > 40:
                    raise ValueError("cyclic or excessive source link chain")
                seen.add(state)
                stack.pop()
                nested = links[current]
                queue.extendleft(reversed(nested.split("/")))
            elif queue and current not in directories:
                raise ValueError("source link traverses missing or nondirectory component")
        # A final missing member is a retained dangling link, never fabricated.


def archive_receipt(archive, prefix):
    archive = Path(archive)
    if not archive.is_absolute() or archive.resolve() != archive or archive.is_symlink() or not archive.is_file():
        raise ValueError("canonical regular original archive required")
    relative(prefix)
    if "/" in prefix:
        raise ValueError("one exact archive root required")
    directories, files, links, seen = {}, {}, {}, set()
    total = 0
    with tarfile.open(archive, "r:gz") as source:
        for member in source:
            member_name = member.name[:-1] if member.isdir() and member.name.endswith("/") else member.name
            path = relative(member_name)
            if path.parts[0] != prefix:
                raise ValueError("archive member outside selected source root")
            name = PurePosixPath(*path.parts[1:]).as_posix()
            if name in seen:
                raise ValueError("duplicate source archive member")
            seen.add(name)
            if len(seen) > MAX_FILES or member.mode & 0o6000:
                raise ValueError("source archive population or privilege mode")
            if name == ".":
                if not member.isdir():
                    raise ValueError("source archive root must be a directory")
                continue
            relative(name)
            if member.isdir():
                directories[name] = member.mode & 0o755
            elif member.isfile():
                total += member.size
                if member.size < 0 or member.size > MAX_FILE or total > MAX_BYTES:
                    raise ValueError("source archive byte bound")
                with source.extractfile(member) as stream:
                    checksum = hashlib.file_digest(stream, "sha256").hexdigest()
                files[name] = {"path": name, "bytes": member.size, "sha256": checksum, "mode": member.mode & 0o755}
            elif member.issym():
                links[name] = member.linkname
            else:
                raise ValueError("hardlinks and special source members are unsupported")
    for name in list(directories) + list(files) + list(links):
        for parent in relative(name).parents:
            value = parent.as_posix()
            if value != ".":
                if value in files or value in links:
                    raise ValueError("source member has a nondirectory parent")
                directories.setdefault(value, 0o755)
    if set(files) & set(links) or set(directories) & (set(files) | set(links)):
        raise ValueError("conflicting source archive member types")
    validate_links(directories, files, links)
    return {"format": FORMAT,
            "source_archive": {"path": str(archive), "bytes": archive.stat().st_size, "sha256": digest(archive), "root": prefix},
            "directories": [{"path": name, "mode": mode} for name, mode in sorted(directories.items())],
            "files": [files[name] for name in sorted(files)],
            "links": [{"path": name, "target": target} for name, target in sorted(links.items())]}


def load_receipt(path):
    def unique(items):
        value = {}
        for key, item in items:
            if key in value:
                raise ValueError("duplicate source receipt key")
            value[key] = item
        return value
    path = Path(path)
    if path.is_symlink() or not path.is_file() or path.stat().st_size > 64 * 1024 * 1024:
        raise ValueError("bounded regular source receipt required")
    value = json.loads(path.read_text(), object_pairs_hook=unique)
    if set(value) != {"format", "source_archive", "directories", "files", "links"} or value["format"] != FORMAT:
        raise ValueError("exact original implementation-source /2 receipt required")
    binding = value["source_archive"]
    if set(binding) != {"path", "bytes", "sha256", "root"}:
        raise ValueError("closed original archive binding required")
    actual = archive_receipt(Path(binding["path"]), binding["root"])
    if json.dumps(actual, sort_keys=True) != json.dumps(value, sort_keys=True):
        raise ValueError("source receipt differs from complete original archive")
    return value


def verify_tree(root, receipt):
    root = Path(root)
    if not root.is_absolute() or root.resolve() != root or root.is_symlink() or not root.is_dir():
        raise ValueError("canonical original source directory required")
    directories, files, links = {}, {}, {}
    def traversal_error(error):
        raise error
    for parent, dirs, names in os.walk(root, followlinks=False, onerror=traversal_error):
        for name in dirs + names:
            path = Path(parent) / name
            relative_path = path.relative_to(root).as_posix()
            metadata = path.lstat()
            if stat.S_ISLNK(metadata.st_mode):
                links[relative_path] = {"path": relative_path, "target": os.readlink(path)}
            elif stat.S_ISDIR(metadata.st_mode):
                directories[relative_path] = {"path": relative_path, "mode": stat.S_IMODE(metadata.st_mode)}
            elif stat.S_ISREG(metadata.st_mode):
                if metadata.st_nlink != 1:
                    raise ValueError("hardlinked file in source snapshot")
                files[relative_path] = {"path": relative_path, "bytes": metadata.st_size, "sha256": digest(path), "mode": stat.S_IMODE(metadata.st_mode)}
            else:
                raise ValueError("special file in source snapshot")
    for key, actual in (("directories", directories), ("files", files), ("links", links)):
        if [actual[name] for name in sorted(actual)] != receipt[key]:
            raise ValueError("source tree population/content differs: " + key)


def materialize(archive, prefix, destination):
    receipt = archive_receipt(archive, prefix)
    destination = Path(destination)
    if not destination.is_absolute() or destination.parent.resolve() != destination.parent or destination.exists() or destination.is_symlink():
        raise ValueError("new canonical source destination required")
    parent = destination.parent.stat()
    if parent.st_uid != os.getuid() or stat.S_IMODE(parent.st_mode) != 0o700:
        raise ValueError("private current-owner source parent required")
    destination.mkdir(mode=0o700)
    for row in sorted(receipt["directories"], key=lambda row: (len(PurePosixPath(row["path"]).parts), row["path"])):
        target = destination / row["path"]
        target.mkdir(mode=0o700)
    selected = {row["path"]: row for row in receipt["files"]}
    with tarfile.open(archive, "r:gz") as source:
        for member in source:
            if member.isfile():
                name = PurePosixPath(*PurePosixPath(member.name).parts[1:]).as_posix()
                target = destination / name
                with source.extractfile(member) as stream, target.open("xb") as output:
                    shutil.copyfileobj(stream, output, 65536)
                target.chmod(selected[name]["mode"])
    for row in receipt["links"]:
        os.symlink(row["target"], destination / row["path"])
    for row in sorted(receipt["directories"], key=lambda row: len(PurePosixPath(row["path"]).parts), reverse=True):
        (destination / row["path"]).chmod(row["mode"])
    verify_tree(destination, receipt)
    return receipt

def private_root(root):
    root = Path(root)
    if not root.is_absolute() or root.resolve() != root or root.is_symlink():
        raise ValueError("canonical private source root required")
    metadata = root.stat()
    if (not stat.S_ISDIR(metadata.st_mode) or metadata.st_uid != os.getuid()
            or stat.S_IMODE(metadata.st_mode) != 0o700):
        raise ValueError("private current-owner source root required")
    return root



def regular_file(root, name):
    root = private_root(root)
    parts = relative(name).parts
    current = root
    for index, part in enumerate(parts):
        current /= part
        metadata = current.lstat()
        if stat.S_ISLNK(metadata.st_mode) or (index + 1 < len(parts) and not stat.S_ISDIR(metadata.st_mode)):
            raise ValueError("selected source path traverses a link/nondirectory")
    if not stat.S_ISREG(metadata.st_mode) or metadata.st_nlink != 1:
        raise ValueError("selected source is not a regular file")
    return current


def new_file(root, name):
    root = private_root(root)
    parts = relative(name).parts
    current = root
    for part in parts[:-1]:
        current /= part
        if not current.exists() and not current.is_symlink():
            current.mkdir(mode=0o755)
        metadata = current.lstat()
        if not stat.S_ISDIR(metadata.st_mode) or stat.S_ISLNK(metadata.st_mode):
            raise ValueError("adapter destination traverses a link/nondirectory")
    target = current / parts[-1]
    if target.exists() or target.is_symlink():
        raise ValueError("adapter destination already exists")
    return target


def main():
    import argparse
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", required=True, type=Path)
    parser.add_argument("--root", required=True)
    parser.add_argument("--destination", required=True, type=Path)
    parser.add_argument("--receipt", required=True, type=Path)
    args = parser.parse_args()
    receipt_path = new_file(private_root(args.receipt.parent), args.receipt.name)
    receipt = materialize(args.archive, args.root, args.destination)
    descriptor = os.open(receipt_path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(descriptor, "w") as output:
        json.dump(receipt, output, sort_keys=True, indent=2)
        output.write("\n")


if __name__ == "__main__":
    main()
