#!/usr/bin/env python3
"""Run fail-closed CritX CERT checks for CI, local development, and release gates."""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
from typing import NoReturn

SAFE_KEY = re.compile(r"^[A-Za-z0-9_./-]+$")
SHA256_HEX = re.compile(r"^[0-9a-f]{64}$")
MAX_CASE_BYTES = 1_048_576
MAX_FILES = 16_384
MAX_FILE_BYTES = 268_435_456
MAX_TOTAL_BYTES = 4_294_967_296
MAX_EXAMINATION_BYTES = 64 * 1024 * 1024  # CERT's JSON limit
MAX_DIAGNOSTIC_CHARS = 4096


def fail(message: str) -> NoReturn:
    print(f"cert_gate: error: {message}", file=sys.stderr, flush=True)
    raise SystemExit(1)


def resolve_cert(explicit: Path | None) -> str:
    if explicit is not None:
        if not explicit.is_file():
            fail(f"missing critx-cert executable: {explicit}")
        return str(explicit.resolve())
    found = shutil.which("critx-cert")
    if not found:
        fail("critx-cert not found on PATH; pass --cert or install critx-cert")
    return found


def validate_rel_key(raw: str) -> str:
    if not raw or len(raw.encode("utf-8")) > 1024 or not SAFE_KEY.fullmatch(raw):
        fail(f"invalid artifact key: {raw!r}")
    parts = raw.split("/")
    if any(part in ("", ".", "..") or len(part.encode("utf-8")) > 128 for part in parts):
        fail(f"unsafe relative artifact key: {raw!r}")
    return raw


def parse_required_sha(raw_sha: object, case_key: str, key: str) -> str:
    if not isinstance(raw_sha, str):
        fail(f"{case_key}: missing sha256 digest for {key}")
    digest = raw_sha.removeprefix("sha256:")
    if not SHA256_HEX.fullmatch(digest):
        fail(f"{case_key}: invalid sha256 digest for {key}: {raw_sha!r}")
    return digest


def hash_bounded_file(path: Path, max_bytes: int, label: str) -> tuple[int, str]:
    if path.is_symlink() or not path.is_file():
        fail(f"missing or non-regular file: {label}")
    size = path.stat().st_size
    if size > max_bytes:
        fail(f"{label} exceeds {max_bytes}-byte limit ({size} bytes)")
    with path.open("rb") as handle:
        digest = hashlib.file_digest(handle, "sha256").hexdigest()
    return size, digest


def collect_case_bindings(case_doc: dict[str, object], case_key: str) -> dict[str, str | None]:
    expected: dict[str, str | None] = {validate_rel_key(case_key): None}
    nodes = case_doc.get("nodes")
    if not isinstance(nodes, list):
        fail(f"{case_key}: expected nodes array")
    for node in nodes:
        if not isinstance(node, dict):
            continue
        evidence = node.get("evidence")
        if isinstance(evidence, dict) and isinstance(evidence.get("path"), str):
            key = validate_rel_key(evidence["path"])
            digest = parse_required_sha(evidence.get("sha256"), case_key, key)
            if key in expected and expected[key] not in (None, digest):
                fail(f"{case_key}: conflicting expected digests for {key}")
            expected[key] = digest
        cites = node.get("cites")
        if isinstance(cites, list):
            for cite in cites:
                if isinstance(cite, dict) and isinstance(cite.get("path"), str):
                    key = validate_rel_key(cite["path"])
                    digest = parse_required_sha(cite.get("sha256"), case_key, key)
                    if key in expected and expected[key] not in (None, digest):
                        fail(f"{case_key}: conflicting expected digests for {key}")
                    expected[key] = digest
    if len(expected) > MAX_FILES:
        fail(f"{case_key}: cited file count {len(expected)} exceeds {MAX_FILES}")
    return expected


def check_case(args: argparse.Namespace) -> None:
    repo = args.repo.resolve()
    case_key = validate_rel_key(args.case)
    case_path = repo / case_key
    if case_path.is_symlink():
        fail(f"{case_key}: refusing symlinked case file")
    resolved_case = case_path.resolve()
    if not resolved_case.is_relative_to(repo) or not resolved_case.is_file():
        fail(f"missing case file {case_key} under {repo}")
    case_size = resolved_case.stat().st_size
    if case_size > MAX_CASE_BYTES:
        fail(f"{case_key}: exceeds {MAX_CASE_BYTES}-byte case limit ({case_size} bytes)")
    try:
        case_doc = json.loads(resolved_case.read_bytes().decode("utf-8"))
    except (UnicodeDecodeError, ValueError, RecursionError) as exc:
        fail(f"{case_key}: invalid UTF-8 JSON: {exc}")

    expected = collect_case_bindings(case_doc, case_key)
    verified: dict[str, tuple[Path, int, str]] = {}
    total_bytes = 0
    for key, pinned_sha in sorted(expected.items()):
        candidate = repo / key
        if candidate.is_symlink():
            fail(f"{case_key}: refusing symlinked original {key}")
        src = candidate.resolve()
        if not src.is_relative_to(repo) or not src.is_file():
            fail(f"{case_key}: missing bound original {key}")
        byte_len, actual_sha = hash_bounded_file(src, MAX_FILE_BYTES, f"{case_key}:{key}")
        total_bytes += byte_len
        if total_bytes > MAX_TOTAL_BYTES:
            fail(f"{case_key}: aggregate bound bytes exceed {MAX_TOTAL_BYTES}")
        if pinned_sha is not None and actual_sha != pinned_sha:
            fail(f"{case_key}: digest mismatch at {key}: expected {pinned_sha}, got {actual_sha}")
        verified[key] = (src, byte_len, actual_sha)

    if args.bindings_only:
        print(f"cert_gate: verified {len(verified)} bound originals for {repo.name}/{case_key}", flush=True)
        return

    cert = resolve_cert(args.cert)
    if args.input is not None:
        inv_key = validate_rel_key(args.input)
        subprocess.run(
            [cert, "assurance-case-check", case_key, "--input", inv_key, "--format", "text"],
            cwd=repo,
            check=True,
        )
        return

    with tempfile.TemporaryDirectory(prefix="critx-cert-case-") as tmp:
        stage = Path(tmp).resolve()
        entries = []
        for key in sorted(verified):
            src, byte_len, actual_sha = verified[key]
            dst = stage / key
            dst.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(src, dst)
            entries.append({"key": key, "byte_len": byte_len, "sha256": actual_sha})
        (stage / "inventory.json").write_text(
            json.dumps({"format": "critx.inventory/1", "entries": entries}, indent=2) + "\n",
            encoding="utf-8",
        )
        subprocess.run(
            [cert, "assurance-case-check", case_key, "--input", "inventory.json", "--format", "text"],
            cwd=stage,
            check=True,
        )


def unique_object(pairs: list[tuple[str, object]]) -> dict[str, object]:
    obj = dict(pairs)
    if len(obj) != len(pairs):
        raise ValueError("duplicate JSON key")
    return obj


def invalid_constant(value: str) -> NoReturn:
    raise ValueError(f"invalid JSON number {value}")


def junit_summary(result: subprocess.CompletedProcess[str]) -> str:
    def invalid(message: str) -> NoReturn:
        for name, stream in (("stderr", result.stderr), ("stdout", result.stdout)):
            if stream:
                suffix = " (truncated)" if len(stream) > MAX_DIAGNOSTIC_CHARS else ""
                print(f"cert_gate: CERT {name}: {stream[:MAX_DIAGNOSTIC_CHARS]!r}{suffix}", file=sys.stderr)
        fail(message)

    if result.returncode not in (0, 1):
        invalid(f"CERT test failed with exit status {result.returncode}")
    size = len(result.stdout) if result.stdout.isascii() else len(result.stdout.encode("utf-8"))
    if size > MAX_EXAMINATION_BYTES:
        invalid(f"CERT examination exceeds {MAX_EXAMINATION_BYTES}-byte limit ({size} bytes)")
    try:
        exam = json.loads(result.stdout, object_pairs_hook=unique_object, parse_constant=invalid_constant)
    except (ValueError, RecursionError) as exc:
        invalid(f"invalid CERT examination JSON: {exc}")
    if not isinstance(exam, dict) or exam.get("format") != "critx.examination/1":
        invalid("expected critx.examination/1")
    obligations = exam.get("obligations")
    if not isinstance(obligations, list) or not obligations:
        invalid("expected a non-empty list of CERT obligations")

    # nextest lists ignored tests but omits them from a default run. No other
    # unmet obligation may accompany the observed passes on CERT exit 1.
    passed = ignored = 0
    for index, ob in enumerate(obligations):
        if not isinstance(ob, dict) or type(ob.get("required")) is not bool:
            fail(f"invalid CERT obligation {index}: expected a boolean required field")
        if not ob["required"]:
            continue
        criterion, outcome, reason = ob.get("criterion"), ob.get("outcome"), ob.get("reason")
        if outcome == "pass":
            if criterion == "test-member" and reason == "observed_pass":
                passed += 1
        elif result.returncode == 1 and (criterion, outcome, reason) == ("test-member", "unknown", "ignored"):
            ignored += 1
        else:
            fail(f"unmet CERT obligation {index}: {json.dumps(ob)[:MAX_DIAGNOSTIC_CHARS]}")

    if result.returncode == 0:
        return f"{passed} passed, 0 ignored"
    if not passed or not ignored:
        fail(f"CERT exit 1 requires observed passes and ignored tests ({passed} observed_pass, {ignored} ignored)")
    return f"{passed} observed_pass, {ignored} ignored"


def check_junit(args: argparse.Namespace) -> None:
    cert = resolve_cert(args.cert)
    if args.discovery.is_symlink():
        fail(f"refusing symlinked test discovery manifest: {args.discovery}")
    if args.report.is_symlink():
        fail(f"refusing symlinked JUnit report: {args.report}")
    discovery = args.discovery.resolve()
    report = args.report.resolve()
    hash_bounded_file(discovery, MAX_FILE_BYTES, f"discovery:{discovery}")
    hash_bounded_file(report, MAX_FILE_BYTES, f"junit:{report}")
    with tempfile.TemporaryDirectory(prefix="critx-cert-junit-") as tmp:
        stage = Path(tmp).resolve()
        shutil.copyfile(discovery, stage / "discovery.json")
        shutil.copyfile(report, stage / "junit.xml")
        try:
            result = subprocess.run(
                [cert, "test", "junit.xml", "--reader", "junit", "--discovery", "discovery.json",
                 "--format", "json"],
                cwd=stage, capture_output=True, text=True, encoding="utf-8", timeout=120,
            )
        except (OSError, UnicodeDecodeError, subprocess.TimeoutExpired) as exc:
            fail(f"could not examine JUnit report with CERT: {exc}")
    print(f"cert_gate: PASS ({junit_summary(result)})", flush=True)


def check_add_bundle(args: argparse.Namespace) -> None:
    cert = resolve_cert(args.cert)
    bundle_dir = args.dir.resolve()
    bundle_key = validate_rel_key(args.bundle)
    inv_key = validate_rel_key(args.input)
    subprocess.run(
        [cert, "verify", bundle_key, "--reader", "critx.add-bundle/1", "--input", inv_key, "--format", "text"],
        cwd=bundle_dir,
        check=True,
    )


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(prog="cert_gate.py", description=__doc__)
    sub = parser.add_subparsers(dest="cmd", required=True)

    p_case = sub.add_parser("case", help="Check a Dialectical GSN /2 assurance case offline")
    p_case.add_argument("--cert", type=Path, help="critx-cert executable path")
    p_case.add_argument("--repo", type=Path, default=Path("."), help="repository root")
    p_case.add_argument("--case", default="assurance-case.json", help="relative case path")
    p_case.add_argument("--input", help="existing relative critx.inventory/1 path")
    p_case.add_argument("--bindings-only", action="store_true", help="check bound file digests without critx-cert")
    p_case.set_defaults(func=check_case)

    p_junit = sub.add_parser("junit", help="Check JUnit execution report against test discovery")
    p_junit.add_argument("--cert", type=Path, help="critx-cert executable path")
    p_junit.add_argument("--discovery", type=Path, required=True, help="nextest JSON or critx.test-discovery/1 file")
    p_junit.add_argument("--report", type=Path, required=True, help="JUnit XML report")
    p_junit.set_defaults(func=check_junit)

    p_bundle = sub.add_parser("add-bundle", help="Check a sealed critx.add-bundle/1 handoff offline")
    p_bundle.add_argument("--cert", type=Path, help="critx-cert executable path")
    p_bundle.add_argument("--dir", type=Path, default=Path("."), help="bundle directory")
    p_bundle.add_argument("--bundle", default="add-bundle.json", help="relative bundle key")
    p_bundle.add_argument("--input", default="inventory.json", help="relative inventory key")
    p_bundle.set_defaults(func=check_add_bundle)

    return parser


def main() -> None:
    parser = build_parser()
    args = parser.parse_args()
    try:
        args.func(args)
    except subprocess.CalledProcessError as exc:
        fail(f"CERT examination failed with exit status {exc.returncode}")


if __name__ == "__main__":
    main()
