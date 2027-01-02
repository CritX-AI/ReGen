#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Source-owned documentation custody, links and native environment admission boundaries."""
import base64
from contextlib import redirect_stderr
import gzip
import hashlib
import io
import json
import os
from pathlib import Path
import re
import runpy
import stat
import tempfile
from types import SimpleNamespace
import tomllib
import unittest
from unittest.mock import patch

import documentation
import documentation_cache
import documentation_notices


# The badges describe optional regen-cli features, not every library's Cargo flags.
# Read literal commands, including inline recipes. A prose-only mention, commands
# assembled by a shell, and Markdown synthesized by a template are not executable evidence.
FORMAT_FEATURE = {"reqif": "reqif", "rst": "rst", "rst-needs": "rst", "needs-json": "rst",
                  "sysml": "sysml", "sysml-json": "sysml-json", "csv": "csv", "tsv": "csv", "html": "html-convert",
                  "xml": "xml", "xhtml": "xhtml", "sql-pg": "sql", "sql-sqlite": "sql",
                  "asciidoc": "markdown", "yaml-frontmatter": "frontmatter", "toml-frontmatter": "frontmatter",
                  "compose": "workload", "quadlet": "workload", "k8s": "workload", "pod": "workload",
                  "nixos": "workload", "ansible": "workload", "terraform": "workload", "puppet": "workload",
                  "chef": "workload", "salt": "workload"}
SHOWCASE = {
    "supplier-export": "inputs/requirements/projects/set-d",
    "specification-to-model": "inputs/requirements/projects/set-c",
    "csv-round-trip": "showcases/csv", "markdown-round-trip": "showcases/html",
    "xml-round-trip": "showcases/xml",
    "value-trace": None, "document-engine": None, "deployment-review": None, "mapped-findings": None, "specification-import": None,
}
FENCES = re.compile(r"^(`{3,})([^`\n]*)\n(.*?)^\1[ \t]*$", re.M | re.S)


def profile_features(profile):
    prefixes = {"reqif12-": "reqif", "rst-": "rst", "needs-json-": "rst", "sysml20-text": "sysml",
                "sysml20-api": "sysml-json", "csv-rfc": "csv", "tsv-header": "csv", "whatwg-html": "html-convert",
                "xml10-": "xml", "xhtml10-": "xhtml"}
    return {feature for prefix, feature in prefixes.items() if profile.startswith(prefix)}


def command_features(command):
    # A format flag in an install command or a syntax synopsis is not an example.
    call = re.match(r'(?:[^\s]*/regen|regen|"\$REGEN")\s+([\w-]+)\s+(.*)', command.strip())
    if not call:
        return set()
    operation, args = call.groups()
    if operation == "graph" and "--input " in args:
        return {"graph"}
    if operation == "workload" and ("--input " in args or "--plan " in args):
        return {"workload"}
    if (operation.startswith("executable-") or operation == "catalog") and "--root " in args:
        return {"executable"}
    if operation == "map":
        root = re.search(r"--root\s+([\w./-]+)", args)
        mapping = re.search(r"--mapping\s+([\w./-]+\.toml)\b", args)
        if mapping:
            path = documentation.ROOT / (root[1] if root else "") / mapping[1]
            if path.resolve().is_relative_to(documentation.ROOT) and path.is_file() and tomllib.loads(path.read_text(encoding="utf-8")).get("source") == "junit":
                return {"xml"}
    if operation != "rules" and "--input " not in args:
        return set()
    if operation == "diagram" and re.search(r"--to(?:=|\s+)png\b", args):
        return {"diagram-png"}
    routes = re.findall(r"--(?:from|to|via|format)(?:=|\s+)([\w,-]+)", args)
    features = {FORMAT_FEATURE[name] for route in routes for name in route.split(",") if name in FORMAT_FEATURE}
    if mode := re.search(r"--conversion(?:=|\s+)([\w-]+)", args):
        if mode[1] == "reqif-to-needs-config":
            features.add("rst")
        elif mode[1] in {"json-records-to-requirements", "requirements-to-json-records",
                         "json-table-to-requirements", "jsonl-table-to-requirements", "csv-table-to-requirements",
                         "tsv-table-to-requirements"}:
            features.add("requirements")
    return features


def page_features(text, includes):
    found = set()
    for fence in FENCES.finditer(text):
        kind, body = fence[2].strip(), fence[3].strip()
        if kind == "regen-showcase":
            directory = SHOWCASE[json.loads(body)["producer"]]
            if directory:
                trace = documentation.ROOT / "examples/transformations" / directory / "showcase-trace.json"
                for layer in json.loads(trace.read_bytes())["layers"]:
                    found.update(profile_features(layer["artifact"]["profile"]))
        elif kind == "regen-include":
            include = includes[body]
            path = documentation.ROOT / (include.get("source") or include["template"])
            found.update(page_features(path.read_text(encoding="utf-8"), {}))
        elif kind in ("sh", "bash", "shell", "powershell", "pwsh", "ps1", "console"):
            for command in re.sub(r"[\\`]\n\s*", " ", body).splitlines():
                found.update(command_features(command))
                if "examples/transformations/run.py " in command:
                    found.update(re.findall(r"--group (graph|csv|xml|html-convert|sysml-json)\b", command))
                if "--example graph_consumer" in command:
                    found.add("graph")
    prose = FENCES.sub("", text)
    recipes = "\n".join(line for line in prose.splitlines() if not line.lstrip().startswith("|"))
    for code in re.findall(r"`([^`\n]+)`", recipes):
        found.update(command_features(code))
    # Short additions to the runner command in the same recipe.
    if "examples/transformations/run.py " in text:
        found.update(re.findall(r"add `--group (graph|csv|xml|html-convert|sysml-json)`", prose))
    # Record and table mappings need the requirements view even with JSON endpoints.
    # The guide enables it with rst when no other example already selects it.
    if "requirements" in found:
        found.remove("requirements")
        if found.isdisjoint({"reqif", "rst", "sysml", "sysml-json"}):
            found.add("rst")
    if "sysml-json" in found:
        found.discard("sysml")
    if "xhtml" in found:
        found.discard("xml")
    return found


class DocumentationBoundary(unittest.TestCase):
    def test_workspace_feature_tables_match_manifests(self):
        root = documentation.ROOT
        members = tomllib.loads((root / "Cargo.toml").read_text())["workspace"]["members"]
        expected = {tomllib.loads((root / member / "Cargo.toml").read_text())["package"]["name"]:
                    set(tomllib.loads((root / member / "Cargo.toml").read_text()).get("features", {}))
                    for member in members}
        actual = {}
        page = (root / "docs/agents/features.md").read_text(encoding="utf-8")
        for section in re.split(r"^#{2,3} ", page, flags=re.M)[1:]:
            heading, body = section.split("\n", 1)
            heading = heading.replace("`", "")
            if heading in expected:
                actual[heading] = set()
            if "| Feature |" not in body:
                continue
            for row in re.findall(r"^\| `([^`]+)`([^\n]*)", body, re.M):
                name, rest = row
                if heading == "Extensions":
                    crate, feature = name, rest.split("|")[1].strip().strip("`")
                else:
                    crate = "regen-cli" if heading == "The regen executable" else heading
                    feature = name
                actual.setdefault(crate, set()).add(feature)
        self.assertEqual(expected, actual)

    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        self.stage = self.root / "stage"
        self.stage.mkdir()

    def put(self, name, text):
        path = self.stage / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")

    def test_features_match_the_examples_on_every_guide_page(self):
        includes = documentation.guide_settings()["includes"]
        for page in documentation.pages()[0]:
            with self.subTest(page=page["source"]):
                text = (documentation.ROOT / page["source"]).read_text(encoding="utf-8")
                default = tomllib.loads((documentation.ROOT / "crates/regen-cli/Cargo.toml").read_text())["features"]["default"]
                self.assertCountEqual(page.get("features", []), page_features(text, includes) - set(default))

    def test_installation_and_catalogues_do_not_select_badges(self):
        text = """Install `cargo install regen-cli --features reqif,graph`.
| XHTML | `regen convert --from xhtml --to xml --input page.xhtml --output result` |
```sh
regen convert --from sysml --to sysml-json --input model.sysml --output elements
regen convert --from xml --to xhtml --input page.xml --output document
```
"""
        self.assertEqual(page_features(text, {}), {"sysml-json", "xhtml"})

    def test_named_table_mapping_needs_a_requirements_reader_beyond_the_table_route(self):
        for profile in ("csv", "tsv"):
            command = f"regen convert --from {profile} --to json --input readings.{profile} --output model"
            mapped = command + f" --conversion {profile}-table-to-requirements --mapping mapping.json"
            self.assertEqual(page_features(f"`{command}`", {}), {"csv"})
            self.assertEqual(page_features(f"`{mapped}`", {}), {"csv", "rst"})
            text = f"`{mapped}`\n`regen convert --from reqif --to json --input spec.reqif --output items`"
            self.assertEqual(page_features(text, {}), {"csv", "reqif"})

    def test_report_figure_follows_the_mapped_fields(self):
        module = runpy.run_path(str(documentation.ROOT / "examples/transformations/showcases/imports.py"))
        directory = module["EXAMPLES"] / "report-mapping"
        model = module["mapped_report"](directory)
        self.assertEqual(model, json.loads((directory / "showcase.json").read_bytes()))
        check = model["relations"][0]["check"]
        self.assertEqual([row["value"] for row in check["counts"]], [2, 10, 2, 17, 1])
        rules = [group["title"] for group in check["groups"][:-1]]
        self.assertEqual(rules, ["clippy::needless_return", "clippy::needless_bool"])
        page = (documentation.ROOT / "docs/report-mapping.md").read_text(encoding="utf-8")
        self.assertIn("```text\n" + "\n".join(rules) + "\n```", page)
        trace = json.loads((directory / "showcase-trace.json").read_bytes())
        step, = trace["steps"]
        source, target = trace["layers"]
        selected = {link["from"] for link in step["links"]}
        ended = {end["element"] for end in step["ends"]}
        self.assertEqual(selected | ended, set(range(len(source["elements"]))))
        self.assertTrue(selected.isdisjoint(ended))
        self.assertEqual(len(selected), 17)
        self.assertEqual(len(ended), 18)
        self.assertCountEqual([link["to"] for link in step["links"]], range(len(target["elements"])))
        record = json.loads((directory / "findings.json").read_bytes())
        for link in step["links"]:
            element = target["elements"][link["to"]]
            field = record
            for part in element["address"].strip("/").split("/")[:-1]:
                field = field[int(part)] if isinstance(field, list) else field[part]
            self.assertEqual(field["bytes"], source["elements"][link["from"]]["span"])

    def test_specification_figure_follows_the_import_report(self):
        module = runpy.run_path(str(documentation.ROOT / "examples/transformations/showcases/imports.py"))
        directory = module["EXAMPLES"] / "specification"
        model = module["specification"](directory)
        self.assertEqual(model, json.loads((directory / "showcase.json").read_bytes()))
        check = model["relations"][0]["check"]
        self.assertEqual(check["outcome"], "held")
        self.assertEqual([(row["value"], row.get("outcome")) for row in check["counts"]],
                         [(3, "held")] * 4 + [(1, None), (2, None), (0, "held")])
        missing = [f"{group['title']}: {field['value']}" for group in check["groups"]
                   for field in group["fields"] if field["label"] == "Undeclared"]
        self.assertEqual(missing, ["REQ-SET-2: targets", "REQ-SET-3: domain, targets"])
        page = (documentation.ROOT / "docs/requirement-set.md").read_text(encoding="utf-8")
        self.assertIn("```text\n" + "\n".join(missing) + "\n```", page)

    def test_packaged_identity_digests(self):
        for directory in ("examples/documentation/newbrand", "libraries/regen-docs/newbrand"):
            brand = documentation.ROOT / directory
            for line in (brand / "NOTICE.txt").read_text(encoding="utf-8").splitlines():
                if " | " in line and not line.startswith("SHA-256"):
                    digest, name = line.split(" | ")
                    self.assertEqual(hashlib.sha256((brand / name).read_bytes()).hexdigest(), digest, name)

    def test_assurance_case_refuses_changed_or_missing_source(self):
        self.put("example.rs", "example\n")
        source = documentation.binding(self.stage / "example.rs")
        evidence = {"path": "example.rs", "sha256": "sha256:" + source["sha256"]}

        def page(nodes):
            return {"format": "critx.assurance-case/2", "nodes": [{"id": n["id"], **n["data"]} for n in nodes]}

        first = {"id": "Sn2", "data": {"kind": "solution", "evidence": evidence}}
        documentation.check_case_evidence(page([first]), {"example.rs": source})
        self.put("example.rs", "different\n")
        retained = documentation.binding(self.stage / "example.rs")
        nodes = [
            first,
            {"id": "Sn3", "data": {"kind": "solution", "evidence": {**evidence, "path": "second.rs"}}},
            {"id": "Sn4", "data": {"kind": "solution", "evidence": {**evidence, "path": "missing.rs"}}},
            {"id": "Sn5", "data": {"kind": "solution"}},
            {"id": "Sn6", "data": {"kind": "solution", "evidence": {"sha256": source["sha256"]}}},
            {"id": "Sn7", "data": {"kind": "solution", "evidence": {"path": "example.rs"}}},
        ]
        with self.assertRaises(RuntimeError) as refusal:
            documentation.check_case_evidence(page(nodes), {"example.rs": retained, "second.rs": retained})
        message = str(refusal.exception)
        self.assertIn(f"Sn2: example.rs: cited {source['sha256']}; retained {retained['sha256']}", message)
        self.assertIn(f"Sn3: second.rs: cited {source['sha256']}; retained {retained['sha256']}", message)
        self.assertIn(f"Sn4: missing.rs: cited {source['sha256']}; not in the retained sources", message)
        self.assertIn("Sn5: no evidence", message)
        self.assertIn("Sn6: supply the missing evidence path", message)
        self.assertIn("Sn7: supply the missing evidence sha256", message)

    def test_context_citations_are_bound_to_retained_source_bytes(self):
        source = {"sha256": "a" * 64}
        citation = {"path": "model.lean", "sha256": "sha256:" + source["sha256"]}
        case = {"format": "critx.assurance-case/2", "nodes": [
            {"id": "Sn1", "kind": "solution", "evidence": citation},
            {"id": "C1", "kind": "context", "cites": [citation]},
            {"id": "C2", "kind": "context", "cites": [citation, {**citation, "path": "case.json"}]},
        ]}
        sources = {"model.lean": source, "case.json": source}
        copies = documentation.check_case_evidence(case, sources)
        self.assertEqual([entry[0] for entry in copies], ["Sn1", "C1", "C2", "C2"])
        sources["case.json"] = {"sha256": "b" * 64}
        with self.assertRaisesRegex(RuntimeError, "C2: case.json: cited .* retained"):
            documentation.check_case_evidence(case, sources)
        del sources["model.lean"]
        with self.assertRaisesRegex(RuntimeError, "C1: model.lean: cited .* not in"):
            documentation.check_case_evidence(case, sources)

    def test_source_link_names_its_retained_copy_and_matches_its_bytes(self):
        self.put("example.rs.txt", "example\n")
        source = documentation.binding(self.stage / "example.rs.txt")
        node = {"id": "Sn4", "kind": "solution", "evidence": {"path": "example.rs", "sha256": "sha256:" + source["sha256"]}}
        case = {"format": "critx.assurance-case/2", "nodes": [node]}
        copies = documentation.check_case_evidence(case, {"example.rs": source})
        documentation.check_case_copies(self.stage, copies)
        self.put("example.rs.txt", "different\n")
        with self.assertRaisesRegex(RuntimeError, "Sn4: example.rs: retain the cited bytes"):
            documentation.check_case_copies(self.stage, copies)

    def test_citation_refusal_stops_before_cargo_or_node(self):
        with patch.object(documentation, "retain_sources", return_value={}), \
                patch.object(documentation, "check_case_evidence", side_effect=RuntimeError("stale citation")), \
                patch.object(documentation.subprocess, "Popen", side_effect=AssertionError("unexpected command")) as command:
            with self.assertRaisesRegex(RuntimeError, "stale citation"):
                documentation.build(self.root / "guide", profile="full")
            command.assert_not_called()

    def test_invalid_assembly_evidence_is_refused_before_any_work(self):
        with patch.object(documentation, "retain_sources", side_effect=AssertionError("no work before the selection is checked")):
            for level in ("summary", "full", ""):
                with self.subTest(level=level), self.assertRaisesRegex(RuntimeError, "complete records or none"):
                    documentation.build(self.root / "guide", profile="guide", evidence=level)
        self.assertFalse((self.root / "guide").exists())

    def test_assembly_inventory_matches_the_requested_records(self):
        for level in ("none", "complete"):
            with self.subTest(level=level):
                output = self.root / level
                documentation.build(output, profile="guide", evidence=level)
                manifest = json.loads((output / "ASSEMBLY.json").read_bytes())
                actual = documentation.inventory(output)
                del actual["ASSEMBLY.json"]
                self.assertEqual(manifest["files"], actual)
                self.assertIn("guide/index.html", actual)
                for path in ("adapter.json", "guide/regen-site.json", "guide/offline-packet.json", "native-inputs/site.json"):
                    self.assertEqual(path in actual, level == "complete", path)
                self.assertEqual(any(path.startswith("guide/regen-site-pages/") for path in actual), level == "complete")

    def test_reading_order_checks_destinations_titles_tools_and_tracks_without_pagers(self):
        rows = [{"slug": "", "id": "home", "title": "Start", "assurance": ["G1"]},
                {"slug": "start", "id": "start", "title": "Install"},
                {"slug": "agent", "id": "agent", "title": "Agents: Start"}]
        home = ('<html data-guide-group="read"><nav aria-label="Documentation">'
                '<p class="nav-group" id="nav-read">Read</p><ul>'
                '<li><a href="index.html">Start</a></li><li><a href="start/index.html">Install</a></li></ul>'
                '<details class="guide-agents"><a href="agent/index.html">Start</a></details></nav>'
                '<nav class="page-tools">'
                '<details class="doc-assurance-menu"><summary><span>Assurance</span></summary>'
                '<ul class="doc-assurance-menu__list"><li>'
                '<a class="doc-assurance-chip" data-assurance-claim="regen:G1" href="https://critx.ai/assurance/#argument-map-node-regen:G1">G1</a></li></ul>'
                '</details></nav>'
                '<table aria-label="Reference table: Read the guide in order">'
                '<tr><td>Read</td><td><a href="index.html">Start</a></td><td>Introduction</td></tr>'
                '<tr><td></td><td><a href="start/index.html">Install</a></td><td>Installation</td></tr></table>')
        install_page = '<html{state}>'
        self.put("guide/start/index.html", install_page.format(state=' data-guide-group="read"'))
        self.put("guide/index.html", home)
        self.put("index.html", '<a class="explore-entry" href="guide/start/index.html"><span data-guide-group="read">Install</span></a>')
        documentation.check_reading_order(self.stage, rows)
        for state in (' data-guide-group="other"', '', ' data-guide-group="read" data-guide-group="other"'):
            with self.subTest(state=state):
                self.put("guide/start/index.html", install_page.format(state=state))
                with self.assertRaisesRegex(RuntimeError, r"guide/start/index\.html: set the page's guide group to 'read'"):
                    documentation.check_reading_order(self.stage, rows)
        self.put("guide/start/index.html", install_page.format(state=' data-guide-group="read"'))
        for changed, reason in (
                (home.replace('>Install</a></td>', '>Glossary</a></td>'), 'reading table'),
                (home.replace('start/index.html">Install</a></li>', 'index.html">Install</a></li>'), 'route and title'),
                (home.replace('regen:G1', 'regen:G2'), 'page tools'),
                (home.replace('class="doc-assurance-menu"', 'class="doc-assurance-links"'), 'page tools'),
                (home.replace('<summary>', '<summary class="group-place">'), 'page tools'),
                (home.replace('<summary>', '<summary class="badge">'), 'page tools'),
                (home.replace('agent/index.html', 'index.html'), 'agent disclosure'),
                (home + '<nav class="page-pager"><a href="start/index.html">Install</a></nav>', 'redundant pager'),
                (home + '<h2 id="next">Next</h2><p>Continue.</p>', 'Next section')):
            with self.subTest(reason=reason):
                self.put("guide/index.html", changed)
                with self.assertRaisesRegex(RuntimeError, reason):
                    documentation.check_reading_order(self.stage, rows)

    def test_reader_page_tools_require_only_the_selected_claims(self):
        note = '<details class="source-note"><summary>Page source and route</summary><dl><dt>Source file</dt></dl></details>'
        for claims in (None, []):
            self.assertTrue(documentation.page_tools_match(note, claims))
            self.assertFalse(documentation.page_tools_match('<nav class="page-tools"></nav>', claims))
            self.assertFalse(documentation.page_tools_match('<a data-assurance-claim="regen:G1">G1</a>', claims))
        self.assertFalse(documentation.page_tools_match(note, ["G1"]))
        tools = ('<nav class="page-tools"><details class="doc-assurance-menu">'
                 '<summary><span>Assurance</span></summary><ul class="doc-assurance-menu__list">'
                 '<li><a class="doc-assurance-chip" data-assurance-claim="regen:G1" href="#G1">G1</a></li>'
                 '<li><a class="doc-assurance-chip" data-assurance-claim="other:G2" href="#G2">G2</a></li>'
                 '</ul></details></nav>')
        self.assertTrue(documentation.page_tools_match(tools + note, ["G1", "other:G2"]))
        self.assertFalse(documentation.page_tools_match(tools, ["other:G2", "G1"]))
        self.assertFalse(documentation.page_tools_match(tools, []))
        for label in ("Source file", "Raw text", "Source path"):
            link = f'<a href="#file"><span>{label}</span></a>'
            self.assertFalse(documentation.page_tools_match(tools.replace('</nav>', link + '</nav>')))

    def test_no_source_scope_drops_only_source_anchors_whose_page_is_absent(self):
        api = self.stage / "api"
        kept = '<a class="src rightside" href="../../src/regen_kept/lib.rs.html#3">Source</a>'
        dropped = '<a class="src rightside" href="../../src/regen_core/contracts.rs.html#262">Source</a>'
        heading = '<a class="src" href="../src/regen_core/lib.rs.html#1-9">Source</a>'
        other = '<a class="struct" href="../../regen_core/struct.Error.html">Error</a>'
        self.put("api/src/regen_kept/lib.rs.html", "<html></html>")
        self.put("api/regen_state/contracts/enum.Kind.html", f"<h4>{dropped}{kept}{other}</h4>")
        self.put("api/regen_state/index.html", f"<h1>{heading}</h1>")
        self.assertEqual(documentation.drop_absent_source_links(api), 2)
        self.assertEqual((api / "regen_state/contracts/enum.Kind.html").read_text(encoding="utf-8"), f"<h4>{kept}{other}</h4>")
        self.assertEqual((api / "regen_state/index.html").read_text(encoding="utf-8"), "<h1></h1>")
        self.assertEqual(documentation.drop_absent_source_links(api), 0)

    def test_dropping_an_anchor_keeps_every_other_byte_including_line_endings(self):
        api = self.stage / "api"
        page = api / "regen_state/index.html"
        page.parent.mkdir(parents=True)
        page.write_bytes(b'<p>a\r\n<a class="src rightside" href="../src/regen_core/lib.rs.html#1">Source</a>b\r\n</p>')
        self.assertEqual(documentation.drop_absent_source_links(api), 1)
        self.assertEqual(page.read_bytes(), b"<p>a\r\nb\r\n</p>")

    def test_a_no_source_scope_refuses_a_source_reference_left_in_a_script(self):
        api = self.stage / "api"
        self.put("api/regen_state/index.html", '<a class="src" href="../src/regen_core/lib.rs.html#1">Source</a>')
        self.put("api/type.impl/regen_core/struct.Y.js", 'x("<a class=\\"src rightside\\" href=\\"src/regen_core/lib.rs.html#2\\">Source</a>")')
        public = documentation.API_SCOPES["public"]
        with self.assertRaisesRegex(RuntimeError, "type.impl/regen_core/struct.Y.js still references a source page"):
            documentation.finish_api_tree(api, public)
        (api / "type.impl/regen_core/struct.Y.js").unlink()
        self.assertEqual(documentation.finish_api_tree(api, public), 0)
        self.assertEqual(documentation.finish_api_tree(api, documentation.API_SCOPES["private"]), 0)

    def test_a_no_deps_scope_checks_first_then_runs_rustdoc_alone_with_every_directory_present(self):
        target, calls = self.root / "cargo", []

        def run(arguments, *, environment):
            calls.append((arguments, sorted(path.name for path in (target / "doc").glob("*")) if (target / "doc").exists() else []))
        command = ["cargo", "+t", "doc", "--locked", "--workspace", "--no-deps", "--lib", "--document-private-items", "--target-dir", str(target)]
        documentation.rustdoc_one_at_a_time(command, environment={}, target_dir=target, crates={"regen_state", "regen_core"}, run=run)
        self.assertEqual(calls[0], (["cargo", "+t", "check", "--locked", "--workspace", "--lib", "--target-dir", str(target)], []))
        self.assertEqual(calls[1], ([*command, "-j", "1"], ["regen_core", "regen_state"]))
        self.assertEqual(len(calls), 2)

    def test_only_a_no_deps_scope_changes_how_rustdoc_runs(self):
        def run(arguments, *, environment):
            pass
        names, targets = ["regen-core"], {"regen-core": "regen_core"}
        private = documentation.api_producer(documentation.API_SCOPES["private"], target_dir=self.root, names=names, api_targets=targets, run=run)
        self.assertIs(private, run)
        public = documentation.api_producer(documentation.API_SCOPES["public"], target_dir=self.root, names=names, api_targets=targets, run=run)
        self.assertIsNot(public, run)

    def test_generated_item_paths_keep_uri_punctuation_without_filesystem_escapes(self):
        documentation.documentation_path("api/regen_core/contracts/macro.constant_wire_string!.html")
        for name in ["../escape.html", "/absolute", "a//b", "a/./b", "api/CON.html", "api/file.", "api/back\\slash", "api/drive:name", "api/encoded%2fescape"]:
            with self.assertRaises(RuntimeError):
                documentation.documentation_path(name)

    def test_exact_case_output_requires_explicit_scope_and_preserves_both_targets(self):
        try:
            with documentation.output_path_policy(self.root, True):
                pass
        except RuntimeError as error:
            self.skipTest(str(error))
        self.put("api/fn._exit.html", '<h1 id="lower">lower</h1>')
        self.put("api/fn._Exit.html", '<h1 id="upper">upper</h1>')
        self.put("index.html", '<a href="api/fn._exit.html#lower">lower</a><a href="api/fn._Exit.html#upper">upper</a>')
        with self.assertRaisesRegex(RuntimeError, "case-colliding"):
            documentation.inventory(self.stage)
        with self.assertRaisesRegex(RuntimeError, "interrupted"):
            with documentation.output_path_policy(self.root, True):
                files = documentation.inventory(self.stage)
                self.assertNotEqual(files["api/fn._exit.html"], files["api/fn._Exit.html"])
                report = documentation.check_links(self.stage, files)
                self.assertEqual(report["counts"]["verified_local"], 2)
                copied = self.root / "copy"
                documentation.copy_tree(self.stage, copied)
                self.assertEqual((copied / "api/fn._exit.html").read_bytes(), b'<h1 id="lower">lower</h1>')
                self.assertEqual((copied / "api/fn._Exit.html").read_bytes(), b'<h1 id="upper">upper</h1>')
                raise RuntimeError("interrupted")
        with self.assertRaisesRegex(RuntimeError, "case-colliding"):
            documentation.inventory(self.stage)

    def test_native_alias_redirects_preserve_fragments_and_reject_cycles(self):
        self.put("index.html", '<a href="alias.html#item">Item</a>')
        self.put("alias.html", '<meta http-equiv="refresh" content="0;URL=target.html">')
        self.put("target.html", '<h2 id="item">Actual item</h2>')
        observations = []
        documentation.check_links(self.stage, documentation.inventory(self.stage), observe=observations.append)
        selected = next(item for item in observations if item["source"] == "index.html")
        self.assertEqual(selected["target"], "target.html")
        self.assertEqual(selected["fragment"], "item")
        self.put("target.html", '<meta http-equiv="refresh" content="0;URL=alias.html">')
        with self.assertRaisesRegex(RuntimeError, "cyclic"):
            documentation.check_links(self.stage, documentation.inventory(self.stage))

    def test_large_embedded_references_keep_bounded_complete_observations(self):
        svg = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"><desc>' + "A" * documentation.MAX_LINK_RECORD + '</desc><rect width="1" height="1"/></svg>'
        uri = "data:image/svg+xml;base64," + base64.b64encode(svg.encode()).decode("ascii")
        original = f'<img src="{uri}" alt="Bounded source"><a href="#target">Target</a><h1 id="target">Target</h1>'
        self.put("index.html", original)
        observations = []
        result = documentation.check_links(self.stage, documentation.inventory(self.stage), observe=observations.append)
        self.assertEqual(result["counts"]["total"], 2)
        self.assertEqual(result["counts"]["verified_local"], 1)
        inline = next(row for row in observations if "embedded_url" in row)
        self.assertIsNone(inline["url"])
        self.assertEqual(inline["embedded_url"]["bytes"], len(uri.encode()))
        self.assertEqual(inline["embedded_url"]["sha256"], hashlib.sha256(uri.encode()).hexdigest())
        self.assertEqual(inline["source_binding"], {"bytes": len(original.encode()), "sha256": hashlib.sha256(original.encode()).hexdigest()})
        self.assertLess(len(json.dumps(inline).encode()), documentation.MAX_LINK_RECORD)
        self.assertEqual(inline["outcome"], "external_not_fetched")
        self.assertEqual((self.stage / "index.html").read_bytes(), original.encode())

    def test_missing_guide_attachment_is_a_required_publication_failure(self):
        self.put("index.html", '<span data-regen-missing="kit.pdf">[Missing attachment: kit.pdf]</span>')
        with self.assertRaisesRegex(documentation.LinkAuditFailure, "incomplete guide: supply kit.pdf") as failure:
            documentation.check_links(self.stage, documentation.inventory(self.stage))
        self.assertEqual(failure.exception.report["counts"]["required_failure"], 1)

    def test_embedded_reference_capture_does_not_hide_url_parse_errors(self):
        self.put("index.html", '<img src="data://[broken" alt="Invalid URI">')
        with self.assertRaises(documentation.LinkAuditFailure) as failure:
            documentation.check_links(self.stage, documentation.inventory(self.stage))
        self.assertEqual(failure.exception.report["counts"]["required_failure"], 1)

    def test_css_comments_and_content_strings_are_not_rendering_dependencies(self):
        self.put("index.html", '<svg><defs><filter id="actual"></filter></defs></svg>'
            '<style>/* Example: url(#local-filter) */ .item { filter: url(#actual); '
            'content: "url(#quoted-example)"; }</style>')
        result = documentation.check_links(self.stage, documentation.inventory(self.stage))
        self.assertEqual(result["counts"]["total"], 1)
        self.assertEqual(result["counts"]["verified_local"], 1)
        self.assertEqual(list(documentation.css_urls('@import/* boundary */"sheet.css"; '
            '.a { background: url("https://example.invalid/a/*literal*/.svg"); }')),
            ["sheet.css", "https://example.invalid/a/*literal*/.svg"])

    def test_all_actual_packages_have_reading_and_api_population(self):
        rows, packages, targets = documentation.pages()
        members = tomllib.loads((documentation.ROOT / "Cargo.toml").read_text())["workspace"]["members"]
        self.assertCountEqual(packages, [
            tomllib.loads((documentation.ROOT / member / "Cargo.toml").read_text())["package"]["name"]
            for member in members if member != "tests/regen-allocation-tests"
        ])
        self.assertEqual({row["title"] for row in rows if row["id"].startswith("crate-")}, set(packages))
        self.assertEqual(set(targets), set(packages))
        self.assertEqual(targets["regen-cli"], "regen")
        for row in rows:
            self.assertTrue((documentation.ROOT / row["source"]).is_file())
        self.assertEqual(len({row["source"] for row in rows}), len(rows))

    def test_api_scopes_select_rustdoc_flags_and_public_scope_ships_no_source_pages(self):
        metadata = json.dumps({"packages": [], "workspace_members": []})
        # The public scope's first Cargo call is the check rustdoc_one_at_a_time runs before rustdoc.
        for scope, verb, present, absent in (("private", "doc", ["--document-private-items"], ["--no-deps"]),
                                             ("public", "check", ["--lib"], ["--no-deps", "--document-private-items"])):
            calls = []

            def first_cargo(arguments, *, environment):
                calls.append((arguments, environment["RUSTDOCFLAGS"]))
                raise RuntimeError("stop after the API command")
            with self.subTest(scope=scope), patch.object(documentation, "run", side_effect=first_cargo), \
                    patch.object(documentation, "retain_sources", return_value={}), \
                    patch.object(documentation, "check_case_evidence"), \
                    patch.object(documentation.subprocess, "check_output", return_value=metadata):
                with self.assertRaisesRegex(RuntimeError, "stop after the API command"):
                    documentation.build(self.root / f"api-{scope}", profile="full", api_scope=scope)
                (arguments, flags), = calls
                self.assertEqual(arguments[2:4], [verb, "--locked"])
                for flag in present:
                    self.assertIn(flag, arguments)
                for flag in absent:
                    self.assertNotIn(flag, arguments)
                self.assertEqual("--cfg regen_api_no_source" in flags, scope == "public")
                if scope == "public":
                    self.assertNotIn("--workspace", arguments)
                    _, names, targets = documentation.pages()
                    selected = [arguments[i + 1] for i, key in enumerate(arguments) if key == "--package"]
                    self.assertCountEqual(selected, set(names) - documentation.binary_only(names, targets))
                else:
                    self.assertIn("--workspace", arguments)
        with self.assertRaisesRegex(RuntimeError, "full profile only"):
            documentation.build(self.root / "guide-public", profile="guide", api_scope="public")

    def test_every_crate_root_can_render_without_source_pages(self):
        _, packages, _ = documentation.pages()
        workspace = documentation.tomllib.loads((documentation.ROOT / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]
        product_members = set(workspace["members"]) - {"tests/regen-allocation-tests"}
        self.assertEqual(len(product_members), len(packages))
        workspace_lints = workspace["lints"]
        for member in product_members:
            root = documentation.ROOT / member / "src" / ("lib.rs" if (documentation.ROOT / member / "src/lib.rs").is_file() else "main.rs")
            self.assertIn("#![cfg_attr(regen_api_no_source, doc(html_no_source))]", root.read_text(encoding="utf-8"), member)
            manifest = documentation.tomllib.loads((documentation.ROOT / member / "Cargo.toml").read_text(encoding="utf-8"))
            self.assertIn("cfg(regen_api_no_source)", (workspace_lints if manifest["lints"].get("workspace") else manifest["lints"])["rust"]["unexpected_cfgs"]["check-cfg"], member)
        portal = (documentation.ROOT / "examples/documentation/api.html").read_text(encoding="utf-8")
        self.assertEqual(portal.count(documentation.PORTAL_PRIVATE_SCOPE), 1)
        self.assertEqual(portal.count(documentation.PORTAL_BINARY_ITEM), 1)
        # The public portal claims no dependency documentation or binary APIs.
        public = documentation.public_portal(portal)
        for claim in ("All package APIs", "Dependency documentation", "LINKS.json", "private implementation items included",
                      documentation.PORTAL_BINARY_ITEM):
            self.assertNotIn(claim, public)
        self.assertIn(documentation.PORTAL_PUBLIC_SCOPE, public)
        self.assertIn("<h1>Public package APIs</h1>", public)
        self.assertIn('href="../guide/reference/index.html"', public)
        with self.assertRaises(RuntimeError):
            documentation.public_portal(portal.replace("<h1>All package APIs</h1>", "<h1>APIs</h1>"))
        _, names, targets = documentation.pages()
        self.assertEqual(documentation.binary_only(names, targets), {"regen-cli"})

    def test_existing_output_refused_before_any_build_and_exact_bytes_preserved(self):
        output = self.root / "existing"
        output.mkdir()
        (output / "index.html").write_bytes(b"last good exact bytes\r\n")
        before = documentation.inventory(output)
        for profile in ("guide", "full"):
            with self.subTest(profile=profile), patch.object(documentation, "run", side_effect=AssertionError("must not run Cargo")):
                with self.assertRaisesRegex(RuntimeError, "must be NEW"):
                    documentation.build(output, profile=profile)
            self.assertEqual(documentation.inventory(output), before)

    def test_unknown_profile_refuses_before_creating_output_parent(self):
        output = self.root / "absent-parent" / "output"
        with self.assertRaisesRegex(RuntimeError, "unknown documentation profile"):
            documentation.build(output, profile="unreviewed")
        self.assertFalse(output.parent.exists())

    def test_inherited_bootstrap_is_refused_before_any_native_subprocess(self):
        for value in ("1", "0", "", "regen_core"):
            with self.subTest(value=value), patch.dict(os.environ, {"RUSTC_BOOTSTRAP": value}):
                with patch.object(documentation.subprocess, "run") as run, patch.object(documentation.subprocess, "check_output") as capture:
                    with self.assertRaisesRegex(RuntimeError, "inherited RUSTC_BOOTSTRAP"):
                        documentation.build(self.root / "new-output")
                    run.assert_not_called()
                    capture.assert_not_called()
                    self.assertEqual(list(self.root.iterdir()), [self.stage])


    def test_failed_owned_workspace_is_retained_not_auto_recovered(self):
        retained = None
        with self.assertRaisesRegex(RuntimeError, "interruption"):
            with documentation.workspace(self.root) as work:
                retained = work
                (work / "native-recovery.json").write_bytes(b"owned uncertain fixture")
                raise RuntimeError("interruption")
        self.assertEqual((retained / "native-recovery.json").read_bytes(), b"owned uncertain fixture")

    def test_tailored_builds_are_refused_before_any_link_is_checked(self):
        self.put("index.html", '<a href="guide/index.html">Guide</a>')
        self.put("guide/index.html", '<h1>Guide</h1>')
        documentation.check_links(self.stage, documentation.inventory(self.stage))
        for name in ("regen-tailored-build.txt", "guide/regen-tailored-build.txt"):
            self.put(name, "ReGen tailored build: mode dev\n")
            with self.assertRaisesRegex(RuntimeError, "tailored ReGen build"):
                documentation.check_links(self.stage, documentation.inventory(self.stage))
            (self.stage / name).unlink()
        documentation.check_links(self.stage, documentation.inventory(self.stage))

    def test_local_links_fragments_css_and_source_ranges_are_checked(self):
        self.put("index.html", '<a href="guide/page.html#section">Guide</a><link rel="stylesheet" href="style.css">')
        self.put("guide/page.html", '<h1 id="section">Content</h1><a href="../api/src/lib.rs.html#1-2">Source</a>')
        self.put("api/src/lib.rs.html", '<span id="1">one</span><span id="2">two</span>')
        self.put("style.css", 'body { background-image: url("image.svg"); }')
        self.put("image.svg", '<svg xmlns="http://www.w3.org/2000/svg"></svg>')
        result = documentation.check_links(self.stage, documentation.inventory(self.stage))
        self.assertEqual(result["counts"]["verified_local"], 4)
        self.assertEqual(result["counts"]["external_not_fetched"], 0)
        self.assertEqual(result["browser_behavior"], "not_run")

    def test_srcset_keeps_each_url_including_the_comma_in_a_data_uri(self):
        data = "data:image/png;base64,AA=="
        for name in ("a.png", "b.png"):
            self.put(name, "")
        for srcset, expected in ((f"{data} 1x, b.png 2x", [data, "b.png"]),
                                 ("a.png, b.png", ["a.png", "b.png"]),
                                 (f"{data}, b.png 2x", [data, "b.png"])):
            with self.subTest(srcset=srcset):
                self.put("index.html", f'<img srcset="{srcset}">')
                rows = []
                documentation.check_links(self.stage, documentation.inventory(self.stage), observe=rows.append)
                self.assertEqual([(r["outcome"], r.get("target") or r["embedded_url"]["sha256"]) for r in rows],
                                 [("external_not_fetched", hashlib.sha256(data.encode()).hexdigest())
                                  if url == data else ("verified_local", url) for url in expected])

    def test_still_and_motion_sources_are_required_local_resources(self):
        self.put("index.html", '<img data-still-src="still.png" data-motion-src="motion.png">')
        for name in ("still.png", "motion.png"):
            self.put(name, "")
        rows = []
        documentation.check_links(self.stage, documentation.inventory(self.stage), observe=rows.append)
        self.assertCountEqual([(r["kind"], r["outcome"], r["target"]) for r in rows],
                              [("resource", "verified_local", name) for name in ("still.png", "motion.png")])
        for name in ("still.png", "motion.png"):
            with self.subTest(missing=name):
                (self.stage / name).unlink()
                with self.assertRaisesRegex(documentation.LinkAuditFailure, f"missing local resource: {re.escape(name)}"):
                    documentation.check_links(self.stage, documentation.inventory(self.stage))
                self.put(name, "")

    def test_fragment_selection_prefers_raw_id_then_decodes_once(self):
        self.put("index.html", '<a href="#part%20name">Raw</a><a href="#Gr%C3%BC%C3%9Fe">Unicode</a><a href="#part%2520name">Once</a><h2 id="part%20name">Raw target</h2><h2 id="part name">Decoded target</h2><h2 id="Grüße">Unicode target</h2>')
        observations = []
        documentation.check_links(self.stage, documentation.inventory(self.stage), observe=observations.append)
        self.assertEqual([item["fragment"] for item in observations], ["part%20name", "Grüße", "part%20name"])

    def test_rustdoc_controls_are_retained_without_becoming_resource_permission(self):
        self.put("api/help.html", '<a href="javascript:void(0)" onclick="history.back()">Back</a>')
        result = documentation.check_links(self.stage, documentation.inventory(self.stage))
        self.assertEqual(result["counts"]["rustdoc_control_unexecuted"], 1)
        self.assertEqual(result["counts"]["verified_local"], 0)
        self.put("api/help.html", '<img src="javascript:void(0)">')
        with self.assertRaisesRegex(RuntimeError, "unsupported documentation URL scheme"):
            documentation.check_links(self.stage, documentation.inventory(self.stage))
        self.put("api/help.html", '<h1>Help</h1>')
        self.put("guide/index.html", '<a href="javascript:void(0)">Not a rustdoc control</a>')
        with self.assertRaisesRegex(RuntimeError, "unsupported documentation URL scheme"):
            documentation.check_links(self.stage, documentation.inventory(self.stage))

    def test_missing_fragment_is_not_silently_ignored(self):
        self.put("index.html", '<a href="other.html#missing">Broken</a>')
        self.put("other.html", '<h1 id="present">Present</h1>')
        with self.assertRaisesRegex(RuntimeError, "missing local fragment"):
            documentation.check_links(self.stage, documentation.inventory(self.stage))

    def test_svg_presentation_and_xlink_references_keep_every_observation(self):
        attributes = " ".join(f'{name}="url(#paint)"' for name in (
            "fill", "stroke", "mask", "filter", "clip-path", "cursor", "marker-start", "marker-mid", "marker-end"))
        self.put("identity.svg",
                 f'<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">'
                 f'<defs><linearGradient id="paint"/><path id="shape"/></defs><path {attributes}/>'
                 '<use href="#shape" xlink:href="#shape"/>'
                 '<path style="fill:url(#paint) red"/><style>path {stroke:url(#paint)}</style></svg>')
        observations = []
        report = documentation.check_links(self.stage, documentation.inventory(self.stage), observe=observations.append)
        expected = 13
        self.assertEqual(report["counts"]["total"], expected)
        self.assertEqual(report["counts"]["verified_local"], expected)
        self.assertEqual([row["ordinal"] for row in observations], list(range(expected)))
        self.assertEqual(sum(row["fragment"] == "paint" for row in observations), expected - 2)
        self.assertTrue(all(row["kind"] == "resource" and row["target"] == "identity.svg" for row in observations))

    def test_svg_resource_attributes_require_files_and_fragments(self):
        self.put("resources.svg", '<svg><linearGradient id="present"/></svg>')
        attributes = ("fill", "stroke", "mask", "filter", "clip-path", "cursor",
                      "marker-start", "marker-mid", "marker-end", "href", "xlink:href")
        for attribute in attributes:
            for url, reason in (("#missing", "missing local fragment"),
                                ("absent.svg#present", "missing local resource"),
                                ("resources.svg#missing", "missing local fragment")):
                with self.subTest(attribute=attribute, url=url):
                    value = url if attribute in {"href", "xlink:href"} else f"url('{url}')"
                    self.put("identity.svg", f'<svg xmlns:xlink="http://www.w3.org/1999/xlink"><use {attribute}="{value}"/></svg>')
                    observations = []
                    with self.assertRaisesRegex(documentation.LinkAuditFailure, reason) as failed:
                        documentation.check_links(self.stage, documentation.inventory(self.stage), observe=observations.append)
                    self.assertEqual(failed.exception.report["counts"]["required_failure"], 1)
                    self.assertEqual(len(observations), 1)
                    self.assertEqual(observations[0]["url"], url)
            value = "resources.svg#present" if attribute in {"href", "xlink:href"} else "url('resources.svg#present')"
            self.put("identity.svg", f'<svg><use {attribute}="{value}"/></svg>')
            report = documentation.check_links(self.stage, documentation.inventory(self.stage))
            self.assertEqual(report["counts"]["verified_local"], 1)

    def test_svg_presentation_resources_share_fragment_decoding_and_network_refusal(self):
        self.put("identity.svg", '<svg><linearGradient id="Grüße"/><path fill="url(#Gr%C3%BC%C3%9Fe) red"/></svg>')
        observations = []
        documentation.check_links(self.stage, documentation.inventory(self.stage), observe=observations.append)
        self.assertEqual(observations[0]["fragment"], "Grüße")
        self.put("identity.svg", '<svg><path filter="url(https://example.invalid/filter.svg#blur)"/></svg>')
        with self.assertRaisesRegex(documentation.LinkAuditFailure, "external rendering dependency"):
            documentation.check_links(self.stage, documentation.inventory(self.stage))

    def test_navigation_is_not_external_rendering_permission(self):
        self.put("index.html", '<link rel="canonical" href="https://example.invalid/regen-documentation/"><a href="https://doc.rust-lang.org/">External reference</a>')
        observations = []
        documentation.check_links(self.stage, documentation.inventory(self.stage), observe=observations.append)
        self.assertEqual({item["kind"] for item in observations if item["outcome"] == "external_not_fetched"}, {"metadata", "navigation"})
        self.put("style.css", 'body { background: url("https://example.invalid/regen-documentation/remote.svg"); }')
        with self.assertRaisesRegex(RuntimeError, "external rendering dependency"):
            documentation.check_links(self.stage, documentation.inventory(self.stage))

    def test_upstream_findings_cannot_waive_required_assets(self):
        self.put("api/primary/index.html", '<img src="../../icon.svg">')
        self.put("api/dependency/index.html", '<img src="https://example.invalid/upstream-logo.svg">')
        observations = []
        with self.assertRaises(documentation.LinkAuditFailure) as failed:
            documentation.check_links(self.stage, documentation.inventory(self.stage), upstream={"dependency"}, observe=observations.append)
        self.assertEqual(failed.exception.report["counts"]["required_failure"], 1)
        self.assertEqual(failed.exception.report["counts"]["upstream_unavailable"], 1)
        self.assertEqual(len(observations), 2)
        self.put("icon.svg", '<svg xmlns="http://www.w3.org/2000/svg"><title>Fixture icon</title></svg>')
        report = documentation.check_links(self.stage, documentation.inventory(self.stage), upstream={"dependency"})
        self.assertEqual(report["counts"]["required_failure"], 0)
        self.assertEqual(report["counts"]["verified_local"], 1)
        self.assertEqual(report["counts"]["upstream_unavailable"], 1)

    def test_conditional_rustdoc_indexes_are_not_fabricated_or_general_script_permission(self):
        self.put("api/primary/trait.Read.html", '<meta name="generator" content="rustdoc"><script async src="../trait.impl/primary/trait.Read.js"></script>')
        report = documentation.check_links(self.stage, documentation.inventory(self.stage))
        self.assertEqual(report["counts"]["conditional_lookup_unavailable"], 1)
        self.assertFalse((self.stage / "api/trait.impl/primary/trait.Read.js").exists())
        for body in [
            '<meta name="generator" content="rustdoc"><script async src="missing.js"></script>',
            '<script async src="../trait.impl/primary/trait.Read.js"></script>',
        ]:
            self.put("api/primary/trait.Read.html", body)
            with self.assertRaises(documentation.LinkAuditFailure):
                documentation.check_links(self.stage, documentation.inventory(self.stage))

    def test_root_navigation_and_explicit_outer_site_boundary(self):
        self.put("index.html", '<h1 id="home">Home</h1>')
        self.put("guide/index.html", '<a href="/#home">Home</a>')
        report = documentation.check_links(self.stage, documentation.inventory(self.stage))
        self.assertEqual(report["counts"]["verified_local"], 1)
        (self.stage / "index.html").unlink()
        self.put("guide/index.html", '<a href="/">Outer site</a>')
        with self.assertRaises(documentation.LinkAuditFailure):
            documentation.check_links(self.stage, documentation.inventory(self.stage))
        report = documentation.check_links(self.stage, documentation.inventory(self.stage), external_navigation={"/"})
        self.assertEqual(report["counts"]["external_not_fetched"], 1)
        self.put("guide/index.html", '<img src="/">')
        with self.assertRaises(documentation.LinkAuditFailure):
            documentation.check_links(self.stage, documentation.inventory(self.stage), external_navigation={"/"})

    def test_source_or_local_url_escape_and_symlink_rejected(self):
        with self.assertRaisesRegex(RuntimeError, "escapes assembly"):
            documentation.local_target("index.html", "../private")
        with self.assertRaisesRegex(RuntimeError, "escapes assembly"):
            documentation.local_target("index.html", "%2e%2e/private")
        outside = self.root / "outside"
        outside.mkdir()
        target = outside / "private.txt"
        target.write_bytes(b"not selected")
        link = self.stage / "link"
        try:
            link.symlink_to(target)
        except OSError as error:
            if os.name != "nt" or getattr(error, "winerror", None) != 1314:
                raise
            # A directory junction does not require Windows symlink privileges.
            import _winapi

            _winapi.CreateJunction(str(outside), str(link))
        with self.assertRaisesRegex(RuntimeError, "symlinks"):
            documentation.inventory(self.stage)

    def test_name_surrogate_directories_are_rejected_before_enumeration(self):
        root = self.stage.resolve()
        redirect = root / "nested" / "redirect"
        (redirect / "inside").mkdir(parents=True)
        (redirect / "inside" / "LICENSE").write_text("unselected", encoding="utf-8")
        lstat, iterdir = Path.lstat, Path.iterdir

        def checked_iterdir(path):
            self.assertFalse(path == redirect or redirect in path.parents, f"descended through {path}")
            return iterdir(path)

        # Junction and a different Windows name-surrogate tag, on any host.
        for tag in (0xA0000003, 0xA000001D):
            def tagged_lstat(path, *args, **kwargs):
                if path == redirect:
                    return SimpleNamespace(st_mode=stat.S_IFDIR, st_reparse_tag=tag)
                return lstat(path, *args, **kwargs)

            with patch.object(Path, "lstat", tagged_lstat), patch.object(Path, "iterdir", checked_iterdir):
                for inspect in (documentation.inventory, documentation_cache.inventory,
                                documentation_notices.notices):
                    with self.subTest(tag=hex(tag), inspect=inspect.__module__):
                        with self.assertRaisesRegex(RuntimeError, r"reparse point.*redirect"):
                            inspect(root)

                # A configured nested root must not start beyond the redirect.
                with patch.object(documentation, "ROOT", root), \
                     patch.object(documentation, "SOURCE_FILES", ()), \
                     patch.object(documentation, "SOURCE_DIRS", ("nested/redirect/inside",)):
                    with self.assertRaisesRegex(RuntimeError, r"reparse point.*redirect"):
                        documentation.source_files()

    def test_copy_reconciles_every_actual_member(self):
        self.put("nested/item.txt", "exact Unicode Ω\n")
        self.put("index.html", "<!doctype html><h1>Actual</h1>")
        destination = self.root / "copy"
        documentation.copy_tree(self.stage, destination)
        self.assertEqual(documentation.inventory(destination), documentation.inventory(self.stage))
        (destination / "extra").write_bytes(b"undeclared")
        self.assertNotEqual(documentation.inventory(destination), documentation.inventory(self.stage))

    def test_separate_reader_keeps_originals_and_refuses_linked_presentation_inputs(self):
        owner = self.root / "owner"
        reader = self.root / "reader"
        original = owner / "libraries/regen-docs"
        original.mkdir(parents=True)
        reader.mkdir()
        (original / "library.json").write_bytes(b"product")
        (owner / "chapter.md").write_bytes(b"# Original\n")
        (reader / "library.json").write_bytes(b"reading copy")
        selected = ["libraries/regen-docs/library.json", "chapter.md"]
        with patch.object(documentation, "ROOT", owner):
            copy = documentation.stage_reader(self.stage, selected, reader)
            self.assertEqual((copy / "libraries/regen-docs/library.json").read_bytes(), b"reading copy")
            self.assertEqual((copy / "chapter.md").read_bytes(), b"# Original\n")
            self.assertEqual((original / "library.json").read_bytes(), b"product")
            try:
                (reader / "borrowed").symlink_to(owner / "chapter.md")
            except OSError as error:
                self.skipTest(f"symlink unavailable: {error}")
            with self.assertRaisesRegex(RuntimeError, "symlink"):
                documentation.stage_reader(self.root / "linked", selected, reader)

    def test_source_archive_retains_exact_bytes_and_excludes_private_roots(self):
        source = self.root / "source"
        (source / "docs").mkdir(parents=True)
        (source / "docs/page.md").write_bytes(b"# Exact\r\n\r\nfalse 0 null\r\n")
        (source / "LICENSE").write_bytes(b"Original license fixture\n")
        (source / "docs/__pycache__").mkdir()
        (source / "docs/__pycache__/private.pyc").write_bytes(b"not selected")
        (source / "docs/.dd-12/.cargo").mkdir(parents=True)
        (source / "docs/.dd-12/.cargo/config.toml").write_bytes(b"local build overlay")
        # A local materialization of pinned upstream test material never enters the source archive.
        (source / "docs/.regen-upstream/commonmark").mkdir(parents=True)
        (source / "docs/.regen-upstream/commonmark/spec.txt").write_bytes(b"materialized third-party material")
        with patch.object(documentation, "ROOT", source), patch.object(documentation, "SOURCE_DIRS", ("docs",)), patch.object(documentation, "SOURCE_FILES", ("LICENSE",)):
            selected = documentation.retain_sources(self.stage)
        self.assertEqual(set(selected), {"LICENSE", "docs/page.md"})
        self.assertEqual(json.loads((self.stage / "SOURCE.json").read_text())["files"], selected)
        import tarfile
        with tarfile.open(self.stage / "source.tar.gz", "r:gz") as archive:
            self.assertEqual(archive.extractfile("docs/page.md").read(), b"# Exact\r\n\r\nfalse 0 null\r\n")

    def test_the_compressing_writer_gives_the_bytes_of_direct_compression(self):
        chunks = [os.urandom(size) for size in (512, 10240, 1, 65536, 3)] + [b"\0" * 70000, b"text " * 999]
        direct, piped = io.BytesIO(), io.BytesIO()
        with gzip.GzipFile(fileobj=direct, mode="wb", filename="", mtime=0) as stream:
            for chunk in chunks:
                stream.write(chunk)
        with gzip.GzipFile(fileobj=piped, mode="wb", filename="", mtime=0) as stream:
            writer = documentation.CompressingWriter(stream)
            for chunk in chunks:
                writer.write(chunk)
            self.assertEqual(writer.tell(), sum(map(len, chunks)))
            writer.close()
        self.assertEqual(piped.getvalue(), direct.getvalue())

    def test_documents_scanned_in_workers_match_one_process(self):
        for n in range(70):
            self.put(f"page-{n}.html", f'<h1 id="top-{n}">Page</h1><a href="page-{(n + 1) % 70}.html#top-{(n + 1) % 70}">Next</a>'
                                        f'<p style="background: url(\'image-{n}.svg\')">x</p><svg><rect fill="url(#g{n})"/></svg>')
        self.put("page-7.html", '<meta http-equiv="refresh" content="soon">')
        self.put("page-8.html", '<p style="color: /*">x</p>')
        names = sorted(path.name for path in self.stage.glob("*.html"))
        serial = {name: documentation.scan_document(str(self.stage / name)) for name in names}
        scanned = dict(zip(names, documentation.scan_documents(self.stage, names), strict=True))
        self.assertEqual(scanned.keys(), serial.keys())
        for name in names:
            if isinstance(serial[name], BaseException):
                self.assertEqual((type(scanned[name]), str(scanned[name])), (type(serial[name]), str(serial[name])))
            else:
                self.assertEqual(scanned[name], serial[name])
        self.assertIsInstance(scanned["page-7.html"], RuntimeError)
        self.assertRegex(str(scanned["page-8.html"]), "unterminated CSS comment")
        self.assertEqual(scanned["page-1.html"].references,
                         [("page-2.html#top-2", "navigation"), ("image-1.svg", "resource"), ("#g1", "resource")])

    def test_text_without_a_css_reference_spelling_yields_none(self):
        self.assertEqual(list(documentation.css_urls("color: red; fill: #fff")), [])
        self.assertEqual(list(documentation.css_urls("background: URL(a.svg)")), ["a.svg"])
        self.assertEqual(list(documentation.css_urls("@IMPORT 'b.css';")), ["b.css"])
        for malformed, cause in [("/* no end", "comment"), ("color: 'red", "string")]:
            with self.subTest(malformed=malformed), self.assertRaisesRegex(RuntimeError, f"unterminated CSS {cause}"):
                list(documentation.css_urls(malformed))

    def test_source_archive_includes_only_approved_brand_files(self):
        source = self.root / "source"
        expected = {}
        for name in (*documentation.SOURCE_FILES,
                     *(f"assets/brand/{name}" for name in documentation.BRAND_FILES)):
            path = source / name
            path.parent.mkdir(parents=True, exist_ok=True)
            expected[name] = ("exact source bytes: " + name + "\r\n").encode()
            path.write_bytes(expected[name])
        private = source / "assets/brand/private-study.svg"
        private.write_bytes(b"private artwork, not an approved source input")
        with patch.object(documentation, "ROOT", source):
            selected = documentation.retain_sources(self.stage)
        self.assertNotIn("assets/brand/private-study.svg", selected)
        self.assertEqual(set(selected), set(expected))
        import tarfile
        with tarfile.open(self.stage / "source.tar.gz", "r:gz") as archive:
            self.assertEqual(set(archive.getnames()), set(expected))
            for name in documentation.BRAND_FILES:
                path = f"assets/brand/{name}"
                self.assertEqual(archive.extractfile(path).read(), expected[path])

    def test_scoped_api_populations_do_not_collapse_same_named_crates(self):
        self.put("index.html", '<a href="candidate/api/shared/index.html#present">Candidate</a><a href="legacy/api/shared/index.html#missing">Legacy</a>')
        self.put("candidate/api/shared/index.html", '<h1 id="present">First party</h1>')
        self.put("legacy/api/shared/index.html", '<h1>Retained dependency</h1>')
        roots = ("candidate/api/", "legacy/api/")
        upstream = {roots[0]: set(), roots[1]: {"shared"}}
        observations = []
        report = documentation.check_links(self.stage, documentation.inventory(self.stage),
                                           api_roots=roots, upstream=upstream, observe=observations.append)
        self.assertEqual(report["counts"]["upstream_unavailable"], 1)
        self.assertEqual(report["counts"]["required_failure"], 0)
        self.put("index.html", '<a href="candidate/api/shared/index.html#missing">Required</a>')
        with self.assertRaises(documentation.LinkAuditFailure):
            documentation.check_links(self.stage, documentation.inventory(self.stage),
                                      api_roots=roots, upstream=upstream)

    def test_upstream_source_cannot_waive_first_party_destination(self):
        roots = ("candidate/api/", "reference/api/")
        upstream = {roots[0]: set(), roots[1]: {"dependency"}}
        self.put("candidate/api/shared/index.html", '<h1 id="present">Candidate</h1>')
        self.put("reference/api/dependency/index.html",
                 '<a href="../../../candidate/api/shared/index.html#missing">First-party anchor</a>'
                 '<a href="../../../candidate/api/shared/absent.html">First-party page</a>'
                 '<a href="absent.html">Reference gap</a>')
        observations = []
        with self.assertRaises(documentation.LinkAuditFailure) as failed:
            documentation.check_links(self.stage, documentation.inventory(self.stage),
                                      api_roots=roots, upstream=upstream, observe=observations.append)
        self.assertEqual(failed.exception.report["counts"]["required_failure"], 2)
        self.assertEqual(failed.exception.report["counts"]["upstream_unavailable"], 1)
        self.assertTrue(all(row["source_scope"] == "upstream_reference" for row in observations))

    def test_upstream_sources_cannot_waive_manual_root_guide_or_shared_assets(self):
        roots = ("reference/api/",)
        upstream = {roots[0]: {"dependency", "withheld"}}
        self.put("guide/index.html", '<h1 id="present">Guide</h1>')
        self.put("reference/api/dependency/index.html",
                 '<a href="../../../manual/missing.html">Manual</a>'
                 '<a href="../../../index.html">Root</a>'
                 '<a href="../../../guide/index.html#missing">Guide anchor</a>'
                 '<img src="../../../shared/missing.svg">'
                 '<link rel="stylesheet" href="../../../shared/missing.css">'
                 '<a href="../unknown/index.html">Unknown API crate</a>'
                 '<a href="../withheld/index.html">Explicitly withheld upstream crate</a>'
                 '<a href="../src/withheld/lib.rs.html">Explicitly withheld upstream source</a>')
        observations = []
        with self.assertRaises(documentation.LinkAuditFailure) as failed:
            documentation.check_links(self.stage, documentation.inventory(self.stage),
                                      api_roots=roots, upstream=upstream, observe=observations.append)
        self.assertEqual(failed.exception.report["counts"]["required_failure"], 6)
        self.assertEqual(failed.exception.report["counts"]["upstream_unavailable"], 2)
        self.assertEqual(failed.exception.report["counts"]["total"], 8)
        self.assertEqual({row["target"] for row in observations if row["outcome"] == "required_failure"},
                         {"manual/missing.html", "index.html", "guide/index.html", "shared/missing.svg",
                          "shared/missing.css", "reference/api/unknown/index.html"})
        self.assertTrue(all(row["source_scope"] == "upstream_reference" for row in observations))
        self.put("manual/missing.html", "<h1>Actual manual</h1>")
        self.put("index.html", "<h1>Actual portal</h1>")
        self.put("guide/index.html", '<h1 id="missing">Actual guide anchor</h1>')
        self.put("shared/missing.svg", "<svg/>")
        self.put("shared/missing.css", "body {color: black}")
        self.put("reference/api/unknown/index.html", "<h1>Actual unknown destination</h1>")
        report = documentation.check_links(self.stage, documentation.inventory(self.stage),
                                           api_roots=roots, upstream=upstream)
        self.assertEqual(report["counts"]["verified_local"], 6)
        self.assertEqual(report["counts"]["upstream_unavailable"], 2)


    def test_upstream_navigation_gaps_cannot_hide_declared_first_party_targets(self):
        self.put("api/first_party/index.html", '<h1 id="present">Owned</h1>')
        links = ("std::future::Future", "LocalType::method", "../unselected_external/struct.Provider.html",
                 "first_party::Missing", "first%5Fparty%3A%3AMissing", "../missing_first_party/index.html",
                 "../../manual/missing.html", "../shared/missing.svg")
        self.put("api/dependency/index.html", "".join(f'<a href="{url}">Reference</a>' for url in links))
        observations = []
        with self.assertRaises(documentation.LinkAuditFailure) as failed:
            documentation.check_links(self.stage, documentation.inventory(self.stage), upstream={"dependency"},
                                      first_party={"first_party", "missing_first_party"}, observe=observations.append)
        self.assertEqual(failed.exception.report["counts"]["upstream_unavailable"], 3)
        self.assertEqual(failed.exception.report["counts"]["required_failure"], 5)
        unavailable = {row["url"] for row in observations if row["outcome"] == "upstream_unavailable"}
        self.assertEqual(unavailable, set(links[:3]))
        self.assertEqual({row["unavailable_scope"] for row in observations if "unavailable_scope" in row},
                         {"unresolved_upstream_symbol", "unselected_upstream_api_namespace"})

    def test_unselected_namespace_disclosure_requires_explicit_complete_ownership(self):
        self.put("api/dependency/index.html", '<a href="../unselected/index.html">Related</a>')
        with self.assertRaises(documentation.LinkAuditFailure):
            documentation.check_links(self.stage, documentation.inventory(self.stage), upstream={"dependency"})
        report = documentation.check_links(self.stage, documentation.inventory(self.stage),
                                           upstream={"dependency"}, first_party={"owned"})
        self.assertEqual(report["counts"]["upstream_unavailable"], 1)
        self.assertEqual(report["first_party_targets"], {"api/": ["owned"]})
        for selection in ({"wrong/": {"owned"}}, {"not/a/crate"}):
            with self.assertRaises(RuntimeError):
                documentation.check_links(self.stage, documentation.inventory(self.stage),
                                          upstream={"dependency"}, first_party=selection)

    def test_cargo_aliases_cannot_hide_missing_first_party_symbols(self):
        metadata = {"packages": [{"id": "owned-v2", "targets": [{"name": "owned_crate", "kind": ["lib"]}]}],
                    "resolve": {"nodes": [{"deps": [{"name": "renamed_owned", "pkg": "owned-v2"}]}]}}
        names = documentation.first_party_api_names(metadata, {"owned-v2"})
        self.put("api/dependency/index.html",
                 '<a href="renamed_owned::Missing">Alias</a><a href="owned_crate::Missing">Crate</a>')
        with self.assertRaises(documentation.LinkAuditFailure) as failed:
            documentation.check_links(self.stage, documentation.inventory(self.stage),
                                      upstream={"dependency"}, first_party=names)
        self.assertEqual(failed.exception.report["counts"]["required_failure"], 2)
        self.assertEqual(failed.exception.report["counts"]["upstream_unavailable"], 0)

    def test_upstream_redirects_report_the_failing_destination_owner(self):
        self.put("api/dependency/index.html", '<a href="alias.html">Manual alias</a>')
        self.put("api/dependency/alias.html", '<meta http-equiv="refresh" content="0;URL=../../manual/missing.html">')
        observations = []
        with self.assertRaises(documentation.LinkAuditFailure) as failed:
            documentation.check_links(self.stage, documentation.inventory(self.stage),
                                      upstream={"dependency"}, observe=observations.append)
        self.assertEqual(failed.exception.report["counts"]["required_failure"], 2)
        self.assertEqual(failed.exception.report["counts"]["upstream_unavailable"], 0)
        self.assertTrue(all(row["target"] == "manual/missing.html" for row in observations))

    def test_scoped_native_source_ranges_controls_and_aliases_keep_their_checks(self):
        self.put("core/api/help.html", '<a href="javascript:void(0)">Back</a><a href="alias.html#1-2">Source</a>')
        self.put("core/api/alias.html", '<meta http-equiv="refresh" content="0;URL=src/native/lib.rs.html">')
        self.put("core/api/src/native/lib.rs.html", '<span id="1">One</span><span id="2">Two</span>')
        report = documentation.check_links(self.stage, documentation.inventory(self.stage),
                                           api_roots=("core/api/",), upstream={"core/api/": set()})
        self.assertEqual(report["counts"]["rustdoc_control_unexecuted"], 1)
        self.assertEqual(report["counts"]["required_failure"], 0)

    def test_selected_sources_keep_complete_target_indexes_and_default_is_complete(self):
        self.put("index.html", '<a href="regen/alias.html#present">Native</a>')
        self.put("regen/alias.html", '<meta http-equiv="refresh" content="0;URL=target.html">')
        self.put("regen/target.html", '<h1 id="present">Native</h1><a href="absent.html">Native-owned audit</a>')
        files = documentation.inventory(self.stage)
        observations = []
        report = documentation.check_links(self.stage, files, sources={"index.html"}, observe=observations.append)
        self.assertEqual(report["source_selection"], ["index.html"])
        self.assertEqual(report["counts"]["total"], 1)
        self.assertEqual(observations[0]["target"], "regen/target.html")
        self.assertEqual(observations[0]["fragment"], "present")
        with self.assertRaises(documentation.LinkAuditFailure) as failed:
            documentation.check_links(self.stage, files)
        self.assertEqual(failed.exception.report["counts"]["total"], 3)
        self.assertNotIn("source_selection", failed.exception.report)
        with self.assertRaisesRegex(RuntimeError, "complete inventory"):
            documentation.check_links(self.stage, files, sources={"unbound.html"})

    def test_selected_sources_cannot_waive_incoming_native_anchor_resource_or_redirect(self):
        self.put("regen/target.html", '<h1 id="present">Native</h1>')
        self.put("regen/alias.html", '<meta http-equiv="refresh" content="0;URL=missing.html">')
        self.put("index.html", '<a href="regen/target.html#missing">Anchor</a>'
                 '<img src="regen/missing.svg"><a href="regen/alias.html">Alias</a>')
        observations = []
        with self.assertRaises(documentation.LinkAuditFailure) as failed:
            documentation.check_links(self.stage, documentation.inventory(self.stage),
                                      sources={"index.html"}, observe=observations.append)
        self.assertEqual(failed.exception.report["counts"]["required_failure"], 3)
        self.assertEqual({row["target"] for row in observations},
                         {"regen/target.html", "regen/missing.svg", "regen/missing.html"})

    def test_selected_upstream_source_cannot_waive_incoming_first_party_native_destination(self):
        self.put("api/dependency/index.html", '<a href="../../regen/page.html#missing">Native anchor</a>'
                 '<img src="../../regen/missing.svg"><a href="../owned/index.html">Owned API</a>')
        self.put("regen/page.html", '<h1 id="present">Native</h1>')
        with self.assertRaises(documentation.LinkAuditFailure) as failed:
            documentation.check_links(self.stage, documentation.inventory(self.stage),
                                      sources={"api/dependency/index.html"}, upstream={"dependency"},
                                      first_party={"owned"})
        self.assertEqual(failed.exception.report["counts"]["required_failure"], 3)
        self.assertEqual(failed.exception.report["counts"]["upstream_unavailable"], 0)

    def test_selected_sources_keep_native_source_range_and_css_resource_boundaries(self):
        self.put("index.html", '<a href="regen/api/src/native/lib.rs.html#1-2">Source</a>')
        self.put("regen/api/src/native/lib.rs.html", '<span id="1">One</span><span id="2">Two</span>')
        self.put("style.css", 'body {background: url("regen/image.svg#paint")}')
        self.put("regen/image.svg", '<svg><g id="paint"/></svg>')
        options = {"api_roots": ("regen/api/",), "upstream": {"regen/api/": set()},
                   "sources": {"index.html", "style.css"}}
        report = documentation.check_links(self.stage, documentation.inventory(self.stage), **options)
        self.assertEqual(report["counts"]["verified_local"], 2)
        self.put("regen/api/src/native/lib.rs.html", '<span id="1">One</span>')
        self.put("regen/image.svg", '<svg/>')
        with self.assertRaises(documentation.LinkAuditFailure) as failed:
            documentation.check_links(self.stage, documentation.inventory(self.stage), **options)
        self.assertEqual(failed.exception.report["counts"]["required_failure"], 2)

    def test_disjoint_source_audits_fit_original_stream_bound_without_losing_rows(self):
        for name in ("index.html", "regen/index.html"):
            self.put(name, '<h1 id="present">Page</h1>' + '<a href="#present">Local</a>' * 8)
        files = documentation.inventory(self.stage)
        rows = []
        complete = documentation.check_links(self.stage, files, observe=rows.append)
        sizes = {name: sum(len((json.dumps(row, ensure_ascii=False, separators=(",", ":")) + "\n").encode())
                           for row in rows if row["source"] == name) for name in files}
        limit = max(sizes.values())
        with patch.object(documentation, "MAX_LINK_LOGICAL_BYTES", limit):
            with self.assertRaisesRegex(RuntimeError, "observation stream exceeds"):
                documentation.check_links(self.stage, files, observe=documentation.JsonLines(io.BytesIO()).emit)
            streams = []
            for name in files:
                delivered = documentation.JsonLines(io.BytesIO())
                report = documentation.check_links(self.stage, files, sources={name}, observe=delivered.emit)
                self.assertEqual(delivered.records, report["counts"]["total"])
                self.assertLessEqual(delivered.bytes, limit)
                streams.append(delivered)
        self.assertEqual(sum(stream.records for stream in streams), complete["counts"]["total"])
        self.assertEqual(sum(stream.bytes for stream in streams), sum(sizes.values()))

    def test_guide_binary_prefers_explicit_selection_over_environment_and_workspace(self):
        binary = self.root / "debug" / ("regen.exe" if os.name == "nt" else "regen")
        binary.parent.mkdir()
        binary.touch()
        env = {"CARGO_TARGET_DIR": str(self.root)}
        self.assertEqual(documentation.guide_binary(None, env), str(binary))
        env["REGEN_BIN"] = str(self.root / "published")
        self.assertEqual(documentation.guide_binary(None, env), env["REGEN_BIN"])
        self.assertEqual(documentation.guide_binary(binary, env), str(binary))

    def test_api_scope_admission_rejects_ambiguity_and_unscoped_upstream(self):
        for roots in [("api/", "api/"), ("api/", "api/nested/"), ("../api/",), ("/api/",), ("api",)]:
            with self.assertRaises(RuntimeError):
                documentation.check_links(self.stage, {}, api_roots=roots, upstream={})
        with self.assertRaises(RuntimeError):
            documentation.check_links(self.stage, {}, api_roots=("core/api/",), upstream={"shared"})
        with self.assertRaises(RuntimeError):
            documentation.check_links(self.stage, {}, api_roots=("core/api/",), upstream={})


if __name__ == "__main__":
    unittest.main()
