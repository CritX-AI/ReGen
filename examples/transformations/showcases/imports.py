# SPDX-License-Identifier: Apache-2.0
"""Build the guide's import figures from the files beside each example."""
from hashlib import sha256
import json
from pathlib import Path


EXAMPLES = Path(__file__).resolve().parents[2]


def artifact(directory, key, label, path, role, media):
    body = (directory / path).read_bytes()
    return dict(id=key, label=label, href=path, role=role, media_type=media,
                bytes=len(body), sha256=sha256(body).hexdigest())


def count(title, value, holds=None):
    row = dict(title=title, value=value)
    if holds is not None:
        row['outcome'] = 'held' if holds else 'failed'
    return row


def fact(label, value):
    return dict(label=label, value=value)


def figure(title, summary, artifacts, verb, counts, groups):
    check = dict(title=title, summary=summary, counts=counts, groups=groups,
                 outcome='held' if all(c.get('outcome') != 'failed' for c in counts) else 'failed')
    relations = [dict(to='output', label=verb, **{'from': a['id']}) for a in artifacts
                 if a['role'] in ('input', 'configuration')]
    relations[0]['check'] = check
    return dict(format='regen.static-showcase/1', title=title, summary=summary,
                artifacts=artifacts, relations=relations, notes=[])


def report_trace(directory, artifacts, record, report):
    index = json.loads((directory / 'source-index.json').read_bytes())
    if (index['source_format'] != 'jsonl' or index['bytes'] != len(report)
            or index['sha256'] != sha256(report).hexdigest()):
        raise ValueError('source index names a different report')
    source, target, links, spans = [], [], [], {}
    for i, node in enumerate(index['nodes']):
        start, end = node['start'], node['end']
        if not 0 <= start < end <= len(report) or (start, end) in spans:
            raise ValueError('report element spans must be unique and inside the report')
        spans[start, end] = i
        path = '/' + '/'.join(str(part['value']).replace('~', '~0').replace('/', '~1')
                              for part in node['address'])
        element = dict(address=path, label=path, role='value', kind=node['kind'], group=None,
                       span=dict(start=start, end=end))
        if node['kind'] not in ('mapping', 'sequence'):
            element['text'] = report[start:end].decode()[:48]
        source.append(element)

    def link(path, name, field):
        start, end = field['bytes']['start'], field['bytes']['end']
        i = spans.get((start, end))
        if i is None or json.loads(report[start:end]) != field['value']:
            raise ValueError(f'{path}: no matching report element')
        links.append({'from': i, 'to': len(target), 'rule': 0, 'same': ['value']})
        target.append(dict(address=path + '/value', label=name, role='value', kind=source[i]['kind'],
                           group=None, text=json.dumps(field['value'], ensure_ascii=False)[:48]))

    for i, row in enumerate(record['rows']):
        for key, field in row['fields'].items():
            link(f'/rows/{i}/fields/{key}', f'Finding {i+1}: {key}', field)
        for j, site in enumerate(row['locations']):
            for key, field in site.items():
                link(f'/rows/{i}/locations/{j}/{key}', f'Finding {i+1}: {key}', field)
    if 'completion' in record:
        link('/completion', 'Build succeeded', record['completion'])
    carried = {link['from'] for link in links}
    omitted = 'Not selected by the mapping'
    ends = [dict(element=i, state='omitted', rule=1, count=1, reason=omitted)
            for i in range(len(source)) if i not in carried]
    layers = []
    for a, role, elements, unit in [(artifacts[0], 'source', source, 'report elements'),
                                     (artifacts[2], 'target', target, 'mapped fields')]:
        layers.append(dict(id=a['id'], label=a['label'], role=role, rank=len(layers),
                           artifact={k: a[k] for k in ('id', 'bytes', 'sha256', 'media_type')},
                           universe='typed_values', unit=unit, groups=[], elements=elements,
                           totals=dict(elements=len(elements), listed=len(elements))))
    step = dict(id='map', label='Map', adapter='clippy-jsonl', disposition='completed',
                sources=['report'], target='output', scope=dict(universe='typed_values', measured=len(source), outside=0),
                rules=[dict(label='Mapped field', effect='mapped', basis='run', count=len(links)),
                       dict(label=omitted, effect='silent', basis='run', count=len(ends))],
                links=links, ends=ends, starts=[], totals=dict(links=len(links), carried=len(carried),
                ended=len(ends), started=0), evidence=[dict(role='provenance', id='findings.json',
                bytes=artifacts[2]['bytes'], sha256=artifacts[2]['sha256'])])
    total = len(source) + len(target)
    return dict(format='regen.element-trace/2', title='From report to findings',
                summary=f'{len(carried)} of {len(source)} report elements supply fields. Select a field to find its source.',
                layers=layers, steps=[step], listing=dict(mode='complete', method='all', elements_listed=total,
                elements_total=total, links_listed=len(links), links_total=len(links)))


def mapped_report(directory, *, write=False):
    artifacts = [artifact(directory, *args) for args in (
        ('report', 'Tool report', 'diagnostics.jsonl', 'input', 'application/jsonl'),
        ('mapping', 'Mapping', 'clippy-jsonl.toml', 'configuration', 'application/toml'),
        ('output', 'Findings', 'findings.json', 'output', 'application/json'))]
    record = json.loads((directory / 'findings.json').read_bytes())
    report = (directory / 'diagnostics.jsonl').read_bytes()

    matched = 0

    def origin(name, field):
        nonlocal matched
        start, end = field['bytes']['start'], field['bytes']['end']
        value = json.loads(report[start:end])
        # The selected Clippy fields in this example keep their reported values.
        if value != field['value']:
            raise ValueError(f'{name}: mapped field and report bytes disagree')
        matched += 1
        text = str(value).lower() if isinstance(value, bool) else str(value)
        return fact(name, f'{text} (report bytes [{start:,}, {end:,}))')

    rows = record['rows']
    groups = []
    for row in rows:
        fields = [origin(key, field) for key, field in row['fields'].items()]
        for site in row['locations']:
            fields.extend(origin(key, field) for key, field in site.items())
            file, start, end = (site[k]['value'] for k in ('file', 'byte_start', 'byte_end'))
            fields.append(fact('Reported source range', f'{file} [{start:,}, {end:,})'))
        groups.append(dict(title=row['fields']['rule']['value'], fields=fields))
    completion = record.get('completion')
    if completion is not None:
        groups.append(dict(title='End of report', fields=[origin('Build succeeded', completion)]))
    counts = [count('Findings imported', len(rows)),
              count('Fields mapped', sum(len(row['fields']) for row in rows)),
              count('Locations reported', sum(len(row['locations']) for row in rows)),
              count('Field matches report bytes', matched, matched > 0),
              count('Completion marker read', int(completion is not None), completion is not None)]
    trace = report_trace(directory, artifacts, record, report)
    path = directory / 'showcase-trace.json'
    if write:
        path.write_text(json.dumps(trace, separators=(',', ':')) + '\n', encoding='utf-8')
    elif json.loads(path.read_bytes()) != trace:
        raise ValueError('regenerate the mapping trace')
    artifacts.append(artifact(directory, 'element-trace', 'Element trace', path.name, 'trace', 'application/json'))
    model = figure(trace['title'], trace['summary'], artifacts, 'Map', counts, groups)
    model['explore'] = {'trace': 'element-trace'}
    return model


def specification(directory):
    artifacts = [artifact(directory, *args) for args in (
        ('spec', 'Specification', 'entries.md', 'input', 'text/markdown'),
        ('output', 'Requirement set', 'entries-set.json', 'output', 'application/json'),
        ('record', 'Import report', 'entries-import.json', 'evidence', 'application/json'))]
    artifacts[1]['kind'] = 'requirements'
    record = json.loads((directory / 'entries-import.json').read_bytes())
    requirement_set = record['set']
    source, = requirement_set['sources']
    if (source['sha256'] != artifacts[0]['sha256'] or source['byte_len'] != artifacts[0]['bytes']
            or requirement_set != json.loads((directory / 'entries-set.json').read_bytes())):
        raise ValueError('the import report names a different specification or requirement set')
    rows, missing = requirement_set['requirements'], record['undeclared']
    fields = [('id', 'Identifier'), ('shall', 'Statement'), ('acceptance', 'Acceptance'),
              ('strength', 'Strength'), ('domain', 'Domain'), ('targets', 'Targets')]
    counts = []
    for key, title in fields[:4]:
        found = sum(bool(r.get(key)) for r in rows)
        counts.append(count(f'Requirements with {title.lower()}' if key not in ('id', 'shall') else
                            f'Requirements with {"an identifier" if key == "id" else "a statement"}',
                            found, found == len(rows)))
    for key in ('domain', 'targets'):
        n = sum(key in absent for absent in missing.values())
        counts.append(count(f'Undeclared {key}', n))
    skipped = record['skipped']
    counts.append(count('Skipped entries (expected none)', len(skipped), not skipped))
    groups = []
    for row in rows:
        parts = [fact(title, ', '.join(row[key]) if isinstance(row[key], list) else row[key])
                 for key, title in fields if key in row]
        if row['id'] in missing:
            parts.append(fact('Undeclared', ', '.join(missing[row['id']])))
        groups.append(dict(title=row['id'], fields=parts))
    if skipped:
        groups.append(dict(title='Skipped entries', fields=[fact('Identifier', key) for key in skipped]))
    model = figure('From specification to requirement set',
                   'Read the statement and acceptance condition under each ID. Use the IDs to match requirements across exports.',
                   artifacts, 'Import', counts, groups)
    model['relations'][0]['check']['evidence'] = 'record'
    return model


if __name__ == '__main__':
    for name in ('report-mapping', 'specification'):
        directory = EXAMPLES / name
        model = mapped_report(directory, write=True) if name == 'report-mapping' else specification(directory)
        (directory / 'showcase.json').write_text(json.dumps(model, indent=2) + '\n', encoding='utf-8')
