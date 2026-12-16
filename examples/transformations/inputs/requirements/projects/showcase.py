# SPDX-License-Identifier: Apache-2.0
"""Guide showcases. File identities and results come from the retained measurements."""
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import shutil
import subprocess

LIBRARY = Path(__file__).resolve().parents[3]
REPLACE = 'Use examples/transformations/measurements.py to replace the retained records and packet together.'


def outside_library(path):
    path = path.resolve()
    if path == LIBRARY or LIBRARY in path.parents:
        raise ValueError(f'Choose a directory outside {LIBRARY}. {REPLACE}')
    return path


def output_directory(path):
    path = outside_library(path)
    if path.exists() and (not path.is_dir() or any(path.iterdir())):
        raise ValueError(f'Choose a new or empty output directory, not {path}. {REPLACE}')
    path.mkdir(parents=True, exist_ok=True)
    return path

# The reconstructed export is byte-identical to the supplier export. The next step names
# that input explicitly, so the trace command refuses a chain that does not join there.
CHAINS = {
    'satellite': ('From supplier export to document and model', 'satellite.reqif', 'Supplier export', [
        ('Document', 'Team document', 'requirements.rst', 'measure/document'),
        ('Reconstruct', 'Rebuilt export', 'satellite.reqif', 'production/reqif'),
        ('Model', 'System model', 'satellite.sysml', 'measure/model')]),
    'medical': ('From specification to model', 'software-requirements.rst', 'Specification', [
        ('Export', 'Exchange file', 'delivery.reqif', 'measure/export'),
        ('Model', 'System model', 'acquisition-gate.sysml', 'measure/model')]),
    'csv': ('From CSV to JSON Lines and back', 'test-records.csv', 'CSV table', [
        ('Convert', 'JSON Lines', 'test-records.jsonl', 'forward'),
        ('Reconstruct', 'Restored CSV', 'restored.csv', 'return')]),
    'xml': ('From XML to its JSON tree and back', 'note.xml', 'XML document', [
        ('Convert', 'JSON tree', 'note-tree.json', 'forward'),
        ('Reconstruct', 'XML normal form', 'normalized.xml', 'return')]),
    'html': ('From Markdown to HTML and back', 'article.md.txt', 'Markdown', [
        ('Render', 'HTML fragment', 'article.html', 'forward'),
        ('Reconstruct', 'Restored Markdown', 'restored.md.txt', 'return')]),
}
FORMATS = {'rst': 'rst-needs', 'reqif': 'reqif', 'sysml': 'sysml', 'csv': 'csv', 'jsonl': 'jsonl',
           'md': 'commonmark', 'html': 'html', 'xml': 'xml', 'json': 'json'}


def file_format(name):
    return FORMATS[name.removesuffix('.txt').rsplit('.', 1)[1]]


def matching_rows(*columns):
    if len({len(column) for column in columns}) != 1:
        raise ValueError('showcase and record populations differ')
    return zip(*columns)


def documents(directory, binary, scratch, *, replay=False):
    title, first, label, steps = CHAINS[directory.name]
    names = [first, *(name for _, _, name, _ in steps)]
    formats = [file_format(name) for name in names]
    requirements = 'reqif' in formats
    plan = scratch / 'showcase-steps.json'
    plan.write_text(json.dumps({'format': 'regen.trace-steps/1', 'steps': [
        {'from': a, 'to': b, 'input': n} for a, b, n in zip(formats, formats[1:], names)
    ]}), encoding='utf-8')
    # All input paths are portable paths in the scratch copy, as in the page commands.
    options = ['--mapping', 'mapping.json', '--loss', 'loss.json', '--needs-config', 'ubproject.toml'] if requirements else []
    trace = json.loads(subprocess.check_output([str(binary), 'trace', '--steps', plan.name, *options], cwd=scratch, timeout=600))
    if trace['listing']['mode'] != 'complete':
        raise ValueError('the guide requires the complete element trace')
    artifacts, relations, views = [], [], []

    def artifact(key, label, path, role, media='text/plain', data=None):
        data = (directory / path).read_bytes() if data is None else data
        binding = dict(bytes=len(data), sha256=sha256(data).hexdigest())
        artifacts.append(dict(id=key, label=label, href=path, role=role, media_type=media, **binding))
        return binding['sha256']

    trace['title'] = title
    trace['summary'] = 'Follow a file or select a step to see which values it carried.'
    for layer, name, caption, role in matching_rows(trace['layers'], names, [label, *(s[1] for s in steps)],
            ['input', *('reconstruction' if s[0] == 'Reconstruct' else 'output' for s in steps)]):
        layer['label'] = caption
        identity = artifact(layer['id'], caption, name, role, 'text/plain' if requirements else layer['artifact']['media_type'])
        if identity != layer['artifact']['sha256']:
            raise ValueError(f'{name}: trace names different bytes')
    if requirements:
        for key, caption, path in [('config', 'Configuration', 'ubproject.toml'), ('mapping', 'Mapping', 'mapping.json'), ('loss', 'Loss selection', 'loss.json')]:
            artifact(key, caption, path, 'configuration')
    for i, (step, (verb, caption, name, measured)) in enumerate(matching_rows(trace['steps'], steps)):
        step['label'] = verb
        path = measured + '/regen-metrics.json'
        record = json.loads((directory / path).read_bytes())
        key = step['id'] + '-record'
        artifact(key, verb + ' measurement', path, 'evidence', 'application/json')
        metrics = {m['id']: m for m in record['metrics']}
        share = metrics['coverage.typed_values']
        carried = step['totals']['carried']
        units = metrics['size.units']['value']
        lost = metrics['loss.units']['value']
        if (record['inputs'][0]['sha256'] != trace['layers'][i]['artifact']['sha256'] or
            record['output']['sha256'] != trace['layers'][i+1]['artifact']['sha256'] or
            # A 2.1 trace (regen.element-trace/2) leaves the records it read to the run's record.
            backing(step) not in (None, backing(record)) or
            lost != step['totals']['ended'] or lost != sum(end['count'] for end in step['ends']) or
            carried != share['value'] or carried + lost != units):
            raise ValueError(f'{path}: the measurement and the trace disagree')
        grade = metrics.get('roundtrip.grade', {}).get('grade')
        if grade is None and record['measured']['relation'] is not None:
            raise ValueError(f'{path}: no inverse grade for the selected relation')
        reconciled = metrics['accounting.reconciled']['state'] == 'pass'
        held = (reconciled and all(end['state'] == 'excluded' and end.get('policy') for end in step['ends'])
                and metrics['exercise.undeclared']['value'] == 0
                and (record['measured']['relation'] is None or all(metrics.get(m, {}).get('state') == 'pass' for m in
                        ('roundtrip.source_restored', 'roundtrip.target_restored'))))
        policies = {end['policy'] for end in step['ends'] if end.get('policy')}
        unnamed = sum(end['count'] for end in step['ends'] if not end.get('policy'))
        typed_left = share['of'] - carried
        spelling = lost - typed_left
        summary = (f"{carried:,} of {share['of']:,} typed values carried; {typed_left:,} typed values and "
                   f"{spelling:,} spelling units left out. "
                   f"{lost - unnamed:,} under {len(policies)} named {'policy' if len(policies) == 1 else 'policies'}"
                   + (f"; {unnamed:,} without a named policy." if unnamed else "."))
        facts = [dict(label=label, value=f"{metrics[k]['value']:,} of {metrics[k]['of']:,}") for k, label in
                 [('coverage.scalars', 'Values carried'), ('coverage.names', 'Names carried'),
                  ('coverage.containers', 'Containers carried'), ('fidelity.value', 'Same value'),
                  ('exercise.rules', 'Rules exercised')]]
        facts.append(dict(label='Undeclared kind pairs', value=f"{metrics['exercise.undeclared']['value']:,}"))
        check = dict(title=f'{caption}: carried or left out by name', outcome='held' if held else 'failed', summary=summary,
                     evidence=key, measure=dict(covered=carried, total=share['of'], unit=share['unit']),
                     reversible=grade or 'none', view=step['id'], facts=facts)
        link = {'to': step['target'], 'label': verb}
        relations.append({'from': step['sources'][0], **link, 'check': check})
        if requirements:
            for resource in (['config'] if 'rst-needs' in formats[i:i+2] else []) + ['mapping', 'loss']:
                relations.append({'from': resource, **link})
        rules = [dict(label='Carried', state='mapped', count=step['totals']['carried'],
                      source=dict(label=trace['layers'][i]['label']), target=dict(label=caption))]
        excluded = Counter()
        for end in step['ends']:
            group = ((end['policy'], 'excluded') if 'policy' in end else
                     ({'failed': 'Comparison failed', 'unknown': 'No match established'}[end['state']], 'omitted'))
            excluded[group] += end['count']
        check['parts'] = [dict(part=label, state='omitted', detail=f'{count:,} units')
                          for (label, _), count in excluded.items()]
        rules.extend(dict(label=label, source=dict(label=label), state=state, count=count)
                     for (label, state), count in excluded.items())
        views.append(dict(id=step['id'], title=verb, level='transformation', summary=summary,
                          source=trace['layers'][i]['label'], target=caption, unit='units', rules=rules))
    def encode(value):
        return (json.dumps(value, ensure_ascii=False, separators=(',', ':')) + '\n').encode()
    trace_bytes = None
    if replay:
        retained_bytes = (directory / 'showcase-trace.json').read_bytes()
        retained = json.loads(retained_bytes)
        if retained['format'] == 'regen.element-trace/1' and trace['format'] == 'regen.element-trace/2':
            # A 2.1 trace is the retained 2.0 trace without the format records its steps were read from,
            # which the run's record keeps instead: compare it with that form, and keep the retained file.
            expected = dict(retained, format='regen.element-trace/2', steps=[
                dict(step, evidence=[e for e in step['evidence'] if e['role'] not in ('dispositions', 'provenance', 'inventory')])
                for step in retained['steps']])
            if trace != expected:
                raise ValueError(f'{directory.name}: the trace differs from the retained one')
            trace_bytes = retained_bytes
        else:
            # The provenance sidecars bind the executable. Compare all their other fields
            # across builds, and compare the manifest with the digest of the retained trace.
            for actual, kept in matching_rows(trace['steps'], retained['steps']):
                for a, b in matching_rows(actual['evidence'], kept['evidence']):
                    if a['role'] == b['role'] == 'provenance':
                        a['sha256'] = b['sha256']
    trace_bytes = trace_bytes or encode(trace)
    artifact('element-trace', 'Element trace', 'showcase-trace.json', 'trace', 'application/json', trace_bytes)
    manifest = dict(format='regen.static-showcase/1', title=title, summary=trace['summary'], artifacts=artifacts,
                    relations=relations, views=views, explore={'trace':'element-trace'}, notes=[])
    return {'showcase-trace.json': trace_bytes, 'showcase.json': encode(manifest)}


def retain_record(source, destination):
    record = source / 'regen-metrics.json'
    destination.mkdir(parents=True, exist_ok=True)
    if json.loads(record.read_bytes()).get('format') == 'regen.transformation-metrics/2':
        # A 2.1 record names no format record beside it: its complete record keeps them, and is kept instead.
        shutil.copyfile(source / 'regen-evidence.zip', destination / 'regen-evidence.zip')
        shutil.copyfile(record, destination / record.name)
        return
    for item in json.loads(record.read_bytes())['evidence']:
        name = item['id']
        if Path(name).name != name or name in ('', '.', '..'):
            raise ValueError(f'{record}: expected a sibling file, got {name!r}')
        shutil.copyfile(source / name, destination / name)
    shutil.copyfile(record, destination / record.name)


def format_chain(library, project, binary, scratch, *, output=None):
    """Measure both directions. On replay, compare the output files, measurements and drawn chain."""
    write = output is not None
    directory = (output if write else library) / 'showcases' / project
    _, source, _, steps = CHAINS[project]
    scratch.mkdir()

    def keep(path, data):
        if write:
            (directory / path).parent.mkdir(parents=True, exist_ok=True)
            (directory / path).write_bytes(data)
        elif (directory / path).read_bytes() != data:
            raise ValueError(f'{project}: regenerate {path}')

    data = (library / 'inputs' / source.removesuffix('.txt')).read_bytes()
    keep(source, data)
    for _, _, target, measured in steps:
        (scratch / source).write_bytes(data)
        # HTML to CommonMark can run as the return step but declares no inverse of its own.
        inverse = [] if file_format(source) == 'html' else ['--inverse']
        subprocess.run([str(binary), 'measure', '--from', file_format(source), '--to', file_format(target),
                        '--input', source, '--output', measured, '--destination', target, *inverse, '--trace',
                        '--evidence', 'complete'],
                       cwd=scratch, check=True, timeout=60)
        # A measurement installs its records; its complete record keeps the converted file.
        data = subprocess.run([str(binary), 'evidence', 'read', f'{measured}/regen-evidence.zip', f'forward/{target}'],
                              cwd=scratch, check=True, timeout=60, capture_output=True).stdout
        if measured == 'forward' and data != (library / 'expected' / target).read_bytes():
            raise ValueError(f'{project}: forward conversion differs from the example')
        if project == 'xml' and measured == 'return' and data != (library / 'expected/note.xml').read_bytes():
            raise ValueError('XML return differs from the expected normal form')
        keep(target, data)
        path = Path(measured) / 'regen-metrics.json'
        if write:
            retain_record(scratch / measured, directory / measured)
        else:
            actual, retained = (json.loads((root / path).read_bytes()) for root in (scratch, directory))
            if not same_measurement(actual, retained):
                raise ValueError(f'{project}: regenerate {path}')
        source = target
    for name, data in documents(directory, binary, scratch, replay=not write).items():
        keep(name, data)


def product(record):
    """A retained 2.0 record (regen.transformation-metrics/1) in the form 2.1 delivers (/2): the same transformation
    without the executable, the evidence of the format records the numbers were read from and their retained size."""
    if record.get('format') != 'regen.transformation-metrics/1':
        return record
    record = dict(record, format='regen.transformation-metrics/2')
    record.pop('implementation', None)
    record['evidence'] = [item for item in record['evidence'] if item['role'] not in ('dispositions', 'provenance', 'inventory')]
    record['metrics'] = [metric for metric in record['metrics'] if metric['id'] != 'size.record_bytes']
    return record


def backing(document):
    """The digest of the dispositions record a 2.0 record or trace step names, None where it names none."""
    return next((e['sha256'] for e in document.get('evidence', []) if e['role'] == 'dispositions'), None)


def same_measurement(actual, retained):
    if actual.get('format') == 'regen.transformation-metrics/2':
        return actual == product(retained)
    # An executable binds its own bytes, directly and through the provenance and inventory.
    if actual['implementation']['package_sha256'] != retained['implementation']['package_sha256']:
        for record in (actual, retained):
            del record['implementation']['package_sha256']
            for item in record['evidence']:
                if item['role'] in ('inventory', 'provenance'):
                    del item['sha256']
    return actual == retained


if __name__ == '__main__':
    import argparse
    from tempfile import TemporaryDirectory
    parser = argparse.ArgumentParser(description='Write the CSV, XML and Markdown guide figures to a separate directory. ' + REPLACE)
    parser.add_argument('--binary', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path, help='new or empty output directory; ' + REPLACE)
    args = parser.parse_args()
    try:
        output = output_directory(args.output)
    except ValueError as error:
        parser.error(str(error))
    with TemporaryDirectory() as tmp:
        for project in ('csv', 'xml', 'html'):
            format_chain(LIBRARY, project, args.binary.resolve(strict=True), Path(tmp) / project, output=output)
