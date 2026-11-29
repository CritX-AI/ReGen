#!/usr/bin/env python3
"""Defend staged inputs, native failure blocking and user hooks."""

import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import pre_commit


class StagedInputs(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory(prefix="regen-hook-test-")))
        environment = {key: value for key, value in os.environ.items() if not key.startswith("GIT_")}
        environment.update({"GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": os.devnull})
        self.enterContext(patch.dict(os.environ, environment, clear=True))
        self.git("init", "--quiet", "--template=", "--object-format=sha1")

    def git(self, *args):
        return pre_commit.git(self.root, *args).decode().strip()

    def stage(self, name, contents):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(contents)
        self.git("add", "--", name)
        return self.git("write-tree")

    def test_unstaged_fix_cannot_hide_broken_staged_source(self):
        tree = self.stage("module.py", "def incomplete(\n")
        (self.root / "module.py").write_text("value = 42\n")
        destination = self.root / "snapshot"
        pre_commit.export_tree(self.root, tree, destination)
        result = subprocess.run([sys.executable, "-m", "py_compile", str(destination / "module.py")], capture_output=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual((self.root / "module.py").read_text(), "value = 42\n")
        pre_commit.require_same_index(self.root, tree)

    def test_unstaged_errors_and_export_attributes_cannot_change_staged_execution(self):
        self.stage(".gitattributes", "dependency.py export-ignore\n")
        self.stage("dependency.py", "def answer():\n    return 42\n")
        tree = self.stage("entry.py", "from dependency import answer\nassert answer() == 42\n")
        (self.root / "dependency.py").write_text("invalid Python here\n")
        (self.root / "private.txt").write_text("not staged\n")
        destination = self.root / "snapshot"
        pre_commit.export_tree(self.root, tree, destination)
        subprocess.run([sys.executable, str(destination / "entry.py")], check=True, capture_output=True)
        self.assertFalse((destination / "private.txt").exists())
        self.assertEqual((self.root / "dependency.py").read_text(), "invalid Python here\n")

    def test_newly_staged_changes_invalidate_completed_checks(self):
        tree = self.stage("input.txt", "reviewed\n")
        pre_commit.require_same_index(self.root, tree)
        self.stage("input.txt", "different\n")
        with self.assertRaises(RuntimeError):
            pre_commit.require_same_index(self.root, tree)

    @unittest.skipUnless(sys.platform == "linux", "local hook targets Linux")
    def test_staged_symlink_cannot_read_unstaged_private_input(self):
        private = self.root / "private.txt"
        private.write_text("not part of the commit\n")
        (self.root / "link.txt").symlink_to("private.txt")
        self.git("add", "link.txt")
        with self.assertRaises(RuntimeError):
            pre_commit.export_tree(self.root, self.git("write-tree"), self.root / "snapshot")
        self.assertEqual(private.read_text(), "not part of the commit\n")

    def test_private_local_state_is_rejected_even_when_force_staged(self):
        for name in (".git-credentials", ".hg/store", "build/.ssh/config",
                     "site/target/build", "project/.env.local",
                     "examples/minimal/.regen-dev/output/index.html",
                     "site/.regen-stage/index.html", "site/.regen-previous/index.html",
                     ".regen-upstream/commonmark/spec.txt"):
            with self.subTest(path=name):
                self.git("read-tree", "--empty")
                private = self.root / name
                private.parent.mkdir(parents=True, exist_ok=True)
                private.write_text("private source context\n")
                exclude = self.root / ".git/info/exclude"
                exclude.parent.mkdir(exist_ok=True)
                exclude.write_text(f"/{name}\n")
                self.git("add", "--force", "--", name)
                tree = self.git("write-tree")
                destination = self.root / "snapshot"
                with self.assertRaises(RuntimeError):
                    pre_commit.export_tree(self.root, tree, destination)
                self.assertFalse(destination.exists())

    def test_installer_preserves_existing_hook_and_shared_configuration(self):
        hook = self.root / ".git/hooks/pre-commit"
        hook.parent.mkdir(exist_ok=True)
        hook.write_text("#!/bin/sh\nexit 9\n")
        with self.assertRaises(RuntimeError):
            pre_commit.install(self.root)
        self.assertEqual(hook.read_text(), "#!/bin/sh\nexit 9\n")
        hook.unlink()
        self.git("config", "core.hooksPath", "shared-hooks")
        with self.assertRaises(RuntimeError):
            pre_commit.install(self.root)
        self.assertFalse(hook.exists())

    def test_only_main_commits_run_staged_gate(self):
        self.git("config", "user.name", "Hook Test")
        self.git("config", "user.email", "hook-test@example.invalid")
        self.git("config", "commit.gpgsign", "false")
        self.git("symbolic-ref", "HEAD", "refs/heads/wip/topic/nested")
        self.stage("scripts/pre_commit.py", "raise SystemExit(37)\n")
        pre_commit.install(self.root)

        self.git("commit", "--quiet", "-m", "WIP checkpoint")
        original = self.git("rev-parse", "HEAD")
        self.git("branch", "-m", "initial-checkpoint")
        for branch in ("wip", "feature/wip/topic", "release/2.0", "main", None):
            with self.subTest(branch=branch):
                if branch is None:
                    self.git("checkout", "--quiet", "--detach", original)
                else:
                    self.git("checkout", "--quiet", "-b", branch, original)
                result = subprocess.run(
                    ["git", "commit", "--quiet", "--allow-empty", "-m", "Check installed hook"],
                    cwd=self.root, capture_output=True,
                )
                self.assertEqual(result.returncode == 0, branch != "main")
                self.assertEqual(self.git("rev-parse", "HEAD") == original, branch == "main")


class NativeGate(unittest.TestCase):
    def test_failed_native_profile_blocks_staged_gate_and_secrets_are_not_inherited(self):
        with tempfile.TemporaryDirectory(prefix="regen-hook-native-test-") as temporary:
            work = Path(temporary)
            source = work / "source"
            source.mkdir()
            (source / "rust-toolchain.toml").write_text('[toolchain]\nchannel="1.100.0"\n')
            seen = []

            def execute(command, **options):
                seen.append(command)
                self.assertNotIn("CARGO_REGISTRY_TOKEN", options["env"])
                self.assertNotIn("GH_TOKEN", options["env"])
                if "--all-targets" in command and "test" in command:
                    raise subprocess.CalledProcessError(37, command)
                return subprocess.CompletedProcess(command, 0)

            with patch.dict(os.environ, {"CARGO_REGISTRY_TOKEN": "not-a-real-token", "GH_TOKEN": "not-a-real-token"}), \
                    patch.object(pre_commit.subprocess, "check_output", return_value="host: x86_64-unknown-linux-gnu\n"), \
                    patch.object(pre_commit.subprocess, "run", side_effect=execute):
                with self.assertRaises(subprocess.CalledProcessError):
                    pre_commit.verify(source, work, work / "cache")
            self.assertEqual(sum("--all-targets" in command and "test" in command for command in seen), 1)


if __name__ == "__main__":
    unittest.main()
