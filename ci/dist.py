#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Package and exercise the full native executable for one release target."""
import argparse
import functools
import gzip
import hashlib
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
from threading import Thread
import tomllib
import zipfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'scripts'))
from documentation_notices import collect_licenses, version
from native_ci import smoke

LINUX, WINDOWS, MACOS = TARGETS = ('x86_64-unknown-linux-gnu', 'x86_64-pc-windows-msvc', 'aarch64-apple-darwin')
MANIFEST = ROOT / 'crates/regen-cli/Cargo.toml'


def names(target):
    base = f'regen-{version()}-{target}'
    windows = target == WINDOWS
    return base, base + ('.zip' if windows else '.tar.gz'), 'regen.exe' if windows else 'regen'


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def linux_requirements(binary):
    needed = re.findall(r'^\s*NEEDED\s+(\S+)', subprocess.check_output(['objdump', '-p', binary], text=True), re.M)
    symbols = subprocess.check_output(['objdump', '-T', binary], text=True)
    versions = [tuple(map(int, v.split('.'))) for v in re.findall(r'\bGLIBC_(\d+(?:\.\d+)+)', symbols)]
    if not needed or set(needed) - {'libc.so.6', 'libm.so.6', 'libgcc_s.so.1'} or not versions or max(versions) > (2, 41):
        raise ValueError('Linux dependencies exceed the image contract; inspect objdump -p and -T')
    print('Required:', *sorted(needed), 'GLIBC_' + '.'.join(map(str, max(versions))), flush=True)


def archive(root, output, executable):
    paths = sorted(p for p in root.rglob('*') if p.is_file())
    if output.suffix == '.zip':
        with zipfile.ZipFile(output, 'w', compression=zipfile.ZIP_DEFLATED) as bundle:
            for path in paths:
                info = zipfile.ZipInfo(path.relative_to(root.parent).as_posix())
                info.create_system = 3
                info.external_attr = (0o100755 if path == executable else 0o100644) << 16
                bundle.writestr(info, path.read_bytes(), compress_type=zipfile.ZIP_DEFLATED)
    else:
        with output.open('wb') as raw, gzip.GzipFile(filename='', fileobj=raw, mode='wb', mtime=0) as gz, tarfile.open(fileobj=gz, mode='w') as bundle:
            for path in paths:
                info = tarfile.TarInfo(path.relative_to(root.parent).as_posix())
                info.mode = 0o755 if path == executable else 0o644
                info.size = path.stat().st_size
                with path.open('rb') as stream:
                    bundle.addfile(info, stream)


def package(target, binary, output, config):
    base, filename, exe = names(target)
    output.mkdir(parents=True, exist_ok=True)
    artifact = output / filename
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp) / base
        root.mkdir()
        shutil.copyfile(binary, root / exe)
        for name in ('LICENSE', 'NOTICE'):
            shutil.copyfile(ROOT / name, root / name)
        (root / 'README.md').write_text('# ReGen\n\nThis is the full build. Run `regen capabilities` to list its features.\n\nGuide: https://regen.critx.ai/\n', encoding='utf-8', newline='\n')
        collect_licenses(root / 'THIRD-PARTY-LICENSES', target, environment=os.environ, selected_only=True, config=config)
        archive(root, artifact, root / exe)
        check = Path(tmp) / 'unpacked'
        if target == WINDOWS:
            with zipfile.ZipFile(artifact) as bundle:
                bundle.extractall(check)
        else:
            with tarfile.open(artifact) as bundle:
                bundle.extractall(check, filter='data')
        unpacked = check / base / exe
        if target == LINUX:
            linux_requirements(unpacked)
        print(smoke(unpacked, 'all', version()))
    (output / 'SHA256SUMS').write_text(f'{digest(artifact)}  {filename}\n', encoding='ascii', newline='\n')


def install(target, output):
    base, filename, exe = names(target)
    metadata = tomllib.loads(MANIFEST.read_text(encoding='utf-8'))['package']['metadata']['binstall']
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        assets = root / 'server/releases/download' / f'v{version()}'
        assets.mkdir(parents=True)
        shutil.copyfile(output / filename, assets / filename)
        handler = functools.partial(SimpleHTTPRequestHandler, directory=str(root / 'server'))
        with ThreadingHTTPServer(('127.0.0.1', 0), handler) as server:
            thread = Thread(target=server.serve_forever)
            thread.start()
            try:
                template = metadata['pkg-url'].replace('{ repo }', f'http://127.0.0.1:{server.server_port}')
                # Confine any ancillary HTTP requests to loopback as well.
                env = {**os.environ, 'HTTPS_PROXY': 'http://127.0.0.1:1', 'HTTP_PROXY': 'http://127.0.0.1:1', 'NO_PROXY': '127.0.0.1'}
                for key in ('GH_TOKEN', 'GITHUB_TOKEN'):
                    env.pop(key, None)
                subprocess.run(['cargo', 'binstall', '--manifest-path', MANIFEST, '--pkg-url', template,
                                '--allow-insecure-http', '--strategies', 'crate-meta-data', '--targets', target,
                                '--no-confirm', '--disable-telemetry', '--no-discover-github-token', '--no-track',
                                '--settings', root / 'settings.toml', '--root', root / 'install', 'regen-cli'],
                               check=True, env=env, timeout=90)
            finally:
                server.shutdown()
                thread.join()
        member = f'{base}/{exe}'
        if target == WINDOWS:
            with zipfile.ZipFile(assets / filename) as bundle, bundle.open(member) as stream:
                expected = hashlib.file_digest(stream, 'sha256').hexdigest()
        else:
            with tarfile.open(assets / filename) as bundle, bundle.extractfile(member) as stream:
                expected = hashlib.file_digest(stream, 'sha256').hexdigest()
        installed = root / 'install/bin' / exe
        if digest(installed) != expected or subprocess.check_output([installed, '--version'], text=True).strip() != f'regen {version()}':
            raise ValueError('installed executable differs from archive')
        print('Installed', exe, expected)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest='command', required=True)
    pack = sub.add_parser('package')
    pack.add_argument('--binary', required=True, type=Path)
    pack.add_argument('--config', type=Path)
    for cmd in (pack, sub.add_parser('install')):
        cmd.add_argument('--target', required=True, choices=TARGETS)
        cmd.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    if args.command == 'package':
        package(args.target, args.binary, args.output, args.config)
    else:
        install(args.target, args.output)
