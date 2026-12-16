#!/usr/bin/env python3
"""Upstream pins: well formed, no artifact beside them, only verified bytes materialized. No network."""
import contextlib
import hashlib
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile
import unittest
from unittest.mock import patch

import materialize_upstream as upstream
import documentation_sources

ROOT = Path(__file__).resolve().parents[1]
FORMAT_SUITES = {"json": 318, "yaml": 402, "toml": 680, "commonmark": 652, "xml": 1137, "csv-spectrum": 12}
# Everything the repository keeps where upstream material used to be.
PIN_ROOTS = {
    "crates/regen-formats/tests/upstream": {"NOTICE", "sources.json"} | {
        f"{suite}/{name}" for suite in FORMAT_SUITES for name in ("cases.json", "files.json")},
    "crates/regen-render/tests/upstream": {"NOTICE", "sources.json", "tera-selection.json", "html5lib/manifest.json",
                                           "html5lib/files.json", "html5lib/divergences.json"},
    "extensions/regen-assets/conformance/tests/upstream": {"NOTICE", "sources.json", "esbuild-cases.json", "manifest.json",
                                                           "esbuild/files.json", "sass-spec/files.json"},
    "crates/regen-formats/source-provenance": {"manifest.json", "regenerate.py", "eof-block-scalar.patch"},
    "crates/regen-render/source-provenance": {"manifest.json", "regenerate.py", "instrumentation.patch"},
    # Git attributes pin the patch and manifest line endings.
    "providers/site-images/source-provenance": {".gitattributes", "manifest.json", "regenerate.py", "image.patch", "zune-jpeg.patch"},
}


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def bindings(value):
    """Every {path, bytes, sha256} binding nested in a case."""
    if isinstance(value, dict):
        if {"path", "bytes", "sha256"} <= set(value):
            yield value["path"], (value["bytes"], value["sha256"])
        for item in value.values():
            yield from bindings(item)


class RepositoryPins(unittest.TestCase):
    def test_pins_and_digest_manifests_are_well_formed(self):
        suites = upstream.load_pins(ROOT)
        # The requirements suites have their own pin file; two of them await the owner's review and may be dropped.
        requirements = {"reqif": 69, "reqif-tools": 21, "sphinx-needs": 505, "docutils": 74, "sysml": 407, "sysml-api": 33}
        self.assertEqual(set(suites) - set(requirements), {*FORMAT_SUITES, "html5lib", "esbuild", "sass-spec", "crates"})
        self.assertLessEqual({"reqif", "sphinx-needs", "docutils"}, set(suites))
        self.assertEqual({name: len(suite["files"]) for name, suite in suites.items()},
                         {"json": 320, "yaml": 1888, "toml": 897, "commonmark": 1306, "xml": 1196, "csv-spectrum": 25, "html5lib": 61, "esbuild": 3, "sass-spec": 4, "crates": 11,
                          **{name: count for name, count in requirements.items() if name in suites}})
        for name, count in FORMAT_SUITES.items():
            pinned = {entry["path"]: (entry["bytes"], entry["sha256"]) for entry in suites[name]["files"]}
            manifest = json.loads((ROOT / "crates/regen-formats/tests/upstream" / name / "cases.json").read_bytes())
            self.assertEqual((len(manifest["cases"]), manifest["case_matching"]["selected_cases"]), (count, count))
            bound = dict(pair for case in manifest["cases"] for pair in bindings(case))
            self.assertTrue(bound)
            # A case may bind only files that a materialization contains, at the pinned digest.
            self.assertEqual({path: pinned.get(path) for path in bound}, bound)
        html = json.loads((ROOT / "crates/regen-render/tests/upstream/html5lib/manifest.json").read_bytes())
        material = {entry["member"]: (entry["bytes"], entry["sha256"])
                    for entry in suites["html5lib"]["files"][1:]}
        selected = {entry["path"]: (entry["bytes"], entry["sha256"]) for entry in html["files"]}
        self.assertEqual(material, selected)
        self.assertEqual(sum(entry["cases"] for entry in html["files"]), html["case_count"])
        assets = ROOT / "extensions/regen-assets/conformance/tests/upstream"
        pinned = {entry["path"]: entry["sha256"] for name in ("esbuild", "sass-spec") for entry in suites[name]["files"]}
        cases = json.loads((assets / "esbuild-cases.json").read_bytes())
        self.assertEqual(len(cases), 24)
        for case in cases:
            # Line references and digests only: no upstream statement, input or expected output.
            self.assertEqual(set(case) & {"upstream_statement", "input", "expected_output"}, set())
            self.assertEqual(pinned["esbuild/" + case["source"]], case["source_sha256"])
        archives = json.loads((assets / "manifest.json").read_bytes())["sass_archives"]
        self.assertEqual([pinned[archive["materialized"]] for archive in archives], [archive["sha256"] for archive in archives])

    def test_pin_directories_hold_pins_only(self):
        for directory, allowed in PIN_ROOTS.items():
            present = {path.relative_to(ROOT / directory).as_posix() for path in (ROOT / directory).rglob("*") if path.is_file()}
            # Cache directories are never a source path; everything else must be a pin.
            present = {name for name in present if not any(part.casefold() in documentation_sources.FORBIDDEN for part in name.split("/"))}
            self.assertEqual(present, allowed, directory)

    def test_no_upstream_artifact_is_tracked(self):
        if not (ROOT / ".git").exists() or shutil.which("git") is None:
            self.skipTest("not a git checkout; test_pin_directories_hold_pins_only covers the source tree")
        tracked = subprocess.check_output(["git", "ls-files", "-z", "--", *PIN_ROOTS, ":(glob)**/*.crate"], cwd=ROOT).decode("utf-8")
        # A file deleted from the working tree stays in the index until its deletion is committed.
        present = sorted(name for name in filter(None, tracked.split("\0")) if (ROOT / name).exists())
        allowed = {f"{directory}/{name}" for directory, names in PIN_ROOTS.items() for name in names}
        self.assertEqual([name for name in present if name not in allowed], [])

    def test_a_materialization_is_never_a_source_path(self):
        ignore = ROOT / ".gitignore"
        if ignore.exists():  # absent from an extracted source archive, which has no git either
            self.assertIn("**/" + upstream.OUTPUT + "/", ignore.read_text(encoding="utf-8").splitlines())
        with self.assertRaisesRegex(RuntimeError, "private, generated, or cache path"):
            documentation_sources.public_path(upstream.OUTPUT + "/commonmark/spec.txt")
        self.assertEqual(upstream.default_output(ROOT), ROOT / upstream.OUTPUT)

    def test_notices_state_each_suite_license_and_revision(self):
        for directory in ("crates/regen-formats/tests/upstream", "crates/regen-formats/tests/upstream-requirements", "crates/regen-render/tests/upstream",
                          "extensions/regen-assets/conformance/tests/upstream"):
            notice = " ".join((ROOT / directory / "NOTICE").read_text(encoding="utf-8").split())
            for pin in json.loads((ROOT / directory / "sources.json").read_bytes())["suites"]:
                self.assertIn(pin.get("revision") or "release " + pin["release"], notice, pin["suite"])
                self.assertIn(pin["attribution"].split(";")[0], notice, pin["suite"])


SPEC = ("# Tabs\n\n" + "`" * 32 + " example\n→foo\n.\n<pre>foo</pre>\n" + "`" * 32 + "\n\n"
        "## Lists\n\n" + "`" * 32 + " example\n- a\n.\n<ul>\n<li>a</li>\n</ul>\n" + "`" * 32 + "\n").encode()
TREE = b"#data\none\n#errors\n#document\n| one\n\n#data\ntwo\n#errors\n#document\n| two\n\n#data\nthree\n#errors\n#document\n| three\n"


class PendingPins(unittest.TestCase):
    def test_the_requirements_suites_are_pinned_and_none_is_pending(self):
        pins = upstream.load_pins()
        self.assertEqual(upstream.load_pending(), {})
        self.assertLessEqual({"reqif", "reqif-tools", "sphinx-needs", "docutils", "sysml", "sysml-api"}, set(pins))
        # A release archive has no commit: it is pinned by its digest on the registry's host, and nowhere else.
        self.assertEqual(pins["docutils"]["revision"], "release 0.23")
        self.assertEqual({name for name, suite in pins.items() if suite["review"]}, {"reqif-tools", "sysml"})
        listed = io.StringIO()
        with contextlib.redirect_stdout(listed):
            self.assertEqual(upstream.main(["--list", "--suite", "sysml", "--suite", "docutils"]), 0)
        self.assertIn("awaiting_owner_review: EPL-2.0", listed.getvalue())
        self.assertIn("docutils: 74 files", listed.getvalue())

    def test_a_pending_suite_is_listed_and_never_downloaded(self):
        def download(*arguments):
            raise AssertionError("a pending pin is never downloaded")
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            for origin in upstream.PIN_FILES + upstream.PROVENANCE_FILES:
                (root / origin).parent.mkdir(parents=True, exist_ok=True)
                shutil.copytree((ROOT / origin).parent, (root / origin).parent, dirs_exist_ok=True)
            entry = {"suite": "later", "repository": "https://example.org/x", "revision": "1", "license": "MIT", "selection": "all",
                     "archives": [{"url": "https://codeload.github.com/o/r/tar.gz/1"}], "pending": ["archive size and SHA-256"]}
            (root / upstream.PENDING_FILES[0]).write_text(json.dumps({"format": upstream.PENDING_FORMAT, "suites": [entry]}))
            listed, refused = io.StringIO(), io.StringIO()
            with contextlib.redirect_stdout(listed):
                self.assertEqual(upstream.main(["--list", "--suite", "later", "--root", str(root)], download), 0)
            self.assertIn("later: pending (", listed.getvalue())
            output = root / "out"
            output.mkdir()
            with contextlib.redirect_stderr(refused):
                self.assertEqual(upstream.main(["--suite", "later", "--output", str(output), "--root", str(root)], download), 1)
            self.assertEqual(os.listdir(output), [])
            self.assertIn("refused: later: recorded as pending", refused.getvalue())

    def test_a_pending_file_admits_only_pinned_hosts_and_says_what_is_missing(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "crates/regen-formats/tests").mkdir(parents=True)
            target = root / upstream.PENDING_FILES[0]
            entry = {"suite": "sample", "repository": "https://example.org/x", "revision": "1", "license": "MIT", "selection": "all",
                     "archives": [{"url": "https://codeload.github.com/o/r/tar.gz/1"}], "pending": ["archive size and SHA-256"]}
            target.write_text(json.dumps({"format": upstream.PENDING_FORMAT, "suites": [entry]}))
            self.assertEqual(set(upstream.load_pending(root)), {"sample"})
            for broken in ({**entry, "pending": []}, {**entry, "archives": [{"url": "https://example.org/a.tar.gz"}]}, {**entry, "archives": []}):
                target.write_text(json.dumps({"format": upstream.PENDING_FORMAT, "suites": [broken]}))
                with self.assertRaises(upstream.Refusal):
                    upstream.load_pending(root)


class Materializer(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        # The fixture repository has two pin files, however many the real one has.
        self.enterContext(patch.object(upstream, "PIN_FILES", upstream.PIN_FILES[:2]))
        self.output = self.root / "materialized"
        self.served = {}
        self.requests = []
        archive = self.tar({"LICENSE": b"Fixture license\n", "data/a.txt": b"alpha\n", "spec.txt": SPEC,
                            "tree/tests.dat": TREE, "link": ("symlink", "data/a.txt"), "hard": ("hardlink", "top/data/a.txt")})
        crate = b"fixture crate archive"
        files = [
            self.entry("demo/LICENSE", b"Fixture license\n", member="LICENSE"),
            self.entry("demo/a.upstream", b"alpha\n", member="data/a.txt"),
            self.entry("demo/examples/001.md", b"\tfoo\n", member="spec.txt", derive="commonmark-example", example=1, part="markdown"),
            self.entry("demo/examples/002.html", b"<ul>\n<li>a</li>\n</ul>\n", member="spec.txt", derive="commonmark-example", example=2, part="html"),
            self.entry("demo/notice", b"separate notice\n", archive="notice"),
            self.entry("demo/selection.dat", b"#data\none\n#errors\n#document\n| one\n\n#data\nthree\n#errors\n#document\n| three\n\n",
                       member="tree/tests.dat", member_sha256=sha256(TREE), derive="html5lib-cases", cases=[1, 3]),
        ]
        self.pin = {"suite": "demo", "repository": "https://github.com/example/demo", "revision": "a" * 40, "license": "MIT",
                    "attribution": "Copyright (c) fixture authors; MIT.", "selection": "fixture selection",
                    "license_file": {key: files[0][key] for key in ("path", "bytes", "sha256")},
                    "archives": [self.serve("source", "tar.gz", "https://codeload.github.com/example/demo/tar.gz/" + "a" * 40, archive),
                                 self.serve("notice", "file", "https://raw.githubusercontent.com/example/demo/" + "b" * 40 + "/NOTICE", b"separate notice\n")],
                    "files": "demo/files.json", "cases": "demo/cases.json"}
        self.files = files
        self.write_pins()
        package = self.serve(None, None, "https://static.crates.io/crates/fixture/fixture-1.0.0.crate", crate)
        for origin in upstream.PROVENANCE_FILES:
            packages = [{"name": "fixture", "upstream": "1.0.0", "archive": "crates/fixture-1.0.0.crate", **package}] if "formats" in origin else []
            self.put(origin, json.dumps({"packages": packages}))
        self.put(upstream.PIN_FILES[1], json.dumps({"format": upstream.PIN_FORMAT, "suites": [{
            **self.pin, "suite": "other", "files": "other/files.json",
            "license_file": {"path": "other/LICENSE", "bytes": 16, "sha256": sha256(b"Fixture license\n")}}]}))
        self.put(str(Path(upstream.PIN_FILES[1]).parent / "other/files.json"), json.dumps({
            "format": upstream.FILES_FORMAT, "suite": "other", "count": 1, "bytes": 16,
            "files": [self.entry("other/LICENSE", b"Fixture license\n", member="LICENSE")]}))

    def tar(self, members):
        stream = io.BytesIO()
        with tarfile.open(fileobj=stream, mode="w:gz") as archive:
            for name, data in members.items():
                item = tarfile.TarInfo("top/" + name)
                if isinstance(data, tuple):
                    item.type, item.linkname = (tarfile.SYMTYPE if data[0] == "symlink" else tarfile.LNKTYPE), data[1]
                    archive.addfile(item)
                else:
                    item.size = len(data)
                    archive.addfile(item, io.BytesIO(data))
        return stream.getvalue()

    def entry(self, path, data, archive="source", **origin):
        return {"path": path, "bytes": len(data), "sha256": sha256(data), "archive": archive, **origin}

    def serve(self, ident, kind, url, data):
        self.served[url] = data
        return {**({"id": ident, "kind": kind} if ident else {}), "url": url, "bytes": len(data), "sha256": sha256(data)}

    def put(self, name, text):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")

    def write_pins(self):
        self.put(upstream.PIN_FILES[0], json.dumps({"format": upstream.PIN_FORMAT, "suites": [self.pin]}))
        self.put(str(Path(upstream.PIN_FILES[0]).parent / "demo/files.json"), json.dumps({
            "format": upstream.FILES_FORMAT, "suite": "demo", "count": len(self.files),
            "bytes": sum(entry["bytes"] for entry in self.files), "files": sorted(self.files, key=lambda entry: entry["path"])}))

    def download(self, url, destination, expected_bytes):
        self.requests.append(url)
        destination.write_bytes(self.served[url])

    def run_command(self, *arguments, download=None):
        errors = io.StringIO()
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(errors):
            code = upstream.main(["--root", str(self.root), "--output", str(self.output), *arguments], download or self.download)
        return code, errors.getvalue()

    def tree(self):
        return {path.relative_to(self.output).as_posix(): path.read_bytes() for path in self.output.rglob("*") if path.is_file()}

    def test_materializes_exactly_the_pinned_files_then_reverifies_without_network(self):
        self.assertEqual(self.run_command(), (0, ""))
        self.assertEqual(self.tree(), {
            "demo/LICENSE": b"Fixture license\n", "demo/a.upstream": b"alpha\n", "demo/examples/001.md": b"\tfoo\n",
            "demo/examples/002.html": b"<ul>\n<li>a</li>\n</ul>\n", "demo/notice": b"separate notice\n",
            "demo/selection.dat": b"#data\none\n#errors\n#document\n| one\n\n#data\nthree\n#errors\n#document\n| three\n\n",
            "other/LICENSE": b"Fixture license\n", "crates/fixture-1.0.0.crate": b"fixture crate archive"})
        self.assertEqual(sorted(path.name for path in self.output.iterdir()), ["crates", "demo", "other"])
        self.assertEqual(len(self.requests), 5)

        def no_network(*_):
            raise AssertionError("an existing materialization must be verified without the network")
        self.assertEqual(self.run_command(download=no_network), (0, ""))
        self.assertEqual(self.run_command("--offline", "--suite", "demo", download=no_network), (0, ""))

    def test_offline_never_downloads_and_reports_what_is_missing(self):
        code, errors = self.run_command("--offline")
        self.assertEqual(code, 1)
        self.assertEqual(self.requests, [])
        self.assertIn("demo: not materialized", errors)
        self.assertFalse(self.output.exists())

    def test_archive_that_differs_from_its_pin_is_never_opened_and_leaves_nothing(self):
        url = self.pin["archives"][0]["url"]
        original = self.served[url]
        # One byte more, one byte changed at the same length, and unrelated bytes.
        for served in (original + b"\0", original[:40] + bytes([original[40] ^ 0xFF]) + original[41:], b"not an archive"):
            with self.subTest(length=len(served)):
                self.served[url] = served
                with patch.object(upstream.tarfile, "open", side_effect=AssertionError("unverified archive opened")):
                    code, errors = self.run_command("--suite", "demo")
                self.assertEqual(code, 1)
                self.assertIn("archive source", errors)
                self.assertEqual(list(self.output.iterdir()), [])

    def test_any_file_that_differs_from_the_digest_manifest_refuses_the_whole_suite(self):
        self.files[1]["sha256"] = "0" * 64
        self.write_pins()
        code, errors = self.run_command()
        self.assertEqual(code, 1)
        self.assertIn("demo/a.upstream differs from its pinned size or SHA-256", errors)
        # The other suites are complete; the refused one left no partial result.
        self.assertEqual(sorted(path.name for path in self.output.iterdir()), ["crates", "other"])

    def test_links_and_missing_members_are_refused(self):
        for member, message in (("link", "not admitted|not a bounded regular file"), ("hard", "not admitted|not a bounded regular file"),
                                ("data/absent.txt", "lacks selected member")):
            with self.subTest(member=member):
                self.files[1]["member"] = member
                self.write_pins()
                code, errors = self.run_command("--suite", "demo")
                self.assertEqual(code, 1)
                self.assertRegex(errors, message)
                self.assertEqual(list(self.output.iterdir()), [])

    def test_derivation_source_and_selection_are_bound(self):
        self.files[5]["member_sha256"] = "1" * 64
        self.write_pins()
        self.assertIn("derivation source differs", self.run_command("--suite", "demo")[1])
        self.files[5]["member_sha256"] = sha256(TREE)
        self.files[5]["cases"] = [4]
        self.write_pins()
        self.assertIn("outside the source", self.run_command("--suite", "demo")[1])
        self.assertEqual(upstream.commonmark_examples(SPEC), [
            {"markdown": b"\tfoo\n", "html": b"<pre>foo</pre>\n"}, {"markdown": b"- a\n", "html": b"<ul>\n<li>a</li>\n</ul>\n"}])
        with self.assertRaises(upstream.Refusal):
            upstream.commonmark_examples(SPEC[:-33])

    def test_changed_extra_missing_or_linked_files_fail_reverification(self):
        self.assertEqual(self.run_command()[0], 0)
        target = self.output / "demo/a.upstream"
        changes = {
            "changed": lambda: target.write_bytes(b"alphA\n"),
            "resized": lambda: target.write_bytes(b"alpha\n\n"),
            "extra": lambda: (self.output / "demo/unpinned.txt").write_bytes(b""),
            "missing": target.unlink,
            "linked": lambda: (target.unlink(), target.symlink_to(self.output / "demo/LICENSE")),
        }
        for name, change in changes.items():
            with self.subTest(change=name):
                shutil.rmtree(self.output)
                self.assertEqual(self.run_command()[0], 0)
                change()
                before = self.tree() if name != "linked" else None
                code, errors = self.run_command("--offline", "--suite", "demo")
                self.assertEqual(code, 1)
                self.assertIn("refused: demo", errors)
                if before is not None:
                    self.assertEqual(self.tree(), before, "a refused materialization is left for inspection, not repaired")

    def test_pins_admit_only_plain_https_urls_safe_paths_and_exact_revisions(self):
        for url in ("http://codeload.github.com/a/b/tar.gz/c", "https://example.invalid/a.tar.gz", "https://user:secret@codeload.github.com/a",
                    "https://codeload.github.com/a?token=secret", "https://codeload.github.com:8443/a", "file:///etc/passwd"):
            with self.subTest(url=url), self.assertRaises(upstream.Refusal):
                upstream.pinned_url(url, "test")
        for path in ("../escape", "/absolute", "demo/../../escape", "demo\\file", "other/file"):
            with self.subTest(path=path), self.assertRaises(upstream.Refusal):
                upstream.relative_path(path, "demo")
        for change in ({"revision": "main"}, {"license": ""}, {"attribution": None}, {"archives": []},
                       {"license_file": {"path": "demo/LICENSE", "bytes": 1, "sha256": "0" * 64}}):
            with self.subTest(change=change):
                original = dict(self.pin)
                self.pin.update(change)
                self.write_pins()
                code, errors = self.run_command("--list")
                self.assertEqual(code, 1)
                self.assertIn("pins are not well formed", errors)
                self.pin = original
        self.write_pins()
        self.files.append(self.entry("demo/A.UPSTREAM", b"alpha\n", member="data/a.txt"))
        self.write_pins()
        self.assertIn("collide without case", self.run_command("--list")[1])

    def test_no_credentials_redirects_or_local_information_are_sent(self):
        with patch.object(upstream.urllib.request, "getproxies", return_value={"https": "http://user:secret@proxy.invalid:3128"}):
            with self.assertRaisesRegex(upstream.Refusal, "sends none"):
                upstream.proxies()
        request = upstream.urllib.request.Request("https://codeload.github.com/a")
        with self.assertRaisesRegex(upstream.Refusal, "redirected"):
            upstream.NoRedirect().redirect_request(request, None, 302, "Found", {}, "https://example.invalid/")
        sent = {}

        class Opener:
            def open(self, request, timeout):
                sent.update(request.header_items())
                return contextlib.closing(io.BytesIO(b"abcdef"))
        with patch.object(upstream.urllib.request, "build_opener", return_value=Opener()), \
                patch.object(upstream.urllib.request, "getproxies", return_value={}):
            upstream.fetch("https://codeload.github.com/a", self.root / "exact", 6)
            with self.assertRaisesRegex(upstream.Refusal, "larger than the pinned"):
                upstream.fetch("https://codeload.github.com/a", self.root / "larger", 5)
        self.assertEqual((self.root / "exact").read_bytes(), b"abcdef")
        self.assertEqual(sent, {"User-agent": upstream.USER_AGENT, "Accept": "*/*"})
        self.assertNotIn(os.environ.get("USER") or "\0", upstream.USER_AGENT)


if __name__ == "__main__":
    unittest.main()
