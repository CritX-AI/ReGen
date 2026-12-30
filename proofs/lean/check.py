#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Replay the assessment and compare independent Lean vectors with a selected CLI."""
import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import platform
import re
import subprocess
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parent
PINS = '62497be84dc200a18ac7c94b362a7fb13da49ba716e2c72c66af8fa7044e9633'
AXIOMS = {'propext', 'Classical.choice', 'Quot.sound'}


def require(condition, reason):
    if not condition:
        raise SystemExit(reason)


def digest(path):
    h = sha256()
    with path.open('rb') as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b''):
            h.update(chunk)
    return h.hexdigest()


def models():
    manifest = ROOT / 'assessment.sha256'
    require(digest(manifest) == PINS, 'assessment manifest changed')
    modules = []
    for row in manifest.read_text().splitlines():
        expected, name = row.split('  ')
        f = ROOT / name
        require(not f.is_symlink() and digest(f) == expected, f'changed assessment source: {name}')
        modules.append(f.stem)
    require(len(set(modules)) == 45 and set(modules) == {f.stem for f in (ROOT / 'assessment').glob('*.lean')},
            'wrong assessment module population')
    cfg = tomllib.loads((ROOT / 'lakefile.toml').read_text())
    require(sorted(modules) == sorted(cfg['lean_lib'][0]['roots']), 'Lake root set differs')
    def lake(*args, data=None):
        return subprocess.run(['lake', *args], cwd=ROOT, input=data, capture_output=True,
                              check=True, timeout=600).stdout.decode()
    version = lake('env', 'lean', '--version').strip()
    require(version.startswith('Lean (version 4.33.0,'), 'use leanprover/lean4:v4.33.0')
    lake('build')
    modules.append('Release22')
    replay = subprocess.run(['lake', 'env', 'leanchecker', '-v', *modules], cwd=ROOT,
                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, check=True, timeout=600)
    require(set(re.findall(r'^replaying (\w+)$', replay.stdout.decode(), re.M)) == set(modules),
            'incomplete kernel replay')
    names = re.findall(r'^theorem (\w+)', (ROOT / 'Release22.lean').read_text(), re.M)
    require(names and len(set(names)) == len(names), 'missing or repeated 2.2 theorem')
    questions = 'import Release22\n' + ''.join(f'#print axioms Release22.{name}\n' for name in names)
    response = lake('env', 'lean', '-t0', '--stdin', data=questions.encode())
    for name in names:
        report = re.findall(rf"^'Release22\.{name}' (?:does not depend on any axioms|depends on axioms: \[(.*?)\])$",
                            response, re.M | re.S)
        require(len(report) == 1 and set(report[0].replace(',', ' ').split()) <= AXIOMS,
                f'unexpected or unavailable axiom evidence for {name}')
    vectors = lake('env', 'lean', '--run', 'Observe.lean')
    rows = [line.split('\t') for line in vectors.splitlines()]
    require(Counter(row[0] for row in rows) == {'math': 778, 'refuse': 215, 'codec': 48, 'tsv': 48,
                                               'launch': 6, 'stack': 1, 'startup': 1, 'thresholdPage': 2},
            'incomplete model panel')
    require(len(set(map(tuple, rows))) == len(rows), 'duplicate model vector')
    return rows, {'lean': version, 'modules_replayed': len(modules), 'release_theorems': names,
                  'panel_sha256': sha256(vectors.encode()).hexdigest(), 'assessment_sha256': PINS,
                  'sources': {name: digest(ROOT / name) for name in
                              ('Release22.lean', 'Observe.lean', 'lakefile.toml', 'lake-manifest.json',
                               'lean-toolchain', 'check.py', 'stack.json')}}


def arithmetic(work, cli, rows):
    # Batch small pages. Each result and its six decisions remain individually observable.
    start = '<!doctype html><html lang="en"><head><title>Test</title></head><body>'
    end = '</body></html>'
    operators = ('==', '!=', '<', '<=', '>', '>=')
    comparisons = 0
    threshold_pages = []
    for mode in ('json', 'literal'):
        for pos in range(0, len(rows), 8):
            data, body, expected = {}, [], []
            for i, (_, a, op, b, z, *checks) in enumerate(rows[pos:pos + 8]):
                if mode == 'json':
                    data.update({f'a{i}': int(a), f'b{i}': int(b)})
                expression = f'a{i} {op} b{i}' if mode == 'json' else f'{a} {op} {b}'
                body.append('<p>{{ ' + expression + ' }} ')
                expected.append(f'<p>{z} ')
                cuts = [c for c in range(int(z) - 1, int(z) + 2) if -(2**63) <= c < 2**64]
                require([int(test.split(':')[0]) for test in checks] == cuts, 'incomplete comparison panel')
                for j, test in enumerate(checks):
                    cut, flags = test.split(':')
                    if mode == 'json':
                        data[f'cut{i}_{j}'] = int(cut)
                        cut = f'cut{i}_{j}'
                    for op_name in operators:
                        body.append('{% if ' + expression + f' {op_name} {cut}' + ' %}1{% else %}0{% endif %}')
                    expected.append(flags)
                    comparisons += len(operators)
                body.append('</p>')
                expected.append('</p>')
            (work / 'data.json').write_bytes(json.dumps(data).encode())
            (work / 'page.html').write_bytes((start + ''.join(body) + end).encode())
            out = f'{mode}-{pos}'
            cli('render', '--template', 'page.html', '--input', 'data.json', '--output', out)
            actual = (work / out / 'index.html').read_bytes()
            require(actual == (start + ''.join(expected) + end).encode(), f'{mode} arithmetic differs in batch at {pos}')
            paragraphs = re.findall(rb'<p>(-?[0-9]+) ([01]+)</p>', actual)
            for i, row in enumerate(rows[pos:pos + 8]):
                if row[1:4] == ['9223372036854775809', '+', '-9223372036854775808']:
                    shown, flags = paragraphs[i]
                    # The middle six decisions use cut 1 in Machine.case975.
                    require(row[6] == '1:100101' and flags[6:12] == b'100101', 'wrong threshold decisions')
                    threshold_pages.append(int(shown))
    require(threshold_pages == [1, 1], 'missing threshold rendering')
    return comparisons, threshold_pages[0]


def arithmetic_boundaries(work, cli, rows):
    start = '<!doctype html><html lang="en"><head><title>Test</title></head><body>'
    end = '</body></html>'
    (work / 'data.json').write_bytes(b'{}')
    page = work / 'page.html'
    render = ('render', '--template', 'page.html', '--input', 'data.json', '--output', 'boundary', '--json')
    refusals = []
    for _, a, op, b in rows:
        reason = 'Integer out of bounds'
        if b == '0' and op in ('/', '%'):
            reason = 'Division by zero' if op == '/' else 'Modulo by zero'
        refusals.append((f'{a} {op} {b}', reason))
    refusals.extend([('1e308 * 10.0', 'Nonfinite product'), ('18014398509481985 / 2', 'Inexact integer quotient')])
    for expression, reason in refusals:
        page.write_bytes((start + '{{ ' + expression + ' }}' + end).encode())
        failure = json.loads(cli(*render, status=2))
        require(any(d['code'] == 'tera' and reason in d['message']
                    for provider in failure['provider_diagnostics'] for d in provider['diagnostics']),
                f'wrong arithmetic refusal for {expression}')
    page.write_bytes((start + '{{ (not true) }}|{{ -9223372036854775808 | abs }}|'
                      '{{ 9007199254740993 is divisibleby(2) }}' + end).encode())
    cli(*render)
    require((work / 'boundary/index.html').read_bytes() == (start + 'false|9223372036854775808|false' + end).encode(),
            'negation, absolute value or divisibility differs')
    return len(refusals)


def codec(work, cli, row, index):
    source, target, compact = (bytes(json.loads(cell)) for cell in row[1:])
    out, trip = f'out-{index}', f'trip-{index}'
    (work / 'source.json').write_bytes(source)
    cli('convert', '--from', 'json', '--to', 'toml', '--input', 'source.json', '--output', out, '--evidence', 'none')
    require((work / out / 'result.toml').read_bytes() == target, f'wrong TOML at {index}')
    report = json.loads(cli('roundtrip', '--from', 'toml', '--via', 'json', '--relation', 'toml-values',
                            '--input', f'{out}/result.toml', '--output', trip, '--evidence', 'none', '--json'))
    require((work / trip / 'forward.json').read_bytes() == compact, f'wrong JSON at {index}')
    require((work / trip / 'reconstructed.toml').read_bytes() == target, f'wrong reconstruction at {index}')
    comparison = (work / trip / 'regen-roundtrip.json').read_bytes()
    record = json.loads(comparison)
    require(report['comparison_sha256'] == sha256(comparison).hexdigest()
            and record['relation']['verdict'] == 'pass' and record['relation']['selected'] == 'toml-values'
            and record['forward_output']['sha256'] == sha256(compact).hexdigest()
            and record['reconstructed_output']['sha256'] == sha256(target).hexdigest(), f'wrong binding at {index}')
    return source, (work / out / 'result.toml').read_bytes()


def threshold_page(rows, shown, documents):
    # Each entry survived the full CLI conversion, round trip and byte checks.
    # Swap the whole document, leaving the correctly rendered page unchanged.
    outcomes = []
    for _, wire, verdict in (row for row in rows if row[0] == 'thresholdPage'):
        source = bytes(json.loads(wire))
        document = tomllib.loads(documents[source].decode('utf-8'))
        threshold = document['threshold']
        require(type(threshold) is int and document == json.loads(source), 'wrong threshold document')
        agrees = threshold == shown
        require(verdict == json.dumps(agrees), 'CLI composition differs from Lean thresholdPage')
        outcomes.append((threshold, agrees))
    require(outcomes == [(1, True), (0, False)], 'thresholdPage must reject the other valid document')
    return {'matched': outcomes[0][1], 'mismatched': outcomes[1][1]}


def tables(work, cli, rows):
    # Pin the input population independently of both the model and the CLI.
    def short(a, b):
        return [a, b, *(x + b'\t' + y for x in (a, b) for y in (a, b))]
    headers = short(b'a', b'b') + [b'\ta', b'b\t']
    expected = {h + b'\n' + r + b'\n' for h in headers for r in short(b'0', b'x')}
    outcomes = Counter()
    for i, (_, wire, code, forward) in enumerate(r for r in rows if r[0] == 'tsv'):
        source, target = bytes(json.loads(wire)), bytes(json.loads(forward))
        require(source in expected, f'unexpected or repeated TSV input at {i}')
        expected.remove(source)
        outcomes[code] += 1
        (work / 'input.tsv').write_bytes(source)
        out = f'table-{i}'
        flags = ('convert', '--from', 'tsv', '--to', 'csv', '--input', 'input.tsv',
                 '--output', out, '--evidence', 'none', '--json')
        if code != 'ok':
            result = json.loads(cli(*flags, status=2))
            require(not target and result['installation'] == 'not_attempted'
                    and result['provider_diagnostics'][0]['diagnostics'][0]['code'] == code
                    and not (work / out).exists(), f'wrong TSV refusal at {i}')
            continue
        cli(*flags)
        require((work / out / 'result.csv').read_bytes() == target, f'wrong CSV at {i}')
        back = f'table-back-{i}'
        cli('convert', '--from', 'csv', '--to', 'tsv', '--input', f'{out}/result.csv',
            '--output', back, '--evidence', 'none')
        require((work / back / 'result.tsv').read_bytes() == source, f'wrong TSV at {i}')
    require(not expected and outcomes == {'ok': 12, 'csv_width': 12, 'csv_empty_name': 12,
                                          'csv_duplicate_name': 12}, 'incomplete TSV panel')
    return outcomes


def launch(work, cli, row, projection):
    _, origin, dest, first, last = row
    source, target = bytes(json.loads(first)), bytes(json.loads(last))
    name = f'{origin}-{dest}'
    (work / 'input').write_bytes(source)
    flags = ('workload', '--from', origin, '--to', dest, '--input', 'input',
             '--public-data', '--ack-projection-only', '--json')
    exported = json.loads(cli(*flags, '--output', name))
    folder = work / name
    receipt = json.loads((folder / 'receipt.json').read_bytes())
    expected = {'nixos': 'candidate.nixos.json', 'pod': 'candidate.pod.json', 'quadlet': 'candidate.container.review'}[dest]
    inventory = {expected, 'receipt.json'}
    if dest == 'nixos':
        inventory.add('candidate.nix')
        nix = (folder / 'candidate.nix').read_bytes()
        require(receipt['supplement'] == {'name': 'candidate.nix', 'evaluated': False, 'bytes': len(nix),
                                          'sha256': sha256(nix).hexdigest()}, f'wrong supplement: {name}')
    else:
        require(receipt['supplement'] is None, f'unexpected supplement: {name}')
    digest = sha256(source).hexdigest()
    require({item.name for item in folder.iterdir()} == inventory
            and (folder / expected).read_bytes() == target and receipt['candidate']['name'] == expected
            and receipt['decision'] == 'projection-only-review' and receipt['applied'] is False
            and receipt['source']['format'] == origin and receipt['source']['sha256'] == digest
            and receipt['source']['bytes'] == len(source) and receipt['candidate']['format'] == dest
            and receipt['candidate']['sha256'] == sha256(target).hexdigest() and receipt['candidate']['bytes'] == len(target)
            and receipt['projection'] == projection
            and receipt['checks']['reverse'] == {'bytes': len(source), 'sha256': digest}
            and all(exported[key] == value for key, value in receipt.items()), f'wrong projection: {name}')
    match = json.loads(cli(*flags, '--verify', name))
    require(match == {**receipt, 'inventory_matches': True}, f'wrong verification: {name}')
    changed = target + b'\n'
    (folder / expected).write_bytes(changed)
    refused = json.loads(cli(*flags, '--verify', name, status=4))
    require(refused == {**receipt, 'decision': 'blocked', 'inventory_matches': False}
            and (folder / expected).read_bytes() == changed, f'wrong refusal: {name}')


def launches(work, cli, rows):
    routes = [r for r in rows if r[0] == 'launch']
    platforms = ('pod', 'nixos', 'quadlet')
    require({(a, b) for _, a, b, *_ in routes} == {(a, b) for a in platforms for b in platforms if a != b},
            'wrong launch population')
    pod_bytes = bytes(json.loads(next(r[3] for r in routes if r[1] == 'pod')))
    pod = json.loads(pod_bytes)
    container, = pod['spec']['containers']
    projection = {'workload_id': pod['metadata']['name'], 'image': container['image'], 'args': container['args'],
                  'env': {e['name']: e['value'] for e in container['env']}}
    for row in routes:
        launch(work, cli, row, projection)

    # The owner asks only about the image. The six present features still impose eight demands.
    inventory = (ROOT / 'stack.json').read_bytes()
    (work / 'stack.json').write_bytes(inventory)
    (work / 'source.pod.json').write_bytes(pod_bytes)
    pending = sorted(next(r[1:] for r in rows if r[0] == 'stack'))
    blocked = json.loads(cli('workload', '--input', 'stack.json', '--launch', 'source.pod.json', '--public-data',
                             '--ack-projection-only', '--json', status=4))
    require(len(set(pending)) == len(pending) == 8 and blocked['status'] == 'BLOCKED'
            and blocked['requested'] == ['image'] and blocked['input_sha256'] == sha256(inventory).hexdigest()
            and blocked['launch_fixture_sha256'] == sha256(pod_bytes).hexdigest()
            and sorted(r['target'] for r in blocked['routes']) == ['nixos', 'quadlet'], 'wrong stack scope')
    for route in blocked['routes']:
        require(route['status'] == 'BLOCKED' and route['applied'] is False and route['candidate'] is None
                and sorted(item['need'] for item in route['unresolved']) == pending, 'stack obligations changed')
    return pending


def startup(work, cli, vector):
    _, plan, slots, cases = vector
    inputs = (plan + '\n').encode()
    (work / 'plan.json').write_bytes(inputs)
    flags = ('workload', '--plan', 'plan.json', '--public-data', '--ack-projection-only', '--json')
    proposal = json.loads(cli(*flags))
    tests = json.loads(cases)
    require(Counter(case['supported'] for case in tests) == {True: 2, False: 5}, 'wrong startup controls')
    demands = [{k: v for k, v in row.items() if k != 'passed'} for row in tests[0]['rows']]
    require(proposal['format'] == 'critx.rollout-review/1' and proposal['status'] == 'proposal'
            and proposal['input']['sha256'] == sha256(inputs).hexdigest() and proposal['evidence'] is None
            and proposal['slots'] == json.loads(slots) and proposal['obligations'] == demands
            and proposal['outstanding'] == [d['edge']['serial'] for d in demands]
            and proposal['applied'] is False, 'startup proposal differs from the model')
    for index, case in enumerate(tests):
        evidence = json.dumps(case['rows']).encode()
        (work / 'observations.json').write_bytes(evidence)
        ok = case['supported']
        result = json.loads(cli(*flags, '--observations', 'observations.json', status=0 if ok else 4))
        require(result['status'] == ('supported' if ok else 'unsupported') and result['applied'] is False
                and result['evidence']['sha256'] == sha256(evidence).hexdigest()
                and all(result[k] == proposal[k] for k in ('generation', 'input', 'slots', 'obligations'))
                and bool(result['diagnostics']) != ok, f'startup observation verdict differs at {index}')
    return {'waves': [slot['wave'] for slot in proposal['slots']], 'observation_bags': len(tests)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--regen', required=True, type=Path)
    args = parser.parse_args()
    binary = args.regen.resolve(strict=True)
    rows, receipt = models()
    fingerprint = digest(binary)
    with tempfile.TemporaryDirectory(prefix='regen-lean-') as scratch:
        work = Path(scratch)
        def cli(*args, status=0):
            command = subprocess.run([binary, *args], cwd=work, capture_output=True, timeout=40)
            require(command.returncode == status,
                    f'{args[0]} returned {command.returncode}, expected {status}: {command.stderr[:320]!r}')
            return command.stdout
        caps = json.loads(cli('capabilities'))
        require(caps['package_sha256'] == fingerprint and caps['version'] == '2.2.0' and
                {'site','toml','csv','tsv','workload'} <= set(caps['features']), 'select the 2.2 CLI with site, toml, csv, tsv and workload')
        comparisons, shown = arithmetic(work, cli, [r for r in rows if r[0] == 'math'])
        refusals = arithmetic_boundaries(work, cli, [r for r in rows if r[0] == 'refuse'])
        documents = dict(codec(work, cli, row, i) for i, row in enumerate(r for r in rows if r[0] == 'codec'))
        composition = threshold_page(rows, shown, documents)
        tabular = tables(work, cli, rows)
        pending = launches(work, cli, rows)
        schedule = startup(work, cli, next(r for r in rows if r[0] == 'startup'))
    require(digest(binary) == fingerprint, 'the executable changed during the check')
    receipt.update(artifact_sha256=fingerprint, version=caps['version'], features=caps['features'],
                   system=platform.system(), machine=platform.machine(), arithmetic={'json':778, 'literal':778},
                   comparison_decisions=comparisons, arithmetic_refusals=refusals, codec_pairs=48, directed_launches=6,
                   changed_candidates_blocked=6, stack_routes_blocked=2, mandatory_unresolved=pending,
                   tsv=tabular, startup=schedule, threshold_page=composition,
                   scope='model replay and finite executable agreement; no operational or release authority')
    print(json.dumps(receipt, sort_keys=True))


if __name__ == '__main__':
    try:
        main()
    except subprocess.CalledProcessError as error:
        raise SystemExit((error.stderr or error.stdout or b'')[-2000:].decode(errors='replace') or str(error))
