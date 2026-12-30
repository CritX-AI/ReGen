# SPDX-License-Identifier: Apache-2.0
"""Record the catalog conversions and join template observations to the JSON trace."""
from collections import Counter
from hashlib import sha256
import json
import subprocess


def write_json(path, value):
    path.write_text(json.dumps(value, ensure_ascii=False, separators=(',', ':')) + '\n', encoding='utf-8')


def add_table(trace, report, table, evidence, output):
    """Match each emitted cell to the JSON lookup that supplied it, even for equal values."""
    source = trace['layers'][1]
    fields = {e['address']: (i, e) for i, e in enumerate(source['elements'])
              if e['role'] == 'value' and e['kind'] in ('string', 'number')}
    cells, rules, links = [], [], []
    events = report['observations']
    for event in events:
        if event['event'] != 'emit':
            continue
        expression = event['occurrences'][-1]
        if events[expression]['kind'] != 'interpolation':
            continue
        lookup, = (events[i] for i in event['contributor_events']
                   if events[i]['event'] == 'lookup' and events[i]['consumer'] == expression)
        direct = lookup['direct']
        index, field = fields.pop(direct['pointer'])
        span = direct['span']
        start, end = event['start'], event['end']
        if (span['sha256'] != source['artifact']['sha256']
                or (span['start'], span['end']) != (field['span']['start'], field['span']['end'])
                or not 0 <= start < end <= len(table)
                or table[start:end].decode() != str(json.loads(field['text']))):
            raise ValueError(f"{field['address']}: report cell differs from the traced JSON value")
        label = '{{ ' + lookup['key'] + ' }}'
        rule = next((r for r in rules if r['label'] == label), None)
        if rule is None:
            rule = dict(label=label, effect='mapped', basis='run', count=0)
            rules.append(rule)
        rule['count'] += 1
        links.append({'from': index, 'to': len(cells), 'rule': rules.index(rule), 'same': ['value']})
        cells.append(dict(address=field['address'], label=field['label'], role='value', kind='cell',
                          text=table[start:end].decode(), group=None, span=dict(start=start, end=end)))
    if fields or not cells:
        raise ValueError('each catalog scalar must supply one table cell')
    n = len(cells)
    trace['layers'].append(dict(id='table', label=output['label'], role='target', rank=2, lane=1,
                                artifact={k: output[k] for k in ('id', 'bytes', 'sha256', 'media_type')},
                                universe='typed_values', unit='cells', groups=[], elements=cells,
                                totals=dict(elements=n, listed=n)))
    trace['steps'].append(dict(id='render', label='Render', adapter=report['implementation'],
        disposition='completed', sources=[source['id']], target='table',
        scope=dict(universe='scalars', measured=n, outside=len(source['elements']) - n,
                   reason='Only scalar values supply table cells.'),
        rules=rules, links=links, ends=[], starts=[], totals=dict(links=n, carried=n, ended=0, started=0),
        evidence=[dict(role='provenance', id=evidence['href'], bytes=evidence['bytes'], sha256=evidence['sha256'])]))
    for key in ('elements_listed', 'elements_total', 'links_listed', 'links_total'):
        trace['listing'][key] += n


def cell_details(trace, yaml):
    """Follow occurrence indexes, never a search for the first matching text."""
    source, intermediate, target, table = trace['layers']
    read, write, render = trace['steps']
    inputs = {link['to']: link for link in read['links']}
    outputs = {link['from']: link for link in write['links']}

    def byte_range(element):
        span = element['span']
        return f"[{span['start']}, {span['end']})"

    for emitted in render['links']:
        index = emitted['from']
        original = source['elements'][inputs[index]['from']]
        line = 1 + yaml.count(b'\n', 0, original['span']['start'])
        cell = table['elements'][emitted['to']]
        fields = [('YAML source', f"Line {line}, bytes {byte_range(original)}"),
                  ('Read rule', read['rules'][inputs[index]['rule']]['label']),
                  ('JSON bytes', byte_range(intermediate['elements'][index])),
                  ('Write rule', write['rules'][outputs[index]['rule']]['label']),
                  ('TOML bytes', byte_range(target['elements'][outputs[index]['to']])),
                  ('Template', render['rules'][emitted['rule']]['label']),
                  ('Table bytes', byte_range(cell))]
        yield dict(title=f"{cell['label']} = {cell['text']}",
                   fields=[dict(label=k, value=v) for k, v in fields])


def record(binary, directory, work):
    work.mkdir()
    for name in ('catalog.yaml', 'summary.html.tera'):
        (work / name).write_bytes((directory / name).read_bytes())

    def run(*args):
        return subprocess.check_output([binary, *args], cwd=work, timeout=60)

    artifacts = []

    def artifact(key, label, name, role, media):
        data = (directory / name).read_bytes()
        item = dict(id=key, label=label, href=name, role=role, media_type=media,
                    bytes=len(data), sha256=sha256(data).hexdigest())
        artifacts.append(item)
        return item

    title = 'From a YAML catalog to TOML and a summary table'
    summary = 'Trace each table cell through JSON to the YAML input. Follow the same JSON value into TOML.'
    steps = []
    for source, target in [('yaml', 'json'), ('json', 'toml')]:
        spec = {'from': source, 'to': target, 'input': 'catalog.' + source}
        steps.append(spec)
        run('convert', '--from', source, '--to', target, '--input', spec['input'], '--output', target)
        data = (work / target / ('result.' + target)).read_bytes()
        (work / ('catalog.' + target)).write_bytes(data)
        (directory / ('catalog.' + target)).write_bytes(data)
    write_json(work / 'steps.json', dict(format='regen.trace-steps/1', steps=steps))
    trace = json.loads(run('trace', '--steps', 'steps.json'))
    if trace['listing']['mode'] != 'complete':
        raise ValueError('the catalog requires a complete trace')
    trace.update(title=title, summary=summary)
    for layer, fmt in zip(trace['layers'], ['yaml', 'json', 'toml'], strict=True):
        layer['label'] = 'Catalog ' + fmt.upper()
        item = artifact(layer['id'], layer['label'], 'catalog.' + fmt,
                        'input' if fmt == 'yaml' else 'output', layer['artifact']['media_type'])
        if item['sha256'] != layer['artifact']['sha256']:
            raise ValueError(f'{fmt}: the conversion and trace name different bytes')
    trace['steps'][0]['label'] = 'Read catalog'
    trace['steps'][1]['label'] = 'Write TOML'
    run('render', '--input', 'catalog.json', '--template', 'summary.html.tera', '--output', 'report')
    table = (work / 'report/index.html').read_bytes()
    (directory / 'table.html').write_bytes(table)
    (directory / 'render.json').write_bytes((work / 'report/regen-render.json').read_bytes())
    artifact('template', 'Table template', 'summary.html.tera', 'configuration', 'text/x-tera')
    output = artifact('table', 'Summary table', 'table.html', 'output', 'text/html')
    evidence = artifact('observations', 'Render observations', 'render.json', 'evidence', 'application/json')
    add_table(trace, json.loads((directory / 'render.json').read_bytes()), table, evidence, output)
    write_json(directory / 'showcase-trace.json', trace)
    artifact('element-trace', 'Element trace', 'showcase-trace.json', 'trace', 'application/json')

    layers = {layer['id']: layer for layer in trace['layers']}
    relations, views = [], []
    for step in trace['steps']:
        source, target = layers[step['sources'][0]], layers[step['target']]
        counts = Counter(link['rule'] for link in step['links'])
        n = step['totals']['carried']
        if n != step['scope']['measured'] or n != sum(counts.values()):
            raise ValueError(f"{step['id']}: incomplete catalog mapping")
        unit = 'values' if step['id'] == 'render' else 'typed values'
        note = f"{n} of {n} {unit} from {source['label']} have a counterpart in {target['label']}."
        check = dict(title=step['label'], summary=note, outcome='held', view=step['id'],
                     evidence='observations' if step['id'] == 'render' else 'element-trace',
                     measure=dict(covered=n, total=n, unit=unit))
        if step['id'] == 'render':
            check['groups'] = list(cell_details(trace, (directory / 'catalog.yaml').read_bytes()))
        relations.append({'from': source['id'], 'to': target['id'], 'label': step['label'], 'check': check})
        bands = [dict(label=step['rules'][i]['label'], state='mapped', count=count,
                      source=dict(label=source['label']), target=dict(label=target['label'])) for i, count in counts.items()]
        views.append(dict(id=step['id'], title=step['label'], level='transformation', summary=note,
                          source=source['label'], target=target['label'], unit=unit, rules=bands))
    relations.append({'from': 'template', 'to': 'table', 'label': 'Render'})
    write_json(directory / 'showcase.json', dict(format='regen.static-showcase/1', title=title, summary=summary,
               artifacts=artifacts, relations=relations, views=views, explore={'trace': 'element-trace'}, notes=[]))
