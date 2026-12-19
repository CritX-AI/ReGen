#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Author the pins for the upstream suites from supplied archives; no network client, no candidate renderer.

Usage: python3 tests/import_upstream.py ARCHIVE_DIRECTORY NEW_OUTPUT_DIRECTORY
The archive directory contains json.tar.gz, yaml.tar.gz, toml.tar.gz,
commonmark.tar.gz, csv-spectrum.tar.gz, xml.tar.gz and yaml-license, from the URLs in ARCHIVES below.

The output directory receives pins only: sources.json, NOTICE and, per suite,
cases.json (ReGen-authored selection, profile metadata and digest bindings) and
files.json (path, size, SHA-256 and archive member of every file a
materialization contains). No upstream file is written. Review the result and
replace tests/upstream/ with it deliberately; scripts/materialize_upstream.py
then reproduces the material from these pins and refuses any difference.

The suites of the requirements formats (ReqIF, Sphinx-Needs, Docutils, SysML v2) have their own pin directory,
tests/upstream-requirements/, authored the same way by tests/import_upstream_requirements.py; the reference
engines are pinned by tests/import_engines.py.
"""
import hashlib
import json
from pathlib import Path
import re
import sys
import tarfile

SOURCES = {
    "json": ("nst/JSONTestSuite", "1ef36fa01286573e846ac449e8683f8833c5b26a", "32ab2fb37cc26679dbd9164dbb7053bcef10134643d53cb0cef45de7680dcdcc", "MIT"),
    "yaml": ("yaml/yaml-test-suite", "6ad3d2c62885d82fc349026c136ef560838fdf3d", "797af50e3f9321f9fd40f8457f8f12f56108c1580653456dca2064cd3c298a8a", "MIT"),
    "toml": ("toml-lang/toml-test", "08ed8697864548b3cdb4b8decbf496bef47e1c82", "2293a0b80a673c6dcc5c74eceb930d99f8396d2adf42afd61f26dd4fae6e144d", "MIT"),
    "commonmark": ("commonmark/commonmark-spec", "9103e341a973013013bb1a80e13567007c5cef6f", "ff2a2dfbda6132fb6ae619f09e22a783f652a9f439eb413e13bc7d2154fa8e63", "CC-BY-SA-4.0"),
    "csv-spectrum": ("max-mapper/csv-spectrum", "d30e80f8b99d2eecb3778f1d7b9ed1cb425502ec", "5b8ddb407b11fc44cf363041a5372c003adc801f13078a279ba726e81850a7ed", "BSD-2-Clause"),
    "xml": ("https://www.w3.org/XML/Test/", "20130923", "9b61db9f5dbffa545f4b8d78422167083a8568c59bd1129f94138f936cf6fc1f", "Collection terms in the original W3C suite; XMLTEST terms in readme.html and IBM terms in ibm_oasis_readme.txt."),
}
# The YAML data branch carries no license file; its MIT notice is the same
# project's main source at this exact revision.
YAML_LICENSE_REVISION = "da267a5c4782e7361e82889e76c0dc7df0e1e870"
YAML_LICENSE_SHA256 = "c9562189164244554a69ab3f29d2d93ed9492c165723aaaa5fffc932cdbbfc85"
ARCHIVES = {name: f"https://codeload.github.com/{repo}/tar.gz/{rev}" for name, (repo, rev, _, _) in SOURCES.items()}
ARCHIVES["xml"] = "https://www.w3.org/XML/Test/xmlts20130923.tar.gz"
ARCHIVES["yaml-license"] = f"https://raw.githubusercontent.com/yaml/yaml-test-suite/{YAML_LICENSE_REVISION}/License"
# A tag is recorded only where the upstream tag archive names the pinned commit
# in its git archive header: toml-test v2.1.0 and commonmark-spec 0.31.2 do.
DETAILS = {
    "json": {
        "name": "JSONTestSuite",
        "attribution": "Copyright (c) 2016 Nicolas Seriot; MIT.",
        "selection": "LICENSE, README.md (materialized as README.upstream) and all 318 test_parsing/*.json files.",
    },
    "yaml": {
        "name": "yaml-test-suite data",
        "attribution": "Copyright (c) 2016-2020 Ingy döt Net; MIT. The license text is the same project's main source at "
                       + YAML_LICENSE_REVISION + " because the data branch omits it.",
        "selection": "Every regular file of every data-branch case directory that has an in.yaml, numbered variants included: 402 cases.",
    },
    "toml": {
        "name": "toml-test",
        "tag": "v2.1.0",
        "attribution": "Copyright (c) 2018 TOML authors; MIT.",
        "selection": "LICENSE, README.md (materialized as README.upstream), tests/files-toml-1.1.0, the 680 .toml inputs it lists and the typed .json oracle of each valid input.",
    },
    "commonmark": {
        "name": "CommonMark specification",
        "tag": "0.31.2",
        "attribution": "Copyright (C) 2014-16 John MacFarlane; CC-BY-SA-4.0 (https://creativecommons.org/licenses/by-sa/4.0/). "
                       "Changes made by materialization: the 652 example pairs are extracted from spec.txt with the visible "
                       "arrow U+2192 decoded to TAB, as in the upstream test extractor. No candidate-produced HTML.",
        "selection": "LICENSE and spec.txt; the Markdown and expected-HTML bodies of all 652 examples are derived from spec.txt.",
    },
    "csv-spectrum": {
        "name": "csv-spectrum",
        "attribution": "Max Ogden; package.json declares BSD-2-Clause.",
        "selection": "All twelve CSV files and their JSON expectations; package.json for the licence declaration.",
    },
    "xml": {
        "name": "W3C XML Conformance Test Suite",
        "attribution": "Copyright (C) 1998 James Clark; the W3C suite also includes Sun Microsystems, Fuji Xerox, OASIS/NIST, IBM and Edinburgh contributors. Individual files retain their notices.",
        "selection": "Mandatory namespace-enabled XML 1.0 Fifth Edition and Namespaces 1.0 cases whose document entity determines well-formedness without reading an external resource. Internal subsets, incompatible encodings and references to externally declared entities are counted separately as boundary controls. The case manifest accounts for the remaining catalog entries by collection and reason.",
    },
}
# Every pinned input is selected. Restrictions are authored from upstream
# test.event / input syntax, never from a ReGen parse or serialization result.
YAML_RESTRICTIONS = {
    "BEC7": "The selected profile admits YAML 1.1/1.2 directives only; this valid higher-minor-version attempt uses %YAML 1.3, whose warning/compatibility recommendation is not implemented.",
}
for ident in (
    "35KP 5TYM 6WLZ 6XDY 6ZKB 7Z25 9DXL 9KAX 9WXW JHB9 KSS4 L383 M7A3 "
    "NKF9 PUW8 RZT7 U9NS UT92 W4TN"
).split():
    YAML_RESTRICTIONS[ident] = "Upstream +DOC events describe multiple documents; the selected profile admits one document."
for ident in (
    "2XXW 565N 6CK3 7FWL C4HZ CC74 CUP7 J7PZ M5C3 P76L UGM3 Z67P Z9M4"
).split():
    YAML_RESTRICTIONS[ident] = "Upstream events contain non-core/application tags; the selected profile admits only core scalar/map/seq tags and the non-specific ! tag."
for ident in (
    "2JQS 4FJ6 6BFJ 6M2F 6PBE 9MMW CFD4 DFF7 FH7J FRK4 KK5P LX3P "
    "M2N8/00 M2N8/01 M5DY NHX8 PW8X Q9WF RZP5 S3PD SBG9 SM9W/01 "
    "UKK6/00 V9D5 X38W XW4D"
).split():
    YAML_RESTRICTIONS[ident] = "Upstream mapping-key events contain null or collection keys; the selected profile requires string keys (no coercion)."
# Held conflicts do not alter upstream dispositions or replace any oracle.
YAML_ORACLE_CONFLICTS = {
    "JEF9/02": {
        "reason": "The upstream EOF variant inherits a newline-terminated oracle, but YAML 1.2.2 productions 70/168 require physical empty-line breaks; the header break is not content. Held for maintainer resolution; the original oracle is unchanged.",
        "specification": "https://yaml.org/spec/1.2.2/#8112-block-chomping-indicator",
        "upstream_source": "https://github.com/yaml/yaml-test-suite/blob/da267a5c4782e7361e82889e76c0dc7df0e1e870/src/JEF9.yaml",
    },
    "L24T/01": {
        "reason": "The upstream EOF variant repeats a newline-terminated oracle, but YAML 1.2.2 production 165 permits EOF without a final LF; spaces beyond indentation remain content. Held for maintainer resolution; the original oracle is unchanged.",
        "specification": "https://yaml.org/spec/1.2.2/#8112-block-chomping-indicator",
        "upstream_source": "https://github.com/yaml/yaml-test-suite/blob/da267a5c4782e7361e82889e76c0dc7df0e1e870/src/L24T.yaml",
    },
}
JSON_RESTRICTIONS = {
    "y_object_duplicated_key.json": ("invalid_input", "Unique decoded member names are required by the selected profile, not RFC 8259 syntax."),
    "y_object_duplicated_key_and_value.json": ("invalid_input", "Unique decoded member names are required even when duplicate values agree."),
    "i_structure_500_nested_arrays.json": ("limit_exceeded", "This fixture exceeds the explicitly selected Limits::bounded() depth of 64."),
    "n_structure_100000_opening_arrays.json": ("limit_exceeded", "Depth admission at 64 precedes discovery of the missing closing delimiters."),
    "n_structure_open_array_object.json": ("limit_exceeded", "Depth admission at 64 precedes discovery of the missing closing delimiters."),
}
NOTICE = """UPSTREAM CONFORMANCE TEST MATERIAL: PINS ONLY

This directory holds no upstream test material. It holds pins:

- sources.json: per suite, the source repository, exact revision, archive URL,
  archive size and SHA-256, license and attribution;
- <suite>/files.json: the path, size and SHA-256 of every file a
  materialization contains, and the archive member each one comes from;
- <suite>/cases.json: ReGen-authored case selection, profile metadata and
  digest bindings, under ReGen's Apache-2.0 terms.

`python3 scripts/materialize_upstream.py` downloads the pinned archives,
verifies them and writes the material into the git-ignored .regen-upstream/
directory at the repository root. A materialized copy is third-party material
under the terms below, not ReGen's Apache-2.0 grant; each suite's upstream
LICENSE file is materialized with it.

json: JSONTestSuite test_parsing files, Copyright (c) 2016 Nicolas Seriot,
under the MIT license. Its README.upstream explains y_/n_/i_ classifications.
Source: https://github.com/nst/JSONTestSuite/tree/1ef36fa01286573e846ac449e8683f8833c5b26a

yaml: yaml-test-suite data, Copyright (c) 2016-2020 Ingy döt Net, under the
MIT license. The license text comes from the same project's pinned main source
because the data branch omits the notice.
Source: https://github.com/yaml/yaml-test-suite/tree/6ad3d2c62885d82fc349026c136ef560838fdf3d

toml: toml-test v2.1.0 tests selected by files-toml-1.1.0, Copyright (c) 2018
TOML authors, under the MIT license.
Source: https://github.com/toml-lang/toml-test/tree/08ed8697864548b3cdb4b8decbf496bef47e1c82

commonmark: the CommonMark 0.31.2 specification (spec.txt) and the Markdown and
expected-HTML example pairs extracted from it are Copyright (C) 2014-16 John
MacFarlane, under Creative Commons Attribution-ShareAlike 4.0 International
(CC-BY-SA-4.0): https://creativecommons.org/licenses/by-sa/4.0/
Source: https://github.com/commonmark/commonmark-spec/tree/9103e341a973013013bb1a80e13567007c5cef6f
Changes made by materialization: example bodies are extracted from spec.txt;
the visible arrow U+2192 is decoded to TAB as in the upstream test extractor.
Expected HTML is copied from the specification, not generated by ReGen.
commonmark/cases.json keeps each example's section name and line numbers as
references and holds no example text. The complete upstream LICENSE also
describes the separate licenses for upstream test software; none of that
software is selected.

A profile-specific rejection is not an upstream language failure; unselected
YAML cases are not reported as passing.

csv-spectrum, commit d30e80f8b99d2eecb3778f1d7b9ed1cb425502ec: Max Ogden; package.json declares BSD-2-Clause. No corpus file is distributed here.
xml: W3C XML Conformance Test Suite, release 20130923. XMLTEST: Copyright (C) 1998 James Clark;
the materialized readme.html permits internal use and modification, and redistribution only of the
unmodified xmltest.zip. The University of Edinburgh test cases retain their contributors' terms.
The Sun, OASIS/NIST, Fuji Xerox and IBM collections retain the notices in their
original files and catalogs; ibm_oasis_readme.txt is materialized with the IBM cases.
Only paths, digests and case classifications are carried here.
Source: https://www.w3.org/XML/Test/xmlts20130923.tar.gz
"""
XML_POPULATION = "All mandatory, namespace-enabled XML 1.0 Fifth Edition and Namespaces 1.0 cases with a UTF-8 document entity whose well-formedness can be decided without reading a DTD or external entity. Invalid means invalid against a DTD, not necessarily malformed. Separately counted negative controls stop at an internal subset, encoding boundary, or reference to an entity declared only externally. Optional-error and other-edition cases have no mandatory outcome here."


def csv_cases(members, get, bind):
    cases = []
    for path in sorted(p for p in members("csv-spectrum") if p.startswith("csvs/") and p.endswith(".csv")):
        stem = Path(path).stem
        oracle = f"json/{stem}.json"
        source = {"upstream_expectation": "JSON records"}
        if stem == "location_coordinates":
            source["profile_restriction"] = "csv_quote: a quote occurs in an unquoted coordinate field"
        cases.append({"id": "csv-spectrum/" + stem, "profile": "csv-rfc4180-header-utf8",
                      "input": bind("csv-spectrum/" + path, get("csv-spectrum", path), path),
                      "oracle": bind("csv-spectrum/" + oracle, get("csv-spectrum", oracle), oracle),
                      "expected_disposition": "invalid_input" if "profile_restriction" in source else "completed", "source": source})
    if len(cases) != 12:
        raise ValueError("csv-spectrum case population differs")
    return cases, {"population": "every csvs/*.csv and corresponding json/*.json",
                   "upstream_cases": len(cases), "selected_cases": len(cases), "not_selected": []}


def xml_cases(get, bind):
    """Walk the pinned entity declarations in order. Never expand a DTD or resolve a URI."""
    overrides = json.loads(Path(__file__).with_name("xml_outcomes.json").read_text(encoding="utf-8"))
    cases, collections = [], {}

    def record(member):
        return bind("xml/" + member.removeprefix("xmltest/"), get("xml", member), member, "xmlts")

    for member in ("testcases.dtd", "xmltest/canonxml.html", "ibm/ibm_oasis_readme.txt", "xmlconf.xml"):
        record(member)
    catalogs = re.findall(rb'<!ENTITY\s+\S+\s+SYSTEM\s+"([^"]+)"', get("xml", "xmlconf.xml"))
    for catalog in catalogs:
        path = catalog.decode("ascii")
        record(path)
        collection = path.rsplit("/", 1)[0]
        counts = collections.setdefault(collection, {})
        # These catalogs include fragments with multiple roots. Only read TEST start tags.
        data = re.sub(rb"<!--.*?-->", b"", get("xml", path), flags=re.S)
        for tag in re.findall(rb"<TEST\s+([^>]+)>", data):
            attrs = dict(re.findall(r"""(\w+)\s*=\s*["']([^"']+)["']""", tag.decode("ascii")))
            ident, kind = attrs["ID"], attrs["TYPE"]
            member = collection + "/" + attrs["URI"]
            if ("5" not in attrs.get("EDITION", "5").split() or "1.0" not in attrs.get("VERSION", "1.0").split()
                    or attrs.get("RECOMMENDATION") in {"NS1.1", "XML1.1"}):
                reason = "different edition or recommendation"
            elif attrs.get("NAMESPACE") == "no":
                reason = "namespace processing disabled"
            elif kind == "error":
                reason = "no mandatory outcome"
            else:
                document = get("xml", member)
                subset = re.search(rb"<!DOCTYPE[^>]*\[", re.sub(rb"<\?.*?\?>", b"", document, flags=re.S))
                # The profile stops before reading an internal subset. Some malformed
                # documents fail earlier. Those diagnostics are authored by case ID.
                default = ("xml_internal_subset" if subset else "xml_syntax") if kind == "not-wf" else "accepted"
                expected = overrides["diagnostics"].get(ident, default)
                if ident in overrides["external_faults"]:
                    reason = "external entity fault"
                elif kind != "not-wf" and document.startswith((b"\xff\xfe", b"\xfe\xff")):
                    reason = "other encoding"
                elif kind != "not-wf" and subset:
                    reason = "internal subset"
                else:
                    if kind != "not-wf":
                        reason = "read" if expected == "accepted" else "external entity boundary"
                    elif expected in ("utf8", "xml_encoding"):
                        reason = "encoding boundary"
                    else:
                        reason = "subset boundary" if expected == "xml_internal_subset" else "well-formedness"
                    case = {"id": ident, "collection": collection, "input": record(member), "upstream": kind, "expected": expected}
                    if expected == "accepted" and "OUTPUT" in attrs:
                        case["output"] = record(collection + "/" + attrs["OUTPUT"])
                        case["oracle"] = overrides["oracles"][ident]
                        if case["oracle"] == "external-default-attribute":
                            case["default_attribute"] = overrides["default_attribute"][ident]
                    if ident in overrides["reason"]:
                        case["reason"] = overrides["reason"][ident]
                        if ident in ("not-wf-sa-052", "ibm-not-wf-P26-ibm26n01.xml"):  # Preserve the original field order.
                            case = {"id": ident, "reason": case["reason"], **case}
                    cases.append(case)
            counts[reason] = counts.get(reason, 0) + 1
    if len(cases) != 1137 or len({case["id"] for case in cases}) != len(cases):
        raise ValueError("XML case population differs")
    return cases, {"selected_cases": len(cases), "population": XML_POPULATION, "collections": collections}


def sha(data):
    return hashlib.sha256(data).hexdigest()


def import_pins(origin, output):
    if output.exists():
        raise SystemExit("Output must be new; refusing to overwrite existing pins")
    archives, sizes = {}, {}
    for name, (_, _, digest, _) in SOURCES.items():
        archive = origin / (name + ".tar.gz")
        if archive.stat().st_size > 64 * 1024 * 1024:
            raise ValueError(f"{name}: archive above the size bound")
        data = archive.read_bytes()
        if sha(data) != digest:
            raise ValueError(f"{name}: archive differs from pinned supplied bytes")
        sizes[name] = len(data)
        archives[name] = tarfile.open(archive)
    license_bytes = (origin / "yaml-license").read_bytes()
    if sha(license_bytes) != YAML_LICENSE_SHA256:
        raise ValueError("YAML license differs from pinned supplied bytes")
    output.mkdir(parents=True)
    files = {name: [] for name in SOURCES}

    def get(suite, relative):
        root = archives[suite].getmembers()[0].name.split("/")[0]
        member = archives[suite].getmember(root + "/" + relative)
        if not member.isreg() or member.size > 16 * 1024 * 1024:
            raise ValueError(f"{suite}: selected member is not a bounded regular file: {relative}")
        return archives[suite].extractfile(member).read()

    def members(suite):
        return [m.name.split("/", 1)[1] for m in archives[suite].getmembers() if m.isfile()]

    def bind(relative, data, member, archive="source", **derivation):
        """Record one materialized file; its bytes stay upstream."""
        suite = relative.split("/", 1)[0]
        binding = {"path": relative, "bytes": len(data), "sha256": sha(data)}
        files[suite].append({**binding, "archive": archive, **({"member": member} if member else {}), **derivation})
        return binding

    def write(relative, data):
        target = output / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)

    def dump(relative, value):
        write(relative, (json.dumps(value, ensure_ascii=False, indent=2) + "\n").encode())

    def manifest(suite, cases, matching):
        dump(suite + "/cases.json", {"format": "regen.case-manifest/1", "case_matching": matching, "cases": cases})

    licenses = {name: bind(name + "/LICENSE", license_bytes, None, "license") if name == "yaml"
                else bind(name + "/LICENSE", get(name, "LICENSE"), "LICENSE") for name in SOURCES if name not in ("xml", "csv-spectrum")}
    licenses["csv-spectrum"] = bind("csv-spectrum/package.json", get("csv-spectrum", "package.json"), "package.json")
    licenses["xml"] = bind("xml/readme.html", get("xml", "xmltest/readme.html"), "xmltest/readme.html", "xmlts")

    cases = []
    paths = sorted(p for p in members("json") if p.startswith("test_parsing/") and p.endswith(".json"))
    for path in paths:
        name = Path(path).name
        upstream = {"y": "accept", "n": "reject", "i": "implementation_defined"}[name[0]]
        expected = {"accept": "completed", "reject": "invalid_input", "implementation_defined": "implementation_defined"}[upstream]
        source = {"upstream_path": path, "upstream_expectation": upstream}
        if name in JSON_RESTRICTIONS:
            expected, source["profile_restriction"] = JSON_RESTRICTIONS[name]
        cases.append({"id": "JSONTestSuite/" + name, "profile": "json-rfc8259-unique-utf8",
                      "input": bind("json/" + path, get("json", path), path),
                      "expected_disposition": expected, "source": source})
    bind("json/README.upstream", get("json", "README.md"), "README.md")
    manifest("json", cases, {"population": "all test_parsing/*.json", "upstream_cases": len(paths), "selected_cases": len(cases), "not_selected": []})

    cases = []
    all_yaml = sorted(p for p in members("yaml") if p.endswith("/in.yaml"))
    for path in all_yaml:
        ident = path[:-len("/in.yaml")]
        prefix = ident + "/"
        available = [p for p in members("yaml") if p.startswith(prefix)]
        error = prefix + "error" in available
        source = {"upstream_path": path, "upstream_expectation": "reject" if error else "accept"}
        if ident in YAML_RESTRICTIONS:
            source["profile_restriction"] = YAML_RESTRICTIONS[ident]
        if ident in YAML_ORACLE_CONFLICTS:
            source["upstream_oracle_conflict"] = YAML_ORACLE_CONFLICTS[ident]
        for member in available:
            binding = bind("yaml/" + member, get("yaml", member), member)
            if member.endswith("in.json"):
                source["typed_oracle"] = binding
            elif member.endswith("test.event"):
                source["event_oracle"] = binding
            elif member == prefix + "===":
                # The upstream title stays upstream; only its binding is kept.
                source["title_file"] = binding
        cases.append({"id": "yaml-test-suite/" + ident, "profile": "yaml12-core-single-string-keys",
                      "input": {"path": "yaml/" + path, "bytes": len(get("yaml", path)), "sha256": sha(get("yaml", path))},
                      "expected_disposition": "invalid_input" if error or ident in YAML_RESTRICTIONS else "completed", "source": source})
    manifest("yaml", cases, {"population": "all data-branch in.yaml files, including numbered variants",
                              "upstream_cases": len(all_yaml), "selected_cases": len(cases),
                              "selection": "All 402 pinned inputs, including numbered variants. Upstream error markers, in.json values and test.event evidence; explicit single-document, string-key, core-tag and version profile restrictions.",
                              "held_upstream_oracle_conflicts": list(YAML_ORACLE_CONFLICTS),
                              "not_selected": []})

    cases = []
    version_list = get("toml", "tests/files-toml-1.1.0")
    bind("toml/files-toml-1.1.0", version_list, "tests/files-toml-1.1.0")
    for path in sorted(p for p in version_list.decode().splitlines() if p.endswith(".toml")):
        valid = path.startswith("valid/")
        source = {"upstream_path": "tests/" + path, "upstream_expectation": "accept" if valid else "reject"}
        if valid:
            oracle = path[:-5] + ".json"
            source["typed_oracle"] = bind("toml/" + oracle, get("toml", "tests/" + oracle), "tests/" + oracle)
        cases.append({"id": "toml-test/" + path, "profile": "toml11", "input": bind("toml/" + path, get("toml", "tests/" + path), "tests/" + path),
                      "expected_disposition": "completed" if valid else "invalid_input", "source": source})
    bind("toml/README.upstream", get("toml", "README.md"), "README.md")
    manifest("toml", cases, {"population": "every .toml listed in upstream files-toml-1.1.0 (JSON entries are oracles, not extra tests)",
                              "upstream_cases": len(cases), "selected_cases": len(cases), "not_selected": []})

    # Same framing and visible-arrow-to-tab decoding as upstream get_tests().
    # The expected HTML is copied from the specification, never rendered here.
    spec = get("commonmark", "spec.txt")
    bind("commonmark/spec.txt", spec, "spec.txt")
    cases, markdown, html = [], [], []
    state, heading, start = 0, "", 0
    for number, line in enumerate(spec.decode().splitlines(keepends=True), 1):
        stripped = line.strip()
        if stripped == "`" * 32 + " example":
            state, start = 1, number
        elif state == 2 and stripped == "`" * 32:
            example = len(cases) + 1
            ident = str(example).zfill(3)
            derivation = {"derive": "commonmark-example", "example": example}
            cases.append({"id": "CommonMark-0.31.2/" + ident, "profile": "commonmark0312",
                          "input": bind("commonmark/examples/" + ident + ".md", "".join(markdown).replace("→", "\t").encode(), "spec.txt", **derivation, part="markdown"),
                          "oracle": bind("commonmark/examples/" + ident + ".html", "".join(html).replace("→", "\t").encode(), "spec.txt", **derivation, part="html"),
                          "expected_disposition": "completed",
                          "source": {"upstream_path": "spec.txt", "upstream_expectation": "accept", "section": heading, "start_line": start, "end_line": number}})
            state, markdown, html = 0, [], []
        elif stripped == "." and state == 1:
            state = 2
        elif state == 1:
            markdown.append(line)
        elif state == 2:
            html.append(line)
        elif re.match(r"#+ ", line):
            heading = re.sub(r"#+ ", "", line).strip()
    if state or len(cases) != 652:
        raise ValueError("CommonMark source example population differs")
    manifest("commonmark", cases, {"population": "all 652 official CommonMark 0.31.2 spec examples", "upstream_cases": 652,
                                    "selected_cases": 652, "not_selected": [], "comparison": "regen-render/tests/upstream_commonmark.rs compares original and normalized Markdown HTML to the materialized official expected HTML using existing html5ever tree semantics; original oracle bytes are pinned by digest."})

    manifest("csv-spectrum", *csv_cases(members, get, bind))
    manifest("xml", *xml_cases(get, bind))

    suites = []
    for name, (repo, rev, digest, license_id) in SOURCES.items():
        pinned = [{"id": "xmlts" if name == "xml" else "source", "kind": "tar.gz", "url": ARCHIVES[name], "bytes": sizes[name], "sha256": digest}]
        if name == "yaml":
            pinned.append({"id": "license", "kind": "file", "url": ARCHIVES["yaml-license"],
                           "bytes": len(license_bytes), "sha256": YAML_LICENSE_SHA256})
        details = DETAILS[name]
        suites.append({"suite": name, "name": details["name"],
                       **({"repository": repo, "release": rev} if name == "xml" else {"repository": "https://github.com/" + repo, "revision": rev}),
                       **({"tag": details["tag"]} if "tag" in details else {}),
                       "license": license_id, "attribution": details["attribution"], "license_file": licenses[name],
                       "archives": pinned, "selection": details["selection"],
                       "files": name + "/files.json", "cases": name + "/cases.json"})
        entries = sorted(files[name], key=lambda entry: entry["path"])
        if len({entry["path"] for entry in entries}) != len(entries):
            raise ValueError(f"{name}: a materialized path is bound twice")
        if name in ("csv-spectrum", "xml"):
            dump(name + "/files.json", {"format": "regen.upstream-files/1", "suite": name, "count": len(entries),
                                        "bytes": sum(entry["bytes"] for entry in entries), "files": entries})
            continue
        # One entry per line: a reviewable digest manifest, still plain JSON.
        lines = ",\n".join("    " + json.dumps(entry, ensure_ascii=False) for entry in entries)
        header = json.dumps({"format": "regen.upstream-files/1", "suite": name, "count": len(entries),
                             "bytes": sum(entry["bytes"] for entry in entries)}, ensure_ascii=False, indent=2)[:-2]
        write(name + "/files.json", (header + ',\n  "files": [\n' + lines + "\n  ]\n}\n").encode())
    sources = json.dumps({"format": "regen.upstream-pins/1", "materializer": "scripts/materialize_upstream.py", "suites": suites},
                         ensure_ascii=False, indent=2)
    # The original XML entry keeps the two digest bindings on single lines.
    xml = next(pin for pin in suites if pin["suite"] == "xml")
    for key in ("license_file", "archives"):
        value = xml[key]
        expanded = json.dumps(value, indent=2).replace("\n", "\n      ")
        sources = sources.replace(expanded, json.dumps(value, separators=(",", ":")))
    write("sources.json", (sources + "\n").encode())
    write("NOTICE", NOTICE.encode())
    for archive in archives.values():
        archive.close()


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit(__doc__)
    import_pins(*map(Path, sys.argv[1:]))
