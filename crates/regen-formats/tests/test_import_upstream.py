# SPDX-License-Identifier: Apache-2.0
"""Set REGEN_PIN_ARCHIVES to the supplied archive directory for full reproduction."""
import os
from pathlib import Path
import tempfile
import unittest

if __package__:
    from . import import_upstream as importer
else:
    import import_upstream as importer


class ImportPins(unittest.TestCase):
    def test_csv_profile_refuses_only_unquoted_coordinates(self):
        names = ["location_coordinates", *map(str, range(11))]
        cases, matching = importer.csv_cases(lambda _: [f"csvs/{name}.csv" for name in names],
                                             lambda suite, path: path.encode(), lambda path, data, member: path)
        self.assertEqual(matching["selected_cases"], 12)
        self.assertEqual([case["id"] for case in cases if case["expected_disposition"] != "completed"],
                         ["csv-spectrum/location_coordinates"])
        for case in cases:
            self.assertEqual(case["oracle"], case["input"].replace("/csvs/", "/json/").replace(".csv", ".json"))

    @unittest.skipUnless(os.environ.get("REGEN_PIN_ARCHIVES"), "requires supplied pinned archives")
    def test_clean_import_reproduces_every_pin(self):
        pins = Path(__file__).with_name("upstream")
        with tempfile.TemporaryDirectory() as work:
            output = Path(work) / "pins"
            importer.import_pins(Path(os.environ["REGEN_PIN_ARCHIVES"]), output)
            files = {"sources.json", "NOTICE"} | {
                f"{suite}/{kind}.json" for suite in ("json", "yaml", "toml", "commonmark", "csv-spectrum", "xml")
                for kind in ("cases", "files")}
            self.assertEqual({p.relative_to(output).as_posix() for p in output.rglob("*") if p.is_file()}, files)
            for path in sorted(files):
                self.assertEqual((output / path).read_bytes(), (pins / path).read_bytes(), path)
