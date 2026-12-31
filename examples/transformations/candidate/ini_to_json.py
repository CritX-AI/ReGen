#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""A candidate INI-to-JSON adapter written outside ReGen.

ReGen cannot read INI. This script converts one INI file to JSON and says what it
did in the two records `regen measure` takes for a format it cannot read:

  OUT.json             the candidate output
  OUT.elements.json    every element of the INI file (regen.element-list/1)
  OUT.rule-trace.json  the rule of TABLE each element followed (regen.rule-trace/2)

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


def read_input(path):
    with Path(path).open("rb") as stream:
        data = stream.read((1 << 20) + 1)
    if len(data) > 1 << 20:
        raise ValueError("this example accepts inputs up to 1 MiB")
    return data


def pointer(parent, name):
    return parent + "/" + name.replace("~", "~0").replace("/", "~1")


def convert(data, rules):
    """Adapt this reader to a different format. Keep addresses and spans tied to the input."""
    table = json.loads(rules)
    if (table["format"], table["source"], table["target"]) != (
            "regen.adapter-rules/2", "ini", "json-rfc8259-unique-utf8"):
        raise ValueError("select the checked INI-to-JSON table")
    position = {}
    for index, rule in enumerate(table["rules"]):
        key = (tuple(rule["source"]), rule.get("when", ""))
        if index >= 64 or rule["universe"] != "typed_values" or key in position:
            raise ValueError(f"unexpected or ambiguous INI rule at index {index}")
        position[key] = index
    elements, claims, sections, offset = [], [], {}, 0
    section = None
    keys = set()

    def element(address, role, kind, class_, rule, value=None, span=None):
        if len(elements) >= 65536 or len(address) > 256 or (value is not None and len(value) > 65536):
            raise ValueError(f"element-list limit at byte {offset}")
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
            if not text.endswith(b"]") or not text[1:-1].strip() or b"]" in text[1:-1]:
                raise ValueError(f"invalid section at byte {start}")
            section = text[1:-1].decode()
            if section in sections:
                raise ValueError(f"duplicate section at byte {start}")
            sections[section] = []
            keys.clear()
            address = pointer("", section)
            element(address, "name", "ini/section-name", "name", "", section, (start + 1, start + len(text) - 1))
            element(address, "value", "ini/section", "map", "")
        elif text and not text.startswith(b";"):
            key, separator, raw = text.partition(b"=")
            key, value = key.rstrip(), raw.strip()
            if section is None or not key or not separator:
                raise ValueError(f"expected a key=value pair inside a section at byte {start}")
            if key in keys:
                raise ValueError(f"duplicate key at byte {start}")
            keys.add(key)
            at = start + len(text) - len(value)
            name, literal = key.decode(), value.decode()
            address = pointer(pointer("", section), name)
            kind, class_ = next(((kind, class_) for kind, class_, shape in KINDS if shape.fullmatch(value)),
                                ("ini/string", "string") if value else ("ini/empty", "string"))
            # An empty value is left out of the output, with its key: the table's two excluding rules.
            element(address, "name", "ini/key", "name", "value present" if value else "value empty",
                    name, (start, start + len(key)))
            element(address, "value", kind, class_, "", literal, (at, at + len(value)))
            if value:
                written = literal if class_ != "string" else json.dumps(literal)
                sections[section].append(f"{json.dumps(name)}:{written}")
        offset += len(line)
    body = ",".join(f"{json.dumps(name)}:{{{','.join(members)}}}" for name, members in sections.items())
    return f"{{{body}}}\n", elements, claims


def main(source, table, out):
    data, rules = read_input(source), read_input(table)
    product, elements, claims = convert(data, rules)
    by = "examples/transformations/candidate/ini_to_json.py"
    records = {
        "elements": {"format": "regen.element-list/1", "profile": "ini",
                     "artifact_sha256": hashlib.sha256(data).hexdigest(), "supplied_by": by, "elements": elements},
        "rule-trace": {"format": "regen.rule-trace/2", "table_sha256": hashlib.sha256(rules).hexdigest(),
                       "supplied_by": by, "claims": claims},
    }
    for role, record in records.items():
        Path(f"{out}.{role}.json").write_bytes((json.dumps(record, indent=1) + "\n").encode())
    Path(f"{out}.json").write_bytes(product.encode())


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit("Usage: ini_to_json.py SOURCE.ini TABLE.rules.json OUT")
    try:
        main(*sys.argv[1:])
    except (ValueError, KeyError, TypeError, OSError) as error:
        sys.exit(f"INI candidate: {error}")
