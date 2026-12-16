# SPDX-License-Identifier: Apache-2.0
"""Portable paths and artwork selected for documentation source archives."""
from pathlib import PurePosixPath
import stat

# Windows IsReparseTagNameSurrogate: the entry redirects lookup to another name.
NAME_SURROGATE = 0x20000000


def is_name_link(path):
    """Inspect the entry itself, including Windows junctions and other redirects."""
    try:
        info = path.lstat()
    except (FileNotFoundError, NotADirectoryError):
        return False
    return stat.S_ISLNK(info.st_mode) or bool(getattr(info, "st_reparse_tag", 0) & NAME_SURROGATE)


def reject_link_components(root, path, message):
    """Check a named path from its root outwards, before resolving it."""
    current = root
    for part in path.relative_to(root).parts:
        current /= part
        if is_name_link(current):
            raise RuntimeError(f"{message}: {current}")


def tree_entries(root, *, skip=None):
    """Yield (path, is_link) in path order, never enumerating a linked directory."""
    pending = [root]
    while pending:
        path = pending.pop()
        if skip is not None and skip(path):
            continue
        linked = is_name_link(path)
        if path != root or linked:
            yield path, linked
        if not linked and path.is_dir():
            pending.extend(sorted(path.iterdir(), key=lambda entry: entry.name, reverse=True))


def link_free_tree(root, message, *, skip=None):
    for path, linked in tree_entries(root, skip=skip):
        if linked:
            raise RuntimeError(f"{message}: {path}")
        yield path


FORBIDDEN = {".git", ".hg", ".svn", ".dd-12", ".regen-dev", ".regen-stage", ".regen-previous", ".regen-upstream", ".regen-engines",
             "__pycache__", "target", "dist", "review", "node_modules", "private", "release-artifacts",
             ".ssh", ".aws", ".netrc", ".npmrc", ".pypirc", ".git-credentials", "credentials", "credentials.toml"}

BRAND_FILES = (
    "regen-v3-rendezvous.svg", "regen-v3-rendezvous-light.svg",
    "regen-v3-logo.svg", "regen-v3-logo-light.svg",
    "regen-v3-compact.svg", "regen-v3-compact-light.svg", "regen-v3-mono.svg",
)

def public_path(name):
    if not isinstance(name, str) or len(name) > 1024 or name.count("/") >= 32:
        raise RuntimeError("candidate path exceeds spelling or depth bound")
    try:
        if len(name.encode("utf-8")) > 1024 or any(len(part.encode("utf-8")) > 255 for part in name.split("/")):
            raise RuntimeError("candidate path exceeds portable byte bounds")
    except UnicodeError as error:
        raise RuntimeError("candidate path is not valid UTF-8") from error
    path = PurePosixPath(name)
    if (not path.parts or path.is_absolute() or path.as_posix() != name or "\\" in name
            or any(c in name for c in ':*?[]!<>"|') or any(ord(c) < 32 for c in name)):
        raise RuntimeError(f"non-portable candidate path: {name}")
    for part in path.parts:
        folded = part.casefold()
        if part in {".", ".."} or folded.startswith(".env") or folded in FORBIDDEN:
            raise RuntimeError(f"private, generated, or cache path in source inventory: {name}")
    devices = {"con", "prn", "aux", "nul", *(f"com{i}" for i in range(1, 10)), *(f"lpt{i}" for i in range(1, 10))}
    if any(part.endswith((" ", ".")) or part.split(".")[0].casefold() in devices for part in path.parts):
        raise RuntimeError(f"non-portable Windows candidate path: {name}")
    return path


