#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Generate one large input of a requirements format or of JSON, to measure how far records reach.

The tracked example `examples/transformations/inputs/requirements/lock.*` is the template: the
generated file is that example with further requirements of the same shape, each with its own id,
until the file has the requested size. The text of a requirement is drawn from a fixed word list by
a seeded generator, so the same arguments give the same bytes. Generated files are measurement
inputs: write them outside the repository and delete them when measured.

    generate_requirements_inputs.py --format reqif|rst-needs|sysml|json --bytes N --output FILE
        [--text-bytes 160] [--seed 1]

`--text-bytes` sets the length of each requirement's text, and with it the density of the file:
typed values a mebibyte. RST is read with the `ubproject.toml` beside the template.
"""
import argparse
import pathlib
import random
import sys

TEMPLATES = pathlib.Path(__file__).resolve().parent.parent / "examples" / "transformations" / "inputs" / "requirements"
WORDS = ("the controller shall report engage release monitor lock state command cycle within before after "
         "each every fault timeout sensor actuator supply voltage temperature range limit value signal bus "
         "frame message diagnostic record store clear reset startup shutdown mode transition safe degraded "
         "operator request confirm reject retry interval milliseconds seconds counter threshold exceeds").split()


def sentence(rng: random.Random, length: int) -> str:
    """Words up to `length` characters: letters, digits and spaces only, so every format carries it unescaped."""
    parts, size = ["The", "controller", "shall"], 20
    while size < length:
        word = rng.choice(WORDS) if rng.random() > 0.08 else str(rng.randrange(1, 5000))
        parts.append(word)
        size += len(word) + 1
    return " ".join(parts)[:max(length, 24)].rstrip() + "."


def reqif(count_hint, rng, text_bytes, target):
    template = (TEMPLATES / "lock.reqif").read_text(encoding="utf-8")
    # The generated objects follow the template's two requirements, before its verification case: the order of the
    # objects is the order of the documents that hold them, which a conversion through another format rebuilds.
    objects_end = template.index('        <SPEC-OBJECT IDENTIFIER="test_lock_engages_within_200_ms"')
    children_end = template.index("          </CHILDREN>")
    assert children_end > objects_end
    head, middle, tail = template[:objects_end], template[objects_end:children_end], template[children_end:]
    stamp = 'LAST-CHANGE="2026-11-11T09:00:00Z"'
    objects, hierarchy, size, number = [], [], len(template.encode()), 0
    while size < target:
        number += 1
        ident = f"GEN-R{number:07d}"
        status = rng.randrange(2)
        obj = (f'        <SPEC-OBJECT IDENTIFIER="{ident}" {stamp}>\n          <VALUES>\n'
               f'            <ATTRIBUTE-VALUE-STRING THE-VALUE="{ident}"><DEFINITION><ATTRIBUTE-DEFINITION-STRING-REF>ad.req.ReqIF.ForeignID</ATTRIBUTE-DEFINITION-STRING-REF></DEFINITION></ATTRIBUTE-VALUE-STRING>\n'
               f'            <ATTRIBUTE-VALUE-XHTML><THE-VALUE><xhtml:div>{sentence(rng, text_bytes)}</xhtml:div></THE-VALUE><DEFINITION><ATTRIBUTE-DEFINITION-XHTML-REF>ad.req.ReqIF.Text</ATTRIBUTE-DEFINITION-XHTML-REF></DEFINITION></ATTRIBUTE-VALUE-XHTML>\n'
               f'            <ATTRIBUTE-VALUE-ENUMERATION><DEFINITION><ATTRIBUTE-DEFINITION-ENUMERATION-REF>ad.req.status</ATTRIBUTE-DEFINITION-ENUMERATION-REF></DEFINITION><VALUES><ENUM-VALUE-REF>ev.status.{status}</ENUM-VALUE-REF></VALUES></ATTRIBUTE-VALUE-ENUMERATION>\n'
               f'            <ATTRIBUTE-VALUE-STRING THE-VALUE="{sentence(rng, 32)[:-1]}"><DEFINITION><ATTRIBUTE-DEFINITION-STRING-REF>ad.req.scope</ATTRIBUTE-DEFINITION-STRING-REF></DEFINITION></ATTRIBUTE-VALUE-STRING>\n'
               f'          </VALUES>\n          <TYPE><SPEC-OBJECT-TYPE-REF>ot.req</SPEC-OBJECT-TYPE-REF></TYPE>\n        </SPEC-OBJECT>\n')
        # The template's specification holds the nodes n.0 and n.1; the generated ones continue their numbering.
        node = (f'            <SPEC-HIERARCHY IDENTIFIER="LOCK-SRS.n.{number + 1}" {stamp}>\n'
                f'              <OBJECT><SPEC-OBJECT-REF>{ident}</SPEC-OBJECT-REF></OBJECT>\n            </SPEC-HIERARCHY>\n')
        objects.append(obj)
        hierarchy.append(node)
        size += len(obj) + len(node)
    return head + "".join(objects) + middle + "".join(hierarchy) + tail, number


def rst_needs(count_hint, rng, text_bytes, target):
    template = (TEMPLATES / "lock.rst").read_text(encoding="utf-8")
    at = template.index(".. _LOCK-VER:")
    blocks, size, number = [], len(template.encode()), 0
    while size < target:
        number += 1
        block = (f".. req:: {sentence(rng, 28)[:-1]}\n   :id: GEN-R{number:07d}\n   :status: {rng.choice(('draft', 'approved'))}\n"
                 f"   :priority: {rng.randrange(10)}\n\n   {sentence(rng, text_bytes)}\n\n")
        blocks.append(block)
        size += len(block)
    return template[:at] + "".join(blocks) + template[at:], number


def sysml(count_hint, rng, text_bytes, target):
    template = (TEMPLATES / "lock.sysml").read_text(encoding="utf-8")
    at = template.index("}\npackage <'LOCK-VER'>")
    blocks, size, number = [], len(template.encode()), 0
    while size < target:
        number += 1
        block = (f"    requirement <'GEN-R{number:07d}'> '{sentence(rng, 28)[:-1]}' {{\n        doc /* {sentence(rng, text_bytes)} */\n"
                 f"        attribute status = \"{rng.choice(('draft', 'approved'))}\";\n        attribute priority = {rng.randrange(10)};\n    }}\n")
        blocks.append(block)
        size += len(block)
    return template[:at] + "".join(blocks) + template[at:], number


def json_records(count_hint, rng, text_bytes, target):
    rows, size, number = [], 24, 0
    while size < target:
        number += 1
        row = (f'{{"id":"GEN-R{number:07d}","title":"{sentence(rng, 28)[:-1]}","status":"{rng.choice(("draft", "approved"))}",'
               f'"priority":{rng.randrange(10)},"text":"{sentence(rng, text_bytes)}"}}')
        rows.append(row)
        size += len(row) + 1
    return '{"requirements":[' + ",".join(rows) + "]}\n", number


FORMATS = {"reqif": reqif, "rst-needs": rst_needs, "sysml": sysml, "json": json_records}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--format", required=True, choices=sorted(FORMATS))
    parser.add_argument("--bytes", required=True, type=int, help="the least size of the file")
    parser.add_argument("--output", required=True, type=pathlib.Path)
    parser.add_argument("--text-bytes", type=int, default=160, help="characters of text a requirement")
    parser.add_argument("--seed", type=int, default=1)
    args = parser.parse_args()
    if not 1024 <= args.bytes <= 1 << 30 or not 24 <= args.text_bytes <= 16000:
        parser.error("--bytes is 1 KiB to 1 GiB and --text-bytes 24 to 16000")
    text, requirements = FORMATS[args.format](None, random.Random(args.seed), args.text_bytes, args.bytes)
    data = text.encode("utf-8")
    args.output.write_bytes(data)
    print(f"{args.output}: {len(data)} bytes, {requirements} generated requirements", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
