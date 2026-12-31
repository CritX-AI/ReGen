#!/usr/bin/env python3
"""Exercise a diagram-enabled native CLI against every authored teaching book.

No build, browser, dependency installation, or publication is performed. Generated
products live in one temporary tree; stdout records only observed byte bindings and
finite consumer assertions, not a claim of visual or assistive-tech qualification.
"""
import argparse
import base64
from collections import Counter
from copy import deepcopy
import hashlib
from html.parser import HTMLParser
import json
import math
from pathlib import Path
import re
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
DIAGRAM_FONT_FILES = (
    "space-grotesk-variable.woff2", "exo-2-variable.woff2", "exo-2-italic-variable.woff2",
)
DIAGRAM_EXAMPLES = tuple("examples/diagrams/" + name + ".json" for name in (
    "graph/architecture", "graph/flowchart", "graph/state-machine", "graph/tree",
    "graph/high-level", "graph/data-flow", "graph/dependency-graph", "graph/assurance-case",
    "structured/kanban", "structured/deployment", "structured/uml-class",
    "structured/database-schema", "spatial/architecture-delta", "spatial/loop",
    "spatial/exploded-axonometric", "graph/assurance-case-complete", "graph/publication-ids",
    "graph/sequence", "structured/steps", "structured/layer-stack", "structured/packet-structure",
    "structured/requirement-traceability", "spatial/schedule-network", "spatial/sankey",
    "spatial/timing-diagram", "graph/fault-tree", "palette-mappings",
))


MAX_JSON = 16 * 1024 * 1024


def decode_json(data):
    if len(data) > MAX_JSON:
        raise RuntimeError("packet JSON size cap exceeded")
    def unique(pairs):
        value = {}
        for key, item in pairs:
            if key in value:
                raise RuntimeError("duplicate JSON key")
            value[key] = item
        return value
    def constant(value):
        raise RuntimeError("non-finite JSON value")
    try:
        return json.loads(data.decode("utf-8"), object_pairs_hook=unique, parse_constant=constant)
    except (ValueError, UnicodeError, RecursionError) as error:
        raise RuntimeError("invalid packet JSON") from error


def digest(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()

KINDS = frozenset(("architecture", "flowchart", "state_machine", "tree", "high_level",
                   "data_flow", "kanban", "deployment", "dependency_graph", "uml_class",
                   "database_schema", "architecture_delta", "loop", "exploded_axonometric",
                   "assurance_case", "sequence", "steps", "layer_stack", "packet_structure",
                   "requirement_traceability", "schedule_network", "sankey", "timing_diagram", "fault_tree"))
PRODUCTS = frozenset(("index.html", "diagram-data.json", "regen-diagram.json"))


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def binding(raw):
    return {"bytes": len(raw), "sha256": hashlib.sha256(raw).hexdigest()}


class Element:
    def __init__(self, tag, attrs, parent):
        self.tag, self.attrs, self.parent = tag, dict(attrs), parent
        self.text = ""

    def within(self, ancestor):
        current = self
        while current is not None:
            if current is ancestor:
                return True
            current = current.parent
        return False

    def view(self):
        current = self
        while current is not None:
            if "data-rgd-view" in current.attrs:
                return current.attrs["data-rgd-view"]
            current = current.parent
        return None


class Document(HTMLParser):
    VOID = frozenset(("area", "base", "br", "col", "embed", "hr", "img", "input",
                      "link", "meta", "param", "source", "track", "wbr"))

    def __init__(self, raw):
        super().__init__(convert_charrefs=True)
        self.stack, self.elements, self.ids = [], [], {}
        self.feed(raw.decode("utf-8"))
        self.close()
        require(not self.stack, "HTML has unclosed elements")

    def handle_starttag(self, tag, attrs):
        node = Element(tag, attrs, self.stack[-1] if self.stack else None)
        self.elements.append(node)
        identity = node.attrs.get("id")
        if identity is not None:
            require(identity and identity not in self.ids, "duplicate or empty DOM id")
            self.ids[identity] = node
        if tag not in self.VOID:
            self.stack.append(node)

    def handle_startendtag(self, tag, attrs):
        self.handle_starttag(tag, attrs)
        if tag not in self.VOID:
            self.handle_endtag(tag)

    def handle_endtag(self, tag):
        if tag not in self.VOID:
            require(self.stack and self.stack[-1].tag == tag, f"invalid HTML/SVG nesting at {tag}")
            self.stack.pop()

    def handle_data(self, data):
        if self.stack and self.stack[-1].tag in {"p", "title", "desc", "style", "script"}:
            self.stack[-1].text += data


def check_dom(raw, book, selected):
    dom = Document(raw)
    sections = {e.attrs["data-rgd-view"]: e for e in dom.elements if "data-rgd-view" in e.attrs}
    require(len(sections) == len(book["views"]), "missing or duplicate static views")
    roots = [e for e in dom.elements if "data-rgd" in e.attrs]
    require(len(roots) == 1 and roots[0].attrs.get("data-rgd-initial") == selected,
            "selected view differs from the actual document")
    description = dom.ids.get(roots[0].attrs.get("aria-describedby"))
    require(description and description.parent is roots[0] and description.text == book["description"]
            and description.attrs.get("class") == "rgd-description", "missing accessible book description")
    case_book = all(view["layout"]["kind"] == "assurance_case" for view in book["views"])
    outlines = [e for e in dom.elements if e.attrs.get("class") == "rgd-case-outline"]
    keys = [e for e in dom.elements if e.attrs.get("class") == "rgd-case-key"]
    require(len(outlines) == len(keys) == int(case_book),
            "only an assurance-case book has an argument outline and a presentation key")
    for element in dom.elements:
        href = element.attrs.get("href", "")
        if href.startswith("#"):
            require(href[1:] in dom.ids, f"unresolved fragment {href}")
        if "aria-labelledby" in element.attrs:
            require(all(target in dom.ids for target in element.attrs["aria-labelledby"].split()),
                    "unresolved accessible label")
    for view in book["views"]:
        section = sections.get(view["id"])
        require(section is not None and "hidden" not in section.attrs, "no-JS view is missing or hidden")
        prefix = f'{book["id"]}-view-{view["id"]}'
        require(dom.ids.get(prefix) is section, "view fragment identity is not scoped to its book")
        drawn = [e for e in dom.elements if e.tag == "svg" and e.within(section)]
        # Role-key swatches and nested icons are decorative, not diagram arrangements.
        keys = [e for e in dom.elements if e.attrs.get("class") == "rgd-role-key" and e.within(section)]
        svgs = [e for e in drawn if not any(e.within(key) for key in keys)
                and not any(other is not e and e.within(other) for other in drawn)]
        require(all(e.attrs.get("aria-hidden") == "true" for e in drawn if e not in svgs),
                f"decorative icon is exposed to assistive technology in view {view['id']}")
        require(svgs and [e.attrs.get("data-rgd-arrangement") for e in svgs] == [str(i) for i in range(len(svgs))],
                f"missing or duplicate arrangement in view {view['id']}")
        for svg in svgs:
            require(svg.attrs.get("role") == "group", "interactive SVG is not a labelled group")
            labels = [dom.ids.get(identity) for identity in svg.attrs.get("aria-labelledby", "").split()]
            children = [e for e in dom.elements if e.parent is svg]
            require(len(labels) == 2 and {e.tag for e in labels if e is not None} == {"title", "desc"}
                    and all(e is not None and e.parent is svg and e.text.strip() for e in labels)
                    and children and children[0].tag == "title", "SVG has no complete accessible title/description")
            require(svg.attrs.get("data-diagram") == view["layout"]["kind"], "SVG layout differs from source")
            actual = {e.attrs["data-node"] for e in dom.elements if "data-node" in e.attrs and e.within(svg)}
            require(actual == {n["id"] for n in view["nodes"]}, "SVG silently omitted an authored node")
        for node in view["nodes"]:
            target = dom.ids.get(f'{prefix}-node-{node["id"]}')
            require(target is not None and target.within(section) and target.tag == "details",
                    "node detail fragment is missing or belongs to another view")
            if node.get("child"):
                links = [e for e in dom.elements if "data-rgd-child" in e.attrs and e.within(target)]
                require(len(links) == 1 and links[0].attrs.get("href") == f'#{book["id"]}-view-{node["child"]}',
                        "child navigation does not target its actual view")
        parent_ids = {v["id"] for v in book["views"] if any(n.get("child") == view["id"] for n in v["nodes"])}
        parents = [e for e in dom.elements if "rgd-parents" in e.attrs.get("class", "").split() and e.within(section)]
        actual_parents = {e.attrs.get("href") for e in dom.elements
                          if e.tag == "a" and any(e.within(p) for p in parents)}
        require(actual_parents == {f'#{book["id"]}-view-{p}' for p in parent_ids},
                "static navigation loses an actual parent of a shared child")
    return dom


def component(state):
    return {"label": state["label"], "role": state.get("role", "backend"),
            "version": state.get("version", ""),
            "properties": {p["name"]: p["value"] for p in state.get("properties", [])}}


def relation(state):
    return {"label": state.get("label", ""), "relation": state.get("relation", "flow")}


def snapshot(state, kind):
    if state is None:
        return None
    if kind == "relationship":
        return {"from": state["from"], "to": state["to"], **relation(state)}
    return {"label": state["label"], "role": state.get("role", "backend"),
            "version": state.get("version", ""), "properties": state.get("properties", []),
            "position": state.get("position")}


def delta_expectation(view):
    reserved = {(s["position"]["row"], s["position"]["column"])
                for n in view["nodes"] for s in (n["data"].get("before"), n["data"].get("after"))
                if s and s.get("position") is not None}
    slots, expected = {}, {}
    for node in sorted(view["nodes"], key=lambda n: n["id"]):
        a, b = node["data"].get("before"), node["data"].get("after")
        fallback = next((s["position"] for s in (a, b) if s and s.get("position") is not None), None)
        if fallback is None:
            row, col = next((r, c) for r in range(8) for c in range(2) if (r, c) not in reserved)
            reserved.add((row, col))
            fallback = {"column": col, "row": row}
        pair = {"before": a.get("position") or fallback if a is not None else None,
                "after": b.get("position") or fallback if b is not None else None}
        slots[node["id"]] = pair
    for kind, objects in (("component", view["nodes"]), ("relationship", view.get("edges", []))):
        for obj in objects:
            states = obj["data"] if kind == "component" else obj
            a, b = states.get("before"), states.get("after")
            if a is None:
                expected[(kind, obj["id"], "ADDED")] = (None, snapshot(b, kind))
            elif b is None:
                expected[(kind, obj["id"], "REMOVED")] = (snapshot(a, kind), None)
            else:
                semantics = component if kind == "component" else relation
                if semantics(a) != semantics(b):
                    expected[(kind, obj["id"], "CHANGED")] = (semantics(a), semantics(b))
                if kind == "component" and slots[obj["id"]]["before"] != slots[obj["id"]]["after"]:
                    expected[(kind, obj["id"], "MOVED")] = (slots[obj["id"]]["before"], slots[obj["id"]]["after"])
                if kind == "relationship" and (a["from"], a["to"]) != (b["from"], b["to"]):
                    expected[(kind, obj["id"], "REWIRED")] = ({k: a[k] for k in ("from", "to")}, {k: b[k] for k in ("from", "to")})
    return slots, expected


def finite(value):
    return isinstance(value, (int, float)) and not isinstance(value, bool) and math.isfinite(value)


def check_geometry(report, book, dom):
    observations = report["views"]
    require(Counter(v["id"] for v in observations) == Counter(v["id"] for v in book["views"]),
            "rendering receipt omits or repeats a view")
    for view in book["views"]:
        observed = next(v for v in observations if v["id"] == view["id"])
        geometry = observed["geometry"]
        require(observed["kind"] == view["layout"]["kind"] == geometry["kind"], "geometry layout mismatch")
        width, height = geometry["width"], geometry["height"]
        require(all(finite(v) and 160 <= v <= 8192 for v in (width, height)), "unbounded canvas")
        nodes = geometry["nodes"]
        require({n["id"] for n in view["nodes"]} <= {n["id"] for n in nodes}, "missing node geometry")
        for node in nodes:
            bound = node["bounds"]
            require(bound.get("unit") == "hundredth_px"
                    and all(type(bound[k]) is int for k in ("x", "y", "width", "height")),
                    "node bounds are not exact fixed-point observations")
            b = {key: bound[key] / 100 for key in ("x", "y", "width", "height")}
            require(all(finite(b[k]) for k in ("x", "y", "width", "height"))
                    and b["width"] > 0 and b["height"] > 0 and b["x"] >= 0 and b["y"] >= 0
                    and b["x"] + b["width"] <= width + .01 and b["y"] + b["height"] <= height + .01,
                    "node bounds escape the actual canvas")
        paths = geometry["paths"]
        path_ids = Counter(p["id"] for p in paths)
        for edge in view.get("edges", []):
            count = sum(edge.get(s) is not None for s in ("before", "after")) if view["layout"]["kind"] == "architecture_delta" else 1
            require(path_ids[edge["id"]] == count, f'missing or duplicate relationship geometry: {edge["id"]}')
        for path in paths:
            require(path.get("kind") and path.get("data"), "empty path observation")
            if path["kind"] == "orthogonal":
                points = path["data"]["points"]
                require(len(points) >= 2 and all(finite(p[k]) for p in points for k in ("x", "y")), "invalid routed path")
        if view["layout"]["kind"] == "architecture_delta":
            slots, expected = delta_expectation(view)
            delta = geometry["delta"]
            changes = delta["changes"]
            actual = Counter((c["object_kind"], c["target"], c["change"]) for c in changes)
            require(actual == Counter({key: 1 for key in expected}), "delta ledger is not the exact computed change set")
            require({s["id"]: {k: s[k] for k in ("before", "after")} for s in delta["slots"]} == slots,
                    "delta stable union slots differ from typed snapshots")
            for change in changes:
                pair = expected[(change["object_kind"], change["target"], change["change"])]
                if pair is not None:
                    require((change["before"], change["after"]) == pair, "delta ledger loses the exact old/new values")
            svg_entries = Counter((e.attrs["data-target"], e.attrs["data-change"]) for e in dom.elements
                                  if "data-change" in e.attrs and e.view() == view["id"])
            require(svg_entries == Counter({(target, change): 1 for _, target, change in expected}),
                    "accessible SVG ledger is incomplete or contains invented changes")

def check_presentation_resources(dom, report):
    """Admit the product's explicit offline fonts/controller, not arbitrary scripts."""
    scripts = [element for element in dom.elements if element.tag == "script"]
    controller = (ROOT / "crates/regen-render/src/diagram/component.js").read_bytes()
    viewport = (ROOT / "crates/regen-render/src/viewport/component.js").read_bytes()
    require(len(scripts) == 1 and not scripts[0].attrs
            and scripts[0].text.encode() == viewport + controller,
            "standalone output contains an unbound executable controller")
    assets = {asset["id"]: asset for asset in report["assets"]}
    require(assets["component.js"]["sha256"] == binding(controller)["sha256"]
            and assets["component.js"]["byte_length"] == len(controller),
            "rendered controller differs from its native asset receipt")
    require(assets["viewport.js"]["sha256"] == binding(viewport)["sha256"]
            and assets["viewport.js"]["byte_length"] == len(viewport),
            "shared viewport differs from its native asset receipt")
    styles = "\n".join(element.text for element in dom.elements if element.tag == "style")
    fonts = []
    for value in re.findall(r"url\(([^)]+)\)", styles):
        if value.startswith("#"):
            require(value[1:] in dom.ids, "CSS references an absent local SVG definition")
            continue
        prefix = "data:font/woff2;base64,"
        require(value.startswith(prefix), "standalone CSS loads an undeclared external resource")
        fonts.append(binding(base64.b64decode(value[len(prefix):], validate=True))["sha256"])
    expected_fonts = [binding((ROOT / "crates/regen-render/src/fonts" / name).read_bytes())["sha256"]
                      for name in DIAGRAM_FONT_FILES]
    require(Counter(fonts) == Counter(expected_fonts), "embedded fonts differ from the approved local masters")
    for element in dom.elements:
        require(element.tag not in {"iframe", "object", "embed", "foreignobject", "base"},
                "standalone output contains an unadmitted active container")
        require(not any(name.lower().startswith("on") for name in element.attrs),
                "standalone output contains an executable event attribute")
        for name in ("href", "src", "xlink:href"):
            if name in element.attrs:
                value = element.attrs[name]
                require(value.startswith("#") or value in {"diagram-data.json", "regen-diagram.json"},
                        "standalone output contains an unadmitted navigation/resource URL")



def check_products(work, destination, source, book, cli, selected):
    output = work / destination
    raw = {name: (output / name).read_bytes() for name in PRODUCTS}
    require(raw["diagram-data.json"] == source, "original JSON bytes were rewritten")
    report = decode_json(raw["regen-diagram.json"])
    require(report["format"] == "regen.diagram-results/1" and report["evidence_status"] == "presentation-not-evidence",
            "wrong report semantics")
    require(report["selected_view"] == selected, "native report selected the wrong view")
    require(all(report["source"][k] == v for k, v in binding(source).items()), "source artifact is not byte-bound")
    payloads = report["payloads"]
    require(Counter(p["destination"] for p in payloads) == Counter(("index.html", "diagram-data.json")), "incomplete payload inventory")
    for payload in payloads:
        actual = binding(raw[payload["destination"]])
        require(all(payload["artifact"][k] == v for k, v in actual.items()), "payload digest differs from installed bytes")
    require(cli["diagram"] == report, "CLI envelope differs from installed native receipt")
    require({d["relative_path"] for d in cli["destinations"]} == PRODUCTS, "CLI destination plan differs from installed products")
    dom = check_dom(raw["index.html"], book, selected)
    check_geometry(report, book, dom)
    check_presentation_resources(dom, report)
    return {"source": binding(source), "products": {name: binding(data) for name, data in sorted(raw.items())},
            "views": len(book["views"]), "nodes": sum(len(v["nodes"]) for v in book["views"]),
            "edges": sum(len(v.get("edges", [])) for v in book["views"])}


def smoke(binary, deadline_seconds=150):
    binary = binary.resolve(strict=True)
    deadline = time.monotonic() + deadline_seconds
    fixtures = []
    for name in DIAGRAM_EXAMPLES:
        path = ROOT / name
        raw = path.read_bytes()
        fixtures.append((path.relative_to(ROOT).as_posix(), raw, decode_json(raw)))
    require(fixtures and {b["views"][0]["layout"]["kind"] for _, _, b in fixtures} == KINDS,
            "authored examples must cover all 24 native layouts")
    manifest = [{"path": name, **binding(raw)} for name, raw, _ in fixtures]
    print(json.dumps({"format": "regen.diagram-smoke-inputs/1", "cases": manifest}), flush=True)
    with tempfile.TemporaryDirectory(prefix="regen-diagram-consumer-") as temporary:
        work = Path(temporary)

        def invoke(source, destination, selected=None):
            arguments = [str(binary), "diagram", "--input", source, "--output", destination, "--json"]
            if selected is not None:
                arguments.extend(("--view", selected))
            remaining = deadline - time.monotonic()
            require(remaining > 0, "diagram consumer aggregate deadline exceeded")
            return subprocess.run(arguments, cwd=work, capture_output=True, timeout=min(30, remaining))

        observations = []
        def consume(name, source, book, selected=None):
            index = len(observations)
            source_name, destination = f"input-{index}.json", f"output-{index}"
            (work / source_name).write_bytes(source)
            result = invoke(source_name, destination, selected)
            require(result.returncode == 0, f"diagram-enabled CLI refused {name} ({result.returncode}): "
                    f"{result.stderr[-2048:].decode('utf-8', errors='replace')} "
                    f"{result.stdout[-4096:].decode('utf-8', errors='replace')}")
            cli = decode_json(result.stdout)
            observations.append({"case": name, **check_products(work, destination, source, book, cli, selected or book["root"])})

        for name, raw, book in fixtures:
            consume(name, raw, book)
        architecture = next(b for _, _, b in fixtures if b["views"][0]["layout"]["kind"] == "architecture")
        nested = deepcopy(architecture)
        shared = next(n["child"] for v in nested["views"] for n in v["nodes"] if n.get("child"))
        root = next(v for v in nested["views"] if v["id"] == nested["root"])
        next(n for n in root["nodes"] if not n.get("child"))["child"] = "second-parent"
        nested["views"].append({"id": "second-parent", "title": "Second parent", "description": "Synthetic shared-child navigation fixture.",
                                "size": "fit", "layout": {"kind": "architecture"},
                                "nodes": [{"id": root["nodes"][0]["id"], "label": "Shared detail", "child": shared}], "edges": []})
        # Noncanonical whitespace deliberately exercises exact-source custody.
        nested_raw = (json.dumps(nested, ensure_ascii=False, indent=2) + "\n").replace("\n", "\r\n").encode()
        consume("shared-child-and-scoped-identities", nested_raw, nested, shared)

        invalid = [("malformed-json", b"{broken"),
                   ("duplicate-json-key", b'{"id":"duplicate",' + fixtures[0][1].lstrip()[1:])]
        for name, mutate in (
            ("unknown-layout", lambda b: b["views"][0]["layout"].update(kind="not_a_layout")),
            ("missing-child", lambda b: b["views"][0]["nodes"][0].update(child="absent")),
            ("child-cycle", lambda b: b["views"][0]["nodes"][0].update(child=b["views"][0]["id"])),
            ("missing-endpoint", lambda b: b["views"][0]["edges"][0].update(to="absent")),
        ):
            book = deepcopy(architecture)
            mutate(book)
            invalid.append((name, json.dumps(book).encode()))
        physical = deepcopy(next(b for _, _, b in fixtures if b["views"][0]["layout"]["kind"] == "exploded_axonometric"))
        physical["views"][0]["size"] = "doc_inline"
        invalid.append(("fixed-canvas-overflow", json.dumps(physical).encode()))
        comparison = deepcopy(next(b for _, _, b in fixtures if b["views"][0]["layout"]["kind"] == "architecture_delta"))
        comparison["views"][0]["nodes"][0]["data"]["status"] = "added"
        invalid.append(("authored-delta-status", json.dumps(comparison).encode()))
        refusals = []
        for index, (name, raw) in enumerate(invalid):
            source, destination = f"invalid-{index}.json", f"refused-{index}"
            (work / source).write_bytes(raw)
            before = {p.relative_to(work) for p in work.rglob("*") if p.is_file()}
            result = invoke(source, destination)
            require(result.returncode != 0, f"malformed diagram was accepted: {name}")
            after = {p.relative_to(work) for p in work.rglob("*") if p.is_file()}
            require(after == before, f"refused diagram installed partial products: {name}")
            require((work / source).read_bytes() == raw, "refusal altered its authored source")
            refusals.append({"case": name, "input": binding(raw), "status": result.returncode})
    result = {"format": "regen.diagram-smoke/1", "status": "passed",
              "consumer": {"bytes": binary.stat().st_size, "sha256": digest(binary)},
              "authored_cases": len(fixtures), "observations": observations, "refusals": refusals,
              "deadline_seconds": deadline_seconds,
              "qualification": "Actual native CLI/static DOM/byte-binding checks; browser rendering and assistive technology are separate."}
    print(json.dumps(result, sort_keys=True), flush=True)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path, help="already-built native regen with feature diagram")
    args = parser.parse_args()
    smoke(args.binary)


if __name__ == "__main__":
    main()
