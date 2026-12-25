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

SAFE_KEY = re.compile(r"^[A-Za-z0-9_./-]+$")


def fail(message: str) -> "NoReturn":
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
    if not raw or not SAFE_KEY.fullmatch(raw):
        fail(f"invalid artifact key: {raw!r}")
    parts = raw.split("/")
    if any(part in ("", ".", "..") for part in parts):
        fail(f"unsafe relative artifact key: {raw!r}")
    return raw


def binding_entry(key: str, data: bytes) -> dict[str, object]:
    return {
        "key": key,
        "byte_len": len(data),
        "sha256": hashlib.sha256(data).hexdigest(),
    }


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
            sha = evidence.get("sha256")
            digest = sha.removeprefix("sha256:") if isinstance(sha, str) else None
            if key in expected and expected[key] not in (None, digest) and digest is not None:
                fail(f"{case_key}: conflicting expected digests for {key}")
            expected[key] = digest or expected.get(key)
        cites = node.get("cites")
        if isinstance(cites, list):
            for cite in cites:
                if isinstance(cite, dict) and isinstance(cite.get("path"), str):
                    key = validate_rel_key(cite["path"])
                    sha = cite.get("sha256")
                    digest = sha.removeprefix("sha256:") if isinstance(sha, str) else None
                    if key in expected and expected[key] not in (None, digest) and digest is not None:
                        fail(f"{case_key}: conflicting expected digests for {key}")
                    expected[key] = digest or expected.get(key)
    return expected


def check_case(args: argparse.Namespace) -> None:
    repo = args.repo.resolve()
    case_key = validate_rel_key(args.case)
    case_path = (repo / case_key).resolve()
    if not case_path.is_relative_to(repo) or not case_path.is_file():
        fail(f"missing case file {case_key} under {repo}")
    try:
        case_doc = json.loads(case_path.read_bytes().decode("utf-8"))
    except (UnicodeDecodeError, ValueError) as exc:
        fail(f"{case_key}: invalid UTF-8 JSON: {exc}")

    expected = collect_case_bindings(case_doc, case_key)
    files: dict[str, bytes] = {}
    for key, pinned_sha in sorted(expected.items()):
        src = (repo / key).resolve()
        if not src.is_relative_to(repo) or not src.is_file():
            fail(f"{case_key}: missing bound original {key}")
        raw = src.read_bytes()
        actual_sha = hashlib.sha256(raw).hexdigest()
        if pinned_sha is not None and actual_sha != pinned_sha:
            fail(f"{case_key}: digest mismatch at {key}: expected {pinned_sha}, got {actual_sha}")
        files[key] = raw

    if args.bindings_only:
        print(f"cert_gate: verified {len(files)} bound originals for {repo.name}/{case_key}", flush=True)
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
        for key, raw in files.items():
            dst = stage / key
            dst.parent.mkdir(parents=True, exist_ok=True)
            dst.write_bytes(raw)
        entries = [binding_entry(key, files[key]) for key in sorted(files)]
        (stage / "inventory.json").write_text(
            json.dumps({"format": "critx.inventory/1", "entries": entries}, indent=2) + "\n",
            encoding="utf-8",
        )
        subprocess.run(
            [cert, "assurance-case-check", case_key, "--input", "inventory.json", "--format", "text"],
            cwd=stage,
            check=True,
        )


def check_junit(args: argparse.Namespace) -> None:
    cert = resolve_cert(args.cert)
    discovery = args.discovery.resolve()
    report = args.report.resolve()
    if not discovery.is_file():
        fail(f"missing test discovery manifest: {discovery}")
    if not report.is_file():
        fail(f"missing JUnit report: {report}")
    with tempfile.TemporaryDirectory(prefix="critx-cert-junit-") as tmp:
        stage = Path(tmp).resolve()
        shutil.copyfile(discovery, stage / "discovery.json")
        shutil.copyfile(report, stage / "junit.xml")
        subprocess.run(
            [cert, "test", "junit.xml", "--reader", "junit", "--discovery", "discovery.json", "--format", "text"],
            cwd=stage,
            check=True,
        )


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
