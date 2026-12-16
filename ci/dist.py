#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Package and exercise the full native executable for one release target."""
import argparse
import functools
import gzip
import hashlib
import json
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
sys.path[:0] = [str(ROOT / 'ci'), str(ROOT / 'scripts')]
from documentation_notices import collect_licenses, version
from native_ci import smoke
import editor_assets

LINUX, WINDOWS, MACOS = TARGETS = ('x86_64-unknown-linux-gnu', 'x86_64-pc-windows-msvc', 'aarch64-apple-darwin')
MANIFEST = ROOT / 'crates/regen-cli/Cargo.toml'


def names(target):
    base = f'regen-{version()}-{target}'
    windows = target == WINDOWS
    return base, base + ('.zip' if windows else '.tar.gz'), 'regen.exe' if windows else 'regen'


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def linux_abi(headers, dynamic, symbols):
    # A TLS reference can name the ELF interpreter again in DT_NEEDED.
    loader = 'ld-linux-x86-64.so.2'
    interpreters = re.findall(r'\[Requesting program interpreter: ([^\]]+)\]', headers)
    if interpreters != ['/lib64/' + loader]:
        raise ValueError('Linux interpreter differs from the image contract; inspect readelf -lW')
    needed = set(re.findall(r'^\s*NEEDED\s+(\S+)', dynamic, re.M))
    tags = re.findall(r'\bGLIBC_([^\s)]+)', symbols)
    if any(not re.fullmatch(r'\d+(?:\.\d+)+', tag) for tag in tags):
        raise ValueError('Linux dependencies include a private or unknown glibc ABI')
    versions = [tuple(map(int, tag.split('.'))) for tag in tags]
    if ('libc.so.6' not in needed or needed - {'libc.so.6', 'libm.so.6', 'libgcc_s.so.1', loader}
            or not versions or max(versions) > (2, 41)):
        raise ValueError('Linux dependencies exceed the image contract; inspect objdump -p and -T')
    return sorted(needed), max(versions)


def linux_requirements(binary):
    def inspect(tool, option):
        return subprocess.check_output([tool, option, binary], text=True, env=dict(os.environ, LC_ALL='C'))

    needed, floor = linux_abi(inspect('readelf', '-lW'), inspect('objdump', '-p'), inspect('objdump', '-T'))
    print('Required:', *needed, 'GLIBC_' + '.'.join(map(str, floor)), flush=True)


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


def collect(directory: Path, commit: str, signed_xpi: Path) -> Path:
    """Stage the checked native archives and editor packages under one checksum list."""
    sealed = directory / 'sealed'
    with tempfile.TemporaryDirectory(dir=directory) as tmp:
        stage = Path(tmp) / 'assets'
        stage.mkdir()
        sums = []
        for target in TARGETS:
            src = directory / target
            filename = names(target)[1]
            if not (src / 'commit').is_file():
                raise ValueError(f'{target}: collect its archive, commit and SHA256SUMS from the native machine')
            shutil.copyfile(src / filename, stage / filename)
            line = f'{digest(stage / filename)}  {filename}\n'.encode('ascii')
            if (src / 'commit').read_text('ascii').strip() != commit or (src / 'SHA256SUMS').read_bytes() != line:
                raise ValueError(f'{target}: archive differs from the checked native receipt')
            sums.append((filename, line))
        editor_assets.stage(stage, signed_xpi)
        for name in editor_assets.ASSETS:
            sums.append((name, f'{digest(stage / name)}  {name}\n'.encode('ascii')))
        (stage / 'SHA256SUMS').write_bytes(b''.join(line for _, line in sorted(sums)))
        stage.rename(sealed)
    return sealed


def build_binary(target, config, work, *, pull_base=False):
    build_dir = Path(os.environ.get('CARGO_TARGET_DIR', work / 'target')).resolve()
    cargo = ['cargo']
    if config:
        cargo.extend(['--config', config])
    cargo.extend(['rustc' if target == LINUX else 'build', '--offline', '--locked', '--release', '--all-features',
                  '-p', 'regen-cli', '--bin', 'regen', '--target', target, '--target-dir', build_dir])
    if target == LINUX:
        # Link to the runtime's libm versions, not the build host's newer acosf and atan2f.
        with (ROOT / 'Dockerfile').open(encoding='utf-8') as source:
            base = re.fullmatch(r'FROM (mirror\.gcr\.io/library/debian:trixie-slim@sha256:[a-f0-9]{64})', source.readline().rstrip())
        if not base:
            raise ValueError('Linux archive requires a digest-pinned Debian trixie-slim FROM line in Dockerfile')
        library = work / 'libm.so'
        with library.open('xb') as stream:
            subprocess.run(['docker', 'run', '--rm', '--platform', 'linux/amd64', '--network=none', '--read-only',
                            '--pull=missing' if pull_base else '--pull=never', '--cap-drop=ALL', '--user', '65532:65532',
                            base[1], 'cat', '/usr/lib/x86_64-linux-gnu/libm.so.6'], stdout=stream, check=True)
        if not library.stat().st_size:
            raise ValueError('empty libm.so.6; check the pinned Linux runtime image')
        cargo.extend(['--', '-L', f'native={work}'])
    subprocess.run(cargo, cwd=ROOT, check=True)
    return build_dir / target / 'release' / names(target)[2]


def seal(target: str, commit: str, directory: Path, signed_xpi: Path | None = None) -> None:
    import image
    import release
    from native_ci import native_target
    from release_inventory import PRODUCT_REPOSITORY

    if target == LINUX:
        if (signed_xpi is None or not signed_xpi.is_file()
                or signed_xpi.resolve().is_relative_to((directory / 'sealed').resolve())):
            raise ValueError('Linux seal requires --signed-xpi PATH to the signed Firefox file outside sealed/')
    elif signed_xpi is not None:
        raise ValueError('supply --signed-xpi only for the Linux seal')

    def check_source():
        if (not re.fullmatch('[a-f0-9]{40}', commit) or release.git_text(ROOT, 'rev-parse', 'HEAD').strip() != commit
                or release.git_text(ROOT, 'status', '--porcelain')):
            raise ValueError('seal from a clean checkout of the exact requested commit')
    check_source()
    native_target(target)
    output = directory / target
    output.mkdir(parents=True)
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        config = work / 'overlay.toml'
        config.write_text('[patch.crates-io]\n' + ''.join(
            f'{c.name} = {{ path = {json.dumps(str(c.path))} }}\n'
            for c in release.plan(ROOT, version()) if not c.vendor), encoding='utf-8')
        package(target, build_binary(target, config, work), output, config)
        install(target, output)
        check_source()
        (output / 'commit').write_text(commit + '\n', encoding='ascii', newline='\n')
        if target == LINUX:
            sealed = collect(directory, commit, signed_xpi)
            image.build(sealed, commit)
            crates = directory / 'crate-seal'
            receipt = release.seal_crates(version(), crates)
            for name, checksum in receipt['sealed'].items():
                shutil.copyfile(crates / name, sealed / name)
                if digest(sealed / name) != checksum:
                    raise ValueError(f'{name}: collected crate differs from the native seal')
            check_source()
            inventory = release.make_inventory(sealed, version(), commit, PRODUCT_REPOSITORY, [],
                                               published_forks=receipt['published_forks'])
            (directory / 'receipt.json').write_text(json.dumps(dict(commit=commit, targets=TARGETS,
                inventory_sha256=inventory, crate_receipt_sha256=digest(crates / 'evidence/receipt.json')), indent=2) + '\n')
            print('Inventory sha256:', inventory)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest='command', required=True)
    native = sub.add_parser('seal', help='build and check a native archive; on Linux finish the collected seal')
    native.add_argument('--target', required=True, choices=TARGETS)
    native.add_argument('--commit', required=True)
    native.add_argument('--output', type=Path, required=True)
    native.add_argument('--signed-xpi', type=Path, metavar='PATH',
                        help='Linux only, required: signed Firefox package outside sealed/')
    pack = sub.add_parser('package')
    pack.add_argument('--binary', required=True, type=Path)
    pack.add_argument('--config', type=Path)
    build = sub.add_parser('build', help='build and check a native archive without sealing')
    build.add_argument('--config', type=Path)
    build.add_argument('--pull-base', action='store_true', help='fetch the pinned Linux runtime image if missing')
    for cmd in (pack, build, sub.add_parser('install')):
        cmd.add_argument('--target', required=True, choices=TARGETS)
        cmd.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    if args.command == 'seal':
        try:
            seal(args.target, args.commit, args.output.resolve(), args.signed_xpi)
        except ValueError as error:
            parser.error(str(error))
    elif args.command == 'build':
        from native_ci import native_target
        native_target(args.target)
        with tempfile.TemporaryDirectory() as tmp:
            binary = build_binary(args.target, args.config, Path(tmp), pull_base=args.pull_base)
            package(args.target, binary, args.output, args.config)
    elif args.command == 'package':
        package(args.target, args.binary, args.output, args.config)
    else:
        install(args.target, args.output)
