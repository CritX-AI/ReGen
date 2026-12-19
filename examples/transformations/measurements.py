#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Verify the example measurements and their complete records in scratch."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile

from inputs.requirements.projects import produce, showcase

LIBRARY = Path(__file__).resolve().parent
PACKET = 'measurement-files.tar.xz'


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
    """The record paths the producers write, relative to the library."""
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


def showcase_metrics():
    """Only the measurements offered as downloads by the five figures."""
    for project, (_, _, _, steps) in showcase.CHAINS.items():
        parent = produce.HERE.relative_to(LIBRARY) if project in produce.PROJECTS else Path('showcases')
        for _, _, _, step in steps:
            yield parent / project / step / 'regen-metrics.json'


def check_showcases(stage, library, update=False):
    paths = list(showcase_metrics())
    for path in paths:
        dest = library / path
        if update:
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(stage / path, dest)
        elif not dest.is_file() or dest.read_bytes() != (stage / path).read_bytes():
            raise ValueError(f'{path.as_posix()}: showcase differs from the measurement. '
                             'Use --update-showcases for an intentional change.')
    print(f'PASS {len(paths)} showcase measurements')


def check(binary, work_dir=None, update=False):
    caps = json.loads(subprocess.check_output([binary, 'capabilities'], timeout=60))
    identity = {'version': caps['version'], 'package_sha256': caps['package_sha256']}
    with tempfile.TemporaryDirectory(prefix='regen-measurements-', dir=work_dir) as tmp:
        work = Path(tmp)
        stage = work / 'records'
        projects = stage / produce.HERE.relative_to(LIBRARY)
        for project, spec in produce.PROJECTS.items():
            produce.produce(binary, work, project, spec, None, projects)
        for project in ('csv', 'xml', 'html'):
            showcase.format_chain(LIBRARY, project, binary, work / project, output=stage)
        verify_population(stage)
        pack(stage, members(stage))
        if (stage / PACKET).stat().st_size > 4 * 1024 * 1024:
            raise ValueError(f'{PACKET} exceeds 4 MiB')
        verified = verify_members(stage, binary)
        for record in population():
            if verified.get(record) != identity:
                raise ValueError(f'{record}: expected a complete record from {binary} matching regen capabilities')
        print(f'PASS {len(verified)} measurements and complete records from {binary}')
        check_showcases(stage, LIBRARY, update)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, required=True)
    parser.add_argument('--work-dir', type=Path, help='parent directory for temporary files')
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--check', action='store_true', help='compare showcase downloads (default)')
    mode.add_argument('--update-showcases', action='store_true', help='replace only the showcase metrics')
    args = parser.parse_args()
    try:
        check(args.binary.resolve(strict=True), args.work_dir, args.update_showcases)
    except (OSError, ValueError, KeyError, RuntimeError, subprocess.SubprocessError) as error:
        parser.exit(1, f'FAIL: {error}\n')
