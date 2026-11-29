#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Rehearse a crate release or publish its missing versions to crates.io."""
import argparse
from dataclasses import dataclass
from email.utils import parsedate_to_datetime
import hashlib
import json
import math
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import time
import tomllib
from urllib.error import HTTPError
from urllib.request import Request, urlopen

ROOT = Path(__file__).resolve().parents[1]
LIMIT = 10 * 1024 * 1024  # crates.io default maximum compressed upload
WAIT_BUDGET = 3 * 60 * 60  # total rate-limit sleep across the publish job


@dataclass
class Crate:
    name: str
    version: str
    path: Path
    includes: list[str]
    vendor: bool
    dependencies: set[str]

    @property
    def label(self):
        return f"{self.name}-{self.version}"


def manifest(path):
    return tomllib.loads((path / "Cargo.toml").read_text(encoding="utf-8"))


def plan(root, version):
    workspace = manifest(root)["workspace"]
    if version != workspace["package"]["version"]:
        raise ValueError(f"use the workspace version {workspace['package']['version']}")
    paths = [path for member in workspace["members"] for path in root.glob(member)]
    crates = {}
    pins = []
    for path in [*paths, *(m.parent for m in (root / 'vendor').rglob('Cargo.toml'))]:
        data = manifest(path)
        pkg = data.get("package", {})
        vendor = path.is_relative_to(root / "vendor")
        name = pkg.get("name", "")
        if vendor and not name.startswith("regen-vendor-") or pkg.get("publish") is False:
            continue
        if not re.fullmatch(r"regen-[a-z0-9][a-z0-9-]*", name):
            raise ValueError(f"{name}: publish only crates named regen-…")
        actual = pkg["version"]
        if actual == {"workspace": True}:
            actual = version
        if vendor and not re.fullmatch(r"\d+\.\d+\.\d+-regen\.\d+", actual):
            raise ValueError(f"{name}: use the upstream version with a -regen.N suffix")
        if not vendor and actual != version:
            raise ValueError(f"{name}: set the package version to {version}")
        if name in crates or not pkg.get("include"):
            raise ValueError(f"{name}: provide a unique crate name and an explicit include list")
        deps = set()
        for table in (data, *data.get("target", {}).values()):
            for group in ("dependencies", "build-dependencies", "dev-dependencies"):
                for alias, spec in table.get(group, {}).items():
                    base = path
                    if isinstance(spec, dict) and spec.get("workspace"):
                        spec = workspace["dependencies"][alias]
                        base = root
                    if isinstance(spec, str):
                        spec = {"version": spec}
                    dep = spec.get("package", alias)
                    if "path" in spec:
                        if not spec.get("version"):
                            raise ValueError(f"{name}: give path dependency {dep} a version")
                        pins.append((name, dep, (base / spec['path']).resolve(), spec['version']))
                    if "version" in spec:
                        deps.add(dep)
        crates[name] = Crate(name, actual, path, pkg["include"], vendor, deps)
    for owner, name, path, pin in pins:
        dep = crates.get(name)
        if not dep or path != dep.path.resolve() or (dep.vendor and pin != '=' + dep.version):
            raise ValueError(f"{owner}: check the path and version of {name} against its publishable manifest")
    for crate in crates.values():
        crate.dependencies.intersection_update(crates)
    order = []
    done = set()
    while len(order) < len(crates):
        ready = [c for c in crates.values() if c.name not in done and c.dependencies <= done]
        if not ready:
            raise ValueError('break the dependency cycle among: ' + ', '.join(sorted(crates.keys() - done)))
        crate = min(ready, key=lambda c: (c.name == 'regen-cli', c.name))
        order.append(crate)
        done.add(crate.name)
    return order


def check_commit(version, publishing):
    def ref(name):
        return subprocess.check_output(['git', 'rev-parse', '--verify', name], cwd=ROOT, text=True).strip()

    head = ref('HEAD')
    if head != os.environ.get('GITHUB_SHA', head):
        raise ValueError('check out the dispatched commit')
    if publishing:
        message = f'dispatch from main with v{version} on the release commit; never move the tag to continue'
        if os.environ.get('GITHUB_REF') != 'refs/heads/main':
            raise ValueError(message)
        try:
            tagged = ref(f'refs/tags/v{version}^{{commit}}')
        except subprocess.CalledProcessError as error:
            raise ValueError(message) from error
        if tagged != head:
            raise ValueError(message)
    return head


def inspect_archive(crate, archive, destination):
    if archive.stat().st_size > LIMIT:
        raise ValueError(f'{crate.label}: reduce the archive below {LIMIT} bytes')
    # Cargo always adds its manifests, VCS metadata and generated lockfile.
    allowed = {Path(p) for p in ('Cargo.toml', 'Cargo.toml.orig', '.cargo_vcs_info.json', 'Cargo.lock')}
    for pattern in crate.includes:
        # As in gitignore, a bare name such as README.md matches at any depth.
        glob = pattern.lstrip('/') if '/' in pattern else '**/' + pattern
        allowed.update(p.relative_to(crate.path) for p in crate.path.glob(glob))
    with tarfile.open(archive) as tar:
        for entry in tar:
            path = Path(entry.name).relative_to(crate.label)
            if not entry.isfile() or '..' in path.parts or entry.size > LIMIT:
                raise ValueError(f'{crate.label}: remove oversized or unsafe entry {entry.name}')
            if path not in allowed and not allowed.intersection(path.parents):
                raise ValueError(f'{crate.label}: {path} is outside package.include')
            print(f'{crate.label}/{path} ({entry.size} bytes)')
        tar.extractall(destination, filter='data')


def source_cargo(crate, work, config):
    # Keep the checkout lock untouched for both archive patches and standalone forks.
    lock = work / 'locks' / crate.name / 'Cargo.lock'
    lock.parent.mkdir(parents=True)
    shutil.copyfile(ROOT / 'Cargo.lock', lock)
    args = ['cargo', *config, '--config', f'resolver.lockfile-path={json.dumps(str(lock))}']
    subprocess.run([*args, 'update', '--workspace', '--manifest-path', crate.path / 'Cargo.toml'],
                   cwd=ROOT, check=True)
    return args


def package(crate, work, config):
    args = source_cargo(crate, work, config)
    target = Path(os.environ.get('CARGO_TARGET_DIR', work / 'target')).resolve()
    options = ['--locked', '--no-verify', '--registry', 'crates-io', '--target-dir', target,
               '--manifest-path', crate.path / 'Cargo.toml']
    subprocess.run([*args, 'package', *options], cwd=ROOT, check=True)
    archive = target / 'package' / f'{crate.label}.crate'
    inspect_archive(crate, archive, work)
    return archive, [*args, 'publish', *options]


def rehearse(crates, work, config):
    # Stable Cargo patches the registry names in normalized manifests. Only paths
    # extracted from earlier archives go into the build overlay, never the checkout.
    patch = work / 'archives.toml'
    patch.write_text('[patch.crates-io]\n')
    target = Path(os.environ.get('CARGO_TARGET_DIR', work / 'target')).resolve()
    env = dict(os.environ, CARGO_TARGET_DIR=str(target))
    cargo = ['cargo', '+' + tomllib.loads((ROOT / 'rust-toolchain.toml').read_text())['toolchain']['channel']]
    for crate in crates:
        archive, _ = package(crate, work, [*config, '--config', patch])
        root = work / crate.label
        subprocess.run([*cargo, '--config', patch, 'build'], cwd=root, env=env, check=True)
        print(f'Built {crate.label} from {archive.stat().st_size} packaged bytes', flush=True)
        with patch.open('a') as out:
            out.write(f'{json.dumps(crate.name)} = {{ path = {json.dumps(str(root))} }}\n')


def registry(url):
    return urlopen(Request(url, headers={'User-Agent': 'crate-release'}), timeout=30)


def versions(crate):
    name = crate.name
    with registry(f'https://index.crates.io/{name[:2]}/{name[2:4]}/{name}') as response:
        return {row['vers']: row['cksum'] for row in map(json.loads, response)}


def optional(fetch, *args):
    try:
        return fetch(*args)
    except HTTPError as error:
        if error.code != 404:
            raise
        return None


def api(path):
    with registry(f'https://crates.io/api/v1/crates/{path}') as response:
        return json.load(response)


def registry_state(crate, head):
    indexed = optional(versions, crate)
    # The API resolves equivalent spellings; the sparse index uses the actual name.
    data = optional(api, crate.name)
    if indexed is None and data is None:
        return 'New name'
    if data is None:
        raise ValueError(f'{crate.name}: registry and index disagree; retry once they agree')
    name = data['crate']['id']
    if name != crate.name:
        raise ValueError(f'{crate.name}: already registered as {name}; choose a distinct name')
    owner = os.environ.get('CRATES_IO_OWNER')
    if not owner:
        raise ValueError(f'{name}: set CRATES_IO_OWNER in the release environment')
    if owner not in {user['login'] for user in api(f'{name}/owners')['users']}:
        raise ValueError(f'{name}: {owner} is not a registry owner; check the name and CRATES_IO_OWNER')
    exact = crate.version in (indexed or ())
    if not indexed or exact != any(v['num'] == crate.version for v in data['versions']):
        raise ValueError(f'{crate.label}: retry once the registry and index agree')
    if not exact:
        return 'Other versions'

    message = f'{crate.label}: continue only on the same commit and crate path; never move the tag'
    with registry(f'https://static.crates.io/crates/{name}/{crate.label}.crate') as response:
        with tarfile.open(fileobj=response, mode='r|gz') as tar:
            for entry in tar:
                if entry.name == f'{crate.label}/.cargo_vcs_info.json' and entry.isfile() and entry.size <= 4096:
                    info = json.load(tar.extractfile(entry))
                    if (info.get('git', {}).get('sha1') == head and
                            info.get('path_in_vcs') == crate.path.relative_to(ROOT).as_posix()):
                        return 'Exact version'
                    break
    raise ValueError(message)


def preflight(crates, head):
    print('| Crate | Version | Registry state |\n| --- | --- | --- |')
    states = []
    for crate in crates:
        state = registry_state(crate, head)
        print(f'| {crate.name} | {crate.version} | {state} |', flush=True)
        states.append(state)
    return states


def rate_limit_wait(stderr, refill):
    # Cargo reports the API error separately from index and dependency fetch failures.
    if not re.search(r'the remote server responded with an error \(status 429\b[^)]*\):', stderr):
        return None
    after = re.search(r'(?:try again after |^retry-after:\s*)([^\r\n]+)', stderr, re.I | re.M)
    if after:
        delay = after[1].strip()
        if delay.isdecimal():
            return int(delay) + 1
        try:
            date = parsedate_to_datetime(delay)
            return max(1, math.ceil(date.timestamp() - time.time()) + 1)
        except (ValueError, OverflowError):
            pass
    return refill + 5


def upload(args, env, crate, state, remaining, out):
    while True:
        result = subprocess.run(args, cwd=ROOT, env=env, stderr=subprocess.PIPE, text=True)
        print(result.stderr, file=sys.stderr, end='', flush=True)
        if result.returncode == 0:
            return remaining
        delay = rate_limit_wait(result.stderr, 600 if state == 'New name' else 60)
        if delay is None:
            result.check_returncode()
        if delay > remaining:
            raise ValueError(f'{crate.label}: rate-limit wait exceeds the remaining budget; rerun on the same commit')
        message = f'{crate.label}: waiting {delay} seconds for the crates.io publish limit, then retrying'
        print(message, flush=True)
        print(f'- {message}', file=out, flush=True)
        time.sleep(delay)
        remaining -= delay


def publish(crates, work, token, head):
    summary = Path(os.environ['GITHUB_STEP_SUMMARY'])
    with summary.open('a', encoding='utf-8') as out:
        print('### Crates.io release\n', file=out, flush=True)
        states = preflight(crates, head)
        new = states.count('New name')
        print(f'{new} new crate names; expected rate-limit wait: about {max(0, new - 5) * 10} minutes', flush=True)
        remaining = WAIT_BUDGET
        for crate, state in zip(crates, states, strict=True):
            if state == 'Exact version':
                result = 'Skipped (already indexed)'
            else:
                archive, command = package(crate, work, [])
                digest = hashlib.sha256(archive.read_bytes()).hexdigest()
                remaining = upload(command, dict(os.environ, CARGO_REGISTRY_TOKEN=token),
                                   crate, state, remaining, out)
                result = 'Published'
            print(f'{result}: {crate.label}', flush=True)
            print(f'- {result}: `{crate.label}`', file=out, flush=True)
            if result == 'Published':
                for attempt in range(60):
                    entries = optional(versions, crate) or {}
                    if crate.version in entries:
                        if entries[crate.version] != digest:
                            raise ValueError(f'{crate.label}: published archive differs from inspection; '
                                             'stop here and use a new version for a correction')
                        break
                    if attempt < 59:
                        time.sleep(5)
                else:
                    raise ValueError(f'{crate.label}: not yet visible in the index; rerun once indexed')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('action', choices=('order', 'rehearse', 'select-assets', 'publish-assets', 'publish'))
    parser.add_argument('version')
    parser.add_argument('--for-publish', action='store_true', help='require the release branch and tag for rehearsal')
    parser.add_argument('--config', type=Path, help='source checkout Cargo overlay (rehearsal only)')
    args = parser.parse_args()
    token = os.environ.pop('CARGO_REGISTRY_TOKEN', None)
    crates = plan(ROOT, args.version)
    head = check_commit(args.version, args.action in ('publish', 'publish-assets') or args.for_publish)
    if args.action.endswith('-assets'):
        from release_assets import assets
        assets(args.action, 'v' + args.version)
        return
    print('Publication order:', *(c.label for c in crates), sep='\n', flush=True)
    with tempfile.TemporaryDirectory(prefix='regen-release-') as tmp:
        if args.action == 'publish':
            if not token:
                raise ValueError('set the crates.io credential in the release environment')
            publish(crates, Path(tmp), token, head)
        elif args.action == 'rehearse':
            rehearse(crates, Path(tmp), ['--config', args.config.resolve()] if args.config else [])


if __name__ == '__main__':
    try:
        main()
    except (ValueError, OSError, subprocess.CalledProcessError) as error:
        sys.exit(str(error))
