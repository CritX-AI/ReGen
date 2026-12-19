# SPDX-License-Identifier: Apache-2.0
"""Stream one reproducible engineering workload to stdout (UTF-8). See docs/agents/workload-size.md."""
import argparse
import base64
import csv
import io
import json
from pathlib import Path
import random
import sys
import zipfile

TEMPLATES = Path(__file__).parent / 'inputs' / 'requirements'
CLASSES = ('small', 'typical', 'large', 'extreme')
COUNTS = {}
for formats, counts in [
    ('reqif', (8, 250, 4000, 50000)),
    ('rst rst-needs needs-json', (8, 1500, 10000, 50000)),
    ('sysml sysml-json', (8, 250, 4000, 100000)),
    ('json xml', (8, 2000, 50000, 500000)),
    ('yaml toml', (8, 500, 5000, 50000)),
    ('jsonl csv sql-pg sql-sqlite', (8, 2205, 100000, 1000000)),
    ('commonmark html xhtml yaml-frontmatter toml-frontmatter', (8, 100, 1000, 10000)),
]:
    COUNTS.update(dict.fromkeys(formats.split(), counts))


def compact(value):
    return json.dumps(value, separators=(',', ':'), ensure_ascii=False)


def ident(i):
    return f'R{i:07}'


def links(i, density):
    return [ident((i - step) % i) for step in (1, 13, 61, 251)[:density] if i >= step]


def observations(n, seed, density):
    rng = random.Random(seed)
    for i in range(n):
        value = rng.randrange(1000)
        text = f'Module {i // 50}, channel Δ{value % 13}: verify the sensor output at {value} °C.'
        if i % 31 == 0:
            text += ' Repeat the calibration with the reference load connected.' * 16
        yield i, ident(i), text, value, links(i, density)


def attachment(i, size):
    """The bytes of object i's attachment: a reproducible binary block of `size` bytes."""
    block = random.Random(i).randbytes(min(size, 65536))
    return (block * (size // len(block) + 1))[:size] if block else b''


def reqif(out, n, seed, depth, density, width, attachments=None, embedded=None):
    # The template supplies the schema header and attribute definitions, not the population.
    template = (TEMPLATES / 'lock.reqif').read_text(encoding='utf-8')
    header = template.partition('<SPEC-OBJECTS>')[0]
    stamp = 'LAST-CHANGE="2026-11-11T09:00:00Z"'
    before, marker, after = header.partition('<SPEC-ATTRIBUTES>')
    out.write(before + marker)
    for column in range(7, width):
        out.write(f'<ATTRIBUTE-DEFINITION-STRING IDENTIFIER="ad.c{column}" LONG-NAME="channel{column}" {stamp}><TYPE><DATATYPE-DEFINITION-STRING-REF>dt.string</DATATYPE-DEFINITION-STRING-REF></TYPE></ATTRIBUTE-DEFINITION-STRING>')
    out.write(after + '<SPEC-OBJECTS>\n')

    def value_of(kind, definition, content):
        # Element order as in the template: an enumeration names its definition before its values.
        reference = f'<DEFINITION><ATTRIBUTE-DEFINITION-{kind}-REF>{definition}</ATTRIBUTE-DEFINITION-{kind}-REF></DEFINITION>'
        attributes, _, children = content.partition('>')
        if kind == 'ENUMERATION':
            return f'<ATTRIBUTE-VALUE-{kind}{attributes}>{reference}{children}</ATTRIBUTE-VALUE-{kind}>'
        return f'<ATTRIBUTE-VALUE-{kind}{attributes}>{children}{reference}</ATTRIBUTE-VALUE-{kind}>'
    for i, rid, text, value, _ in observations(n, seed, density):
        # Formatted text as exports carry it: emphasis, a list, a table on every eighth object, an embedded object on every 64th.
        media = '<xhtml:object data="attachments/calibration.png" type="image/png">plot</xhtml:object>' if not i % 64 else ''
        # An exchange that references a file of its own on every eighth object, as a packed exchange carries them.
        if attachments is not None and not i % 8:
            media += f'<xhtml:object data="attachments/{rid}.bin" type="application/octet-stream">record {rid}</xhtml:object>'
        # An embedded object carried in the exchange itself, as a data URI, on every 64th object.
        if embedded is not None and not i % 64:
            data = base64.b64encode(attachment(i, embedded)).decode('ascii')
            media += f'<xhtml:object data="data:application/octet-stream;base64,{data}" type="application/octet-stream">embedded {rid}</xhtml:object>'
        steps = f'<xhtml:ul><xhtml:li>Connect the reference load.</xhtml:li><xhtml:li>Record the output at {value} °C.</xhtml:li></xhtml:ul>'
        table = '' if i % 8 else f'<xhtml:table><xhtml:tr><xhtml:th>Load</xhtml:th><xhtml:th>Reading</xhtml:th></xhtml:tr><xhtml:tr><xhtml:td>reference</xhtml:td><xhtml:td>{value} °C</xhtml:td></xhtml:tr></xhtml:table>'
        values = [
            value_of('STRING', 'ad.req.ReqIF.ForeignID', f' THE-VALUE="{rid}">'),
            value_of('XHTML', 'ad.req.ReqIF.Text', f'><THE-VALUE><xhtml:div><xhtml:b>Calibration</xhtml:b> {text}{steps}{table}{media}</xhtml:div></THE-VALUE>'),
            value_of('ENUMERATION', 'ad.req.status', f'><VALUES><ENUM-VALUE-REF>ev.status.{value % 2}</ENUM-VALUE-REF></VALUES>'),
            value_of('XHTML', 'ad.req.ReqIF.Name', f'><THE-VALUE><xhtml:div>Channel {i}</xhtml:div></THE-VALUE>'),
            value_of('INTEGER', 'ad.req.priority', f' THE-VALUE="{value % 10}">'),
            *(value_of('STRING', f'ad.c{column}', f' THE-VALUE="{(value + column) % 100}">') for column in range(7, width)),
        ]
        out.write(f'<SPEC-OBJECT IDENTIFIER="{rid}" {stamp}><VALUES>{"".join(values)}</VALUES><TYPE><SPEC-OBJECT-TYPE-REF>ot.req</SPEC-OBJECT-TYPE-REF></TYPE></SPEC-OBJECT>\n')
    out.write('</SPEC-OBJECTS><SPEC-RELATIONS>\n')
    for i in range(n):
        for target in links(i, density):
            out.write(f'<SPEC-RELATION IDENTIFIER="L{i}-{target}" {stamp}><SOURCE><SPEC-OBJECT-REF>{ident(i)}</SPEC-OBJECT-REF></SOURCE><TARGET><SPEC-OBJECT-REF>{target}</SPEC-OBJECT-REF></TARGET><TYPE><SPEC-RELATION-TYPE-REF>rt.verifies</SPEC-RELATION-TYPE-REF></TYPE></SPEC-RELATION>\n')
    out.write('</SPEC-RELATIONS><SPECIFICATIONS>\n')
    for start in range(0, n, 4000):
        out.write(f'<SPECIFICATION IDENTIFIER="M{start}" {stamp}><CHILDREN>')
        end = min(start + 4000, n)
        for first in range(start, end, depth):
            count = min(depth, end - first)
            for k in range(first, first + count):
                if k != first:
                    out.write('<CHILDREN>')
                out.write(f'<SPEC-HIERARCHY IDENTIFIER="H{k}" {stamp}><OBJECT><SPEC-OBJECT-REF>{ident(k)}</SPEC-OBJECT-REF></OBJECT>')
            out.write('</SPEC-HIERARCHY>' + '</CHILDREN></SPEC-HIERARCHY>' * (count - 1))
        out.write('</CHILDREN><TYPE><SPECIFICATION-TYPE-REF>st.specification</SPECIFICATION-TYPE-REF></TYPE></SPECIFICATION>\n')
    out.write('</SPECIFICATIONS></REQ-IF-CONTENT></CORE-CONTENT></REQ-IF>\n')


def records(i, rid, text, value, refs, depth):
    tree = value
    for _ in range(depth):
        tree = [tree]
    # A boolean and a real beside the strings, integers and nested arrays, as configuration and data files carry them.
    return dict(id=rid, module=i // 50, text=text, priority=value % 10, verifies=refs, samples=tree,
                valid=bool(value % 7), reading=value / 4)


def yaml_entry(row):
    """One requirement as a block-style YAML sequence entry, its text as a literal block scalar."""
    lines = []
    for key, value in row.items():
        if key == 'text':
            lines.append(f'text: |-\n        {value}')
        elif isinstance(value, list) and key == 'verifies':
            lines.append('verifies: []' if not value else 'verifies:' + ''.join(f'\n        - {ref}' for ref in value))
        elif isinstance(value, list):
            inner, prefix = value, ''
            while isinstance(inner, list):
                inner, prefix = inner[0], prefix + '- '
            lines.append(f'{key}:\n        {prefix}{compact(inner)}')
        else:
            lines.append(f'{key}: {value if isinstance(value, str) and value.isalnum() else compact(value)}')
    return '    - ' + '\n      '.join(lines) + '\n'


def attachments_of(fmt, size, count=None, attachments=None):
    """The files the ReqIF exchange of `generate(..., attachments=...)` references: (name, bytes) in order."""
    n = COUNTS[fmt][CLASSES.index(size)] if count is None else count
    if fmt != 'reqif' or attachments is None:
        return
    for i in range(0, n, 8):
        yield f'attachments/{ident(i)}.bin', attachment(i, attachments)


def pack(path, fmt, size, seed=1, *, count=None, depth=None, width=None, attachments=None, embedded=None):
    """Write a packed exchange (`.reqifz`): the exchange deflated as `exchange.reqif`, each attachment stored as it is."""
    stamp = (2026, 11, 11, 9, 0, 0)
    with zipfile.ZipFile(path, 'w') as archive:
        exchange = zipfile.ZipInfo('exchange.reqif', stamp)
        exchange.compress_type = zipfile.ZIP_DEFLATED
        with archive.open(exchange, 'w') as raw:
            with io.TextIOWrapper(raw, encoding='utf-8', newline='') as text:
                generate(text, fmt, size, seed, count=count, depth=depth, width=width, attachments=attachments, embedded=embedded)
        for name, data in attachments_of(fmt, size, count, attachments):
            archive.writestr(zipfile.ZipInfo(name, stamp), data, compress_type=zipfile.ZIP_STORED)


def generate(out, fmt, size, seed=1, *, count=None, depth=None, variant=None, width=None, attachments=None, embedded=None):
    level = CLASSES.index(size)
    n = COUNTS[fmt][level] if count is None else count
    d = (2, 4, 8, 16)[level] if depth is None else depth
    density = (1, 2, 4, 4)[level]
    if n < 1 or d < 1:
        raise ValueError('count and depth must be positive')
    if width is not None and (fmt not in ('reqif', 'csv') or width < (7 if fmt == 'reqif' else 5)):
        raise ValueError('width overrides CSV columns (at least 5) or ReqIF attribute definitions (at least 7)')
    if (attachments is not None or embedded is not None) and fmt != 'reqif':
        raise ValueError('attachments and embedded objects are ReqIF workloads')
    w = out.write
    if fmt == 'reqif':
        return reqif(out, n, seed, d, density, 7 if width is None else width, attachments, embedded)
    if fmt == 'json':
        w('[' if variant == 'array' else '{"module":' * d + '{"requirements":[')
    elif fmt == 'yaml':
        w('module:\n  requirements:\n')
    elif fmt == 'needs-json':
        w('{"current_version":"1","project":"Calibration","versions":{"1":{"needs":{')
    elif fmt == 'sysml-json':
        w('[')
        elements = json.loads((TEMPLATES / 'sysml-json/elements.json').read_text())[:4]
        block = compact(elements)[1:-1]
    elif fmt in ('xml', 'xhtml'):
        w('<html xmlns="http://www.w3.org/1999/xhtml"><body>' + '<div>' * d)
    elif fmt == 'csv':
        writer = csv.writer(out)
        extra = (0, 3, 19, 51)[level] if width is None else width - 5
        writer.writerow(['id', 'module', 'text', 'priority', 'verifies'] + [f'channel_{j}' for j in range(extra)])
    elif fmt.startswith('sql-'):
        w('CREATE TABLE calibration (id INTEGER NOT NULL PRIMARY KEY, parent INTEGER, note TEXT, reading INTEGER);\n')
    elif fmt.endswith('-frontmatter'):
        w('---\ntitle: Calibration\n---\n\n' if fmt == 'yaml-frontmatter' else '+++\ntitle="Calibration"\n+++\n\n')
    for i, rid, text, value, refs in observations(n, seed, density):
        if fmt in ('json', 'jsonl', 'yaml', 'toml'):
            row = records(i, rid, text, value, refs, d)
            # TOML has no null, and a null makes every conversion to TOML a refusal for its meaning, not its size:
            # only the records bound for JSON Lines carry one.
            if fmt == 'jsonl' or variant in ('array', 'strings'):
                row['waived'] = None
            if fmt == 'toml':
                w('[[module.requirements]]\n' + ''.join(f'{k}={compact(v)}\n' for k, v in row.items()))
            elif fmt == 'yaml':
                w(yaml_entry(row))
            else:
                if fmt == 'jsonl' and variant == 'strings':
                    row = {k: v if isinstance(v, str) else compact(v) for k, v in row.items()}
                w((',' if fmt == 'json' and i else '') + compact(row) + '\n')
        elif fmt == 'csv':
            writer.writerow([rid, i // 50, text, value, ';'.join(refs)] + [(value + j) % 100 for j in range(extra)])
        elif fmt in ('xml', 'xhtml', 'html'):
            w(f'<p><strong>{rid}</strong> {text} <a href="#{refs[0] if refs else rid}">calibration</a></p>\n')
        elif fmt.startswith('sql-'):
            w(f"INSERT INTO calibration VALUES ({i},{max(0, i - 13)},'{text}',{value});\n")
        elif fmt == 'rst-needs':
            if i % 50 == 0:
                w(f'.. _M{i}:\n\nModule {i}\n' + '=' * len(f'Module {i}') + '\n\n')
            w(f'.. req:: Channel {i}\n   :id: {rid}\n   :priority: {value % 10}\n')
            if refs:
                w('   :verifies: ' + '; '.join(refs) + '\n')
            w(f'\n   **Calibration**: {text}\n\n')
        elif fmt == 'needs-json':
            w((',' if i else '') + compact(rid) + ':' + compact(dict(id=rid, type='req', title=f'Channel {i}', content=text, priority=value % 10, verifies=refs)))
        elif fmt == 'sysml':
            if i % 50 == 0:
                w(f"package <'M{i}'> 'Module {i}' {{\n")
                for k in range(1, d):
                    w(f'package Sub{k} {{\n')
            w(f"requirement <'{rid}'> 'Channel {i}' {{ doc /* {text} */ attribute priority = {value % 10}; }}\n")
            if i % 10 == 0:
                w(f"verification <'V{i}'> {{ objective {{ verify '{rid}'; }} }}\n")
            if (i + 1) % 50 == 0 or i + 1 == n:
                w('}\n' * d)
        elif fmt == 'sysml-json':
            chunk = block
            for j, element in enumerate(elements):
                chunk = chunk.replace(element['@id'], f'00000000-0000-4000-8000-{4*i+j:012x}')
            w((',' if i else '') + chunk.replace('"R1"', compact(rid)).replace('"Pump"', compact(f'Channel {i}')).replace('"Supply water."', compact(text)))
        elif fmt == 'rst':
            w(f'Channel {i}\n' + '-' * len(f'Channel {i}') + f'\n\n**{rid}**: {text}\n\n')
        else:
            w(f'## Channel {i}\n\n**{rid}**: {text}\n\n' + '> ' * d + f'[Calibration](#{refs[0] if refs else rid})\n\n')
    if fmt == 'json':
        w(']\n' if variant == 'array' else ']' + '}' * (d + 1) + '\n')
    elif fmt == 'needs-json':
        w('},"needs_amount":' + str(n) + ',"needs_schema":{"properties":{"verifies":{"field_type":"links","type":"array","items":{"type":"string"},"default":[]}}}}}}\n')
    elif fmt == 'sysml-json':
        w(']\n')
    elif fmt in ('xml', 'xhtml'):
        w('</div>' * d + '</body></html>\n')


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('format', choices=COUNTS)
    p.add_argument('size', choices=CLASSES)
    p.add_argument('--seed', type=int, default=1)
    p.add_argument('--count', type=int)
    p.add_argument('--depth', type=int)
    p.add_argument('--width', type=int, help='CSV column or ReqIF attribute-definition count')
    p.add_argument('--attachments', type=int, metavar='BYTES', help='ReqIF: every eighth object references a file of its own of this size')
    p.add_argument('--embedded', type=int, metavar='BYTES', help='ReqIF: every 64th object carries an object of this size as a data URI')
    p.add_argument('--files', type=Path, metavar='DIR', help='with --attachments: write the referenced files under DIR')
    p.add_argument('--pack', type=Path, metavar='FILE', help='write a packed exchange (.reqifz) to FILE instead of stdout')
    a = p.parse_args()
    options = dict(count=a.count, depth=a.depth, width=a.width, attachments=a.attachments, embedded=a.embedded)
    if a.pack:
        pack(a.pack, a.format, a.size, a.seed, **options)
    else:
        sys.stdout.reconfigure(encoding='utf-8', newline='')
        generate(sys.stdout, a.format, a.size, a.seed, **options)
    if a.files:
        for name, data in attachments_of(a.format, a.size, a.count, a.attachments):
            (a.files / name).parent.mkdir(parents=True, exist_ok=True)
            (a.files / name).write_bytes(data)
