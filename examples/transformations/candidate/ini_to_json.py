#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""A candidate INI-to-JSON adapter written outside ReGen.

ReGen cannot read INI. This script converts one INI file to JSON and says what it
did in the two records `regen measure` takes for a format it cannot read:

  OUT.json             the candidate output
  OUT.elements.json    every element of the INI file (regen.element-list/1)
  OUT.rule-trace.json  the rule of TABLE each element followed (regen.rule-trace/1)

Usage: ini_to_json.py SOURCE.ini TABLE.rules.json OUT
"""
import hashlib
import json
from pathlib import Path
import re
import sys

KINDS = (("ini/integer", "number", re.compile(rb"-?(0|[1-9][0-9]*)")),
         ("ini/float", "number", re.compile(rb"-?(0|[1-9][0-9]*)\.[0-9]+")),
         ("ini/boolean", "boolean", re.compile(rb"true|false")))


def main(source, table, out):
    data, rules = Path(source).read_bytes(), Path(table).read_bytes()
    position = {(tuple(rule["source"]), rule["when"]): index
                for index, rule in enumerate(json.loads(rules)["rules"])}
    elements, claims, sections, offset = [], [], [], 0

    def element(address, role, kind, class_, rule, value=None, span=None):
        entry = {"address": address, "role": role, "kind": kind, "class": class_}
        if value is not None:
            entry.update(value=value, span={"start": span[0], "end": span[1]})
        elements.append(entry)
        path = tuple(kind.split("/")) if kind != "document" else ()
        claims.append({"address": address, "role": role, "rule": position[(path, rule)]})

    element("", "document", "document", "document", "")
    element("", "value", "ini/file", "map", "")
    for line in data.splitlines(keepends=True):
        text = line.strip()
        start = offset + len(line) - len(line.lstrip())
        if text.startswith(b"["):
            name = text[1:-1].decode()
            sections.append((name, []))
            element(f"/{name}", "name", "ini/section-name", "name", "", name, (start + 1, start + 1 + len(name)))
            element(f"/{name}", "value", "ini/section", "map", "")
        elif text and not text.startswith(b";"):
            key, _, raw = text.partition(b"=")
            key, value = key.rstrip(), raw.strip()
            at = offset + line.index(raw) + len(raw) - len(raw.lstrip()) if value else offset + len(line.rstrip())
            address = f"/{sections[-1][0]}/{key.decode()}"
            kind, class_ = next(((kind, class_) for kind, class_, shape in KINDS if shape.fullmatch(value)),
                                ("ini/string", "string") if value else ("ini/empty", "string"))
            # An empty value is left out of the output, with its key: the table's two excluding rules.
            element(address, "name", "ini/key", "name", "value present" if value else "value empty",
                    key.decode(), (start, start + len(key)))
            element(address, "value", kind, class_, "", value.decode(), (at, at + len(value)))
            if value:
                written = value.decode() if class_ != "string" else json.dumps(value.decode())
                sections[-1][1].append(f"{json.dumps(key.decode())}:{written}")
        offset += len(line)
    body = ",".join(f"{json.dumps(name)}:{{{','.join(members)}}}" for name, members in sections)
    Path(f"{out}.json").write_text(f"{{{body}}}\n", encoding="utf-8")
    by = "examples/transformations/candidate/ini_to_json.py"
    Path(f"{out}.elements.json").write_text(json.dumps({
        "format": "regen.element-list/1", "profile": "ini", "artifact_sha256": hashlib.sha256(data).hexdigest(),
        "supplied_by": by, "elements": elements}, indent=1) + "\n", encoding="utf-8")
    Path(f"{out}.rule-trace.json").write_text(json.dumps({
        "format": "regen.rule-trace/1", "table_sha256": hashlib.sha256(rules).hexdigest(),
        "supplied_by": by, "claims": claims}, indent=1) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main(*sys.argv[1:4])
