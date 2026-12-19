# SPDX-License-Identifier: Apache-2.0
"""Read the release inventory and the dispatch, fetch the sealed transfer bundle and mark each write.

The inventory (schema: release_inventory.schema.json) names every sealed file by key, length and
SHA-256, and every child the release may write, in write order. A dispatch names the inventory by
digest and lists the children this run writes. Writers print START before a write and END after it,
so that a reader can settle an interrupted run from the log and the destinations.
"""
from dataclasses import dataclass
from datetime import datetime, timezone
import hashlib
import io
import json
import os
from pathlib import Path, PurePosixPath
import re
import subprocess
import sys
import tarfile
from urllib.parse import quote

FORMAT = 'regen.release-inventory/1'
INVENTORY = 'inventory.json'
PRODUCT_REPOSITORY = 'CritX-AI/ReGen'
WORKFLOW = '.github/workflows/release.yml'
MAX_INVENTORY = 1024 * 1024
OUTCOMES = ('applied', 'already-present-identical', 'refused', 'failed')
# Writer jobs in the order the workflow chains them, and the child kinds each one writes.
JOBS = {'assets': ('release-draft', 'release-asset', 'release-publish'), 'image': ('image',), 'crates': ('crate',)}
KIND_RANK = {'release-draft': 0, 'release-asset': 1, 'release-publish': 2, 'image': 3, 'crate': 4}
# Platform archives by target, as ci/dist.py names them; a test keeps the two in step.
ARCHIVES = {'x86_64-unknown-linux-gnu': '.tar.gz', 'x86_64-pc-windows-msvc': '.zip', 'aarch64-apple-darwin': '.tar.gz'}

KEY = re.compile(r'[A-Za-z0-9][A-Za-z0-9._+-]{0,199}')
SHA256 = re.compile(r'[0-9a-f]{64}')
COMMIT = re.compile(r'[0-9a-f]{40}')
VERSION = re.compile(r'\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?')
CRATE = re.compile(r'[A-Za-z0-9][A-Za-z0-9_-]{0,63}')
REPOSITORY = re.compile(r'[A-Za-z0-9-]+/[A-Za-z0-9._-]+')
CORRELATION = re.compile(r'[0-9a-f]{64}-[1-9][0-9]*')
EXPIRY = re.compile(r'\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ')
IMAGE_REFERENCE = re.compile(r'[a-z0-9.-]+(?::\d+)?/[a-z0-9._/-]+:[A-Za-z0-9_][A-Za-z0-9._-]{0,127}')
CRATE_KEY = re.compile(r'[A-Za-z0-9][A-Za-z0-9_-]{0,63}-\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?\.crate')
CHILD_ID = re.compile(rf'release-draft|release-publish|image|asset:{KEY.pattern}|crate:{CRATE.pattern}@{VERSION.pattern}', re.ASCII)

FILE_MEMBERS = {'key': True, 'length': True, 'sha256': True, 'reproducible': False}
CHILD_MEMBERS = {
    'release-draft': ('id', 'kind', 'tag', 'title', 'notes'),
    'release-asset': ('id', 'kind', 'file'),
    'release-publish': ('id', 'kind'),
    'image': ('id', 'kind', 'file', 'reference', 'manifest_digest'),
    'crate': ('id', 'kind', 'file', 'name', 'version', 'cksum'),
}
TOP_MEMBERS = ('format', 'repository', 'version', 'commit', 'files', 'children')


class Stop(Exception):
    """A condition that stops the job before or after a write; the message names what to do."""


@dataclass(frozen=True)
class File:
    key: str
    length: int
    sha256: str
    reproducible: bool


@dataclass(frozen=True)
class Child:
    id: str
    kind: str
    fields: dict

    @property
    def file(self):
        return self.fields.get('file')


@dataclass(frozen=True)
class Inventory:
    repository: str
    version: str
    commit: str
    files: dict
    children: list
    digest: str

    def child(self, child_id):
        return next(c for c in self.children if c.id == child_id)


def archive_key(version, target):
    return f'regen-{version}-{target}{ARCHIVES[target]}'


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def archive_members(data, mode='r:', limit=None):
    """Every regular file of a tar archive by canonical path, refusing anything that could alias.

    Absolute, non-canonical, duplicated or case-aliased names, links and other special members are
    refused before anything is extracted, so the bytes that are checked are the bytes that are used.
    """
    files, spelling, kinds, listed_dirs = {}, {}, {}, set()
    try:
        with tarfile.open(fileobj=io.BytesIO(data), mode=mode) as archive:
            for member in archive:
                name = member.name
                parts = name.split('/')
                if (not name or name.startswith('/') or '\\' in name or any(p in ('', '.', '..') for p in parts)
                        or str(PurePosixPath(name)) != name):
                    raise Stop(f'archive member {name!r} is not a canonical relative path')
                if not (member.isfile() or member.isdir()):
                    raise Stop(f'archive member {name} is a link or special file')
                # Every path and parent path, compared case-folded with the spelling first seen, as a
                # case-insensitive file system would see them.
                for depth in range(1, len(parts) + 1):
                    path = '/'.join(parts[:depth])
                    kind = 'file' if depth == len(parts) and member.isfile() else 'dir'
                    key = path.casefold()
                    if key in spelling and (spelling[key] != path or kinds[key] != kind or kind == 'file'):
                        raise Stop(f'archive member {name} duplicates or aliases another member')
                    if depth == len(parts) and kind == 'dir':
                        if key in listed_dirs:
                            raise Stop(f'archive member {name} duplicates or aliases another member')
                        listed_dirs.add(key)
                    spelling[key], kinds[key] = path, kind
                if member.isfile():
                    total = sum(map(len, files.values())) + member.size
                    if limit is not None and (member.size > limit or total > 4 * limit):
                        raise Stop(f'archive member {name} exceeds the size limit')
                    files[name] = archive.extractfile(member).read()
    except (tarfile.TarError, OSError, EOFError) as error:
        raise Stop(f'archive unreadable ({error})') from error
    return files


def strict_json(data, what):
    """A JSON document whose objects have no duplicate keys, also when compared case-insensitively.

    Some readers match keys without regard to case; a document they could read differently is refused.
    """
    def pairs(items):
        seen = set()
        for key, _ in items:
            if key.casefold() in seen:
                raise Stop(f'{what}: key {key!r} is duplicated or case-aliased')
            seen.add(key.casefold())
        return dict(items)
    try:
        return json.loads(data.decode('utf-8'), object_pairs_hook=pairs, parse_constant=lambda c: _refuse(f'{what}: {c}'))
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise Stop(f'{what}: not UTF-8 JSON ({error})') from error


def _refuse(message):
    raise ValueError(f'inventory: {message}')


def _object(pairs):
    seen = set()
    for key, _ in pairs:
        if key in seen:
            _refuse(f'duplicate member {key!r}')
        seen.add(key)
    return dict(pairs)


def _constant(name):
    _refuse(f'{name} is not a JSON number')


def _members(value, where, required, optional=()):
    if not isinstance(value, dict):
        _refuse(f'{where} must be an object')
    unknown = sorted(set(value) - set(required) - set(optional))
    if unknown:
        _refuse(f'{where} has unknown member {unknown[0]!r}')
    missing = [m for m in required if m not in value]
    if missing:
        _refuse(f'{where} lacks member {missing[0]!r}')


def _text(value, where, pattern=None):
    if not isinstance(value, str) or (pattern and not pattern.fullmatch(value)):
        _refuse(f'{where} must be a string' + (f' matching {pattern.pattern}' if pattern else ''))
    return value


def load_inventory(data, expected_digest=None):
    """Validate inventory bytes and return the inventory; refuse anything the schema does not allow."""
    if len(data) > MAX_INVENTORY:
        _refuse(f'larger than {MAX_INVENTORY} bytes')
    digest = sha256(data)
    if expected_digest is not None and digest != expected_digest:
        raise ValueError(f'inventory digest {digest} differs from the dispatched {expected_digest}; do not use this bundle')
    try:
        value = json.loads(data.decode('utf-8'), object_pairs_hook=_object, parse_constant=_constant)
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        _refuse(f'not UTF-8 JSON: {error}')
    _members(value, 'the document', TOP_MEMBERS)
    if value['format'] != FORMAT:
        _refuse(f'format must be {FORMAT}')
    repository = _text(value['repository'], 'repository', REPOSITORY)
    version = _text(value['version'], 'version', VERSION)
    commit = _text(value['commit'], 'commit', COMMIT)
    if not isinstance(value['files'], list) or not value['files']:
        _refuse('files must be a nonempty array')
    files = {}
    for index, entry in enumerate(value['files']):
        where = f'files[{index}]'
        _members(entry, where, [k for k, r in FILE_MEMBERS.items() if r], [k for k, r in FILE_MEMBERS.items() if not r])
        key = _text(entry['key'], f'{where}.key', KEY)
        if key == INVENTORY:
            _refuse(f'{where}.key {INVENTORY} is reserved for the inventory itself')
        if key in files:
            _refuse(f'duplicate file key {key!r}')
        length = entry['length']
        if type(length) is not int or length < 0:
            _refuse(f'{where}.length must be a nonnegative integer')
        reproducible = entry.get('reproducible', False)
        if type(reproducible) is not bool:
            _refuse(f'{where}.reproducible must be true or false')
        files[key] = File(key, length, _text(entry['sha256'], f'{where}.sha256', SHA256), reproducible)
    if not isinstance(value['children'], list) or not value['children']:
        _refuse('children must be a nonempty array')
    children, ids, used, rank = [], set(), {}, -1
    for index, entry in enumerate(value['children']):
        where = f'children[{index}]'
        if not isinstance(entry, dict) or entry.get('kind') not in CHILD_MEMBERS:
            _refuse(f'{where}.kind must be one of {", ".join(CHILD_MEMBERS)}')
        kind = entry['kind']
        _members(entry, where, CHILD_MEMBERS[kind])
        fields = {k: _text(entry[k], f'{where}.{k}') for k in CHILD_MEMBERS[kind]}
        child_id = fields['id']
        if child_id in ids:
            _refuse(f'duplicate child {child_id!r}')
        ids.add(child_id)
        if KIND_RANK[kind] < rank or (KIND_RANK[kind] == rank and kind in ('release-draft', 'release-publish', 'image')):
            _refuse(f'{where} ({child_id}) is out of order: release-draft, release assets, release-publish, '
                    'image, then crates in upload order')
        rank = KIND_RANK[kind]
        if 'file' in fields:
            if fields['file'] not in files:
                _refuse(f'{where} ({child_id}) names file {fields["file"]!r}, which the inventory does not hold')
            if fields['file'] in used:
                _refuse(f'file {fields["file"]!r} is written by both {used[fields["file"]]} and {child_id}')
            used[fields['file']] = child_id
        expected = {'release-draft': 'release-draft', 'release-publish': 'release-publish', 'image': 'image',
                    'release-asset': f'asset:{fields.get("file")}',
                    'crate': f'crate:{fields.get("name")}@{fields.get("version")}'}[kind]
        if child_id != expected:
            _refuse(f'{where}.id must be {expected!r}')
        if kind == 'release-draft' and fields['tag'] != f'v{version}':
            _refuse(f'{where}.tag must be v{version}')
        if kind == 'image':
            _text(fields['reference'], f'{where}.reference', IMAGE_REFERENCE)
            if not fields['reference'].endswith(f':v{version}'):
                _refuse(f'{where}.reference must carry the tag v{version}')
            if not re.fullmatch(r'sha256:[0-9a-f]{64}', fields['manifest_digest']):
                _refuse(f'{where}.manifest_digest must be sha256:<64 hex digits>')
        if kind == 'crate':
            _text(fields['name'], f'{where}.name', CRATE)
            _text(fields['version'], f'{where}.version', VERSION)
            _text(fields['cksum'], f'{where}.cksum', SHA256)
            if fields['file'] != f'{fields["name"]}-{fields["version"]}.crate':
                _refuse(f'{where}.file must be {fields["name"]}-{fields["version"]}.crate')
            if fields['cksum'] != files[fields['file']].sha256:
                _refuse(f'{where}.cksum differs from the sha256 of {fields["file"]}')
        children.append(Child(child_id, kind, fields))
    kinds = {c.kind for c in children}
    if kinds & {'release-asset', 'release-publish'} and 'release-draft' not in kinds:
        _refuse('release assets and publication need the release-draft child')
    unused = sorted(set(files) - set(used))
    if unused:
        _refuse(f'file {unused[0]!r} is written by no child')
    return Inventory(repository, version, commit, files, children, digest)


def check_file(directory, entry):
    """Return the file's bytes after checking its key, length and digest against the inventory."""
    path = Path(directory) / entry.key
    try:
        data = path.read_bytes()
    except OSError as error:
        raise Stop(f'{entry.key}: sealed file unreadable ({error}); read the destinations with settle') from error
    if len(data) != entry.length or sha256(data) != entry.sha256:
        raise Stop(f'{entry.key}: sealed bytes differ from the inventory (length {len(data)}, sha256 {sha256(data)}); '
                   'nothing was written for it')
    return data


def load_sealed(directory, expected_digest):
    """Read the verified hand-off: the inventory and exactly the files it names."""
    directory = Path(directory)
    inventory = load_inventory((directory / INVENTORY).read_bytes(), expected_digest)
    present = {p.name for p in directory.iterdir()}
    extra = sorted(present - set(inventory.files) - {INVENTORY})
    if extra:
        raise Stop(f'{extra[0]}: not in the inventory; the sealed hand-off holds only inventory files')
    for entry in inventory.files.values():
        check_file(directory, entry)
    return inventory


# Dispatch


@dataclass(frozen=True)
class Dispatch:
    version: str
    mode: str
    correlation: str
    commit: str
    workflow_digest: str
    inventory_digest: str
    expires: datetime
    children: tuple
    bundle_release: str
    bundle_asset: str
    release: str
    rebuild: tuple


def _split(text):
    return tuple(text.split(',')) if text else ()


def dispatch_from_env():
    return parse_dispatch(strict_json(os.environ['DISPATCH_INPUTS'].encode(), 'dispatch inputs'))


def check_rebuild_key(version: str, key: str) -> None:
    if not (CRATE_KEY.fullmatch(key) or any(key == archive_key(version, t) for t in ARCHIVES)):
        raise ValueError(f'rebuild: {key!r} is not a rebuildable key; name a platform archive or a .crate')


def parse_dispatch(inputs):
    common = {'version', 'mode', 'commit', 'workflow_sha256', 'correlation'}
    publication = {'inventory_sha256', 'bundle', 'draft', 'expires', 'children', 'rebuild'}
    # GitHub can omit an unset optional string or send it as JSON null.
    if isinstance(inputs, dict):
        inputs = inputs.copy()
        for key in ('draft', 'rebuild'):
            if inputs.get(key) is None:
                inputs[key] = ''
    if not isinstance(inputs, dict) or not all(isinstance(v, str) for v in inputs.values()):
        raise ValueError('dispatch inputs must be an object of strings')
    unknown = inputs.keys() - common - publication
    if unknown:
        raise ValueError(f'unknown dispatch input: {min(unknown)}')
    version = inputs.get('version', '')
    if not VERSION.fullmatch(version):
        raise ValueError(f'version {version!r}: give the workspace version without the v prefix')
    mode = inputs.get('mode')
    if mode not in ('publish', 'rehearse'):
        raise ValueError('mode: specify publish or rehearse')
    def need(name, pattern, hint):
        value = inputs.get(name, '')
        if not pattern.fullmatch(value):
            raise ValueError(f'{name} {value!r}: {hint}')
        return value
    correlation = need('correlation', CORRELATION, 'give the effect hex digest and decimal fence separated by a dash')
    commit = need('commit', COMMIT, 'give the full 40-digit lowercase SHA of the checked commit')
    workflow = need('workflow_sha256', SHA256, f'give the sha256 of {WORKFLOW} at the commit')
    if mode == 'rehearse':
        if any(inputs.get(k) for k in publication):
            raise ValueError('rehearsal does not take publication inputs')
        return Dispatch(version, mode, correlation, commit, workflow, '', None, (), '', '', '', ())
    missing = publication - inputs.keys()
    if missing:
        raise ValueError(f'publication lacks input {min(missing)}')
    inventory = need('inventory_sha256', SHA256, 'give the sha256 of the sealed inventory')
    expires_text = need('expires', EXPIRY, 'give a UTC time such as 2026-12-31T18:00:00Z')
    expires = datetime.strptime(expires_text, '%Y-%m-%dT%H:%M:%SZ').replace(tzinfo=timezone.utc)
    identifier = r'[1-9][0-9]{0,19}'
    bundle = need('bundle', re.compile(f'{identifier}/{identifier}'),
                  'give <draft release id>/<inventory asset id> of the transfer bundle')
    release = inputs['draft']
    if release and not re.fullmatch(identifier, release):
        raise ValueError(f'draft {release!r}: give the positive decimal destination id')
    children = _split(inputs['children'])
    if not children:
        raise ValueError('children: list at least one child id of the inventory')
    rank = -1
    for child in children:
        if not CHILD_ID.fullmatch(child):
            raise ValueError(f'children: {child!r} is not a child id (release-draft, asset:<key>, '
                             'release-publish, image or crate:<name>@<version>)')
        kind = child.partition(':')[0]
        child_rank = KIND_RANK['release-asset' if kind == 'asset' else kind]
        if child_rank < rank:
            raise ValueError('children: use inventory order')
        rank = child_rank
    if len(set(children)) != len(children):
        raise ValueError('children: list each child once')
    if 'release-draft' not in children and not release:
        raise ValueError('draft: give the id of the release for the tag, or list release-draft: the first dispatch '
                         'of a version creates the draft and records the inventory before any other write')
    if release and 'release-draft' in children:
        raise ValueError('draft must be empty when creating the destination')
    rebuild = _split(inputs['rebuild'])
    if len(set(rebuild)) != len(rebuild):
        raise ValueError('rebuild: list each comparison key once')
    for key in rebuild:
        check_rebuild_key(version, key)
    bundle_release, bundle_asset = bundle.split('/')
    if release and release == bundle_release:
        raise ValueError('draft: the destination draft must not be the transfer bundle')
    return Dispatch(version, mode, correlation, commit, workflow, inventory, expires, children,
                    bundle_release, bundle_asset, release, rebuild)


def now():
    return datetime.now(timezone.utc)


def remaining(dispatch):
    """Seconds until the expiry: the limit a started copier runs under."""
    return (dispatch.expires - now()).total_seconds()


def check_expiry(dispatch):
    if dispatch.mode == 'publish' and now() >= dispatch.expires:
        raise Stop(f'dispatch expired at {dispatch.expires:%Y-%m-%dT%H:%M:%SZ}; no further request is authorized')


def select(inventory, dispatch, job=None):
    """Return the dispatched children in inventory order, refusing ids the inventory does not hold."""
    known = {c.id for c in inventory.children}
    unknown = [c for c in dispatch.children if c not in known]
    if unknown:
        raise Stop(f'children: {unknown[0]} is not a child of the inventory')
    if tuple(c.id for c in inventory.children if c.id in dispatch.children) != dispatch.children:
        raise Stop('children: use inventory order')
    kinds = JOBS[job] if job else KIND_RANK
    return [c for c in inventory.children if c.id in dispatch.children and c.kind in kinds]


def check_inventory_binding(inventory, dispatch, repository):
    if inventory.repository != repository:
        raise Stop(f'inventory names {inventory.repository}, not {repository}')
    if inventory.version != dispatch.version or inventory.commit != dispatch.commit:
        raise Stop(f'inventory seals {inventory.version} at {inventory.commit}, not the dispatched '
                   f'{dispatch.version} at {dispatch.commit}')
    for key in dispatch.rebuild:
        if key not in inventory.files:
            raise Stop(f'rebuild: {key} is not a file of the inventory')
    omitted = {entry.key for entry in inventory.files.values() if entry.reproducible} - set(dispatch.rebuild)
    if omitted:
        raise Stop(f'rebuild: missing required comparison for {min(omitted)}')


# Tools: the hosting provider's client and the container image copier. Tests substitute
# local stand-ins through these variables; the release workflow never sets them.


def tool(name):
    override = os.environ.get(f'RELEASE_{name.upper()}_COMMAND')
    if not override:
        return [name]
    command = json.loads(override)
    if not isinstance(command, list) or not command or not all(isinstance(a, str) for a in command):
        raise ValueError(f'RELEASE_{name.upper()}_COMMAND must be a JSON array of strings')
    return command


class ProviderError(Exception):
    def __init__(self, message, status=None):
        super().__init__(message)
        self.status = status


def gh(*args, data=None):
    result = subprocess.run([*tool('gh'), *args], input=data, capture_output=True)
    if result.returncode != 0:
        message = (result.stderr or result.stdout).decode('utf-8', 'replace').strip()
        status = re.search(r'\(HTTP (\d{3})\)', message)
        raise ProviderError(message or f'gh exited with {result.returncode}', int(status[1]) if status else None)
    return result.stdout


def gh_json(*args, data=None):
    return json.loads(gh(*args, data=data))


def paginate(endpoint):
    pages = gh_json('api', '--paginate', '--slurp', endpoint)
    return [item for page in pages for item in page]


def repository():
    value = os.environ.get('GITHUB_REPOSITORY', '')
    if not REPOSITORY.fullmatch(value):
        raise ValueError('GITHUB_REPOSITORY must name owner/repository')
    return value


def peel_tag(repo, tag):
    """Return the commit the remote tag points to, following annotated tags."""
    try:
        ref = gh_json('api', f'repos/{repo}/git/ref/tags/{quote(tag, safe="")}')
    except ProviderError as error:
        if error.status == 404:
            raise Stop(f'tag {tag} does not exist; tag the checked commit and dispatch at the tag') from error
        raise
    target = ref['object']
    for _ in range(5):
        if target['type'] == 'commit':
            return target['sha']
        if target['type'] != 'tag':
            break
        target = gh_json('api', f'repos/{repo}/git/tags/{target["sha"]}')['object']
    raise Stop(f'tag {tag} does not lead to a commit')


def workflow_digest(root, commit):
    blob = subprocess.run(['git', 'cat-file', 'blob', f'{commit}:{WORKFLOW}'], cwd=root, capture_output=True)
    if blob.returncode != 0:
        raise Stop(f'{WORKFLOW} is not readable at {commit}: {blob.stderr.decode(errors="replace").strip()}')
    return sha256(blob.stdout)


def check_dispatch(dispatch, root, repo):
    """The dispatch checks that run before any write-permitted job and again before each write."""
    check_expiry(dispatch)
    head = subprocess.run(['git', 'rev-parse', 'HEAD'], cwd=root, capture_output=True, text=True).stdout.strip()
    if head != dispatch.commit:
        raise Stop(f'checkout is at {head or "no commit"}, not the dispatched commit {dispatch.commit}')
    if dispatch.mode == 'publish':
        tagged = peel_tag(repo, f'v{dispatch.version}')
        if tagged != dispatch.commit:
            raise Stop(f'tag v{dispatch.version} points to {tagged}, not the dispatched commit {dispatch.commit}; '
                       'never move the tag: read the destinations with settle')
    digest = workflow_digest(root, dispatch.commit)
    if digest != dispatch.workflow_digest:
        raise Stop(f'{WORKFLOW} at the commit has sha256 {digest}, not the dispatched {dispatch.workflow_digest}')
    # The remote reads above take time; the clock is read once more, last.
    check_expiry(dispatch)


def check_run_context(dispatch, env=None):
    """Bind the workflow and checkout to the rehearsal branch or the publication tag."""
    env = os.environ if env is None else env
    tag_ref = f'refs/tags/v{dispatch.version}'
    if env.get('GITHUB_EVENT_NAME') != 'workflow_dispatch':
        raise Stop('publish runs only from a workflow dispatch')
    ref = env.get('GITHUB_REF', '')
    if dispatch.mode == 'rehearse':
        if ref != 'refs/heads/main' and not re.fullmatch(r'refs/heads/ci/all/.+', ref):
            raise Stop('dispatch a rehearsal on main or a ci/all/ branch, not a tag')
    elif ref != tag_ref:
        raise Stop(f'dispatch publish at {tag_ref}, not {env.get("GITHUB_REF")}')
    for name in ('GITHUB_SHA', 'GITHUB_WORKFLOW_SHA'):
        if env.get(name) != dispatch.commit:
            raise Stop(f'{name} {env.get(name)} is not the dispatched commit {dispatch.commit}')
    if not re.fullmatch(r'\d{1,20}', env.get('GITHUB_RUN_ID', '')):
        raise Stop('GITHUB_RUN_ID must name the run')
    if dispatch.mode == 'publish' and env.get('GITHUB_RUN_ATTEMPT') != '1':
        raise Stop('a publish run is never re-run: read the destinations with settle')
    expected = f'{env.get("GITHUB_REPOSITORY")}/{WORKFLOW}@{ref}'
    if env.get('GITHUB_WORKFLOW_REF') != expected:
        raise Stop(f'the running workflow is {env.get("GITHUB_WORKFLOW_REF")}, not {expected}')


# Transfer bundle


def fetch_bundle(dispatch, repo, output):
    """Fetch the bundle draft's assets by id, verify every member and write only verified files."""
    output = Path(output)
    output.mkdir(parents=True)
    try:
        bundle = gh_json('api', f'repos/{repo}/releases/{dispatch.bundle_release}')
    except ProviderError as error:
        raise Stop(f'bundle release {dispatch.bundle_release} is not readable: {error}') from error
    if str(bundle.get('id')) != dispatch.bundle_release or bundle.get('tag_name') == f'v{dispatch.version}':
        raise Stop('bundle must identify a separate transfer release, not the destination')
    if bundle.get('draft') is not True:
        raise Stop(f'bundle release {dispatch.bundle_release} is published; a transfer bundle stays an unpublished draft')
    assets = paginate(f'repos/{repo}/releases/{dispatch.bundle_release}/assets?per_page=100')
    by_id = {str(a['id']): a for a in assets}
    if len(by_id) != len(assets):
        raise Stop('bundle repeats an asset id')
    if dispatch.bundle_asset not in by_id:
        raise Stop(f'bundle asset {dispatch.bundle_asset} is not an asset of release {dispatch.bundle_release}')
    data = gh('api', '-H', 'Accept: application/octet-stream', f'repos/{repo}/releases/assets/{dispatch.bundle_asset}')
    asset = by_id[dispatch.bundle_asset]
    if (asset['name'] != INVENTORY or asset.get('state', 'uploaded') != 'uploaded' or
            asset.get('size') != len(data) or asset.get('digest') not in (None, f'sha256:{dispatch.inventory_digest}')):
        raise Stop('bundle inventory asset has the wrong name, state, length or digest')
    inventory = load_inventory(data, dispatch.inventory_digest)
    check_inventory_binding(inventory, dispatch, repo)
    select(inventory, dispatch)
    members = {}
    for asset in assets:
        if str(asset['id']) == dispatch.bundle_asset:
            continue
        name = asset['name']
        if name not in inventory.files:
            raise Stop(f'bundle member {name} is not in the inventory; do not use this bundle')
        if name in members:
            raise Stop(f'bundle holds {name} twice')
        members[name] = asset
    missing = sorted(set(inventory.files) - set(members))
    if missing:
        raise Stop(f'bundle lacks {missing[0]}; do not use this bundle')
    for name, asset in sorted(members.items()):
        entry = inventory.files[name]
        if asset.get('state', 'uploaded') != 'uploaded' or asset.get('size') != entry.length:
            raise Stop(f'bundle member {name} is incomplete or has the wrong length')
        if asset.get('digest') not in (None, f'sha256:{entry.sha256}'):
            raise Stop(f'bundle member {name} has provider digest {asset["digest"]}, not sha256:{entry.sha256}')
        content = gh('api', '-H', 'Accept: application/octet-stream', f'repos/{repo}/releases/assets/{asset["id"]}')
        if len(content) != entry.length or sha256(content) != entry.sha256:
            raise Stop(f'bundle member {name} differs from the inventory (length {len(content)}, '
                       f'sha256 {sha256(content)}); nothing is written')
        (output / name).write_bytes(content)
        print(f'Verified {name}: {entry.length} bytes, sha256 {entry.sha256}', flush=True)
    (output / INVENTORY).write_bytes(data)
    print(f'Verified inventory {inventory.digest} with {len(inventory.files)} files', flush=True)
    return inventory


# Markers and output


SECRETS = set()


def keep_secret(value):
    """Register a credential so that no line this module writes can carry it."""
    if value and len(value) >= 4:
        SECRETS.add(value)


def redact(text):
    text = str(text)
    for secret in sorted(SECRETS, key=len, reverse=True):
        text = text.replace(secret, '***')
    return text


def emit(text, stream=None):
    """The one place release output is written: redacted, then flushed."""
    print(redact(text), file=stream or sys.stdout, flush=True)


class Log:
    """Print BEGIN, START, SEND, END and FINISH lines and flush each one before going on.

    BEGIN names the run, its attempt, the inventory and the job's children, so that a reader can
    tell a complete job log from a truncated or mixed one.
    """

    def __init__(self, correlation, job, inventory, stream=None, env=None):
        env = os.environ if env is None else env
        self.correlation, self.job, self.inventory = correlation, job, inventory
        self.run, self.attempt = env.get('GITHUB_RUN_ID', '0'), env.get('GITHUB_RUN_ATTEMPT', '1')
        self.stream = stream or sys.stdout
        self.summary = env.get('GITHUB_STEP_SUMMARY')
        self.sends = {}

    def line(self, *words):
        text = ' '.join(words)
        emit(text, self.stream)
        if self.summary:
            with open(self.summary, 'a', encoding='utf-8') as out:
                print(f'- `{redact(text)}`', file=out)

    def begin(self, children):
        self.line('BEGIN', self.correlation, self.job, f'run={self.run}', f'attempt={self.attempt}',
                  f'inventory={self.inventory}', f'children={",".join(c.id for c in children) or "-"}')

    def start(self, child):
        self.line('START', self.correlation, child.id)

    def send(self, child):
        self.sends[child.id] = self.sends.get(child.id, 0) + 1
        self.line('SEND', self.correlation, child.id, str(self.sends[child.id]))

    def end(self, child, outcome, detail=''):
        if outcome not in OUTCOMES:
            raise ValueError(f'unknown outcome {outcome}')
        detail = ' '.join(redact(detail).split())[:400]
        self.line('END', self.correlation, child.id, outcome, *([detail] if detail else []))

    def finish(self, status):
        self.line('FINISH', self.correlation, self.job, status, f'run={self.run}')


def run_children(log, children, prepare, state, final_check, write):
    """Run each child: check its bytes, read the destination, mark, write, mark.

    prepare(child) returns the verified bytes; state(child, data) returns 'present', 'absent' or
    ('other', reason); write(child, data, send) stages and reads whatever it needs and then calls
    send() as the last statement before each request. send() prints and flushes the SEND line, then
    runs final_check(child), the dispatch check that ends with the clock. The lines are an account for a person;
    settlement reads the destinations.
    """
    log.begin(children)
    status = 'stopped'
    try:
        for child in children:
            data = prepare(child)
            found = state(child, data)
            if found not in ('present', 'absent'):
                raise Stop(f'{child.id}: destination holds other bytes ({found[1]}); it is never overwritten. '
                           'Settle the run and release a new version if needed')
            log.start(child)
            if found == 'present':
                log.end(child, 'already-present-identical')
                continue

            def send(child=child):
                # The log line is flushed first; the clock is read after it, immediately before the request.
                log.send(child)
                final_check(child)
            try:
                outcome, detail = write(child, data, send)
            except Stop as error:
                log.end(child, 'failed', str(error))
                raise
            except Exception as error:
                log.end(child, 'failed', f'{type(error).__name__}: {error}')
                raise Stop(redact(f'{child.id}: {error}')) from None
            log.end(child, outcome, detail)
            if outcome not in ('applied', 'already-present-identical'):
                raise Stop(redact(f'{child.id}: {outcome} {detail}; later children are not written'))
        status = 'completed'
    finally:
        log.finish(status)
