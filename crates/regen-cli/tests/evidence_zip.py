# SPDX-License-Identifier: Apache-2.0
"""What `tests/evidence.rs` compares the record commands with, from Python's own `zipfile` and
the independent expansion `regen-core/contracts/fixtures/compact/expand.py`; no ReGen code.

    evidence_zip.py members ZIP DIR             each member's bytes to DIR/N, the names in ZIP order on stdout
    evidence_zip.py alter ZIP OUT NAME OFFSET   ZIP again with one bit of member NAME's byte OFFSET changed
    evidence_zip.py expand ZIP DIR              the expanded forms of the four compact members to DIR/NAME
"""
import importlib.util
import json
from pathlib import Path
import sys
import zipfile

EXPAND = Path(__file__).resolve().parents[2] / 'regen-core/contracts/fixtures/compact/expand.py'


def members(path, out):
    with zipfile.ZipFile(path) as z:
        names = z.namelist()
        for at, name in enumerate(names):
            (Path(out) / str(at)).write_bytes(z.read(name))
    print(json.dumps(names))


def alter(path, out, name, offset):
    # The headers the pinned record's model writes (scripts/run_fixture.py), the same order.
    with zipfile.ZipFile(path) as z:
        bodies = [(n, bytearray(z.read(n))) for n in z.namelist()]
    for n, body in bodies:
        if n == name:
            body[int(offset)] ^= 1
    with zipfile.ZipFile(out, 'w', allowZip64=False) as z:
        for n, body in bodies:
            info = zipfile.ZipInfo(n, (1980, 1, 1, 0, 0, 0))
            info.create_system = 3
            info.external_attr = 0o100644 << 16
            z.writestr(info, bytes(body), compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)


def expand(path, out):
    spec = importlib.util.spec_from_file_location('expand', EXPAND)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    with zipfile.ZipFile(path) as z:
        read = lambda name: json.loads(z.read(name).decode('utf-8'))
        source = read('format-source-units.json')
        output = read('format-output-units.json')
        dispositions = read('format-dispositions.json')
        provenance = read('format-provenance.json')
    tables = module.Table(source), module.Table(output)
    forms = {
        'format-source-units.json': [tables[0].unit(f'0/{row[0]}/{row[1]}') for row in source[3:]],
        'format-output-units.json': [tables[1].unit(f'0/{row[0]}/{row[1]}') for row in output[3:]],
        'format-dispositions.json': module.dispositions(dispositions, *tables),
        'format-provenance.json': module.provenance(provenance, *tables),
    }
    for name, value in forms.items():
        (Path(out) / name).write_bytes(module.dumps(value).encode('utf-8'))


if __name__ == '__main__':
    {'members': members, 'alter': alter, 'expand': expand}[sys.argv[1]](*sys.argv[2:])
