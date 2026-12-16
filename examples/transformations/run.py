#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Run curated ordinary-CLI examples without changing sources or expectations."""
import argparse
import json
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import sys
import tempfile

from inputs.requirements.projects import showcase
import measurements

LIBRARY = Path(__file__).resolve().parent
EXAMPLES = LIBRARY.parent


def compare(actual, expected):
    observed = actual.read_bytes()
    wanted = expected.read_bytes()
    if observed != wanted:
        offset = next((i for i, pair in enumerate(zip(observed, wanted))
                       if pair[0] != pair[1]), min(len(observed), len(wanted)))
        raise RuntimeError(
            f"byte mismatch at offset {offset}: {actual} ({len(observed)} bytes) "
            f"!= {expected} ({len(wanted)} bytes); "
            f"actual={observed[offset:offset + 64]!r}, "
            f"expected={wanted[offset:offset + 64]!r}")


def json_value(path):
    def reject_constant(value):
        raise ValueError(f"non-JSON numeric constant {value!r} in {path}")

    number = lambda lexeme: ("number", lexeme)
    return json.loads(path.read_text(encoding="utf-8"),
                      parse_int=number, parse_float=number,
                      parse_constant=reject_constant,
                      object_pairs_hook=lambda pairs: ("object", pairs))


def check_output(check, output, workspace):
    actual = output / check["file"]
    if "bytes" in check:
        compare(actual, LIBRARY / check["bytes"])
    elif "same_as" in check:
        compare(actual, workspace / check["same_as"])
    elif "json" in check:
        expected = LIBRARY / check["json"]
        if json_value(actual) != json_value(expected):
            raise RuntimeError(f"JSON values/order/number lexemes differ: {actual} != {expected}")
    elif "contains" in check:
        fragments_path = LIBRARY / check["contains"]
        fragments = json.loads(fragments_path.read_text(encoding="utf-8"))
        observed = actual.read_bytes()
        for fragment in fragments:
            if fragment.encode("utf-8") not in observed:
                raise RuntimeError(
                    f"missing fragment {fragment!r} in {actual}; "
                    f"expectations: {fragments_path}")
    elif "metrics" in check:
        # Named metrics of a regen.transformation-metrics record (/1 or /2): each listed
        # member (value, of, state, grade, ...) must equal the worked expectation.
        expected_path = LIBRARY / check["metrics"]
        expected = json.loads(expected_path.read_text(encoding="utf-8"))
        record = json.loads(actual.read_text(encoding="utf-8"))
        # "within" names the member that holds the metrics, for example one adapter of a set.
        for member in check.get("within", []):
            record = record[member]
        found = {metric["id"]: metric for metric in record["metrics"]}
        for wanted in expected:
            metric = found.get(wanted["id"])
            if metric is None:
                raise RuntimeError(f"metric {wanted['id']!r} is absent from {actual}; "
                                   f"expectations: {expected_path}")
            for name, value in wanted.items():
                if metric.get(name) != value:
                    raise RuntimeError(
                        f"metric {wanted['id']!r}: {name} is {metric.get(name)!r}, "
                        f"expected {value!r}; {actual}; expectations: {expected_path}")
    else:
        raise RuntimeError(f"unknown output comparison: {check}")


def run_script(case, workspace, output):
    """A candidate written outside the product: run it and compare what it writes."""
    script, *arguments = case["script"]
    output.mkdir()
    command = [sys.executable, str(LIBRARY / script), *arguments]
    print(f"RUN {case['id']}: {shlex.join(command)}", flush=True)
    result = subprocess.run(command, cwd=workspace, capture_output=True, timeout=30, check=False)
    if result.returncode != 0:
        raise RuntimeError(f"{case['id']}: the script exited {result.returncode}\n"
                           f"{result.stderr.decode('utf-8', errors='replace')}")


def run_mcp(case, binary, workspace, output):
    """One tool call to `regen mcp` on standard input and output; the record it returns is written to record.json."""
    def supplied(value):
        if isinstance(value, dict):
            if set(value) == {"file"}:
                return {"content": (workspace / value["file"]).read_text(encoding="utf-8")}
            return {name: supplied(member) for name, member in value.items()}
        return value
    call = {"name": case["mcp"]["tool"], "arguments": supplied(case["mcp"]["arguments"])}
    messages = [
        {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-11-25", "capabilities": {},
            "clientInfo": {"name": "regen-examples", "version": "0"}}},
        {"jsonrpc": "2.0", "method": "notifications/initialized"},
        {"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": call}]
    print(f"RUN {case['id']}: {binary} mcp, tools/call {call['name']}", flush=True)
    result = subprocess.run([str(binary), "mcp"], cwd=workspace, capture_output=True, timeout=30, check=False,
                            input="".join(json.dumps(message) + "\n" for message in messages).encode("utf-8"))
    if result.returncode != 0:
        raise RuntimeError(f"{case['id']}: `regen mcp` exited {result.returncode}; the binary needs the "
                           f"mcp feature\n{result.stderr.decode('utf-8', errors='replace')}")
    answers = [json.loads(line) for line in result.stdout.decode("utf-8").splitlines()]
    answer = next(answer for answer in answers if answer.get("id") == 2)["result"]
    record = answer["content"][0]["text"]
    if answer["isError"]:
        raise RuntimeError(f"{case['id']}: the tool refused the call: {record}")
    output.mkdir()
    (output / "record.json").write_text(record, encoding="utf-8")


def run_case(case, binary, workspace):
    case_id = case["id"]
    output = workspace / "out" / case_id
    if "script" in case or "mcp" in case:
        if "script" in case:
            run_script(case, workspace, output)
        else:
            run_mcp(case, binary, workspace, output)
        for check in case["checks"]:
            check_output(check, output, workspace)
        print(f"PASS {case_id}", flush=True)
        return
    command = [str(binary), *case["args"], "--output", f"out/{case_id}", "--json"]
    stdout_path = workspace / "logs" / f"{case_id}.stdout.json"
    stderr_path = workspace / "logs" / f"{case_id}.stderr.txt"
    print(f"RUN {case_id}: {shlex.join(command)}", flush=True)
    try:
        with stdout_path.open("wb") as stdout, stderr_path.open("wb") as stderr:
            result = subprocess.run(command, cwd=workspace, stdout=stdout,
                                    stderr=stderr, timeout=30, check=False)
    except subprocess.TimeoutExpired as error:
        raise RuntimeError(f"{case_id}: CLI exceeded 30 seconds; inspect {stderr_path} "
                           f"and {stdout_path}; no automatic retry") from error
    expected_exit = case.get("exit", 0)
    if result.returncode != expected_exit:
        with stderr_path.open("rb") as stderr:
            detail = stderr.read(4096).decode("utf-8", errors="replace")
        raise RuntimeError(
            f"{case_id}: CLI exited {result.returncode}, expected {expected_exit}; "
            f"inspect {stdout_path} and {stderr_path}\n{detail}")
    if expected_exit:
        report = json.loads(stdout_path.read_text(encoding="utf-8"))
        diagnostics = list(report.get("diagnostics", []))
        for observation in report.get("provider_diagnostics", []):
            diagnostics.extend(observation.get("diagnostics", []))
        codes = [item["code"] for item in diagnostics if item.get("severity") == "error"]
        if case["diagnostic"] not in codes:
            raise RuntimeError(f"{case_id}: expected diagnostic {case['diagnostic']!r}, "
                               f"got {codes}; inspect {stdout_path}")
        if output.exists():
            raise RuntimeError(f"{case_id}: rejected input installed output at {output}")
    else:
        # A measurement installs its records; its complete record keeps the converted file, which
        # `regen evidence read` writes exactly. Read it out where a check names it.
        record = output / "regen-evidence.zip"
        for check in case["checks"]:
            name = check["file"]
            if not (output / name).exists() and record.is_file():
                member = subprocess.run([str(binary), "evidence", "read", str(record), f"forward/{name}"],
                                        cwd=workspace, capture_output=True, timeout=30, check=False)
                if member.returncode != 0:
                    raise RuntimeError(f"{case_id}: forward/{name} is not in its record: "
                                       f"{member.stderr.decode('utf-8', 'replace')}")
                (output / name).write_bytes(member.stdout)
        for check in case["checks"]:
            check_output(check, output, workspace)
    print(f"PASS {case_id}", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path,
                        help="caller-selected real regen executable (never built here)")
    parser.add_argument("--work-dir", type=Path,
                        help="existing scratch parent; a fresh child is always allocated")
    parser.add_argument("--group", action="append",
                        choices=("core", "formats", "csv", "html-convert", "xml", "measure", "candidate", "candidate-mcp", "site", "graph", "requirements-projects", "sysml-json"),
                        help="repeat to combine groups; default: core")
    parser.add_argument("--graph-input", type=Path,
                        help="source graph from the maintained graph_consumer producer")
    args = parser.parse_args()
    groups = set(args.group or ["core"])
    if "candidate-mcp" in groups:
        # The server's record is compared with the one the command installs for the same bytes.
        groups.add("candidate")
    binary = args.binary.resolve(strict=True)
    if not binary.is_file():
        parser.error("--binary must select an existing executable file")
    parent = args.work_dir.resolve(strict=True) if args.work_dir else None
    if parent is not None:
        if not parent.is_dir():
            parser.error("--work-dir must be an existing directory")
        if parent.is_relative_to(EXAMPLES):
            parser.error("scratch must be outside examples/ to keep sources read-only")
    graph_input = None
    if "graph" in groups:
        if args.graph_input is None:
            parser.error("--group graph requires --graph-input; see README producer command")
        graph_input = args.graph_input.resolve(strict=True)
        if not graph_input.is_file():
            parser.error("--graph-input must select a source graph JSON file")
    elif args.graph_input is not None:
        parser.error("--graph-input requires --group graph")
    cases = json.loads((LIBRARY / "cases.json").read_text(encoding="utf-8"))
    ids = set()
    for case in cases:
        if not re.fullmatch(r"[a-z][a-z0-9-]*", case["id"]) or case["id"] in ids:
            parser.error("case IDs must be unique lowercase path-safe names")
        ids.add(case["id"])
    workspace = Path(tempfile.mkdtemp(prefix="regen-transformations-", dir=parent))
    print(f"Scratch (retained on success and failure): {workspace}", flush=True)
    for name in ("inputs", "configs"):
        shutil.copytree(LIBRARY / name, workspace / name)
    verified = measurements.verify(LIBRARY, binary)
    measurements.verify_publications(LIBRARY, verified)
    for name in ("baseline", "document", "site"):
        shutil.copytree(EXAMPLES / name, workspace / "examples" / name)
    if graph_input is not None:
        shutil.copyfile(graph_input, workspace / "graph-source.json")
    (workspace / "out").mkdir()
    (workspace / "logs").mkdir()
    # Originals and installed intermediates are immutable inputs to later steps.
    # Retain exact bytes, not parsed values or candidate-authored digests.
    protected = {path: path.read_bytes()
                 for path in workspace.rglob("*") if path.is_file()}
    selected = [case for case in cases if case["group"] in groups]
    for case in selected:
        run_case(case, binary, workspace)
        for path, original in protected.items():
            if not path.is_file() or path.read_bytes() != original:
                raise RuntimeError(f"{case['id']}: modified or removed prior source/output {path}")
        for path in (workspace / "out" / case["id"]).rglob("*"):
            if path.is_file():
                protected[path] = path.read_bytes()
    for group, project in (('csv', 'csv'), ('xml', 'xml'), ('html-convert', 'html')):
        if group in groups:
            showcase.format_chain(LIBRARY, project, binary, workspace / ('showcase-' + project))
            print(f"PASS {project} showcase: both measurements and complete trace")
    print(f"PASS: {len(selected)} curated cases; outputs and logs: {workspace}")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, KeyError, RuntimeError) as error:
        print(f"FAIL: {error}", file=sys.stderr)
        sys.exit(1)
