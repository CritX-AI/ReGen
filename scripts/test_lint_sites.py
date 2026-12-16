# SPDX-License-Identifier: Apache-2.0
"""The lint record's comparison with a base, including reviewed groups of crates."""
import importlib.util
from pathlib import Path
import tempfile
import unittest

SPEC = importlib.util.spec_from_file_location(
    "lint_sites", Path(__file__).resolve().parents[1] / "ci/lint-sites.py")
lint_sites = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(lint_sites)

HEADER = lint_sites.HEADER
GROUPS = {"regen-core": ("regen-core", "regen-formats"), "regen-formats": ("regen-core", "regen-formats")}
KNOWN = {"regen-core", "regen-formats", "regen-render", "regen-build"}


def record(*rows):
    """A record: (lint, crate, count) rows, each at its own site."""
    return [HEADER] + [f"{lint}\t{crate}\tsrc/{n}.rs\titem\tf{n:015}\t{count}"
                       for n, (lint, crate, count) in enumerate(rows)]


LINT = "clippy::indexing_slicing"
BASE = record((LINT, "regen-formats", 2), (LINT, "regen-core", 1), (LINT, "regen-build", 1))


def passes(lines, groups=GROUPS):
    try:
        lint_sites.check_totals(lines, BASE, groups)
    except SystemExit:
        return False
    return True


class Groups(unittest.TestCase):
    def test_a_group_compares_the_sum_of_its_crates(self):
        # The codec's two sites moved from one crate of the group to the other.
        moved = record((LINT, "regen-core", 3), (LINT, "regen-build", 1))
        self.assertTrue(passes(moved))
        self.assertFalse(passes(moved, groups={}))

    def test_a_new_site_in_either_crate_of_the_group_fails_unless_the_sum_holds(self):
        self.assertFalse(passes(record((LINT, "regen-core", 3), (LINT, "regen-formats", 1),
                                       (LINT, "regen-build", 1))))
        self.assertFalse(passes(record((LINT, "regen-formats", 3), (LINT, "regen-core", 1),
                                       (LINT, "regen-build", 1))))
        # A deletion elsewhere in the group pays for the addition: the rule is as coarse as
        # the totals it compares.
        self.assertTrue(passes(record((LINT, "regen-core", 2), (LINT, "regen-formats", 1),
                                      (LINT, "regen-build", 1))))

    def test_a_crate_outside_any_group_is_compared_as_before(self):
        self.assertFalse(passes(record((LINT, "regen-formats", 2), (LINT, "regen-core", 1),
                                       (LINT, "regen-build", 2))))
        self.assertFalse(passes(record((LINT, "regen-formats", 1), (LINT, "regen-core", 1),
                                       (LINT, "regen-build", 2))))

    def test_malformed_rows_are_refused(self):
        commit = "e6c057e"
        for rows in [
            # Duplicate, overlapping, a single crate, a crate named twice.
            f"regen-core,regen-formats\t{commit}\tmoved\nregen-core,regen-formats\t{commit}\tmoved\n",
            f"regen-core,regen-formats\t{commit}\tmoved\nregen-core,regen-render\t{commit}\tmoved\n",
            f"regen-core\t{commit}\talone\n",
            f"regen-core,regen-core\t{commit}\ttwice\n",
            # An empty, unknown or malformed crate name.
            f"regen-core,\t{commit}\tempty name\n",
            f",regen-core\t{commit}\tempty name\n",
            f"regen-core,regen-unknown\t{commit}\tunknown\n",
            f"regen-core,regen-formats+regen-render\t{commit}\tjoined\n",
            f"regen-core+regen-formats,regen-render\t{commit}\tjoined\n",
            f"regen-core, regen-formats\t{commit}\tspace\n",
            # A malformed row or commit.
            f"regen-core,regen-formats\t{commit}\n",
            f"regen-core,regen-formats\t{commit}\t \n",
            f"regen-core,regen-formats\t{commit}\tmoved\textra\n",
            "regen-core,regen-formats\tHEAD\tmoved\n",
            "regen-core,regen-formats\tabc\tmoved\n",
            "regen-core,regen-formats\tE6C057E\tmoved\n",
            "regen-core,regen-formats\t\tmoved\n",
        ]:
            with self.subTest(rows=rows), tempfile.TemporaryDirectory() as tmp:
                path = Path(tmp) / "groups.tsv"
                path.write_text(rows, encoding="utf-8")
                with self.assertRaises(SystemExit):
                    lint_sites.read_groups(path, KNOWN)

    def test_a_group_is_identified_by_its_members(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "groups.tsv"
            path.write_text("regen-core,regen-formats\te6c057e\tmoved\n"
                            "regen-render,regen-build\te6c057e\tmoved\n", encoding="utf-8")
            groups = lint_sites.read_groups(path, KNOWN)
        self.assertEqual(groups["regen-core"], ("regen-core", "regen-formats"))
        self.assertEqual(groups["regen-render"], ("regen-build", "regen-render"))
        # A deletion in one group cannot pay for an addition in another.
        base = record((LINT, "regen-core", 1), (LINT, "regen-render", 1))
        current = record((LINT, "regen-core", 2))
        with self.assertRaises(SystemExit):
            lint_sites.check_totals(current, base, groups)

    def test_the_reviewed_groups_file_reads(self):
        self.assertEqual(lint_sites.read_groups(), GROUPS)


if __name__ == "__main__":
    unittest.main()
