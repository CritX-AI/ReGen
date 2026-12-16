#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Explicit, persistent, keyed cache of the rustdoc API tree of scripts/documentation.py.

The key is the SHA-256 of a canonical record of every declared input of the
API build: the exact Cargo command (features included), the toolchain
identity (`rustc`, `cargo` and `rustdoc` `-vV` through the same environment),
the environment variables Cargo and rustdoc read (a declared allow-list:
`RUSTDOCFLAGS`, `RUSTFLAGS`, `CARGO_*`, `RUSTC*`, `RUSTDOC*`, `RUSTUP_*`,
`PATH`, `HOME`, `LANG`, `LC_ALL` and the validation guard's build variables),
the Cargo configuration files Cargo reads, files named by `RUSTDOCFLAGS`, the
digests of every file under `crates/`, `vendor/`, `extensions/` and `providers/`, the root
manifests, and the files a literal include, `#[path]` or pest grammar outside
those trees names. A computed include whose path cannot be shown to stay in
the trees makes the inputs undeclared, and the tree is then never cached.

The build directory (`CARGO_BUILD_BUILD_DIR`, the cache's `cargo-build`) is
keyed like any `CARGO_*` variable: rustdoc writes its absolute path into the
source links of build-script-generated code, so a moved cache misses and a
tree equals a cold build only in the same build directory.

Values are keyed by SHA-256 only: RECORD.json and last-key.json hold variable
names, path digests and value digests, never an environment value. Variables
outside the allow-list (per-shell `PWD`, `OLDPWD`, `SHLVL`, `_`, credentials,
anything else) are not inputs and do not change the key.

A stored tree is verified against its record on every read and copied into
NEW output with readback; the cache never hands out or mutates a previous
output.
"""
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import subprocess
import tempfile

from documentation_sources import is_name_link, link_free_tree, tree_entries

# /2: a --no-deps scope runs rustdoc one crate at a time (documentation.rustdoc_one_at_a_time);
# its trees stored under /1 carried timing-dependent cross-crate links and are never reused.
KEY_FORMAT = "regen.documentation-api-key/2"
RECORD_FORMAT = "regen.documentation-api-entry/1"
OUTCOME_FORMAT = "regen.documentation-memo-outcome/1"
INPUT_TREES = ("crates", "vendor", "extensions", "providers")
INPUT_FILES = ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml")
# The environment Cargo and rustdoc read, by exact name or prefix.
ENVIRONMENT_NAMES = ("RUSTDOCFLAGS", "RUSTFLAGS", "PATH", "HOME", "LANG", "LC_ALL",
                     # The validation guard's build variables.
                     "RUST_TEST_THREADS", "RAYON_NUM_THREADS", "TOKIO_WORKER_THREADS",
                     "CMAKE_BUILD_PARALLEL_LEVEL", "MAKEFLAGS")
ENVIRONMENT_PREFIXES = ("CARGO_", "RUSTC", "RUSTDOC", "RUSTUP_")
CHUNK = 65536

LITERAL_INCLUDE = re.compile(r'\binclude(?:_str|_bytes)?!\s*\(\s*"((?:[^"\\]|\\.)*)"\s*\)')
ANY_INCLUDE = re.compile(r'\binclude(?:_str|_bytes)?!\s*\(')
PATH_ATTRIBUTE = re.compile(r'#\[\s*path\s*=\s*"((?:[^"\\]|\\.)*)"\s*\]')
GRAMMAR_ATTRIBUTE = re.compile(r'#\[\s*grammar\s*=\s*"((?:[^"\\]|\\.)*)"\s*\]')
STRING = re.compile(r'"((?:[^"\\]|\\.)*)"')


class Undeclared(RuntimeError):
    """The inputs of the API build cannot be declared completely."""


def binding(path):
    digest = hashlib.sha256()
    size = 0
    with path.open("rb") as stream:
        while chunk := stream.read(CHUNK):
            size += len(chunk)
            digest.update(chunk)
    return {"bytes": size, "sha256": digest.hexdigest()}


def text_digest(text):
    return hashlib.sha256(str(text).encode("utf-8", "surrogateescape")).hexdigest()


def keyed_environment(environment):
    """The allow-listed variables by name, each with the SHA-256 of its value.
    Registry credentials (`*_TOKEN`) are never read by an offline build."""
    return {name: text_digest(value) for name, value in sorted(environment.items())
            if (name in ENVIRONMENT_NAMES or name.startswith(ENVIRONMENT_PREFIXES))
            and not name.endswith("_TOKEN")}


def canonical(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode("utf-8")


def input_tree(base):
    for path, linked in tree_entries(base):
        # The cache keys ordinary symlinks by target text, never by traversal.
        if linked and (path == base or not path.is_symlink()):
            raise Undeclared(f"API input tree contains a linked root or name-surrogate reparse point: {path}")
        yield path, linked


def tree_record(root, name):
    """Digest of every entry below root/name, in path order; a link is its target text."""
    digest = hashlib.sha256()
    count = 0
    for path, linked in sorted(input_tree(root / name), key=lambda entry: entry[0].relative_to(root).as_posix()):
        relative = path.relative_to(root).as_posix()
        if linked:
            item = "link:" + os.readlink(path)
        elif path.is_file():
            item = binding(path)["sha256"]
        else:
            continue
        digest.update(f"{relative}\0{item}\n".encode("utf-8", "surrogateescape"))
        count += 1
    return {"files": count, "sha256": digest.hexdigest()}


def _inside(root, path):
    try:
        relative = path.resolve().relative_to(root.resolve())
    except ValueError:
        return None
    return relative if relative.parts and relative.parts[0] in INPUT_TREES else None


def _crate_root(path, root):
    for parent in path.parents:
        if (parent / "Cargo.toml").is_file():
            return parent
        if parent == root:
            break
    return path.parent


ENVIRONMENT_MACRO = re.compile(r'\benv!\s*\(\s*"([^"]*)"')


def computed_include_leaves(root, source, argument):
    """Whether a computed include argument may name a file outside the trees.
    Only `env!("CARGO_MANIFEST_DIR")` is a known base; any other variable
    (`OUT_DIR` included) is not declared. Without literal fragments there is
    no path to check (a generator's `include_str!(#path)` quotes its caller's)."""
    variables = [name for name in ENVIRONMENT_MACRO.findall(argument)]
    if any(name != "CARGO_MANIFEST_DIR" for name in variables):
        return True
    fragments = [fragment for fragment in STRING.findall(argument) if fragment not in variables]
    joined = "".join(fragments)
    if not joined:
        return False
    if variables:
        target = _crate_root(source, root) / joined.lstrip("/")
    elif joined.startswith("/"):
        target = Path(joined)
    else:
        target = source.parent / joined
    return _inside(root, target) is None


def referenced_files(root):
    """Files outside the trees that sources name literally; Undeclared when a
    non-literal include may leave them."""
    root = root.resolve()
    external = set()
    for tree in INPUT_TREES:
        for source, linked in input_tree(root / tree):
            if source.suffix != ".rs":
                continue
            if linked:
                raise Undeclared(f"API input source is a symlink: {source}")
            if not source.is_file():
                continue
            text = source.read_text(encoding="utf-8", errors="replace")
            names = [(match, source.parent) for match in LITERAL_INCLUDE.findall(text)]
            names += [(match, source.parent) for match in PATH_ATTRIBUTE.findall(text)]
            names += [(match, _crate_root(source, root) / "src") for match in GRAMMAR_ATTRIBUTE.findall(text)]
            literal = {match.start() for match in LITERAL_INCLUDE.finditer(text)}
            for match in ANY_INCLUDE.finditer(text):
                if match.start() in literal:
                    continue
                # A computed argument: the path its literal fragments spell must
                # stay in the trees, resolved from the crate root after
                # CARGO_MANIFEST_DIR and from the source's directory otherwise.
                argument = text[match.end():match.end() + 400].split(";", 1)[0]
                if computed_include_leaves(root, source, argument):
                    raise Undeclared(f"computed include in {source.relative_to(root)} may leave the declared trees")
            for name, base in names:
                if "{" in name:
                    continue
                target = (base / name).resolve()
                if _inside(root, target) is None:
                    try:
                        relative = target.relative_to(root).as_posix()
                    except ValueError as error:
                        raise Undeclared(f"{source.relative_to(root)} names a file outside the source root") from error
                    external.add(relative)
    return sorted(external)


def cargo_configs(root, environment):
    candidates = []
    for directory in (root.resolve(), *root.resolve().parents):
        candidates += [directory / ".cargo" / "config", directory / ".cargo" / "config.toml"]
    home = environment.get("CARGO_HOME") or (str(Path(environment["HOME"]) / ".cargo") if environment.get("HOME") else None)
    if home:
        candidates += [Path(home) / "config", Path(home) / "config.toml"]
    return {text_digest(path): binding(path)["sha256"] for path in candidates if path.is_file()}


def rustdoc_flag_files(root, environment):
    files = {}
    for token in environment.get("RUSTDOCFLAGS", "").split():
        path = Path(token) if os.path.isabs(token) else root / token
        if "/" in token and path.is_file():
            files[text_digest(token)] = binding(path)["sha256"]
    return files


def toolchain_identity(root, toolchain, environment):
    return {tool: subprocess.check_output([tool, f"+{toolchain}", "-vV"], cwd=root, env=environment, encoding="utf-8", timeout=60)
            for tool in ("rustc", "cargo", "rustdoc")}


def key_record(root, toolchain, command, environment):
    """The canonical record of every declared input; raises Undeclared."""
    root = Path(root)
    external = referenced_files(root)
    files = {name: binding(root / name)["sha256"] if (root / name).is_file() else None for name in INPUT_FILES}
    files.update({name: binding(root / name)["sha256"] if (root / name).is_file() else None for name in external})
    return {
        "format": KEY_FORMAT,
        "command": [str(part) for part in command],
        "toolchain": toolchain_identity(root, toolchain, environment),
        "environment": keyed_environment(environment),
        "cargo_configuration": cargo_configs(root, environment),
        "rustdoc_flag_files": rustdoc_flag_files(root, environment),
        "trees": {name: tree_record(root, name) for name in INPUT_TREES},
        "files": files,
    }


def inventory(directory):
    files = {}
    for path in link_free_tree(directory, "cached API trees must not contain symlinks or name-surrogate reparse points"):
        if path.is_file():
            files[path.relative_to(directory).as_posix()] = binding(path)
    return files


def copy_verified(source, destination, expected):
    """Copy exactly the expected files into NEW destination, with readback."""
    destination.mkdir()
    for name, item in expected.items():
        if PurePosixPath(name).is_absolute() or ".." in PurePosixPath(name).parts:
            raise RuntimeError(f"unsafe cached API path: {name}")
        target = destination / name
        target.parent.mkdir(parents=True, exist_ok=True)
        with (source / name).open("rb") as original, target.open("xb") as output:
            shutil.copyfileobj(original, output, CHUNK)
        if binding(target) != item:
            raise RuntimeError(f"copied API bytes differ: {name}")
    if inventory(destination) != expected:
        raise RuntimeError("copied API inventory differs")


class ApiCache:
    """Stored API trees under one explicitly selected directory."""

    def __init__(self, directory):
        directory = Path(directory)
        if is_name_link(directory) or (directory.exists() and not directory.is_dir()):
            raise RuntimeError(f"the API cache must be a real directory: {directory}")
        directory.mkdir(parents=True, exist_ok=True)
        self.root = directory.resolve()
        (self.root / "entries").mkdir(exist_ok=True)

    @property
    def build_dir(self):
        return self.root / "cargo-build"

    def entry(self, key):
        if not re.fullmatch(r"[0-9a-f]{64}", key):
            raise RuntimeError("invalid API cache key")
        return self.root / "entries" / key

    def lookup(self, key, record):
        """The verified stored tree for key, or None and why."""
        entry = self.entry(key)
        if not entry.exists():
            return None, "no_entry"
        try:
            stored = json.loads((entry / "RECORD.json").read_text(encoding="utf-8"))
            if stored.get("format") != RECORD_FORMAT or stored.get("key_sha256") != key \
                    or canonical(stored.get("key")) != canonical(record) or hashlib.sha256(canonical(stored["key"])).hexdigest() != key:
                return None, "entry_unverified"
            if inventory(entry / "doc") != stored["files"]:
                return None, "entry_unverified"
        except (OSError, ValueError, KeyError, RuntimeError):
            return None, "entry_unverified"
        return (entry / "doc", stored["files"]), "verified_entry"

    def store(self, key, record, doc):
        files = inventory(doc)
        staging = Path(tempfile.mkdtemp(prefix=".entry-", dir=self.root / "entries"))
        try:
            copy_verified(doc, staging / "doc", files)
            with (staging / "RECORD.json").open("x", encoding="utf-8") as stream:
                json.dump({"format": RECORD_FORMAT, "key_sha256": key, "key": record, "files": files}, stream, sort_keys=True)
            target = self.entry(key)
            if target.exists():
                shutil.rmtree(target)
            staging.rename(target)
        except BaseException:
            shutil.rmtree(staging, ignore_errors=True)
            raise
        return target / "doc", files

    def changed_since_last(self, record):
        path = self.root / "last-key.json"
        try:
            previous = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            previous = None
        changed = sorted(name for name in set(record) | set(previous or {}) if (previous or {}).get(name) != record.get(name)) if previous else []
        temporary = path.with_suffix(".tmp")
        temporary.write_bytes(canonical(record))
        temporary.replace(path)
        return changed


def api(cache, *, root, toolchain, command, environment, run, target_dir, destination):
    """Produce the API tree of `command` in NEW `destination` and return the outcome record.

    `command` names `target_dir` as its fresh final directory; `run(command,
    environment)` runs Cargo. On a miss Cargo keeps its intermediates in the
    cache's build directory; the final tree is always the one this command
    wrote (or a verified copy of it), never a stale earlier tree."""
    cache = ApiCache(cache)
    environment = dict(environment)
    environment["CARGO_BUILD_BUILD_DIR"] = str(cache.build_dir)
    # The fresh final directory is a per-run location, not an input.
    keyed = ["<fresh-build-directory>" if str(part) == str(target_dir) else part for part in command]
    try:
        record = key_record(root, toolchain, keyed, environment)
    except Undeclared:
        run(command, environment=environment)
        copy_verified(Path(target_dir) / "doc", destination, inventory(Path(target_dir) / "doc"))
        return {"format": OUTCOME_FORMAT, "node": "api", "outcome": "recreated", "key_sha256": None,
                "reason": "inputs_undeclared", "changed": [], "stored": False}
    key = hashlib.sha256(canonical(record)).hexdigest()
    changed = cache.changed_since_last(record)
    found, reason = cache.lookup(key, record)
    if found is not None:
        copy_verified(found[0], destination, found[1])
        return {"format": OUTCOME_FORMAT, "node": "api", "outcome": "reused", "key_sha256": key,
                "reason": reason, "changed": [], "stored": False}
    run(command, environment=environment)
    stored, files = cache.store(key, record, Path(target_dir) / "doc")
    copy_verified(stored, destination, files)
    return {"format": OUTCOME_FORMAT, "node": "api", "outcome": "recreated", "key_sha256": key,
            "reason": reason, "changed": changed, "stored": True}
