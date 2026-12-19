# SPDX-License-Identifier: Apache-2.0
"""Build the editor packages offline and pair the reviewed Firefox input with Mozilla's return."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
from zipfile import ZipFile

SOURCE = Path(__file__).resolve().parents[1] / 'extensions/regen-inspector'
VSIX = 'critx.regen-2.1.3.vsix'
CHROMIUM = 'regen-dev-inspector-chromium-2.1.3.zip'
XPI = 'regen-dev-inspector-firefox-2.1.3.xpi'
ASSETS = (VSIX, CHROMIUM, XPI)
UNSIGNED = Path(XPI).with_suffix('.zip').name
# The submission and the exact signed return are independent, immutable inputs.
UNSIGNED_SHA256 = 'a3b90681a9c1df1ef1fd3879cc862ac6668cf3d39206d48f1c9bcff30af62152'
XPI_SHA256 = '4b3e1d4eefac21f6be76cd32cdf44e91ae22be0ddde22cb92256d8bab0e4915e'


def require_file(path, digest=None):
    if path.is_symlink() or not path.is_file() or not path.stat().st_size:
        raise ValueError(f'{path.name}: expected a nonempty regular file')
    if digest:
        with path.open('rb') as data:
            if hashlib.file_digest(data, 'sha256').hexdigest() != digest:
                raise ValueError(f'{path.name}: SHA-256 differs from the reviewed Firefox package')


def signed_digest():
    if not XPI_SHA256:
        raise ValueError(f'{XPI}: pin the SHA-256 of the signed Mozilla return before staging')
    return XPI_SHA256


def verify(directory: Path) -> None:
    for name in ASSETS:
        require_file(directory / name, signed_digest() if name == XPI else None)


def check_payload(unsigned, signed):
    require_file(unsigned, UNSIGNED_SHA256)
    require_file(signed, signed_digest())
    with ZipFile(unsigned) as submitted, ZipFile(signed) as returned:
        payload = sorted(n for n in returned.namelist() if not n.startswith('META-INF/'))
        if payload != sorted(submitted.namelist()):
            raise ValueError('Firefox signing changed the file inventory')
        for name in payload:
            before, after = submitted.read(name), returned.read(name)
            if name == 'manifest.json':  # Mozilla reserializes the manifest.
                before, after = json.loads(before), json.loads(after)
            if before != after:
                raise ValueError(f'{name}: Firefox signing changed the payload')


def build(work, *, fetch=False, test=False):
    # The inspector has its own lock. Do not inherit the release workspace's
    # crates.io patch overlay or write inside the checkout used for sealing.
    source = work / 'source'
    shutil.copytree(SOURCE, source, ignore=shutil.ignore_patterns('target', 'dist', '__pycache__'))
    target = work / 'target'
    if test and os.environ.get('CARGO_TARGET_DIR'):
        target = Path(os.environ['CARGO_TARGET_DIR']).resolve()
    env = dict(os.environ, CARGO_TARGET_DIR=str(target))
    env.pop('CARGO_BUILD_BUILD_DIR', None)
    packages = work / 'packages'
    if fetch:
        subprocess.run(['cargo', 'fetch', '--locked'], cwd=source, env=env, check=True)
    if test:
        subprocess.run(['cargo', 'test', '--locked', '--offline'], cwd=source, env=env, check=True)
    subprocess.run([sys.executable, '-B', 'package.py', packages], cwd=source, env=env, check=True)
    require_file(packages / UNSIGNED, UNSIGNED_SHA256)
    with ZipFile(packages / UNSIGNED) as archive:
        firefox = json.loads(archive.read('manifest.json'))
    with ZipFile(packages / VSIX) as editor, ZipFile(packages / CHROMIUM) as chrome:
        extension = json.loads(editor.read('extension/package.json'))
        browser = json.loads(chrome.read('manifest.json'))
        if (f"{extension['publisher']}.{extension['name']}-{extension['version']}.vsix" != VSIX or
                f"regen-dev-inspector-chromium-{browser['version']}.zip" != CHROMIUM or
                f"regen-dev-inspector-firefox-{firefox['version']}.zip" != UNSIGNED):
            raise ValueError('Extension identity differs from its release filename')
        if test:
            editor.extractall(work / 'installed')
            subprocess.run(['node', '--test', 'test/pairing.test.js'], cwd=source, check=True,
                           env=dict(env, REGEN_VSIX_ROOT=str(work / 'installed/extension')))
    return packages


def stage(directory: Path, signed_xpi: Path) -> None:
    """Only the two built packages and the unmodified signed XPI go into the seal."""
    require_file(signed_xpi, signed_digest())
    with tempfile.TemporaryDirectory() as temp:
        packages = build(Path(temp))
        check_payload(packages / UNSIGNED, signed_xpi)
        for name in ASSETS:
            source = signed_xpi if name == XPI else packages / name
            with source.open('rb') as data, (directory / name).open('xb') as output:
                shutil.copyfileobj(data, output)
        verify(directory)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--fetch', action='store_true', help='fetch locked dependencies before the offline build')
    parser.add_argument('--test', action='store_true', help='test the Rust reader and the installed VSIX with Node')
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        built = build(Path(tmp), fetch=args.fetch, test=args.test)
        for filename in (VSIX, CHROMIUM, UNSIGNED):
            print(hashlib.sha256((built / filename).read_bytes()).hexdigest(), filename)
