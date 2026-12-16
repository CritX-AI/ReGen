# SPDX-License-Identifier: Apache-2.0
"""Wrap the frozen JSON-to-TOML observation. No ReGen operation is executed."""
import argparse
from collections import Counter
import hashlib
import io
import json
from pathlib import Path
import zipfile

ROOT = Path(__file__).resolve().parents[1]
SEED = Path(__file__).with_name('fixtures') / 's-native.zip'
FIXTURES = ROOT / 'crates/regen-core/contracts/fixtures/run'
LEVEL_KEY, SUMMARY, COMPLETE = 'evidence', 'summary', 'complete'
ROLES = {'format-dispositions.json': 'dispositions', 'format-inventory.json': 'output-inventory',
         'format-output-units.json': 'output-unit-table', 'format-provenance.json': 'provenance',
         'format-source-units.json': 'source-unit-table', 'native-observation.json': 'native-observation'}


def encoded(value):
    # The fixture has ASCII object keys and no floating point values.
    return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(',', ':'), allow_nan=False).encode()


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def documents(seed=SEED):
    with zipfile.ZipFile(seed) as z:
        bodies = {name: z.read(name) for name in ROLES}
    native = json.loads(bodies['native-observation.json'])
    node, = native['nodes']
    impl = node['implementation']
    producer = dict(version=impl['version'], sha256=impl['package_sha256'])
    bindings = {}

    def add(role, key, size, sha):
        entry = dict(role=role, key=key, bytes=size, sha256=sha)
        if bindings.setdefault((role, key), entry) != entry:
            raise ValueError(f'conflicting {role}/{key}')
        return entry

    def artifact(o):
        return add(o['role'], o['id'], o['bytes'], o['sha256'])

    def ordered(rows):
        return sorted(rows, key=lambda b: (b['role'], b['key']))

    inputs = ordered(artifact(o) for o in native['plan']['inputs'])
    outputs = ordered(artifact(e['artifact']) for e in native['inventory']['entries'])
    for o in native['closure']:
        artifact(o)
    sizes = {b['sha256']: b['bytes'] for b in bindings.values()}

    def visit(o):
        if isinstance(o, list):
            for v in o:
                visit(v)
        elif isinstance(o, dict):
            if {'role', 'id', 'bytes', 'sha256'} <= o.keys():
                artifact(o)
            if {'id', 'version', 'sha256'} <= o.keys():
                add('identity', o['id'] + '@' + o['version'], sizes.get(o['sha256']), o['sha256'])
            if 'adapter_id' in o:
                key = o['adapter_id'] + '@' + o['version']
                add('implementation', key, None, o['package_sha256'])
                add('descriptor', key, None, o['descriptor_sha256'])
                if 'runtime_closure' in o:
                    closure = o['runtime_closure']
                    add('runtime-closure', key, closure['bytes'], closure['sha256'])
            for v in o.values():
                visit(v)

    visit(native)
    add('invocation', node['node_id'], None, json.loads(bodies['format-provenance.json'])[2])
    for plan_node in native['plan']['nodes']:
        add('resource-set', plan_node['id'], None, plan_node['resources']['closure_sha256'])
    if node['format_validity'] != 'actual_inputs_and_outputs_checked_by_registered_parser':
        raise ValueError('not the frozen successful format validation')
    checks = [dict(stage='main', id=v['id'], checker=[v['role'], v['id']], outcome='passed',
                   observation=dict(path='native-observation.json', pointer='/nodes/0/format_validity'))
              for v in sorted(node['format_validators'], key=lambda x: x['id'])]
    params = {k: native['convenience'][k] for k in ('conversion','destination','request_id','source_format','target_format')}
    source, = inputs
    params['options'] = [['source', encoded([source['role'], source['key']]).decode()]]
    capacity = {268435456: 'bounded', 1073741824: 'large'}[node['limits']['memory_bytes']]
    selection = {LEVEL_KEY: COMPLETE, 'origin': 'explicit', 'capacity': capacity, 'parameters': params,
                 'checks': [[c['stage'], c['id']] for c in checks]}
    operation = 'regen.convert'
    bodies['run.json'] = encoded(dict(format='regen.run/1', operation=operation, selection=selection,
                                      bindings=ordered(bindings.values()), checks=checks))
    roles = {**ROLES, 'run.json': 'run'}
    rows = [dict(stage='main', path=k, role=roles[k], bytes=len(b), sha256=digest(b)) for k, b in sorted(bodies.items())]
    manifest = {LEVEL_KEY: COMPLETE, 'format': 'regen.run-evidence/1', 'producer': producer, 'operation': operation,
                'members': rows, 'inputs': inputs, 'outputs': outputs}

    def aggregate(side):
        tuples = [[b[k] for k in ('role','key','bytes','sha256')] for b in side]
        total = dict(count=len(side), bytes=sum(t[2] for t in tuples), set_sha256=digest(encoded(tuples)))
        if len(side) == 1:
            total['sha256'] = side[0]['sha256']
        return total

    counts = {}
    rows = json.loads(bodies['format-dispositions.json'])[5:]
    for i, u in enumerate(('source_bytes','lexical_trivia','syntax','typed_values','domain_obligations','program_branches')):
        c = Counter(r[1] for r in rows if int(r[0].split('/')[1]) == i)
        counts[u] = (dict(denominator=sum(c.values()), **{k: c[k] for k in
                     ('mapped','consumed','passthrough','excluded','failed','unknown')}) if c else 'not_measured')
    summary = {LEVEL_KEY: SUMMARY, 'format': 'regen.run-summary/1', 'producer': producer, 'operation': operation,
               'inputs': aggregate(inputs), 'outputs': aggregate(outputs), 'basis': 'producer', 'counts': counts,
               'per_element': 'not_recorded', 'checks': 'not_recorded'}
    return {'manifest.json': encoded(manifest), **dict(sorted(bodies.items()))}, encoded(summary)


def pack(path, bodies):
    with zipfile.ZipFile(path, 'w', allowZip64=False) as z:
        for name, body in bodies.items():
            info = zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0))
            info.create_system = 3
            info.external_attr = 0o100644 << 16
            z.writestr(info, body, compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--seed', type=Path, default=SEED)
    parser.add_argument('--output', type=Path, default=FIXTURES)
    parser.add_argument('--check', action='store_true', help='compare both generated files byte for byte')
    args = parser.parse_args()
    bodies, summary = documents(args.seed)
    archive = io.BytesIO()
    pack(archive, bodies)
    for name, body in [('s.zip', archive.getvalue()), ('s-summary.json', summary)]:
        path = args.output / name
        if args.check:
            if path.read_bytes() != body:
                parser.exit(1, f'{path}: differs from generated bytes\n')
        else:
            path.write_bytes(body)
