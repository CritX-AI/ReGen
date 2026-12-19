# SPDX-License-Identifier: Apache-2.0
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

if __package__:
    from . import produce
else:
    import produce


class Check(unittest.TestCase):
    def test_check_compares_the_archived_forward_product(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        project = root / "example"
        project.mkdir()
        (project / "result").write_bytes(b"kept\r\n")
        metrics = '{"implementation":{"package_sha256":"same"}}'
        (project / "metrics").write_text(metrics)
        step = {"label": "Export", "to": "product", "metrics": "metrics",
                "command": [produce.MKDIR, "regen measure --output out/measure/export --evidence complete"]}
        (project / "chain.json").write_text(json.dumps({
            "files": [{"id": "product", "path": "result"}], "steps": [step]}))

        def run(command, **options):
            if command[1] == "measure":
                out = options["cwd"] / "out/measure/export"
                out.mkdir()
                (out / "regen-metrics.json").write_text(metrics)
                return subprocess.CompletedProcess(command, 0, b"")
            archive = work / "example/export/out/measure/export/regen-evidence.zip"
            self.assertEqual(command, ["regen", "evidence", "read", str(archive), "forward/result"])
            self.assertTrue(options["check"])
            return subprocess.CompletedProcess(command, 0, product)

        with (patch.object(produce, "HERE", root), patch.object(produce, "PROJECTS", ["example"]),
              patch.object(subprocess, "run", run), patch("builtins.print")):
            for product, failures in [(b"kept\r\n", 0), (b"changed", 1)]:
                work = root / str(failures)
                self.assertEqual(produce.check(Path("regen"), work), failures)
