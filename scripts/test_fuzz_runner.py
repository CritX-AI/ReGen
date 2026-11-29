"""Exercise batched fuzz sessions without building the fuzzers."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import runpy
import sys
import tempfile
import unittest

FUZZ = Path(__file__).resolve().parents[1] / "fuzz"
PREFIX = """\
import os
from pathlib import Path
import sys

trace = Path(sys.argv[1])
with trace.open('a+') as output:
    output.seek(0)
    session = len(output.readlines()) + 1
    output.write(f'{session}\\n')
os.environ['BATCH_SESSION'] = str(session)
os.execv(sys.argv[2], sys.argv[2:])
"""
FUZZER = """\
#!/usr/bin/env python3
import os
from pathlib import Path
import sys
import time

target = Path(sys.argv[0]).name
corpus = Path(sys.argv[1])
flags = dict(arg.split('=', 1) for arg in sys.argv[2:])
seed = int(flags['-seed'])
budget = int(flags['-max_total_time'])
if seed > 1 and not (corpus / f'seed-{seed - 1}').is_file():
    sys.exit('previous session corpus missing')
(corpus / f'seed-{seed}').write_text(target)
print(f'{target} batch={os.environ["BATCH_SESSION"]} seed={seed}', flush=True)
if target == 'json':
    # The failing target can only return its expected exit code if its peer started.
    peer = corpus.parent.parent / 'jsonb' / 'corpus' / 'seed-1'
    deadline = time.monotonic() + 5
    while not peer.is_file() and time.monotonic() < deadline:
        time.sleep(0.01)
    if not peer.is_file():
        sys.exit('batch peer did not start')
    (Path(flags['-artifact_prefix']) / 'retained').write_text(target)
    sys.exit(7)
if target == 'jsonl':
    budget -= 1
print(f'Done 42 runs in {budget} second(s)', file=sys.stderr)
"""


@unittest.skipUnless(os.name == "posix", "the runner uses POSIX executables")
class FuzzScheduling(unittest.TestCase):
    def test_batch_sessions_keep_other_targets_running(self):
        runner = runpy.run_path(str(FUZZ / "run.py"))
        targets = ["json", "jsonb", "jsonl", "mapping"]
        with tempfile.TemporaryDirectory(prefix="fuzz test ") as directory:
            root = Path(directory)
            prefix = root / "prefix.py"
            prefix.write_text(PREFIX)
            trace = root / "trace"
            output = root / "campaign"
            output.mkdir()
            build = root / "build"
            binaries = build / runner["TARGET"] / "release"
            binaries.mkdir(parents=True)
            for target in targets:
                fuzzer = binaries / target
                fuzzer.write_text(FUZZER)
                fuzzer.chmod(0o755)

            args = argparse.Namespace(output=output, seconds=1201, jobs=2, forks=1,
                                      runner=[sys.executable, str(prefix), str(trace)])
            self.assertEqual(runner["campaign"](args, build, targets), 1)
            self.assertEqual(trace.read_text().splitlines(), ["1", "2", "3", "4"])
            for target, batches, observed, code, complete in [
                ("json", [1], [0], 7, False),
                ("jsonb", [1, 2], [1200, 1], 0, True),
                ("jsonl", [3], [1199], 0, False),
                ("mapping", [3, 4], [1200, 1], 0, True),
            ]:
                with self.subTest(target=target):
                    dest = output / target
                    record = json.loads((dest / "result.json").read_text())
                    self.assertEqual(record["jobs"], 2)
                    self.assertEqual(record["seconds_requested"], 1201)
                    self.assertEqual(record["completed"], complete)
                    self.assertEqual(record["seconds"], sum(observed))
                    self.assertEqual(record["runs"], 42 * sum(seconds > 0 for seconds in observed))
                    self.assertEqual([s["seconds"] for s in record["sessions"]], observed)
                    self.assertEqual([s["exit"] for s in record["sessions"]], [code] * len(batches))
                    self.assertEqual(set(dest.glob("libfuzzer-*.log")),
                                     {dest / f"libfuzzer-{i}.log" for i in range(1, len(batches) + 1)})
                    final = record["initial"].copy()
                    digest = hashlib.sha256(target.encode()).hexdigest()
                    for seed, (batch, seconds, session) in enumerate(zip(batches, observed, record["sessions"], strict=True), 1):
                        log = f"{target} batch={batch} seed={seed}\n"
                        if seconds:
                            log += f"Done 42 runs in {seconds} second(s)\n"
                        self.assertEqual((dest / f"libfuzzer-{seed}.log").read_text(), log)
                        self.assertIn(f"-max_total_time={1200 if seed == 1 else 1}", session["command"])
                        final[f"seed-{seed}"] = digest
                    self.assertEqual(record["final"], final)
                    self.assertEqual(record["artifacts"], {"retained": digest} if code else {})
