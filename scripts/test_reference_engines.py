import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import reference_engines as engines


class ExportRecord(unittest.TestCase):
    def test_named_root_command_is_portable(self):
        relative = Path("examples/transformations/inputs/requirements/sysml-json/libraries.sysml")
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            (directory / "sysml-v2-pilot").mkdir()
            result = directory / "local.json"
            with patch.object(engines, "verify_environment", return_value={}), \
                 patch.object(engines, "run_engine", return_value=(b"[]", 0, "")):
                status = engines.main(["run", "sysml-v2-pilot", str(engines.ROOT / relative),
                                       "--export-root", "Local", "--result", str(result), "--output", tmp])
            self.assertEqual(status, 0)
            record = json.loads(result.with_suffix(".json.engine.json").read_text())
            self.assertEqual(record["command"], ["python3", "scripts/reference_engines.py", "run",
                             "sysml-v2-pilot", relative.as_posix(), "--export-root", "Local",
                             "--result", "local.json"])
