#!/usr/bin/env python3
"""Exercise a supplied CLI or run the retained offline conformance suites."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
import os
import platform
import re
import shutil
import signal
import sys
import time
import tomllib

from documentation import binding, source_files
from diagram_smoke import decode_json, digest
from documentation_sources import public_path
from documentation_notices import ROOT, TOOLCHAIN, json_file


def inventory_tree(root):
    result = {}
    for path in sorted(root.rglob("*")):
        if path.is_symlink() or not (path.is_file() or path.is_dir()):
            raise RuntimeError("candidate contains a symlink or special file")
        if path.is_file():
            name = path.relative_to(root).as_posix()
            public_path(name)
            with path.open("rb") as stream:
                result[name] = {"sha256": hashlib.file_digest(stream, "sha256").hexdigest(), "bytes": path.stat().st_size}
    return result


def smoke(binary, profile, version, *, command=None):
    binary = binary.resolve(strict=True)
    if command is None:
        command = lambda cwd: [str(binary)]
    def invoke(arguments, data=None, expected=0):
        result = subprocess.run([*command(None), *arguments], input=data, capture_output=True, timeout=30)
        if result.returncode != expected:
            raise RuntimeError(f"CLI smoke status {result.returncode}, expected {expected}: {arguments}")
        return result.stdout
    invoke(["--help"])
    if invoke(["--version"]).decode().strip() != f"regen {version}":
        raise RuntimeError("CLI version differs from selected version")
    if profile in ("default", "minimal", "optional", "all"):
        capabilities = json.loads(invoke(["capabilities"]))
        if profile == "all":
            manifest = tomllib.loads((ROOT / "crates/regen-cli/Cargo.toml").read_text(encoding="utf-8"))
            expected = set(manifest["features"]) - {"default"}
            if set(capabilities["features"]) != expected:
                raise RuntimeError(f"full build feature mismatch: {expected ^ set(capabilities['features'])}")
        operations = capabilities["operations"]
        mappings = next(op["mappings"] for op in operations if op["id"] == "regen.map")
        if mappings != {"clippy-jsonl": profile != "minimal", "sarif": profile != "minimal",
                        "junit": profile != "minimal"}:
            raise RuntimeError(f"unexpected {profile} report mappings: {mappings}")
    source = b'{"title":"generic public fixture","value":false}\r\n'
    output = json.loads(invoke(["source-index", "--format", "json", "--json"], source))
    if (output.get("bytes") != len(source) or output.get("sha256") != hashlib.sha256(source).hexdigest()
            or not output.get("nodes") or output.get("source_format") != "json"):
        raise RuntimeError("source-index did not preserve exact input identity and nodes")
    invoke(["source-index", "--format", "json", "--json"], b'{"x":1,"x":2}', 2)
    invoke(["source-index", "--format", "json", "--json"], b"x" * (8 * 1024 * 1024 + 1), 5)
    if profile == "minimal":
        invoke(["source-index", "--format", "yaml", "--json"], b"value: true\n", 3)
    else:
        value = json.loads(invoke(["source-index", "--format", "yaml", "--json"], b"value: true\n"))
        if not value.get("nodes"):
            raise RuntimeError("selected YAML parser emitted no indexed nodes")
    workflows = {}
    if profile != "minimal":
        with tempfile.TemporaryDirectory(prefix="regen-product-consumer-") as temporary:
            root = Path(temporary)
            def product(arguments, expected=0):
                result = subprocess.run([*command(root), *arguments], cwd=root, capture_output=True, timeout=30)
                if (expected == 0 and result.returncode != 0) or (expected != 0 and result.returncode == 0):
                    raise RuntimeError(f"product smoke unexpected status {result.returncode}: {arguments}")
                return result.stdout
            for kind in ("site", "report"):
                product(["init", "--kind", kind, "--output", kind, "--json"])
                product(["run", "--root", kind, "--json"])
                public = root / kind / "public"
                if not (public / "index.html").is_file():
                    raise RuntimeError("starter did not produce a real rendered entry")
                before = inventory_tree(public)
                product(["init", "--kind", kind, "--output", kind, "--json"], expected=1)
                source_path = root / kind / ("home.json" if kind == "site" else "report.json")
                original = source_path.read_bytes()
                source_path.write_bytes(b"{broken")
                product(["run", "--root", kind, "--json"], expected=1)
                if inventory_tree(public) != before:
                    raise RuntimeError("invalid starter edit replaced last-good output")
                source_path.write_bytes(original)
                events = product(["preview", "--root", kind, "--ticks", "1", "--json"])
                if b'"watch_started"' not in events or b'"installed"' not in events:
                    raise RuntimeError("bounded preview did not start and install")
                workflows[kind] = {"render": "observed", "bad_edit_custody": "observed",
                                   "preview": "one_tick_loopback; live HTTP and edit recovery require native project tests"}
            roundtrip_source = b'{"n":9007199254740993,"enabled":false}\n'
            (root / "input.json").write_bytes(roundtrip_source)
            arguments = ["roundtrip", "--from", "json", "--via", "toml", "--input", "input.json",
                         "--output", "roundtrip", "--relation", "json-values", "--json"]
            report = json.loads(product(arguments))
            output_root = root / "roundtrip"
            reconstructed = (output_root / "reconstructed.json").read_bytes()
            def values(raw):
                # The selected relation preserves order and exact numeric lexemes,
                # not incidental JSON whitespace or a trailing newline.
                return json.loads(raw, object_pairs_hook=lambda pairs: ("object", pairs),
                                  parse_int=lambda text: ("number", text),
                                  parse_float=lambda text: ("number", text))
            binding = report.get("reconstructed_output", {})
            if (report.get("relation", {}).get("verdict") != "pass"
                    or values(reconstructed) != values(roundtrip_source)
                    or binding.get("bytes") != len(reconstructed)
                    or binding.get("sha256") != hashlib.sha256(reconstructed).hexdigest()):
                raise RuntimeError("actual TOML roundtrip failed selected relation or output binding")
            before = inventory_tree(output_root)
            (root / "input.json").write_bytes(b'{"value":null}')
            product(arguments, expected=1)
            if inventory_tree(output_root) != before:
                raise RuntimeError("unrepresentable roundtrip replaced prior output")
            workflows["roundtrip"] = {"relation": "json-values", "unrepresentable_custody": "observed"}
            records = b' {"value":false}\r\n{"value":false}\n'
            (root / "records.jsonl").write_bytes(records)
            product(["normalize", "--format", "jsonl", "--input", "records.jsonl", "--output", "jsonl", "--json"])
            if (root / "jsonl/result.jsonl").read_bytes() != b'{"value":false}\n{"value":false}\n':
                raise RuntimeError("selected JSONL normalization changed duplicate records")
            workflows["jsonl"] = "actual normalization observed"
            if profile == "all":
                (root / "branch.mmd").write_bytes(b"flowchart LR\nS([Start]) --> Q{Ready?}\nQ -->|yes| F([Done])\nQ -->|no| H([Hold])\n")
                product(["diagram", "--from", "mermaid", "--input", "branch.mmd", "--to", "png", "--output", "bitmap"])
                png = (root / "bitmap/view-1-diagram/figure.png").read_bytes()
                if not png.startswith(b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR") or b"IDAT" not in png or not png.endswith(b"IEND\xaeB`\x82"):
                    raise RuntimeError("diagram smoke did not produce a PNG with image data")
                workflows["png"] = {"bytes": len(png), "sha256": hashlib.sha256(png).hexdigest()}
    return {"version": f"regen {version}", "source_index": {"bytes": len(source), "sha256": output["sha256"],
            "source_format": output["source_format"], "nodes": len(output["nodes"])},
            "duplicate_json_status": 2, "oversize_status": 5,
            "yaml_status": 3 if profile == "minimal" else 0, "workflows": workflows}


def clean_environment():
    return {key: value for key, value in os.environ.items() if not key.startswith("GIT_")
            and not any(word in key.upper() for word in ("TOKEN", "SECRET", "PASSWORD", "CREDENTIAL", "AUTH"))
            and key not in {"DOCKER_CONFIG", "CARGO_ENCODED_RUSTFLAGS", "RUSTFLAGS"}}


def qualification_environment():
    environment = clean_environment()
    for name, default in (("REGEN_UPSTREAM_DIR", ".regen-upstream"), ("REGEN_ENGINES_DIR", ".regen-engines")):
        environment[name] = str(Path(environment.get(name) or ROOT / default).resolve())
    return environment


def native_target(target):
    details = subprocess.check_output(["rustc", f"+{TOOLCHAIN}", "-vV"], encoding="utf-8")
    host = next(line[6:] for line in details.splitlines() if line.startswith("host: "))
    if host != target:
        raise RuntimeError("cross-compilation is not native qualification")
    return details




def stop_check(child, log):
    """Stop the owned check session, including confined workers' separate groups."""
    if sys.platform == "linux":
        # Do not reap the session leader until the census is complete: its PID
        # cannot then be reused as an unrelated session ID. pidfds prevent a
        # disappearing member's PID from redirecting a signal to a new process.
        deadline = time.monotonic() + 5
        while True:
            alive = False
            for entry in Path("/proc").iterdir():
                if not entry.name.isdecimal():
                    continue
                try:
                    fields = (entry / "stat").read_text().rsplit(")", 1)[1].split()
                    if int(fields[3]) != child.pid or fields[0] == "Z":
                        continue
                    alive = True
                    pid = int(entry.name)
                    descriptor = os.pidfd_open(pid)
                    try:
                        if os.getsid(pid) == child.pid:
                            signal.pidfd_send_signal(descriptor, signal.SIGKILL)
                    finally:
                        os.close(descriptor)
                except (FileNotFoundError, ProcessLookupError):
                    continue
                except PermissionError:
                    # Other users' hidden proc entries are outside this session;
                    # selected native workers cannot change their UID.
                    continue
            if not alive:
                break
            if time.monotonic() >= deadline:
                raise RuntimeError("owned check session did not terminate")
            time.sleep(0.01)
    elif os.name == "posix":
        # The other selected POSIX runner is macOS, with the system pkill.
        cleanup = subprocess.run(["/usr/bin/pkill", "-KILL", "-s", str(child.pid)],
                                 stdout=log, stderr=subprocess.STDOUT, timeout=5)
        if cleanup.returncode not in (0, 1):
            raise RuntimeError("owned POSIX session cleanup failed")
    else:
        killer = Path(os.environ["SystemRoot"]) / "System32" / "taskkill.exe"
        cleanup = subprocess.run([str(killer), "/PID", str(child.pid), "/T", "/F"],
                                 stdout=log, stderr=subprocess.STDOUT, timeout=30)
        if cleanup.returncode != 0:
            raise RuntimeError("owned Windows tree cleanup failed")
    child.wait(timeout=5)


class Evidence:
    def __init__(self, output, target, profile):
        if output.exists():
            raise RuntimeError("native evidence directory must be new")
        output.mkdir(parents=True)
        self.output = output
        self.value = {"format": "regen.native-checks/1", "target": target, "profile": profile,
                      "system": platform.system(), "machine": platform.machine(),
                      "toolchain": TOOLCHAIN, "steps": [], "status": "running",
                      "advisories": {"status": "not_performed", "reason": "No advisory database is implicitly fetched; a dated separately reviewed advisory snapshot is required."}}
        self.value["python"] = sys.version
        self.value["runner_image"] = {key: os.environ.get(key) for key in ("ImageOS", "ImageVersion")}
        self.value["native_environment"] = {"system": platform.system(), "release": platform.release(),
                                            "machine": platform.machine(), "libc": list(platform.libc_ver())}
        json_file(output / "CHECKS.json", self.value)

    def run(self, name, command, environment=None, timeout=1800):
        started = time.monotonic()
        interrupted = None
        with tempfile.TemporaryFile() as log:
            child = subprocess.Popen(list(map(str, command)), cwd=ROOT,
                                     env=environment if environment is not None else clean_environment(),
                                     stdout=log, stderr=subprocess.STDOUT,
                                     start_new_session=os.name == "posix")
            try:
                code = child.wait(timeout=timeout)
            except BaseException as error:
                code = "timeout" if isinstance(error, subprocess.TimeoutExpired) else "interrupted"
                if code == "interrupted":
                    interrupted = error
                try:
                    stop_check(child, log)
                except Exception:
                    code += "_cleanup_failed"
                    # Best-effort direct-child cleanup is not a tree success.
                    child.kill()
                    try:
                        child.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        pass
            log.seek(0)
            raw = log.read(1024 * 1024 + 1)
            if code == 0 and name == "engine-agreement":
                log.seek(0)
                counts = [int(match[1]) for line in log
                          if (match := re.match(rb"^test result: ok\. (\d+) passed;", line))]
                if len(counts) != command.count("--test") or not all(counts):
                    code = "agreement_target_without_tests"
        bounded = raw[:1024 * 1024].decode("utf-8", errors="replace")
        roots = {str(ROOT), str(Path.home()), tempfile.gettempdir(), os.environ.get("CARGO_HOME", "")}
        for name_key in ("REGEN_UPSTREAM_DIR", "REGEN_ENGINES_DIR"):
            if value := (environment if environment is not None else os.environ).get(name_key):
                roots.update((value, Path(value).as_posix()))
        for path in sorted(roots, key=len, reverse=True):
            if path:
                bounded = bounded.replace(path, "<local-root>")
        (self.output / f"{name}.txt").write_text(bounded, encoding="utf-8")
        self.value["steps"].append({"name": name, "status": code, "seconds": round(time.monotonic() - started, 3),
                                    "deadline_seconds": timeout,
                                    "log_truncated": len(raw) > 1024 * 1024})
        json_file(self.output / "CHECKS.json", self.value)
        if code != 0:
            self.value["status"] = "failed"
            json_file(self.output / "CHECKS.json", self.value)
            if interrupted is not None:
                raise interrupted
            raise RuntimeError(f"native check {name} failed ({code}); retained bounded log")


PREVIEW_FEATURES = "regen-cli/reqif,regen-cli/rst,regen-cli/sysml,regen-cli/sysml-json,regen-cli/csv,regen-cli/tsv,regen-cli/frontmatter,regen-cli/html-convert,regen-cli/xml,regen-cli/xhtml,regen-cli/sql"
FORMAT_TESTS = ROOT / "crates/regen-formats/tests"
# Always-run pin tests; every other upstream_*.rs target holds ignored suites over a materialization.
PIN_TESTS = {"upstream", "upstream_pins", "upstream_requirements_pins"}


def requirement_suites():
    """The pinned suites of the requirements formats: one test target a suite, so that a suite awaiting review can be dropped."""
    return sorted(path.stem for path in FORMAT_TESTS.glob("upstream_*.rs") if path.stem not in PIN_TESTS and path.stem != "upstream_xml")


def engine_suites():
    """The agreement tests against the reference engines: the examples of the harness, then one target a format."""
    named = {path.stem for pattern in ("engines_*.rs", "*_engines.rs", "*_engine.rs") for path in FORMAT_TESTS.glob(pattern)}
    return ["engines", *sorted(named - {"engines"})]


def engine_checks(target, output, features=None):
    """Agreement with the pinned reference engines against existing environments; this operation never downloads."""
    native_target(target)
    evidence = Evidence(output, target, "reference-engines")
    suites = engine_suites()
    evidence.value["qualification_boundary"] = {
        "scope": "Docutils, Sphinx with Sphinx-Needs, the strictdoc reqif parser, xmllint with the ReqIF schema and the SysML v2 Pilot Implementation, "
                 "as pinned in crates/regen-formats/tests/engines/engines.json; the test targets " + ", ".join(suites),
        "material": "Offline preflight verifies the engine environments and the docutils, sphinx-needs, reqif and reqif-tools materializations.",
        "network": "not_used; a missing or changed environment fails this operation instead of skipping an engine",
        "independence": "per engine, as docs/agents/qualification.md states it; an engine's output is an observation on the given inputs, not a verdict on the format",
        "host_tools": "xmllint (libxml2) and a Java 21 runtime are the host's; their versions are in each environment's ENGINE.json",
    }
    environment = qualification_environment()
    # The tests run the engines through the same interpreter that verified the environments.
    environment["REGEN_ENGINE_PYTHON"] = sys.executable
    cargo = ["cargo", f"+{TOOLCHAIN}", "test", "--offline", "--locked", "--target", target]
    evidence.run("environments", [sys.executable, ROOT / "scripts/reference_engines.py", "prepare", "--offline"], environment, timeout=600)
    evidence.run("materialization", [sys.executable, ROOT / "scripts/materialize_upstream.py", "--offline",
                                     "--suite", "docutils", "--suite", "sphinx-needs", "--suite", "reqif", "--suite", "reqif-tools"],
                 environment, timeout=300)
    selection = ["--features", features] if features else ["--all-features"]
    evidence.value["cargo_features"] = features or "all"
    evidence.run("engine-agreement", [*cargo, "-p", "regen-formats", *selection, *[part for suite in suites for part in ("--test", suite)], "--",
                                      "--ignored", "--nocapture", "--test-threads=1"], environment)
    evidence.value["status"] = "passed"
    json_file(output / "CHECKS.json", evidence.value)


def conformance_checks(target, output):
    """Pinned upstream suites against an existing materialization; this operation never downloads."""
    native_target(target)
    evidence = Evidence(output, target, "upstream-conformance")
    strict_equality = "yaml_held_upstream_oracles_strict_upstream_equality"
    evidence.value["qualification_boundary"] = {
        "scope": "JSONTestSuite, yaml-test-suite, toml-test, csv-spectrum, the W3C XML Conformance Test Suite, CommonMark 0.31.2 and the html5lib tree-construction corpus, as pinned in tests/upstream/sources.json; "
                 "the requirements suites, including the Systems Modeling API schemas, pinned in tests/upstream-requirements/sources.json, one test target a suite.",
        "material": "not in the repository; scripts/materialize_upstream.py --offline re-verifies every pinned file before the suites run",
        "network": "not_used; a missing or changed materialization fails this operation instead of skipping a suite",
        "held_oracles": {
            "ids": ["yaml-test-suite/JEF9/02", "yaml-test-suite/L24T/01"],
            "required": "yaml_held_upstream_oracles_known_differences",
            "skipped": strict_equality,
            "reason": "Both physical EOF results must match their pinned JSON and differ from the original upstream oracles.",
        },
    }
    environment = qualification_environment()
    cargo = ["cargo", f"+{TOOLCHAIN}", "test", "--offline", "--locked", "--target", target]
    evidence.run("materialization", [sys.executable, ROOT / "scripts/materialize_upstream.py", "--offline"], environment, timeout=300)
    evidence.run("optional-formats", [*cargo, "-p", "regen-formats", "-p", "regen-render", "-p", "regen-cli", "--features", PREVIEW_FEATURES, "--all-targets"], environment)
    evidence.run("formats-suites", [*cargo, "-p", "regen-formats", "--all-features", "--test", "upstream", "--test", "upstream_xml", "--",
                                    "--ignored", "--skip", strict_equality, "--nocapture", "--test-threads=1"], environment)
    # One test target a suite of the requirements formats, as the format packages add them.
    suites = requirement_suites()
    evidence.value["requirements_suites"] = suites or "none_present"
    if suites:
        evidence.run("requirements-suites", [*cargo, "-p", "regen-formats", "--all-features", *[part for suite in suites for part in ("--test", suite)], "--",
                                             "--ignored", "--nocapture", "--test-threads=1"], environment)
    evidence.run("render-suites", [*cargo, "-p", "regen-render", "--no-default-features", "--features", "html,html-convert",
                                   "--test", "upstream_commonmark", "--test", "upstream_html", "--",
                                   "--ignored", "--nocapture", "--test-threads=1"], environment)
    evidence.value["status"] = "passed"
    json_file(output / "CHECKS.json", evidence.value)


def process_checks(target, output):
    native_target(target)
    if target != "x86_64-unknown-linux-gnu":
        raise RuntimeError("public process fixtures currently select Linux x86_64; Windows/macOS native policies require separate qualification")
    evidence = Evidence(output, target, "selected-process")
    with tempfile.TemporaryDirectory(prefix="regen-public-process-") as temporary:
        work = Path(temporary)
        launcher = shutil.which("env")
        if launcher is None:
            raise RuntimeError("explicit env launcher unavailable")
        evidence.run("prepare", [sys.executable, "crates/regen-build/tests/executable/prepare.py", work / "cases", Path(launcher).resolve()], timeout=120)
        environment = clean_environment()
        environment["REGEN_EXECUTABLE_CASES"] = str(work / "cases")
        environment["REGEN_PARENT_SECRET"] = "conformance-only-sentinel"
        cargo = ["cargo", f"+{TOOLCHAIN}", "test", "--offline", "--locked", "-p", "regen-build", "--no-default-features", "--features", "json,executable"]
        evidence.run("framed-ipc", [*cargo, "--test", "executable", "--", "--include-ignored", "--test-threads=1"], environment)
        worker = work / "worker"
        evidence.run("compile-worker", ["rustc", f"+{TOOLCHAIN}", "--edition=2024", "-C", "target-feature=+crt-static", "crates/regen-build/tests/executable/raw_worker.rs", "-o", worker])
        environment["REGEN_RAW_WORKER"] = str(worker)
        evidence.run("raw-ipc", [*cargo, "--test", "raw_worker", "--", "--include-ignored", "--test-threads=1"], environment)
    evidence.value["status"] = "passed"
    json_file(output / "CHECKS.json", evidence.value)


def capture_case_manifest(path, expected_count):
    if path.is_symlink() or not path.is_file() or path.stat().st_size > 1048576:
        raise RuntimeError("fixture case-manifest must be a bounded regular file")
    with path.open("rb") as stream:
        raw = stream.read(1048577)
    if len(raw) > 1048576:
        raise RuntimeError("fixture case-manifest byte bound")
    cases = decode_json(raw)
    if not isinstance(cases, list) or len(cases) != expected_count:
        raise RuntimeError("generated fixture denominator differs from the maintained finite qualification population")
    return raw, {"sha256": hashlib.sha256(raw).hexdigest(), "bytes": len(raw), "count": expected_count}


def model_sources():
    files = {path.relative_to(ROOT).as_posix(): binding(path)["sha256"] for path in source_files()}
    encoded = json.dumps(files, sort_keys=True, separators=(",", ":")).encode()
    return {"selected_source_sha256": hashlib.sha256(encoded).hexdigest(), "files": files}


def wasm_checks(output):
    output = output.resolve()
    if output.is_relative_to(ROOT):
        raise RuntimeError("model qualification output must be outside the source tree")
    evidence = Evidence(output, "wasm32-unknown-unknown", "native-wasm-conformance")
    evidence.value["source"] = model_sources()
    details = subprocess.check_output(["rustc", f"+{TOOLCHAIN}", "-vV"], encoding="utf-8")
    host = next(line[6:] for line in details.splitlines() if line.startswith("host: "))
    evidence.value["rustc_verbose"] = details
    evidence.value["native_target"] = host
    cache = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    if not cache.is_absolute():
        cache = ROOT / cache
    cache = cache.resolve()
    suffix = ".exe" if "windows" in host else ""
    native = cache / host / "release" / "examples" / f"model_native{suffix}"
    fixtures = cache / host / "release" / "examples" / f"model_fixtures{suffix}"
    wasm = cache / "wasm32-unknown-unknown" / "release" / "regen_state.wasm"
    cargo = ["cargo", f"+{TOOLCHAIN}", "build", "--offline", "--locked", "--release",
             "-p", "regen-state", "--no-default-features"]
    native_command = [*cargo, "--example", "model_native", "--example", "model_fixtures", "--target", host]
    wasm_command = [*cargo, "--features", "builtin-model-wasm", "--lib", "--target", "wasm32-unknown-unknown"]
    flags = ("-C panic=abort -C link-arg=-zstack-size=65536 "
             "-C link-arg=--initial-memory=1048576 -C link-arg=--max-memory=67108864 "
             "-C link-arg=--no-entry -C link-arg=--export-memory")
    environment = clean_environment()
    environment["RUSTFLAGS"] = flags
    evidence.run("native-model-build", native_command)
    evidence.run("wasm-state", wasm_command, environment)
    evidence.run("node-version", ["node", "--version"], timeout=30)
    observation = output / "toolchain-observation.json"
    json_file(observation, {
        "rustc_verbose": details,
        "cargo_version": subprocess.check_output(["cargo", f"+{TOOLCHAIN}", "--version"], encoding="utf-8").strip(),
        "native_command": native_command, "wasm_command": wasm_command,
        "wasm_rustflags": flags, "source_sha256": evidence.value["source"]["selected_source_sha256"],
    })
    qualification = output / "qualification"
    evidence.run("model-prepare", [native, "prepare", ROOT, observation, wasm, qualification])
    evidence.run("model-fixtures", [fixtures, qualification / "identity.json", qualification / "cases"])
    expected_count = 40
    manifest_path = qualification / "cases/cases.json"
    original_manifest, manifest = capture_case_manifest(manifest_path, expected_count)
    # Freeze once from the completed generator, never from a verification candidate.
    (output / "case-manifest.json").write_bytes(original_manifest)
    pin = digest(qualification / "identity.json")
    evidence.value.update(capacity_profile="regen.model-capacity.bounded/1", probe_case="meaningful-left", max_cases=1024,
                          fixture_count=expected_count, case_manifest=manifest, identity_sha256=pin)
    json_file(output / "CHECKS.json", evidence.value)
    population = [manifest["sha256"], str(expected_count)]
    evidence.run("native-model-check", [native, "check",
                                       qualification / "identity.json", qualification / "cases", *population])
    evidence.run("wasm-runtime", ["node", ROOT / "scripts/check_model.mjs",
                                 qualification, pin, *population], timeout=300)
    if capture_case_manifest(manifest_path, expected_count) != (original_manifest, manifest):
        raise RuntimeError("case-manifest changed during native/WASM qualification")
    if capture_case_manifest(output / "case-manifest.json", expected_count) != (original_manifest, manifest) or digest(qualification / "identity.json") != pin:
        raise RuntimeError("frozen case-manifest or identity changed during native/WASM qualification")
    if model_sources() != evidence.value["source"]:
        raise RuntimeError("source changed during native/WASM qualification")
    if digest(native) != digest(qualification / "native.bin") or digest(wasm) != digest(qualification / "model.wasm"):
        raise RuntimeError("selected model artifact changed during qualification")
    evidence.value["artifacts"] = {
        path.relative_to(output).as_posix(): {"bytes": path.stat().st_size, "sha256": digest(path)}
        for path in sorted(qualification.rglob("*")) if path.is_file()
    }
    evidence.value.update(status="passed", identity_sha256=pin,
                          runtime_qualification="actual_native_node_wasm_byte_parity_and_raw_abi",
                          installed_browser="not_performed; run the real-browser conformance recipe separately",
                          worker_lifecycle="not_performed; browser cancellation, termination and deadlines remain separate")
    json_file(output / "CHECKS.json", evidence.value)


def advisory_checks(database, executable, output):
    executable = executable.resolve(strict=True)
    if subprocess.check_output([str(executable), "--version"], encoding="utf-8", timeout=30).strip() != "cargo-audit 0.22.2":
        raise RuntimeError("explicit installed cargo-audit 0.22.2 is required; no installation is implicit")
    evidence = Evidence(output, "locked-source-closure", "advisory-inventory")
    files = {}
    for path in sorted((*database.rglob("RUSTSEC-*.md"), *database.rglob("*.toml"))):
        name = path.relative_to(database).as_posix()
        if ".git" in path.parts:
            continue
        public_path(name)
        if path.is_symlink() or path.stat().st_size > 1024 * 1024 or len(files) >= 100000:
            raise RuntimeError("unsafe or oversized advisory database snapshot")
        files[name] = digest(path)
    if not files:
        raise RuntimeError("explicit advisory snapshot has no advisory records")
    evidence.value["database_files"] = files
    evidence.value["database_commit"] = subprocess.check_output(["git", "-C", str(database), "rev-parse", "HEAD"], encoding="utf-8", timeout=30).strip()
    evidence.value["database_sha256"] = hashlib.sha256(json.dumps(files, sort_keys=True).encode()).hexdigest()
    evidence.value["lockfile_sha256"] = digest(ROOT / "Cargo.lock")
    evidence.value["audit_executable_sha256"] = digest(executable)
    evidence.value["advisories"] = {"status": "running", "tool": "cargo-audit 0.22.2", "scope": "Locked-source vulnerabilities fail; unsound and unmaintained advisories warn. No registry yank check or binary reachability."}
    try:
        evidence.run("advisories", [executable, "audit", "--no-fetch", "--no-yanked", "--db", database.resolve(),
                               "--file", ROOT / "Cargo.lock", "--json"])
    except RuntimeError:
        evidence.value["advisories"]["status"] = "failed"
        json_file(output / "CHECKS.json", evidence.value)
        raise
    evidence.value["advisories"]["status"] = "passed"
    evidence.value["status"] = "passed"
    json_file(output / "CHECKS.json", evidence.value)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    operations = parser.add_subparsers(dest="operation", required=True)
    operations.add_parser("optional-features", help="print the feature selection for the optional format suites")
    cli = operations.add_parser("smoke", help="exercise a supplied native CLI")
    cli.add_argument("--binary", type=Path, required=True)
    cli.add_argument("--profile", choices=("minimal", "default", "optional", "selected", "all"), default="default")
    for name in ("conformance", "engines", "process"):
        suite = operations.add_parser(name, help="run native offline checks")
        suite.add_argument("--target", required=True)
        suite.add_argument("--output", type=Path, required=True)
        if name == "engines":
            suite.add_argument("--features")
    wasm = operations.add_parser("wasm", help="compare native and WASM model bytes")
    wasm.add_argument("--output", type=Path, required=True)
    audit = operations.add_parser("advisories", help="audit the lock against a supplied snapshot")
    audit.add_argument("--database", type=Path, required=True)
    audit.add_argument("--audit-executable", type=Path, required=True)
    audit.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    if args.operation == "optional-features":
        print(PREVIEW_FEATURES)
    elif args.operation == "smoke":
        version = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]["version"]
        print(json.dumps(smoke(args.binary, args.profile, version), sort_keys=True))
    else:
        if args.output.exists():
            parser.error("evidence output must be new; prior receipts are never replaced")
        try:
            if args.operation == "conformance":
                conformance_checks(args.target, args.output)
            elif args.operation == "wasm":
                wasm_checks(args.output)
            elif args.operation == "advisories":
                advisory_checks(args.database, args.audit_executable, args.output)
            elif args.operation == "process":
                process_checks(args.target, args.output)
            else:
                engine_checks(args.target, args.output, args.features)
        except Exception as error:
            receipt = args.output / "CHECKS.json"
            if receipt.is_file():
                value = json.loads(receipt.read_text(encoding="utf-8"))
                value.update(status="failed", error_type=type(error).__name__)
                json_file(receipt, value)
            raise
