#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Record all ten kept guide showcase cases with the supplied executable.

Replays the eight project figures in temporary directories to bind their inputs
into `examples/documentation/showcase/projects.json`, and runs
`regen documentation --record-showcase SOURCE_ROOT` to record `document-engine`
and `deployment-review` with their captures in `examples/documentation/showcase/`.

The transformation examples supply the figure downloads. Check their bytes here.
"""
import argparse
import hashlib
import json
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
EXAMPLES = ROOT / 'examples'
LIBRARY = EXAMPLES / 'transformations'
sys.path.insert(0, str(LIBRARY))
from inputs.requirements.projects import produce, showcase
from showcases import value_trace

RECORD = EXAMPLES / 'documentation/showcase/projects.json'


def digest(data):
    return hashlib.sha256(data).hexdigest()


def record(binary, work):
    binary = binary.resolve(strict=True)
    caps = json.loads(subprocess.check_output([binary, 'capabilities'], timeout=60))
    cases = {}

    def snapshot(source, target, names):
        pins = {}
        target.mkdir(parents=True, exist_ok=True)
        for name in names:
            data = (source / name).read_bytes()
            (target / name).write_bytes(data)
            pins[(source / name).relative_to(ROOT).as_posix()] = digest(data)
        return pins

    def compare(directory, fresh, pins):
        model = (fresh / 'showcase.json').read_bytes()
        for name in ['showcase.json', *(a['href'] for a in json.loads(model)['artifacts'])]:
            if (fresh / name).read_bytes() != (directory / name).read_bytes():
                raise ValueError(f'{directory.name}: {name} differs; regenerate the example and its retained records together')
        cases[directory.relative_to(EXAMPLES).as_posix()] = {'model_sha256': digest(model), 'inputs': pins}

    source = produce.HERE
    produce.HERE = work / 'inputs'
    try:
        for project in ('set-d', 'set-c'):
            pins = snapshot(source / project, produce.HERE / project, ['records.json', 'records-mapping.json', *produce.RESOURCES])
            produce.produce(binary, work / 'runs', project, produce.PROJECTS[project], None, work / 'projects')
            compare(source / project, work / 'projects' / project, pins)
    finally:
        produce.HERE = source

    for project in ('csv', 'xml', 'html'):
        _, first, _, steps = showcase.CHAINS[project]
        pins = snapshot(LIBRARY / 'inputs', work / 'library/inputs', [first.removesuffix('.txt')])
        expected = [steps[0][2]] + (['note.xml'] if project == 'xml' else [])
        pins.update(snapshot(LIBRARY / 'expected', work / 'library/expected', expected))
        showcase.format_chain(work / 'library', project, binary, work / project, output=work / 'formats')
        compare(LIBRARY / 'showcases' / project, work / 'formats/showcases' / project, pins)

    catalog = EXAMPLES / 'documentation/showcase/value-trace'
    fresh = work / 'value-trace'
    pins = snapshot(catalog, fresh, ['catalog.yaml', 'summary.html.tera'])
    value_trace.record(binary, fresh, work / 'catalog')
    compare(catalog, fresh, pins)

    imports = runpy.run_path(str(LIBRARY / 'showcases/imports.py'))
    for project in ('specification', 'report-mapping'):
        dest = work / project
        if project == 'specification':
            pins = snapshot(EXAMPLES / project, dest, ['entries.md'])
            args = [binary, 'requirement-set', '--root', dest, '--input', 'entries.md', '--format', 'markdown']
            for path, opts in [('entries-import.json', []), ('entries-set.json', ['--emit', 'set'])]:
                (dest / path).write_bytes(subprocess.check_output([*args, *opts], timeout=60))
            model = imports['specification'](dest)
        else:
            pins = snapshot(EXAMPLES / project, dest, ['diagnostics.jsonl', 'clippy-jsonl.toml'])
            (dest / 'findings.json').write_bytes(subprocess.check_output([binary, 'map', '--root', dest, '--mapping', 'clippy-jsonl.toml', '--input', 'diagnostics.jsonl'], timeout=60))
            (dest / 'source-index.json').write_bytes(subprocess.check_output([binary, 'source-index', '--format', 'jsonl'], input=(dest / 'diagnostics.jsonl').read_bytes(), timeout=60))
            model = imports['mapped_report'](dest, write=True)
        (dest / 'showcase.json').write_text(json.dumps(model, indent=2) + '\n', encoding='utf-8')
        compare(EXAMPLES / project, dest, pins)

    return {'format': 'regen.documentation-project-cases/1', 'regen_version': caps['version'],
            'executable_sha256': caps['package_sha256'], 'cases': cases}


def record_document_engine(binary, root=ROOT):
    binary = Path(binary).resolve(strict=True)
    source_root = Path(root).resolve(strict=True)
    raw = subprocess.check_output(
        [str(binary), 'documentation', '--record-showcase', str(source_root)],
        timeout=300,
    )
    recorded = json.loads(raw)
    if (recorded.get('format') != 'regen.documentation-showcase-recorded/1'
            or recorded.get('deployment', {}).get('record') != 'examples/documentation/showcase/deployment-review.json'):
        raise ValueError('record both native guide cases with the ReGen 2.2 checkout binary')
    return recorded


def record_all(binary, root=ROOT, record_path=RECORD):
    with tempfile.TemporaryDirectory(prefix='regen-guide-cases-') as tmp:
        projects = record(binary, Path(tmp))
    document_engine = record_document_engine(binary, root)
    Path(record_path).write_text(json.dumps(projects, indent=2) + '\n', encoding='utf-8')
    return document_engine, projects


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, required=True)
    args = parser.parse_args(argv)
    record_all(args.binary)


if __name__ == '__main__':
    main()
