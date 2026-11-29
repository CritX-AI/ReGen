#!/usr/bin/env python3
"""Exact archive/tree custody regressions; no upstream compiler or source execution."""
import importlib.util
import io
import json
import os
from pathlib import Path
import shutil
import tarfile
import tempfile
import unittest

spec = importlib.util.spec_from_file_location(
    "source_tree", Path(__file__).resolve().parents[1] / "extensions/regen-assets/native/source_tree.py")
source_tree = importlib.util.module_from_spec(spec)
spec.loader.exec_module(source_tree)


@unittest.skipUnless(os.name == "posix", "the selected native preparation policy is POSIX")
class SourceCustody(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        self.root.chmod(0o700)

    def archive(self, name, rows):
        path = self.root / (name + ".tar.gz")
        with tarfile.open(path, "w:gz") as output:
            for member, kind, content in [("", "dir", None), *rows]:
                item = tarfile.TarInfo("subject/" + member)
                item.mode = 0o755 if kind == "dir" else 0o644
                if kind == "dir":
                    item.type = tarfile.DIRTYPE
                elif kind in {"link", "hard"}:
                    item.type = tarfile.SYMTYPE if kind == "link" else tarfile.LNKTYPE
                    item.linkname = content
                elif kind == "fifo":
                    item.type = tarfile.FIFOTYPE
                else:
                    item.size = len(content)
                output.addfile(item, io.BytesIO(content) if kind == "file" else None)
        return path

    def test_unsafe_archive_graphs_reject_before_materialization(self):
        cases = {
            "escape": [("link", "link", "../outside")],
            "absolute": [("link", "link", "/outside")],
            "nested-before-dotdot": [("d", "dir", None), ("d/back", "link", ".."), ("link", "link", "d/back/../outside")],
            "cycle": [("a", "link", "b"), ("b", "link", "a")],
            "missing-intermediate": [("a", "link", "missing/../file")],
            "file-dot": [("file", "file", b"x"), ("a", "link", "file/.")],
            "file-slash": [("file", "file", b"x"), ("a", "link", "file/")],
            "link-parent": [("d", "dir", None), ("a", "link", "d"), ("a/file", "file", b"x")],
            "late-link-parent": [("a/file", "file", b"x"), ("a", "link", "d"), ("d", "dir", None)],
            "duplicate": [("file", "file", b"x"), ("file", "file", b"y")],
            "type-conflict": [("file", "file", b"x"), ("file", "dir", None)],
            "hardlink": [("file", "file", b"x"), ("alias", "hard", "subject/file")],
            "special": [("fifo", "fifo", None)],
            "member-escape": [("../outside", "file", b"x")],
        }
        for name, rows in cases.items():
            with self.subTest(name=name):
                archive = self.archive(name, rows)
                destination = self.root / name
                with self.assertRaises(ValueError):
                    source_tree.materialize(archive, "subject", destination)
                self.assertFalse(destination.exists())

    def safe_tree(self):
        archive = self.archive("safe", [("empty", "dir", None), ("dir", "dir", None),
            ("dir/file", "file", b"x"), ("alias", "link", "dir/file"),
            ("dangling", "link", "dir/not-built"), ("chain", "link", "alias")])
        root = self.root / "original"
        receipt = source_tree.materialize(archive, "subject", root)
        return root, receipt

    def test_exact_copy_keeps_links_empty_directories_and_original_bytes(self):
        root, receipt = self.safe_tree()
        copied = self.root / "copy"
        shutil.copytree(root, copied, symlinks=True)
        source_tree.verify_tree(copied, receipt)
        self.assertEqual(os.readlink(copied / "dangling"), "dir/not-built")
        self.assertFalse((copied / "dangling").exists())
        self.assertEqual(os.readlink(copied / "chain"), "alias")
        self.assertTrue((copied / "empty").is_dir())
        self.assertEqual(source_tree.regular_file(copied, "dir/file").read_bytes(), b"x")
        (copied / "dir/file").write_bytes(b"y")
        with self.assertRaises(ValueError):
            source_tree.verify_tree(copied, receipt)

    def test_linked_grammar_and_adapter_destinations_do_not_redirect(self):
        root, receipt = self.safe_tree()
        os.symlink("dir", root / "dir-link")
        for member in ("alias", "dir-link/file"):
            with self.subTest(member=member), self.assertRaises(ValueError):
                source_tree.regular_file(root, member)
        for member in ("dir-link/observer", "dir/file", "dangling"):
            with self.subTest(member=member), self.assertRaises(ValueError):
                source_tree.new_file(root, member)
        with self.assertRaises(ValueError):
            source_tree.verify_tree(root, receipt)
        self.assertEqual((root / "dir/file").read_bytes(), b"x")
        self.assertFalse((root / "dir/observer").exists())

    def test_receipt_rederives_archive_and_rejects_typed_population_changes(self):
        _, receipt = self.safe_tree()
        path = self.root / "receipt.json"
        path.write_text(json.dumps(receipt))
        self.assertEqual(source_tree.load_receipt(path), receipt)
        receipt["files"][0]["bytes"] = True  # True == 1 is not an exact typed receipt.
        path.write_text(json.dumps(receipt))
        with self.assertRaises(ValueError):
            source_tree.load_receipt(path)

    @unittest.skipIf(getattr(os, "geteuid", lambda: -1)() == 0, "root can enumerate mode-000 directories")
    def test_unreadable_directory_cannot_hide_unexpected_population(self):
        root = self.root / "tree"
        root.mkdir(mode=0o700)
        hidden = root / "hidden"
        hidden.mkdir()
        (hidden / "unexpected").write_bytes(b"not in the receipt")
        hidden.chmod(0)
        try:
            with self.assertRaises(PermissionError):
                source_tree.verify_tree(root, {"directories": [{"path": "hidden", "mode": 0}], "files": [], "links": []})
        finally:
            hidden.chmod(0o700)


if __name__ == "__main__":
    unittest.main()
