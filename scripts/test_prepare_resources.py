# SPDX-License-Identifier: Apache-2.0
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


class PrepareResourcesTest(unittest.TestCase):
    def test_demo_prepares_bound_native_inputs(self):
        studio = Path(__file__).resolve().parents[1] / "examples" / "logo-studio"
        demo = studio / "four-part" / "four-part-demo.json"
        with tempfile.TemporaryDirectory() as work:
            output = Path(work) / "prepared"
            result = subprocess.run(
                [sys.executable, str(studio / "prepare_resources.py"), str(demo), str(output)],
                check=True, capture_output=True, text=True, timeout=10,
            )
            paths = json.loads(result.stdout)
            state = json.loads(Path(paths["initial_state"]).read_bytes())
            inventory = json.loads(Path(paths["resource_inventory"]).read_bytes())
            self.assertEqual(inventory["format"], "regen.four-part-resource-inventory/1")
            resources = {}
            for entry in inventory["resources"]:
                path = Path(entry["path"])
                self.assertEqual(path.parent, output)
                raw = path.read_bytes()
                artifact = entry["artifact"]
                self.assertEqual(artifact["bytes"], len(raw))
                self.assertEqual(artifact["sha256"], hashlib.sha256(raw).hexdigest())
                resources[entry["logical_id"]] = artifact, raw
            for name in ("specimen", "recipe"):
                binding = state[name]
                self.assertEqual(binding["sha256"], resources[binding["id"]][0]["sha256"])
            source_map = json.loads(resources["four-part-source-map"][1])
            for template, source, suffix in (
                ("four-part-svg-template", "synthetic-geometry", ".svg.tera"),
                ("four-part-css-template", "synthetic-css-source", ".css.tera"),
            ):
                raw = demo.with_suffix(suffix).read_bytes()
                self.assertEqual(resources[template][1], raw)
                self.assertIn(resources[source][0], source_map["sources"])
                self.assertTrue(any(
                    span["template"] == template and span["source"] == source
                    and span["template_end"] == span["source_end"] == len(raw)
                    for span in source_map["spans"]
                ))
