#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Build NEW offline ReGen docs; require owned destinations and bootstrap-free native producers."""
import argparse
import concurrent.futures
from contextlib import closing, contextmanager
from contextvars import ContextVar
import gzip
import hashlib
from html import unescape
import io
from html.parser import HTMLParser
from itertools import islice
import json
import multiprocessing
import os
import posixpath
from pathlib import Path, PurePosixPath
import queue
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import threading
from types import SimpleNamespace
import tomllib
from urllib.parse import unquote, urlsplit

import documentation_cache
from documentation_notices import TOOLCHAIN, collect_licenses
from documentation_sources import BRAND_FILES, FORBIDDEN, is_name_link, link_free_tree, public_path, reject_link_components

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_GUIDE_OUTPUT = ROOT / "target/guide"
MAX_FILES = 65536
MAX_FILE = 64 * 1024 * 1024
MAX_TOTAL = 1024 * 1024 * 1024
MAX_SOURCE = 256 * 1024 * 1024
SOURCE_DIRS = ("assets/readme", "assets/screenshots", "libraries", "crates", "extensions", "providers/site-images", "tests/regen-allocation-tests", "docs", "examples", "vendor", "licenses", "skills", "scripts", ".github", "proofs/lean/assessment")
SOURCE_FILES = ("regen.project.json", "assurance-case.json", "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "README.md", "CHANGELOG.md", "LICENSE", "NOTICE", "SECURITY.md", "CONTRIBUTING.md", ".gitignore") + tuple(f"assets/brand/{name}" for name in BRAND_FILES)
# Sn62 cites the public starter exercise, not the rest of the CI workspace.
SOURCE_FILES += ("ci/starters.py",)
# Retain the cited TSV campaign inputs without copying builds or run output.
SOURCE_FILES += ("proof-tools.toml", "fuzz/Cargo.toml", "fuzz/Cargo.lock", "fuzz/run.py",
                 "fuzz/src/lib.rs", "fuzz/src/bin/tsv.rs")
SOURCE_DIRS += ("fuzz/corpus/tsv",)
# Include the replay inputs, never the local Lake cache or run receipts.
SOURCE_FILES += tuple(f"proofs/lean/{name}" for name in (
    "Release22.lean", "Observe.lean", "check.py", "replay.py", "lean-toolchain",
    "assessment.sha256", "lakefile.toml", "lake-manifest.json", "stack.json",
))
EXCLUDED = FORBIDDEN
CASE_SENSITIVE_OUTPUT = ContextVar("case_sensitive_documentation_output", default=False)
CASE_SOURCE = "assurance-case.json"


def run(arguments, *, environment):
    subprocess.run(arguments, cwd=ROOT, check=True, timeout=1800, env=environment)


def producer_environment():
    environment = os.environ.copy()
    if "RUSTC_BOOTSTRAP" in environment:
        raise RuntimeError("inherited RUSTC_BOOTSTRAP is forbidden for native documentation producers")
    environment.pop("CARGO_ENCODED_RUSTDOCFLAGS", None)
    environment["RUSTDOCFLAGS"] = "--default-theme dark"
    return environment


def guide_binary(explicit, environment):
    selected = explicit or environment.get("REGEN_BIN")
    if selected:
        return str(Path(selected).absolute())
    target = Path(environment.get("CARGO_TARGET_DIR", "").strip() or ROOT / "target")
    for profile in ("debug", "release"):
        binary = target / profile / ("regen.exe" if os.name == "nt" else "regen")
        if binary.is_file():
            return str(binary.absolute())
    installed = shutil.which("regen")
    if installed:
        return installed
    raise RuntimeError("Supply --regen-binary PATH or build regen-cli in this workspace")


@contextmanager
def output_path_policy(parent, case_sensitive=False):
    """Scope exact-case output admission to an explicit, exercised filesystem."""
    if case_sensitive:
        with tempfile.TemporaryDirectory(prefix=".regen-case-probe-", dir=parent) as probe:
            first, second = Path(probe) / "Case", Path(probe) / "case"
            first.write_bytes(b"upper")
            try:
                with second.open("xb") as stream:
                    stream.write(b"lower")
            except FileExistsError as error:
                raise RuntimeError("selected documentation output requires a case-sensitive filesystem") from error
            if first.samefile(second) or first.read_bytes() != b"upper" or second.read_bytes() != b"lower":
                raise RuntimeError("output filesystem does not preserve distinct case-sensitive names")
    token = CASE_SENSITIVE_OUTPUT.set(case_sensitive)
    try:
        yield
    finally:
        CASE_SENSITIVE_OUTPUT.reset(token)


@contextmanager
def workspace(parent):
    directory = Path(tempfile.mkdtemp(prefix=".regen-documentation-", dir=parent))
    try:
        yield directory
    except BaseException:
        print(f"Documentation did not complete; retained owned work and any native recovery state: {directory}", file=sys.stderr)
        raise
    else:
        shutil.rmtree(directory)


def binding(path):
    if is_name_link(path) or not path.is_file() or path.stat().st_size > MAX_FILE:
        raise RuntimeError(f"expected bounded regular file: {path.name}")
    digest = hashlib.sha256()
    size = 0
    with path.open("rb") as stream:
        while chunk := stream.read(65536):
            size += len(chunk)
            if size > MAX_FILE:
                raise RuntimeError("documentation file grew beyond selected bound")
            digest.update(chunk)
    return {"bytes": size, "sha256": digest.hexdigest()}


def documentation_path(name):
    # Generated rustdoc item names include URI sub-delimiters (notably macro
    # '!'), unlike the stricter source-package path profile. Keep filesystem
    # traversal, Windows device names and ambiguous trailing dots forbidden.
    if not name or len(name) > 4096:
        raise RuntimeError("invalid documentation destination")
    for part in name.split("/"):
        if not re.fullmatch(r"[A-Za-z0-9!$&'()+,;=@._~-]{1,255}", part) or part in {".", ".."} or part.endswith("."):
            raise RuntimeError(f"nonportable documentation destination: {name}")
        if re.fullmatch(r"(?i:con|prn|aux|nul|com[0-9]|lpt[0-9])", part.split(".")[0]):
            raise RuntimeError(f"reserved documentation destination: {name}")


def inventory(root):
    files = {}
    total = 0
    portable = set()
    for path in link_free_tree(root, "documentation trees must not contain symlinks or name-surrogate reparse points"):
        if path.is_dir():
            continue
        name = path.relative_to(root).as_posix()
        documentation_path(name)
        folded = name if CASE_SENSITIVE_OUTPUT.get() else name.casefold()
        if folded in portable:
            raise RuntimeError(f"case-colliding documentation destination: {name}")
        portable.add(folded)
        files[name] = binding(path)
        total += files[name]["bytes"]
        if len(files) > MAX_FILES or total > MAX_TOTAL:
            raise RuntimeError("complete documentation inventory exceeds selected limits")
    return files


def json_new(path, value):
    with path.open("x", encoding="utf-8", newline="\n") as stream:
        json.dump(value, stream, indent=2, sort_keys=True, ensure_ascii=False)
        stream.write("\n")


def relative_name(path):
    """ROOT-relative POSIX name of a path below ROOT, without pathlib's per-call parsing."""
    text, prefix = str(path), str(ROOT) + os.sep
    if not text.startswith(prefix):
        raise RuntimeError(f"path outside the checkout: {path}")
    return text[len(prefix):].replace(os.sep, "/")


def source_files():
    selected = [ROOT / name for name in SOURCE_FILES]
    message = "public source closure contains symlink or name-surrogate reparse point"
    for path in selected:
        reject_link_components(ROOT, path, message)

    def excluded(path):
        name = path.name.casefold()
        return name in EXCLUDED or name.startswith(".env") or path.suffix in {".pyc", ".pyo"}

    for directory in SOURCE_DIRS:
        base = ROOT / directory
        reject_link_components(ROOT, base, message)
        for path in link_free_tree(base, message, skip=excluded):
            if path.is_file():
                public_path(relative_name(path))
                selected.append(path)
    if len(selected) > MAX_FILES:
        raise RuntimeError("public source closure exceeds file count")
    return sorted(set(selected))


class CompressingWriter:
    """Hand the archive's writes, in order and unchanged, to a thread that compresses them.

    The gzip stream receives exactly the calls it would have received directly, so its
    bytes are the same; reading and hashing the next source overlaps the compression."""

    def __init__(self, compressed):
        self.compressed = compressed
        self.offset = 0
        self.chunks = queue.Queue(maxsize=64)
        self.failure = None
        self.worker = threading.Thread(target=self._compress, daemon=True)
        self.worker.start()

    def _compress(self):
        while (chunk := self.chunks.get()) is not None:
            if self.failure is None:
                try:
                    self.compressed.write(chunk)
                except BaseException as error:  # reported to the writer on its next call
                    self.failure = error

    def _check(self):
        if self.failure is not None:
            raise self.failure

    def write(self, data):
        self._check()
        data = bytes(data)
        self.chunks.put(data)
        self.offset += len(data)
        return len(data)

    def tell(self):
        return self.offset

    def close(self):
        self.chunks.put(None)
        self.worker.join()
        self._check()


def retain_sources(stage):
    files = {}
    total = 0
    paths = source_files()
    with (stage / "source.tar.gz").open("xb") as raw, gzip.GzipFile(fileobj=raw, mode="wb", filename="", mtime=0) as compressed:
        writer = CompressingWriter(compressed)
        try:
            with tarfile.open(fileobj=writer, mode="w", format=tarfile.PAX_FORMAT) as archive:
                for path in paths:
                    name = relative_name(path)
                    size = path.lstat().st_size
                    if is_name_link(path) or not path.is_file() or size > MAX_FILE:
                        raise RuntimeError(f"expected bounded regular file: {path.name}")
                    # One read: the archived bytes are exactly the hashed bytes. A later
                    # change is refused by the closing check of the whole source closure.
                    with path.open("rb") as source:
                        data = source.read(size + 1)
                    if len(data) != size:
                        raise RuntimeError(f"documentation file changed length: {name}")
                    expected = {"bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}
                    total += expected["bytes"]
                    if total > MAX_SOURCE:
                        raise RuntimeError("public source closure exceeds 256 MiB")
                    files[name] = expected
                    entry = tarfile.TarInfo(name)
                    entry.size = expected["bytes"]
                    entry.mode = 0o755 if os.access(path, os.X_OK) else 0o644
                    entry.mtime = 0
                    archive.addfile(entry, io.BytesIO(data))
        finally:
            writer.close()
    # Audit the actual archive stream, not only the configured source identities.
    with tarfile.open(stage / "source.tar.gz", "r:gz") as archive:
        actual = {}
        for member in archive:
            if not member.isfile():
                raise RuntimeError("source archive contains a non-file")
            stream = archive.extractfile(member)
            digest = hashlib.sha256()
            size = 0
            while chunk := stream.read(65536):
                size += len(chunk)
                digest.update(chunk)
            actual[member.name] = {"bytes": size, "sha256": digest.hexdigest()}
        if actual != files:
            raise RuntimeError("retained source archive does not match complete source inventory")
    json_new(stage / "SOURCE.json", {"format": "regen.documentation-sources/1", "scope": "Explicit public source roots; excludes build caches, private context and runtime state", "roots": list(SOURCE_DIRS) + list(SOURCE_FILES), "files": files})
    return files


def check_case_evidence(case, sources):
    """Match solution evidence and context citations against the same source closure that readers receive."""
    if case.get("format") != "critx.assurance-case/2":
        raise RuntimeError(f"{CASE_SOURCE}: expected critx.assurance-case/2")
    problems = []
    copies = []

    def check(identifier, evidence):
        if evidence is None:
            problems.append(f"{identifier}: no evidence; cite a retained source file and its SHA-256")
            return
        missing = [key for key in ("path", "sha256") if not isinstance(evidence, dict)
                   or not isinstance(evidence.get(key), str) or not evidence[key]]
        if missing:
            problems.append(f"{identifier}: supply the missing evidence {', '.join(missing)}")
            return
        path, digest = evidence["path"], evidence["sha256"]
        cited = digest.removeprefix("sha256:")
        if path not in sources:
            problems.append(f"{identifier}: {path}: cited {cited}; not in the retained sources")
        elif digest != "sha256:" + (retained := sources[path]["sha256"]):
            problems.append(f"{identifier}: {path}: cited {cited}; retained {retained}")
        else:
            copies.append((identifier, path, cited))

    for node in case["nodes"]:
        if node["kind"] == "solution":
            check(node["id"], node.get("evidence"))
        elif node["kind"] == "context":
            citations = node.get("cites", [])
            if not isinstance(citations, list):
                problems.append(f"{node['id']}: expected a list of citations")
                continue
            for citation in citations:
                check(node["id"], citation)
    if problems:
        raise RuntimeError("Check the assurance case citations:\n" + "\n".join(problems))
    if not any(node["kind"] == "solution" for node in case["nodes"]):
        raise RuntimeError(f"{CASE_SOURCE}: cite retained evidence for the assurance case")
    return copies


def check_case_copies(root, copies):
    for identifier, path, cited in copies:
        # Markdown and program sources are delivered as plain text.
        copy = root / path
        if not copy.is_file():
            copy = root / (path + ".txt")
        if not copy.resolve().is_relative_to(root.resolve()) or not copy.is_file() or binding(copy)["sha256"] != cited:
            raise RuntimeError(f"{identifier}: {path}: retain the cited bytes at assets/source/{path}")


def pages():
    workspace = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]
    selection = json.loads((ROOT / "docs/guide-pages.json").read_text(encoding="utf-8"))
    if selection["format"] != "regen.guide-selection/1":
        raise RuntimeError("unknown native guide selection")
    result = selection["pages"]
    package_names = []
    api_targets = {}
    for member in workspace["members"]:
        manifest = tomllib.loads((ROOT / member / "Cargo.toml").read_text(encoding="utf-8"))
        name = manifest["package"]["name"]
        # The allocator measurement is an unpublished integration-test target,
        # with neither a product reading page nor a rustdoc library/binary.
        if member == "tests/regen-allocation-tests":
            continue
        package_names.append(name)
        api_targets[name] = manifest.get("lib", {}).get("name", name.replace("-", "_")) if (ROOT / member / "src/lib.rs").is_file() else manifest["bin"][0]["name"].replace("-", "_")
        if not any(page["source"] == f"{member}/README.md" and page["id"] == f"crate-{name}" for page in result):
            raise RuntimeError("workspace member lacks an explicit native guide selection")
    if len(set(package_names)) != len(package_names):
        raise RuntimeError("documentation package names must be unique")
    # Maintained first-party Markdown references and example guides are rendered,
    # not raw downloads masquerading as reading pages; corpora retain their own scope.
    selected = {page["source"] for page in result}

    def excluded(path):
        name = path.name.casefold()
        return name in selection["excluded_components"] or name in selection.get("supplementary_exclusions", ()) or name.startswith(".env")

    message = "supplementary documentation contains symlink or name-surrogate reparse point"
    for directory in selection["supplementary_roots"]:
        base = ROOT / directory
        reject_link_components(ROOT, base, message)
        for path in link_free_tree(base, message, skip=excluded):
            if path.suffix != ".md" or not path.is_file():
                continue
            source = path.relative_to(ROOT).as_posix()
            if source not in selected:
                slug = ("source-" + "-".join(path.relative_to(ROOT).with_suffix("").parts)).lower()
                if path.stat().st_size > 1024 * 1024:
                    raise RuntimeError("supplementary Markdown exceeds adapter input bound")
                text = path.read_text(encoding="utf-8")
                heading = re.search(r"^#\s+(.+)$", text, re.MULTILINE)
                label = heading[1].replace("`", "") if heading else path.stem
                title = f"{path.parent.relative_to(ROOT).as_posix()}: {label}"
                result.append({"source": source, "title": title, "slug": slug, "id": slug})
                selected.add(source)
    if len(result) > 96:
        raise RuntimeError("documentation page population exceeds adapter bound")
    return result, package_names, api_targets


def guide_settings():
    """Pass the guide's title, public address and named includes to the native build."""
    selection = json.loads((ROOT / "docs/guide-pages.json").read_text(encoding="utf-8"))
    settings = {key: selection[key] for key in ("title", "includes", "public_url", "excluded_components", "missing_links") if key in selection}
    return {"format": "regen.guide-settings/1", **settings} if settings else None


def glossary_options():
    """`--glossary PATH --glossary-page ID` from the selection's optional `glossary` member, else none."""
    selection = json.loads((ROOT / "docs/guide-pages.json").read_text(encoding="utf-8"))
    glossary = selection.get("glossary")
    if glossary is None:
        return []
    if set(glossary) != {"source", "page"}:
        raise RuntimeError("guide selection glossary member must be exactly {source, page}")
    return ["--glossary", glossary["source"], "--glossary-page", glossary["page"]]


class Markup(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.ids = set()
        self.links = []
        self.css = []
        self.in_style = False
        self.base = False
        self.redirect = None
        self.rustdoc = False

    def handle_starttag(self, tag, attributes):
        attributes = dict(attributes)
        if tag == "span" and "data-regen-missing" in attributes:
            self.links.append((attributes["data-regen-missing"], "placeholder"))
        if tag == "meta" and attributes.get("name") == "generator" and attributes.get("content") == "rustdoc":
            self.rustdoc = True
        if "id" in attributes:
            self.ids.add(attributes["id"])
        if tag == "a" and "name" in attributes:
            self.ids.add(attributes["name"])
        if tag == "base":
            self.base = True
        if tag == "meta" and attributes.get("http-equiv", "").lower() == "refresh":
            match = re.fullmatch(r"0;\s*URL=(.+)", attributes.get("content", ""), re.IGNORECASE)
            if not match or self.redirect is not None:
                raise RuntimeError("unsupported or ambiguous document redirect")
            self.redirect = match[1]
            self.links.append((self.redirect, "navigation"))
        for name in ("href", "xlink:href"):
            if name in attributes:
                rendering = tag == "link" and bool(set(attributes.get("rel", "").split()) & {"stylesheet", "icon", "apple-touch-icon", "manifest", "preload", "prefetch", "modulepreload"})
                self.links.append((attributes[name], "navigation" if tag == "a" else "resource" if rendering or tag != "link" else "metadata"))
        for name in ("src", "poster", "data", "data-still-src", "data-motion-src"):
            if name in attributes:
                conditional = self.rustdoc and tag == "script" and name == "src" and "async" in attributes and re.fullmatch(r"(?:\.\./)*trait\.impl/[A-Za-z0-9_./-]+\.js", attributes[name])
                self.links.append((attributes[name], "rustdoc_implementors" if conditional else "resource"))
        if "srcset" in attributes:
            # A srcset URL ends at whitespace, not at a comma inside a data URI.
            for candidate in re.finditer(r"[^,\s]\S*(?:(?<=,)|[^,]*(?:,|$))", attributes["srcset"]):
                url = candidate.group().split()[0].rstrip(",")
                self.links.append((url, "resource"))
        if "style" in attributes:
            self.css.append(attributes["style"])
        for name in SVG_URL_ATTRIBUTES:
            if name in attributes:
                self.css.append(attributes[name])
        self.in_style = tag == "style" or self.in_style

    handle_startendtag = handle_starttag

    def handle_endtag(self, tag):
        if tag == "style":
            self.in_style = False

    def handle_data(self, data):
        if self.in_style:
            self.css.append(data)


CSS_TOKEN = re.compile(r"""url\(|@import|/\*|['"]""", re.IGNORECASE)


def css_urls(text):
    """Read literal URL/import tokens, not examples in comments or strings."""
    # Quotes and comments also need parsing, even if they contain no references.
    if not CSS_TOKEN.search(text):
        return
    def identifier(character):
        return character.isalnum() or character in "_-\\" or ord(character) >= 128

    def spacing(position):
        while position < len(text):
            if text[position].isspace():
                position += 1
            elif text.startswith("/*", position):
                end = text.find("*/", position + 2)
                if end < 0:
                    raise RuntimeError("unterminated CSS comment")
                position = end + 2
            else:
                break
        return position

    def quoted(position):
        quote, start = text[position], position + 1
        position = start
        while position < len(text):
            if text[position] == "\\":
                position += 2
            elif text[position] == quote:
                return text[start:position], position + 1
            else:
                position += 1
        raise RuntimeError("unterminated CSS string")

    position = 0
    while position < len(text):
        if text.startswith("/*", position):
            position = spacing(position)
        elif text[position] in "'\"":
            _, position = quoted(position)
        elif (position == 0 or not identifier(text[position - 1])) and text[position:position + 4].lower() == "url(":
            start = spacing(position + 4)
            if start < len(text) and text[start] in "'\"":
                value, end = quoted(start)
                end = spacing(end)
            else:
                end = start
                while end < len(text) and text[end] != ")":
                    end += 2 if text[end] == "\\" else 1
                value = text[start:end].strip()
            if end >= len(text) or text[end] != ")":
                raise RuntimeError("unterminated or malformed CSS URL")
            yield value
            position = end + 1
        elif text[position:position + 7].lower() == "@import" and (
                position + 7 == len(text) or not identifier(text[position + 7])):
            position = spacing(position + 7)
            if position < len(text) and text[position] in "'\"":
                value, position = quoted(position)
                yield value
        else:
            position += 1

# SVG 2 presentation attributes whose property grammar accepts URL resources:
# https://www.w3.org/TR/SVG2/styling.html#PresentationAttributes
# Retain each occurrence, including repeated URLs and fallback paint values.
SVG_URL_ATTRIBUTES = ("fill", "stroke", "mask", "filter", "clip-path", "cursor",
                      "marker-start", "marker-mid", "marker-end")


def local_target(current, url):
    parsed = urlsplit(url)
    if parsed.scheme or parsed.netloc:
        if parsed.scheme not in {"https", "http", "mailto", "data"}:
            raise RuntimeError(f"unsupported documentation URL scheme: {url}")
        return None, parsed.fragment
    path = unquote(parsed.path)
    if "\\" in path or "\x00" in path:
        raise RuntimeError("unsafe local documentation URL")
    components = [] if path.startswith("/") else list(PurePosixPath(current).parts[:-1])
    for part in path.split("/"):
        if part in {"", "."}:
            continue
        if part == "..":
            if not components:
                raise RuntimeError(f"local documentation URL escapes assembly: {url}")
            components.pop()
        else:
            components.append(part)
    if not path:
        return current, parsed.fragment
    if path.endswith("/"):
        components.append("index.html")
    return "/".join(components), parsed.fragment


class RedirectFailure(RuntimeError):
    def __init__(self, reason, target):
        super().__init__(reason)
        self.target = target


def redirected_target(target, fragment, markup, files):
    visited = set()
    while target in markup and markup[target].redirect is not None:
        if target in visited or len(visited) >= 16:
            raise RedirectFailure("cyclic or excessive local document redirects", target)
        visited.add(target)
        try:
            target, replacement = local_target(target, markup[target].redirect)
        except (RuntimeError, ValueError) as error:
            raise RedirectFailure(str(error), None) from error
        if target is None or target not in files:
            raise RedirectFailure("document redirect must reach an existing local page", target)
        if replacement:
            fragment = replacement
    return target, fragment


MAX_LINK_RECORD = 64 * 1024
MAX_LINK_LOGICAL_BYTES = 2 * 1024 * 1024 * 1024


class LinkAuditFailure(RuntimeError):
    def __init__(self, report):
        self.report = report
        sample = next(item for item in report["findings_sample"] if item["outcome"] == "required_failure")
        super().__init__(f"{report['counts']['required_failure']} required documentation references failed; {sample['source']}: {sample['reason']}")


class JsonLines:
    def __init__(self, stream):
        self.stream = stream
        self.records = 0
        self.bytes = 0

    def emit(self, value):
        data = (json.dumps(value, ensure_ascii=False, separators=(",", ":")) + "\n").encode("utf-8")
        if len(data) > MAX_LINK_RECORD or self.bytes + len(data) > MAX_LINK_LOGICAL_BYTES:
            raise RuntimeError("complete documentation observation stream exceeds selected bounds")
        self.stream.write(data)
        self.records += 1
        self.bytes += len(data)


def api_relative(name, api_roots):
    end = name.find("/")
    while end != -1:
        root = name[:end + 1]
        if root in api_roots:
            return root, name[end + 1:]
        end = name.find("/", end + 1)
    return None, None


def upstream_location(name, upstream, api_roots=("api/",)):
    root, relative = api_relative(name, api_roots)
    if root is None:
        return False
    parts = PurePosixPath(relative).parts
    if not parts:
        return False
    crate = parts[1] if parts[0] == "src" and len(parts) > 1 else parts[0]
    selected = upstream.get(root, ()) if isinstance(upstream, dict) else upstream
    return crate in selected


def first_party_api_names(metadata, package_ids):
    """Complete owned crate names and Cargo aliases, never inferred from missing files."""
    selected = frozenset(package_ids)
    names = {target["name"].replace("-", "_") for package in metadata["packages"]
             if package["id"] in selected for target in package["targets"]
             if set(target["kind"]) & {"lib", "proc-macro", "bin"}}
    names.update(dependency["name"].replace("-", "_") for node in metadata["resolve"]["nodes"]
                 for dependency in node["deps"] if dependency["pkg"] in selected)
    return names


TAILORED_MARKER = "regen-tailored-build.txt"


def _guide_text(markup):
    return unescape(re.sub(r"<[^>]*>", "", markup)).strip()


def _guide_links(markup, route):
    parser = Markup()
    parser.feed(markup)
    return [posixpath.normpath(posixpath.join(posixpath.dirname(route), urlsplit(url).path))
            for url, kind in parser.links if kind == "navigation"]


class _LandingEntries(HTMLParser):
    """Check each exploration link and its group, independent of template formatting."""

    def __init__(self, groups):
        super().__init__()
        self.groups = groups
        self.entry = None
        self.count = 0

    def handle_starttag(self, tag, attributes):
        if tag == "a" and any("explore-entry" in (value or "").split() for key, value in attributes if key == "class"):
            hrefs = [value for key, value in attributes if key == "href" and value]
            destination = posixpath.normpath(urlsplit(hrefs[0]).path) if len(hrefs) == 1 else None
            self.entry = self.getpos()[0]
            self.expected = self.groups.get(destination)
            self.labels = []
        elif self.entry is not None:
            self.labels.extend(value for key, value in attributes if key == "data-guide-group")

    def handle_endtag(self, tag):
        if tag == "a" and self.entry is not None:
            if self.expected is None or self.labels != [self.expected]:
                raise RuntimeError(f"index.html:{self.entry}: use the destination page's guide group ({self.expected})")
            self.entry = None
            self.count += 1

    def close(self):
        super().close()
        if self.entry is not None or not self.count:
            raise RuntimeError("index.html: supply complete exploration links to the guide")


def page_tools_match(page: str, claims: list[str] | None = None) -> bool:
    """Reader pages have a toolbar only for selected assurance claims."""
    if 'class="doc-assurance-links"' in page:
        return False
    toolbars = re.findall(r'<nav\s+class="page-tools"', page)
    if not toolbars:
        return not claims and 'data-assurance-claim=' not in page
    if claims == [] or len(toolbars) != 1:
        return False
    tools = re.search(r'<nav\s+class="page-tools"[^>]*>(.*?)</nav>', page, re.S)
    if not tools or 'group-place' in tools[1] or 'class="badge"' in tools[1]:
        return False
    for link in re.findall(r'<a\b[^>]*>(.*?)</a>', tools[1], re.S):
        if _guide_text(link) in ('Source file', 'Raw text', 'Source path'):
            return False
    menu = re.search(r'<details class="doc-assurance-menu"[^>]*>(.*?)</details>', tools[1], re.S)
    if not menu or '>Assurance</span>' not in menu[1] or 'class="doc-assurance-menu__list"' not in menu[1]:
        return False
    tags = re.findall(r'<a class="doc-assurance-chip" data-assurance-claim="([^":]+:[^":]+)" href="[^"]+"', menu[1])
    if not tags or len(tags) != page.count('data-assurance-claim=') or len(tags) != tools[1].count('class="doc-assurance-chip"'):
        return False
    return claims is None or tags == [c if ':' in c else 'regen:' + c for c in claims]


def check_reading_order(stage, page_rows):
    """Match the selected reader pages, sidebar, reading table and page tools."""
    home = "guide/index.html"
    html = (stage / home).read_text(encoding="utf-8")
    readers, agents, claims = {}, [], {}
    for row in page_rows:
        route = posixpath.join("guide", row["slug"], "index.html")
        if row["id"] == "agent" or row["id"].startswith(("agent-", "crate-", "source-")):
            agents.append(route)
        else:
            readers[route] = row["title"]
            claims[route] = row.get("assurance", [])

    navigation = html.partition('<nav aria-label="Documentation">')[2].partition("</nav>")[0]
    guide, _, contracts = navigation.partition('<details class="guide-agents"')
    if sorted(_guide_links(contracts, home)) != sorted(agents):
        raise RuntimeError("guide: list each agent, package and source page once in the agent disclosure")
    sidebar = []
    groups = {}
    for key, label, items in re.findall(r'<p class="nav-group" id="nav-([^"]+)"[^>]*>([^<]+)</p>\s*<ul[^>]*>(.*?)</ul>', guide, re.S):
        routes = _guide_links(items, home)
        titles = re.findall(r"<a\b[^>]*>(.*?)</a\s*>", items, re.S)
        if not routes or len(routes) != len(titles):
            raise RuntimeError(f"guide: supply a destination for each page in {label}")
        for route, title in zip(routes, titles):
            sidebar.append((label, route, _guide_text(title)))
            groups[route] = key
    if [(route, title) for _, route, title in sidebar] != list(readers.items()):
        raise RuntimeError("guide: use each selected reader page's route and title once in reading order")
    if sorted(_guide_links(guide, home)) != sorted(readers):
        raise RuntimeError("guide: keep only reader pages in reader navigation")

    table = html.partition('aria-label="Reference table: Read the guide in order"')[2].partition("</table>")[0]
    rows = []
    group = ""
    for label, cell, result in re.findall(r"<tr><td>(.*?)</td><td>(.*?)</td><td>(.*?)</td></tr>", table, re.S):
        group = _guide_text(label) or group
        routes = _guide_links(cell, home)
        outcome = _guide_text(result)
        if len(routes) != 1 or not outcome:
            raise RuntimeError("guide: give each reading table row one page and an outcome")
        rows.append((group, routes[0], _guide_text(cell), outcome))
    if not rows or [row[:3] for row in rows] != sidebar:
        raise RuntimeError("guide groups, routes or titles differ between navigation and the reading table")

    landing = _LandingEntries(groups)
    landing.feed((stage / "index.html").read_text(encoding="utf-8"))
    landing.close()
    for label, route, _, _ in rows:
        page = html if route == home else (stage / route).read_text(encoding="utf-8")
        root = re.search(r"<html\b[^>]*>", page)
        if not root or re.findall(r'\sdata-guide-group="([^"]*)"', root[0]) != [groups[route]]:
            raise RuntimeError(f"{route}: set the page's guide group to {groups[route]!r}, as listed in the sidebar")
        if not page_tools_match(page, claims[route]):
            raise RuntimeError(f"{route}: show page tools only for the selected Assurance claims, in order")
        if '<nav class="page-pager"' in page or '<h2 id="next">Next</h2>' in page:
            raise RuntimeError(f"{route}: remove the redundant pager or Next section")
    return rows


def check_map_order(stage, rows):
    route = "guide/map/index.html"
    page = (stage / route).read_text(encoding="utf-8")
    landmark = page.partition('<nav class="route-map"')[2].partition("</nav>")[0]
    stations = []
    for group, items in re.findall(r'<h2 id="map-[^"]+"[^>]*>([^<]+)</h2>\s*<[ou]l[^>]*>(.*?)</[ou]l>', landmark, re.S):
        for item in re.findall(r"<li>(.*?)</li>", items, re.S):
            link = re.search(r'<a\s+[^>]*aria-describedby="([^"]+)"[^>]*>(.*?)</a\s*>', item, re.S)
            result = re.search(r'<span\s+class="map-outcome"\s+id="([^"]+)"[^>]*>(.*?)</span\s*>', item, re.S)
            destinations = _guide_links(item, route)
            if link and result and link[1] == result[1] and len(destinations) == 1:
                stations.append((group, destinations[0], _guide_text(link[2]), _guide_text(result[2])))
    if stations != rows or len(stations) != len(_guide_links(landmark, route)):
        raise RuntimeError("guide/map: put each station in its group with the reading table's order, title and outcome")


def scan_document(path):
    """Parse one HTML or SVG file: its identifiers, redirect and references in document order.

    Returns what the link check keeps of it, or the refusal its parse raised."""
    try:
        source_bytes = Path(path).read_bytes()
        document = Markup()
        document.feed(source_bytes.decode("utf-8").replace("\r\n", "\n").replace("\r", "\n"))
        references = document.links
        for css in document.css:
            references.extend((url, "resource") for url in css_urls(css))
        return SimpleNamespace(ids=document.ids, redirect=document.redirect, base=document.base, references=references,
                               binding={"bytes": len(source_bytes), "sha256": hashlib.sha256(source_bytes).hexdigest()})
    except (RuntimeError, ValueError) as error:
        return error


def scan_documents(stage, names):
    """Scan every named document, in worker processes when there are many; the same results
    as one process, each refusal kept with its document so it is raised in order."""
    paths = (str(stage / name) for name in names)
    workers = min(4, os.cpu_count() or 1)
    # Forked workers inherit this module as it is loaded, whoever imported it and under
    # whatever name; where a platform cannot fork, one process scans every document.
    if len(names) < 64 or workers < 2 or "fork" not in multiprocessing.get_all_start_methods():
        yield from map(scan_document, paths)
        return
    with concurrent.futures.ProcessPoolExecutor(max_workers=workers, mp_context=multiprocessing.get_context("fork")) as pool:
        while batch := tuple(islice(paths, workers * 2)):
            yield from pool.map(scan_document, batch)


def check_links(stage, files, *, upstream=frozenset(), first_party=None, observe=None, api_roots=("api/",), sources=None, external_navigation=frozenset()):
    # Retain only identifier/redirect indexes in RAM. Original references and
    # every resulting observation stream through bounded gzip JSONL custody.
    # Source selection changes only which outgoing references are observed.
    # Every inventory target still contributes identifiers and redirects.
    selected = frozenset(files if sources is None else sources)
    if not selected.issubset(files):
        raise RuntimeError("selected link sources must belong to the complete inventory")
    # A tailored build of an earlier release omits pages' records and says so on
    # every page. It is never checked, assembled or published.
    tailored = sorted(name for name in files if name.rsplit("/", 1)[-1] == TAILORED_MARKER)
    if tailored:
        raise RuntimeError(f"tailored ReGen build ({tailored[0]}); build it again with regen documentation before checking, assembling or publishing")
    if any(not isinstance(url, str) or not url.startswith("/") or url.startswith("//")
           for url in external_navigation):
        raise RuntimeError("external navigation must name exact root-relative site destinations")
    api_roots = tuple(api_roots)
    for root in api_roots:
        if not isinstance(root, str) or not root.endswith("/"):
            raise RuntimeError("API roots must be explicit portable directory prefixes")
        documentation_path(root[:-1])
    if len(set(api_roots)) != len(api_roots) or any(
            left.startswith(right) for left in api_roots for right in api_roots if left != right):
        raise RuntimeError("API roots must be distinct and disjoint")
    if isinstance(upstream, dict) and set(upstream) != set(api_roots):
        raise RuntimeError("scoped upstream population must match exact API roots")
    if not isinstance(upstream, dict) and api_roots != ("api/",):
        raise RuntimeError("explicit API roots require separately scoped upstream populations")
    if isinstance(first_party, dict) and set(first_party) != set(api_roots):
        raise RuntimeError("first-party population must match exact API roots")
    if first_party is not None and not isinstance(first_party, dict) and api_roots != ("api/",):
        raise RuntimeError("explicit API roots require scoped first-party populations")
    required_names = ({root: frozenset(first_party[root]) for root in api_roots}
                      if isinstance(first_party, dict) else
                      {"api/": frozenset(first_party)} if first_party is not None else {})
    if any(not isinstance(name, str) or re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", name) is None
           for names in required_names.values() for name in names):
        raise RuntimeError("first-party API names must be exact Rust crate identifiers")
    # Per-package/target assemblies can have thousands of disjoint roots.
    # Membership follows path depth, not a linear scan for every reference.
    api_roots = frozenset(api_roots)
    present_namespaces = {root: set() for root in api_roots}
    for name in files:
        root, relative = api_relative(name, api_roots)
        if root is not None and "/" in relative:
            present_namespaces[root].add(relative.split("/", 1)[0])

    def upstream_navigation_gap(current, target, url, kind, source_reference):
        if not source_reference or kind != "navigation":
            return None, False
        source_root, _ = api_relative(current, api_roots)
        if source_root not in required_names:
            return None, False
        symbol = re.match(r"([A-Za-z_][A-Za-z0-9_]*)::", unquote(url))
        if symbol:
            if symbol[1] in required_names[source_root]:
                return None, True
            return "unresolved_upstream_symbol", False
        if target is not None:
            root, relative = api_relative(target, api_roots)
            if root in required_names and "/" in relative:
                namespace = relative.split("/", 1)[0]
                leaf = PurePosixPath(relative).name
                api_page = leaf in {"index.html", "all.html"} or re.fullmatch(
                    r"(?:fn|struct|enum|trait|type|constant|static|macro|attr|derive|union|primitive)\.[A-Za-z_][A-Za-z0-9_]*\.html", leaf)
                if (api_page and namespace not in required_names[root]
                        and namespace not in present_namespaces[root]
                        and namespace != "src"
                        and re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", namespace)):
                    return "unselected_upstream_api_namespace", False
        return None, False
    markup = {}
    counts = dict.fromkeys(("total", "verified_local", "external_not_fetched", "rustdoc_control_unexecuted",
                           "conditional_lookup_unavailable", "upstream_unavailable", "required_failure"), 0)
    per_source = {}
    findings = []
    with tempfile.TemporaryFile(mode="w+b") as spool:
        ordered = sorted(files)
        markup_names = [name for name in ordered if PurePosixPath(name).suffix.lower() in {".html", ".svg"}]
        with gzip.GzipFile(fileobj=spool, mode="wb", filename="", mtime=0) as compressed, closing(scan_documents(stage, markup_names)) as scanned:
            pending = JsonLines(compressed)
            for name in ordered:
                path = stage / name
                references = []
                source_bytes = None
                source_binding = None
                if path.suffix.lower() in {".html", ".svg"}:
                    document = next(scanned)
                    if isinstance(document, BaseException):
                        raise document
                    if document.base:
                        raise RuntimeError(f"ambient base URL is not admitted: {name}")
                    references = document.references
                    source_binding = document.binding
                    document.references = None
                    markup[name] = document
                elif path.suffix.lower() == ".css":
                    source_bytes = path.read_bytes()
                    text = source_bytes.decode("utf-8").replace("\r\n", "\n").replace("\r", "\n")
                    references = [(url, "resource") for url in css_urls(text)]
                if name in selected:
                    for ordinal, (url, kind) in enumerate(references):
                        row = {"source": name, "ordinal": ordinal, "url": url, "kind": kind}
                        if url.startswith("data:"):
                            if source_binding is None:
                                source_binding = {"bytes": len(source_bytes), "sha256": hashlib.sha256(source_bytes).hexdigest()}
                            reference_bytes = url.encode("utf-8")
                            row["url"] = None
                            row["embedded_url"] = {"bytes": len(reference_bytes),
                                "sha256": hashlib.sha256(reference_bytes).hexdigest(),
                                "encoding": "utf8_reference_text"}
                            row["source_binding"] = source_binding
                            try:
                                local_target(name, url)
                            except (RuntimeError, ValueError):
                                row["embedded_url"]["parse_error"] = True
                        pending.emit(row)
        spool.seek(0)
        with gzip.GzipFile(fileobj=spool, mode="rb") as compressed:
            for line in compressed:
                row = json.loads(line)
                current, url, kind = row["source"], row["url"], row["kind"]
                target = None
                source_reference = upstream_location(current, upstream, api_roots)
                row["source_scope"] = "upstream_reference" if source_reference else "first_party_gate"
                try:
                    if kind == "placeholder":
                        row.update(outcome="required_failure", reason=f"incomplete guide: supply {url}")
                    elif "embedded_url" in row:
                        if row["embedded_url"].get("parse_error"):
                            row.update(outcome="required_failure", reason="embedded data URI could not be parsed as a URL")
                        else:
                            row.update(outcome="external_not_fetched",
                                       reason="Embedded URI and original source are byte-bound; payload was not decoded or interpreted")
                    elif kind == "navigation" and url in external_navigation:
                        row.update(outcome="external_not_fetched", reason="Explicit website-owned destination outside this manual artifact")
                    elif kind == "navigation" and api_relative(current, api_roots)[0] is not None and urlsplit(url).scheme == "javascript":
                        row["outcome"] = "rustdoc_control_unexecuted"
                    else:
                        target, fragment = local_target(current, url)
                        if target is None:
                            if kind in {"resource", "rustdoc_implementors"} and not url.startswith("data:"):
                                raise RuntimeError(f"external rendering dependency: {url}")
                            row["outcome"] = "external_not_fetched"
                        elif target not in files:
                            if kind == "rustdoc_implementors" and api_relative(current, api_roots)[0] is not None:
                                row.update(outcome="conditional_lookup_unavailable", target=target,
                                           reason="Native rustdoc augmentation absent from the selected tree; no implementation population inferred")
                            else:
                                raise RuntimeError(f"missing local {kind}: {url} -> {target}")
                        else:
                            target, fragment = redirected_target(target, fragment, markup, files)
                            if fragment and target in markup and fragment not in markup[target].ids:
                                fragment = unquote(fragment)
                            if fragment and target in markup and fragment not in markup[target].ids:
                                endpoints = fragment.split("-", 1)
                                api_root, api_path = api_relative(target, api_roots)
                                line_range = api_root is not None and api_path.startswith("src/") and len(endpoints) == 2 and all(endpoint in markup[target].ids for endpoint in endpoints)
                                if not line_range:
                                    raise RuntimeError(f"missing local fragment: {url}")
                            row.update(outcome="verified_local", target=target, fragment=fragment)
                except (RuntimeError, ValueError) as error:
                    if isinstance(error, RedirectFailure):
                        target = error.target
                    # Local destinations remain required unless explicitly
                    # identified as upstream. HTTP(S) media named by an upstream
                    # reference page stays separately unavailable and unfetched;
                    # it is not promoted into first-party rendering custody.
                    target_upstream = target is not None and upstream_location(target, upstream, api_roots)
                    remote_reference = (target is None and source_reference
                                        and kind in {"resource", "rustdoc_implementors"}
                                        and urlsplit(url).scheme in {"http", "https"}
                                        and bool(urlsplit(url).netloc))
                    gap, required_symbol = upstream_navigation_gap(current, target, url, kind, source_reference)
                    reference = not required_symbol and (bool(gap) or remote_reference or
                                                          target_upstream and (source_reference or kind in {"navigation", "metadata"}))
                    if gap:
                        row["unavailable_scope"] = gap
                    row.update(outcome="upstream_unavailable" if reference else "required_failure", reason=str(error))
                    if target is not None:
                        row["target"] = target
                counts["total"] += 1
                counts[row["outcome"]] += 1
                source_counts = per_source.setdefault(current, {})
                source_counts[row["outcome"]] = source_counts.get(row["outcome"], 0) + 1
                if row["outcome"] in {"required_failure", "upstream_unavailable", "conditional_lookup_unavailable"}:
                    # Full findings remain in the stream; retain a bounded preview.
                    if len(findings) < 100 or row["outcome"] == "required_failure" and not any(item["outcome"] == "required_failure" for item in findings):
                        if len(findings) == 100:
                            findings.pop()
                        findings.append(row)
                if observe is not None:
                    observe(row)
    report = {"format": "regen.documentation-links/2", "gate": "first_party",
              "scope": "Complete static HTML/SVG/CSS reference population; upstream docs are reference material; native rustdoc conditional indexes and script controls retain explicit unavailable/unexecuted observations",
              "counts": counts, "per_source": per_source, "findings_sample": findings,
              "findings_sample_limit": 100, "browser_behavior": "not_run",
              "embedded_url_representation": "url=null with UTF-8 reference length/digest, source binding and occurrence ordinal; replay from the exact source to recover the URI",
              "external_navigation": sorted(external_navigation),
              "upstream_targets": {root: sorted(names) for root, names in upstream.items()} if isinstance(upstream, dict) else sorted(upstream),
              "first_party_targets": {root: sorted(names) for root, names in required_names.items()}}
    if sources is not None:
        report["scope"] = "Selected source static HTML/SVG/CSS references checked against the complete inventory; other sources require separately bound evidence"
        report["source_selection"] = sorted(selected)
    if counts["required_failure"]:
        raise LinkAuditFailure(report)
    return report


def copy_tree(source, destination):
    expected = inventory(source)
    destination.mkdir()
    for name, item in expected.items():
        target = destination / name
        target.parent.mkdir(parents=True, exist_ok=True)
        with (source / name).open("rb") as original, target.open("xb") as output:
            shutil.copyfileobj(original, output, 65536)
        if binding(target) != item:
            raise RuntimeError(f"copied documentation bytes differ: {name}")
    if inventory(destination) != expected:
        raise RuntimeError("documentation copy inventory differs")


def require_new(output):
    # Stricter than HostRoot, which canonicalizes its root: no ancestor of the
    # output may be a symlink or other name-surrogate reparse point.
    for ancestor in reversed((output.parent, *output.parent.parents)):
        if is_name_link(ancestor):
            raise RuntimeError(f"output parent must not contain symlink or name-surrogate reparse point ancestors: {ancestor}")
    if is_name_link(output) or output.exists():
        raise RuntimeError(f"documentation output must be NEW; prior output is never replaced: {output}")
    output.parent.mkdir(parents=True, exist_ok=True)
    try:
        relative = output.resolve().relative_to(ROOT)
    except ValueError:
        return
    if not relative.parts or relative.parts[0] != "target":
        raise RuntimeError("in-checkout documentation output must be below target/, never a public source root")


# Every workspace crate root carries #![cfg_attr(regen_api_no_source, doc(html_no_source))]:
# rustdoc's crate attribute is stable, while rustdoc 1.100.0 keeps --html-no-source unstable.
NO_SOURCE_CFG = "regen_api_no_source"
API_SCOPES = {
    "private": {"cargo": ["--document-private-items"], "cfg": None,
                "description": "all workspace and dependency APIs with private items and source pages"},
    # --lib: Cargo documents a binary's private items whatever the flags say, and regen-cli has no library API.
    "public": {"cargo": ["--no-deps", "--lib"], "cfg": NO_SOURCE_CFG,
               "description": "public items of the workspace library packages, no binaries, no dependencies, no source pages (the deployed scope)"},
}
PORTAL_PRIVATE_SCOPE = ("Generated from the actual workspace with all features and private implementation items included. "
                        "Private items are architecture reference, not supported consumer APIs. ")
PORTAL_PUBLIC_SCOPE = "The public API of each package, generated with all features and without source pages. "
PORTAL_BINARY_ITEM = '<li><a href="regen/index.html">regen-cli</a>: executable composition</li>'
PORTAL_BINARY_PUBLIC = ('<li>regen-cli: the <code>regen</code> executable, which has no library API: its commands are in the '
                        '<a href="../guide/reference/index.html">command reference</a></li>')
# The authored portal describes the private scope; the public scope states what it holds instead:
# no dependency documentation (--no-deps) and only the library APIs.
PORTAL_PUBLIC_REWRITES = (
    (PORTAL_PRIVATE_SCOPE, PORTAL_PUBLIC_SCOPE),
    (PORTAL_BINARY_ITEM, PORTAL_BINARY_PUBLIC),
    ('<meta name="description" content="ReGen workspace package API references.">',
     '<meta name="description" content="Public API references of the ReGen workspace library packages.">'),
    ("<h1>All package APIs</h1>", "<h1>Public package APIs</h1>"),
    ('Dependency documentation is retained as upstream reference, not claimed qualified; <a href="../LINKS.json">scoped findings</a> '
     "distinguish it from the first-party gate. ", ""),
)


RUSTDOC_ONLY = frozenset({"--no-deps", "--document-private-items"})


def rustdoc_one_at_a_time(command, *, environment, target_dir, crates, run):
    """Run a --no-deps `cargo doc` command so its cross-crate links do not depend on timing.

    rustdoc links an item of another workspace crate (re-exported or named in a signature)
    to that crate's pages only when the crate's output directory exists as rustdoc starts,
    and Cargo clears a crate's directory as that crate's rustdoc job starts. With --no-deps
    Cargo runs the crates' rustdoc in parallel, so which links a page carried depended on
    timing. This compiles what rustdoc reads first (`cargo check`, in parallel), creates
    every documented crate's directory, and then runs rustdoc one crate at a time (-j 1):
    each crate then sees every other one as documented in the tree, in every run."""
    index = command.index("doc")
    run([*command[:index], "check", *(part for part in command[index + 1:] if part not in RUSTDOC_ONLY)], environment=environment)
    for crate in sorted(crates):
        (Path(target_dir) / "doc" / crate).mkdir(parents=True, exist_ok=True)
    run([*command, "-j", "1"], environment=environment)


def api_producer(scope, *, target_dir, names, api_targets, run):
    """The function that runs a scope's `cargo doc` command into target_dir: the plain run for a
    scope that documents dependencies (Cargo then documents each crate after the crates it
    uses), rustdoc_one_at_a_time for a --no-deps scope."""
    if "--no-deps" not in scope["cargo"]:
        return run
    skipped = binary_only(names, api_targets) if "--lib" in scope["cargo"] else set()
    crates = {api_targets[name] for name in set(names) - skipped}

    def producer(command, environment):
        rustdoc_one_at_a_time(command, environment=environment, target_dir=target_dir, crates=crates, run=run)
    return producer


SOURCE_ANCHOR = re.compile(r'<a class="src(?: rightside)?" href="((?:\.\./)*src/[^"#]*)(?:#[^"]*)?">Source</a>')


SOURCE_REFERENCE = re.compile(r'href=\\?"(?:\.\./)*src/')


def drop_absent_source_links(api):
    """Remove rustdoc "Source" anchors whose source page the no-source scope did not write.

    A crate built with doc(html_no_source) writes no source pages, but rustdoc still links
    an item re-exported from another workspace crate to that crate's source page when the
    other crate's directory exists as rustdoc starts, which depends on Cargo's parallel
    timing. Only anchors whose target is absent are removed, every other byte is kept;
    returns the number removed."""
    removed = 0
    for page in sorted(api.rglob("*.html")):
        relative = page.relative_to(api)
        if relative.parts[0] == "src":
            continue
        with page.open(encoding="utf-8", newline="") as handle:
            text = handle.read()

        def absent(match):
            nonlocal removed
            target = posixpath.normpath(posixpath.join(relative.parent.as_posix(), match.group(1)))
            if (api / target).is_file():
                return match.group(0)
            removed += 1
            return ""

        updated = SOURCE_ANCHOR.sub(absent, text)
        if updated != text:
            page.write_text(updated, encoding="utf-8", newline="")
    return removed


def finish_api_tree(api, scope):
    """The step every API tree of a scope passes after rustdoc or the cache: in a no-source
    scope, drop absent Source anchors and refuse any reference to a source page that
    remains in a page or script (for example an escaped anchor in type.impl data).
    Returns the number of anchors removed (0 in a scope with source pages)."""
    if not scope["cfg"]:
        return 0
    removed = drop_absent_source_links(api)
    for path in sorted(api.rglob("*")):
        if path.suffix in {".html", ".js"} and path.is_file() and SOURCE_REFERENCE.search(path.read_text(encoding="utf-8")):
            raise RuntimeError(f"{path.relative_to(api).as_posix()} still references a source page the {scope['cfg']} scope does not write")
    return removed


def public_portal(portal):
    """The authored API portal with the public scope's own wording; refuses when the portal changed."""
    for private, public in PORTAL_PUBLIC_REWRITES:
        if portal.count(private) != 1:
            raise RuntimeError("the API portal no longer states its scope, title or regen-cli entry as expected")
        portal = portal.replace(private, public)
    return portal


def binary_only(names, api_targets):
    """Workspace packages without a library target; their rustdoc is the binary's private items."""
    members = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["members"]
    found = set()
    for member in members:
        manifest = tomllib.loads((ROOT / member / "Cargo.toml").read_text(encoding="utf-8"))
        if not (ROOT / member / "src/lib.rs").is_file() and "lib" not in manifest:
            found.add(manifest["package"]["name"])
    return found & set(names)


EVIDENCE = ("none", "complete")


def stage_reader(work, sources, reader=None):
    """Stage selected originals with the explicitly chosen presentation library."""
    root = work / "sources"
    for name in sources:
        if reader is not None and name.startswith("libraries/regen-docs/"):
            continue
        destination = root / name
        destination.parent.mkdir(exist_ok=True, parents=True)
        shutil.copyfile(ROOT / name, destination)
    if reader is not None:
        # Keep the presentation inputs out of the product's public source archive.
        # inventory() rejects links, non-files, excessive size and path collisions.
        shell = root / "libraries/regen-docs"
        for name in inventory(reader):
            destination = shell / public_path(name)
            destination.parent.mkdir(exist_ok=True, parents=True)
            shutil.copyfile(reader / name, destination)
    return root


def published_shell(work, sources):
    """Adapt the declared reader to the flat file names and Tera context of 2.1.0."""
    root = stage_reader(work, sources)
    library = root / "libraries/regen-docs"
    legacy = root / "examples/documentation"
    shutil.copyfile(library / "transformation-field.webp", legacy / "transformation-field.webp")
    # The flat shell installs docs.css but has no separate diagram skin asset.
    css = (library / "docs.css").read_text(encoding="utf-8")
    skin = (library / "diagram-cobalt-oxide.css").read_text(encoding="utf-8")
    (legacy / "docs.css").write_text(css + "\n" + skin, encoding="utf-8")
    landing = (library / "templates/landing.html").read_text(encoding="utf-8")
    landing = re.sub(r'<link\s+rel="stylesheet"\s+href="guide/assets/diagram-cobalt-oxide\.css"\s*/?>',
                     "", landing)
    (legacy / "landing.html").write_text(landing, encoding="utf-8")
    # This release has no shared.groups in HTML. Emit only literal string
    # arrays from the navigation file, never template expressions from data.
    groups = json.loads((root / "docs/guide-navigation.json").read_bytes())
    lines = []

    def strings(name, items):
        if not all(re.fullmatch(r"[a-zA-Z0-9 _-]{1,200}", item) for item in items):
            raise RuntimeError("unsupported navigation string for the 2.1.0 reader")
        lines.append("{% set " + name + " = " + json.dumps(items) + " %}")

    for track, variable in (("guide", "clusters"), ("agent", "agent_clusters")):
        selected = [group for group in groups if group["track"] == track]
        variables = []
        for i, group in enumerate(selected):
            key = f"{track}_{i}"
            strings(key, group["pages"])
            variables.append(key)
        lines.append("{% set " + variable + " = [" + ", ".join(variables) + "] %}")
        strings("labels" if track == "guide" else "agent_labels", [group["label"] for group in selected])
        strings("icons" if track == "guide" else "agent_icons", [group["icon"] for group in selected])
        if track == "guide":
            strings("keys", [group["id"] for group in selected])
    for track in ("package", "note"):
        strings(track + "_ids", [page for group in groups if group["track"] == track for page in group["pages"]])
        strings(track + "_icons", [group["icon"] for group in groups if group["track"] == track])
    template = (library / "templates/page.html").read_text(encoding="utf-8")
    page = template.split("{# Navigation data #}")[0] + "\n".join(lines) + template.split("{# End navigation data #}")[1]
    # The published flat reader loads only page.html.
    partial = (library / "templates/guide-map.html").read_text(encoding="utf-8")
    page = page.replace('{% include "regen-docs/guide-map.html" %}', partial)
    (legacy / "page.html").write_text(page.replace("map_opening", "studio_opening"), encoding="utf-8")
    return root


def build(output, case_sensitive_output=False, profile="full", regen_binary=None, cache=None, api_scope="private", evidence="none", guide_library=None):
    if profile not in {"guide", "full"}:
        raise RuntimeError("unknown documentation profile")
    if evidence not in EVIDENCE:
        raise RuntimeError("the guide keeps complete records or none: choose --evidence none or complete")
    if api_scope not in API_SCOPES or (api_scope != "private" and profile != "full"):
        raise RuntimeError("an API scope applies to the full profile only")
    scope = API_SCOPES[api_scope]
    require_new(output)
    environment = producer_environment()
    if scope["cfg"]:
        environment["RUSTDOCFLAGS"] += f" --cfg {scope['cfg']}"
    output = output.absolute()
    # The explicit cache (never implicit): keyed API trees, Cargo intermediates
    # and the native guide memo. Outcomes go to the summary, never the assembly.
    cache = cache.absolute() if cache is not None else None
    outcomes = []
    if cache is not None:
        try:
            relative = cache.resolve().relative_to(ROOT)
        except ValueError:
            relative = None
        if relative is not None and (not relative.parts or relative.parts[0] != "target"):
            raise RuntimeError("an in-checkout documentation cache must be below target/")
        if cache.resolve() == output.resolve() or output.resolve() in cache.resolve().parents:
            raise RuntimeError("the documentation cache must be outside the output")
        environment["CARGO_BUILD_BUILD_DIR"] = str(documentation_cache.ApiCache(cache / "api").build_dir)
    with output_path_policy(output.parent, case_sensitive_output), workspace(output.parent) as work:
        stage = work / "assembly"
        stage.mkdir()
        inputs = work / "inputs"
        inputs.mkdir()
        page_rows, names, api_targets = pages()
        source_inventory = retain_sources(stage)
        case_copies = check_case_evidence(json.loads((ROOT / CASE_SOURCE).read_bytes()), source_inventory)
        metadata = None
        upstream = frozenset()
        if profile == "full":
            metadata = json.loads(subprocess.check_output(["cargo", f"+{TOOLCHAIN}", "metadata", "--locked", "--offline", "--all-features", "--format-version", "1"], cwd=ROOT, env=environment, timeout=120))
            upstream = {target["name"].replace("-", "_") for package in metadata["packages"] for target in package["targets"]
                        if any(kind in {"lib", "proc-macro"} for kind in target["kind"])} - set(api_targets.values())
        json_new(inputs / "pages.json", page_rows)
        settings = guide_settings()
        if settings is not None:
            json_new(inputs / "guide-settings.json", settings)
        (inputs / "source-directory.txt").write_text("Retained public source files in source.tar.gz (assembly root):\n\n" + "\n".join(source_inventory) + "\n", encoding="utf-8")
        target_dir = work / "cargo"
        command = []
        target = None
        if profile == "full":
            skipped = binary_only(names, api_targets) if "--lib" in scope["cargo"] else set()
            # Cargo's workspace can include path dependencies used only by tests.
            # Only the libraries declared in the guide have public API pages.
            selection = ["--workspace"] if api_scope == "private" else [
                option for name in names if name not in skipped for option in ("--package", name)
            ]
            command = ["cargo", f"+{TOOLCHAIN}", "doc", "--locked", "--offline", *selection, "--all-features", *scope["cargo"], "--target-dir", str(target_dir)]
            producer = api_producer(scope, target_dir=target_dir, names=names, api_targets=api_targets, run=run)
            if cache is None:
                producer(command, environment=environment)
                copy_tree(target_dir / "doc", stage / "api")
            else:
                # The key binds the command and the environment, so each API scope keys separately.
                outcomes.append(documentation_cache.api(cache / "api", root=ROOT, toolchain=TOOLCHAIN, command=command, environment=environment,
                                                        run=producer, target_dir=target_dir, destination=stage / "api"))
            api = stage / "api"
            for name in sorted(set(names) - skipped):
                if not (api / api_targets[name] / "index.html").is_file():
                    raise RuntimeError(f"rustdoc omitted actual package: {name}")
            if scope["cfg"] and any((api / "src").rglob("*.html")):
                raise RuntimeError(f"rustdoc wrote source pages although {scope['cfg']} was selected")
            source_anchors_removed = finish_api_tree(api, scope)
            # Stable rustdoc leaves shared help/search links to index.html but
            # does not generate that entrypoint; retain the authored portal.
            portal = (ROOT / "examples/documentation/api.html").read_text(encoding="utf-8")
            if api_scope == "public":
                portal = public_portal(portal)
            (stage / "api/index.html").write_text(portal, encoding="utf-8", newline="\n")
            licenses = stage / "licenses"
            licenses.mkdir()
            target = subprocess.check_output(["rustc", f"+{TOOLCHAIN}", "-vV"], cwd=ROOT, env=environment, encoding="utf-8", timeout=30)
            host = next(line.removeprefix("host: ") for line in target.splitlines() if line.startswith("host: "))
            notices = collect_licenses(licenses, host, environment=environment)
            (stage / "THIRD-PARTY-NOTICES.txt").write_text(notices, encoding="utf-8", newline="\n")
        guide_memo = ["--memo-cache", str(cache / "guide")] if cache is not None else []
        binary = guide_binary(regen_binary, environment)
        projection = work / "argument"
        for name in (CASE_SOURCE, "docs/assurance-set.json"):
            shutil.copyfile(ROOT / name, work / Path(name).name)
        subprocess.run([binary, "gsn", "--input", "assurance-set.json", "--source", "regen=assurance-case.json",
                        "--output", "argument"], cwd=work, check=True, timeout=1800, env=environment,
                       stdout=subprocess.PIPE)
        if binding(projection / "diagram-data.json") != source_inventory["docs/data/diagram-data.json"]:
            raise RuntimeError("Regenerate docs/data/diagram-data.json from docs/assurance-set.json with regen gsn")
        version = subprocess.check_output([binary, "--version"], env=environment, timeout=30, text=True).strip()
        if guide_library is not None:
            if version == "regen 2.1.0":
                raise RuntimeError("an explicit guide library needs ReGen 2.1.1 or later")
            guide_root = stage_reader(work, source_inventory, guide_library)
        else:
            guide_root = published_shell(work, source_inventory) if version == "regen 2.1.0" else ROOT
        guide = subprocess.run([binary, "documentation", "--capacity", "large", "--evidence", evidence,
                                *guide_memo, *glossary_options(), str(guide_root), str(inputs), str(stage)],
                               cwd=ROOT, check=True, timeout=1800, env=environment, stdout=subprocess.PIPE)
        if cache is not None:
            outcomes.append(json.loads(guide.stdout))
        check_case_copies(stage / "guide/assets/source", case_copies)
        reading_order = check_reading_order(stage, page_rows)
        if any(page["id"] == "map" for page in page_rows):
            check_map_order(stage, reading_order)
        shutil.copyfile(stage / "guide/assets/newbrand/favicon.ico", stage / "favicon.ico")
        for name in ("LICENSE", "NOTICE"):
            shutil.copyfile(ROOT / name, stage / name)
        # All captured source bytes must still match after Cargo/normalization;
        # this does not assert hostile concurrent mutation exclusion.
        current_sources = {relative_name(path) for path in source_files()}
        if current_sources != set(source_inventory) or any(binding(ROOT / name) != item for name, item in source_inventory.items()):
            raise RuntimeError("public source changed during documentation generation")
        files = inventory(stage)
        # Metadata destinations are planned, then their actual complete bytes
        # must exist before final inventory admission. No synthetic page target.
        observation_name = "LINK-OBSERVATIONS.jsonl.gz"
        failure = None
        with (stage / observation_name).open("xb") as raw, gzip.GzipFile(fileobj=raw, mode="wb", filename="", mtime=0) as compressed:
            observations = JsonLines(compressed)
            try:
                links = check_links(stage, {**files, "LINKS.json": None, "ASSEMBLY.json": None, observation_name: None},
                                    upstream=upstream, first_party=first_party_api_names(metadata, metadata["workspace_members"]) if metadata else None, observe=observations.emit)
            except LinkAuditFailure as error:
                failure, links = error, error.report
        links["observations"] = {"path": observation_name, "format": "gzip-jsonl/1", **binding(stage / observation_name),
                                 "records": observations.records, "uncompressed_bytes": observations.bytes,
                                 "maximum_record_bytes": MAX_LINK_RECORD, "maximum_uncompressed_bytes": MAX_LINK_LOGICAL_BYTES}
        if observations.records != links["counts"]["total"]:
            raise RuntimeError("incomplete documentation observation delivery")
        json_new(stage / "LINKS.json", links)
        if failure is not None:
            raise failure
        files = inventory(stage)
        assembly_profile = {"profile": profile, "api_population": names if metadata else [],
                            "api_scope": scope["description"] if metadata else "not selected; use --profile full",
                            "route_mount": "guide/", "evidence": evidence,
                            "rendered_documentation": "external generated output only; never source or release payload"}
        if guide_library is not None:
            assembly_profile["reader_library"] = inventory(guide_root / "libraries/regen-docs")
        json_new(stage / "ASSEMBLY.json", {**assembly_profile, "format": "regen.documentation-assembly/1", "entrypoint": "index.html", "toolchain": TOOLCHAIN, "rustc_observation": target, "package_population": names, "api_targets": api_targets if metadata else {}, "filesystem_requirement": "case_sensitive" if case_sensitive_output else "portable_casefold", "rustdoc_flags": environment["RUSTDOCFLAGS"] if metadata else None, "api_command": [part if part != str(target_dir) else "<fresh-build-directory>" for part in command], "api_postprocess": {"rule": "no-source scope: rustdoc Source anchors whose source page is absent are removed; any remaining source-page reference refuses the build", "source_anchors_removed": source_anchors_removed} if metadata else None, "native_report_scope": "guide/ only; rustdoc, notices and source archive are separately copied products where selected", "source_inventory": binding(stage / "SOURCE.json"), "files": files, "self_exclusion": "ASSEMBLY.json inventories every other regular file. Its exact digest is emitted to stdout; no recursive self-digest is asserted.", "limits": {"files": MAX_FILES, "per_file_bytes": MAX_FILE, "assembly_bytes": MAX_TOTAL, "uncompressed_source_bytes": MAX_SOURCE}, "qualification": "not_claimed", "domain_acceptance": "not_recorded", "publication": "not_authorized"})
        expected = inventory(stage)
        if {name: item for name, item in expected.items() if name != "ASSEMBLY.json"} != files:
            raise RuntimeError("final assembly differs from its frozen complete inventory")
        # NEW output only, with exclusive parent custody required. There is no
        # old-tree deletion, automatic retry, publication or server activation.
        require_new(output)
        stage.rename(output)
        if inventory(output) != expected:
            raise RuntimeError("exposed assembly differs; retain it for explicit inspection")
        summary = {"entrypoint": "index.html" if profile == "guide" else str(output / "index.html"), "guide_entrypoint": "guide/index.html", "profile": profile, "assembly": binding(output / "ASSEMBLY.json"), "files": len(expected), "qualification": "not_claimed"}
        if cache is not None:
            summary["incremental"] = outcomes
        print(json.dumps(summary, sort_keys=True))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, help="NEW dedicated output (guide default: target/guide); never replaces prior documentation")
    parser.add_argument("--profile", choices=("guide", "full"), default="full",
                        help="guide: native manuals and exact sources only; full (default): also build all workspace/dependency APIs and notices")
    parser.add_argument("--regen-binary", type=Path,
                        help="Use this regen executable, then REGEN_BIN, then the workspace build")
    parser.add_argument("--guide-library", type=Path,
                        help="Render with this trusted regen-docs library; retain the product's original sources separately")
    parser.add_argument("--api-scope", choices=tuple(API_SCOPES), default="private",
                        help="full profile only. private (default): every workspace and dependency API with private items and source pages; "
                             "public: the deployed scope, public items of the workspace packages without dependencies or source pages")
    parser.add_argument("--case-sensitive-output", action="store_true",
                        help="Require an exercised case-sensitive filesystem and preserve exact rustdoc names; recipients must use case-sensitive storage too")
    parser.add_argument("--cache", type=Path,
                        help="Explicit persistent cache: reuse the API tree and the native guide while none of their declared inputs changed")
    parser.add_argument("--evidence", choices=EVIDENCE, default="none",
                        help="none (default): the guide's pages and downloads only; complete: also keep the guide's records "
                             "(index, page reports, adapter record and native inputs) in the assembly for source inspection")
    args = parser.parse_args()
    if args.output is None:
        if args.profile != "guide":
            parser.error("--output is required for a full build")
        args.output = DEFAULT_GUIDE_OUTPUT
    build(args.output, args.case_sensitive_output, args.profile, args.regen_binary, args.cache, args.api_scope, args.evidence, args.guide_library)


if __name__ == "__main__":
    try:
        main()
    except RuntimeError as error:
        sys.exit(str(error))
