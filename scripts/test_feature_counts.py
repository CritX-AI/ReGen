# SPDX-License-Identifier: Apache-2.0
"""Check the documented Linux CLI build sizes against the locked Cargo graph."""
import json
from pathlib import Path
import platform
import re
import subprocess
import unittest


class FeatureCounts(unittest.TestCase):
    @unittest.skipUnless(platform.system() == "Linux" and platform.machine() == "x86_64",
                         "the documented normal-edge counts are for Linux x86_64")
    def test_named_build_package_counts(self):
        root = Path(__file__).resolve().parents[1]
        docs = root / "docs"
        counts = {}

        def table(page):
            builds = {}
            for name, flags, number in re.findall(
                    r"^\| ([^|]+?) \| ([^|]+?) \| (?:[^|\n]+ \| )?(\d+) \|$", page, re.M):
                selection = flags.split("`")[1] if "`" in flags else ""
                if selection not in counts:
                    tree = subprocess.check_output(
                        ["cargo", "tree", "--offline", "--locked", "-e", "normal", "-p", "regen-cli",
                         "--prefix", "none", "--no-dedupe", *selection.split()], cwd=root)
                    counts[selection] = len(set(tree.splitlines()))
                self.assertEqual(int(number), counts[selection], name)
                builds[name] = counts[selection]
            return builds

        guide = (docs / "features.md").read_text()
        reference = (docs / "agents/features.md").read_text()
        builds = table(guide)
        self.assertEqual(table(reference), builds)

        def views(page):
            diagram = json.loads(page.split("```regen-diagram\n", 1)[1].split("\n```", 1)[0])
            return {v["id"]: v for v in diagram["views"]}

        guide_views = views(guide)
        for node in guide_views["builds"]["nodes"]:
            if node["label"] in builds:
                n = builds[node["label"]]
                for description in (node["description"], guide_views[node["child"]]["description"]):
                    self.assertRegex(description, rf"\b{n} packages\b")
        decisions = (docs / "decisions.md").read_text()
        self.assertIn(f"minimal build includes {builds['Minimal']} packages and "
                      f"the default build includes {builds['Default']}", decisions)
        agent_views = views(reference)
        default = next(n for n in agent_views["default"]["nodes"] if n["id"] == "default")
        self.assertIn(f"default build includes {builds['Default']} packages", default["description"])
        self.assertIn(f"minimal build includes {builds['Minimal']}.", default["description"])
        self.assertIn(f"{builds['Documentation tools']} packages", agent_views["documentation"]["description"])
