#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Check that a built guide holds the required human pages and the agent-track entry points.

Reads a documentation output (the directory holding guide/, as scripts/documentation.py
writes it) and nothing else. Each required human page must exist, be marked as a guide page,
be linked from the guide navigation (not merely from the entry page’s body) and carry its
rendered diagram, showcase or example table. The agent entry
page must link the MCP page, the five skills and both agent index files, which must exist in
the tree; the JSON index must name only pages the tree holds, and the plain-text index must
list the same pages. No page may mention the retired licence or an earlier major line.
"""
import struct
import argparse
from html.parser import HTMLParser
import json
from pathlib import Path, PurePosixPath
import posixpath
import re
import sys
from urllib.parse import unquote, urlsplit

FORMAT = "regen.guide-page-check/1"
# id, route, what the page is for
HUMAN_PAGES = (
    ("architecture", "guide/architecture/index.html", "architecture: crates and data flow"),
    ("crates", "guide/crates/index.html", "crate-first view of internals and interfaces"),
    ("features", "guide/features/index.html", "feature sets"),
    ("commands", "guide/commands/index.html", "commands with MCP and skills"),
    ("qualification", "guide/qualification/index.html", "qualification and testing"),
    ("format-profiles", "guide/formats/index.html", "format profiles"),
    ("metrics", "guide/metrics/index.html", "metrics"),
    ("adapters", "guide/adapters/index.html", "adapters"),
    ("release", "guide/release/index.html", "release and distribution"),
    ("model", "guide/model/index.html", "model and specification example"),
    ("assurance-case", "guide/assurance-case/index.html", "conversion claim and evidence"),
    ("requirements", "guide/requirements/index.html", "satellite round trip"),
    ("start", "guide/start/index.html", "first transformation"),
    ("convert", "guide/convert/index.html", "converted file and refusal"),
    ("verify", "guide/verify/index.html", "reconstruction and comparison"),
    ("trace", "guide/trace/index.html", "coverage explorer"),
    ("report", "guide/report/index.html", "rendered routing report"),
    ("site", "guide/site/index.html", "bilingual site sources"),
    ("requirement-set", "guide/requirement-set/index.html", "lock specification"),
    ("report-mapping", "guide/report-mapping/index.html", "mapped diagnostic"),
    ("documentation", "guide/documentation/index.html", "guided story"),
    ("diagrams", "guide/diagrams/index.html", "diagram book"),
    ("glossary", "guide/glossary/index.html", "guide definitions"),
)
AGENT_ENTRY = "guide/agent/index.html"
MCP_PAGE = "guide/agent-mcp/index.html"
SKILLS = ("regen-convert", "regen-documentation", "regen-transformation-verification",
          "regen-adapter-engineering", "regen-logo-studio")
INDEX_JSON = "agent-index.json"
INDEX_TEXT = "agent-index.jsonl"
GUIDE_BADGE = r'<a class="badge group-place" [^>]*href="[^"]*#map-[^"]+"[^>]*>[^<]+</a>'
AGENT_BADGE = '<span class="badge" data-track="agent" data-icon="terminal">Agent track</span>'
DIAGRAM = (r'class="rgd-book"', r'<a class="rgd-node" [^>]+><title>[^<]+</title><[^>]+data-role="bounds"')
SHOWCASE = (r'class="regen-showcase"', r'<a [^>]*data-rgs-select="artifact:[^"]+"',
            r'<a class="rgs-edge" [^>]*aria-label="[^"]*\d+ of \d+ values',
            *(f'<div class="rgs-level" [^>]*id="doc-showcase-1~level-{stage}"'
              for stage in ("format", "convert", "reconstruct", "render", "compare", "refuse-null")))
EXAMPLES = {
    **dict.fromkeys(("start", "convert", "verify", "trace", "report"), SHOWCASE),
    **{page: (*SHOWCASE[:2], r'<a class="rgs-edge" [^>]*aria-label="[^"]*[\d,]+ of [\d,]+ typed values',
              'data-rgx-scene', *(f'id="doc-showcase-1~level-step-{i}"' for i in steps))
       for page, steps in (("model", (1, 2)), ("requirements", (1, 2, 3)))},
    "site": (r'<tr><td>de</td><td>home</td><td><code>de/home\.json</code></td>',),
    "requirement-set": (*SHOWCASE[:2], r'<h4>REQ-SET-3</h4>', r'<dt>Undeclared</dt><dd>domain, targets</dd>'),
    "report-mapping": (*SHOWCASE[:2], r'<h4>clippy::needless_return</h4>',
                       r'<dt>Reported source range</dt><dd>[^<]+</dd>'),
    "documentation": (r'<article data-rge-moment [^>]+><h\d [^>]+>[^<]+</h\d><p>[^<]+</p>',),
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
        self.navigation = []
        self.text = []
        self.meta = {}
        self._skip = 0
        self._nav = 0

    def handle_starttag(self, tag, attributes):
        if tag == "meta":
            attrs = dict(attributes)
            self.meta[attrs.get("property", attrs.get("name"))] = attrs.get("content")
        if tag == "a":
            hrefs = [value for name, value in attributes if name == "href" and value]
            self.hrefs.extend(hrefs)
            if self._nav:
                self.navigation.extend(hrefs)
        if tag == "nav" and (self._nav or ("aria-label", NAVIGATION_LABEL) in attributes):
            self._nav += 1
        if tag in {"script", "style"}:
            self._skip += 1

    def handle_endtag(self, tag):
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
    """Tree-relative target of a relative link from page, or None for external and fragment links."""
    parts = urlsplit(href)
    if parts.scheme or href.startswith(("/", "#")) or not parts.path:
        return None
    target = posixpath.normpath(posixpath.join(posixpath.dirname(page), unquote(parts.path)))
    if target.startswith("../") or target == "..":
        return None
    if parts.path.endswith("/"):
        return "index.html" if target == "." else target + "/index.html"
    return target


def check(root):
    root = Path(root)
    findings, failures = [], []

    def record(requirement, ok, detail):
        findings.append({"requirement": requirement, "outcome": "found" if ok else "missing", "detail": detail})
        if not ok:
            failures.append(f"{requirement}: {detail}")

    index_page = root / "guide/index.html"
    navigation = set()
    if index_page.is_file():
        navigation = {resolve("guide/index.html", href) for href in parse(index_page).navigation} - {None}
    record("guide entry", index_page.is_file(), "guide/index.html")
    for page_id, route, purpose in HUMAN_PAGES:
        path = root / route
        if not path.is_file():
            record(f"human page {page_id}", False, f"{route} absent ({purpose})")
            continue
        text = path.read_text(encoding="utf-8", errors="replace")
        problems = [name for name, ok in (("guide badge", re.search(GUIDE_BADGE, text)),
                                          ("rendered example", all(re.search(pattern, text) for pattern in EXAMPLES.get(page_id, DIAGRAM))),
                                          ("navigation link", route in navigation)) if not ok]
        record(f"human page {page_id}", not problems, route + (f" lacks {', '.join(problems)}" if problems else f" ({purpose})"))

    entry = root / AGENT_ENTRY
    if not entry.is_file():
        record("agent entry", False, f"{AGENT_ENTRY} absent")
        return report(root, findings, failures)
    entry_text = entry.read_text(encoding="utf-8", errors="replace")
    record("agent entry", AGENT_BADGE in entry_text, AGENT_ENTRY + ("" if AGENT_BADGE in entry_text else " lacks the agent-track badge"))
    targets = {resolve(AGENT_ENTRY, href) for href in parse(entry).hrefs} - {None}
    present = {target for target in targets if (root / target).is_file()}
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
                meta = parse(root / route).meta if (root / route).is_file() else {}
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
            if found[INDEX_TEXT]:
                entries = [json.loads(line) for line in (root / found[INDEX_TEXT]).read_text(encoding="utf-8").splitlines()]
                listed = [entry["route"] for entry in entries if entry.get("kind") == "page"]
                record("plain-text index matches", listed == routes, f"{len(listed)} page entries")
        except (ValueError, KeyError, TypeError, AttributeError) as error:
            record("agent index readable", False, str(error)[:200])

    mentions = []
    for path in sorted((root / "guide").rglob("*.html")):
        text = " ".join(parse(path).text)
        for label, pattern in FORBIDDEN:
            if pattern.search(text):
                mentions.append(f"{path.relative_to(root).as_posix()}: {label}")
    record("no retired licence or earlier major line", not mentions, f"{len(mentions)} pages" + (f": {mentions[:5]}" if mentions else ""))
    return report(root, findings, failures)


def report(root, findings, failures):
    return {"format": FORMAT, "tree": str(root), "outcome": "passed" if not failures else "failed",
            "required": len(findings), "missing": len(failures), "findings": findings}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("output", type=Path, help="a built documentation output holding guide/")
    parser.add_argument("--report", type=Path, help="also write the full JSON record to this NEW path")
    arguments = parser.parse_args()
    result = check(arguments.output)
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
