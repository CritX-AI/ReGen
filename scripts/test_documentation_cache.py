#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""The keyed API cache: unchanged inputs reuse a verified copy, each declared input class recreates it,
a computed include that may leave the declared trees is never cached, no environment value is written,
per-shell variables do not change the key, and every result equals a cold build byte for byte."""
import hashlib
import json
import os
from pathlib import Path
import stat
import tempfile
import unittest

import documentation_cache


def tree(root):
    return {path.relative_to(root).as_posix(): path.read_bytes() for path in sorted(root.rglob("*")) if path.is_file()}


class ApiCache(unittest.TestCase):
    def setUp(self):
        self.base = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.root = self.base / "source"
        for name, text in {
            "Cargo.toml": "[workspace]\n", "Cargo.lock": "version = 4\n", "rust-toolchain.toml": "[toolchain]\nchannel = \"1.100.0\"\n",
            "crates/a/Cargo.toml": "[package]\n", "crates/a/src/lib.rs": "#![doc = include_str!(\"../../../docs/included.md\")]\npub fn a() {}\n",
            "vendor/v/src/lib.rs": "pub fn v() {}\n", "extensions/e/src/lib.rs": "pub fn e() {}\n",
            "providers/site-images/src/lib.rs": 'pub const CONTRACT: &[u8] = include_bytes!("../contracts/variant.json");\n',
            "providers/site-images/contracts/variant.json": '{"format":1}\n',
            "docs/included.md": "Included.\n", "docs/unrelated.md": "Not an API input.\n",
        }.items():
            self.write(name, text)
        self.bin = self.base / "bin"
        self.bin.mkdir()
        self.toolchain("1.100.0")
        for tool in ("rustc", "cargo", "rustdoc"):
            script = self.bin / tool
            script.write_text(f"#!/bin/sh\nprintf '{tool} %s\\n' \"$(cat '{self.bin / 'version'}')\"\n")
            script.chmod(script.stat().st_mode | stat.S_IXUSR)
        self.environment = {"PATH": f"{self.bin}{os.pathsep}{os.environ.get('PATH', '')}", "HOME": str(self.base),
                            "RUSTDOCFLAGS": "--default-theme dark", "CARGO_REGEN_TEST_VARIABLE": "one"}
        self.command = ["cargo", "+1.100.0", "doc", "--locked", "--offline", "--workspace", "--all-features", "--document-private-items"]
        self.calls = 0
        self.serial = 0

    def write(self, name, text):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")

    def toolchain(self, version):
        (self.bin / "version").write_text(version)

    def cargo(self, command, *, environment):
        """Stands in for Cargo: the tree depends on every declared input class."""
        self.calls += 1
        target = Path(command[command.index("--target-dir") + 1])
        source = b"".join(path.read_bytes() for path in sorted(self.root.rglob("*")) if path.is_file() and "docs/unrelated.md" not in path.as_posix())
        digest = hashlib.sha256(source).hexdigest()
        doc = target / "doc"
        (doc / "a").mkdir(parents=True)
        (doc / "a" / "index.html").write_text(json.dumps({"sources": digest, "flags": environment["RUSTDOCFLAGS"],
            "features": command[5:command.index("--target-dir")], "variable": environment.get("CARGO_REGEN_TEST_VARIABLE"), "toolchain": (self.bin / "version").read_text()}))
        (doc / "search-index.js").write_text("index\n")

    def build(self, cache, command=None, environment=None):
        self.serial += 1
        target = self.base / f"target-{self.serial}"
        destination = self.base / f"api-{self.serial}"
        full = (command or self.command) + ["--target-dir", str(target)]
        outcome = documentation_cache.api(cache, root=self.root, toolchain="1.100.0", command=full, environment=environment or self.environment,
                                          run=self.cargo, target_dir=target, destination=destination)
        return outcome, tree(destination)

    def test_unchanged_inputs_reuse_a_verified_copy_equal_to_a_cold_build(self):
        cache = self.base / "cache"
        first, first_tree = self.build(cache)
        self.assertEqual((first["outcome"], first["reason"], first["stored"]), ("recreated", "no_entry", True))
        second, second_tree = self.build(cache)
        self.assertEqual((second["outcome"], second["reason"], second["key_sha256"]), ("reused", "verified_entry", first["key_sha256"]))
        self.assertEqual(self.calls, 1, "Cargo did not run for the reused tree")
        self.assertEqual(second_tree, first_tree)
        _, cold_tree = self.build(self.base / "fresh-cache")
        self.assertEqual(cold_tree, second_tree)
        # A file outside the declared inputs does not invalidate the tree.
        self.write("docs/unrelated.md", "Changed.\n")
        self.assertEqual(self.build(cache)[0]["outcome"], "reused")

    def test_each_declared_input_class_recreates_the_tree(self):
        variable = dict(self.environment, CARGO_REGEN_TEST_VARIABLE="two")
        flags = dict(self.environment, RUSTDOCFLAGS="--default-theme light")
        features = self.command[:5] + ["--features", "json"] + self.command[6:]
        cases = [
            ("Cargo.lock", lambda: self.write("Cargo.lock", "version = 4\n# changed\n"), None, None, "files"),
            ("crates/", lambda: self.write("crates/a/src/lib.rs", "#![doc = include_str!(\"../../../docs/included.md\")]\npub fn b() {}\n"), None, None, "trees"),
            ("vendor/", lambda: self.write("vendor/v/src/lib.rs", "pub fn w() {}\n"), None, None, "trees"),
            ("provider source", lambda: self.write("providers/site-images/src/lib.rs", 'pub const CONTRACT: &[u8] = include_bytes!("../contracts/variant.json");\npub fn helper() {}\n'), None, None, "trees"),
            ("provider contract", lambda: self.write("providers/site-images/contracts/variant.json", '{"format":2}\n'), None, None, "trees"),
            ("included file", lambda: self.write("docs/included.md", "Changed.\n"), None, None, "files"),
            ("toolchain identity", lambda: self.toolchain("1.100.1"), None, None, "toolchain"),
            ("RUSTDOCFLAGS", lambda: None, None, flags, "environment"),
            ("feature selection", lambda: None, features, None, "command"),
            ("read environment variable", lambda: None, None, variable, "environment"),
        ]
        for name, change, command, environment, field in cases:
            with self.subTest(name):
                self.setUp()
                cache = self.base / "cache"
                self.build(cache)
                change()
                changed, changed_tree = self.build(cache, command, environment)
                self.assertEqual(changed["outcome"], "recreated")
                self.assertIn(field, changed["changed"])
                _, cold_tree = self.build(self.base / "cold-cache", command, environment)
                self.assertEqual(changed_tree, cold_tree)
                again, again_tree = self.build(cache, command, environment)
                self.assertEqual((again["outcome"], again_tree), ("reused", cold_tree))

    def test_an_undeclared_input_is_never_reused(self):
        cache = self.base / "cache"
        self.write("crates/a/src/lib.rs", "pub const X: &str = include_str!(concat!(\"../../../../outside/\", \"value\"));\n")
        first, _ = self.build(cache)
        second, _ = self.build(cache)
        self.assertEqual((first["reason"], second["reason"], second["outcome"]), ("inputs_undeclared", "inputs_undeclared", "recreated"))
        self.assertEqual(self.calls, 2)

    def test_a_computed_include_that_may_leave_the_trees_is_never_cached(self):
        cases = {
            "absolute fragment": 'include_str!(concat!("/", "etc/hostname"))',
            "manifest-relative escape": 'include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../outside/value"))',
            "another variable": 'include_str!(concat!(env!("OUT_DIR"), "/generated.rs"))',
        }
        for name, include in cases.items():
            with self.subTest(name):
                self.setUp()
                self.write("crates/a/src/lib.rs", f"pub const X: &str = {include};\n")
                outcome, _ = self.build(self.base / "cache")
                self.assertEqual((outcome["outcome"], outcome["reason"], outcome["stored"]), ("recreated", "inputs_undeclared", False))
        # A manifest-relative include inside the crate stays declared.
        self.setUp()
        self.write("crates/a/src/lib.rs", 'pub const X: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/value.txt"));\n')
        self.write("crates/a/src/value.txt", "value\n")
        self.assertEqual(self.build(self.base / "cache")[0]["stored"], True)

    def test_no_environment_value_is_written(self):
        cache = self.base / "cache"
        secret = "regen-test-secret-value-0123456789"
        environment = dict(self.environment, REGEN_API_SECRET=secret, CARGO_REGISTRY_TOKEN=secret + "-token",
                           CARGO_REGEN_TEST_VARIABLE=secret + "-cargo")
        first, _ = self.build(cache, environment=environment)
        self.assertEqual(self.build(cache, environment=environment)[0]["outcome"], "reused")
        record = json.loads((cache / "entries" / first["key_sha256"] / "RECORD.json").read_text(encoding="utf-8"))
        self.assertEqual(record["key"]["environment"]["CARGO_REGEN_TEST_VARIABLE"],
                         hashlib.sha256((secret + "-cargo").encode()).hexdigest())
        self.assertNotIn("REGEN_API_SECRET", record["key"]["environment"])
        self.assertNotIn("CARGO_REGISTRY_TOKEN", record["key"]["environment"])
        values = [secret.encode(), environment["RUSTDOCFLAGS"].encode(), environment["PATH"].encode(), str(self.base).encode()]
        written = [path for path in cache.rglob("*") if path.is_file() and "/doc/" not in path.as_posix()]
        self.assertIn(cache / "last-key.json", written)
        for path in written:
            content = path.read_bytes()
            for value in values:
                self.assertNotIn(value, content, f"{path.relative_to(cache)} holds an environment value")

    def test_the_build_directory_is_keyed(self):
        # rustdoc writes the build directory into source links of generated code.
        first, _ = self.build(self.base / "cache")
        moved, _ = self.build(self.base / "moved-cache")
        self.assertNotEqual(first["key_sha256"], moved["key_sha256"])
        record = json.loads((self.base / "cache" / "entries" / first["key_sha256"] / "RECORD.json").read_text(encoding="utf-8"))
        self.assertEqual(record["key"]["environment"]["CARGO_BUILD_BUILD_DIR"],
                         hashlib.sha256(str((self.base / "cache").resolve() / "cargo-build").encode()).hexdigest())

    def test_per_shell_variables_do_not_change_the_key(self):
        cache = self.base / "cache"
        first, first_tree = self.build(cache, environment=dict(self.environment, PWD="/one", OLDPWD="/", SHLVL="1", _="/usr/bin/python3"))
        second, second_tree = self.build(cache, environment=dict(self.environment, PWD="/two", OLDPWD="/one", SHLVL="3", _="/usr/bin/env",
                                                                  UNRELATED_SESSION_VARIABLE="x"))
        self.assertEqual((second["outcome"], second["key_sha256"]), ("reused", first["key_sha256"]))
        self.assertEqual(second_tree, first_tree)
        self.assertEqual(self.calls, 1)

    def test_a_corrupt_entry_is_recreated_never_copied(self):
        cache = self.base / "cache"
        first, first_tree = self.build(cache)
        (cache / "entries" / first["key_sha256"] / "doc" / "search-index.js").write_text("tampered\n")
        second, second_tree = self.build(cache)
        self.assertEqual((second["outcome"], second["reason"]), ("recreated", "entry_unverified"))
        self.assertEqual(second_tree, first_tree)
        self.assertEqual(self.build(cache)[0]["outcome"], "reused")

    def test_the_destination_must_be_new(self):
        cache = self.base / "cache"
        self.build(cache)
        (self.base / "api-2").mkdir()
        with self.assertRaises(FileExistsError):
            self.build(cache)


if __name__ == "__main__":
    unittest.main()
