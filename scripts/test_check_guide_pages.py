#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""The guide page check over synthetic built trees, and the agent index against this checkout."""
import json
from pathlib import Path
import tempfile
import unittest

import agent_index
import check_guide_pages as pages


BOOK = '<figure class="rgd-book"><svg><a class="rgd-node" data-node="lock"><title>Lock</title><rect data-role="bounds"/></a></svg></figure>'
STAGES = ''.join(f'<div class="rgs-level" id="doc-showcase-1~level-{stage}">{stage}</div>'
                 for stage in ('format', 'convert', 'reconstruct', 'render', 'compare', 'refuse-null'))
ARTIFACT_CHIP = '<a data-rgs-select="artifact:abcd">Input</a>'
SHOW = (f'<section class="regen-showcase">{STAGES}{ARTIFACT_CHIP}'
        '<a class="rgs-edge" aria-label="Convert: 12 of 12 values">Convert</a></section>')


def table(*rows):
    return '<table><tbody>' + ''.join('<tr>' + ''.join(f'<td>{cell}</td>' for cell in row) + '</tr>' for row in rows) + '</tbody></table>'


SPECIFICATION = table(('REQ-LOCK-1', 'Engage the lock', 'Lock engaged', 'V2'))


class GuidePageCheck(unittest.TestCase):
    guide_place = '<a class="badge group-place" href="../map/index.html#map-read">Read</a>'

    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        routes = [route for _, route, _ in pages.HUMAN_PAGES]
        nav = "".join(f'<a href="{Path(route).parent.name}/index.html">p</a>' for route in routes)
        self.put("guide/index.html", f'<nav aria-label="Documentation"><ul>{nav}</ul></nav><p>ReGen guide</p>')
        examples = {
            **dict.fromkeys(("start", "convert", "verify", "trace", "report"), SHOW),
            **{page: SHOW.replace('12 of 12 values', '447 of 1,285 typed values') + '<script data-rgx-scene></script>' +
               ''.join(f'<div id="doc-showcase-1~level-step-{i}"></div>' for i in steps)
               for page, steps in (("model", (1, 2)), ("requirements", (1, 2, 3)))},
            "site": table(('de', 'home', '<code>de/home.json</code>', 'page.html')),
            "report-mapping": SHOW + '<h4>clippy::needless_return</h4><dt>Reported source range</dt><dd>src/lib.rs [24, 36)</dd>',
            "requirement-set": SHOW + '<h4>REQ-SET-3</h4><dt>Undeclared</dt><dd>domain, targets</dd>',
            "documentation": '<article data-rge-moment id="observe"><h4 data-rge-heading>Observe</h4><p>Read the record.</p></article>',
            "glossary": '<div data-regen-term-entry="coverage"><dt><dfn>Coverage</dfn></dt><dd><p class="regen-glossary-definition">Values carried.</p></dd></div>',
        }
        for page_id, route, _ in pages.HUMAN_PAGES:
            self.put(route, self.guide_place + examples.get(page_id, BOOK))
        self.put("guide/agent-mcp/index.html", "<h1>MCP</h1>")
        skills = "".join(f'<a href="../assets/source/skills/{name}/SKILL.md.txt">{name}</a>' for name in pages.SKILLS)
        self.put("guide/agent/index.html", f'{pages.AGENT_BADGE}<a href="..&#x2F;agent-mcp&#x2F;index.html">mcp</a>{skills}'
                 '<a href="../assets/source/docs/agents/index/agent-index.json">json</a>'
                 '<a href="../assets/source/docs/agents/index/agent-index.jsonl.txt">text</a>')
        for name in pages.SKILLS:
            self.put(f"guide/assets/source/skills/{name}/SKILL.md.txt", "---\nname: x\n---\n")
        index = {"format": "regen.agent-index/1", "pages": [{"route": "guide/index.html"}, {"route": routes[0]}],
                 "operations": [{"id": "regen.convert"}], "skills": [{"name": "regen-convert"}], "schemas": [{"path": "a"}],
                 "mcp": {"tools": [{"name": "regen_convert"}]}}
        self.put("guide/assets/source/docs/agents/index/agent-index.json", json.dumps(index))
        self.put("guide/assets/source/docs/agents/index/agent-index.jsonl.txt",
                 "".join(json.dumps({"kind": "page", **page}) + "\n" for page in index["pages"]))
        self.put("index.html", "ReGen")
        image = self.root / "guide/assets/newbrand/social-preview.png"
        image.parent.mkdir(parents=True, exist_ok=True)
        image.write_bytes((agent_index.ROOT / "examples/documentation/newbrand/social-preview.png").read_bytes())

    def put(self, name, text):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        if name.endswith("index.html"):
            meta = {"description": f"About {name}.", "og:site_name": "ReGen", "og:type": "website",
                    "og:title": "Example", "og:description": f"About {name}.", "twitter:description": f"About {name}.", "twitter:title": "Example", "twitter:card": "summary_large_image",
                    "og:url": "https://example.org/" + name.removesuffix("index.html"),
                    "og:image": "https://example.org/guide/assets/newbrand/social-preview.png",
                    "og:image:height": "630", "og:image:width": "1200", "og:image:alt": "Wordmark"}
            text = "".join(f'<meta property="{key}" content="{value}">' for key, value in meta.items()) + text
        path.write_text(text, encoding="utf-8")

    def missing(self):
        return {item["requirement"] for item in pages.check(self.root)["findings"] if item["outcome"] != "found"}

    def test_complete_tree_passes(self):
        result = pages.check(self.root)
        self.assertEqual(result["outcome"], "passed", result)
        self.assertEqual(result["missing"], 0)

    def test_each_human_page_needs_file_badge_diagram_and_navigation(self):
        (self.root / "guide/metrics/index.html").unlink()
        self.put("guide/crates/index.html", f"{self.guide_place}<p>no figure</p>")
        self.put("guide/release/index.html", f'{pages.AGENT_BADGE}<figure class="rgd-book"></figure>')
        self.put("guide/index.html", '<nav aria-label="Documentation"><a href="architecture/index.html">a</a></nav>')
        missing = self.missing()
        self.assertIn("human page metrics", missing)
        self.assertIn("human page crates", missing)
        self.assertIn("human page release", missing)
        self.assertIn("human page features", missing)

    def test_empty_examples_do_not_count(self):
        empty = ('<section class="regen-showcase"></section><figure class="rgd-book"></figure>'
                 '<table><thead><tr><th>Shall</th><th>Content</th><th>Diagnostic</th></tr></thead><tbody></tbody></table>'
                 '<article data-rge-moment></article><div data-regen-term-entry="coverage"></div>')
        for _, route, _ in pages.HUMAN_PAGES:
            self.put(route, self.guide_place + empty)
        self.assertEqual(self.missing(), {f"human page {page_id}" for page_id, _, _ in pages.HUMAN_PAGES})

    def test_stages_need_a_count_and_the_satellite_needs_its_showcase(self):
        self.put("guide/verify/index.html", self.guide_place + SHOW.replace('12 of 12 values', 'converted'))
        self.put("guide/requirements/index.html", self.guide_place + BOOK)
        self.assertEqual(self.missing(), {"human page verify", "human page requirements"})

    def test_showcase_needs_the_reconstruct_fragment(self):
        self.put("guide/trace/index.html",
                 self.guide_place + SHOW.replace(' id="doc-showcase-1~level-reconstruct"', ''))
        self.assertEqual(self.missing(), {"human page trace"})

    def test_showcase_needs_the_artifact_chip(self):
        self.put("guide/start/index.html", self.guide_place + SHOW.replace(ARTIFACT_CHIP, ''))
        self.assertEqual(self.missing(), {"human page start"})

    def test_specification_import_needs_the_missing_fields(self):
        self.put("guide/requirement-set/index.html", self.guide_place + SPECIFICATION)
        self.assertEqual(self.missing(), {"human page requirement-set"})

    def test_navigation_counts_only_links_inside_the_guide_navigation(self):
        routes = [route for _, route, _ in pages.HUMAN_PAGES]
        body = "".join(f'<a href="{Path(route).parent.name}/index.html">p</a>' for route in routes)
        # Every page linked from the body (as README.md's table does) and from another nav, none from the guide nav.
        self.put("guide/index.html", '<nav aria-label="Documentation"><a href="license/index.html">license</a></nav>'
                 f'<nav class="page-tools">{body}</nav><table><tr><td>{body}</td></tr></table>')
        result = pages.check(self.root)
        self.assertEqual(result["outcome"], "failed")
        for page_id, _, _ in pages.HUMAN_PAGES:
            self.assertIn(f"human page {page_id}", self.missing())
        # The same links moved into the guide navigation, nested in its lists, pass.
        self.put("guide/index.html", f'<nav aria-label="Documentation"><ul aria-labelledby="nav-inside"><li><nav>{body}</nav></li></ul></nav>')
        self.assertEqual(pages.check(self.root)["outcome"], "passed")

    def test_directory_links_resolve_to_their_index_page(self):
        self.assertEqual(pages.resolve("guide/index.html", "architecture/"), "guide/architecture/index.html")
        self.assertEqual(pages.resolve("guide/crates/index.html", "../"), "guide/index.html")
        self.assertEqual(pages.resolve("index.html", "./"), "index.html")
        self.assertEqual(pages.resolve("guide/index.html", "metrics/index.html#top"), "guide/metrics/index.html")
        nav = "".join(f'<a href="{Path(route).parent.name}/">p</a>' for _, route, _ in pages.HUMAN_PAGES)
        self.put("guide/index.html", f'<nav aria-label="Documentation">{nav}</nav>')
        self.assertEqual(pages.check(self.root)["outcome"], "passed")

    def test_agent_entry_needs_mcp_skills_and_both_index_files(self):
        self.put("guide/agent/index.html", f'{pages.AGENT_BADGE}<a href="../assets/source/skills/regen-convert/SKILL.md.txt">c</a>')
        missing = self.missing()
        self.assertIn("agent entry links MCP", missing)
        self.assertIn("agent entry links skill regen-documentation", missing)
        self.assertIn("agent entry links agent-index.json", missing)
        self.assertIn("agent entry links agent-index.jsonl", missing)
        self.assertNotIn("agent entry links skill regen-convert", missing)

    def test_agent_index_must_name_existing_pages_and_agree_with_its_text_form(self):
        self.put("guide/assets/source/docs/agents/index/agent-index.json",
                 json.dumps({"format": "regen.agent-index/1", "pages": [{"route": "guide/absent/index.html"}]}))
        missing = self.missing()
        self.assertIn("agent index pages exist", missing)
        self.assertIn("plain-text index matches", missing)
        self.assertIn("agent index lists operations, tools, skills, schemas", missing)

    def test_retired_licence_and_earlier_major_line_are_refused_in_text_only(self):
        self.put("guide/convert/index.html", "<p>Plain text</p><script>var a = 'WTFPL';</script>")
        self.assertNotIn("no retired licence or earlier major line", self.missing())
        self.put("guide/convert/index.html", "<p>Migrating from ReGen 1.x</p>")
        self.assertIn("no retired licence or earlier major line", self.missing())


class AgentIndex(unittest.TestCase):
    def test_committed_index_matches_this_checkout(self):
        self.assertEqual(agent_index.check(agent_index.ROOT), [])

    def test_plain_text_form_lists_every_entry_once(self):
        index = json.loads((agent_index.ROOT / agent_index.INDEX / agent_index.JSON_NAME).read_text(encoding="utf-8"))
        entries = agent_index.lines(index)
        kinds = [entry["kind"] for entry in entries]
        self.assertEqual(kinds[0], "index")
        self.assertEqual(kinds.count("page"), len(index["pages"]))
        self.assertEqual(kinds.count("operation"), len(index["operations"]))
        self.assertEqual(kinds.count("tool"), len(index["mcp"]["tools"]))
        self.assertEqual(kinds.count("skill"), 5)
        self.assertEqual(kinds.count("schema"), len(index["schemas"]))
        self.assertTrue(all(page["route"].startswith("guide/") for page in index["pages"]))
        self.assertIn("docs/agents/README.md", {page["source"] for page in index["pages"]})


if __name__ == "__main__":
    unittest.main()
