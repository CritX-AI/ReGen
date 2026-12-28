#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""The requirement documents of the four synthetic example projects.

Each set starts with synthetic records.json inputs and an explicit structural mapping.
The chains exercise distinct combinations of reconstruction and loss policies.

  run   --binary REGEN --work-dir DIR --output DIR [--traces DIR]
        write the documents, records and named files to a separate directory
  check --binary REGEN --work-dir DIR
        replay the checked-in chains in scratch, compare documents and read-backs by digest,
        and compare the measurements used in guide figures

Use examples/transformations/measurements.py to verify all measurements in scratch.

Per project the run output holds: `records.json` with `records-mapping.json` (the input of the one-off
production), `mapping.json`, `loss.json` and `ubproject.toml` (the resources the steps bind), the documents,
the read-backs (`NAME.json`), `chain.json` (`critx.example-format-chain/1`), `production/` (the measure record of
each step of the one-off production: records to RST, and RST to ReqIF where the chain starts from ReqIF) and
`measure/` (the measure record of each step of the chain). In `chain.json`, `explore` names the first step's
trace and metrics. The trace is not kept here: that step's `regen measure --trace` command writes it under
`out/measure/STEP/`, and `run --traces DIR` keeps it as `DIR/PROJECT/measure/STEP/regen-trace.json`.
Every command in `chain.json` is written as it was run: from the project directory, the binary named `regen`.
Nothing here builds or discovers a binary, calls Cargo or fetches anything.
"""
import argparse
import hashlib
import json
import shlex
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

if __package__:
    from . import showcase
else:
    import showcase

HERE = Path(__file__).resolve().parent
RUN_EXCLUDED = ("command", "working_directory", "source_hashes", "source_changed_during_run", "host_build_artifact_hashes",
                "schema_errors", "stdout", "stderr", "requirements")
RESOURCES = ("mapping.json", "loss.json", "ubproject.toml")
# A project: the document its production ends in, then its chain as (label, title, from file, format, to file, format, read back).
PROJECTS = {
    "set-d": {
        "title": "Requirements into a model",
        "first": ("set-d.reqif", "reqif"),
        "steps": [("Model", "ReqIF into a SysML v2 model", "set-d.reqif", "reqif", "set-d.sysml", "sysml", True),
                  ("Document", "ReqIF into Sphinx-Needs RST", "set-d.reqif", "reqif", "requirements.rst", "rst-needs", False)],
        "records": ("set-d.reqif", "reqif"),
    },
    "set-b": {
        "title": "The exchange round trip",
        "first": ("exchange.reqif", "reqif"),
        "steps": [("Import", "ReqIF into Sphinx-Needs RST", "exchange.reqif", "reqif", "requirements.rst", "rst-needs", False),
                  ("Export", "Sphinx-Needs RST back into ReqIF", "requirements.rst", "rst-needs", "response.reqif", "reqif", True),
                  ("Model", "ReqIF into a SysML v2 model", "exchange.reqif", "reqif", "supervisor.sysml", "sysml", False)],
        "records": ("response.reqif", "reqif"),
    },
    "set-c": {
        "title": "Documents into a delivery",
        "first": ("software-requirements.rst", "rst-needs"),
        "steps": [("Export", "Sphinx-Needs RST into ReqIF", "software-requirements.rst", "rst-needs", "delivery.reqif", "reqif", True),
                  ("Model", "ReqIF into a SysML v2 model", "delivery.reqif", "reqif", "acquisition-gate.sysml", "sysml", False)],
        "records": ("delivery.reqif", "reqif"),
    },
    "set-a": {
        "title": "Out to an exchange file and back",
        "first": ("requirements.rst", "rst-needs"),
        "steps": [("Export", "Sphinx-Needs RST into ReqIF", "requirements.rst", "rst-needs", "set-a.reqif", "reqif", False),
                  ("Import", "ReqIF back into Sphinx-Needs RST", "set-a.reqif", "reqif", "requirements.returned.rst", "rst-needs", True),
                  ("Model", "ReqIF into a SysML v2 model", "set-a.reqif", "reqif", "batch.sysml", "sysml", False)],
        "records": ("requirements.returned.rst", "rst-needs"),
    },
}


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def dump(path, value):
    Path(path).write_text(json.dumps(value, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")


def identifier(name):
    return name.replace(".", "-")


def bound(*formats):
    """The resources a step binds, by its two formats: (option, file) pairs."""
    resources = [("--needs-config", "ubproject.toml")] if "rst-needs" in formats else []
    if "json" not in formats:
        resources += [("--mapping", "mapping.json"), ("--loss", "loss.json")]
    return resources


def command(kept, source, source_format, target, target_format):
    """One step as one shell line, run from the project directory. A step between ReqIF and RST also runs its declared inverse."""
    inverse = ["--inverse"] if {source_format, target_format} == {"reqif", "rst-needs"} else []
    return shlex.join(["regen", "measure", "--from", source_format, "--to", target_format, "--input", source, "--output", f"out/{kept}", "--destination", target, "--trace",
                       "--evidence", "complete"]
                      + inverse + [part for pair in bound(source_format, target_format) for part in pair])


def read_back(kept, source, source_format):
    """The line that reads a written document back into the view as JSON."""
    return shlex.join(["regen", "convert", "--from", source_format, "--to", "json", "--input", source, "--output", f"out/{kept}-read-back", "--destination", f"{source}.json"]
                      + [part for pair in bound(source_format, "json") for part in pair])


# The first line of every step: `regen` installs its output into a directory that exists.
MKDIR = "mkdir -p out/measure"


def regen(binary, arguments, cwd, prepare=True):
    """Run one command of a chain, given as its shell line or its words: `regen` is the given binary, and `mkdir -p DIR` makes
    DIR. Returns the result line. With `prepare`, the parent of the output is made first; without, the line runs as written."""
    arguments = shlex.split(arguments) if isinstance(arguments, str) else arguments
    if arguments[:2] == ["mkdir", "-p"]:
        for name in arguments[2:]: (Path(cwd) / name).mkdir(parents=True, exist_ok=True)
        return ""
    out = Path(cwd) / arguments[arguments.index("--output") + 1]
    shutil.rmtree(out, ignore_errors=True)
    if prepare: out.parent.mkdir(parents=True, exist_ok=True)
    result = subprocess.run([str(binary), *arguments[1:]], cwd=cwd, capture_output=True, timeout=600, check=False)
    if result.returncode != 0:
        raise RuntimeError(f"{shlex.join(arguments)} exited {result.returncode} in {cwd}\n{result.stderr.decode('utf-8', 'replace')}")
    return result.stdout.decode("utf-8", "replace").strip()


def evidence(view):
    """Requirements whose every verifying case has a recorded pass, from a view read back; None where the view holds no recorded pass."""
    links = view.get("links", {})
    requirements = [key for key, item in view["items"].items() if item.get("type") in ("req", "requirement")]
    named = [[case for case, targets in links.get("verifies", {}).items() if key in targets] for key in requirements]
    passed = set(links.get("passed", {}))
    return (sum(1 for cases in named if cases and all(case in passed for case in cases)) if "passed" in links else None), len(requirements), sum(len(cases) for cases in named)


def expected_records(source):
    """What a chain returns of the records the production read. A view names a link by type, source and target: a link member
    returns as an array, and the cases a run lists as passed return in the order of the cases, whatever order the run wrote."""
    listed = lambda value: [value] if isinstance(value, str) else value
    cases = []
    for record in source["requirements"]:
        cases += [case for case in listed(record["verification"]) if case not in cases]
    rank = lambda case: cases.index(case) if case in cases else len(cases)
    wanted = {"requirements": [dict(record, verification=listed(record["verification"])) for record in source["requirements"]]}
    if "integration" in source:
        wanted["integration"] = {"contracts": source["integration"]["contracts"]}
    wanted["runs"] = [dict({key: value for key, value in run.items() if key not in RUN_EXCLUDED}, passed_tests=sorted(run["passed_tests"], key=rank)) for run in source["runs"]]
    return wanted


def produce(binary, work, project, spec, traces, projects):
    directory, scratch = projects / project, Path(work) / project
    scratch.mkdir(parents=True)
    for name in ("records.json", "records-mapping.json", *RESOURCES):
        shutil.copyfile(HERE / project / name, scratch / name)
    directory.mkdir(parents=True)
    for name in ("records.json", "records-mapping.json"):
        shutil.copyfile(scratch / name, directory / name)

    def step(kept, source, source_format, target, target_format):
        arguments = command(kept, source, source_format, target, target_format)
        line = regen(binary, arguments, scratch)
        # A measurement installs its records; its complete record keeps the converted file.
        converted = subprocess.run([str(binary), "evidence", "read", f"out/{kept}/regen-evidence.zip", f"forward/{target}"],
                                   cwd=scratch, capture_output=True, timeout=600, check=True).stdout
        (scratch / target).write_bytes(converted)
        showcase.retain_record(scratch / "out" / kept, directory / kept)
        if traces:
            (Path(traces) / project / kept).mkdir(parents=True, exist_ok=True)
            shutil.copyfile(scratch / "out" / kept / "regen-trace.json", Path(traces) / project / kept / "regen-trace.json")
        print(f"  {kept}: {line}")
        return arguments

    print(f"{project}: the one-off production")
    first, first_format = spec["first"]
    regen(binary, ["regen", "convert", "--from", "json", "--to", "json", "--conversion", "json-records-to-requirements", "--input", "records.json", "--output", "out/view", "--destination", "view.json",
                   "--mapping", "records-mapping.json"], scratch)
    shutil.copyfile(scratch / "out" / "view" / "view.json", scratch / "view.json")
    produced = first if first_format == "rst-needs" else "production.rst"
    step("production/rst", "view.json", "json", produced, "rst-needs")
    if first_format == "reqif":
        step("production/reqif", produced, "rst-needs", first, "reqif")
    print(f"{project}: the chain")
    files, steps = [(first, "input")], []
    for label, title, source, source_format, target, target_format, back in spec["steps"]:
        kept = f"measure/{label.lower()}"
        lines = [MKDIR, step(kept, source, source_format, target, target_format)]
        files.append((target, "output"))
        # The side files of a step, each by the id of its entry in `files`.
        entry = {"from": identifier(source), "to": identifier(target), "label": label, "title": title, "metrics": f"{kept}/regen-metrics.json", "command": lines}
        entry.update((option.lstrip("-").replace("-", "_"), identifier(name)) for option, name in bound(source_format, target_format))
        if back:
            lines.append(read_back(kept, target, target_format))
            regen(binary, lines[-1], scratch)
            shutil.copyfile(scratch / "out" / f"{kept}-read-back" / f"{target}.json", scratch / f"{target}.json")
            files.append((f"{target}.json", "read-back"))
            entry["read_back"] = identifier(f"{target}.json")
        steps.append(entry)
    files += [("ubproject.toml", "configuration"), ("mapping.json", "mapping"), ("loss.json", "loss")]
    for name, _ in files:
        shutil.copyfile(scratch / name, directory / name)
    dump(directory / "chain.json", {"format": "critx.example-format-chain/1", "title": spec["title"],
         "files": [{"id": identifier(name), "path": name, "label": name, "role": role} for name, role in files], "steps": steps,
         "explore": {"trace": steps[0]["metrics"].replace("regen-metrics.json", "regen-trace.json"), "metrics": steps[0]["metrics"]}})
    # The closing check: the project's records from the last file of the chain, and its evidence number from every read-back.
    records = json.loads((scratch / "records.json").read_text(encoding="utf-8"))
    name, source_format = spec["records"]
    if not (scratch / f"{name}.json").is_file():
        regen(binary, ["regen", "convert", "--from", source_format, "--to", "json", "--input", name, "--output", "out/view-back", "--destination", f"{name}.json"] + [part for pair in bound(source_format, "json") for part in pair], scratch)
        shutil.copyfile(scratch / "out" / "view-back" / f"{name}.json", scratch / f"{name}.json")
    regen(binary, ["regen", "convert", "--from", "json", "--to", "json", "--conversion", "requirements-to-json-records", "--input", f"{name}.json", "--output", "out/records", "--destination", "records.json",
                   "--mapping", "records-mapping.json"], scratch)
    back = json.loads((scratch / "out" / "records" / "records.json").read_text(encoding="utf-8"))
    print(f"  back to records from {name}: {'the records, a link member as an array and the passed cases in the order of the cases' if back == expected_records(records) else 'DIFFERENT'}")
    for target, role in files:
        if role == "read-back":
            found = evidence(json.loads((directory / target).read_text(encoding="utf-8")))
            print(f"  same trace from {target}: evidence {found[0]} of {found[1]} requirements, {found[2]} verify links")
    for target, role in files:
        if role in ("input", "output", "read-back"):
            print(f"  {target}: {(directory / target).stat().st_size} bytes, sha256 {digest(directory / target)[:16]}")
    if project in showcase.CHAINS:
        for name, data in showcase.documents(directory, binary, scratch).items():
            (directory / name).write_bytes(data)


def check(binary, work):
    failures = []
    for project in PROJECTS:
        source = HERE / project
        chain = json.loads((source / "chain.json").read_text(encoding="utf-8"))
        paths = {entry["id"]: entry["path"] for entry in chain["files"]}
        for step in chain["steps"]:
            # Each command again, on the kept files, in scratch: the document it writes is the kept one, and its record names both.
            scratch = Path(work) / project / identifier(step["label"].lower().replace(" ", "-"))
            scratch.mkdir(parents=True)
            for name in paths.values():
                shutil.copyfile(source / name, scratch / name)
            written = paths[step["to"]]
            # As written: the first line makes the directory the others install into.
            if step["command"][0] != MKDIR:
                failures.append(f"{project}: the first command of {step['label']} is not {MKDIR}")
            for line in step["command"]:
                regen(binary, line, scratch, prepare=False)
            measured = next(line for line in step["command"] if line.startswith("regen measure "))
            words = shlex.split(measured)
            out = scratch / words[words.index("--output") + 1]
            forward = subprocess.run(
                [str(binary), "evidence", "read", str(out / "regen-evidence.zip"), f"forward/{written}"],
                capture_output=True, timeout=600, check=True,
            ).stdout
            if hashlib.sha256(forward).hexdigest() != digest(source / written):
                failures.append(f"{project}: {measured} does not write the kept {written}")
            if "read_back" in step:
                line = next(line for line in step["command"] if line.startswith("regen convert "))
                words = shlex.split(line)
                kept = paths[step["read_back"]]
                if digest(scratch / words[words.index("--output") + 1] / kept) != digest(source / kept):
                    failures.append(f"{project}: {line} does not write the kept {kept}")
            if project in showcase.CHAINS:
                if (source / step["metrics"]).read_bytes() != (out / "regen-metrics.json").read_bytes():
                    failures.append(f"{project}: regenerate {step['metrics']}")
        if project in showcase.CHAINS:
            for name, data in showcase.documents(source, binary, scratch, replay=True).items():
                if (source / name).read_bytes() != data:
                    failures.append(f"{project}: regenerate {name}")
        print(f"{project}: replayed {len(chain['steps'])} measured steps")
    for failure in failures:
        print(f"FAIL {failure}")
    print("check: " + ("ok" if not failures else f"{len(failures)} failures"))
    return len(failures)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    for name in ("run", "check"):
        sub = commands.add_parser(name)
        sub.add_argument("--binary", required=True, type=Path, help="the regen executable, built with reqif, rst and sysml")
        sub.add_argument("--work-dir", required=True, type=Path, help="existing scratch parent; a fresh child is allocated")
        if name == "run":
            sub.add_argument("--output", required=True, type=Path, help="new or empty output directory; " + showcase.REPLACE)
            sub.add_argument("--traces", type=Path, help="keep the trace of every step under this directory")
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    parent = showcase.outside_library(args.work_dir)
    if args.command == "run":
        projects = showcase.output_directory(args.output)
        if args.traces:
            args.traces = showcase.output_directory(args.traces)
    work = Path(tempfile.mkdtemp(prefix="regen-projects-", dir=parent))
    print(f"binary sha256 {digest(binary)}; scratch {work}")
    if args.command == "check":
        return 1 if check(binary, work) else 0
    for project, spec in PROJECTS.items():
        produce(binary, work, project, spec, args.traces, projects)
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, KeyError, RuntimeError) as error:
        print(f"FAIL: {error}", file=sys.stderr)
        sys.exit(1)
