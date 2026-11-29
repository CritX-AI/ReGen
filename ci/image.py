#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Prepare the image from the Linux archive, or check it with docker or podman."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile

from dist import LINUX, ROOT, names, smoke, version


def context(assets, destination):
    base, filename, exe = names(LINUX)
    destination.mkdir(parents=True)
    with tarfile.open(assets / filename) as archive:
        for member in archive:
            if not member.isfile() or not member.name.startswith(base + '/') or '..' in Path(member.name).parts:
                raise ValueError(f'unexpected release member: {member.name}')
        archive.extractall(destination, filter='data')
    payload = destination / 'payload'
    (destination / base).rename(payload)
    for file in ('Dockerfile', '.dockerignore'):
        shutil.copyfile(ROOT / file, destination / file)
    # Normalise implicit directory metadata as well as file metadata for rebuilds.
    for path in [*payload.rglob('*'), payload]:
        path.chmod(0o755 if path.is_dir() or path == payload / exe else 0o644)
        os.utime(path, (0, 0))


def check(runtime, image, binary, revision):
    info, = json.loads(subprocess.check_output([runtime, 'image', 'inspect', image]))
    config = info['Config']
    labels = {'source': 'https://github.com/CritX-AI/ReGen', 'revision': revision, 'version': version(),
              'licenses': 'Apache-2.0', 'title': 'ReGen', 'description': 'Full ReGen document transformation CLI',
              'url': 'https://regen.critx.ai/'}
    if ((info['Os'], info['Architecture'], config['User'], config['WorkingDir'], config['Entrypoint'], config['Cmd']) !=
            ('linux', 'amd64', '65532:65532', '/work', ['regen'], ['--help']) or
            any(config['Labels'].get('org.opencontainers.image.' + k) != v for k, v in labels.items())):
        raise ValueError('image platform, configuration or labels differ from the release contract')
    def command(work):
        args = [runtime, 'run', '--rm', '-i', '--network=none', '--read-only']
        if work:
            if runtime == 'podman':
                args += ['--userns=keep-id']
            args += ['--user', f'{os.getuid()}:{os.getgid()}', '-v', f'{work}:/work:Z']
        return [*args, image]
    if subprocess.check_output([*command(None), 'capabilities']) != subprocess.check_output([binary, 'capabilities']):
        raise ValueError('image capabilities differ from the Linux archive')
    print(smoke(binary, 'all', version(), command=command))
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        (root / 'input.json').write_text('{"value":42}\n', encoding='ascii')
        for args in (['convert', '--from', 'json', '--to', 'toml', '--input', 'input.json', '--output', 'out'],
                     ['init', '--kind', 'site', '--output', 'site'], ['run', '--root', 'site']):
            subprocess.run([*command(root), *args], check=True)
        if not (root / 'out/result.toml').is_file() or not (root / 'site/public/index.html').is_file():
            raise ValueError('missing conversion or starter output')
        if any((p.stat().st_uid, p.stat().st_gid) != (os.getuid(), os.getgid()) for p in root.rglob('*')):
            raise ValueError('mounted output is not owned by caller')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest='action', required=True)
    ctx = commands.add_parser('context')
    ctx.add_argument('assets', type=Path)
    ctx.add_argument('destination', type=Path)
    run = commands.add_parser('check')
    run.add_argument('runtime', choices=['docker', 'podman'])
    run.add_argument('image')
    run.add_argument('binary', type=Path)
    run.add_argument('revision')
    args = parser.parse_args()
    if args.action == 'context':
        context(args.assets, args.destination)
    else:
        check(args.runtime, args.image, args.binary, args.revision)
