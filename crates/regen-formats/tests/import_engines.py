#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Author the pins of the reference engines: tests/engines/engines.json. Nothing is installed or executed.

Usage: python3 tests/import_engines.py NEW_OUTPUT_FILE

This is the one place that reads a package index. For each Python engine it resolves the closure of its
requirements against the PyPI JSON API (pypi.org), for each CPython minor in PYTHONS on manylinux x86_64, and
records every wheel with its URL, size, SHA-256 and the licence its metadata states. For the ReqIF schema it
follows every import and include from reqif.xsd and records each schema file with the system identifier it is
known by. The SysML v2 Pilot Implementation is its released kernel archive, as the release publishes its digest.
Requests carry a fixed user agent and nothing else. Review the result and replace tests/engines/engines.json
with it deliberately; scripts/reference_engines.py prepares the environment from these pins and refuses any
difference.
"""
import hashlib
import json
from pathlib import Path
import re
import sys
import urllib.request
from urllib.parse import urljoin, urlsplit

from pip._vendor.packaging.markers import default_environment
from pip._vendor.packaging.requirements import Requirement
from pip._vendor.packaging.specifiers import SpecifierSet
from pip._vendor.packaging.utils import canonicalize_name, parse_wheel_filename
from pip._vendor.packaging.version import Version

USER_AGENT = "regen-reference-engines"
PYTHONS = ("3.13", "3.14")
HOSTS = {"pypi.org", "files.pythonhosted.org", "www.omg.org", "www.w3.org"}
ENGINES = [
    ("docutils", "0.23", ["docutils==0.23"], "Docutils 0.23: the doctree of a reStructuredText source (docutils --writer=xml), file insertion and raw content disabled."),
    ("sphinx-needs", "9.2.0", ["sphinx-needs==9.2.0", "sphinx==9.2.0", "docutils==0.23"], "Sphinx 9.2.0 with Sphinx-Needs 9.2.0: the needs.json of one source under the same TOML configuration (sphinx-build -b needs, needs_from_toml)."),
    ("reqif", "0.1.0", ["reqif==0.1.0"], "strictdoc-project reqif 0.1.0: the objects, relations and hierarchy of a ReqIF file, reshaped into the requirements view by tests/engines/reqif_view.py."),
]
REQIF_XSD = "https://www.omg.org/spec/ReqIF/20110401/reqif.xsd"
PILOT = {"file": "jupyter-sysml-kernel-0.63.1.zip", "bytes": 126141158, "sha256": "2ab938037b8d3a02a3518019b6e81b356a994f4a5214727bfedcfd64bad25415",
         "url": "https://github.com/Systems-Modeling/SysML-v2-Pilot-Implementation/releases/download/2026-09.1/jupyter-sysml-kernel-0.63.1.zip"}


def get(url):
    parts = urlsplit(url)
    if parts.scheme != "https" or parts.hostname not in HOSTS:
        raise ValueError(f"not a pinned host: {url}")
    with urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": USER_AGENT, "Accept": "*/*"}), timeout=120) as response:
        return response.read()


def environment(minor):
    env = default_environment()
    env.update({"python_version": minor, "python_full_version": minor + ".0", "implementation_name": "cpython", "platform_python_implementation": "CPython",
                "sys_platform": "linux", "platform_system": "Linux", "os_name": "posix", "platform_machine": "x86_64", "extra": ""})
    return env


def wheel(files, minor):
    """The wheel of one release for this interpreter on manylinux x86_64: a pure wheel, else the binary one built against the oldest glibc."""
    tag, best = "cp" + minor.replace(".", ""), None
    for file in files:
        if file["packagetype"] != "bdist_wheel" or file.get("yanked"):
            continue
        for found in parse_wheel_filename(file["filename"])[3]:
            pure = found.platform == "any" and found.abi == "none" and found.interpreter in {"py3", "py2.py3", tag}
            glibc = re.search(r"manylinux(?:_(\d+)_(\d+)|2014|1|2010)_x86_64", found.platform)
            binary = glibc and (found.interpreter == tag and found.abi in {tag, "abi3", "none"} or found.abi == "abi3" and found.interpreter.startswith("cp3") and int(found.interpreter[3:]) <= int(minor.split(".")[1]))
            if pure or binary:
                rank = (0, 0) if pure else (1, int(glibc.group(2) or 17))
                if best is None or rank < best[0]:
                    best = (rank, file)
    return best and best[1]


def resolve(roots, minor, cache):
    env, chosen, specifiers, pending = environment(minor), {}, {}, [Requirement(root) for root in roots]
    while pending:
        requirement = pending.pop(0)
        if requirement.marker is not None and not requirement.marker.evaluate(env):
            continue
        name = canonicalize_name(requirement.name)
        specifiers[name] = specifiers.get(name, SpecifierSet()) & requirement.specifier
        if name in chosen:
            if not specifiers[name].contains(chosen[name]["version"], prereleases=False):
                raise ValueError(f"{name} {chosen[name]['version']} conflicts with {requirement}")
            continue
        index = cache.setdefault(name, None) or cache.__setitem__(name, json.loads(get(f"https://pypi.org/pypi/{name}/json"))) or cache[name]
        versions = sorted((Version(version) for version in index["releases"]), reverse=True)
        for version in versions:
            if version.is_prerelease or not specifiers[name].contains(version):
                continue
            file = wheel(index["releases"][str(version)], minor)
            if file is None or (file.get("requires_python") and not SpecifierSet(file["requires_python"]).contains(minor + ".0")):
                continue
            detail = cache.setdefault((name, str(version)), None) or cache.__setitem__((name, str(version)), json.loads(get(f"https://pypi.org/pypi/{name}/{version}/json"))["info"]) or cache[(name, str(version))]
            chosen[name] = {"version": str(version), "file": file, "info": detail}
            pending.extend(Requirement(text) for text in detail.get("requires_dist") or [])
            break
        else:
            raise ValueError(f"no wheel of {name} satisfies {specifiers[name]} for CPython {minor}")
    return chosen


def stated_licence(info):
    classifiers = [text.split(" :: ")[-1] for text in info.get("classifiers") or [] if text.startswith("License :: ")]
    stated = info.get("license_expression") or (info.get("license") if info.get("license") and len(info["license"]) <= 80 else None) or "; ".join(classifiers)
    return stated or "not stated in the package metadata"


def schemas():
    """reqif.xsd and everything it imports or includes, each under the system identifier it is referred to by."""
    found, pending = {}, [(REQIF_XSD.replace("https://", "http://"), REQIF_XSD)]
    while pending:
        system, url = pending.pop(0)
        if system in found:
            continue
        data = get(url)
        # Kept under host and path, so that a schema's relative includes resolve beside it as they do upstream.
        found[system] = {"file": system.removeprefix("http://"), "system_id": system, "url": url, "bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}
        for location in re.findall(rb'schemaLocation\s*=\s*"([^"]+)"', data):
            target = urljoin(system, location.decode())
            pending.append((target, target.replace("http://", "https://")))
    return list(found.values())


def main():
    if len(sys.argv) != 2 or Path(sys.argv[1]).exists():
        raise SystemExit(__doc__)
    cache, engines = {}, []
    for name, version, roots, gives in ENGINES:
        artifacts = {}
        for minor in PYTHONS:
            for package, pick in sorted(resolve(roots, minor, cache).items()):
                file = pick["file"]
                entry = artifacts.setdefault(file["filename"], {"package": package, "version": pick["version"], "file": file["filename"], "url": file["url"], "bytes": file["size"],
                                                                "sha256": file["digests"]["sha256"], "license": stated_licence(pick["info"]), "python": []})
                entry["python"].append(minor)
        for entry in artifacts.values():
            entry["python"] = "any" if entry["python"] == list(PYTHONS) else entry["python"][0] if len(entry["python"]) == 1 else entry["python"]
        engines.append({"engine": name, "version": version, "origin": f"engine:{name} {version}", "kind": "python", "requires": roots, "gives": gives,
                        "artifacts": sorted(artifacts.values(), key=lambda entry: (entry["package"], entry["file"]))})
        print(f"{name}: {len(artifacts)} wheels, {sum(entry['bytes'] for entry in artifacts.values())} bytes")
    files = schemas()
    engines.append({"engine": "xmllint-reqif", "version": "reqif.xsd 20110401", "origin": "engine:xmllint-reqif 20110401", "kind": "host-tool", "tool": "xmllint",
                    "gives": "Schema validity of a ReqIF file against the normative reqif.xsd with the XHTML driver, through xmllint of the host's libxml2 and a local XML catalog; no network.",
                    "license": "libxml2 is the host's (MIT). The schema files are under OMG and W3C terms: pinned and fetched, never carried.", "artifacts": files})
    print(f"xmllint-reqif: {len(files)} schema files, {sum(entry['bytes'] for entry in files)} bytes")
    engines.append({"engine": "sysml-v2-pilot", "version": "2026-09.1", "origin": "engine:sysml-v2-pilot 2026-09.1", "kind": "java", "java": 21,
                    "source": "https://github.com/Systems-Modeling/SysML-v2-Pilot-Implementation at tag 2026-09.1 (commit d81b2ad5016f2e2d3d4364b3d06d01d8bb12a896)",
                    "gives": "Parse and validation of a SysML v2 textual model by the Pilot Implementation's Xtext parser with the model libraries (org.omg.sysml.interactive.SysMLInteractive, "
                             "run headless from the released Jupyter kernel archive): the root elements it reads, or its errors with line and column.",
                    "license": "EPL-2.0", "artifacts": [{**PILOT, "members": ["LICENSE", "sysml/jupyter-sysml-kernel-0.63.1-all.jar", "sysml/sysml.library/"]}]})
    document = {"format": "regen.reference-engines/1", "preparer": "scripts/reference_engines.py", "pythons": list(PYTHONS), "platform": "manylinux x86_64", "engines": engines}
    Path(sys.argv[1]).write_text(json.dumps(document, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
