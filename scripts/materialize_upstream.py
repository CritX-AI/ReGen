#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Materialize the pinned upstream test material that this repository does not carry.

Usage: python3 scripts/materialize_upstream.py [--suite NAME]... [--output DIRECTORY] [--offline] [--list]

The repository keeps pins only: source repository, exact revision, archive URL,
archive size and SHA-256, license, attribution, and a digest manifest of every
file a materialization contains. This command is the only place that uses the
network. For each selected suite it

- downloads each pinned archive from its recorded HTTPS URL, sending a fixed
  user agent and nothing else: no credentials, cookies or local information,
  no redirects;
- verifies the archive size and SHA-256 before opening it;
- reads only the selected members, each a regular file admitted by tarfile's
  data filter, and derives the recorded derived files; nothing is executed;
- verifies every resulting file against the digest manifest in a new empty
  staging directory and only then moves the suite into place.

Any mismatch is a refusal with a nonzero exit and no partial suite. A suite
that is already materialized is re-verified file by file without the network.
The output directory (default .regen-upstream at the repository root, or
REGEN_UPSTREAM_DIR) is ignored by git and by every source inventory.
"""
import argparse
import hashlib
import http.client
import json
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import stat
import sys
import tarfile
import tempfile
import urllib.request
from urllib.parse import urlsplit

ROOT = Path(__file__).resolve().parents[1]
PIN_FORMAT = "regen.upstream-pins/1"
FILES_FORMAT = "regen.upstream-files/1"
PIN_FILES = (
    "crates/regen-formats/tests/upstream/sources.json",
    "crates/regen-formats/tests/upstream-requirements/sources.json",
    "crates/regen-render/tests/upstream/sources.json",
    "extensions/regen-assets/conformance/tests/upstream/sources.json",
)
# Unmodified registry archives behind the vendored forks; each manifest pins
# the registry download URL, size and SHA-256 of its packages.
PROVENANCE_FILES = (
    "crates/regen-formats/source-provenance/manifest.json",
    "crates/regen-render/source-provenance/manifest.json",
    "providers/site-images/source-provenance/manifest.json",
)
CRATES = "crates"
OUTPUT = ".regen-upstream"
# files.pythonhosted.org serves immutable release archives by digest path; it is contacted only for a suite pinned there.
HOSTS = frozenset({"codeload.github.com", "raw.githubusercontent.com", "static.crates.io", "files.pythonhosted.org"})
XML_SUITE_URL = "https://www.w3.org/XML/Test/xmlts20130923.tar.gz"
# Suites recorded before their archives were fetched: listed, never downloaded. None is recorded today; the
# file is read where it exists.
PENDING_FORMAT = "regen.upstream-pins-pending/1"
PENDING_FILES = ("crates/regen-formats/tests/upstream-pending.json",)
# A suite that is pinned and awaits the owner's review of its provenance or licence as test input.
REVIEW_STATE = "awaiting_owner_review"
USER_AGENT = "regen-upstream-materializer"
MAX_ARCHIVE = 128 * 1024 * 1024
MAX_FILE = 16 * 1024 * 1024
MAX_FILES = 16384
NAME = re.compile(r"[a-z0-9][a-z0-9._-]{0,63}")
SHA256 = re.compile(r"[0-9a-f]{64}")
REVISION = re.compile(r"[0-9a-f]{40}")
EXAMPLE_FENCE = "`" * 32


class Refusal(Exception):
    """A pin, archive, member or file differs from what the repository records."""


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def require(condition, message):
    if not condition:
        raise Refusal(message)


def relative_path(value, first=None):
    """Return a normalized relative POSIX path or refuse."""
    require(isinstance(value, str) and 0 < len(value) <= 512 and "\\" not in value and "\0" not in value,
            f"unsafe path: {value!r}")
    path = PurePosixPath(value)
    require(not path.is_absolute() and path.as_posix() == value and all(part not in {".", ".."} for part in path.parts),
            f"unsafe path: {value!r}")
    require(first is None or (len(path.parts) > 1 and path.parts[0] == first), f"path outside suite {first}: {value!r}")
    return path


def binding(value, context):
    require(isinstance(value.get("bytes"), int) and not isinstance(value["bytes"], bool) and value["bytes"] >= 0,
            f"{context}: size is not recorded")
    require(isinstance(value.get("sha256"), str) and SHA256.fullmatch(value["sha256"]) is not None,
            f"{context}: SHA-256 is not recorded")


def pinned_url(url, context):
    require(isinstance(url, str), f"{context}: URL is not recorded")
    parts = urlsplit(url)
    require(parts.scheme == "https" and (parts.hostname in HOSTS or url == XML_SUITE_URL) and parts.port is None
            and parts.username is None and parts.password is None and not parts.query and not parts.fragment,
            f"{context}: not a plain HTTPS URL on a pinned host: {url!r}")


def archive_pin(value, context):
    require(isinstance(value, dict) and value.get("kind") in {"tar.gz", "file"}, f"{context}: unknown archive kind")
    pinned_url(value.get("url"), context)
    binding(value, context)
    require(value["bytes"] <= MAX_ARCHIVE, f"{context}: archive exceeds the size bound")
    return {key: value[key] for key in ("kind", "url", "bytes", "sha256")}


def load_json(path):
    with path.open("rb") as stream:
        return json.loads(stream.read(MAX_FILE + 1)[:MAX_FILE].decode("utf-8"))


def load_suite(directory, pin, origin):
    name = pin.get("suite")
    require(isinstance(name, str) and NAME.fullmatch(name) is not None and name != CRATES, f"{origin}: suite name")
    context = f"{origin}: {name}"
    for key in ("repository", "license", "attribution", "selection"):
        require(isinstance(pin.get(key), str) and pin[key], f"{context}: {key} is not recorded")
    require(pin["repository"].startswith("https://"), f"{context}: repository is not an HTTPS URL")
    require(isinstance(pin.get("archives"), list) and pin["archives"], f"{context}: no archive is pinned")
    if "revision" in pin or "release" not in pin:
        require(isinstance(pin.get("revision"), str) and REVISION.fullmatch(pin["revision"]) is not None,
                f"{context}: revision is not an exact commit")
    else:
        # A release archive of a project without a commit to name: the registry serves it under its digest path.
        require(isinstance(pin["release"], str) and 0 < len(pin["release"]) <= 64
                and all(isinstance(value, dict) and (urlsplit(str(value.get("url"))).hostname == "files.pythonhosted.org"
                        or value.get("url") == XML_SUITE_URL) for value in pin["archives"]),
                f"{context}: a suite without a commit needs a pinned release archive")
    review = pin.get("review")
    require(review is None or (isinstance(review, dict) and review.get("state") == REVIEW_STATE and isinstance(review.get("subject"), str) and review["subject"]),
            f"{context}: review is not a recorded state with its subject")
    archives = {}
    for value in pin["archives"]:
        ident = value.get("id") if isinstance(value, dict) else None
        require(isinstance(ident, str) and NAME.fullmatch(ident) is not None and ident not in archives,
                f"{context}: archive identity")
        archives[ident] = archive_pin(value, f"{context}: archive {ident}")
    manifest = load_json(directory / relative_path(pin.get("files"), name))
    require(manifest.get("format") == FILES_FORMAT and manifest.get("suite") == name, f"{context}: digest manifest format")
    files = manifest.get("files")
    require(isinstance(files, list) and 0 < len(files) <= MAX_FILES, f"{context}: digest manifest is empty or too large")
    seen = []
    for entry in files:
        require(isinstance(entry, dict), f"{context}: digest manifest entry")
        relative_path(entry.get("path"), name)
        binding(entry, f"{context}: {entry['path']}")
        require(entry["bytes"] <= MAX_FILE, f"{context}: {entry['path']} exceeds the size bound")
        require(entry.get("archive") in archives, f"{context}: {entry['path']} names no pinned archive")
        if archives[entry["archive"]]["kind"] == "tar.gz":
            relative_path(entry.get("member"))
        else:
            require("member" not in entry and "derive" not in entry, f"{context}: {entry['path']} is a whole pinned file")
        require(entry.get("derive") in {None, "commonmark-example", "html5lib-cases"}, f"{context}: unknown derivation")
        seen.append(entry["path"])
    require(seen == sorted(set(seen)), f"{context}: digest manifest paths are not unique and sorted")
    require(len({path.casefold() for path in seen}) == len(seen), f"{context}: paths collide without case")
    require(manifest.get("count") == len(files) and manifest.get("bytes") == sum(entry["bytes"] for entry in files),
            f"{context}: digest manifest totals differ")
    license_file = pin.get("license_file")
    require(isinstance(license_file, dict), f"{context}: license file binding is not recorded")
    recorded = next((entry for entry in files if entry["path"] == license_file.get("path")), None)
    require(recorded is not None and (recorded["bytes"], recorded["sha256"]) == (license_file.get("bytes"), license_file.get("sha256")),
            f"{context}: license file is not bound by the digest manifest")
    return {"suite": name, "origin": origin, "repository": pin["repository"], "revision": pin.get("revision") or f"release {pin['release']}",
            "license": pin["license"], "archives": archives, "files": files, "review": review}


def load_crates(root):
    """One suite of unmodified registry archives, from the source-provenance manifests."""
    archives, files = {}, []
    for origin in PROVENANCE_FILES:
        for package in load_json(root / origin)["packages"]:
            context = f"{origin}: {package.get('name')}"
            path = relative_path(package.get("archive"), CRATES)
            require(len(path.parts) == 2 and NAME.fullmatch(path.name) is not None and path.name not in archives
                    and path.name == f"{package['name']}-{package['upstream']}.crate", f"{context}: archive name")
            pin = archive_pin({**package, "kind": "file"}, context)
            require(pin["url"] == f"https://static.crates.io/crates/{package['name']}/{path.name}",
                    f"{context}: not the registry download URL")
            archives[path.name] = pin
            files.append({"path": path.as_posix(), "bytes": pin["bytes"], "sha256": pin["sha256"], "archive": path.name})
    files.sort(key=lambda entry: entry["path"])
    return {"suite": CRATES, "origin": ", ".join(PROVENANCE_FILES), "repository": "https://crates.io",
            "revision": None, "license": "per package", "archives": archives, "files": files, "review": None}


def load_pins(root=ROOT):
    """Read and validate every pin; return suites by name. Uses no network."""
    suites = {}
    for origin in PIN_FILES:
        pins = load_json(root / origin)
        require(pins.get("format") == PIN_FORMAT and isinstance(pins.get("suites"), list) and pins["suites"],
                f"{origin}: not a {PIN_FORMAT} file")
        for pin in pins["suites"]:
            suite = load_suite((root / origin).parent, pin, origin)
            require(suite["suite"] not in suites, f"{origin}: duplicate suite {suite['suite']}")
            suites[suite["suite"]] = suite
    suites[CRATES] = load_crates(root)
    return suites


def load_pending(root=ROOT):
    """Read the suites recorded as pending; return them by name. A pending suite has a repository and a
    revision and lacks a digest a materialization needs. Uses no network."""
    pending = {}
    for origin in PENDING_FILES:
        if not (root / origin).is_file():
            continue
        pins = load_json(root / origin)
        require(pins.get("format") == PENDING_FORMAT and isinstance(pins.get("suites"), list), f"{origin}: not a {PENDING_FORMAT} file")
        for pin in pins["suites"]:
            name = pin.get("suite")
            require(isinstance(name, str) and NAME.fullmatch(name) is not None and name != CRATES and name not in pending, f"{origin}: suite name")
            context = f"{origin}: {name}"
            for key in ("repository", "license", "selection"):
                require(isinstance(pin.get(key), str) and pin[key], f"{context}: {key} is not recorded")
            missing = pin.get("pending")
            require(isinstance(missing, list) and missing and all(isinstance(item, str) and item for item in missing), f"{context}: what is pending is not recorded")
            require(isinstance(pin.get("archives"), list) and pin["archives"], f"{context}: no archive is recorded")
            for archive in pin["archives"]:
                require(isinstance(archive, dict), f"{context}: archive")
                pinned_url(archive.get("url"), context)
            pending[name] = {"suite": name, "origin": origin, "repository": pin["repository"], "revision": pin.get("revision"), "license": pin["license"], "pending": missing}
    return pending


def proxies():
    selected = urllib.request.getproxies()
    for value in selected.values():
        parts = urlsplit(value if "://" in value else "//" + value)
        require(parts.username is None and parts.password is None,
                "the configured proxy carries credentials; this command sends none")
    return selected


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, request, stream, code, message, headers, new_url):
        raise Refusal(f"{request.full_url}: redirected; only the pinned URL is fetched")


def fetch(url, destination, expected_bytes):
    """Download one pinned URL into a new file; bounded by the pinned size."""
    pinned_url(url, "download")
    opener = urllib.request.build_opener(urllib.request.ProxyHandler(proxies()), NoRedirect())
    request = urllib.request.Request(url, headers={"User-Agent": USER_AGENT, "Accept": "*/*"})
    received = 0
    try:
        with opener.open(request, timeout=120) as response, destination.open("xb") as output:
            while chunk := response.read(min(1 << 20, expected_bytes - received + 1)):
                received += len(chunk)
                require(received <= expected_bytes, f"{url}: larger than the pinned {expected_bytes} bytes")
                output.write(chunk)
    except (OSError, http.client.HTTPException) as error:
        raise Refusal(f"{url}: pin unavailable: {type(error).__name__}: {error}") from error


def commonmark_examples(spec):
    """Example pairs as in upstream get_tests(): same framing, visible arrow decoded to TAB."""
    examples, markdown, html, state = [], [], [], 0
    for line in spec.decode("utf-8").splitlines(keepends=True):
        stripped = line.strip()
        if stripped == EXAMPLE_FENCE + " example":
            state = 1
        elif state == 2 and stripped == EXAMPLE_FENCE:
            examples.append({"markdown": "".join(markdown).replace("→", "\t").encode("utf-8"),
                             "html": "".join(html).replace("→", "\t").encode("utf-8")})
            state, markdown, html = 0, [], []
        elif stripped == "." and state == 1:
            state = 2
        elif state == 1:
            markdown.append(line)
        elif state == 2:
            html.append(line)
    require(state == 0, "CommonMark specification ends inside an example")
    return examples


def html5lib_cases(source, cases):
    """Selected one-based tree-construction cases, each followed by its separating blank line."""
    blocks = source.decode("utf-8").split("\n#data\n")
    require(blocks[0].startswith("#data\n"), "html5lib source does not start with a case")
    blocks = [blocks[0]] + ["#data\n" + block for block in blocks[1:]]
    require(isinstance(cases, list) and cases and all(isinstance(case, int) and 1 <= case <= len(blocks) for case in cases),
            "html5lib case selection is outside the source")
    return "".join(blocks[case - 1] + "\n" for case in cases).encode("utf-8")


def read_members(path, wanted, staging):
    """Read the wanted regular members of one verified tar.gz; nothing else is extracted."""
    found = {}
    with tarfile.open(path, mode="r:gz") as archive:
        root = None
        for member in archive:
            parts = PurePosixPath(member.name).parts
            require(bool(parts) and not PurePosixPath(member.name).is_absolute() and ".." not in parts,
                    f"unsafe archive member: {member.name!r}")
            root = root or parts[0]
            require(parts[0] == root, f"archive has more than one top-level directory: {member.name!r}")
            name = "/".join(parts[1:])
            if name not in wanted:
                continue
            require(name not in found, f"archive member occurs twice: {name}")
            # The data filter refuses links, devices and names leaving the staging directory.
            try:
                tarfile.data_filter(member, str(staging))
            except tarfile.FilterError as error:
                raise Refusal(f"archive member is not admitted: {name}: {error}") from error
            require(member.isreg() and 0 <= member.size <= wanted[name], f"archive member is not a bounded regular file: {name}")
            with archive.extractfile(member) as stream:
                found[name] = stream.read(wanted[name] + 1)
            require(len(found[name]) == member.size, f"archive member is truncated: {name}")
    missing = sorted(set(wanted) - set(found))
    require(not missing, f"archive lacks selected member: {missing[:1]}")
    return found


def produce(suite, sources, staging):
    """Bytes of every manifest file, from verified archives only."""
    members = {}
    for ident, archive in suite["archives"].items():
        if archive["kind"] != "tar.gz":
            continue
        wanted = {}
        for entry in suite["files"]:
            if entry["archive"] == ident:
                bound = MAX_FILE if entry.get("derive") else entry["bytes"]
                wanted[entry["member"]] = max(bound, wanted.get(entry["member"], 0))
        members[ident] = read_members(sources[ident], wanted, staging)
    derived = {}
    for entry in suite["files"]:
        if suite["archives"][entry["archive"]]["kind"] == "file":
            yield entry, sources[entry["archive"]].read_bytes()
            continue
        source = members[entry["archive"]][entry["member"]]
        rule = entry.get("derive")
        if rule is None:
            yield entry, source
            continue
        if "member_sha256" in entry:
            require(sha256(source) == entry["member_sha256"], f"{entry['member']}: derivation source differs from its pin")
        key = (entry["archive"], entry["member"])
        if rule == "commonmark-example":
            examples = derived.setdefault(key, commonmark_examples(source))
            number = entry.get("example")
            require(isinstance(number, int) and 1 <= number <= len(examples) and entry.get("part") in {"markdown", "html"},
                    f"{entry['path']}: example is outside the specification")
            yield entry, examples[number - 1][entry["part"]]
        else:
            yield entry, html5lib_cases(source, entry.get("cases"))


def check_file(path, entry, context):
    status = os.lstat(path)
    require(stat.S_ISREG(status.st_mode), f"{context}: {entry['path']} is not a regular file")
    require(status.st_size == entry["bytes"], f"{context}: {entry['path']} has {status.st_size} bytes, pinned {entry['bytes']}")
    with open(path, "rb") as stream:
        actual = hashlib.file_digest(stream, "sha256").hexdigest()
    require(actual == entry["sha256"], f"{context}: {entry['path']} has SHA-256 {actual}, pinned {entry['sha256']}")


def verify_suite(suite, output):
    """Re-verify an existing materialization: every pinned file, and nothing else. Uses no network."""
    name = suite["suite"]
    directory = output / name
    require(not directory.is_symlink() and directory.is_dir(), f"{name}: not materialized in {output}")
    expected = {entry["path"]: entry for entry in suite["files"]}
    present = set()
    for current, directories, files in os.walk(directory, followlinks=False):
        for entry in directories:
            require(not os.path.islink(os.path.join(current, entry)), f"{name}: materialization contains a link: {entry}")
        for entry in files:
            path = Path(current) / entry
            relative = path.relative_to(output).as_posix()
            require(relative in expected, f"{name}: unpinned file in materialization: {relative}")
            check_file(path, expected[relative], name)
            present.add(relative)
    missing = sorted(set(expected) - present)
    require(not missing, f"{name}: materialization lacks {len(missing)} pinned file(s), first {missing[:1]}")
    return len(expected), sum(entry["bytes"] for entry in expected.values())


def materialize_suite(suite, output, download=fetch):
    """Build one suite from its pins in a new staging directory; move it into place only when complete."""
    name = suite["suite"]
    output.mkdir(parents=True, exist_ok=True)
    staging = Path(tempfile.mkdtemp(prefix=".partial-", dir=output))
    try:
        downloads, tree = staging / "archives", staging / "tree"
        downloads.mkdir()
        tree.mkdir()
        sources = {}
        for ident, archive in suite["archives"].items():
            sources[ident] = downloads / ident
            download(archive["url"], sources[ident], archive["bytes"])
            # Verified before any reader opens it.
            check_file(sources[ident], {"path": archive["url"], **archive}, f"{name}: archive {ident}")
        for entry, data in produce(suite, sources, tree):
            require(len(data) == entry["bytes"] and sha256(data) == entry["sha256"],
                    f"{name}: {entry['path']} differs from its pinned size or SHA-256")
            destination = tree / entry["path"]
            destination.parent.mkdir(parents=True, exist_ok=True)
            with destination.open("xb") as stream:
                stream.write(data)
        result = verify_suite(suite, tree)
        try:
            os.rename(tree / name, output / name)
        except OSError as error:
            raise Refusal(f"{name}: cannot move the verified suite into place: {error}") from error
        return result
    finally:
        shutil.rmtree(staging, ignore_errors=True)


def default_output(root=ROOT):
    return Path(os.environ.get("REGEN_UPSTREAM_DIR") or root / OUTPUT)


def main(arguments=None, download=fetch):
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--suite", action="append", metavar="NAME", help="suite to materialize or verify; default: every pinned suite")
    parser.add_argument("--output", type=Path, help=f"materialization directory; default: REGEN_UPSTREAM_DIR or {OUTPUT} at the repository root")
    parser.add_argument("--offline", action="store_true", help="never use the network: verify what exists and fail for a suite that is not materialized")
    parser.add_argument("--list", action="store_true", help="print each suite's pin and exit; reads pins only")
    parser.add_argument("--root", type=Path, default=ROOT, help=argparse.SUPPRESS)
    options = parser.parse_args(arguments)
    try:
        suites = load_pins(options.root)
        pending = load_pending(options.root)
        require(not set(suites) & set(pending), "a suite is both pinned and pending")
    except (Refusal, OSError, ValueError, KeyError, TypeError) as error:
        print(f"refused: pins are not well formed: {error}", file=sys.stderr)
        return 1
    unknown = sorted(set(options.suite or ()) - set(suites) - set(pending))
    if unknown:
        parser.error(f"unknown suite {unknown[0]}; pinned: {', '.join(suites)}")
    selected = [suites[name] for name in suites if not options.suite or name in options.suite]
    if options.list:
        for suite in selected:
            print(f"{suite['suite']}: {len(suite['files'])} files, {sum(entry['bytes'] for entry in suite['files'])} bytes, "
                  f"{suite['license']}, {suite['repository']}" + (f" at {suite['revision']}" if suite["revision"] else "")
                  + f"; pins in {suite['origin']}" + (f"; {REVIEW_STATE}: {suite['review']['subject']}" if suite.get("review") else ""))
        for name, entry in pending.items():
            if not options.suite or name in options.suite:
                print(f"{name}: pending ({'; '.join(entry['pending'])}), {entry['license']}, {entry['repository']} at {entry['revision']}; recorded in {entry['origin']}")
        return 0
    output = (options.output or default_output(options.root)).absolute()
    failed = False
    for name in options.suite or ():
        if name in pending:
            failed = True
            print(f"refused: {name}: recorded as pending in {pending[name]['origin']} ({'; '.join(pending[name]['pending'])}); nothing is downloaded for a pending pin", file=sys.stderr)
    for suite in selected:
        name = suite["suite"]
        try:
            if (output / name).exists() or (output / name).is_symlink():
                count, size = verify_suite(suite, output)
                print(f"{name}: verified {count} files, {size} bytes, in {output / name}; no network used")
            elif options.offline:
                raise Refusal(f"{name}: not materialized in {output}; run without --offline to download its pinned archive")
            else:
                count, size = materialize_suite(suite, output, download)
                print(f"{name}: materialized {count} files, {size} bytes, in {output / name}")
        except (Refusal, OSError, tarfile.TarError, EOFError, UnicodeError) as error:
            failed = True
            print(f"refused: {error if isinstance(error, Refusal) else f'{name}: {type(error).__name__}: {error}'}", file=sys.stderr)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
