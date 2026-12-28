#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Rehearse a release, check a publish dispatch, or write sealed crates to the registry one by one.

Publication takes sealed bytes only: the transfer bundle is verified against the inventory, and each
crate archive is sent unchanged with metadata read from its own manifest. Nothing is packaged or
built for publication; cargo package and cargo publish are not used to write.
"""
import argparse
from dataclasses import dataclass
from email.utils import parsedate_to_datetime
import http.client
import io
import json
import math
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import struct
import subprocess
import sys
import tarfile
import tempfile
import time
import tomllib
from urllib.error import HTTPError
from urllib.parse import urlsplit
from urllib.request import Request, urlopen

sys.path.insert(0, str(Path(__file__).resolve().parent))
import release_assets
import release_inventory as inv
from release_inventory import Stop

ROOT = Path(__file__).resolve().parents[1]
LIMIT = 10 * 1024 * 1024  # crates.io default maximum compressed upload
# Exact generated data covered by the rights holder's interoperability grant.
SHAPES_SHA256 = 'bfa23491e6d273bb3fb92954b6bfbb219229d20dabea5d61bc35a9a601294e8e'
WAIT_BUDGET = 3 * 60 * 60  # total rate-limit sleep across the publish job
INDEX_POLLS, INDEX_INTERVAL = 60, 5
CRATES_IO_SOURCE = 'registry+https://github.com/rust-lang/crates.io-index'  # wait up to five minutes for the index after an upload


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




def release_key(version):
    return tuple(int(part) for part in version.split('.'))


# Files Cargo writes into every archive itself; the forks' own Cargo.toml and Cargo.toml.orig are compared.
CARGO_GENERATED = {'.cargo_vcs_info.json', 'Cargo.lock'}


def git_text(root, *args):
    return subprocess.run(['git', *args], cwd=root, check=True, stdout=subprocess.PIPE, stdin=subprocess.DEVNULL,
                          text=True).stdout


def release_tags(root, version):
    """Every release tag below version, after checking that the release history is complete.

    Complete means: not a shallow clone, and a tag v<release> for every release the changelog names below
    version. Fetching the tags (git fetch --tags origin) on a full clone provides them."""
    if git_text(root, 'rev-parse', '--is-shallow-repository').strip() != 'false':
        raise ValueError('the forks are compared with every release: use a full clone (git fetch --unshallow --tags origin)')
    tags = {t for t in git_text(root, 'tag', '--list', 'v*').split() if re.fullmatch(r'v\d+\.\d+\.\d+', t)}
    changelog = (root / 'CHANGELOG.md').read_text(encoding='utf-8')
    named = {f'v{v}' for v in re.findall(r'^## (\d+\.\d+\.\d+)\s*$', changelog, re.M)
             if release_key(v) < release_key(version)}
    missing = sorted(named - tags, key=lambda t: release_key(t[1:]))
    if missing:
        raise ValueError(f'the release tags {", ".join(missing)} named in CHANGELOG.md are missing: '
                         'fetch them (git fetch --tags origin) so that every fork can be compared with every release')
    return sorted((t for t in tags if release_key(t[1:]) < release_key(version)), key=lambda t: release_key(t[1:]))


def packaged(directory, work, label, cargo=None):
    """The files Cargo puts into the crate of the package in directory (offline), with the SHA-256 of each
    file the directory holds; the files Cargo generates itself are left out."""
    if cargo is None:
        def cargo(*args, capture):
            channel = tomllib.loads((ROOT / 'rust-toolchain.toml').read_text())['toolchain']['channel']
            return subprocess.check_output(['cargo', *args], cwd=directory, stdin=subprocess.DEVNULL, text=True,
                                           env=dict(os.environ, RUSTUP_TOOLCHAIN=channel))
    lock = work / 'package-lists' / label / 'Cargo.lock'
    listed = cargo('--config', f'resolver.lockfile-path={json.dumps(str(lock))}', 'package', '--list',
                   '--offline', '--allow-dirty', '--manifest-path', str(directory / 'Cargo.toml'), capture=True).splitlines()
    files = {}
    for name in sorted(n for n in listed if n and n not in CARGO_GENERATED):
        path = directory / name
        files[name] = inv.sha256(path.read_bytes()) if path.is_file() else None
    return files


def released_forks(root, tag):
    """The forks a release tag carries: {package name: (version, directory in that tree)}."""
    forks = {}
    for name in git_text(root, 'ls-tree', '-r', '--name-only', tag, '--', 'vendor').split('\n'):
        if not name.endswith('/Cargo.toml'):
            continue
        package = tomllib.loads(git_text(root, 'show', f'{tag}:{name}')).get('package', {})
        if str(package.get('name', '')).startswith('regen-vendor-'):
            forks[package['name']] = (package['version'], name.removesuffix('/Cargo.toml'))
    return forks


def fork_changes(root, crates, version, work, cargo=None):
    """Each fork against every release that carried its package version: (crate, releases, differing ones).

    A version no release carries is new. A version a release carries must have now the packaged files and bytes
    it had there, whatever directory the fork is in."""
    tags = release_tags(root, version)
    carried = {tag: released_forks(root, tag) for tag in tags}
    rows = []
    forks = [c for c in crates if c.vendor]
    for crate in forks:
        now = None
        releases, differing = [], []
        for tag in tags:
            version_then, directory = carried[tag].get(crate.name, (None, None))
            if version_then != crate.version:
                continue
            releases.append(tag)
            tree = work / 'released' / tag
            if not tree.exists():
                tree.mkdir(parents=True)
                archive = subprocess.run(['git', 'archive', '--format=tar', tag, 'vendor'], cwd=root, check=True,
                                         stdout=subprocess.PIPE, stdin=subprocess.DEVNULL).stdout
                with tarfile.open(fileobj=io.BytesIO(archive)) as tar:
                    tar.extractall(tree, filter='data')
                # The archive omits the original workspace's vendor exclusions.
                (tree / 'Cargo.toml').write_text('[workspace]\nexclude = ["vendor"]\n')
                # Cargo continues past excluded paths. Give standalone forks a local workspace.
                vendor = tree / 'vendor'
                members = []
                for fork in forks:
                    old, path = carried[tag].get(fork.name, (None, None))
                    if old == fork.version and 'workspace' not in manifest(tree / path):
                        members.append((tree / path).relative_to(vendor).as_posix())
                if members:
                    with (vendor / 'Cargo.toml').open('x') as out:
                        out.write(f'[workspace]\nresolver = "3"\nmembers = {json.dumps(members)}\n')
            if now is None:
                now = packaged(crate.path, work, f'{crate.name}-now', cargo)
            if packaged(tree / directory, work, f'{crate.name}-{tag}', cargo) != now:
                differing.append(tag)
        rows.append((crate, releases, differing))
    return tags, rows


def check_forks(root, crates, version, work=None, cargo=None):
    """Refuse a fork whose version a release carried with other packaged files."""
    with tempfile.TemporaryDirectory(prefix='regen-forks-') as tmp:
        tags, rows = fork_changes(root, crates, version, Path(work or tmp), cargo)
    reused = [f'{crate.name} {crate.version} (released in {", ".join(differing)})'
              for crate, _, differing in rows if differing]
    if reused:
        raise ValueError('these fork versions were released with other packaged files; raise the -regen.N suffix '
                         f'of each and every exact requirement on it: {"; ".join(reused)}')
    return tags, rows


def check_commit(version, publishing):
    def ref(name):
        return subprocess.check_output(['git', 'rev-parse', '--verify', name], cwd=ROOT, text=True).strip()

    head = ref('HEAD')
    if head != os.environ.get('GITHUB_SHA', head):
        raise ValueError('check out the dispatched commit')
    if publishing:
        message = f'dispatch at the tag v{version} on the release commit; never move the tag to continue'
        if os.environ.get('GITHUB_REF') != f'refs/tags/v{version}':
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
    try:
        files = inv.archive_members(archive.read_bytes(), 'r:gz', LIMIT)
        if crate.name == 'regen-formats':
            table = files.get(f'{crate.label}/contracts/foundation-shapes.json', b'')
            notice = files.get(f'{crate.label}/NOTICE', b'')
            if inv.sha256(table) != SHAPES_SHA256 or SHAPES_SHA256.encode() not in notice:
                raise Stop('Foundation table or grant notice differs from the Apache-2.0 selection; review rights before packaging')
    except Stop as error:
        raise ValueError(f'{crate.label}: {error}') from error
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
    return archive


def rehearse(crates, work, config):
    """Package and build every crate from the extracted archives of the earlier ones (a build check only;
    crates for publication are sealed with seal-crates)."""
    # Stable Cargo patches the registry names in normalized manifests. Only paths
    # extracted from earlier archives go into the build overlay, never the checkout.
    patch = work / 'archives.toml'
    patch.write_text('[patch.crates-io]\n')
    target = Path(os.environ.get('CARGO_TARGET_DIR', work / 'target')).resolve()
    env = dict(os.environ, CARGO_TARGET_DIR=str(target))
    cargo = ['cargo', '+' + tomllib.loads((ROOT / 'rust-toolchain.toml').read_text())['toolchain']['channel']]
    for crate in crates:
        archive = package(crate, work, [*config, '--config', patch])
        root = work / crate.label
        subprocess.run([*cargo, '--config', patch, 'build'], cwd=root, env=env, check=True)
        print(f'Built {crate.label} from {archive.stat().st_size} packaged bytes', flush=True)
        with patch.open('a') as out:
            out.write(f'{json.dumps(crate.name)} = {{ path = {json.dumps(str(root))} }}\n')


# Sealing crates against a registry overlay


def index_line(data):
    """The registry index entry for a crate archive, from its own manifest (the index format of a local registry)."""
    meta, _ = metadata(data, strict=False)
    deps = [{'name': d['explicit_name_in_toml'] or d['name'], 'req': d['version_req'], 'features': d['features'],
             'optional': d['optional'], 'default_features': d['default_features'], 'target': d['target'],
             'kind': d['kind'], **({'package': d['name']} if d['explicit_name_in_toml'] else {})} for d in meta['deps']]
    return {'name': meta['name'], 'vers': meta['vers'], 'deps': deps, 'cksum': inv.sha256(data),
            'features': meta['features'], 'yanked': False, 'links': meta['links'], 'rust_version': meta['rust_version'],
            'v': 2}


def index_path(overlay, name):
    name = name.lower()
    prefix = {1: '1', 2: '2', 3: f'3/{name[0]}'}.get(len(name), f'{name[:2]}/{name[2:4]}')
    return overlay / 'index' / prefix / name


def overlay_add(overlay, data):
    """Add a sealed fork to a local registry directory that stands in for crates.io."""
    line = index_line(data)
    index = index_path(overlay, line['name'])
    index.parent.mkdir(parents=True, exist_ok=True)
    with index.open('a', encoding='utf-8') as out:
        out.write(json.dumps(line, separators=(',', ':')) + '\n')
    (overlay / f'{line["name"]}-{line["vers"]}.crate').write_bytes(data)


def cached_index_lines(path):
    """crates.io's own index lines from Cargo's sparse index cache file: a header, then version and line pairs."""
    data = path.read_bytes()
    if data[:1] != b'\x03':
        raise ValueError(f'{path.name}: unknown index cache format')
    parts = data[5:].split(b'\x00')
    return [line.decode('utf-8') for line in parts[2::2] if line]


def seal_crates(version, output, install=True, offline_from=None):
    from release_seal import seal
    return seal(ROOT, version, output.resolve(), install, offline_from)


# Registry


class RequestError(Exception):
    """A request that was never sent; its message names no credential."""


TOKEN_SHAPE = re.compile(r'[A-Za-z0-9_\-.~+/=]{16,512}')


def checked_token(token):
    """The registry credential, refused without echoing it unless it has the shape of a token."""
    if not isinstance(token, str) or not TOKEN_SHAPE.fullmatch(token):
        raise Stop('the crates.io credential in the crate publishing environment is malformed: '
                   'it must be 16 to 512 printable characters without spaces; set it again')
    return token


class Registry:
    """crates.io by default; a loopback stand-in only when RELEASE_REGISTRY_URL names one."""

    def __init__(self):
        base = os.environ.get('RELEASE_REGISTRY_URL')
        if base:
            parts = urlsplit(base)
            if parts.scheme != 'http' or parts.hostname not in ('127.0.0.1', '::1') or parts.path not in ('', '/'):
                raise ValueError('RELEASE_REGISTRY_URL may only name a loopback stand-in such as http://127.0.0.1:8080')
            base = base.rstrip('/')
            self.api, self.index, self.static = base + '/api/v1', base + '/index', base + '/crates'
        else:
            self.api, self.index = 'https://crates.io/api/v1', 'https://index.crates.io'
            self.static = 'https://static.crates.io/crates'

    @staticmethod
    def get(url):
        return urlopen(Request(url, headers={'User-Agent': 'crate-release'}), timeout=30)

    def versions(self, name):
        lower = name.lower()
        prefix = {1: '1', 2: '2', 3: f'3/{lower[0]}'}.get(len(lower), f'{lower[:2]}/{lower[2:4]}')
        with self.get(f'{self.index}/{prefix}/{lower}') as response:
            return {row['vers']: row for row in map(json.loads, filter(None, response.read().splitlines()))}

    def api_json(self, path):
        with self.get(f'{self.api}/{path}') as response:
            return json.load(response)

    def download(self, name, version):
        with self.get(f'{self.static}/{name}/{name}-{version}.crate') as response:
            return response.read(LIMIT + 1)

    def put(self, path, body, token, transmit=lambda: None):
        """One PUT without redirects; returns (status, headers, body) or raises OSError on a lost reply.

        The connection is opened and the request prepared first; transmit() (the SEND line and the final
        clock check) runs last, and only then is any byte of the request sent.
        """
        parts = urlsplit(f'{self.api}{path}')
        kind = http.client.HTTPSConnection if parts.scheme == 'https' else http.client.HTTPConnection
        connection = kind(parts.hostname, parts.port, timeout=300)
        try:
            try:
                connection.connect()
            except OSError as error:
                raise RequestError(f'the registry could not be reached ({type(error).__name__}); nothing was sent') from None
            try:
                connection.putrequest('PUT', parts.path)
                for key, value in (('Authorization', token), ('Accept', 'application/json'),
                                   ('Content-Type', 'application/octet-stream'), ('User-Agent', 'crate-release'),
                                   ('Content-Length', str(len(body)))):
                    connection.putheader(key, value)
            except (ValueError, TypeError, UnicodeError, http.client.HTTPException):
                # The error text of a header would quote the credential: none of it is kept.
                raise RequestError('the upload request could not be built from the configured credential') from None
            transmit()
            connection.endheaders()
            view = memoryview(body)
            for offset in range(0, len(body), 1 << 16):
                connection.send(view[offset:offset + (1 << 16)])
            response = connection.getresponse()
            return response.status, dict(response.getheaders()), response.read()
        except http.client.HTTPException as error:
            raise OSError(f'{type(error).__name__}: {error}') from error
        finally:
            connection.close()


def optional(fetch, *args):
    try:
        return fetch(*args)
    except HTTPError as error:
        if error.code != 404:
            raise
        error.close()
        return None


def read_crate(data):
    """Return the archive's files by path inside its single top directory; aliasing members are refused."""
    try:
        files = inv.archive_members(data, 'r:gz', LIMIT)
    except Stop as error:
        raise Stop(f'crate archive: {error}') from error
    tops = {PurePosixPath(p).parts[0] for p in files}
    if len(tops) != 1 or any(len(PurePosixPath(p).parts) < 2 for p in files):
        raise Stop('crate archive: give exactly one top directory holding every file')
    top, = tops
    return top, {str(PurePosixPath(p).relative_to(top)): content for p, content in files.items()}


def version_req(text):
    """Cargo's spelling of a version requirement: a bare version is a caret requirement."""
    out = []
    for part in text.split(','):
        found = re.fullmatch(r'\s*(=|>=|<=|>|<|~|\^)?\s*(\*|\d+(?:\.(?:\d+|\*))?(?:\.(?:\d+|\*))?(?:-[0-9A-Za-z.-]+)?)\s*',
                             part)
        if not found:
            raise Stop(f'crate manifest: unsupported version requirement {text!r}')
        op, version = found[1], found[2]
        out.append(version if '*' in version and not op else (op or '^') + version)
    return ', '.join(out)


def metadata(data, strict=True):
    """The registry metadata for an archive, derived from its own normalized manifest."""
    top, files = read_crate(data)
    try:
        manifest = tomllib.loads(files['Cargo.toml'].decode('utf-8'))
        package = manifest['package']
    except (KeyError, UnicodeDecodeError, tomllib.TOMLDecodeError) as error:
        raise Stop('crate archive: Cargo.toml is missing or unreadable') from error
    if top != f'{package.get("name")}-{package.get("version")}':
        raise Stop(f'crate archive: top directory {top} differs from the manifest name and version')
    deps = []
    tables = [(None, manifest), *((target, table) for target, table in manifest.get('target', {}).items())]
    for target, table in tables:
        for section, kind in (('dependencies', 'normal'), ('build-dependencies', 'build'), ('dev-dependencies', 'dev')):
            for alias, spec in table.get(section, {}).items():
                spec = {'version': spec} if isinstance(spec, str) else spec
                foreign = sorted(set(spec) & {'path', 'git', 'registry', 'registry-index', 'branch', 'tag', 'rev',
                                              'workspace', 'artifact'})
                if foreign or 'version' not in spec:
                    raise Stop(f'crate manifest: dependency {alias} must be a crates.io version, not {foreign or "unversioned"}')
                # Members as the Cargo Book's publish reference lists them; registry null is this registry.
                deps.append({'name': spec.get('package', alias), 'version_req': version_req(spec['version']),
                             'features': spec.get('features', []), 'optional': spec.get('optional', False),
                             'default_features': spec.get('default-features', True), 'target': target,
                             'kind': kind, 'registry': None,
                             'explicit_name_in_toml': alias if 'package' in spec else None})
    readme = package.get('readme')
    readme = readme if isinstance(readme, str) else None
    if readme is not None and readme not in files:
        if strict:
            raise Stop(f'crate archive: readme {readme} is not in the archive')
        readme = None
    return {'name': package['name'], 'vers': package['version'], 'deps': deps, 'features': manifest.get('features', {}),
            'authors': package.get('authors', []), 'description': package.get('description'),
            'documentation': package.get('documentation'), 'homepage': package.get('homepage'),
            'readme': files[readme].decode('utf-8') if readme else None, 'readme_file': readme,
            'keywords': package.get('keywords', []), 'categories': package.get('categories', []),
            'license': package.get('license'), 'license_file': package.get('license-file'),
            'repository': package.get('repository'), 'badges': {}, 'links': package.get('links'),
            'rust_version': package.get('rust-version')}, files


def check_crate(child, data, planned, commit, work, sealed, upstream, published=None):
    """Compare a sealed archive with the inventory, the plan at the commit and its VCS record."""
    meta, files = metadata(data)
    name, version = child.fields['name'], child.fields['version']
    if (meta['name'], meta['vers']) != (name, version):
        raise Stop(f'{child.id}: the archive manifest names {meta["name"]} {meta["vers"]}')
    crate = planned.get(name)
    if not crate or crate.version != version:
        raise Stop(f'{child.id}: not a publishable crate of the workspace at this version')
    try:
        info = json.loads(files['.cargo_vcs_info.json'])
    except (KeyError, ValueError) as error:
        raise Stop(f'{child.id}: the archive lacks .cargo_vcs_info.json; package it from the checked commit') from error
    if info.get('git', {}).get('sha1') != commit or info['git'].get('dirty') or \
            info.get('path_in_vcs') != crate.path.relative_to(ROOT).as_posix():
        raise Stop(f'{child.id}: the archive was not packaged from {commit} at {crate.path.relative_to(ROOT).as_posix()}')
    # The packaged lock is what an installation with --locked reads: every entry but the crate itself must
    # name crates.io with the checksum of the sealed archive or of the upstream archive the workspace locks.
    if 'Cargo.lock' not in files:
        raise Stop(f'{child.id}: the archive carries no Cargo.lock; seal it with ci/release.py seal-crates')
    try:
        locked = tomllib.loads(files['Cargo.lock'].decode('utf-8')).get('package')
    except (UnicodeDecodeError, tomllib.TOMLDecodeError) as error:
        raise Stop(f'{child.id}: the packaged Cargo.lock is unreadable') from error
    # Rooted and complete: the crate itself is an entry, and every dependency an entry names is one too.
    if not isinstance(locked, list) or not all(isinstance(p, dict) for p in locked):
        raise Stop(f'{child.id}: the packaged Cargo.lock has no package table')
    entries = {(p.get('name'), p.get('version')) for p in locked}
    names = {p.get('name') for p in locked}
    restricted = names.intersection({'critx-protocol', 'critx-wire', 'critx-workflow', 'critx-cert'})
    if restricted:
        raise Stop(f'{child.id}: unexpected restricted packages in Cargo.lock: {sorted(restricted)}')
    if (name, version) not in entries:
        raise Stop(f'{child.id}: the packaged Cargo.lock does not name the crate itself')
    for entry in locked:
        for dependency in entry.get('dependencies', []):
            parts = str(dependency).split(' ')
            if parts[0] not in names or (len(parts) > 1 and (parts[0], parts[1]) not in entries):
                raise Stop(f'{child.id}: the packaged Cargo.lock names {dependency} as a dependency but has no entry for it')
    bad = []
    for entry in locked:
        key = (entry.get('name'), entry.get('version'))
        if key == (name, version):
            if entry.get('source') or entry.get('checksum'):
                bad.append(f'{name} {version} (the crate itself, with a source)')
            continue
        expected = sealed.get(key) or upstream.get(key)
        if expected is None and key[0] in planned and published is not None:
            # A workspace crate outside this inventory: only a version crates.io already serves with this checksum.
            row = (published(key[0]) or {}).get(key[1])
            expected = row['cksum'] if row else None
        if expected is None and key[0] not in planned:
            # An upstream version the workspace lock does not pin (a fork's development dependency): Cargo
            # compares the archive it downloads with this checksum, so it must at least be one.
            expected = entry.get('checksum') if inv.SHA256.fullmatch(str(entry.get('checksum'))) else None
        if entry.get('source') != CRATES_IO_SOURCE or expected is None or entry.get('checksum') != expected:
            bad.append(f'{key[0]} {key[1]}')
    if bad:
        raise Stop(f'{child.id}: the packaged Cargo.lock names {", ".join(sorted(bad)[:5])}'
                   f'{" and more" if len(bad) > 5 else ""} without the crates.io source and the checksum of the sealed '
                   'or locked upstream archive; seal it with ci/release.py seal-crates')
    archive = work / f'{crate.label}.crate'
    archive.write_bytes(data)
    try:
        inspect_archive(crate, archive, work / 'inspect')
    except ValueError as error:
        raise Stop(f'{child.id}: {error}') from error
    return meta


def upload_body(meta, data):
    encoded = json.dumps(meta, separators=(',', ':')).encode('utf-8')
    return struct.pack('<I', len(encoded)) + encoded + struct.pack('<I', len(data)) + data


def provider_reason(status, reply):
    """The registry's error details, or None when the answer carries none (Cargo Book: Web API)."""
    try:
        return '; '.join(e['detail'] for e in json.loads(reply)['errors'])
    except (ValueError, KeyError, TypeError):
        return None


MAX_RETRIES = 5  # rate-limit answers waited out per crate, besides the overall WAIT_BUDGET


def rate_limit_wait(headers, refill):
    """Seconds to wait as the answer's Retry-After header says, read case-insensitively from bounded input
    (whole seconds or an HTTP date); else the refill interval."""
    values = [str(v) for k, v in headers.items() if str(k).lower() == 'retry-after']
    delay = values[0].strip() if len(values) == 1 and len(values[0]) <= 64 else ''
    if delay.isdecimal() and len(delay) <= 6:
        return int(delay) + 1
    if delay and not delay.isdecimal():
        try:
            return max(1, math.ceil(parsedate_to_datetime(delay).timestamp() - time.time()) + 1)
        except (ValueError, OverflowError, TypeError):
            pass
    return refill + 5


def crate_state(registry, name, version, data, owner):
    """'present', 'absent' or ('other', why); a registry that disagrees with its index stops the job."""
    indexed = optional(registry.versions, name)
    data_api = optional(registry.api_json, f'crates/{name}')
    if indexed is None and data_api is None:
        return 'absent'
    if data_api is None:
        raise Stop(f'{name}: registry and index disagree; retry once they agree')
    if data_api['crate']['id'] != name:
        raise Stop(f'{name}: already registered as {data_api["crate"]["id"]}; choose a distinct name')
    if not owner:
        raise Stop(f'{name}: set CRATES_IO_OWNER in the release environment')
    if owner not in {user['login'] for user in registry.api_json(f'crates/{name}/owners')['users']}:
        raise Stop(f'{name}: {owner} is not a registry owner; check the name and CRATES_IO_OWNER')
    exact = version in (indexed or ())
    if exact != any(v['num'] == version for v in data_api['versions']):
        raise Stop(f'{name}-{version}: retry once the registry and index agree')
    if not exact:
        return 'absent'
    return settle_crate(registry, name, version, data, indexed)


def settle_crate(registry, name, version, data, indexed):
    row = indexed[version]
    if row['cksum'] != inv.sha256(data):
        return ('other', f'the index lists checksum {row["cksum"]}, not {inv.sha256(data)}')
    downloaded = registry.download(name, version)
    if downloaded != data:
        return ('other', f'the registry serves {len(downloaded)} bytes with sha256 {inv.sha256(downloaded)}')
    return 'present'


def wait_index(registry, name, version, data):
    """After a send: 'present' once the index and download match, ('other', why), or 'absent' after the wait."""
    for attempt in range(INDEX_POLLS):
        indexed = optional(registry.versions, name) or {}
        if version in indexed:
            return settle_crate(registry, name, version, data, indexed)
        if attempt < INDEX_POLLS - 1:
            time.sleep(INDEX_INTERVAL)
    return 'absent'


# The release commit cites the complete native seal for its parent.
CRATES_HELD = False
CRATE_HOLD = 'crate children are held until the native release evidence is verified; the release is incomplete'


def refuse_held_crates(children):
    if CRATES_HELD and any(c == 'crate' or getattr(c, 'kind', None) == 'crate' or str(c).startswith('crate:')
                           for c in children):
        raise Stop(CRATE_HOLD)


def checked_crates(dispatch, inventory, sealed, registry=None):
    """Every sealed crate archive, checked before the first write; returns the metadata by child id."""
    planned = {c.name: c for c in plan(ROOT, inventory.version)}
    order = [c for c in inventory.children if c.kind == 'crate']
    sealed_sums = {(c.fields['name'], c.fields['version']): c.fields['cksum'] for c in order}
    upstream = {(p['name'], p['version']): p['checksum'] for p in tomllib.loads((ROOT / 'Cargo.lock').read_text())['package']
                if p.get('source') == CRATES_IO_SOURCE and p.get('checksum')}
    cache = {}
    published = (lambda name: cache.setdefault(name, optional(registry.versions, name))) if registry else None
    metas = {}
    with tempfile.TemporaryDirectory(prefix='regen-release-') as tmp:
        for index, child in enumerate(order):
            work = Path(tmp) / str(index)
            work.mkdir()
            meta = check_crate(child, inv.check_file(sealed, inventory.files[child.file]), planned, inventory.commit, work,
                               sealed_sums, upstream, published)
            later = {c.fields['name'] for c in order[index + 1:]} & {d['name'] for d in meta['deps']}
            if later:
                raise Stop(f'{child.id}: depends on {", ".join(sorted(later))}, which the inventory uploads later')
            metas[child.id] = meta
    return metas


def preflight_crates(dispatch, inventory, sealed):
    """Read-only, before the first release effect: the archives, the registry and each crate's state."""
    children = inv.select(inventory, dispatch, 'crates')
    if not children:
        return
    refuse_held_crates(children)
    registry = Registry()
    checked_crates(dispatch, inventory, sealed, registry)
    owner = os.environ.get('CRATES_IO_OWNER')
    for child in children:
        data = inv.check_file(sealed, inventory.files[child.file])
        found = crate_state(registry, child.fields['name'], child.fields['version'], data, owner)
        if found not in ('present', 'absent'):
            raise Stop(f'{child.id}: {found[1]}; nothing is written in this run')
        inv.emit(f'Preflight {child.id}: {"already written" if found == "present" else "not written yet"}')


def publish_crates(sealed, token):
    dispatch = inv.dispatch_from_env()
    repo = inv.repository()
    inv.check_run_context(dispatch)
    inventory = inv.load_sealed(sealed, dispatch.inventory_digest)
    inv.check_inventory_binding(inventory, dispatch, repo)
    children = inv.select(inventory, dispatch, 'crates')
    if not children:
        return
    refuse_held_crates(children)
    inv.keep_secret(token)
    token = checked_token(token)
    registry = Registry()
    owner = os.environ.get('CRATES_IO_OWNER')
    metas = checked_crates(dispatch, inventory, sealed, registry)
    budget = {'remaining': WAIT_BUDGET, 'new': set()}

    def prepare(child):
        return inv.check_file(sealed, inventory.files[child.file])

    def state(child, data):
        found = crate_state(registry, child.fields['name'], child.fields['version'], data, owner)
        if found == 'absent' and optional(registry.api_json, f'crates/{child.fields["name"]}') is None:
            budget['new'].add(child.id)
        return found

    def final_check(child):
        inv.check_dispatch(dispatch, ROOT, repo)

    def write(child, data, send):
        name, version = child.fields['name'], child.fields['version']
        body = upload_body(metas[child.id], data)
        while True:
            try:
                status, headers, reply = registry.put('/crates/new', body, token, transmit=send)
            except RequestError as error:
                return 'failed', str(error)
            except OSError as error:
                status, headers, reply, reason = None, {}, b'', f'reply lost ({error})'
            else:
                reason = provider_reason(status, reply)
            if status == 429:
                # Not interpreted: wait as the answer says, read the index again and send again. The same
                # version cannot be published twice, so a request that was admitted after all does no harm.
                retries = budget.setdefault('retries', {})
                retries[child.id] = retries.get(child.id, 0) + 1
                if retries[child.id] > MAX_RETRIES:
                    return 'refused', f'HTTP 429 after {MAX_RETRIES} waits for this crate'
                delay = rate_limit_wait(headers, 600 if child.id in budget['new'] else 60)
                if delay > budget['remaining']:
                    return 'refused', f'HTTP 429 (wait of {delay} seconds exceeds the remaining budget)'
                if inv.now().timestamp() + delay >= dispatch.expires.timestamp():
                    return 'refused', f'HTTP 429 (wait of {delay} seconds passes the dispatch expiry)'
                inv.emit(f'{child.id}: HTTP 429; waiting {delay} seconds as the registry asks')
                time.sleep(delay)
                budget['remaining'] -= delay
                again = crate_state(registry, name, version, data, owner)
                if again == 'present':
                    return 'applied', 'read back identical after HTTP 429'
                if again != 'absent':
                    return 'failed', f'the registry holds other bytes: {again[1]}'
                continue
            if status == 200 and reason is None:
                found = wait_index(registry, name, version, data)
                if found == 'present':
                    return 'applied', ''
                if found == 'absent':
                    return 'failed', 'accepted; not visible in the index after the wait'
                return 'failed', f'the registry holds other bytes: {found[1]}'
            if status is not None and status < 500:
                # A 2xx answer with errors, or any 4xx, is the registry's refusal (Cargo Book: Web API).
                return 'refused', reason or f'HTTP {status}: {reply[:200].decode("utf-8", "replace")}'
            found = wait_index(registry, name, version, data)
            if found == 'present':
                return 'applied', f'{reason or f"HTTP {status}"}; read back identical'
            if found == 'absent':
                return 'failed', f'{reason or f"HTTP {status}"}; not visible in the index after the wait'
            return 'failed', f'the registry holds other bytes: {found[1]}'

    inv.emit('Upload order:\n' + '\n'.join(c.id for c in children))
    inv.run_children(inv.Log(dispatch.correlation, 'crates', inventory.digest), children, prepare, state, final_check, write)


# Dispatch gate, bundle and rebuild comparison


def outputs(**values):
    with open(os.environ.get('GITHUB_OUTPUT', os.devnull), 'a') as out:
        for key, value in values.items():
            print(f'{key}={value}', file=out)


def gate():
    """Check a publish dispatch before any write-permitted job; say which jobs it needs."""
    dispatch = inv.dispatch_from_env()
    repo = inv.repository()
    inv.check_run_context(dispatch)
    inv.check_dispatch(dispatch, ROOT, repo)
    matrix = json.loads(Path(__file__).with_name('release-platforms.json').read_text('utf-8'))
    platforms = [row for row in matrix if dispatch.mode == 'rehearse' or
                 inv.archive_key(dispatch.version, row['target']) in dispatch.rebuild]
    if dispatch.mode == 'publish':
        selected = [inv.archive_key(dispatch.version, row['target']) for row in platforms]
        for key in dispatch.rebuild:
            if not key.endswith('.crate') and selected.count(key) != 1:
                raise Stop(f'{key}: expected one release platform; check the platform matrix')
    outputs(platforms=json.dumps(platforms, separators=(',', ':')))
    if dispatch.mode == 'rehearse':
        plan(ROOT, dispatch.version)
        outputs(assets='false', image='false', crates='false', rebuild_archives='false', rebuild_crates='false')
        print('Rehearsal: build and check locally on each runner.')
        return
    refuse_held_crates(dispatch.children)
    plan(ROOT, dispatch.version)
    children = dispatch.children
    outputs(assets=str(any(c in ('release-draft', 'release-publish') or c.startswith('asset:') for c in children)).lower(),
            image=str('image' in children).lower(), crates=str(any(c.startswith('crate:') for c in children)).lower(),
            rebuild_archives=str(bool(platforms)).lower(),
            rebuild_crates=str(any(k.endswith('.crate') for k in dispatch.rebuild)).lower())
    print(f'Dispatch {dispatch.correlation} at {dispatch.commit} until {dispatch.expires:%Y-%m-%dT%H:%M:%SZ}:',
          *dispatch.children, sep='\n', flush=True)


def fetch_bundle(output):
    dispatch = inv.dispatch_from_env()
    repo = inv.repository()
    inv.check_run_context(dispatch)
    inv.check_dispatch(dispatch, ROOT, repo)
    inventory = inv.fetch_bundle(dispatch, repo, output)
    release_assets.preflight(dispatch, inventory, repo, output)


def preflight(sealed):
    """Check the sealed assets and read image and crate destinations before the first release effect."""
    from image import preflight as image_preflight
    dispatch = inv.dispatch_from_env()
    inv.check_run_context(dispatch)
    inventory = inv.load_sealed(sealed, dispatch.inventory_digest)
    inv.check_inventory_binding(inventory, dispatch, inv.repository())
    release_assets.check_sealed_assets(inventory, sealed)
    image_preflight(dispatch, inventory, sealed)
    preflight_crates(dispatch, inventory, sealed)


def compare_rebuild(sealed, rebuilt, producer):
    """Compare the requested keys built on this runner. Nothing from the rebuild leaves it."""
    dispatch = inv.dispatch_from_env()
    inv.check_run_context(dispatch)
    inventory = inv.load_sealed(sealed, dispatch.inventory_digest)
    inv.check_inventory_binding(inventory, dispatch, inv.repository())
    keys = [key for key in dispatch.rebuild if (key.endswith('.crate') if producer == 'crates'
            else key == inv.archive_key(dispatch.version, producer))]
    differ = []
    print('| Key | Sealed | Rebuilt | Equality |\n| --- | --- | --- | --- |')
    for key in keys:
        entry = inventory.files[key]
        declared = 'required' if entry.reproducible else 'not declared'
        path = Path(rebuilt) / key
        if not path.is_file():
            print(f'| {key} | {entry.sha256} | not rebuilt | {declared} |')
            if entry.reproducible:
                differ.append(key)
            continue
        data = path.read_bytes()
        same = len(data) == entry.length and inv.sha256(data) == entry.sha256
        print(f'| {key} | {entry.length} bytes {entry.sha256} | {len(data)} bytes {inv.sha256(data)} | '
              f'{declared}{"" if same else ", differs"} |', flush=True)
        if entry.reproducible and not same:
            differ.append(key)
    if differ:
        raise Stop(f'rebuild differs from the sealed bytes for {", ".join(differ)}; nothing is written at any destination')


# Sealing by hand and settling a run


def make_inventory(directory, version, commit, repository, reproducible, published_forks=None):
    """Write inventory.json for the sealed files in a directory and return its digest."""
    from image import IMAGE, layout
    directory = Path(directory)
    assets = release_assets.asset_keys(directory, repository, version)
    files = sorted((p for p in directory.iterdir() if p.is_file() and p.name != inv.INVENTORY), key=lambda p: p.name)
    keys = {p.name for p in files}
    missing = set(assets) - keys
    if missing:
        raise ValueError(f'{min(missing)}: seal every release asset and SHA256SUMS')
    for key in reproducible:
        if key not in keys:
            raise ValueError(f'{key}: not a file of {directory}')
        inv.check_rebuild_key(version, key)
    entries = [{'key': p.name, 'length': p.stat().st_size, 'sha256': inv.sha256(p.read_bytes()),
                **({'reproducible': True} if p.name in reproducible else {})} for p in files]
    digests = {e['key']: e['sha256'] for e in entries}
    tag = f'v{version}'
    children = [{'id': 'release-draft', 'kind': 'release-draft', 'tag': tag, 'title': tag, 'notes': f'ReGen {version}'}]
    children += [{'id': f'asset:{k}', 'kind': 'release-asset', 'file': k} for k in assets]
    children.append({'id': 'release-publish', 'kind': 'release-publish'})
    image = f'regen-{version}-image.oci.tar'
    if image not in keys:
        raise ValueError(f'{image}: seal the image as an OCI layout archive')
    manifest = layout((directory / image).read_bytes())
    children.append({'id': 'image', 'kind': 'image', 'file': image, 'reference': f'{IMAGE}:{tag}',
                     'manifest_digest': manifest})
    for crate in plan(ROOT, version):
        key = f'{crate.label}.crate'
        if key not in keys:
            if not crate.vendor:
                raise ValueError(f'{key}: missing workspace crate; seal every workspace archive')
            if published_forks is not None:
                if crate.label not in published_forks:
                    raise ValueError(f'{key}: missing archive and no verified published fork')
                continue
            registry = Registry()
            indexed = registry.versions(crate.name)
            if crate.version not in indexed:
                raise ValueError(f'{key}: missing archive and no published fork at this version')
            data = registry.download(crate.name, crate.version)
            digest = inv.sha256(data)
            if digest != indexed[crate.version]['cksum']:
                raise ValueError(f'{key}: published fork differs from its index checksum')
            print(f'Already published fork {crate.label}: {len(data)} bytes, sha256 {digest}', flush=True)
            continue
        children.append({'id': f'crate:{crate.name}@{crate.version}', 'kind': 'crate', 'file': key,
                         'name': crate.name, 'version': crate.version, 'cksum': digests[key]})
    used = {c.get('file') for c in children}
    extra = sorted(keys - used)
    if extra:
        raise ValueError(f'{extra[0]}: not a release file; remove it from {directory}')
    document = {'format': inv.FORMAT, 'repository': repository, 'version': version, 'commit': commit,
                'files': entries, 'children': children}
    data = (json.dumps(document, indent=2) + '\n').encode('utf-8')
    inventory = inv.load_inventory(data)
    release_assets.check_sums(inventory, directory)
    (directory / inv.INVENTORY).write_bytes(data)
    return inventory.digest


def settle(inventory_path, children, release_id):
    """Read every destination: applied (the sealed bytes are there), open (not there) or held (other bytes,
    more than one release for the tag, a release bound to another inventory, or a destination that cannot be
    read). Logs decide nothing. The release binding is resolved and reported once, for any selection."""
    from image import image_state
    inventory = inv.load_inventory(Path(inventory_path).read_bytes())
    repo = inventory.repository
    if os.environ.get('GITHUB_REPOSITORY', repo) != repo:
        raise ValueError(f'GITHUB_REPOSITORY names {os.environ["GITHUB_REPOSITORY"]}, but the inventory is for {repo}')
    wanted = set(re.split(r'[\s,]+', children.strip())) if children else {c.id for c in inventory.children}
    unknown = sorted(wanted - {c.id for c in inventory.children})
    if unknown:
        raise ValueError(f'children: {unknown[0]} is not a child of the inventory')
    registry = Registry()
    sealed = Path(inventory_path).parent
    tag = release_assets.sealed_fields(inventory)['tag_name']

    # The binding: none yet, exactly one release recording this inventory, or held.
    binding = None
    try:
        releases = [r for r in inv.paginate(f'repos/{repo}/releases?per_page=100') if r.get('tag_name') == tag]
        if len(releases) > 1:
            binding = f'releases {", ".join(str(r["id"]) for r in releases)} exist for {tag}. ' + \
                release_assets.several(releases, inventory)
        elif release_id and [str(r['id']) for r in releases] != [str(release_id)]:
            binding = f'release {release_id} is not the release for {tag} ({", ".join(str(r["id"]) for r in releases) or "none exists"})'
        elif releases:
            release_id = str(releases[0]['id'])
            record = release_assets.bound_release(repo, release_id, inventory)
            if isinstance(record, tuple):
                binding = record[1]
    except (inv.ProviderError, Stop, OSError, ValueError, KeyError) as error:
        binding = f'the release for {tag} is not readable: {inv.redact(error)}'
    if binding:
        print(f'Destination release: held: {binding}')
    else:
        print(f'Destination release: {release_id or "none yet"}' +
              (f' (records inventory {inventory.digest})' if release_id else ''))

    def observe(child):
        if child.kind.startswith('release'):
            if binding:
                return ('other', 'the release binding is held')
            if child.kind == 'release-draft':
                return 'present' if release_id else 'absent'
            if not release_id:
                return 'absent' if child.kind == 'release-asset' else ('other', 'there is no draft to publish')
            if child.kind == 'release-publish':
                # Open only for a draft that records this inventory, carries the sealed fields and holds
                # nothing but sealed assets with identical bytes; missing assets may still be dispatched.
                pending = {c.file for c in inventory.children if c.kind == 'release-asset'}
                return release_assets.publish_state(repo, release_id, inventory, pending)
            return release_assets.child_state(repo, release_id, inventory, child)
        if child.kind == 'image':
            return image_state(child.fields['reference'], child.fields['manifest_digest'])
        name, version = child.fields['name'], child.fields['version']
        indexed = optional(registry.versions, name) or {}
        if version not in indexed:
            known = any(v['num'] == version for v in (optional(registry.api_json, f'crates/{name}') or {}).get('versions', []))
            return ('other', 'the registry knows the version but the index does not list it yet') if known else 'absent'
        return settle_crate(registry, name, version, inv.check_file(sealed, inventory.files[child.file]), indexed)

    rows = []
    for child in (c for c in inventory.children if c.id in wanted):
        try:
            found = observe(child)
        except Exception as error:  # a destination that cannot be read settles nothing
            found = ('other', f'not readable: {inv.redact(error)}')
        if found == 'present':
            rows.append((child.id, 'applied', 'the destination holds the sealed bytes'))
        elif found == 'absent':
            rows.append((child.id, 'open', 'the destination does not hold it'))
        else:
            rows.append((child.id, 'held', found[1]))
    print('\nchild\tverdict\treason')
    for row in rows:
        print('\t'.join(row))
    print('\nDo not start a second run by hand. The release record decides whether the remaining parts are sent.')
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest='action', required=True)
    commands.add_parser('order').add_argument('version')
    commands.add_parser('forks', help='compare each fork with the last release tag, offline').add_argument('version')
    rehearsal = commands.add_parser('rehearse', help='package and build every crate from the archives of earlier ones')
    rehearsal.add_argument('version')
    rehearsal.add_argument('--for-publish', action='store_true', help='require the release tag for rehearsal')
    rehearsal.add_argument('--config', type=Path, help='source checkout Cargo overlay (rehearsal only)')
    sealing = commands.add_parser('seal-crates', help='package every crate against a registry overlay and prove it')
    sealing.add_argument('version')
    sealing.add_argument('output', type=Path)
    sealing.add_argument('--no-install', action='store_true', help='skip the locked install that proves the seal')
    sealing.add_argument('--offline-from', type=Path, help='rebuild offline using a previous native fetch receipt and cache')
    commands.add_parser('gate', help='check a publish dispatch before any write-permitted job')
    commands.add_parser('fetch-bundle').add_argument('output', type=Path)
    compare = commands.add_parser('compare-rebuild')
    compare.add_argument('sealed', type=Path)
    compare.add_argument('rebuilt', type=Path)
    compare.add_argument('producer', choices=(*inv.ARCHIVES, 'crates'))
    commands.add_parser('preflight', help='check the sealed assets and read image and crate destinations').add_argument(
        'sealed', type=Path)
    commands.add_parser('publish-assets').add_argument('sealed', type=Path)
    commands.add_parser('publish-crates').add_argument('sealed', type=Path)
    seal = commands.add_parser('inventory', help='write inventory.json for a directory of sealed files')
    seal.add_argument('directory', type=Path)
    seal.add_argument('--version', required=True)
    seal.add_argument('--commit', required=True)
    seal.add_argument('--repository', default=inv.PRODUCT_REPOSITORY)
    seal.add_argument('--reproducible', action='append', default=[], metavar='KEY',
                      help='declare that a rebuild of KEY in the run must give the same bytes')
    settling = commands.add_parser('settle', help='read every destination: applied, open or held')
    settling.add_argument('inventory', type=Path, help='inventory.json beside the sealed files')
    settling.add_argument('--children', default='', help='child ids to settle (default: every child)')
    settling.add_argument('--release', default='', help='the destination release id')
    args = parser.parse_args()
    token = os.environ.pop('CARGO_REGISTRY_TOKEN', None)
    for secret in (token, os.environ.get('GH_TOKEN'), os.environ.get('GITHUB_TOKEN')):
        inv.keep_secret(secret)
    if args.action == 'seal-crates':
        return seal_crates(args.version, args.output, not args.no_install, args.offline_from)
    if args.action == 'gate':
        return gate()
    if args.action == 'fetch-bundle':
        return fetch_bundle(args.output)
    if args.action == 'compare-rebuild':
        return compare_rebuild(args.sealed, args.rebuilt, args.producer)
    if args.action == 'preflight':
        return preflight(args.sealed)
    if args.action == 'publish-assets':
        dispatch = inv.dispatch_from_env()
        repo = inv.repository()
        inv.check_run_context(dispatch)
        inventory = inv.load_sealed(args.sealed, dispatch.inventory_digest)
        inv.check_inventory_binding(inventory, dispatch, repo)
        return release_assets.publish(dispatch, inventory, args.sealed, ROOT, repo)
    if args.action == 'publish-crates':
        return publish_crates(args.sealed, token)
    if args.action == 'inventory':
        print(make_inventory(args.directory, args.version, args.commit, args.repository, args.reproducible))
        return
    if args.action == 'settle':
        settle(args.inventory, args.children, args.release)
        return
    crates = plan(ROOT, args.version)
    if args.action == 'forks':
        with tempfile.TemporaryDirectory(prefix='regen-forks-') as tmp:
            tags, rows = fork_changes(ROOT, crates, args.version, Path(tmp))
        for crate, releases, differing in rows:
            state = ('new' if not releases else
                     f'packaged files differ from {", ".join(differing)}: raise its version' if differing else
                     f'same packaged files as {", ".join(releases)}')
            print(f'{crate.name}\t{crate.version}\t{state}')
        check_forks(ROOT, crates, args.version)
        print(f'Forks compared with every release tag below v{args.version}: {", ".join(tags) or "none"}')
        return
    check_forks(ROOT, crates, args.version)
    check_commit(args.version, args.for_publish if args.action == 'rehearse' else False)
    print('Publication order:', *(c.label for c in crates), sep='\n', flush=True)
    if args.action == 'rehearse':
        with tempfile.TemporaryDirectory(prefix='regen-release-') as tmp:
            rehearse(crates, Path(tmp), ['--config', args.config.resolve()] if args.config else [])


if __name__ == '__main__':
    try:
        main()
    except (Stop, ValueError, OSError, subprocess.CalledProcessError, inv.ProviderError) as error:
        sys.exit(inv.redact(f'::error::{error}'))
