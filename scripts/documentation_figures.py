#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Render the README and print figures with ReGen, without capturing screen pixels."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
DOC = ROOT / 'examples/documentation'


def view(name, title, description, nodes, edges, layout):
    return {'id': name, 'title': title, 'description': description, 'size': 'fit',
            'layout': layout, 'nodes': nodes,
            'edges': [{'id': f'link-{n}', 'from': source, 'to': target,
                       **({'label': label} if label else {})}
                      for n, (source, target, label) in enumerate(edges, 1)]}


def book(name, title, description, nodes, edges, layout=None, children=()):
    root = view(name, title, description, nodes, edges, layout or {'kind': 'architecture', 'direction': 'down'})
    return {'format': 'regen.diagram/1', 'id': name, 'root': name, 'title': title,
            'description': description, 'views': [root, *children]}


def crate_dataflow():
    layout = {'kind': 'data_flow',
              'lanes': [{'id': 'files', 'label': 'Input files'},
                        {'id': 'model', 'label': 'Application state'},
                        {'id': 'web', 'label': 'Preview and export'}],
              'steps': [{'id': step, 'label': step.title()}
                        for step in ('bind', 'read', 'transform', 'review', 'store', 'report')]}
    nodes = [{'id': crate, 'label': f'regen-{crate}', 'group': lane, 'stage': step,
              'data': {'kind': 'component', 'role': role}}
             for crate, lane, step, role in (
                 ('core', 'files', 'bind', 'input'),
                 ('build', 'files', 'read', 'backend'),
                 ('db', 'model', 'read', 'backend'),
                 ('formats', 'model', 'transform', 'backend'),
                 ('render', 'web', 'transform', 'backend'),
                 ('state', 'model', 'review', 'backend'),
                 ('dev', 'web', 'review', 'boundary'),
                 ('host', 'model', 'store', 'store'),
                 ('cli', 'web', 'report', 'boundary'))]
    edges = [('core', 'build', 'Artifact IDs'), ('build', 'formats', 'Documents'),
             ('build', 'db', 'SQL'), ('build', 'render', 'Templates'),
             ('db', 'formats', 'Rows'), ('formats', 'state', 'JSON'),
             ('render', 'dev', 'Pages'), ('state', 'host', 'State'),
             ('host', 'cli', 'JSON file'), ('dev', 'cli', 'Preview URL')]
    return book('crate-dataflow', 'Data flow through the workspace',
                'An application can supply an exported state file to the CLI. Site previews use a separate path.',
                nodes, edges, layout)


def layout_bubbles():
    # Name labels alone keep both exports within the README's SVG budget.
    # A technical label would also embed the monospace font and its notices.
    layout = {'kind': 'bubble_graph', 'metric': 'modules'}
    packages, children = [], []
    for package, role, modules in [('Collector', 'backend', ('sensor', 'buffer', 'clock', 'config', 'upload')),
                                   ('Storage', 'store', ('schema', 'queries', 'migrate', 'pool')),
                                   ('API', 'boundary', ('routes', 'auth', 'response')),
                                   ('Tests', 'external', ('fixtures', 'integration'))]:
        key = package.lower()
        packages.append({'id': key, 'label': package, 'weight': len(modules), 'child': key,
                         'data': {'kind': 'component', 'role': role}})
        children.append(view(key, package, f'Modules in {package}.',
                             [{'id': name, 'label': name} for name in modules], [], layout))
    return book('layout-bubbles', 'Packages in a collector repository',
                'Each package contains one disk per module. Package area scales with module count.',
                packages, [('collector', 'storage', 'Stores data'), ('api', 'storage', 'Reads samples'),
                           ('tests', 'collector', 'Tests ingest')], layout, children)


def documents():
    case = json.loads((DOC / 'showcase/document-engine.json').read_bytes())
    capture = case['captures']['element-trace']
    trace_bytes = (DOC / 'showcase/document-engine/element-trace.txt').read_bytes()
    if len(trace_bytes) != capture['bytes'] or hashlib.sha256(trace_bytes).hexdigest() != capture['sha256']:
        raise ValueError('The retained element trace differs from its document-engine capture')
    trace = json.loads(trace_bytes)
    layers = {layer['id']: layer for layer in trace['layers']}
    checks = {r['label']: r['check'] for r in case['model']['relations'] if 'check' in r}
    if (checks['Refuse null']['outcome'] != 'refused' or checks['Compare']['outcome'] != 'held'
            or layers['formatted']['artifact']['sha256'] != layers['rebuilt']['artifact']['sha256']):
        raise ValueError('Review the refusal and the normalized JSON comparison')
    # The overview follows values. The chain below follows files, including
    # both templates. A refused conversion never acquires a target artifact.
    nodes = [{'id': 'input', 'label': layers['input']['label']}]
    edges = []
    for key, action in [('formatted', 'Normalize'), ('toml', 'Convert'), ('rebuilt', 'Reconstruct'), ('report', 'Render')]:
        m = checks[action]['measure']
        edges.append((nodes[-1]['id'], key, action))
        nodes.append({'id': key, 'label': layers[key]['label'],
                      'technical': f"{m['covered']} of {m['total']} {m['unit']}"})
    nodes.extend([{'id': 'compare', 'label': 'Identical bytes', 'technical': 'Formatted vs rebuilt'},
                  {'id': 'null', 'label': layers['unsupported-input']['label']},
                  {'id': 'refusal', 'label': 'TOML refused', 'technical': 'No output'}])
    edges.extend([('formatted', 'compare', ''), ('rebuilt', 'compare', ''), ('null', 'refusal', 'Convert')])
    yield book('round-trip', 'Value coverage through a JSON round trip', trace['summary'], nodes, edges)
    case = json.loads((DOC / 'showcase/deployment-review.json').read_bytes())
    capture = case['captures']['element-trace']
    trace_bytes = (ROOT / capture['path']).read_bytes()
    if len(trace_bytes) != capture['bytes'] or hashlib.sha256(trace_bytes).hexdigest() != capture['sha256']:
        raise ValueError('The retained element trace differs from its deployment-review capture')
    trace = json.loads(trace_bytes)
    nodes = [{'id': layer['id'], 'label': layer['label'], 'technical': f"{layer['artifact']['bytes']} bytes"}
             for layer in trace['layers']]
    edges = [(source, step['target'], step['label'] if index == 0 else '')
             for step in trace['steps'] for index, source in enumerate(step['sources'])]
    # ReGen limits architecture drawings to nine nodes. Split at the two
    # independent components, retaining every file and joint in the record.
    for key, start, title in [('chain', 'sqlite', 'PostgreSQL deployment'),
                              ('guide', 'markdown', 'Two editions of the service guide')]:
        ids = {start}
        while True:
            reached = {node for a, b, _ in edges if a in ids or b in ids for node in (a, b)}
            if reached <= ids:
                break
            ids |= reached
        yield book(key, title, trace['summary'], [n for n in nodes if n['id'] in ids],
                   [edge for edge in edges if edge[0] in ids], {'kind': 'architecture', 'direction': 'right'})


def number_trace(trace):
    nodes, edges, selected = [], [], {}
    for layer, kind in zip(trace['layers'], ['start', 'step', 'end'], strict=True):
        (index, value), = [(i, u) for i, u in enumerate(layer['elements'])
                           if u['address'] == '/number' and u['role'] == 'value']
        selected[layer['id']] = index
        if value['text'] != '9007199254740993':
            raise ValueError('The integer in the guide did not survive the round trip')
        syntax = {'application/json': 'JSON', 'application/toml': 'TOML'}[layer['artifact']['media_type']]
        nodes.append({'id': layer['id'], 'label': f"{syntax} {value['kind']}",
                      'technical': value['text'], 'data': {'kind': kind}})
    for step in trace['steps']:
        source, = step['sources']
        target = step['target']
        link, = [l for l in step['links'] if l['from'] == selected[source] and l['to'] == selected[target]]
        if not {'address', 'value', 'lexeme'}.issubset(link['same']):
            raise ValueError('The selected trace no longer carries the same spelling and value')
        edges.append((source, target, step['label']))
    return book('number-trace', 'Element trace for /number', 'JSON number to TOML integer and back.',
                nodes, edges, {'kind': 'flowchart', 'direction': 'right'})


def render(binary, work):
    def run(*args):
        subprocess.run([binary, *args], cwd=work, stdout=subprocess.DEVNULL, check=True, timeout=60)

    (work / 'input.json').write_bytes((DOC / 'input.json').read_bytes())
    run('measure', '--from', 'json', '--to', 'toml', '--input', 'input.json',
        '--output', 'measured', '--inverse', '--trace')
    number = number_trace(json.loads((work / 'measured/regen-trace.json').read_bytes()))
    review = json.loads((ROOT / 'examples/diagrams/graph/flowchart.json').read_bytes())
    palette = json.loads((DOC / 'diagram-palette.json').read_bytes())
    for model in (*documents(), number, review, crate_dataflow(), layout_bubbles()):
        key = model['root']
        (work / 'book.json').write_text(json.dumps(model, ensure_ascii=False), encoding='utf-8')
        for mode in (['light'] if key == 'review' else ['light', 'dark']):
            config = {'format': 'regen.diagram-config/1', 'theme': 'critx-ai-2026',
                      'appearance': mode, 'background': 'transparent'}
            if key != 'review':
                config['palette'] = palette
            if len(model['views']) > 1:
                config['view'] = key
            (work / 'style.json').write_text(json.dumps(config), encoding='utf-8')
            run('diagram', '--input', 'book.json', '--config', 'style.json', '--to', 'svg', '--output', 'figure')
            output = (ROOT / 'examples/diagrams/publication/review.svg' if key == 'review'
                      else ROOT / 'assets/readme' / f'{key}-{mode}.svg')
            # These text assets use LF in the checkout, including the embedded font notice.
            svg = (work / 'figure' / f'view-1-{key}' / 'figure.svg').read_bytes()
            yield output, svg.replace(b'\r\n', b'\n')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', required=True, type=Path)
    parser.add_argument('--write', action='store_true', help='replace the selected SVGs instead of checking them')
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix='regen-figures-') as tmp:
        drawings = dict(render(args.binary.resolve(strict=True), Path(tmp)))
    for path, data in drawings.items():
        if args.write:
            path.write_bytes(data)
        elif not path.is_file() or path.read_bytes() != data:
            raise SystemExit(f'{path.relative_to(ROOT)}: regenerate with --write and review the new figure')
    print(f'{len(drawings)} native ReGen SVGs ' + ('written' if args.write else 'verified'))


if __name__ == '__main__':
    main()
