#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Author the pins of the requirements suites from supplied archives; no network client, nothing executed.

Usage: python3 tests/import_upstream_requirements.py ARCHIVE_DIRECTORY NEW_OUTPUT_DIRECTORY [NEW_PROJECT_DIGESTS]
The optional third path records the per-project configuration digests for the Sphinx-Needs engine test.
The archive directory holds reqif.tar.gz, sphinx-needs.tar.gz, docutils.tar.gz, sysml.tar.gz and sysml-api.tar.gz, from the URLs
in SOURCES below; each is held to its recorded SHA-256 before it is opened and is only read, member by member.

The output directory receives pins only: sources.json, NOTICE and, per suite, files.json (path, size, SHA-256
and archive member of every file a materialization contains) and cases.json (ReGen-authored selection and
digest bindings). Review the result and replace tests/upstream-requirements/ with it deliberately;
scripts/materialize_upstream.py then reproduces the material from these pins and refuses any difference.

A suite with a `review` member is pinned and awaits the owner's review of its provenance or licence as test
input. Its conformance tests live in a test target of their own, so that dropping the suite removes one pin
directory, its entry in sources.json and one test file.
"""
import ast
import hashlib
import json
from pathlib import Path
import sys
import tarfile
import tomllib

GITHUB = "https://codeload.github.com/{}/tar.gz/{}"
REQIF = ("strictdoc-project/reqif", "b36694051d6b0502682bcd8f83567d4e1f387d1b", "f5bd2aede7fc282b099f88d85ab6bffe42dad15bc2ca9c8b0e68400e4bd902b7")
SPHINX_NEEDS = ("useblocks/sphinx-needs", "2e239322b0cf22061def439f584de01b81111fda", "f4ece4e3bd59235c1e02f533b6d8596d7d2e49fc67a0e2c477c8d31710ccba10")
SYSML = ("Systems-Modeling/SysML-v2-Release", "9546486f49f704d1df092e3f252f4fcfbce534dd", "b9821cbbc461d0f1a36159af3c1c8a6a1ff18e3eb9a6d7f541e5a588af3b6ed9")
DOCUTILS_URL = "https://files.pythonhosted.org/packages/39/a4/5180d9afc57e8fca05601dd652bdff19604c218814037fe90ffc7625a50a/docutils-0.23.tar.gz"
DOCUTILS_SHA256 = "746f5060322511280a1e50eb76846ed6bf2342984b2ac04dc42caa1a8d78799e"
CORPUS = "packages/ub-needs-exchange/tests/fixtures/needs_json_reading_conformance.toml"
REVIEW = "awaiting_owner_review"
MAX_FILE = 16 * 1024 * 1024
# suite: archive file, pin members, licence member, and what a materialization selects.
SOURCES = {
    "reqif": {
        "archive": "reqif", "name": "strictdoc-project/reqif test files", "repository": "https://github.com/strictdoc-project/reqif", "revision": REQIF[1],
        "url": GITHUB.format(*REQIF[:2]), "sha256": REQIF[2], "license": "Apache-2.0", "license_member": "LICENSE", "profile": "reqif12-xsd20110401-utf8",
        "attribution": "Copyright the strictdoc-project/reqif authors; Apache-2.0, as the repository's LICENSE states at the pinned commit.",
        "selection": "LICENSE and every .reqif and .reqifz file under tests/integration/reqif, tests/integration/reqifz, tests/integration/examples and tests/integration/commands: "
                     "the project's own per-element samples and command fixtures. Not selected: tests/integration/performance (one 19.5 MB file, above the materializer's file bound) "
                     "and tests/integration/reqif_software (suite reqif-tools).",
        "select": lambda path: path.endswith((".reqif", ".reqifz")) and path.startswith(("tests/integration/reqif/", "tests/integration/reqifz/", "tests/integration/examples/", "tests/integration/commands/")),
    },
    "reqif-tools": {
        "archive": "reqif", "name": "strictdoc-project/reqif tool exports", "repository": "https://github.com/strictdoc-project/reqif", "revision": REQIF[1],
        "url": GITHUB.format(*REQIF[:2]), "sha256": REQIF[2], "license": "Apache-2.0 (repository); provenance of the individual exports not established", "license_member": "LICENSE",
        "profile": "reqif12-xsd20110401-utf8",
        "attribution": "Carried in strictdoc-project/reqif under its Apache-2.0 LICENSE. The files are exports of requirements tools (DOORS, Polarion, ReqIF Studio, Enterprise Architect) "
                       "that the upstream project describes as examples from users or anonymised, and reference cases built by Eclipse RMF (ci.eclipse.org, org.eclipse.rmf).",
        "selection": "LICENSE and every .reqif and .reqifz file under tests/integration/reqif_software.",
        "review": {"state": REVIEW, "subject": "Who authored each tool export and under what terms it may serve as test input; the Eclipse RMF builds are EPL material."},
        "select": lambda path: path.endswith((".reqif", ".reqifz")) and path.startswith("tests/integration/reqif_software/"),
    },
    "sphinx-needs": {
        "archive": "sphinx-needs", "name": "Sphinx-Needs 9.2.0 and its exchange contract", "repository": "https://github.com/useblocks/sphinx-needs", "revision": SPHINX_NEEDS[1],
        "tag": "9.2.0", "url": GITHUB.format(*SPHINX_NEEDS[:2]), "sha256": SPHINX_NEEDS[2], "license": "MIT", "license_member": "LICENSE", "profile": "rst-sphinx-needs92",
        "attribution": "Copyright (c) 2016-2025 useblocks GmbH; MIT.",
        "selection": "LICENSE; packages/ub-needs-exchange/LICENSE, its design/exchange-contract.md and its needs.json reading conformance corpus (92 cases in one TOML file); "
                     "the Sphinx-Needs documentation sources (packages/sphinx-needs/docs: .rst, ubproject.toml, conf.py) and the test projects under packages/sphinx-needs/tests/doc_test "
                     "(.rst, .toml, .json, conf.py). Every conf.py is data: nothing from a materialization is executed.",
        "select": lambda path: path in {"packages/ub-needs-exchange/LICENSE", "packages/ub-needs-exchange/design/exchange-contract.md", CORPUS}
                  or (path.startswith("packages/sphinx-needs/docs/") and (path.endswith((".rst", "/ubproject.toml", "/conf.py"))))
                  or (path.startswith("packages/sphinx-needs/tests/doc_test/") and path.endswith((".rst", ".toml", ".json", "/conf.py"))),
    },
    "docutils": {
        "archive": "docutils", "name": "Docutils 0.23", "repository": "https://sourceforge.net/p/docutils/code/", "release": "0.23", "url": DOCUTILS_URL, "sha256": DOCUTILS_SHA256,
        "license": "Public domain, with the exceptions COPYING.rst lists", "license_member": "COPYING.rst", "license_path": "COPYING.rst", "profile": "rst-docutils023-blocks",
        "attribution": "The Docutils project; public domain dedication in COPYING.rst, which lists the files under other terms. None of those is selected.",
        "selection": "COPYING.rst; docs/ref/rst/*.rst (the reStructuredText specification, itself reStructuredText); every .rst file under test/functional/input. "
                     "Not selected: test/functional/expected (writer outputs; the reference engine supplies the doctree) and every non-RST file.",
        "select": lambda path: path.endswith(".rst") and (path.startswith("docs/ref/rst/") or path.startswith("test/functional/input/")),
    },
    "sysml": {
        "archive": "sysml", "name": "SysML v2 Release 2026-09.1", "repository": "https://github.com/Systems-Modeling/SysML-v2-Release", "revision": SYSML[1], "tag": "2026-09.1",
        "url": GITHUB.format(*SYSML[:2]), "sha256": SYSML[2], "license": "EPL-2.0", "license_member": "LICENSE", "profile": "sysml20-textual-requirements",
        "attribution": "Copyright (c) 2019-2026 the holders the repository README lists; models and software under EPL-2.0.",
        "selection": "LICENSE; every .sysml file under sysml/src/examples, sysml/src/training and sysml/src/validation; the model libraries under sysml.library (.sysml and .kerml); "
                     "kerml/src/examples (.kerml); bnf/SysML-textual-bnf.kebnf and bnf/KerML-textual-bnf.kebnf. Not selected: doc/ (specification PDFs under OMG terms, two presentations "
                     "under CC-BY-4.0), install/, the graphical grammar and the XMI and KPAR libraries.",
        "review": {"state": REVIEW, "subject": "EPL-2.0 material as test input fetched beside an Apache-2.0 product: nothing is carried or linked; the owner confirms the use."},
        "select": lambda path: (path.endswith(".sysml") and path.startswith(("sysml/src/examples/", "sysml/src/training/", "sysml/src/validation/", "sysml.library/")))
                  or (path.endswith(".kerml") and path.startswith(("sysml.library/", "kerml/src/examples/"))) or path in {"bnf/SysML-textual-bnf.kebnf", "bnf/KerML-textual-bnf.kebnf"},
    },
    "sysml-api": {
        "archive": "sysml-api", "name": "Systems Modeling API and Services", "repository": "https://github.com/Systems-Modeling/SysML-v2-API-Services",
        "revision": "0af711b14bbcea7b240bb0a3a65817ae68302092", "url": GITHUB.format("Systems-Modeling/SysML-v2-API-Services", "0af711b14bbcea7b240bb0a3a65817ae68302092"),
        "sha256": "575431bc8dc1250d2d9b8173d724f9102ab8ced3483cf01987147c834a23b966", "license": "EPL-2.0", "license_member": "LICENSE", "profile": "sysml20-api-20250201-elements",
        "attribution": "The Systems Modeling API and Services contributors; Eclipse Public License 2.0 as stated in LICENSE.", "selection": "LICENSE and the Systems Modeling API 20250201 metaclass schemas used by the element writer.",
        "select": lambda path: path.startswith("conf/json/schema/metamodel/") and Path(path).name in API_SCHEMAS,
    },
}
API_SCHEMAS = {name + ".json" for line in (Path(__file__).resolve().parents[1] / "src/sysml_json/members.tsv").read_text().splitlines()
               for name in line.split("\t", 1)[0].split()}
NOTICE = """UPSTREAM MATERIAL OF THE REQUIREMENTS FORMATS: PINS ONLY

This directory holds no upstream material. It holds pins, in the shape of ../upstream/: sources.json (per suite the
source, exact revision or release, archive URL, size and SHA-256, licence and attribution), <suite>/files.json (path,
size and SHA-256 of every file a materialization contains, with its archive member) and <suite>/cases.json
(ReGen-authored selection and digest bindings, under ReGen's Apache-2.0 terms).

`python3 scripts/materialize_upstream.py` downloads the pinned archives, verifies them and writes the material into the
git-ignored .regen-upstream/ directory. A materialized copy is third-party material under its own terms; each suite's
licence file is materialized with it. Nothing from a materialization is executed: a conf.py is data.

A suite whose pin has a `review` member awaits the owner's review as test input. Its tests are a test target of their own.

"""


def sha(data):
    return hashlib.sha256(data).hexdigest()


DOC_TEST = "packages/sphinx-needs/tests/doc_test/"
CONFIG_KEYS = json.loads(
    (Path(__file__).resolve().parents[1] / "contracts/requirements/sphinx-needs-config-keys.json").read_bytes()
)
STATIC_KEYS = (frozenset(CONFIG_KEYS["read"]) - {"from_toml_table"}) | frozenset(CONFIG_KEYS["computed"])


def toml_literal(value):
    if isinstance(value, dict) and all(isinstance(key, str) for key in value):
        return "{" + ", ".join(f"{toml_literal(k)} = {toml_literal(v)}" for k, v in value.items()) + "}"
    if isinstance(value, (tuple, list)):
        return "[" + ", ".join(map(toml_literal, value)) + "]"
    if isinstance(value, int) and not -(2**63) <= value < 2**63:
        raise ValueError("integer outside the TOML range")
    if isinstance(value, (str, bool, int, float)):
        return json.dumps(value, ensure_ascii=False, allow_nan=False)
    raise ValueError("not a static TOML value")


def project_configuration(files):
    """Derive the shared configuration from bounded, digest-checked project members."""
    folder = "docs/" if "conf.py" not in files and "docs/conf.py" in files else ""
    source = files.get(folder + "conf.py", b"")
    root_doc = folder + "index"
    if len(source) > 256 * 1024:
        raise ValueError("project configuration above the source bound")
    name = "ubproject.toml" if "ubproject.toml" in files else None
    settings = {}
    for node in ast.parse(source).body:
        if isinstance(node, ast.Assign):
            targets = node.targets
        elif isinstance(node, (ast.AnnAssign, ast.AugAssign)):
            targets = [node.target]
        else:
            continue
        for target in targets:
            if not isinstance(target, ast.Name):
                continue
            if target.id in {"master_doc", "root_doc"}:
                root_doc = folder + ast.literal_eval(node.value)
            if not target.id.startswith("needs_"):
                continue
            key = target.id.removeprefix("needs_")
            if key not in STATIC_KEYS and key != "from_toml":
                continue
            if isinstance(node, ast.AugAssign):
                return None
            try:
                value = ast.literal_eval(node.value)
                if key == "from_toml":
                    name = value
                else:
                    settings[key] = toml_literal(value)
            except (ValueError, TypeError):
                return None
    # A TOML path is a key in the selected members, never a filesystem lookup.
    if root_doc + ".rst" not in files:
        raise ValueError("project root document is not pinned")
    if name is not None:
        if not isinstance(name, str) or not name.endswith(".toml") or name not in files:
            raise ValueError("project TOML is not pinned")
        # A supplied file alone cannot represent additional conf.py settings.
        return None if settings else (name, files[name], root_doc)
    try:
        document = "[needs]\n" + "".join(f"{key} = {value}\n" for key, value in settings.items())
        tomllib.loads(document)
        return "ubproject.toml", document.encode("utf-8"), root_doc
    except ValueError:
        return None  # The literal has no representation in the shared TOML.


def main():
    if len(sys.argv) not in (3, 4):
        raise SystemExit(__doc__)
    origin, output = map(Path, sys.argv[1:3])
    if output.exists():
        raise SystemExit("Output must be new; refusing to overwrite existing pins")
    opened, sizes = {}, {}
    for suite in SOURCES.values():
        name = suite["archive"]
        if name in opened:
            continue
        data = (origin / f"{name}.tar.gz").read_bytes()
        if sha(data) != suite["sha256"]:
            raise ValueError(f"{name}: archive differs from the pinned bytes")
        sizes[name] = len(data)
        archive = tarfile.open(origin / f"{name}.tar.gz", mode="r:gz")
        members = {}
        for member in archive:
            # Regular files only; a link, a device or a name outside the single top-level directory is never read.
            parts = member.name.split("/")
            if member.isreg() and len(parts) > 1 and ".." not in parts and not member.name.startswith("/"):
                members["/".join(parts[1:])] = member
        opened[name] = (archive, members)
    output.mkdir(parents=True)
    pins, notice = [], NOTICE

    def dump(relative, value, indent=2):
        target = output / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(json.dumps(value, ensure_ascii=False, indent=indent) + "\n", encoding="utf-8")

    for name, suite in SOURCES.items():
        archive, members = opened[suite["archive"]]
        read = lambda member: archive.extractfile(members[member]).read()
        selected = sorted(path for path in members if suite["select"](path))
        oversized = [path for path in selected if members[path].size > MAX_FILE]
        if oversized or not selected:
            raise ValueError(f"{name}: empty selection or member above the file bound: {oversized[:1]}")
        if name == "sphinx-needs":
            projects = {}
            for path in selected:
                if path.startswith(DOC_TEST):
                    project, relative = path.removeprefix(DOC_TEST).split("/", 1)
                    projects.setdefault(project, {})[relative] = read(path)
            digests = {project: sha(config[1]) if (config := project_configuration(files)) else None for project, files in projects.items()
                       if any(path.endswith(".rst") for path in files)}
            if len(sys.argv) == 4:
                with Path(sys.argv[3]).open("x", encoding="utf-8", newline="\n") as stream:
                    stream.write(json.dumps(digests, indent=2, sort_keys=True) + "\n")
        files, bound = [], {}
        for member, relative in [(suite["license_member"], suite.get("license_path", "LICENSE"))] + [(path, path) for path in selected]:
            data = read(member)
            bound[relative] = {"path": f"{name}/{relative}", "bytes": len(data), "sha256": sha(data)}
            files.append({**bound[relative], "archive": "source", "member": member})
        files.sort(key=lambda entry: entry["path"])
        if len({entry["path"].casefold() for entry in files}) != len(files):
            raise ValueError(f"{name}: paths collide without case")
        lines = ",\n".join("    " + json.dumps(entry, ensure_ascii=False) for entry in files)
        (output / name).mkdir()
        (output / name / "files.json").write_text(
            f'{{\n  "format": "regen.upstream-files/1",\n  "suite": "{name}",\n  "count": {len(files)},\n  "bytes": {sum(entry["bytes"] for entry in files)},\n  "files": [\n{lines}\n  ]\n}}\n', encoding="utf-8")
        cases, groups = [], {}
        for path in selected:
            if name == "sysml-api":
                cases.append({"id": Path(path).stem, "profile": suite["profile"], "input": bound[path]})
                groups["metaclass"] = len(cases)
                continue
            if name == "sphinx-needs" and path == CORPUS:
                # One case a corpus entry: its name, layer and what upstream expects of a reader.
                for index, case in enumerate(tomllib.loads(read(path).decode("utf-8"))["case"]):
                    expected = case["expect"]
                    cases.append({"id": f"needs-json-conformance/{case['name']}", "profile": "needs-json-format1", "corpus": bound[path], "index": index, "layer": case["layer"],
                                  "options": sorted(case.get("options", {})), "upstream_expectation": f"error:{expected['error']}" if "error" in expected else "records"})
                groups["needs-json-conformance"] = sum(1 for case in cases if case["id"].startswith("needs-json-conformance/"))
                continue
            group = {"reqif": lambda p: p.split("/")[2], "reqif-tools": lambda p: p.split("/")[3], "docutils": lambda p: "specification" if p.startswith("docs/") else "functional",
                     "sysml": lambda p: "grammar" if p.startswith("bnf/") else "library" if p.startswith("sysml.library/") else "kerml-examples" if p.startswith("kerml/") else p.split("/")[2],
                     "sphinx-needs": lambda p: "exchange" if "ub-needs-exchange" in p else "documentation" if "/docs/" in p else "doc_test"}[name](path)
            kind = path.rsplit(".", 1)[-1]
            profile = {"rst": "rst-sphinx-needs92" if name == "sphinx-needs" else "rst-docutils023-blocks", "reqif": "reqif12-xsd20110401-utf8", "sysml": "sysml20-textual-requirements"}.get(kind)
            if profile is None:
                continue  # a resource of a case (configuration, archive, grammar, library in another language), bound by files.json
            groups[group] = groups.get(group, 0) + 1
            cases.append({"id": f"{name}/{path}", "profile": profile, "group": group, "input": bound[path], "source": {"upstream_path": path}})
        dump(f"{name}/cases.json", {"format": "regen.case-manifest/1", "case_matching": {"population": suite["selection"], "selected_cases": len(cases), "groups": groups,
                                    "expectation": "none recorded: acceptance and refusals are reported by code as counts; only the needs.json corpus states what a reader must answer"}, "cases": cases})
        pin = {"suite": name, "name": suite["name"], "repository": suite["repository"]}
        pin.update({key: suite[key] for key in ("revision", "release", "tag") if key in suite})
        pin.update({"license": suite["license"], "attribution": suite["attribution"], "license_file": bound[suite.get("license_path", "LICENSE")],
                    "archives": [{"id": "source", "kind": "tar.gz", "url": suite["url"], "bytes": sizes[suite["archive"]], "sha256": suite["sha256"]}],
                    "selection": suite["selection"], "files": f"{name}/files.json", "cases": f"{name}/cases.json"})
        if "review" in suite:
            pin["review"] = suite["review"]
        pins.append(pin)
        state = f" Awaiting the owner's review: {suite['review']['subject']}" if "review" in suite else ""
        notice += f"{name}: {suite['name']}. {suite['attribution']} Licence: {suite['license']}.{state}\nSource: {suite['repository']}" + (f" at {suite['revision']}" if "revision" in suite else f", release {suite['release']}") + "\n\n"
        print(f"{name}: {len(files)} files, {sum(entry['bytes'] for entry in files)} bytes, {len(cases)} cases {groups}")
    dump("sources.json", {"format": "regen.upstream-pins/1", "materializer": "scripts/materialize_upstream.py", "suites": pins})
    (output / "NOTICE").write_text(notice.rstrip("\n") + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
