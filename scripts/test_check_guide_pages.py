#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""The guide page check over synthetic built trees, and the agent index against this checkout."""
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import agent_index
import check_guide_pages as pages


BOOK = '<figure class="rgd-book"><svg><a class="rgd-node" data-node="lock"><title>Lock</title><rect data-role="bounds"/></a></svg></figure>'
STAGES = ''.join(f'<div class="rgs-level" id="doc-showcase-1~level-{stage}">{stage}</div>'
                 for stage in ('format', 'convert', 'reconstruct', 'render', 'compare', 'refuse-null',
                               'prepare-pod', 'nixos-options', 'podman-quadlet'))
ARTIFACT_CHIP = '<a data-rgs-select="artifact:abcd">Input</a>'
SHOW = (f'<section class="regen-showcase">{STAGES}{ARTIFACT_CHIP}'
        '<a class="rgs-edge" aria-label="Convert: 12 of 12 values">Convert</a></section>')
CATALOG = (f'<section class="regen-showcase">{ARTIFACT_CHIP}<script data-rgx-scene></script>'
           '<a href="../assets/showcase/value-trace/table.txt">Table</a>'
           + ''.join(f'<div id="doc-showcase-1~level-{stage}"></div>' for stage in ('step-1', 'step-2', 'render'))
           + '</section>')
REVIEW = ('<section class="regen-showcase">' + ARTIFACT_CHIP +
          ''.join(f'<div id="doc-showcase-1~level-{stage}"></div>'
                  for stage in ("migrate", "configure", "kubernetes", "quadlet", "publish", "prepare",
                 "enrich", "export", "derive", "render", "html-diff")) +
          '<a class="rgs-edge" aria-label="Compare HTML: 6 of 6 blocks">Kubernetes</a>'
          '<a href="../assets/showcase/deployment-review/regulated-guide.html">Report</a></section>')


def table(*rows):
    return '<table><tbody>' + ''.join('<tr>' + ''.join(f'<td>{cell}</td>' for cell in row) + '</tr>' for row in rows) + '</tbody></table>'


SPECIFICATION = table(('REQ-LOCK-1', 'Engage the lock', 'Lock engaged', 'V2'))


class GuidePageCheck(unittest.TestCase):
    page_tools = ('<nav class="page-tools">'
                  '<details class="doc-assurance-menu"><summary><span>Assurance</span></summary>'
                  '<ul class="doc-assurance-menu__list"><li>'
                  '<a class="doc-assurance-chip" data-assurance-claim="regen:G1" href="https://critx.ai/assurance/#argument-map-node-regen:G1">G1</a></li></ul>'
                  '</details></nav>')
    tuning_link = '<a href="workload-size/index.html">Tuning size limits</a>'
    agents = f'<details class="guide-agents"><summary>For coding agents and integrators</summary>{tuning_link}</details>'

    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        names = ("json yaml toml jsonl csv tsv commonmark asciidoc rst yaml-frontmatter toml-frontmatter html xhtml xml "
                 "sql-pg sql-sqlite reqif rst-needs needs-json sysml sysml-json compose k8s pod nixos quadlet "
                 "ansible terraform puppet chef salt inventory packet binder plan "
                 "add-bundle record policy test-discovery assurance-case examination").split()
        self.capabilities = {"formats": [{"name": name} for name in names],
                             "operations": [{"id": "regen.convert", "class": "transform", "cli": "regen convert",
                                             "mcp": "regen_convert"}]}
        self.put("guide/assets/showcase/deployment-review/regulated-guide.html", "<p>Report</p>")
        self.put("guide/assets/showcase/value-trace/table.txt", "Summary table")
        routes = [route for _, route, _ in pages.HUMAN_PAGES]
        nav = "".join(f'<a href="{Path(route).parent.name}/index.html">p</a>' for route in routes)
        self.put("guide/index.html", f'<nav aria-label="Documentation"><ul>{nav}</ul>{self.agents}</nav><p>ReGen guide</p>')
        self.put(pages.TUNING, pages.AGENT_BADGE + '<h1>Tuning size limits</h1>'
                 '<h2 id="choose-what-to-retain-during-conversion"><span id="size-a-conversion">Conversion</span></h2>'
                 '<h2 id="size-a-site-build">Site</h2>')
        examples = {
            **dict.fromkeys(("start", "convert", "verify"), SHOW),
            "trace": CATALOG,
            **{page: SHOW.replace('12 of 12 values', '447 of 1,285 typed values') + '<script data-rgx-scene></script>' +
               ''.join(f'<div id="doc-showcase-1~level-step-{i}"></div>' for i in steps)
               for page, steps in (("model", (1, 2)), ("requirements", (1, 2, 3)))},
            "reference": ('<article id="run-regen-commands-mcp-tools-and-skills"><h2 id="commands">Commands</h2>'
                          '<h2 id="exit-codes">Exit codes</h2><h2 id="ask-the-build-what-it-offers">Capabilities</h2>'
                          + BOOK + '<section id="doc-diagram-1-view-operations-node-convert">Convert</section>'
                          '<section id="doc-diagram-1-view-skills-node-conv">regen-convert</section>'
                          '<section id="doc-diagram-1-view-skills-node-diagrams">regen-diagrams</section>'
                          '<h2 id="give-an-agent-the-tools">Tools</h2><h2 id="work-with-local-files">Files</h2>'
                          '<h2 id="hand-evidence-to-a-reviewer">Review</h2></article>'),
            "site": '<article id="build-a-site-from-json-and-a-template">' +
                    table(('de', 'home', '<code>de/home.json</code>', 'page.html')) + '</article>',
            "report": '<article id="build-a-one-file-report">' + REVIEW + '</article>',
            "assumptions": "".join(f'<a id="ID-RG-AoU-{i}" href="#ID-RG-AoU-{i}">RG-AoU-{i}</a>' for i in range(1, 7)),
            "edit-from-browser": '<h2 id="prepare-a-static-site">Site</h2><h2 id="prepare-a-live-guide">Guide</h2>'
                                 '<h2 id="attach-and-pair">Pair</h2><h2 id="disconnect">Disconnect</h2>',
            "report-mapping": SHOW + '<h4>clippy::needless_return</h4><dt>Reported source range</dt><dd>src/lib.rs [24, 36)</dd>',
            "deployment": REVIEW + '<h2 id="from-local-storage-to-postgresql">Multi-target</h2>',
            "deployment-audit": BOOK + '<h2 id="derive-deterministic-critx-cert-policies">Policies</h2>'
                                '<h2 id="compare-a-launch">Launch</h2><h2 id="review-a-stack">Stack</h2>',
            "orchestration": BOOK + '<h2 id="read-the-dependencies">Plan</h2><h2 id="check-the-observations">Evidence</h2>',
            "requirement-set": SHOW + '<h4>REQ-SET-3</h4><dt>Undeclared</dt><dd>domain, targets</dd>',
            "documentation": '<article data-rge-moment id="observe"><h4 data-rge-heading>Observe</h4><p>Read the record.</p></article>',
            "integration": BOOK + '<h2 id="choose-an-integration-seam">Seams</h2>'
                           '<h2 id="build-an-import-and-export-pipeline">Pipeline</h2>'
                           '<h2 id="relieve-proprietary-format-lock-in">Proprietary</h2>'
                           '<h2 id="adopt-regen-step-by-step">Stepwise</h2>',
            "decisions": ('<pre><code>regen: conversion: json_toml_null: JSON null has no native TOML value</code></pre>'
                          '<table><tr><th>Decision</th><th>Gives you</th><th>Costs you</th></tr></table>'
                          '<h3 id="bound-the-work-per-view">Bound the work per view</h3>'
                          '<h2 id="intermediate-representations">IR</h2>'
                          '<h3 id="compare-two-conversions-of-the-same-table">Conversions</h3>'
                          '<code>/links/parent/TEMP.1/TEMP.2</code><code>records_identifier</code>'
                          '<h3 id="build-time-and-executable-size">Build time and executable size</h3>'),
            "qualification": '<h2 id="read-the-assurance-case">Read the assurance case</h2>' + BOOK +
                             '<section id="doc-diagram-1-view-regen-v4-node-Sn3">Evidence</section>',
            "assurance-cases": '<h2 id="argue-a-case">Argue a case</h2>' + BOOK +
                               '<h2 id="follow-a-claim-into-another-case">Follow a claim into another case</h2>',
            "diagrams": '<h2 id="write-a-diagram"><span id="write-a-book">Write a diagram</span></h2>' + BOOK +
                        '<a id="choose-a-layout" href="../diagram-layouts/index.html#choose-a-layout">Layouts</a>'
                        '<a id="set-the-appearance-and-colors" href="../diagram-styling/index.html#set-the-appearance-and-colors">Appearance</a>'
                        '<a id="read-the-colors" href="../diagram-styling/index.html#read-the-colors">Colors</a>'
                        '<a id="argue-a-case" href="../assurance-cases/index.html#argue-a-case">Argue</a>'
                        '<a id="follow-a-claim-into-another-case" href="../assurance-cases/index.html#follow-a-claim-into-another-case">Follow</a>',
            "diagram-layouts": '<h2 id="choose-a-layout">Choose a layout</h2>' + BOOK * 24,
            "diagram-styling": '<article id="diagram-styling"><h2 id="set-the-appearance-and-colors">Appearance</h2>'
                               '<h2 id="read-the-colors">Read the colors</h2>' + BOOK +
                               '<details class="rgd-color-key"><summary>Color key: type</summary>Input</details></article>',
            "glossary": '<div data-regen-term-entry="coverage"><dt><dfn>Coverage</dfn></dt><dd><p class="regen-glossary-definition">Values carried.</p></dd></div>',
        }
        for page_id, route, _ in pages.HUMAN_PAGES:
            self.put(route, self.page_tools + examples.get(page_id, BOOK))
        self.put("guide/agent-mcp/index.html", "<h1>MCP</h1>")
        skills = "".join(f'<a href="../assets/source/skills/{name}/SKILL.md.txt">{name}</a>' for name in pages.SKILLS)
        self.put("guide/agent/index.html", f'{pages.AGENT_BADGE}<a href="..&#x2F;agent-mcp&#x2F;index.html">mcp</a>{skills}'
                 '<a href="../assets/source/docs/agents/index/agent-index.json">json</a>'
                 '<a href="../assets/source/docs/agents/index/agent-index.jsonl.txt">text</a>')
        for name in pages.SKILLS:
            self.put(f"guide/assets/source/skills/{name}/SKILL.md.txt", "---\nname: x\n---\n")
        index = {"format": "regen.agent-index/1", "pages": [{"route": "guide/index.html"}, {"route": routes[0]},
                                                          {"route": pages.TUNING, "track": "agent"}],
                 "operations": agent_index.operations(self.capabilities), "schemas": [{"path": "a"}],
                 "skills": [{"name": name, "path": f"skills/{name}/SKILL.md"} for name in pages.SKILLS],
                 "mcp": {"tools": [{"name": "regen_convert"}]}}
        self.put("guide/assets/source/docs/agents/index/agent-index.json", json.dumps(index))
        self.put("guide/assets/source/docs/agents/index/agent-index.jsonl.txt",
                 "".join(json.dumps({"kind": kind, **row}) + "\n"
                         for kind in ("page", "skill") for row in index[kind + "s"]))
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
        return {item["requirement"] for item in pages.check(self.root, self.capabilities)["findings"] if item["outcome"] != "found"}

    def test_complete_tree_passes(self):
        result = pages.check(self.root, self.capabilities)
        self.assertEqual(result["outcome"], "passed", result)
        self.assertEqual(result["missing"], 0)

    def test_reader_toolbar_is_optional_but_must_contain_assurance_chips(self):
        page_id, route, _ = pages.HUMAN_PAGES[0]
        page = (self.root / route).read_text(encoding="utf-8")
        self.put(route, page.replace(self.page_tools, ""))
        self.assertEqual(self.missing(), set())
        self.put(route, page.replace('class="doc-assurance-chip"', 'class="badge"'))
        self.assertEqual(self.missing(), {f"human page {page_id}"})

    def test_local_links_resolve_in_the_destination_document(self):
        self.put("guide/extra/index.html", '<a id="local" href="#local">Here</a>'
                 '<a href="/guide/reference/?view=1#exit%2Dcodes">There</a><a href="https://example.org/#remote">Remote</a>')
        self.assertEqual(self.missing(), set())
        for href in ("#absent", "../reference/#local", "file.txt", "../../../outside", "/guide/absent/"):
            with self.subTest(href=href):
                self.put("guide/extra/index.html", f'<a id="local" href="{href}">Broken</a>')
                self.assertEqual(self.missing(), {"internal links and fragments"})

    def test_vector_figure_preferred_over_bitmap_without_banning_screen_captures(self):
        base = 'guide/assets/source/assets/readme'
        self.put(f'{base}/chain.svg', '<svg xmlns="http://www.w3.org/2000/svg"><path d="M0 0H2"/></svg>')
        self.put(f'{base}/chain.png', 'raster alternative')
        self.put('guide/assets/screenshot.png', 'screen capture')
        self.put('guide/extra/index.html', '<img src="../assets/screenshot.png">'
                 '<img src="../assets/source/assets/readme/chain.svg">'
                 '<a href="../assets/source/assets/readme/chain.png">PNG</a>')
        self.assertEqual(self.missing(), set())
        self.put('guide/extra/index.html', '<a href="../assets/source/assets/readme/chain.svg">'
                 '<img src="../assets/source/assets/readme/chain.svg"></a>')
        self.assertEqual(self.missing(), {'vector illustrations'})
        self.put('guide/extra/index.html', '<figure class="guide-svg-embed"><svg><text>Value</text></svg></figure>')
        self.assertEqual(self.missing(), set())
        self.put('guide/extra/index.html', '<img src="../assets/source/assets/readme/chain.svg">')
        self.put(f'{base}/chain.svg', '<svg xmlns="http://www.w3.org/2000/svg"><image href="chain.png"/></svg>')
        self.assertEqual(self.missing(), {'vector illustrations'})
        self.put('guide/extra/index.html', '<img src="../assets/source/assets/readme/chain.png">')
        self.assertEqual(self.missing(), {'vector illustrations'})

    def test_matrix_requires_all_listed_formats_on_both_axes_and_in_every_row(self):
        matrix = json.loads((agent_index.ROOT / pages.MATRIX).read_bytes())
        for key in ("columns", "rows", "cells"):
            changed = json.loads(json.dumps(matrix))
            if key == "cells":
                changed[key]["json"] = changed[key]["json"][:-1]
            else:
                changed[key]["items"][0] = changed[key]["items"][1]
            with self.subTest(key=key):
                issues = []
                pages.check_matrix(changed, self.capabilities, lambda _, ok, detail: issues.append(ok))
                self.assertEqual(issues, [False])
        self.capabilities["formats"].pop()
        self.assertEqual(self.missing(), {"format matrix matches capabilities"})

    def test_matrix_requires_plain_rst_in_markup_and_all_requirements_routes(self):
        for fault in ("groups", "reverse"):
            matrix = json.loads((agent_index.ROOT / pages.MATRIX).read_bytes())
            if fault == "groups":
                matrix["columns"]["groups"][2][1] = 5
                matrix["columns"]["groups"][4][1] = 6
            else:
                row = matrix["cells"]["needs-json"]
                column = matrix["columns"]["items"].index("reqif")
                matrix["cells"]["needs-json"] = row[:column] + "-" + row[column+1:]
            results = []
            pages.check_matrix(matrix, self.capabilities, lambda _, ok, detail: results.append(ok))
            self.assertEqual(results, [False])

    def test_index_rejects_an_incorrect_command_or_a_different_tool(self):
        name = "guide/assets/source/docs/agents/index/agent-index.json"
        original = (self.root / name).read_bytes()
        index = json.loads(original)
        index["operations"][0]["command"] = "regen normalize"
        self.put(name, json.dumps(index))
        self.assertEqual(self.missing(), {"agent operations match capabilities"})
        index = json.loads(original)
        index["mcp"]["tools"][0]["name"] = "regen_missing"
        self.put(name, json.dumps(index))
        self.assertEqual(self.missing(), {"agent MCP tools match capabilities"})

    def test_correct_markup_with_the_wrong_measured_quantity_fails(self):
        relation = {"label": "Convert", "check": {"measure": {"covered": 12, "total": 14, "unit": "values"}}}
        page = ('<section class="rgs-record" id="a~relation-0"></section>'
                '<a class="rgs-edge" href="#a~relation-0" aria-label="12 of 14 values">')
        self.assertEqual(list(pages.figure_mismatches(page, {"relations": [relation]}, "a")), [])
        self.assertEqual(list(pages.figure_mismatches(page.replace("12 of", "11 of"), {"relations": [relation]}, "a")),
                         ["Convert: expected 12 of 14 values"])

    def test_incomplete_page_names_each_absent_target(self):
        self.put("guide/extra/index.html",
                 '<span data-regen-missing="img/part.jpg">[Missing image: img/part.jpg]</span>'
                 '<span data-regen-missing="part.pdf">[Missing attachment: part.pdf]</span>')
        result = pages.check(self.root, self.capabilities)
        self.assertEqual(result["missing"], 2)
        self.assertEqual([f["detail"] for f in result["findings"] if f["outcome"] == "missing"],
                         ["guide/extra/index.html: supply img/part.jpg", "guide/extra/index.html: supply part.pdf"])

    def test_each_human_page_needs_file_tools_diagram_and_navigation(self):
        (self.root / "guide/metrics/index.html").unlink()
        self.put("guide/crates/index.html", f"{self.page_tools}<p>no figure</p>")
        self.put("guide/edit-from-browser/index.html", f'{pages.AGENT_BADGE}<figure class="rgd-book"></figure>')
        self.put("guide/index.html", '<nav aria-label="Documentation"><a href="architecture/index.html">a</a></nav>')
        missing = self.missing()
        self.assertIn("human page metrics", missing)
        self.assertIn("human page crates", missing)
        self.assertIn("human page edit-from-browser", missing)
        self.assertIn("human page features", missing)

    def test_tuning_is_not_a_human_or_fallback_entry(self):
        for nav in (self.tuning_link, self.agents + self.tuning_link):
            with self.subTest(nav=nav):
                self.put("guide/index.html", f'<nav aria-label="Documentation">{nav}</nav>')
                self.assertIn("size limits in agent navigation", self.missing())

    def test_conversion_bookmarks_survive_the_heading_change(self):
        article = (self.root / pages.TUNING).read_text(encoding="utf-8")
        for target in ("size-a-conversion", "choose-what-to-retain-during-conversion"):
            with self.subTest(target=target):
                self.put(pages.TUNING, article.replace(f'id="{target}"', f'data-former="{target}"'))
                self.assertEqual(self.missing(), {"size limits in agent navigation"})

    def test_moved_sections_need_the_old_bookmark_and_the_new_target(self):
        for destination, section in (("diagram-layouts", "choose-a-layout"), ("diagram-styling", "read-the-colors"),
                                     ("diagram-styling", "set-the-appearance-and-colors"), ("assurance-cases", "argue-a-case"),
                                     ("assurance-cases", "follow-a-claim-into-another-case")):
            for page in ("diagrams", destination):
                path = self.root / f"guide/{page}/index.html"
                article = path.read_text(encoding="utf-8")
                with self.subTest(page=page, section=section):
                    path.write_text(article.replace(f'id="{section}"', f'data-former="{section}"'), encoding="utf-8")
                    expected = {f"human page {page}"}
                    if page == destination:
                        expected.add("internal links and fragments")
                    self.assertEqual(self.missing(), expected)
                    path.write_text(article, encoding="utf-8")

    def test_qualification_requires_the_original_case_deep_links_without_a_separate_route(self):
        route = "guide/qualification/index.html"
        article = (self.root / route).read_text(encoding="utf-8")
        for target in ("read-the-assurance-case", "doc-diagram-1-view-regen-v4-node-Sn3"):
            with self.subTest(target=target):
                self.put(route, article.replace(f'id="{target}"', f'data-former="{target}"'))
                self.assertEqual(self.missing(), {"human page qualification"})
        self.put(route, article)
        self.put("guide/assurance-case/index.html", article)
        self.assertEqual(self.missing(), {"merged assurance case"})

    def test_merged_reference_requires_command_tables_and_agent_examples_on_one_page(self):
        route = "guide/reference/index.html"
        article = (self.root / route).read_text(encoding="utf-8")
        for target in ("exit-codes", "give-an-agent-the-tools", "doc-diagram-1-view-operations-node-convert",
                       "doc-diagram-1-view-skills-node-conv", "doc-diagram-1-view-skills-node-diagrams"):
            with self.subTest(target=target):
                self.put(route, article.replace(f'id="{target}"', f'data-former="{target}"'))
                self.assertEqual(self.missing(), {"human page reference"})
        self.put(route, article)
        self.put("guide/commands/index.html", article)
        self.assertEqual(self.missing(), {"one command reference"})
        (self.root / "guide/commands/index.html").unlink()
        self.put("guide/intermediate-representations/index.html", "<p>Old route</p>")
        self.assertEqual(self.missing(), {"merged intermediate representations"})

    def test_retired_route_cannot_reappear_as_an_extra_guide(self):
        self.put("guide/index.html", '<nav aria-label="Documentation"><a href="release/">Old notes</a></nav>')
        self.assertIn("retired release route", self.missing())

    def test_visible_assumption_numbers_need_real_targets(self):
        self.put("guide/assumptions/index.html", self.page_tools +
                 "".join(f'<a href="#ID-RG-AoU-{i}">RG-AoU-{i}</a>' for i in range(1, 7)))
        self.assertEqual(self.missing(), {"human page assumptions", "internal links and fragments"})

    def test_empty_examples_do_not_count(self):
        empty = ('<section class="regen-showcase"></section><figure class="rgd-book"></figure>'
                 '<table><thead><tr><th>Shall</th><th>Content</th><th>Diagnostic</th></tr></thead><tbody></tbody></table>'
                 '<article data-rge-moment></article><div data-regen-term-entry="coverage"></div>')
        for _, route, _ in pages.HUMAN_PAGES:
            self.put(route, self.page_tools + empty)
        self.assertEqual(self.missing(), {f"human page {page_id}" for page_id, _, _ in pages.HUMAN_PAGES})

    def test_stages_need_a_count_and_set_d_needs_its_showcase(self):
        self.put("guide/verify/index.html", self.page_tools + SHOW.replace('12 of 12 values', 'converted'))
        self.put("guide/requirements/index.html", self.page_tools + BOOK)
        self.assertEqual(self.missing(), {"human page verify", "human page requirements"})

    def test_catalog_needs_the_render_fragment(self):
        self.put("guide/trace/index.html",
                 self.page_tools + CATALOG.replace(' id="doc-showcase-1~level-render"', ''))
        self.assertEqual(self.missing(), {"human page trace"})

    def test_showcase_needs_the_artifact_chip(self):
        self.put("guide/start/index.html", self.page_tools + SHOW.replace(ARTIFACT_CHIP, ''))
        self.assertEqual(self.missing(), {"human page start"})

    def test_specification_import_needs_the_missing_fields(self):
        self.put("guide/requirement-set/index.html", self.page_tools + SPECIFICATION)
        self.assertEqual(self.missing(), {"human page requirement-set"})

    def test_navigation_counts_only_links_inside_the_guide_navigation(self):
        routes = [route for _, route, _ in pages.HUMAN_PAGES]
        body = "".join(f'<a href="{Path(route).parent.name}/index.html">p</a>' for route in routes)
        # Every page linked from the body (as README.md's table does) and from another nav, none from the guide nav.
        self.put("guide/index.html", '<nav aria-label="Documentation"><a href="license/index.html">license</a></nav>'
                 f'<nav class="page-tools">{body}</nav><table><tr><td>{body}</td></tr></table>')
        result = pages.check(self.root, self.capabilities)
        self.assertEqual(result["outcome"], "failed")
        for page_id, _, _ in pages.HUMAN_PAGES:
            self.assertIn(f"human page {page_id}", self.missing())
        # The same links moved into the guide navigation, nested in its lists, pass.
        self.put("guide/index.html", f'<nav aria-label="Documentation"><ul aria-labelledby="nav-inside"><li><nav>{body}</nav></li></ul>{self.agents}</nav>')
        self.assertEqual(pages.check(self.root, self.capabilities)["outcome"], "passed")

    def test_directory_links_resolve_to_their_index_page(self):
        self.assertEqual(pages.resolve("guide/index.html", "architecture/"), "guide/architecture/index.html")
        self.assertEqual(pages.resolve("guide/crates/index.html", "../"), "guide/index.html")
        self.assertEqual(pages.resolve("index.html", "./"), "index.html")
        self.assertEqual(pages.resolve("guide/index.html", "metrics/index.html#top"), "guide/metrics/index.html")
        nav = "".join(f'<a href="{Path(route).parent.name}/">p</a>' for _, route, _ in pages.HUMAN_PAGES)
        self.put("guide/index.html", f'<nav aria-label="Documentation">{nav}{self.agents}</nav>')
        self.assertEqual(pages.check(self.root, self.capabilities)["outcome"], "passed")

    def test_agent_entry_needs_mcp_skills_and_both_index_files(self):
        self.put("guide/agent/index.html", f'{pages.AGENT_BADGE}<a href="../assets/source/skills/regen-convert/SKILL.md.txt">c</a>')
        missing = self.missing()
        self.assertIn("agent entry links MCP", missing)
        self.assertIn("agent entry links skill regen-documentation", missing)
        self.assertIn("agent entry links skill regen-diagrams", missing)
        self.assertIn("agent entry links agent-index.json", missing)
        self.assertIn("agent entry links agent-index.jsonl", missing)
        self.assertNotIn("agent entry links skill regen-convert", missing)

    def test_example_local_skill_cannot_replace_a_portable_skill(self):
        path = "guide/assets/source/docs/agents/index/agent-index.json"
        index = json.loads((self.root / path).read_text(encoding="utf-8"))
        skill = next(row for row in index["skills"] if row["name"] == "regen-diagrams")
        skill.update(name="regen-logo-studio", path="examples/logo-studio/skills/regen-logo-studio/SKILL.md")
        self.put(path, json.dumps(index))
        self.assertEqual(self.missing(), {"agent index lists portable skills", "plain-text index matches"})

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

    def test_default_build_requires_opt_in_for_executable_operations(self):
        index = json.loads((agent_index.ROOT / agent_index.INDEX / agent_index.JSON_NAME).read_text(encoding="utf-8"))
        self.assertEqual(index["build"]["feature_profile"], "default")
        self.assertNotIn("executable", index["build"]["features"])
        operation = next(row for row in index["operations"] if row["id"] == "regen.executable")
        self.assertEqual(operation["requires"], "feature executable")

    def test_feature_mismatch_distinguishes_release_and_custom_builds_from_version_drift(self):
        root = agent_index.ROOT
        build = json.loads((root / agent_index.INDEX / agent_index.JSON_NAME).read_bytes())["build"]
        for features, profile in [(build["features"] + ["executable"], "release-executable"),
                                  (["workload", "yaml", "executable"], "custom")]:
            capabilities = {"version": build["version"], "features": features, "operations": []}
            with patch.object(agent_index, "capabilities_of", return_value=capabilities):
                problems, details = agent_index.compare(root, Path("regen"))
                self.assertEqual(len(problems), 1)
                self.assertIn("feature profile mismatch", problems[0])
                self.assertEqual(details, {"outcome": "profile_mismatch",
                                           "committed_profile": "default", "committed_features": build["features"],
                                           "observed_profile": profile, "observed_features": features})
                capabilities["version"] = "0.0.0"
                problems, details = agent_index.compare(root, Path("regen"))
                self.assertIn("version is stale", problems[0])
                self.assertEqual(details, {})

    def test_plain_text_form_lists_every_entry_once(self):
        index = json.loads((agent_index.ROOT / agent_index.INDEX / agent_index.JSON_NAME).read_text(encoding="utf-8"))
        entries = agent_index.lines(index)
        kinds = [entry["kind"] for entry in entries]
        self.assertEqual(kinds[0], "index")
        self.assertEqual(kinds.count("page"), len(index["pages"]))
        self.assertEqual(kinds.count("operation"), len(index["operations"]))
        self.assertEqual(kinds.count("tool"), len(index["mcp"]["tools"]))
        self.assertCountEqual([entry["name"] for entry in entries if entry["kind"] == "skill"], pages.SKILLS)
        self.assertEqual(kinds.count("schema"), len(index["schemas"]))
        self.assertTrue(all(page["route"].startswith("guide/") for page in index["pages"]))
        self.assertIn("docs/agents/README.md", {page["source"] for page in index["pages"]})


if __name__ == "__main__":
    unittest.main()
