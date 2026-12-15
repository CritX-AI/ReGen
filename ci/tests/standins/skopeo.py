#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Stand-in for the image copier (`skopeo`) whose registry is a local OCI layout per repository.

`docker://HOST/PATH:TAG` maps to the OCI layout $STANDIN_OCI_ROOT/HOST/PATH; `oci:DIR:TAG` names a
layout directly. Implements `inspect --raw`, `copy --preserve-digests` from `oci-archive:` or `oci:`,
`login` and `logout`. Copies keep every byte: the manifest and blobs land under their own digests. A rule in
fail.json beside the layouts makes a copy fail, lose its reply or interrupt the caller.
"""
import hashlib
import json
import os
from pathlib import Path
import re
import signal
import sys
import tarfile
import time

import journal as shared

REF_NAME = 'org.opencontainers.image.ref.name'


def destination(reference):
    root = Path(os.environ['STANDIN_OCI_ROOT'])
    if reference.startswith('docker://'):
        found = re.fullmatch(r'([^/]+)/(.+?)(?::([^:/@]+))?(?:@(sha256:[0-9a-f]{64}))?', reference[9:])
        if not found:
            raise SystemExit(f'invalid reference format: {reference}')
        return root / found[1] / found[2], found[3], found[4]
    if reference.startswith('oci:'):
        directory, _, tag = reference[4:].rpartition(':')
        return Path(directory), tag, None
    raise SystemExit(f'unsupported transport in {reference}')


def read_index(layout):
    path = layout / 'index.json'
    return json.loads(path.read_text()) if path.exists() else {'schemaVersion': 2, 'manifests': []}


def journal(event):
    with (Path(os.environ['STANDIN_OCI_ROOT']) / 'journal.jsonl').open('a') as out:
        print(json.dumps(event), file=out)
    shared.record('image', event['op'], event['target'])


def rule(operation):
    path = Path(os.environ['STANDIN_OCI_ROOT']) / 'fail.json'
    if not path.exists():
        return None
    rules = json.loads(path.read_text())
    for item in rules:
        if item['op'] == operation and item.get('times', 1) > 0:
            item['times'] = item.get('times', 1) - 1
            path.write_text(json.dumps(rules))
            return item
    return None


def inspect(reference):
    shared.record('image', 'inspect', reference)
    layout, tag, digest = destination(reference)
    for entry in read_index(layout)['manifests']:
        if (digest and entry['digest'] == digest) or (tag and entry.get('annotations', {}).get(REF_NAME) == tag):
            sys.stdout.buffer.write((layout / 'blobs/sha256' / entry['digest'][7:]).read_bytes())
            return 0
    print(f'time="..." level=fatal msg="Error parsing image name \\"{reference}\\": reading manifest {tag or digest} '
          f'in {reference[9:]}: manifest unknown"', file=sys.stderr)
    return 1


def read_source(source):
    """Files of an OCI layout given as oci-archive:FILE or oci:DIR."""
    files = {}
    if source.startswith('oci-archive:'):
        with tarfile.open(source[len('oci-archive:'):]) as archive:
            for member in archive:
                if member.isfile():
                    files[member.name.removeprefix('./')] = archive.extractfile(member).read()
    elif source.startswith('oci:'):
        root = Path(source[4:])
        files = {p.relative_to(root).as_posix(): p.read_bytes() for p in root.rglob('*') if p.is_file()}
    else:
        raise SystemExit('stand-in copies from oci-archive: or oci: only')
    return files


def copy(source, target, preserve):
    if not preserve:
        raise SystemExit('stand-in requires --preserve-digests')
    item = rule('copy')
    if item and item.get('how') == 'slow':
        time.sleep(item.get('seconds', 30))
    if item and item.get('how', 'error') == 'error':
        print('time="..." level=fatal msg="writing manifest: unexpected status 500"', file=sys.stderr)
        return 1
    blobs, index = {}, None
    for name, content in read_source(source).items():
        if name == 'index.json':
            index = json.loads(content)
        elif name.startswith('blobs/sha256/'):
            if hashlib.sha256(content).hexdigest() != name[13:]:
                raise SystemExit(f'blob {name} does not match its digest')
            blobs[name[13:]] = content
    manifest, = index['manifests']
    layout, tag, _ = destination(target)
    (layout / 'blobs/sha256').mkdir(parents=True, exist_ok=True)
    (layout / 'oci-layout').write_text('{"imageLayoutVersion":"1.0.0"}')
    for digest, content in blobs.items():
        (layout / 'blobs/sha256' / digest).write_bytes(content)
    current = read_index(layout)
    entry = {k: manifest[k] for k in ('mediaType', 'digest', 'size')} | {'annotations': {REF_NAME: tag}}
    current['manifests'] = [m for m in current['manifests'] if m.get('annotations', {}).get(REF_NAME) != tag] + [entry]
    (layout / 'index.json').write_text(json.dumps(current))
    journal({'op': 'copy', 'target': target, 'digest': manifest['digest']})
    if item and item.get('how') == 'drop':
        print('time="..." level=fatal msg="writing manifest: connection reset by peer"', file=sys.stderr)
        return 1
    if item and item.get('how') == 'interrupt':
        os.kill(os.getppid(), getattr(signal, 'SIGKILL', signal.SIGTERM))
        return 137
    return 0


def main(argv):
    if not argv:
        raise SystemExit('usage: skopeo inspect|copy|login|logout ...')
    command, args = argv[0], argv[1:]
    if command == '--version':
        print('skopeo version 0.0.0 (stand-in)')
        return 0
    if command in ('login', 'logout'):
        if '--password-stdin' in args:
            sys.stdin.read()
        print('Login Succeeded!' if command == 'login' else 'Removed login credentials')
        return 0
    flags = [a for a in args if a.startswith('--')]
    positional = [a for a in args if not a.startswith('--')]
    unknown = set(flags) - {'--raw', '--preserve-digests'}
    if unknown:
        raise SystemExit(f'stand-in does not implement {sorted(unknown)[0]}')
    if command == 'inspect' and flags == ['--raw'] and len(positional) == 1:
        return inspect(positional[0])
    if command == 'copy' and len(positional) == 2:
        return copy(*positional, '--preserve-digests' in flags)
    raise SystemExit(f'stand-in does not implement: skopeo {" ".join(argv)}')


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
