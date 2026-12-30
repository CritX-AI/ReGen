#!/usr/bin/env python3
"""Build with nightly and run the LLVM libFuzzer runtime on Linux x86_64."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory

FUZZ = Path(__file__).resolve().parent
TARGET = "x86_64-unknown-linux-gnu"
NIGHTLY = "+nightly-2026-11-15"
RSS_MIB = 1536
ROOT = FUZZ.parent


def add_html5lib_seeds(corpus):
    upstream = Path(
        os.environ.get("REGEN_UPSTREAM_DIR", ROOT / ".regen-upstream")
    ) / "html5lib/tree-construction"
    if not upstream.is_dir():
        raise SystemExit(
            f"{upstream}: materialize the pinned html5lib tree-construction corpus first"
        )
    for path in sorted(upstream.rglob("*.dat")):
        data = path.read_bytes()
        if not data.startswith(b"#data\n"):
            raise SystemExit(f"{path}: content before first #data section")
        blocks = data.removeprefix(b"#data\n").split(b"\n\n#data\n")
        name = path.relative_to(upstream).as_posix().replace("/", "-")
        for number, block in enumerate(blocks, 1):
            if block.startswith(b"#errors\n"):
                source = b""
            else:
                source, separator, _ = block.partition(b"\n#errors\n")
                if not separator:
                    raise SystemExit(f"{path}: case {number} has no #errors section")
            (corpus / f"html5lib-{name}-{number:03}").write_bytes(
                bytes((143, 14, 0, 0)) + source
            )


def digests(directory):
    return {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in sorted(directory.iterdir()) if p.is_file()}

def comparison_runs(directory):
    return sum(int(path.read_text()) for path in directory.glob("*.count"))


def batch_worker(manifest):
    jobs = json.loads(manifest.read_text())
    processes = []
    for log, command in jobs:
        with open(log, "w") as output:
            try:
                processes.append(subprocess.Popen(command, stdout=output, stderr=subprocess.STDOUT))
            except OSError as error:
                print(error, file=output)
                processes.append(None)
    manifest.write_text(json.dumps([p.wait() if p is not None else 127 for p in processes]))


def run_session(args, jobs):
    if args.jobs == 1:
        (log, command), = jobs
        with log.open("w") as output:
            result = subprocess.run([*args.runner, *command], stdout=output, stderr=subprocess.STDOUT)
        return [result.returncode]

    with TemporaryDirectory(dir=args.output) as directory:
        manifest = Path(directory).resolve() / "batch.json"
        manifest.write_text(json.dumps([(str(log), command) for log, command in jobs]))
        result = subprocess.run([*args.runner, sys.executable, str(FUZZ / "run.py"), "--worker", str(manifest)])
        if result.returncode:
            return [result.returncode] * len(jobs)
        return json.loads(manifest.read_text())


def campaign(args, build, selected):
    passed = True
    for start in range(0, len(selected), args.jobs):
        active = {}
        for target in selected[start:start + args.jobs]:
            dest = args.output / target
            corpus = dest / "corpus"
            shutil.copytree(FUZZ / "corpus" / target, corpus)
            if target in ("csv", "tsv"):
                (corpus / f"field-bound.{target}").write_bytes(b"a\n" + b"x" * (1 << 20))
            if target == "html":
                add_html5lib_seeds(corpus)
            (dest / "artifacts").mkdir()
            counts = dest / "comparison-counts"
            counts.mkdir()
            binary = build / TARGET / "release" / target
            record = {
                "target": target,
                "source_commit": subprocess.check_output(
                    ["git", "rev-parse", "HEAD"], cwd=ROOT, text=True
                ).strip(),
                "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
                "seconds_requested": args.seconds,
                "jobs": args.jobs,
                "forks": args.forks,
                "initial": digests(corpus),
                "completed": False,
                "runs": 0,
                "seconds": 0,
                "comparison_runs": 0,
                "sessions": [],
            }
            (dest / "result.json").write_text(json.dumps(record, indent=2))
            active[target] = record

        remaining = args.seconds
        index = 1
        while active:
            # Keep each target's evolved corpus between bounded sessions.
            budget = min(1200, remaining)
            jobs = []
            for target in active:
                dest = args.output / target
                maximum = {"html": 4096, "csv": 2**20 + 3, "tsv": 2**20 + 3}.get(target, 65536)
                binary = build / TARGET / "release" / target
                command = [
                    "env",
                    f"REGEN_HTML_COMPARISON_COUNTS={dest / 'comparison-counts'}",
                    str(binary),
                    str(dest / "corpus"),
                    f"-seed={index}",
                    f"-max_len={maximum}",
                    f"-rss_limit_mb={RSS_MIB}",
                    "-timeout=15",
                    f"-max_total_time={budget}",
                    f"-artifact_prefix={dest / 'artifacts'}/",
                ]
                if args.forks > 1:
                    command.append(f"-fork={args.forks}")
                else:
                    command.append("-print_final_stats=1")
                if target == "html":
                    command.append(f"-dict={FUZZ / 'html.dict'}")
                jobs.append((dest / f"libfuzzer-{index}.log", command))
            exit_codes = run_session(args, jobs)
            for target, (log, command), code in zip(list(active), jobs, exit_codes, strict=True):
                record = active[target]
                dest = args.output / target
                text = log.read_text(errors="replace") if log.exists() else ""
                elapsed = re.search(r"Done (\d+) runs in (\d+) second", text)
                units = re.findall(r"stat::number_of_executed_units: (\d+)", text)
                duration = re.findall(r"stat::elapsed_time: (\d+)", text)
                progress = re.findall(r"^#(\d+)(?:\s|:)", text, re.MULTILINE)
                runtime = re.findall(
                    r"Service runtime: (?:(\d+)min )?([\d.]+)s", text
                )
                if elapsed:
                    runs, seconds = map(int, elapsed.groups())
                elif units and duration:
                    runs, seconds = int(units[-1]), int(duration[-1])
                elif progress and runtime:
                    minutes, remainder = runtime[-1]
                    runs = int(progress[-1])
                    seconds = max(1, int(minutes or 0) * 60 + int(float(remainder)))
                else:
                    runs, seconds = 0, 0
                coverage = re.findall(r"\bcov: (\d+)", text)
                record["sessions"].append(
                    dict(
                        command=command,
                        exit=code,
                        runs=runs,
                        seconds=seconds,
                        coverage=int(coverage[-1]) if coverage else None,
                        executions_per_second_per_worker=(
                            runs / seconds / args.forks if seconds else 0
                        ),
                    )
                )
                record["seconds"] += seconds
                record["runs"] += runs
                record.update(final=digests(dest / "corpus"), artifacts=digests(dest / "artifacts"))
                record["comparison_runs"] = comparison_runs(dest / "comparison-counts")
                failed = code != 0 or seconds < budget or not runs
                record["completed"] = not failed and remaining == budget
                done = failed or record["completed"]
                (dest / "result.json").write_text(json.dumps(record, indent=2) + ("\n" if done else ""))
                if done:
                    del active[target]
                    print(target, record["runs"], record["seconds"], "complete" if record["completed"] else "incomplete", flush=True)
                    passed &= record["completed"]
            remaining -= budget
            index += 1
    return 0 if passed else 1


def main():
    targets = sorted(p.stem for p in (FUZZ / "src/bin").glob("*.rs"))
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target", choices=["all", *targets])
    parser.add_argument("--seconds", type=int, default=3600)
    parser.add_argument("--jobs", type=int, default=1,
                        help=f"targets per batch (default: 1); budget N × {RSS_MIB:,} MiB RSS plus a margin")
    parser.add_argument("--forks", type=int, default=1,
                        help="libFuzzer fork workers per target (default: 1)")
    parser.add_argument("--output", type=Path, required=True, help="new campaign directory")
    parser.add_argument("--runner", nargs=argparse.REMAINDER, default=[], help="command prefix for the build and each batch session (last option)")
    argv = sys.argv[1:]
    # ArgumentParser treats a literal -- as its own separator even with REMAINDER.
    if "--runner" in argv:
        boundary = argv.index("--runner")
        args = parser.parse_args(argv[:boundary])
        args.runner = argv[boundary + 1:]
    else:
        args = parser.parse_args(argv)
    if args.seconds < 1:
        parser.error("--seconds must be positive")
    if args.jobs < 1:
        parser.error("--jobs must be positive")
    if args.forks < 1:
        parser.error("--forks must be positive")
    args.output.mkdir(parents=True, exist_ok=False)
    env = os.environ.copy()
    runtime = subprocess.check_output(["clang++", "-print-file-name=libclang_rt.fuzzer-x86_64.a"], text=True).strip()
    if not Path(runtime).is_file():
        sys.exit("Clang's x86_64 libFuzzer runtime is not installed")
    env["RUSTFLAGS"] = ("--cfg=fuzzing -Zsanitizer=address -Cpasses=sancov-module "
                        "-Cllvm-args=-sanitizer-coverage-level=4 "
                        "-Cllvm-args=-sanitizer-coverage-inline-8bit-counters "
                        "-Cllvm-args=-sanitizer-coverage-pc-table "
                        "-Cllvm-args=-sanitizer-coverage-trace-compares "
                        f"-Clinker=clang++ -Clink-arg={runtime} -Clink-arg=-lstdc++")
    build = Path(env.get("CARGO_TARGET_DIR", FUZZ / "target")).resolve()
    selected = targets if args.target == "all" else [args.target]
    subprocess.run([*args.runner, "env", "RUSTFLAGS=" + env["RUSTFLAGS"], "cargo", NIGHTLY, "build", "--locked", "--offline", "--release", "--target", TARGET,
                    "--target-dir", str(build), *[arg for t in selected for arg in ("--bin", t)]], cwd=FUZZ, env=env, check=True)
    return campaign(args, build, selected)


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--worker":
        batch_worker(Path(sys.argv[2]))
        sys.exit(0)
    sys.exit(main())
