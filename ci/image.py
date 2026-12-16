#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Prepare the image from the Linux archive, check it with docker or podman, or push the sealed layout."""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
from release_inventory import (Log, Stop, archive_members, check_dispatch, check_file, check_inventory_binding,
                               check_run_context, dispatch_from_env, emit, keep_secret, load_sealed, redact, remaining,
                               repository, run_children, select, sha256, strict_json, tool)

ROOT = Path(__file__).resolve().parents[1]
IMAGE = 'ghcr.io/critx-ai/regen'
MANIFESTS = ('application/vnd.oci.image.manifest.v1+json', 'application/vnd.docker.distribution.manifest.v2+json')
JOB_SECONDS = 30 * 60  # the publish-image job's timeout-minutes
ABSENT = re.compile(r'manifest unknown|name unknown|not found', re.I)


def context(assets, destination):
    from dist import LINUX, names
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
    from dist import smoke, version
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


BUILDER = 'mirror.gcr.io/moby/buildkit:v0.35.1@sha256:baf6138eb8c37644800c7c913fba051e840ebb9ba13eaf92d92ef9a1712d0b4c'


def build(assets, revision):
    """Build and exercise the Linux archive locally. The exporter never pushes."""
    from dist import version
    tag = f'{IMAGE}:v{version()}'
    archive = assets / f'regen-{version()}-image.oci.tar'
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        context(assets, work / 'context')
        builder = subprocess.check_output(['docker', 'buildx', 'create', '--driver', 'docker-container',
                                           '--driver-opt', f'image={BUILDER}'], text=True).strip()
        try:
            subprocess.run(['docker', 'buildx', 'build', '--builder', builder, '--platform', 'linux/amd64',
                            '--provenance=false', '--sbom=false', '--build-arg', 'SOURCE_DATE_EPOCH=0',
                            '--build-arg', f'REVISION={revision}', '--build-arg', f'VERSION={version()}',
                            '--tag', tag, '--output', 'type=oci,dest=image.tar,rewrite-timestamp=true',
                            'context'], check=True, cwd=work)
        finally:
            subprocess.run(['docker', 'buildx', 'rm', builder], check=True)
        digest = layout((work / 'image.tar').read_bytes())
        subprocess.run(['docker', 'load', '-i', work / 'image.tar'], check=True)
        if subprocess.check_output(['docker', 'image', 'inspect', '--format', '{{.Descriptor.Digest}}', tag],
                                   text=True).strip() != digest:
            raise Stop('loaded image differs from the checked manifest')
        check('docker', tag, work / 'context/payload/regen', revision)
        shutil.move(work / 'image.tar', archive)
        print(f'Checked {tag}@{digest}', flush=True)


def layout_parts(files, manifest_digest=None):
    """Check the files of an OCI layout and return (manifest descriptor, manifest, blobs by digest).

    Every blob must match its digest; the JSON documents may not carry duplicate or case-aliased keys,
    which another reader could take differently; the index names exactly one image manifest.
    """
    blobs = {}
    for name, content in files.items():
        found = re.fullmatch(r'blobs/sha256/([0-9a-f]{64})', name)
        if found:
            if sha256(content) != found[1]:
                raise Stop(f'image layout: blob {found[1]} does not match its digest')
            blobs[found[1]] = content
        elif name not in ('oci-layout', 'index.json'):
            raise Stop(f'image layout: unexpected file {name}')
    try:
        if strict_json(files['oci-layout'], 'oci-layout')['imageLayoutVersion'] != '1.0.0':
            raise ValueError
        manifests = strict_json(files['index.json'], 'index.json')['manifests']
    except (KeyError, ValueError, TypeError) as error:
        raise Stop('image layout: give an OCI layout with oci-layout and index.json') from error
    if not isinstance(manifests, list) or len(manifests) != 1 or not isinstance(manifests[0], dict) or \
            manifests[0].get('mediaType') not in MANIFESTS or \
            not re.fullmatch(r'sha256:[0-9a-f]{64}', str(manifests[0].get('digest'))) or \
            type(manifests[0].get('size')) is not int:
        raise Stop('image layout: index.json must name exactly one image manifest')
    descriptor = manifests[0]
    if manifest_digest is not None and descriptor['digest'] != manifest_digest:
        raise Stop(f'image layout: the manifest is {descriptor["digest"]}, not the sealed {manifest_digest}')
    hexdigest = descriptor['digest'].removeprefix('sha256:')
    if hexdigest not in blobs or len(blobs[hexdigest]) != descriptor['size']:
        raise Stop('image layout: the manifest blob is missing or has another size')
    manifest = strict_json(blobs[hexdigest], 'image manifest')
    check_manifest(manifest, blobs)
    if manifest['mediaType'] != descriptor['mediaType']:
        raise Stop('image layout: the manifest and its descriptor name different media types')
    return descriptor, manifest, blobs


CONFIGS = {'application/vnd.oci.image.manifest.v1+json': 'application/vnd.oci.image.config.v1+json',
           'application/vnd.docker.distribution.manifest.v2+json': 'application/vnd.docker.container.image.v1+json'}
LAYERS = {'application/vnd.oci.image.layer.v1.tar', 'application/vnd.oci.image.layer.v1.tar+gzip',
          'application/vnd.oci.image.layer.v1.tar+zstd', 'application/vnd.docker.image.rootfs.diff.tar.gzip'}


def check_manifest(manifest, blobs):
    """One platform image manifest of a supported media type whose configuration and layers are all local.

    Index fields, descriptors with URLs or other members, foreign or non-distributable layers, and a null,
    missing or empty layer list are refused.
    """
    if set(manifest) - {'schemaVersion', 'mediaType', 'config', 'layers', 'annotations'} or \
            manifest.get('schemaVersion') != 2 or manifest.get('mediaType') not in CONFIGS:
        raise Stop('image layout: the manifest is not one platform image manifest of a supported media type')
    layers = manifest.get('layers')
    if not isinstance(layers, list) or not layers:
        raise Stop('image layout: the manifest has no layer list')
    for item, kinds in [(manifest.get('config'), {CONFIGS[manifest['mediaType']]}), *((layer, LAYERS) for layer in layers)]:
        if not isinstance(item, dict) or set(item) - {'mediaType', 'digest', 'size', 'annotations'} or \
                item.get('mediaType') not in kinds or type(item.get('size')) is not int or \
                not re.fullmatch(r'sha256:[0-9a-f]{64}', str(item.get('digest'))):
            raise Stop(f'image layout: descriptor {item} is not a local {"configuration" if kinds != LAYERS else "layer"}')
        digest = item['digest'].removeprefix('sha256:')
        if digest not in blobs or len(blobs[digest]) != item['size']:
            raise Stop(f'image layout: blob {item["digest"]} is missing or has another size')


def layout_files(files, manifest_digest=None):
    """The checked layout's manifest digest."""
    return layout_parts(files, manifest_digest)[0]['digest']


def layout(data, manifest_digest=None):
    """Check a sealed OCI layout archive; members that could alias are refused before anything is read."""
    return layout_files(archive_members(data), manifest_digest)


def write_layout(data, manifest_digest, directory):
    """Write a new layout for the copier from the verified blobs: the sealed manifest, its config and layers,
    and an index with exactly one descriptor in canonical spelling. Nothing else from the bundle is copied,
    so whatever reader the copier uses can select nothing but the sealed manifest."""
    _, manifest, blobs = layout_parts(archive_members(data), manifest_digest)
    wanted = [manifest_digest] + [item['digest'] for item in [manifest['config'], *manifest['layers']]]
    blob = blobs[manifest_digest.removeprefix('sha256:')]
    # The descriptor is computed from the verified manifest blob, not copied from the bundle's index.
    index = {'schemaVersion': 2, 'mediaType': 'application/vnd.oci.image.index.v1+json',
             'manifests': [{'mediaType': manifest['mediaType'], 'digest': manifest_digest, 'size': len(blob)}]}
    files = {'oci-layout': b'{"imageLayoutVersion":"1.0.0"}',
             'index.json': json.dumps(index, separators=(',', ':')).encode()}
    for digest in wanted:
        files[f'blobs/sha256/{digest.removeprefix("sha256:")}'] = blobs[digest.removeprefix('sha256:')]
    directory.mkdir()
    for name, content in files.items():
        path = directory / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content)
    written = {p.relative_to(directory).as_posix(): p.read_bytes() for p in directory.rglob('*') if p.is_file()}
    if written != files or layout_files(written, manifest_digest) != manifest_digest:
        raise Stop('image layout: the written directory differs from the verified files; nothing was sent')


def skopeo(*args):
    return subprocess.run([*tool('skopeo'), *args], capture_output=True)


def image_state(reference, manifest_digest):
    """'present' when the tag serves the sealed manifest, 'absent' when the tag does not exist, else ('other', why)."""
    result = skopeo('inspect', '--raw', f'docker://{reference}')
    if result.returncode != 0:
        message = result.stderr.decode('utf-8', 'replace').strip()
        if ABSENT.search(message):
            return 'absent'
        raise Stop(f'{reference}: registry lookup failed, which is not absence: {message}')
    digest = 'sha256:' + sha256(result.stdout)
    if digest != manifest_digest:
        return ('other', f'{reference} serves {digest}, not {manifest_digest}; never move the tag')
    return 'present'


def checked_children(dispatch, inventory):
    children = select(inventory, dispatch, 'image')
    for child in children:
        if child.fields['reference'] != f'{IMAGE}:v{inventory.version}':
            raise Stop(f'image: the inventory names {child.fields["reference"]}, not {IMAGE}:v{inventory.version}')
    return children


def preflight(dispatch, inventory, sealed):
    """Read-only, before the first release effect: the copier, the sealed layout and the tag's current state."""
    children = checked_children(dispatch, inventory)
    if not children:
        return
    try:
        version = skopeo('--version')
    except OSError as error:
        raise Stop(f'image: the copier is not installed ({error}); nothing is written in this run') from error
    if version.returncode != 0:
        raise Stop('image: the copier does not run; nothing is written in this run')
    emit(f'Preflight image copier: {version.stdout.decode("utf-8", "replace").strip()}')
    for child in children:
        layout(check_file(sealed, inventory.files[child.file]), child.fields['manifest_digest'])
        found = image_state(child.fields['reference'], child.fields['manifest_digest'])
        if found not in ('present', 'absent'):
            raise Stop(f'{child.id}: {found[1]}; nothing is written in this run')
        emit(f'Preflight {child.id}: {"already written" if found == "present" else "not written yet"}')


def push(sealed):
    """Push the sealed layout unchanged when the dispatch lists the image child."""
    dispatch = dispatch_from_env()
    repo = repository()
    check_run_context(dispatch)
    inventory = load_sealed(sealed, dispatch.inventory_digest)
    check_inventory_binding(inventory, dispatch, repo)
    children = checked_children(dispatch, inventory)
    work = Path(tempfile.mkdtemp(prefix='release-image-'))

    def prepare(child):
        data = check_file(sealed, inventory.files[child.file])
        layout(data, child.fields['manifest_digest'])
        return data

    def state(child, data):
        return image_state(child.fields['reference'], child.fields['manifest_digest'])

    def final_check(child):
        check_dispatch(dispatch, ROOT, repo)

    def write(child, data, send):
        reference, digest = child.fields['reference'], child.fields['manifest_digest']
        # Copy from a directory holding exactly the verified files, checked again as written: reading an
        # oci-archive makes the copier change file owners, which an unprivileged runner may not.
        source = work / 'layout'
        write_layout(data, digest, source)
        send()
        # The time left before the expiry, and never more than the image job's own 30 minutes.
        limit = min(remaining(dispatch), JOB_SECONDS)
        if limit <= 0:
            raise Stop(f'dispatch expired at {dispatch.expires:%Y-%m-%dT%H:%M:%SZ}; the copier was not started')
        try:
            # The expiry bounds when the copy starts; the copier runs with the remaining time as its limit.
            result = subprocess.run([*tool('skopeo'), 'copy', '--preserve-digests', f'oci:{source}',
                                     f'docker://{reference}'], capture_output=True, timeout=limit)
        except subprocess.TimeoutExpired:
            return 'failed', f'the copier did not finish within the {int(limit)} seconds left before the expiry'
        found = image_state(reference, digest)
        if result.returncode != 0:
            message = result.stderr.decode('utf-8', 'replace').strip()
            if found == 'present':
                return 'applied', f'reply lost ({message}); the tag serves {digest}'
            return 'failed', message
        if found != 'present':
            return 'failed', f'after the push {reference} does not serve {digest}: {found}'
        return 'applied', digest

    try:
        run_children(Log(dispatch.correlation, 'image', inventory.digest), children, prepare, state, final_check, write)
    finally:
        shutil.rmtree(work, ignore_errors=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest='action', required=True)
    local = commands.add_parser('build')
    local.add_argument('assets', type=Path)
    local.add_argument('revision')
    ctx = commands.add_parser('context')
    ctx.add_argument('assets', type=Path)
    ctx.add_argument('destination', type=Path)
    run = commands.add_parser('check')
    run.add_argument('runtime', choices=['docker', 'podman'])
    run.add_argument('image')
    run.add_argument('binary', type=Path)
    run.add_argument('revision')
    sealed = commands.add_parser('push', help='push the sealed OCI layout when the dispatch lists the image child')
    sealed.add_argument('sealed', type=Path)
    commands.add_parser('pinned', help='print the dispatched image reference with its sealed digest').add_argument(
        'sealed', type=Path)
    args = parser.parse_args()
    keep_secret(os.environ.get('GH_TOKEN'))
    if args.action == 'build':
        build(args.assets, args.revision)
    elif args.action == 'context':
        context(args.assets, args.destination)
    elif args.action == 'check':
        check(args.runtime, args.image, args.binary, args.revision)
    elif args.action == 'pinned':
        dispatch = dispatch_from_env()
        child, = select(load_sealed(args.sealed, dispatch.inventory_digest), dispatch, 'image')
        print(f'{child.fields["reference"].rsplit(":", 1)[0]}@{child.fields["manifest_digest"]}')
    else:
        try:
            push(args.sealed)
        except (Stop, ValueError, OSError) as error:
            sys.exit(redact(f'::error::{error}'))
