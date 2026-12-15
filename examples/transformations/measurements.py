#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Regenerate the example measurements and pack the files they identify."""
import argparse
from datetime import date, datetime, timezone
from hashlib import sha256
import json
from pathlib import Path
import platform
import re
import shutil
import subprocess
import tarfile
import tempfile

from inputs.requirements.projects import produce, showcase

LIBRARY = Path(__file__).resolve().parent
PACKET = 'measurement-files.tar.xz'
BUILD = 'measurement-build.json'
SUMMARY = 'docs/evidence/2.0.0-commands.json'
MODEL = 'inputs/requirements/projects/medical/measure/model/regen-metrics.json'


def json_text(value):
    return json.dumps(value, ensure_ascii=False, indent=2) + '\n'


def replace_once(text, pattern, replacement):
    result, count = re.subn(pattern, lambda _: replacement, text, flags=re.MULTILINE)
    if count != 1:
        raise ValueError(f'expected one measurement reference matching {pattern!r}, found {count}')
    return result


def cite(text, path, digest):
    field = rf'("path": "{re.escape(path)}",\n\s*"sha256": ")[0-9a-f]{{64}}"'
    match = re.search(field, text)
    if not match:
        raise ValueError(f'no evidence citation for {path}')
    return replace_once(text, field, match[1] + digest + '"')


def publications(library, records, verified=None):
    """Derive the public references from the staged records, before replacing retained files."""
    root = library.parents[1]
    build = json.loads((records / BUILD).read_bytes())
    for path in records.rglob('regen-metrics.json'):
        record = json.loads(path.read_bytes())
        if record.get('format') == 'regen.transformation-metrics/2':
            if verified is None:
                verified = verify_members(records)
            identity = verified[path.relative_to(records)]
        else:
            identity = record['implementation']
        if (identity['version'], identity['package_sha256']) != (build['reported_version'], build['executable_sha256']):
            raise ValueError(f'{path}: measurement and build record disagree')
    observed = (f"The 22 records were measured on {build['date']} on {build['system']} with a build of "
                f"commit {build['commit'][:7]} (Rust {build['rust_version']})")
    path = library / 'README.md'
    paragraph = (f"{observed}. In each companion's `manifest.json`, `producer.version` and `producer.sha256` "
                 f"match `reported_version` and `executable_sha256` in the [build record]({BUILD}). "
                 "These measurements supersede the 2.0.0 records, whose files were not kept as a complete set.")
    yield path, replace_once(path.read_text(encoding='utf-8'), r'^The 22 records were measured .+$', paragraph)
    summary = json.loads((root / SUMMARY).read_bytes())
    scope = summary['replacement_measurements']['scope']
    summary['replacement_measurements'] = {'build_record': f'examples/transformations/{BUILD}', **build, 'scope': scope}
    encoded = json_text(summary)
    yield root / SUMMARY, encoded
    case = root / 'docs/qualification.md'
    measured = date.fromisoformat(build['date'])
    statement = (f"The 22 measurement records are from {measured:%B} {measured.day}, {measured.year}, "
                 f"on {build['system']} with Rust {build['rust_version']}.")
    text = replace_once(case.read_text(encoding='utf-8'),
                        r'The 22 measurement records are from [^"\n]+? with Rust \d+\.\d+\.\d+\.',
                        statement)
    text = cite(text, 'examples/transformations/' + MODEL, sha256((records / MODEL).read_bytes()).hexdigest())
    yield case, cite(text, SUMMARY, sha256(encoded.encode()).hexdigest())


def verified_companion(binary, source, record):
    with tempfile.TemporaryDirectory(prefix='regen-verify-') as tmp:
        path = Path(tmp) / 'regen-evidence.zip'
        with path.open('wb') as dest:
            shutil.copyfileobj(source, dest)
        def read(name):
            result = subprocess.run([binary, 'evidence', 'read', path, name], capture_output=True)
            if result.returncode:
                raise ValueError(f'{record}: {result.stderr.decode(errors="replace").strip()}')
            return result.stdout
        manifest = json.loads(read('manifest.json'))
        if read('regen-metrics.json') != record.read_bytes():
            raise ValueError(f'{record}: packed companion retains another measurement')
        return {'version': manifest['producer']['version'], 'package_sha256': manifest['producer']['sha256']}


def verify_publications(library, verified=None):
    for path, expected in publications(library, library, verified):
        if path.read_text(encoding='utf-8') != expected:
            raise ValueError(f'{path}: does not match {BUILD} or the retained records')


def members(root):
    refs = {}
    for record in root.rglob('regen-metrics.json'):
        if json.loads(record.read_bytes()).get('format') == 'regen.transformation-metrics/2':
            # A 2.1 record keeps its format records in the complete record beside it, which the packet holds.
            refs[(record.relative_to(root).parent / 'regen-evidence.zip').as_posix()] = record.relative_to(root), None
            continue
        for item in json.loads(record.read_bytes())['evidence']:
            name = item['id']
            if Path(name).name != name or name in ('', '.', '..'):
                raise ValueError(f'{record}: expected a sibling file, got {name!r}')
            path = record.relative_to(root)
            member = (path.parent / name).as_posix()
            if member in refs:
                raise ValueError(f'{record}: duplicate evidence {name}')
            refs[member] = path, item
    if not refs:
        raise ValueError('no measurement evidence found')
    return refs


def pack(root, refs):
    with tarfile.open(root / PACKET, 'w:xz', format=tarfile.USTAR_FORMAT) as packet:
        for name in sorted(refs):
            info = tarfile.TarInfo(name)  # zero time, uid and gid; no owner names
            info.mode = 0o644
            info.size = (root / name).stat().st_size
            with (root / name).open('rb') as source:
                packet.addfile(info, source)


def population():
    """The record paths the producers write, relative to the library: what the retained set must be."""
    projects = produce.HERE.relative_to(LIBRARY)
    paths = set()
    for project, spec in produce.PROJECTS.items():
        kept = ['production/rst'] + (['production/reqif'] if spec['first'][1] == 'reqif' else [])
        kept += [f'measure/{step[0].lower()}' for step in spec['steps']]
        paths |= {projects / project / name / 'regen-metrics.json' for name in kept}
    for project in ('csv', 'xml', 'html'):
        paths |= {Path('showcases') / project / step[3] / 'regen-metrics.json' for step in showcase.CHAINS[project][3]}
    return paths


def verify_population(root):
    found = {p.relative_to(root) for p in root.rglob('regen-metrics.json')}
    expected = population()
    if found != expected:
        missing = ', '.join(sorted(p.as_posix() for p in expected - found))
        extra = ', '.join(sorted(p.as_posix() for p in found - expected))
        raise ValueError(f'the measurement records differ from the producers\' set of {len(expected)}: '
                         f'missing [{missing}], not produced [{extra}]')
    return len(found)


def verify(root, binary='regen'):
    """The exact record set the producers write, then every member of the packet against its record."""
    count = verify_population(root)
    print(f'PASS measurement records: the {count} records the producers write')
    return verify_members(root, binary)


def verify_members(root, binary='regen'):
    verified = {}
    pending = members(root)
    count = len(pending)
    with tarfile.open(root / PACKET, 'r|xz') as packet:
        for member in packet:
            if member.name not in pending or not member.isfile():
                raise ValueError(f'{PACKET}: unexpected member {member.name}')
            record, item = pending.pop(member.name)
            source = packet.extractfile(member)
            if item is None:
                verified[record] = verified_companion(binary, source, root / record)
            elif member.size != item['bytes'] or sha256(source.read()).hexdigest() != item['sha256']:
                raise ValueError(f'{record}: {member.name} differs in length or digest')
    if pending:
        raise ValueError(f'{PACKET}: missing {", ".join(sorted(pending))}')
    print(f'PASS {PACKET}: verified {count} named files')
    return verified


def regenerate(binary, commit, rust_version):
    if not re.fullmatch(r'[0-9a-f]{40}', commit) or not re.fullmatch(r'\d+\.\d+\.\d+', rust_version):
        raise ValueError('supply the full source commit and numeric rustc version from the executable build')
    caps = json.loads(subprocess.check_output([str(binary), 'capabilities']))
    build = dict(commit=commit, date=datetime.now(timezone.utc).date().isoformat(),
                 system=f'{platform.system()} {platform.machine()}', rust_version=rust_version,
                 features=caps['features'], executable_sha256=caps['package_sha256'], reported_version=caps['version'])
    # All producers finish in scratch before a single retained record changes.
    with tempfile.TemporaryDirectory(prefix='regen-measurements-') as tmp:
        work = Path(tmp)
        stage = work / 'records'
        projects = stage / produce.HERE.relative_to(LIBRARY)
        for project, spec in produce.PROJECTS.items():
            produce.produce(binary, work, project, spec, None, projects)
        for project in ('csv', 'xml', 'html'):
            showcase.format_chain(LIBRARY, project, binary, work / project, output=stage)
        verify_population(stage)
        refs = members(stage)
        pack(stage, refs)
        if (stage / PACKET).stat().st_size > 4 * 1024 * 1024:
            raise ValueError(f'{PACKET} exceeds 4 MiB')
        verified = verify(stage, binary)
        (stage / BUILD).write_text(json_text(build), encoding='utf-8')
        pages = list(publications(LIBRARY, stage, verified))
        for path in stage.rglob('*'):
            if path.is_file():
                relative = path.relative_to(stage)
                dest = LIBRARY / relative
                if relative.as_posix() not in refs or dest.exists():
                    shutil.copyfile(path, dest)
        for path, text in pages:
            path.write_bytes(text.encode())


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--verify', action='store_true',
                        help='only check the retained records, the packet and the pages that cite the build record')
    parser.add_argument('--binary', type=Path)
    parser.add_argument('--commit', help='full source commit from the executable build')
    parser.add_argument('--rust-version', help='rustc version from the executable build')
    args = parser.parse_args()
    if args.verify:
        if args.commit or args.rust_version:
            parser.error('--verify takes --binary for reading 2.1 companions, not build metadata')
        verified = verify(LIBRARY, args.binary.resolve(strict=True) if args.binary else 'regen')
        verify_publications(LIBRARY, verified)
        print('PASS measurement pages: each states the build record')
    elif not (args.binary and args.commit and args.rust_version):
        parser.error('supply --binary, --commit and --rust-version to measure again, or --verify to check')
    else:
        regenerate(args.binary.resolve(strict=True), args.commit, args.rust_version)
