# SPDX-License-Identifier: Apache-2.0
"""Exercise the strict reader with the CLI test's own executable and the contract fixture encoder."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import zipfile

from run_fixture import digest, encoded, pack

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'examples/transformations'))
import measurements


def check(binary, root):
    def regen(*words, refused=None):
        proc = subprocess.run([binary, *words], cwd=root, capture_output=True)
        if refused is None:
            assert proc.returncode == 0, proc.stderr
        else:
            assert proc.returncode == 2 and refused.encode() in proc.stderr, proc.stderr
        return proc.stdout

    (root / 'input.json').write_text('{"a":1}')
    (root / 'chain.json').write_text(json.dumps({'format': 'regen.trace-steps/1', 'steps': [
        {'from': 'json', 'to': 'toml', 'input': 'input.json'}, {'from': 'toml', 'to': 'json'}]}))
    (root / 'cases.json').write_text(json.dumps({'format': 'regen.measure-cases/1', 'title': 'set', 'cases': [
        {'id': 'one', 'input': 'input.json'}]}))
    one = ['--from', 'json', '--to', 'toml', '--input', 'input.json']
    for i, (args, phases) in enumerate([
            (['measure', *one, '--inverse'], ['forward', 'inverse', 'layer/1/forward']),
            (['trace', *one], ['forward']),
            (['trace', '--steps', 'chain.json'], ['layer/0/forward', 'layer/1/forward']),
            (['measure', '--from', 'json', '--to', 'toml', '--cases', 'cases.json', '--inverse'],
             ['case/0/forward', 'case/0/inverse', 'case/0/layer/1/forward'])]):
        out = root / str(i)
        out.mkdir()
        regen(*args, '--output', out.name, '--evidence', 'complete')
        with zipfile.ZipFile(out / 'regen-evidence.zip') as archive:
            original = {name: archive.read(name) for name in archive.namelist()}
        for phase in phases + (['destination'] if i == 0 else []):
            bodies = original.copy()
            manifest = json.loads(bodies['manifest.json'])
            run = json.loads(bodies['run.json'])
            if phase == 'destination':
                run['selection']['parameters']['destination'] = 'other.toml'
                reason = 'selected destination differs'
            else:
                rows = manifest['members']
                removed = [r for r in rows if r['stage'] == phase]
                assert removed, phase
                for row in removed:
                    del bodies[row['path']]
                manifest['members'] = [r for r in rows if r['stage'] != phase]
                run['checks'] = [r for r in run['checks'] if r['stage'] != phase]
                run['selection']['checks'] = [r for r in run['selection']['checks'] if r[0] != phase]
                run['bindings'] = [r for r in run['bindings'] if not r['key'].startswith(phase + '/')]
                reason = 'forward stage' if phase in ('forward', 'case/0/forward') else 'missing completed conversion stage ' + phase
            bodies['run.json'] = encoded(run)
            row = next(r for r in manifest['members'] if r['path'] == 'run.json')
            row.update(bytes=len(bodies['run.json']), sha256=digest(bodies['run.json']))
            bodies['manifest.json'] = encoded(manifest)
            pack(root / 'altered.zip', bodies)
            regen('evidence', 'list', 'altered.zip', refused=reason)

    # TOML accepts a date that its JSON inverse refuses. The second pass never starts.
    (root / 'dated.toml').write_text('date = 2026-01-01\n')
    regen('measure', *one, '--candidate', 'dated.toml', '--inverse', '--output', 'dated', '--evidence', 'complete')
    run = json.loads(regen('evidence', 'read', 'dated/regen-evidence.zip', 'run.json'))
    options = dict(run['selection']['parameters']['options'])
    assert json.loads(options['inverse_results']) == [{'refused': 'toml_json_datetime'}, 'not_attempted']

    # A packed companion with matching metrics and producer but no native run is not evidence.
    out = root / '0'
    with zipfile.ZipFile(out / 'regen-evidence.zip') as archive:
        incomplete = {name: archive.read(name) for name in ('manifest.json', 'regen-metrics.json')}
    pack(out / 'regen-evidence.zip', incomplete)
    measurements.pack(out, measurements.members(out))
    try:
        measurements.verify_members(out, binary)
    except ValueError as error:
        assert 'run_record' in str(error), error
    else:
        raise AssertionError('verified an incomplete companion')


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as work:
        check(Path(sys.argv[1]).resolve(strict=True), Path(work))
