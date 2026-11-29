#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Expand compact conversion records to the per-unit records they stand for.

An independent statement of the three carriers (`regen.source-units.compact/2`,
`regen.dispositions.compact/2`, `regen.provenance.compact/1`): this script shares no code with the
product. The per-unit fixtures beside it were written by it from the compact fixtures; the product's
`regen_formats::records::expand_*` must write the same bytes.

    expand.py SOURCE_UNITS OUTPUT_UNITS DISPOSITIONS PROVENANCE OUT_DISPOSITIONS OUT_PROVENANCE
"""
import hashlib
import json
import struct
import sys

UNIVERSES = ["source_bytes", "lexical_trivia", "syntax", "typed_values", "domain_obligations", "program_branches"]


def dumps(value) -> str:
    return json.dumps(value, separators=(",", ":"), ensure_ascii=False)


class Table:
    """One artifact's units: a row is [universe code, occurrence, [start, end] or null, path]."""

    def __init__(self, record):
        assert record[0] == "regen.source-units.compact/2", record[0]
        self.owner, self.version = record[1], record[2]
        identity = "\0".join([self.owner["id"], self.owner["sha256"], self.version])
        self.identity = hashlib.sha256(identity.encode()).hexdigest()
        self.rows = {(row[0], row[1]): row for row in record[3:]}
        assert len(self.rows) == len(record) - 3, "an occurrence is stated once"

    def span(self, start, end):
        return {"artifact_id": self.owner["id"], "sha256": self.owner["sha256"], "start": start, "end": end}

    def unit(self, reference: str):
        """The UnitRef of `owner/universe/occurrence`; its identity is the regen.unit/1 digest of what it states."""
        _, code, occurrence = (int(part) for part in reference.split("/"))
        universe, _, span, path = self.rows[(code, occurrence)]
        name = UNIVERSES[universe].encode()
        framed = b"regen.unit/1\0" + self.identity.encode() + struct.pack("<Q", len(name)) + name + struct.pack("<Q", occurrence)
        framed += b"\x01" + struct.pack("<QQ", span[0], span[1]) if span is not None else b"\x00"
        framed += struct.pack("<Q", len(path))
        for part in path:
            framed += struct.pack("<Q", len(part.encode())) + part.encode()
        return {"id": "u-" + hashlib.sha256(framed).hexdigest(), "universe": UNIVERSES[universe], "universe_version": self.version,
                "span": None if span is None else self.span(span[0], span[1]), "occurrence": occurrence, "path": path}


def owner(tables, artifacts, at):
    return next(table for table in tables if table.owner == artifacts[at])


def dispositions(record, source, output):
    assert record[0] == "regen.dispositions.compact/2", record[0]
    _, version, sources, outputs, reasons = record[:5]
    assert version == source.version == output.version
    rows = []
    for unit, disposition, targets, policy, reason in record[5:]:
        rows.append({"unit": owner([source], sources, int(unit.split("/")[0])).unit(unit), "disposition": disposition,
                     "outputs": [owner([output], outputs, int(target.split("/")[0])).unit(target) for target in targets], "policy": policy, "reason": reasons[reason]})
    return rows


def location(place, tables, artifacts, reasons):
    """A string is a unit (its span, or its whole artifact); four members a bare span; two an unknown origin."""
    if isinstance(place, str):
        table = owner(tables, artifacts, int(place.split("/")[0]))
        unit = table.unit(place)
        return {"kind": "known", "selector": {"span": unit["span"] or table.span(0, table.owner["bytes"]), "json_pointer": None}, "unit": unit}
    table = owner(tables, artifacts, place[0])
    if len(place) == 4:
        return {"kind": "known", "selector": {"span": table.span(place[1], place[2]), "json_pointer": place[3]}, "unit": None}
    return {"kind": "unknown", "artifact_id": table.owner["id"], "reason": reasons[place[1]]}


def provenance(record, source, output):
    assert record[0] == "regen.provenance.compact/1", record[0]
    _, version, invocation, sources, outputs, operations, reasons = record[:7]
    assert version == source.version == output.version
    edges = [{"output": location(place, [output], outputs, reasons), "sources": [location(contributor, [source], sources, reasons) for contributor in contributors],
              "relation": relation, "operation": operations[operation], "reason": reasons[reason]} for place, contributors, relation, operation, reason in record[7:]]
    return {"format": "regen.provenance/1", "invocation_sha256": invocation, "edges": edges}


def main() -> int:
    read = lambda path: json.loads(open(path, encoding="utf-8").read())
    source, output = Table(read(sys.argv[1])), Table(read(sys.argv[2]))
    open(sys.argv[5], "w", encoding="utf-8", newline="").write(dumps(dispositions(read(sys.argv[3]), source, output)))
    open(sys.argv[6], "w", encoding="utf-8", newline="").write(dumps(provenance(read(sys.argv[4]), source, output)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
