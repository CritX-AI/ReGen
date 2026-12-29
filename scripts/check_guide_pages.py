#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Check built guide routes, fragments, examples and the agent track.

Compare both axes of the source format matrix and the installed operation and MCP
tool lists with the selected regen executable. Check internal anchors on the
landing page and every guide page. For an assembly, verify the retained matrix,
measured figures and assurance projection against the bound source archive.
"""
import struct
import argparse
import hashlib
import html
from html.parser import HTMLParser
import json
import os
from pathlib import Path, PurePosixPath
import posixpath
import re
import subprocess
import sys
import tarfile
from urllib.parse import unquote, urlsplit
from xml.etree import ElementTree

import agent_index
import documentation

MATRIX = "docs/data/format-matrix.json"
FORMAT = "regen.guide-page-check/1"
# id, route, what the page is for
HUMAN_PAGES = (
    ("architecture", "guide/architecture/index.html", "architecture: crates and data flow"),
    ("crates", "guide/crates/index.html", "crate-first view of internals and interfaces"),
    ("features", "guide/features/index.html", "feature sets"),
    ("reference", "guide/reference/index.html", "command reference with MCP and skills"),
    ("decisions", "guide/decisions/index.html", "design decisions, intermediate representations and trade-offs"),
    ("qualification", "guide/qualification/index.html", "qualification, testing and ReGen’s assurance case"),
    ("format-profiles", "guide/formats/index.html", "format profiles"),
    ("metrics", "guide/metrics/index.html", "metrics"),
    ("adapters", "guide/adapters/index.html", "adapters"),
    ("integration", "guide/integration/index.html", "third-party tooling import, export and proprietary format relief"),
    ("assumptions", "guide/assumptions/index.html", "individually addressable assumptions of use"),
    ("edit-from-browser", "guide/edit-from-browser/index.html", "static and live source navigation"),
    ("model", "guide/model/index.html", "model and specification example"),
    ("assurance-cases", "guide/assurance-cases/index.html", "building and linking GSN arguments"),
    ("requirements", "guide/requirements/index.html", "set D round trip"),
    ("start", "guide/start/index.html", "first transformation"),
    ("convert", "guide/convert/index.html", "converted file and refusal"),
    ("verify", "guide/verify/index.html", "reconstruction and comparison"),
    ("trace", "guide/trace/index.html", "coverage explorer"),
    ("report", "guide/report/index.html", "rendered routing report"),
    ("site", "guide/site/index.html", "bilingual site sources"),
    ("requirement-set", "guide/requirement-set/index.html", "lock specification"),
    ("report-mapping", "guide/report-mapping/index.html", "mapped diagnostic"),
    ("deployment", "guide/deployment/index.html", "deployment transformations and multi-target projection"),
    ("deployment-audit", "guide/deployment-audit/index.html", "projection comparison, blocked stack and policy derivation"),
    ("orchestration", "guide/orchestration/index.html", "startup waves and observation check"),
    ("documentation", "guide/documentation/index.html", "guided story"),
    ("diagrams", "guide/diagrams/index.html", "drawing and exchanging diagrams"),
    ("diagram-styling", "guide/diagram-styling/index.html", "appearance and palette choices"),
    ("diagram-layouts", "guide/diagram-layouts/index.html", "interactive layout examples"),
    ("glossary", "guide/glossary/index.html", "guide definitions"),
)
AGENT_ENTRY = "guide/agent/index.html"
TUNING = "guide/workload-size/index.html"
MCP_PAGE = "guide/agent-mcp/index.html"
SKILLS = ("regen-convert", "regen-documentation", "regen-transformation-verification",
          "regen-adapter-engineering", "regen-diagrams")
INDEX_JSON = "agent-index.json"
INDEX_TEXT = "agent-index.jsonl"
AGENT_BADGE = '<span class="badge" data-track="agent" data-icon="terminal">Agent track</span>'
DIAGRAM = (r'class="rgd-(?:book|static)"', r'<(?:a|g) class="rgd-node" [^>]+>')
SHOWCASE = (r'class="regen-showcase"', r'<a [^>]*data-rgs-select="artifact:[^"]+"',
            r'<a class="rgs-edge" [^>]*aria-label="[^"]*\d+ of \d+ values',
            *(f'<div class="rgs-level" [^>]*id="doc-showcase-1~level-{stage}"'
              for stage in ("format", "convert", "reconstruct", "render", "compare", "refuse-null",
                            "prepare-pod", "nixos-options", "podman-quadlet")))
DEPLOYMENT = (*SHOWCASE[:2], r'<a class="rgs-edge" [^>]*aria-label="[^"]*\d+ of \d+ requirements',
              *(f'id="doc-showcase-1~level-{stage}"' for stage in
                ("k8s-manifest", "podman-quadlet", "reconstruct", "service-table", "cell-policy",
                 "release-inventory", "surgical-edit", "refuse-unpinned", "render")),
              'showcase/deployment-review/report.html')
EXAMPLES = {
    **dict.fromkeys(("start", "convert", "verify"), SHOWCASE),
    "trace": (*SHOWCASE[:2], 'data-rgx-scene', 'showcase/value-trace/table.txt',
              *(f'id="doc-showcase-1~level-{stage}"' for stage in ("step-1", "step-2", "render"))),
    **{page: (*SHOWCASE[:2], r'<a class="rgs-edge" [^>]*aria-label="[^"]*[\d,]+ of [\d,]+ typed values',
              'data-rgx-scene', *(f'id="doc-showcase-1~level-step-{i}"' for i in steps))
       for page, steps in (("model", (1, 2)), ("requirements", (1, 2, 3)))},
    "reference": (*DIAGRAM, 'id="run-regen-commands-mcp-tools-and-skills"', 'id="commands"', 'id="exit-codes"',
                  'id="ask-the-build-what-it-offers"', 'id="give-an-agent-the-tools"',
                  'id="work-with-local-files"', 'id="hand-evidence-to-a-reviewer"',
                  'id="doc-diagram-1-view-operations-node-convert"', 'id="doc-diagram-1-view-skills-node-conv"',
                  'id="doc-diagram-1-view-skills-node-diagrams"'),
    "site": ('id="build-a-site-from-json-and-a-template"', r'<tr><td>de</td><td>home</td><td><code>de/home\.json</code></td>'),
    "report": (*DEPLOYMENT, 'id="build-a-one-file-report"'),
    "assumptions": tuple(f'id="ID-RG-AoU-{i}" href="#ID-RG-AoU-{i}">RG-AoU-{i}</a>' for i in range(1, 7)),
    "edit-from-browser": ('id="prepare-a-static-site"', 'id="prepare-a-live-guide"',
                          'id="attach-and-pair"', 'id="disconnect"'),
    "requirement-set": (*SHOWCASE[:2], r'<h4>REQ-SET-3</h4>', r'<dt>Undeclared</dt><dd>domain, targets</dd>'),
    "report-mapping": (*SHOWCASE[:2], r'<h4>clippy::needless_return</h4>',
                       r'<dt>Reported source range</dt><dd>[^<]+</dd>'),
    "deployment": (*DEPLOYMENT, 'id="from-legacy-ansible-to-multi-target-deployment"'),
    "deployment-audit": (*DIAGRAM, 'id="derive-deterministic-critx-cert-policies"',
                         'id="compare-a-launch"', 'id="review-a-stack"'),
    "orchestration": (*DIAGRAM, 'id="read-the-dependencies"', 'id="check-the-observations"'),
    "documentation": (r'<article data-rge-moment [^>]+><h\d [^>]+>[^<]+</h\d><p>[^<]+</p>',),
    "integration": (*DIAGRAM, 'id="choose-an-integration-seam"', 'id="build-an-import-and-export-pipeline"',
                    'id="relieve-proprietary-format-lock-in"', 'id="adopt-regen-step-by-step"'),
    "decisions": ("json_toml_null", r"<th>Decision</th><th>Gives you</th><th>Costs you</th>",
                  'id="bound-the-work-per-view"', 'id="intermediate-representations"',
                  'id="compare-two-conversions-of-the-same-table"',
                  r'<code>/links/parent/TEMP\.1/TEMP\.2</code>', '<code>records_identifier</code>',
                  'id="build-time-and-executable-size"'),
    "qualification": (*DIAGRAM, 'id="read-the-assurance-case"', 'id="doc-diagram-1-view-regen-v4-node-Sn3"'),
    "assurance-cases": (*DIAGRAM, 'id="argue-a-case"', 'id="follow-a-claim-into-another-case"'),
    "diagrams": (*DIAGRAM, 'id="write-a-book"',
                 *(rf'<a\s+id="{section}"\s+href="\.\./{slug}/index\.html#{section}"' for slug, section in (
                     ("diagram-layouts", "choose-a-layout"), ("diagram-styling", "set-the-appearance-and-colors"),
                     ("diagram-styling", "read-the-colors"), ("assurance-cases", "argue-a-case"),
                     ("assurance-cases", "follow-a-claim-into-another-case")))),
    "diagram-layouts": (*DIAGRAM, 'id="choose-a-layout"'),
    "diagram-styling": (*DIAGRAM, 'id="diagram-styling"', 'id="set-the-appearance-and-colors"', 'id="read-the-colors"',
                        'class="rgd-color-key"'),
    "glossary": (r'data-regen-term-entry="coverage"[^>]*><dt><dfn>[Cc]overage</dfn></dt>\s*<dd>\s*'
                 r'<p class="regen-glossary-definition">[^<]+</p>',),
}
# The guide navigation: the page template's <nav aria-label="Documentation"> with its nav-* lists.
NAVIGATION_LABEL = "Documentation"
FORBIDDEN = (("WTFPL", re.compile(r"WTFPL", re.IGNORECASE)),
             ("an earlier major line", re.compile(r"\bReGen\s+1(?:\.\d+|\.x)?\b|\b1\.x\b")))


class Links(HTMLParser):
    """Every link of a page, the links inside its guide navigation, and its visible text."""

    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.hrefs = []
        self.images = []
        self.figure_errors = set()
        self._svg_link = False
        self._embedded = False
        self.anchors = set()
        self.navigation = []
        self.agent_navigation = []
        self._agent_depth = 0
        self.text = []
        self.meta = {}
        self.missing_targets = []
        self._skip = 0
        self._nav = 0

    def handle_starttag(self, tag, attributes):
        self.anchors.update(value for name, value in attributes
                            if value and (name == "id" or (tag == "a" and name == "name")))
        if tag == "span":
            self.missing_targets.extend(value for name, value in attributes if name == "data-regen-missing")
        if tag == "figure" and ("class", "guide-svg-embed") in attributes:
            self._embedded = True
        if self._embedded and tag in {"image", "foreignobject", "script"}:
            self.figure_errors.add(f"unexpected {tag} in inline figure")
        if self._svg_link and (tag == "img" or self._embedded):
            self.figure_errors.add("figure opens a raw SVG")
        if tag in {"img", "image"}:
            self.images.extend(value for name, value in attributes if name in {"src", "href", "xlink:href"} and value)
        if tag == "meta":
            attrs = dict(attributes)
            self.meta[attrs.get("property", attrs.get("name"))] = attrs.get("content")
        if tag == "a":
            hrefs = [value for name, value in attributes if name == "href" and value]
            self.hrefs.extend(hrefs)
            self._svg_link = any(urlsplit(url).path.lower().endswith(".svg") for url in hrefs)
            if self._nav:
                self.navigation.extend(hrefs)
                if self._agent_depth:
                    self.agent_navigation.extend(hrefs)
        if tag == "details" and self._nav and (self._agent_depth or ("class", "guide-agents") in attributes):
            self._agent_depth += 1
        if tag == "nav" and (self._nav or ("aria-label", NAVIGATION_LABEL) in attributes):
            self._nav += 1
        if tag in {"script", "style"}:
            self._skip += 1

    def handle_endtag(self, tag):
        if tag == "a":
            self._svg_link = False
        if tag == "figure":
            self._embedded = False
        if tag == "details" and self._agent_depth:
            self._agent_depth -= 1
        if tag == "nav" and self._nav:
            self._nav -= 1
        if tag in {"script", "style"} and self._skip:
            self._skip -= 1

    def handle_data(self, data):
        if not self._skip:
            self.text.append(data)


def parse(path):
    parser = Links()
    parser.feed(path.read_text(encoding="utf-8", errors="replace"))
    parser.close()
    return parser


def resolve(page, href):
    """Return a local route relative to the build root, including directory indexes."""
    parts = urlsplit(href.strip())
    if parts.scheme or parts.netloc:
        return None
    if not parts.path:
        return page
    path = unquote(parts.path)
    base = "" if path.startswith("/") else posixpath.dirname(page)
    target = posixpath.normpath(posixpath.join(base, path.lstrip("/")))
    if path.endswith("/") or posixpath.basename(path) in (".", ".."):
        return "index.html" if target == "." else target + "/index.html"
    return target


def check_links(root, documents, record):
    """Resolve each anchor against the destination document, including same-page links."""
    problems = []
    count = 0
    destinations = dict(documents)
    for page, doc in documents.items():
        for href in doc.hrefs:
            target = resolve(page, href)
            if target is None:
                continue
            count += 1
            if (target.startswith("../") or target == ".." or "\x00" in target or "\\" in target
                    or not (root / target).is_file()):
                problems.append(f"{page} -> {href} (missing file)")
                continue
            fragment = unquote(urlsplit(href.strip()).fragment)
            if fragment:
                if target not in destinations:
                    destinations[target] = parse(root / target)
                if fragment not in destinations[target].anchors:
                    problems.append(f"{page} -> {href} (missing fragment)")
    record("internal links and fragments", not problems,
           f"{count} local links, {len(problems)} unresolved" + ("; " + "; ".join(problems[:12]) if problems else ""))


def check_illustrations(root, documents, record):
    """Check displayed illustrations, not social previews or explicit bitmap downloads."""
    problems = []
    checked = set()
    base = root.resolve()
    for page, doc in documents.items():
        problems.extend(f"{page}: {issue}" for issue in sorted(doc.figure_errors))
        for src in doc.images:
            target = resolve(page, src)
            if target is None:
                if src.lower().startswith(('data:image/png', 'data:image/jpeg', 'data:image/webp')):
                    problems.append(f"{page}: embedded bitmap")
                continue
            if target in checked:
                continue
            checked.add(target)
            if target.startswith('../') or '\\' in target or '\x00' in target:
                problems.append(f"{page}: invalid image path")
                continue
            path = root / target
            if not path.resolve().is_relative_to(base) or not path.is_file():
                problems.append(f"{page}: missing {target}")
                continue
            diagram = '/assets/readme/' in target or '/examples/diagrams/' in target
            if path.suffix.lower() != '.svg':
                if diagram or path.with_suffix('.svg').is_file():
                    problems.append(f"{page}: use the SVG for {target}")
                continue
            if diagram:
                try:
                    svg = ElementTree.parse(path).getroot()
                except ElementTree.ParseError:
                    problems.append(f"{page}: malformed SVG in {target}")
                    continue
                if (svg.tag != '{http://www.w3.org/2000/svg}svg'
                        or any(e.tag.rsplit('}', 1)[-1] in {'image', 'foreignObject'} for e in svg.iter())):
                    problems.append(f"{page}: expected native vector geometry in {target}")
    record("vector illustrations", not problems, "; ".join(problems[:12]) or f"{len(checked)} local images")


def check_matrix(matrix, capabilities, record):
    off_axis = {"yaml-frontmatter", "toml-frontmatter", "binder"}
    names = [row["name"] for row in capabilities["formats"] if row["name"] not in off_axis]
    expected = set(names)
    rows, columns, cells = matrix["rows"]["items"], matrix["columns"]["items"], matrix["cells"]
    problems = []
    if not names or len(names) != len(expected):
        problems.append(f"expected distinct advertised formats, got {len(expected)} in {len(names)} entries")
    for label, items in (("rows", rows), ("columns", columns), ("cells", cells)):
        if len(items) != len(expected) or set(items) != expected:
            problems.append(f"{label}: {len(items)} entries, missing {sorted(expected - set(items))}, "
                            f"unexpected {sorted(set(items) - expected)}")
    groups = {
        "General data": ["json", "yaml", "toml"],
        "Records": ["jsonl", "csv", "tsv"],
        "Markup": ["commonmark", "asciidoc", "rst", "html", "xhtml", "xml"],
        "SQL dumps": ["sql-pg", "sql-sqlite"],
        "Requirements": ["reqif", "rst-needs", "needs-json", "sysml", "sysml-json"],
        "Deployment": ["compose", "k8s", "pod", "nixos", "quadlet", "ansible", "terraform", "puppet", "chef", "salt"],
        "CritX Foundation": ["inventory", "packet", "plan", "policy", "test-discovery",
                             "assurance-case", "examination", "record", "add-bundle"],
    }
    sizes = [[group, len(members)] for group, members in groups.items()]
    if (rows != columns or rows != [name for members in groups.values() for name in members]
            or any(matrix[axis].get("groups") != sizes for axis in ("rows", "columns"))):
        problems.append("expected the declared profile groups in the same order on both axes")
    requirements = groups["Requirements"]
    routes = {(r["from"], r["to"]): "C" for r in capabilities.get("chains", [])}
    for r in capabilities.get("conversions", []):
        if r["from"] != r["to"]:
            routes[r["from"], r["to"]] = "D"
        elif r["mode"] == "same-profile":
            routes[r["from"], r["to"]] = "N"
    for name, row in cells.items():
        if not isinstance(row, str) or len(row) != len(columns) or set(row) - matrix["symbols"].keys():
            problems.append(f"{name}: expected {len(columns)} declared cell symbols")
        elif routes and row != "".join(routes.get((name, target), "-") for target in columns):
            problems.append(f"{name}: matrix row differs from the checked routes")
        elif name in requirements and any(mark == "-" and target in requirements for target, mark in zip(columns, row)):
            problems.append(f"{name}: incomplete requirements routes")
    record("format matrix matches capabilities", not problems,
           "; ".join(problems) or f"{len(rows)} sources and {len(columns)} targets")


def check_operations(index, capabilities, record):
    expected = agent_index.operations(capabilities)
    actual = index.get("operations", [])
    by_id = {op["id"]: op for op in actual}
    wanted = {op["id"]: op for op in expected}
    changed = sorted(key for key in by_id.keys() | wanted.keys() if by_id.get(key) != wanted.get(key))
    record("agent operations match capabilities", not changed and len(by_id) == len(actual) == len(expected),
           f"{len(actual)} operations, differences {changed}")
    tools = [tool["name"] for tool in index.get("mcp", {}).get("tools", [])]
    required = {op["mcp"] for op in capabilities["operations"] if op.get("mcp")}
    record("agent MCP tools match capabilities", len(tools) == len(required) and set(tools) == required,
           f"{len(tools)} tools, missing {sorted(required - set(tools))}, unexpected {sorted(set(tools) - required)}")


PROJECTS = {
    "requirements": ("transformations/inputs/requirements/projects/set-d",),
    "model": ("transformations/inputs/requirements/projects/set-c",),
    "formats": tuple("transformations/showcases/" + name for name in ("csv", "xml", "html")),
    "report-mapping": ("report-mapping",),
    "requirement-set": ("specification",),
    **dict.fromkeys(("start", "convert", "verify"), ("document-engine",)),
    "trace": ("documentation/showcase/value-trace",),
    **dict.fromkeys(("deployment", "report"), ("deployment-review",)),
}


def figure_mismatches(page, model, identity):
    """Compare each measured relation with its own rendered edge and detail panel."""
    for i, relation in enumerate(r for r in model["relations"] if r.get("check")):
        check = relation["check"]
        anchor = re.escape(identity) + "~relation-" + str(i)
        panel = re.search(r'<section class="rgs-record" [^>]*id="' + anchor + r'"[^>]*>(.*?)</section>', page, re.S)
        if not panel:
            yield f"missing detail for {relation['label']}"
            continue
        pairs = [(html.unescape(label), html.unescape(value)) for label, value in
                 re.findall(r"<dt>([^<]*)</dt><dd>([^<]*)</dd>", panel[1])]
        for field in [*check.get("facts", ()), *(f for group in check.get("groups", ()) for f in group["fields"])]:
            if (field["label"], str(field["value"])) not in pairs:
                yield f"{relation['label']}: {field['label']} should be {field['value']}"
        for field in check.get("counts", ()):
            value = f"{field['value']:,}" + (f" ({field['outcome'].capitalize()})" if field.get("outcome") else "")
            if (field["title"], value) not in pairs:
                yield f"{relation['label']}: {field['title']} should be {value}"
        if measure := check.get("measure"):
            expected = f"{measure['covered']:,} of {measure['total']:,} {measure['unit']}"
            edge = re.search(r'<a class="rgs-edge" href="#' + anchor + r'"[^>]*aria-label="([^"]+)"', page)
            if not edge or expected not in html.unescape(edge[1]):
                yield f"{relation['label']}: expected {expected}"


def check_figures(root, record):
    paths = {case: (f"examples/documentation/showcase/{case}.json" if case in ("document-engine", "deployment-review")
                    else f"examples/{case}/showcase.json") for cases in PROJECTS.values() for case in cases}
    paths.update(case="assurance-case.json", book="docs/data/diagram-data.json", matrix=MATRIX)
    inventory = json.loads((root / "SOURCE.json").read_bytes())["files"]
    models = {}
    with tarfile.open(root / "source.tar.gz", "r|gz") as archive:
        for member in archive:
            if member.name in paths.values():
                pin = inventory[member.name]
                if not member.isfile() or not 0 <= member.size == pin["bytes"] <= 64 * 1024 * 1024:
                    raise ValueError(f"{member.name}: invalid model length")
                raw = archive.extractfile(member).read(member.size)
                if hashlib.sha256(raw).hexdigest() != pin["sha256"]:
                    raise ValueError(f"{member.name}: retained model differs from its binding")
                models[member.name] = json.loads(raw)
    record("retained format matrix", models[MATRIX] == json.loads((documentation.ROOT / MATRIX).read_bytes()), MATRIX)
    qualification = (root / "guide/qualification/index.html").read_text(encoding="utf-8")
    expected = {node["id"] for node in models[paths["case"]]["nodes"]}
    rendered = set()
    for view in models[paths["book"]]["views"]:
        for node in view["nodes"]:
            if f'id="doc-diagram-1-view-{view["id"]}-node-{node["id"]}"' not in qualification:
                raise ValueError(f'{view["id"]}: missing assurance node {node["id"]}')
            rendered.add(node["id"])
    record("assurance case", expected == rendered, f"{len(rendered)} distinct nodes in the rendered views")
    for slug, cases in PROJECTS.items():
        page = (root / "guide" / slug / "index.html").read_text(encoding="utf-8")
        sections = re.findall(r'<section class="regen-showcase" [^>]*id="([^"]+)" aria-label="([^"]+)"', page)
        problems = []
        if len(sections) != len(cases):
            problems.append(f"expected {len(cases)} figures, found {len(sections)}")
        for case, (identity, title) in zip(cases, sections):
            model = models[paths[case]]
            if case in ("document-engine", "deployment-review"):
                model = model["model"]
            if html.unescape(title) != model["title"]:
                problems.append(f"expected {model['title']}")
            problems.extend(figure_mismatches(page, model, identity))
        record(f"measured figures on {slug}", not problems, "; ".join(problems) or f"{len(cases)} verified")


def check(root, capabilities=None):
    root = Path(root)
    findings, failures = [], []

    def record(requirement, ok, detail):
        findings.append({"requirement": requirement, "outcome": "found" if ok else "missing", "detail": detail})
        if not ok:
            failures.append(f"{requirement}: {detail}")

    if capabilities is None:
        binary = documentation.guide_binary(None, os.environ)
        capabilities = agent_index.capabilities_of(binary)
    try:
        check_matrix(json.loads((documentation.ROOT / MATRIX).read_bytes()), capabilities, record)
    except (OSError, ValueError, KeyError, TypeError, AttributeError) as error:
        record("format matrix matches capabilities", False, str(error)[:200])

    mentions = []
    documents = {}
    pages = set((root / "guide").rglob("*.html"))
    if (root / "index.html").is_file():
        pages.add(root / "index.html")
    for page in sorted(pages, key=lambda p: p.parts):
        document = parse(page)
        documents[page.relative_to(root).as_posix()] = document
        text = " ".join(document.text)
        for label, pattern in FORBIDDEN:
            if pattern.search(text):
                mentions.append(f"{page.relative_to(root).as_posix()}: {label}")
        for target in document.missing_targets:
            record("complete guide", False, f"{page.relative_to(root).as_posix()}: supply {target}")
    check_links(root, documents, record)
    check_illustrations(root, documents, record)
    home = "guide/index.html"
    index_page = root / home
    index_links = documents.get(home, Links())
    navigation = [resolve(home, href) for href in index_links.navigation]
    agent_navigation = {resolve(home, href) for href in index_links.agent_navigation}
    record("guide entry", index_page.is_file(), home)
    record("retired release route", "guide/release/index.html" not in navigation
           and not (root / "guide/release/index.html").exists(), "keep the historical notes off the reading route")
    record("merged assurance case", "guide/assurance-case/index.html" not in navigation
           and not (root / "guide/assurance-case/index.html").exists(),
           "keep ReGen’s assurance case in Qualification and testing, not on a separate route")
    record("one command reference", navigation.count("guide/reference/index.html") == 1
           and "guide/commands/index.html" not in navigation and not (root / "guide/commands/index.html").exists(),
           "list the command reference once and keep the former commands page off the reading route")
    record("merged intermediate representations",
           "guide/intermediate-representations/index.html" not in navigation
           and not (root / "guide/intermediate-representations/index.html").exists(),
           "keep intermediate representations and chain transformations in Design decisions and trade-offs")
    tuning = root / TUNING
    article = tuning.read_text(encoding="utf-8") if tuning.is_file() else ""
    record("size limits in agent navigation",
           navigation.count(TUNING) == 1 and TUNING in agent_navigation
           and AGENT_BADGE in article and re.search(r'<h1\b[^>]*>Tuning size limits</h1>', article)
           and all(f'id="{target}"' in article for target in
                   ("choose-what-to-retain-during-conversion", "size-a-conversion", "size-a-site-build")),
           f"{TUNING}: Tuning size limits in the agent disclosure, with current and original section anchors")
    for page_id, route, purpose in HUMAN_PAGES:
        path = root / route
        if not path.is_file():
            record(f"human page {page_id}", False, f"{route} absent ({purpose})")
            continue
        text = path.read_text(encoding="utf-8", errors="replace")
        problems = [name for name, ok in (("page tools", documentation.page_tools_match(text)),
                                          ("rendered example", all(re.search(pattern, text) for pattern in EXAMPLES.get(page_id, DIAGRAM))),
                                          ("navigation link", navigation.count(route) == 1 and route not in agent_navigation)) if not ok]
        if page_id == "diagram-layouts" and text.count('class="rgd-book"') < 24:
            problems.append("24 layout previews")
        record(f"human page {page_id}", not problems, route + (f" lacks {', '.join(problems)}" if problems else f" ({purpose})"))

    entry = root / AGENT_ENTRY
    if not entry.is_file():
        record("agent entry", False, f"{AGENT_ENTRY} absent")
        return report(root, findings, failures)
    entry_text = entry.read_text(encoding="utf-8", errors="replace")
    record("agent entry", AGENT_BADGE in entry_text, AGENT_ENTRY + ("" if AGENT_BADGE in entry_text else " lacks the agent-track badge"))
    targets = {resolve(AGENT_ENTRY, href) for href in documents[AGENT_ENTRY].hrefs} - {None}
    present = {target for target in targets if not target.startswith("../") and (root / target).is_file()}
    record("agent entry links MCP", MCP_PAGE in present, MCP_PAGE)
    for skill in SKILLS:
        linked = sorted(target for target in present if re.search(rf"(^|/){re.escape(skill)}/SKILL\.md(\.txt)?$", target))
        record(f"agent entry links skill {skill}", bool(linked), linked[0] if linked else f"no existing link to {skill}/SKILL.md")
    found = {}
    for name in (INDEX_JSON, INDEX_TEXT):
        linked = sorted(target for target in present if PurePosixPath(target).name in {name, name + ".txt"})
        found[name] = linked[0] if linked else None
        record(f"agent entry links {name}", bool(linked), linked[0] if linked else f"no existing link to {name}")
    if found[INDEX_JSON]:
        try:
            index = json.loads((root / found[INDEX_JSON]).read_text(encoding="utf-8"))
            ok = index.get("format") == "regen.agent-index/1"
            routes = [page["route"] for page in index.get("pages", [])]
            absent = [route for route in routes if not (root / route).is_file()]
            record("agent index format", ok, index.get("format", "no format"))
            record("size limits in agent index", [p.get("track") for p in index["pages"] if p["route"] == TUNING] == ["agent"], TUNING)
            record("agent index pages exist", bool(routes) and not absent,
                   f"{len(routes) - len(absent)} of {len(routes)} page routes present" + (f"; absent: {absent[:5]}" if absent else ""))
            image = "guide/assets/newbrand/social-preview.png"
            png = root / image
            header = b""
            if png.is_file():
                with png.open("rb") as stream:
                    header = stream.read(24)
            record("social image", header == b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR" + struct.pack(">II", 1200, 630), image)
            issues = []
            descriptions = set()
            for route in ["index.html", *routes]:
                meta = documents[route].meta if route in documents else {}
                description = meta.get("description", "").strip()
                if not (description and description not in descriptions and not description.endswith((":", "…"))
                        and meta.get("twitter:description") == description and meta.get("twitter:title") == meta.get("og:title")
                        and meta.get("og:site_name") == "ReGen" and meta.get("twitter:card") == "summary_large_image"
                        and meta.get("og:image:width") == "1200" and meta.get("og:image:height") == "630"
                        and meta.get("og:description") == meta.get("description")
                        and all(meta.get(key) for key in ("og:type", "og:title", "og:description", "og:image:alt"))
                        and (resolve(route, meta.get("og:image", "")) == image
                             or urlsplit(meta.get("og:image", "")).path.endswith("/" + image))
                        and (meta.get("og:url") == "index.html"
                             or urlsplit(meta.get("og:url", "")).path.endswith("/" + route.removesuffix("index.html")))):
                    issues.append(route)
                descriptions.add(description)
            record("social cards", not issues, ", ".join(issues) or f"{len(routes) + 1} pages")
            record("agent index lists operations, tools, skills, schemas",
                   all(index.get(key) for key in ("operations", "skills", "schemas")) and bool(index.get("mcp", {}).get("tools")),
                   ", ".join(f"{key} {len(index.get(key, []))}" for key in ("operations", "skills", "schemas"))
                   + f", tools {len(index.get('mcp', {}).get('tools', []))}")
            check_operations(index, capabilities, record)
            expected = sorted((name, f"skills/{name}/SKILL.md") for name in SKILLS)
            packaged = sorted((skill["name"], skill["path"]) for skill in index.get("skills", []))
            record("agent index lists portable skills", packaged == expected, str(packaged))
            if found[INDEX_TEXT]:
                entries = [json.loads(line) for line in (root / found[INDEX_TEXT]).read_text(encoding="utf-8").splitlines()]
                listed = [entry["route"] for entry in entries if entry.get("kind") == "page"]
                skills = sorted((e["name"], e["path"]) for e in entries if e.get("kind") == "skill")
                record("plain-text index matches", listed == routes and skills == packaged,
                       f"{len(listed)} page entries, {len(skills)} skills")
        except (ValueError, KeyError, TypeError, AttributeError) as error:
            record("agent index readable", False, str(error)[:200])

    record("no retired licence or earlier major line", not mentions, f"{len(mentions)} pages" + (f": {mentions[:5]}" if mentions else ""))
    if (root / "ASSEMBLY.json").is_file():
        try:
            check_figures(root, record)
        except (OSError, KeyError, ValueError, tarfile.TarError) as error:
            record("measured figures", False, str(error))
    return report(root, findings, failures)


def report(root, findings, failures):
    return {"format": FORMAT, "tree": str(root), "outcome": "passed" if not failures else "failed",
            "required": len(findings), "missing": len(failures), "findings": findings}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("output", nargs="?", type=Path, default=documentation.DEFAULT_GUIDE_OUTPUT,
                        help="built documentation containing guide/ (default: target/guide)")
    parser.add_argument("--regen", type=Path, help="executable for capabilities, otherwise REGEN_BIN or the workspace build")
    parser.add_argument("--report", type=Path, help="also write the full JSON record to this NEW path")
    arguments = parser.parse_args()
    try:
        binary = documentation.guide_binary(arguments.regen, os.environ)
        capabilities = agent_index.capabilities_of(binary)
        result = check(arguments.output, capabilities)
    except (OSError, RuntimeError, ValueError, subprocess.TimeoutExpired) as error:
        sys.exit(f"guide page check failed: {error}")
    if arguments.report:
        with arguments.report.open("x", encoding="utf-8") as stream:
            json.dump(result, stream, indent=2)
            stream.write("\n")
    for finding in result["findings"]:
        if finding["outcome"] != "found":
            print(f"MISSING {finding['requirement']}: {finding['detail']}")
    print(f"guide page check: {result['required'] - result['missing']} of {result['required']} found; {result['outcome']}")
    return 0 if result["outcome"] == "passed" else 1


if __name__ == "__main__":
    sys.exit(main())
