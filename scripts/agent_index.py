#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Write or check the compact agent index: pages, operations, MCP tools, skills and schemas.

`write --regen PATH` collects the index from the source tree and from `regen capabilities`
of the named executable, then lets that executable write it: `regen normalize` gives the JSON
form and the plain-text form, one JSON Lines entry per page, operation, tool, skill and schema,
their canonical bytes. Both land in docs/agents/index/. `check` re-collects everything but the operations from the tree and
refuses a committed index that differs. With `--regen` it compares feature profiles before
checking the operations and both files' bytes. Nothing here fetches, builds or installs anything.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
INDEX = Path("docs/agents/index")
JSON_NAME, TEXT_NAME = "agent-index.json", "agent-index.jsonl"
FORMAT = "regen.agent-index/1"
ENTRY = "docs/agents/README.md"
SCHEMA_ROOTS = ("crates", "extensions")
SKIPPED = {"tests", "target", "node_modules", "fixtures", "conformance"}
TRACKS = (("agent", "agent"), ("crate-", "package"), ("source-", "note"))


def digest(path):
    data = path.read_bytes()
    return {"bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}


def track(page_id):
    for prefix, name in TRACKS:
        if page_id.startswith(prefix):
            return name
    return "human"


def pages(root):
    # The documentation producer's own selection, supplementary pages included.
    sys.path.insert(0, str(root / "scripts"))
    import documentation
    if Path(documentation.ROOT) != root:
        raise RuntimeError("the agent index describes the checkout its scripts belong to")
    rows = []
    for page in documentation.pages()[0]:
        route = "guide/index.html" if page["slug"] == "" else f"guide/{page['slug']}/index.html"
        rows.append({"id": page["id"], "title": page["title"], "track": track(page["id"]), "route": route,
                     "source": page["source"], **digest(root / page["source"])})
    return rows


def front_matter(text):
    match = re.match(r"---\n(.*?)\n---\n", text, re.DOTALL)
    if not match:
        raise RuntimeError("skill without front matter")
    fields = {}
    for line in match[1].splitlines():
        key, _, value = line.partition(":")
        fields[key.strip()] = value.strip()
    return fields


def skills(root):
    rows = []
    for skill in sorted((root / "skills").iterdir(), key=lambda p: p.name):
        entry = skill / "SKILL.md"
        if not entry.is_file():
            continue
        fields = front_matter(entry.read_text(encoding="utf-8"))
        files = sum(path.is_file() for path in skill.rglob("*"))
        rows.append({"name": fields["name"], "description": fields["description"], "path": entry.relative_to(root).as_posix(),
                     "files": files, **digest(entry)})
    return rows


def schemas(root):
    rows = []
    for top in SCHEMA_ROOTS:
        for path in sorted((root / top).rglob("*.schema.json"), key=lambda p: p.parts):
            relative = path.relative_to(root)
            if any(part in SKIPPED for part in relative.parts):
                continue
            identity = json.loads(path.read_text(encoding="utf-8")).get("$id", "")
            rows.append({"path": relative.as_posix(), **({"id": identity} if identity else {}), **digest(path)})
    return rows


def mcp_tools(root):
    tools = []
    for path in sorted((root / "crates/regen-cli/contracts/mcp").glob("*.schema.json"), key=lambda p: p.name):
        tools.append({"name": path.name.removesuffix(".schema.json").replace("-", "_"),
                      "input_schema": path.relative_to(root).as_posix(), **digest(path)})
    return {"command": "regen mcp [--root DIR]", "guide": "docs/agents/mcp.md", "tools": tools}


def operations(capabilities):
    rows = []
    for operation in capabilities["operations"]:
        row = {"id": operation["id"], "class": operation["class"], "command": operation["cli"]}
        if operation.get("mcp"):
            row["tool"] = operation["mcp"]
        if operation.get("records"):
            row["records"] = operation["records"]
        if operation.get("available") is False:
            row["requires"] = operation["requires"]
        rows.append(row)
    return rows


def feature_profile(root: Path, features: list[str]) -> str:
    """Resolve the CLI's local feature dependencies, including watch via watch-http."""
    manifest = tomllib.loads((root / "crates/regen-cli/Cargo.toml").read_text(encoding="utf-8"))
    declared = manifest["features"]
    pending = list(declared["default"])
    default = set()
    while pending:
        name = pending.pop()
        if name in declared and name not in default:
            default.add(name)
            pending.extend(declared[name])
    selected = set(features)
    if selected == default:
        return "default"
    if selected == default | {"executable"}:
        return "release-executable"
    return "custom"


def collect(root: Path, capabilities: dict | None = None) -> dict:
    index = {"format": FORMAT, "product": "ReGen", "entry": ENTRY,
             "read_first": {"skills": "skills/", "mcp": "docs/agents/mcp.md", "interfaces": "docs/agents/interfaces.md",
                            "evidence": "docs/agents/evidence.md"},
             "pages": pages(root), "skills": skills(root), "mcp": mcp_tools(root), "schemas": schemas(root)}
    if capabilities is not None:
        features = capabilities["features"]
        index["build"] = {"version": capabilities["version"], "feature_profile": feature_profile(root, features),
                          "features": features}
        index["operations"] = operations(capabilities)
    return index


def run(regen, arguments, cwd):
    result = subprocess.run([str(regen), *arguments], cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                            text=True, timeout=600, check=False)
    if result.returncode != 0:
        raise RuntimeError(f"regen {arguments[0]} failed: {result.stderr.strip()[:400]}")
    return result.stdout


def lines(index):
    """The plain-text form: one entry a line, each naming its kind, in the order of the JSON form."""
    head = {"kind": "index", "format": index["format"], "product": index["product"], "entry": index["entry"], "json": JSON_NAME}
    if "build" in index:
        head["build"] = index["build"]
    entries = [head]
    entries += [{"kind": "page", **page} for page in index["pages"]]
    entries += [{"kind": "operation", **operation} for operation in index.get("operations", [])]
    entries += [{"kind": "tool", "server": index["mcp"]["command"], **tool} for tool in index["mcp"]["tools"]]
    entries += [{"kind": "skill", **skill} for skill in index["skills"]]
    entries += [{"kind": "schema", **schema} for schema in index["schemas"]]
    return entries


def render(index, regen):
    """The two files as the named regen writes them: both normalized by its own writers."""
    options = ["--capacity", "large"]
    with tempfile.TemporaryDirectory(prefix="regen-agent-index-") as work:
        work = Path(work)
        (work / "draft.json").write_text(json.dumps(index, ensure_ascii=False), encoding="utf-8")
        (work / "draft.jsonl").write_text("".join(json.dumps(entry, ensure_ascii=False) + "\n" for entry in lines(index)),
                                          encoding="utf-8")
        run(regen, ["normalize", "--format", "json", "--input", "draft.json", "--output", "json", *options], work)
        run(regen, ["normalize", "--format", "jsonl", "--input", "draft.jsonl", "--output", "jsonl", *options], work)
        return (work / "json/result.json").read_bytes(), (work / "jsonl/result.jsonl").read_bytes()


def capabilities_of(regen):
    with tempfile.TemporaryDirectory(prefix="regen-agent-index-") as work:
        return json.loads(run(regen, ["capabilities"], work))


def write(root, regen):
    index = collect(root, capabilities_of(regen))
    data, text = render(index, regen)
    target = root / INDEX
    target.mkdir(parents=True, exist_ok=True)
    (target / JSON_NAME).write_bytes(data)
    (target / TEXT_NAME).write_bytes(text)
    return {"json": {"path": (INDEX / JSON_NAME).as_posix(), **digest(target / JSON_NAME)},
            "text": {"path": (INDEX / TEXT_NAME).as_posix(), **digest(target / TEXT_NAME)},
            "pages": len(index["pages"]), "operations": len(index["operations"]), "schemas": len(index["schemas"])}


def compare(root: Path, regen: Path | None = None) -> tuple[list[str], dict]:
    """Compare source bindings before deciding whether operations are comparable."""
    problems = []
    target = root / INDEX
    try:
        committed = json.loads((target / JSON_NAME).read_text(encoding="utf-8"))
        text = [json.loads(line) for line in (target / TEXT_NAME).read_text(encoding="utf-8").splitlines()]
        if text != lines(committed):
            problems.append("the plain-text index does not hold the same entries as the JSON index")
    except (OSError, ValueError, KeyError, TypeError) as error:
        return [f"agent index unreadable: {error}"], {}
    build = committed.get("build")
    features = build.get("features") if isinstance(build, dict) else None
    if (not isinstance(features, list) or not all(isinstance(f, str) for f in features)
            or len(features) != len(set(features)) or build.get("feature_profile") != feature_profile(root, features)
            or not isinstance(build.get("version"), str) or not isinstance(committed.get("operations"), list)):
        problems.append("agent index build or operation list is invalid. Regenerate it with the default build.")
    capabilities = capabilities_of(regen) if regen else None
    expected = collect(root, capabilities)
    for key, value in expected.items():
        if key not in {"build", "operations"} and committed.get(key) != value:
            problems.append(f"agent index member {key!r} is stale; run scripts/agent_index.py write --regen PATH")
    extra = set(committed) - set(expected) - {"build", "operations"}
    if extra:
        problems.append(f"agent index holds unexpected members: {sorted(extra)}")
    if not regen or problems:
        return problems, {}
    observed = expected["build"]
    if build["version"] != observed["version"]:
        return ["agent index build version is stale. Check with the matching ReGen version."], {}
    changed = sorted(set(features) ^ set(observed["features"]))
    if changed:
        message = (f"agent index feature profile mismatch (committed {build['feature_profile']}, "
                   f"observed {observed['feature_profile']}, differing features {changed}). "
                   "Refresh the operation list with regen capabilities from the selected executable.")
        return [message], {"outcome": "profile_mismatch",
                           "committed_profile": build["feature_profile"], "committed_features": features,
                           "observed_profile": observed["feature_profile"], "observed_features": observed["features"]}
    for key in ("build", "operations"):
        if committed.get(key) != expected[key]:
            problems.append(f"agent index member {key!r} is stale; run scripts/agent_index.py write --regen PATH")
    data, text_bytes = render(expected, regen)
    if data != (target / JSON_NAME).read_bytes() or text_bytes != (target / TEXT_NAME).read_bytes():
        problems.append("agent index bytes differ from what this regen writes")
    return problems, {}


def check(root: Path, regen: Path | None = None) -> list[str]:
    """Return the diagnostics alone for callers checking a checkout."""
    return compare(root, regen)[0]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    selection = parser.add_mutually_exclusive_group(required=True)
    selection.add_argument("action", nargs="?", choices=("write", "check"))
    selection.add_argument("--check", action="store_true", help="verify the retained index (alias for check)")
    parser.add_argument("--regen", type=Path, help="path of a built regen (required for write)")
    arguments = parser.parse_args()
    if arguments.regen is not None:
        # Resolve against the caller's directory before entering the normalization scratch tree.
        arguments.regen = arguments.regen.absolute()
    if arguments.action == "write":
        if arguments.regen is None:
            parser.error("write needs --regen")
        print(json.dumps(write(ROOT, arguments.regen), sort_keys=True))
        return 0
    problems, details = compare(ROOT, arguments.regen)
    for problem in problems:
        print(problem, file=sys.stderr)
    print(json.dumps({"check": "agent-index", "outcome": "current" if not problems else "stale",
                      "problems": len(problems), **details}))
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
