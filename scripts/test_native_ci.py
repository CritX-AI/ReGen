#!/usr/bin/env python3
"""Exercise real subprocess evidence/failure handling, without Rust or native qualification."""
import hashlib
import itertools
import json
import os
from pathlib import Path
import signal
import sys
import tempfile
import time
import tomllib
import unittest
from unittest.mock import patch

if __package__:
    from . import native_ci
else:
    import native_ci


class PublicEvidence(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))

    def test_workflow_selects_systems_for_contributors(self):
        import sqlite3

        # Evaluate the job predicates with actual event values. Their expression
        # subset is boolean SQL once the Actions operators and names are mapped.
        workflow = (native_ci.ROOT / ".github/workflows/ci.yml").read_text()
        db = sqlite3.connect(":memory:")
        self.addCleanup(db.close)
        db.create_function("startsWith", 2, str.startswith)
        systems = ("linux", "macos", "windows")
        for job, system in (("library-msrv", "linux"), ("web", "linux"), *((s, s) for s in systems)):
            lines = workflow.split(f"\n  {job}:\n", 1)[1].split("    if: >-\n", 1)[1].splitlines()
            condition = " ".join(itertools.takewhile(lambda line: line.startswith("      "), lines))
            for name in ("github.event_name", "github.ref_name", "github.ref", "inputs.targets"):
                condition = condition.replace(name, ":" + name.split(".")[1])
            sql = "SELECT " + condition.replace("||", " OR ").replace("&&", " AND ")
            cases = [("push", "main", "", True), ("pull_request", "1/merge", "", True),
                     ("push", "topic", "", False)]
            for selection in (*systems, "all"):
                expected = selection in (system, "all")
                cases.extend([("push", f"ci/{selection}/try", "", expected),
                              ("workflow_dispatch", "main", selection, expected)])
            for event, branch, targets, expected in cases:
                with self.subTest(job=job, event=event, branch=branch, targets=targets):
                    result, = db.execute(sql, dict(event_name=event, ref_name=branch,
                                                    ref="refs/heads/" + branch, targets=targets)).fetchone()
                    self.assertEqual(bool(result), expected)

    def test_preview_selection_covers_nondefault_format_features(self):
        crates = native_ci.ROOT / "crates"
        cli, formats = (tomllib.loads((crates / name / "Cargo.toml").read_text())["features"]
                        for name in ("regen-cli", "regen-formats"))
        enabled, pending = set(), list(cli["default"])
        while pending:
            feature = pending.pop()
            if feature not in enabled:
                enabled.add(feature)
                pending.extend(cli.get(feature, ()))
        # Follow the format crate's own feature edges too: imports, for example,
        # selects requirement-set, which selects the shared requirements reader.
        built = {"default"}
        pending = [f.removeprefix("regen-formats/") for f in enabled if f.startswith("regen-formats/")]
        while pending:
            feature = pending.pop()
            if feature not in built:
                built.add(feature)
                pending.extend(formats.get(feature, ()))
        extra = formats.keys() - built
        for name in extra:
            self.assertIn(f"regen-formats/{name}", cli.get(name, ()),
                          f"Expose {name} in crates/regen-cli/Cargo.toml for regen-optional-formats")
        required = {f"regen-cli/{name}" for name in extra}
        selected = set(native_ci.PREVIEW_FEATURES.split(","))
        self.assertFalse(required - selected,
                         f"Add {sorted(required - selected)} to PREVIEW_FEATURES in scripts/native_ci.py for regen-optional-formats")

    def test_real_failed_command_retains_status_and_redacts_local_paths(self):
        evidence = native_ci.Evidence(self.root / "evidence", "unit-test-not-native", "fixture")
        with self.assertRaises(RuntimeError):
            evidence.run("failure", [sys.executable, "-c", "import pathlib,sys; print(pathlib.Path.home()); sys.exit(37)"])
        receipt = json.loads((evidence.output / "CHECKS.json").read_text())
        self.assertEqual(receipt["status"], "failed")
        self.assertEqual(receipt["steps"][0]["status"], 37)
        text = (evidence.output / "failure.txt").read_text()
        self.assertIn("<local-root>", text)
        self.assertNotIn(str(Path.home()), text)

    def test_evidence_redacts_both_configured_roots(self):
        evidence = native_ci.Evidence(self.root / "evidence", "unit-test", "fixture")
        environment = native_ci.qualification_environment()
        environment.update(REGEN_UPSTREAM_DIR=str(self.root / "inputs"), REGEN_ENGINES_DIR=str(self.root / "readers"))
        evidence.run("paths", [sys.executable, "-c", "import os; print(os.environ['REGEN_UPSTREAM_DIR'], os.environ['REGEN_ENGINES_DIR'])"], environment)
        self.assertEqual((evidence.output / "paths.txt").read_text().strip(), "<local-root> <local-root>")

    def test_empty_agreement_target_fails_even_after_another_target_passes(self):
        evidence = native_ci.Evidence(self.root / "evidence", "not-native", "fixture")
        with self.assertRaisesRegex(RuntimeError, "agreement_target_without_tests"):
            evidence.run("engine-agreement", [sys.executable, "-c",
                         "print('test result: ok. 1 passed;\\ntest result: ok. 0 passed;')",
                         "--test", "first", "--test", "second"])
        self.assertEqual(json.loads((evidence.output / "CHECKS.json").read_text())["status"], "failed")

    def test_no_native_or_advisory_qualification_is_inferred_from_initial_receipt(self):
        evidence = native_ci.Evidence(self.root / "evidence", "not-native", "fixture")
        receipt = json.loads((evidence.output / "CHECKS.json").read_text())
        self.assertEqual(receipt["status"], "running")
        self.assertEqual(receipt["advisories"]["status"], "not_performed")
        self.assertEqual(receipt["steps"], [])

    def test_cross_target_mismatch_rejects_instead_of_running_a_foreign_binary(self):
        with patch.object(native_ci.subprocess, "check_output", return_value="host: x86_64-unknown-linux-gnu\n"), self.assertRaises(RuntimeError):
            native_ci.native_target("aarch64-apple-darwin")

    def test_completed_output_is_bounded_without_turning_failure_into_success(self):
        evidence = native_ci.Evidence(self.root / "evidence", "not-native", "fixture")
        with self.assertRaises(RuntimeError):
            evidence.run("bounded", [sys.executable, "-c", "import sys; print('x'*1100000); sys.exit(2)"])
        receipt = json.loads((evidence.output / "CHECKS.json").read_text())
        self.assertTrue(receipt["steps"][0]["log_truncated"])
        self.assertLessEqual((evidence.output / "bounded.txt").stat().st_size, 1024 * 1024)
        self.assertEqual(receipt["steps"][0]["status"], 2)

    def interrupted_tree(self, interrupt=False, separate_group=False):
        evidence = native_ci.Evidence(self.root / "evidence", "not-native", "fixture")
        child_program = (
            "import os,time; from pathlib import Path; "
            + ("os.setpgid(0,0); " if separate_group else "")
            + "print(os.getpid(),Path('/proc/self/stat').read_text().rsplit(')',1)[1].split()[19],flush=True); "
              "time.sleep(60)"
        )
        parent_program = (
            "import os,signal,subprocess,sys,time; "
            f"child=subprocess.Popen([sys.executable,'-c',{child_program!r}],stdout=subprocess.PIPE); "
            "print(child.stdout.readline().decode(),end='',flush=True); "
            + ("os.kill(os.getppid(),signal.SIGINT); " if interrupt else "")
            + "time.sleep(60)"
        )
        with self.assertRaises(KeyboardInterrupt if interrupt else RuntimeError):
            evidence.run("stop", [sys.executable, "-c", parent_program], timeout=3)
        receipt = json.loads((evidence.output / "CHECKS.json").read_text())
        self.assertEqual(receipt["status"], "failed")
        self.assertEqual(receipt["steps"][0]["status"], "interrupted" if interrupt else "timeout")
        pid, birth = (evidence.output / "stop.txt").read_text().split()
        deadline = time.monotonic() + 5
        while True:
            try:
                state = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
            except FileNotFoundError:
                return
            if state[0] == "Z" or state[19] != birth:
                return
            if time.monotonic() >= deadline:
                descriptor = os.pidfd_open(int(pid))
                try:
                    current = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
                    if current[19] == birth:
                        signal.pidfd_send_signal(descriptor, signal.SIGKILL)
                finally:
                    os.close(descriptor)
                self.fail("owned descendant survived interrupted check")
            time.sleep(0.01)

    @unittest.skipUnless(sys.platform == "linux", "Linux process-state observation")
    def test_timeout_stops_the_owned_descendant_not_only_cargo(self):
        self.interrupted_tree()

    @unittest.skipUnless(sys.platform == "linux", "Linux process-state observation")
    def test_timeout_stops_a_confined_workers_separate_process_group(self):
        self.interrupted_tree(separate_group=True)

    @unittest.skipUnless(sys.platform == "linux", "Linux process-state observation")
    def test_interruption_stops_the_isolated_check_and_its_workers(self):
        self.interrupted_tree(interrupt=True, separate_group=True)


class ModelCorpus(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.path = self.root / "cases.json"

    def test_capture_retains_exact_original_bytes_and_maintained_population(self):
        raw = json.dumps([{"name": f"case-{i}"} for i in range(40)], indent=2).encode()
        self.path.write_bytes(raw)
        captured, binding = native_ci.capture_case_manifest(self.path, 40)
        self.assertEqual(captured, raw)
        self.assertEqual(binding, {"sha256": hashlib.sha256(raw).hexdigest(), "bytes": len(raw), "count": 40})
        self.path.write_bytes(json.dumps([{"name": f"replacement-{i}"} for i in range(40)]).encode())
        self.assertNotEqual(native_ci.capture_case_manifest(self.path, 40), (captured, binding))

    def test_shortened_extra_malformed_and_oversized_manifests_refuse(self):
        for raw in [b"[]", b"[{}]", json.dumps([{}] * 41).encode(), b"null",
                    b'[{"name":"a","name":"b"}]', b"["]:
            self.path.write_bytes(raw)
            with self.assertRaises(RuntimeError):
                native_ci.capture_case_manifest(self.path, 40)
        with self.path.open("wb") as stream:
            stream.truncate(1048577)
        with self.assertRaisesRegex(RuntimeError, "bounded regular file"):
            native_ci.capture_case_manifest(self.path, 40)
        self.path.unlink()
        with self.assertRaises(RuntimeError):
            native_ci.capture_case_manifest(self.path, 40)


class UpstreamConformance(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.steps = []
        self.failing = None
        self.enterContext(patch.object(native_ci, "native_target", return_value="host: unit-test\n"))
        self.enterContext(patch.object(native_ci.Evidence, "run", self.record))
        self.enterContext(patch.dict(os.environ, {"REGEN_UPSTREAM_DIR": str(self.root / "unused/../elsewhere"), "REGEN_ENGINES_DIR": str(self.root / "unused/../engines-elsewhere")}))
        self.suites = patch.object(native_ci, "requirement_suites", return_value=[])
        self.found = self.suites.start()
        self.addCleanup(patch.stopall)

    def record(self, name, command, environment=None, timeout=1800):
        self.steps.append((name, list(map(str, command)), environment))
        if name == self.failing:
            raise RuntimeError(f"native check {name} failed")

    def assert_roots(self, used):
        self.assertEqual(used["REGEN_UPSTREAM_DIR"], str(self.root.resolve() / "elsewhere"))
        self.assertEqual(used["REGEN_ENGINES_DIR"], str(self.root.resolve() / "engines-elsewhere"))

    def test_suites_run_ignored_tests_only_after_offline_verification_of_the_configured_materialization(self):
        native_ci.conformance_checks("unit-test-target", self.root / "evidence")
        self.assertEqual([name for name, _, _ in self.steps], ["materialization", "optional-formats", "formats-suites", "render-suites"])
        verify = self.steps[0][1]
        self.assertEqual(verify[1:], [str(native_ci.ROOT / "scripts/materialize_upstream.py"), "--offline"])
        for _, command, environment in self.steps:
            self.assert_roots(environment)
        for name, command, _ in self.steps[1:]:
            self.assertEqual(command[2:5], ["test", "--offline", "--locked"])
            if name == "optional-formats":
                self.assertEqual(command[command.index("--features") + 1], native_ci.PREVIEW_FEATURES)
                self.assertNotIn("--ignored", command)
            else:
                self.assertIn("--ignored", command)
            self.assertNotIn("--include-ignored", command)
        formats = self.steps[2][1]
        self.assertIn("upstream_xml", [formats[i + 1] for i, arg in enumerate(formats) if arg == "--test"])
        self.assertIn("--skip", formats)
        self.assertEqual(formats[formats.index("--skip") + 1], "yaml_held_upstream_oracles_strict_upstream_equality")
        receipt = json.loads((self.root / "evidence/CHECKS.json").read_text())
        self.assertEqual((receipt["status"], receipt["profile"]), ("passed", "upstream-conformance"))
        self.assertTrue(receipt["qualification_boundary"]["network"].startswith("not_used"))

    def test_each_requirements_suite_is_a_test_target_of_its_own_and_runs_with_the_others(self):
        self.found.return_value = ["upstream_reqif", "upstream_sysml"]
        native_ci.conformance_checks("unit-test-target", self.root / "evidence")
        self.assertEqual([name for name, _, _ in self.steps], ["materialization", "optional-formats", "formats-suites", "requirements-suites", "render-suites"])
        command = self.steps[3][1]
        self.assertEqual([command[at + 1] for at, part in enumerate(command) if part == "--test"], ["upstream_reqif", "upstream_sysml"])
        self.assertIn("--ignored", command)
        self.assertEqual(json.loads((self.root / "evidence/CHECKS.json").read_text())["requirements_suites"], ["upstream_reqif", "upstream_sysml"])

    def test_the_always_run_pin_tests_are_never_mistaken_for_a_suite(self):
        self.suites.stop()
        found = native_ci.requirement_suites()
        self.assertNotIn("upstream_xml", found)
        self.assertFalse(set(found) & native_ci.PIN_TESTS)
        self.assertEqual(native_ci.engine_suites()[0], "engines")
        self.suites.start()

    def test_engine_agreement_runs_only_after_offline_verification_of_the_configured_environments(self):
        native_ci.engine_checks("unit-test-target", self.root / "evidence")
        self.assertEqual([name for name, _, _ in self.steps], ["environments", "materialization", "engine-agreement"])
        self.assertEqual(self.steps[0][1][1:], [str(native_ci.ROOT / "scripts/reference_engines.py"), "prepare", "--offline"])
        self.assertEqual(self.steps[1][1][1:], [str(native_ci.ROOT / "scripts/materialize_upstream.py"), "--offline",
                         "--suite", "docutils", "--suite", "sphinx-needs", "--suite", "reqif", "--suite", "reqif-tools"])
        command, environment = self.steps[2][1], self.steps[2][2]
        for suite in ("reqif_engines", "reqif_tools_engines"):
            self.assertIn(suite, command)
        self.assertEqual(command[2:5], ["test", "--offline", "--locked"])
        self.assertEqual(command[command.index("--test") + 1], "engines")
        self.assertIn("--ignored", command)
        self.assertNotIn("--include-ignored", command)
        for _, _, used in self.steps:
            self.assert_roots(used)
        self.assertEqual(environment["REGEN_ENGINE_PYTHON"], sys.executable)
        receipt = json.loads((self.root / "evidence/CHECKS.json").read_text())
        self.assertEqual((receipt["status"], receipt["profile"]), ("passed", "reference-engines"))
        self.assertTrue(receipt["qualification_boundary"]["network"].startswith("not_used"))
        self.steps.clear()
        self.failing = "environments"
        with self.assertRaises(RuntimeError):
            native_ci.engine_checks("unit-test-target", self.root / "evidence-2")
        self.assertEqual([name for name, _, _ in self.steps], ["environments"])
        self.assertNotEqual(json.loads((self.root / "evidence-2/CHECKS.json").read_text())["status"], "passed")

    def test_missing_or_changed_materialization_stops_before_any_suite_and_is_never_a_pass(self):
        self.failing = "materialization"
        with self.assertRaises(RuntimeError):
            native_ci.conformance_checks("unit-test-target", self.root / "evidence")
        self.assertEqual([name for name, _, _ in self.steps], ["materialization"])
        self.assertNotEqual(json.loads((self.root / "evidence/CHECKS.json").read_text())["status"], "passed")


if __name__ == "__main__":
    unittest.main()
