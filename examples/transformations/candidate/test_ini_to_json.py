# SPDX-License-Identifier: Apache-2.0
"""Exercise the customer boundary, including the bytes claimed by each leaf."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
TABLE = HERE.parent / "inputs/ini/ini-to-json.rules.json"


class IniAdapter(unittest.TestCase):
    def run_candidate(self, source, table=TABLE):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        folder = Path(work.name)
        (folder / "input.ini").write_bytes(source)
        process = subprocess.run([sys.executable, "-IB", HERE / "ini_to_json.py", "input.ini", table, "output"],
                                 cwd=folder, capture_output=True, timeout=10, check=False)
        return process, folder

    def test_exact_input_spans_survive_escaped_names_and_repeated_values(self):
        source = "  [µ/~]\r\n x = x \r\n a/b~=é\r\n n=-1.25\r\n flag=true\r\n empty=\r\n".encode()
        process, folder = self.run_candidate(source)
        self.assertEqual(process.returncode, 0, process.stderr)
        self.assertEqual(json.loads((folder / "output.json").read_bytes()),
                         {"µ/~": {"x": "x", "a/b~": "é", "n": -1.25, "flag": True}})
        entries = json.loads((folder / "output.elements.json").read_bytes())["elements"]
        leaves = {(e["address"], e["role"]): e["span"] for e in entries if "span" in e}
        prefix = "/µ~1~0"
        self.assertEqual(leaves[prefix, "name"], {"start": 3, "end": 7})
        value_start = source.index(b"= x") + 2
        self.assertEqual(leaves[prefix + "/x", "value"], {"start": value_start, "end": value_start + 1})
        self.assertEqual(leaves[prefix + "/a~1b~0", "value"]["start"], source.index("é".encode()))
        self.assertEqual(leaves[prefix + "/empty", "value"]["start"], len(source) - 2)
        for entry in entries:
            if "span" in entry:
                span = entry["span"]
                self.assertEqual(source[span["start"]:span["end"]].decode(), entry["value"])

    def test_no_products_for_ambiguous_malformed_or_oversized_input(self):
        for data, reason in [(b"[s]\na=1\na=2", b"duplicate key"), (b"[s]\n[s]", b"duplicate section"),
                             (b"no_section=3", b"inside a section"), (b"[]", b"invalid section"),
                             (b"[s]\na=\xff", b"utf-8"), (b"[s]\na=" + b"a" * 65537, b"element-list limit"),
                             (b"[s]\n" + b"/" * 127 + b"=x", b"element-list limit"),
                             (b";" + b" " * (1 << 20), b"1 MiB")]:
            with self.subTest(reason=reason):
                process, folder = self.run_candidate(data)
                self.assertNotEqual(process.returncode, 0)
                self.assertIn(reason, process.stderr)
                self.assertEqual(list(folder.glob("output*")), [])

    def test_repeated_rule_cannot_relabel_the_trace(self):
        data = json.loads(TABLE.read_bytes())
        data["rules"].append(data["rules"][0])
        with tempfile.TemporaryDirectory() as work:
            table = Path(work) / "ambiguous.json"
            table.write_text(json.dumps(data))
            process, folder = self.run_candidate(b"[s]\nx=x\n", table)
            self.assertNotEqual(process.returncode, 0)
            self.assertIn(b"ambiguous INI rule", process.stderr)
            self.assertEqual(list(folder.glob("output*")), [])


if __name__ == "__main__":
    unittest.main()
