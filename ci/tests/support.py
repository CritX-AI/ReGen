# SPDX-License-Identifier: Apache-2.0
"""A small repository, sealed files, a transfer bundle and the stand-ins, for the release tests.

Fixture.pipeline runs the scripts the release workflow runs, in the workflow's job order and with
its job conditions, as separate processes against the stand-ins. Its log is what the jobs printed.
"""
from dataclasses import dataclass, field
import gzip
import hashlib
import io
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
import tarfile
import shlex
import zlib
import yaml_subset

ROOT = Path(__file__).resolve().parents[2]
CI = ROOT / 'ci'
STANDINS = Path(__file__).resolve().parent / 'standins'
# A Windows venv launcher sits between the writer and its child. The stand-ins
# use only the standard library and must interrupt the writer, not a launcher.
STANDIN_PYTHON = str(Path(sys.base_prefix) / 'python.exe') if os.name == 'nt' else sys.executable
for path in (CI, STANDINS):
    if str(path) not in sys.path:
        sys.path.insert(0, str(path))

import gh as gh_standin  # noqa: E402
import release_inventory as inv  # noqa: E402

VERSION = '1.0.0'
TAG = f'v{VERSION}'
REPO = 'example/project'
TOKEN = 'registry-credential-7f3a'
IMAGE = f'ghcr.io/critx-ai/regen:{TAG}'
SCRIPTS = ('release.py', 'release_inventory.py', 'release_assets.py', 'editor_assets.py', 'image.py', 'release-platforms.json')
FIRST = 'a' * 64 + '-1'
RESUME = 'a' * 64 + '-2'
ARCHIVES = [inv.archive_key(VERSION, t) for t in inv.ARCHIVES]


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def tar_gz(files):
    """A deterministic .tar.gz of {path: bytes}."""
    raw = io.BytesIO()
    with gzip.GzipFile(filename='', fileobj=raw, mode='wb', compresslevel=0, mtime=0) as zipped, \
            tarfile.open(fileobj=zipped, mode='w', format=tarfile.PAX_FORMAT) as archive:
        for name, content in files.items():
            info = tarfile.TarInfo(name)
            info.size, info.mode, info.mtime = len(content), 0o644, 0
            archive.addfile(info, io.BytesIO(content))
    return raw.getvalue()


def plain_tar(files):
    raw = io.BytesIO()
    with tarfile.open(fileobj=raw, mode='w', format=tarfile.PAX_FORMAT) as archive:
        for name, content in files.items():
            info = tarfile.TarInfo(name)
            info.size, info.mode, info.mtime = len(content), 0o644, 0
            archive.addfile(info, io.BytesIO(content))
    return raw.getvalue()


def oci_layout(salt=b'layer', tag=TAG):
    """An OCI image layout archive with one image manifest; returns (bytes, manifest digest)."""
    layer_tar = plain_tar({'hello.txt': salt})
    # Build the RFC 1952 gzip wrapper with fixed header bytes (XFL=4, OS=255) so fixture digests
    # are identical across host zlib implementations (gzip.compress(..., mtime=0) delegates to
    # zlib wbits=31, whose OS byte varies by platform, e.g. 0x13 on macOS vs 0xff on Linux).
    layer = (b'\x1f\x8b\x08\x00\x00\x00\x00\x00\x04\xff' +
             zlib.compress(layer_tar, level=0, wbits=-15) +
             struct.pack('<LL', zlib.crc32(layer_tar) & 0xffffffff, len(layer_tar) & 0xffffffff))
    config = json.dumps({'architecture': 'amd64', 'os': 'linux', 'config': {},
                         'rootfs': {'type': 'layers', 'diff_ids': ['sha256:' + sha256(layer_tar)]}}).encode()
    manifest = json.dumps({
        'schemaVersion': 2, 'mediaType': 'application/vnd.oci.image.manifest.v1+json',
        'config': {'mediaType': 'application/vnd.oci.image.config.v1+json', 'digest': 'sha256:' + sha256(config),
                   'size': len(config)},
        'layers': [{'mediaType': 'application/vnd.oci.image.layer.v1.tar+gzip', 'digest': 'sha256:' + sha256(layer),
                    'size': len(layer)}]}).encode()
    index = json.dumps({'schemaVersion': 2, 'mediaType': 'application/vnd.oci.image.index.v1+json', 'manifests': [
        {'mediaType': 'application/vnd.oci.image.manifest.v1+json', 'digest': 'sha256:' + sha256(manifest),
         'size': len(manifest), 'annotations': {'org.opencontainers.image.ref.name': tag}}]}).encode()
    files = {'oci-layout': b'{"imageLayoutVersion":"1.0.0"}', 'index.json': index}
    for blob in (config, layer, manifest):
        files[f'blobs/sha256/{sha256(blob)}'] = blob
    return plain_tar(files), 'sha256:' + sha256(manifest)


CRATES_IO = 'registry+https://github.com/rust-lang/crates.io-index'


def crate_archive(name, version, commit, path, deps=(), extra=b'', locked=None):
    """A crate archive; locked maps each dependency name to the checksum its packaged lock names."""
    label = f'{name}-{version}'
    lock = f'version = 4\n\n[[package]]\nname = "{name}"\nversion = "{version}"\n'
    if deps:
        lock += 'dependencies = [' + ', '.join(f'"{dep}"' for dep in deps) + ']\n'
    for dep, checksum in (locked or {}).items():
        lock += f'\n[[package]]\nname = "{dep}"\nversion = "{version}"\nsource = "{CRATES_IO}"\nchecksum = "{checksum}"\n'
    manifest = (f'[package]\nedition = "2024"\nname = "{name}"\nversion = "{version}"\n'
                f'description = "Fixture crate"\nlicense = "Apache-2.0"\ninclude = ["src"]\n')
    for dep in deps:
        manifest += f'\n[dependencies.{dep}]\nversion = "={version}"\n'
    vcs = json.dumps({'git': {'sha1': commit}, 'path_in_vcs': path}).encode()
    return tar_gz({f'{label}/Cargo.toml': manifest.encode(), f'{label}/Cargo.toml.orig': b'[package]\n',
                   f'{label}/Cargo.lock': lock.encode(), f'{label}/src/lib.rs': b'pub fn value() -> u8 { 1 }\n' + extra,
                   f'{label}/.cargo_vcs_info.json': vcs})


def inventory_bytes(files, children, commit, reproducible=()):
    document = {'format': inv.FORMAT, 'repository': REPO, 'version': VERSION, 'commit': commit,
                'files': [{'key': k, 'length': len(v), 'sha256': sha256(v), **({'reproducible': True} if k in reproducible else {})}
                          for k, v in files.items()],
                'children': children}
    return (json.dumps(document, indent=1) + '\n').encode()


def release_children(assets):
    return ([{'id': 'release-draft', 'kind': 'release-draft', 'tag': TAG, 'title': TAG, 'notes': f'Project {VERSION}'}] +
            [{'id': f'asset:{name}', 'kind': 'release-asset', 'file': name} for name in assets] +
            [{'id': 'release-publish', 'kind': 'release-publish'}])


def git(root, *args):
    env = dict(os.environ, GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM='1', GIT_AUTHOR_NAME='Fixture',
               GIT_AUTHOR_EMAIL='fixture@example.invalid', GIT_COMMITTER_NAME='Fixture',
               GIT_COMMITTER_EMAIL='fixture@example.invalid', GIT_AUTHOR_DATE='2026-01-01T00:00:00Z',
               GIT_COMMITTER_DATE='2026-01-01T00:00:00Z')
    return subprocess.run(['git', *args], cwd=root, env=env, check=True, capture_output=True, text=True).stdout.strip()


MARKER = re.compile(r'^(?:[^\t]*\t){0,2}(?:\S+Z )?(BEGIN|START|SEND|END|FINISH) (\S+) (\S+)(?: (\S+))?(?: (.*))?$')


def read_markers(lines, correlation):
    """(kind, job or child, first word, rest) for every marker line of this correlation: the account a person reads."""
    markers = []
    for line in lines:
        found = MARKER.search(line.rstrip('\r\n'))
        if found and found[2] == correlation:
            markers.append((found[1], found[3], found[4], (found[5] or '').strip()))
    return markers


@dataclass
class Run:
    codes: dict = field(default_factory=dict)
    log: str = ''
    outputs: dict = field(default_factory=dict)
    journal: Path = None
    run_id: str = '0'

    def events(self):
        import journal
        return journal.read(str(self.journal)) if self.journal else []

    def markers(self, correlation=FIRST):
        return read_markers(self.log.splitlines(), correlation)

    def marked(self, kind, correlation=FIRST):
        return [m[1] for m in self.markers(correlation) if m[0] == kind]


class Fixture:
    """A repository with two crates at one commit, its sealed release files and the stand-ins' state."""

    def __init__(self, tmp, assets_only=False, crates_held=False, contract=False):
        self.tmp = Path(tmp).resolve()
        self.root = self.tmp / 'repo'
        (self.root / 'ci').mkdir(parents=True)
        for script in SCRIPTS:
            shutil.copyfile(CI / script, self.root / 'ci' / script)
        if crates_held:
            # Exercise a held release without changing the publisher's ordinary path.
            path = self.root / 'ci' / 'release.py'
            text = path.read_text(encoding='utf-8')
            path.write_text(text.replace('\nCRATES_HELD = False\n', '\nCRATES_HELD = True\n'), encoding='utf-8', newline='\n')
        (self.root / '.github/workflows').mkdir(parents=True)
        shutil.copyfile(Path(__file__).with_name('contract') / 'workflow.yml', self.root / inv.WORKFLOW)
        (self.root / 'Cargo.toml').write_text(
            f'[workspace]\nmembers = ["a", "b"]\n[workspace.package]\nversion = "{VERSION}"\n', newline='\n')
        for path, name, deps in (('a', 'regen-a', ''), ('b', 'regen-b', '[dependencies]\nregen-a = { path = "../a", version = "=1.0.0" }\n')):
            (self.root / path / 'src').mkdir(parents=True)
            (self.root / path / 'src/lib.rs').write_text('pub fn value() -> u8 { 1 }\n', newline='\n')
            (self.root / path / 'Cargo.toml').write_text(
                f'[package]\nname = "{name}"\nversion.workspace = true\ninclude = ["src"]\n{deps}', newline='\n')
        (self.root / 'Cargo.lock').write_text('version = 4\n\n[[package]]\nname = "regen-a"\nversion = "1.0.0"\n\n'
                                              '[[package]]\nname = "regen-b"\nversion = "1.0.0"\n'
                                              'dependencies = ["regen-a"]\n', newline='\n')
        git(self.root, 'init', '-q', '-b', 'main')
        # The shared dispatch fixture pins the workflow and package tree, not the Python test harness.
        git(self.root, '-c', 'core.autocrlf=input', 'add', *(['.github', 'Cargo.toml', 'Cargo.lock', 'a', 'b']
                                                            if contract else ['.']))
        git(self.root, 'commit', '-q', '-m', 'Fixture')
        self.commit = git(self.root, 'rev-parse', 'HEAD')
        self.workflow_digest = sha256((self.root / inv.WORKFLOW).read_bytes())
        self.gh_root = self.tmp / 'gh'
        self.oci_root = self.tmp / 'oci'
        self.oci_root.mkdir()
        state = gh_standin.State(self.gh_root)
        state.data['repository'] = REPO
        state.set_tag(TAG, self.commit)
        state.save()
        self.files = self.sealed_files(assets_only)
        self.runs = 0
        self.registry = None

    def sealed_files(self, assets_only):
        files = {}
        if assets_only:
            files['one.tar.gz'] = b'first archive'
            files['two.zip'] = b'second archive'
        else:
            for name in ARCHIVES:
                files[name] = f'archive {name}'.encode()
        files['SHA256SUMS'] = ''.join(f'{sha256(v)}  {k}\n' for k, v in sorted(files.items())).encode()
        if assets_only:
            return files
        self.layout, self.manifest_digest = oci_layout()
        files[f'regen-{VERSION}-image.oci.tar'] = self.layout
        files['regen-a-1.0.0.crate'] = crate_archive('regen-a', VERSION, self.commit, 'a')
        files['regen-b-1.0.0.crate'] = crate_archive('regen-b', VERSION, self.commit, 'b', deps=['regen-a'],
                                                     locked={'regen-a': sha256(files['regen-a-1.0.0.crate'])})
        return files

    def children(self, files=None):
        files = files or self.files
        assets = [k for k in self.files if k.endswith(('.tar.gz', '.zip'))] + ['SHA256SUMS']
        children = release_children(assets)
        if f'regen-{VERSION}-image.oci.tar' in self.files:
            children.append({'id': 'image', 'kind': 'image', 'file': f'regen-{VERSION}-image.oci.tar',
                             'reference': IMAGE, 'manifest_digest': self.manifest_digest})
            for name in ('regen-a', 'regen-b'):
                key = f'{name}-{VERSION}.crate'
                children.append({'id': f'crate:{name}@{VERSION}', 'kind': 'crate', 'file': key, 'name': name,
                                 'version': VERSION, 'cksum': sha256(files[key])})
        return children

    def recorded_body(self, inventory):
        """The notes of a draft that records this inventory, as the first dispatch of the version writes them."""
        import release_assets
        return release_assets.sealed_fields(inv.load_inventory(inventory))['body']

    def recorded_draft(self, inventory, draft=True):
        """The release a first dispatch of the version would have created for this inventory; returns its id."""
        state = self.state
        body = self.recorded_body(inventory)
        for release in state.data['releases'].values():
            if (release['tag_name'], release['body']) == (TAG, body):
                return release['id']
        release = state.add_release(TAG, TAG, body, draft=draft)
        state.save()
        return release

    @property
    def state(self):
        return gh_standin.State(self.gh_root)

    def bundle(self, inventory, files=None, extra=None):
        """Upload a transfer bundle draft; returns '<release id>/<inventory asset id>'."""
        state = self.state
        release_id = state.add_release('transfer-bundle', 'Transfer bundle', '', draft=True)
        asset = state.add_asset(release_id, 'inventory.json', inventory)
        for name, content in {**(files if files is not None else self.files), **(extra or {})}.items():
            state.add_asset(release_id, name, content)
        state.save()
        return f'{release_id}/{asset}'

    def env(self, inventory, bundle, children, correlation=FIRST, release='', expires='2099-01-01T00:00:00Z',
            rebuild='', registry=None, **extra):
        base = {k: v for k, v in os.environ.items()
                if not k.startswith(('GITHUB_', 'DISPATCH_', 'RELEASE_', 'CARGO_', 'CRATES_', 'STANDIN_'))}
        base.update(
            GITHUB_EVENT_NAME='workflow_dispatch', GITHUB_REF=f'refs/tags/{TAG}', GITHUB_SHA=self.commit,
            GITHUB_WORKFLOW_SHA=self.commit, GITHUB_WORKFLOW_REF=f'{REPO}/{inv.WORKFLOW}@refs/tags/{TAG}',
            GITHUB_REPOSITORY=REPO, GITHUB_RUN_ID='4200', GITHUB_RUN_ATTEMPT='1', VERSION=VERSION, MODE='publish',
            DISPATCH_INPUTS=json.dumps(dict(version=VERSION, mode='publish', correlation=correlation, commit=self.commit,
                                            workflow_sha256=self.workflow_digest, inventory_sha256=sha256(inventory),
                                            expires=expires, children=','.join(children), bundle=bundle,
                                            draft=str(release), rebuild=rebuild)),
            RELEASE_GH_COMMAND=json.dumps([STANDIN_PYTHON, '-B', str(STANDINS / 'gh.py')]), STANDIN_GH_STATE=str(self.gh_root),
            RELEASE_SKOPEO_COMMAND=json.dumps([STANDIN_PYTHON, '-B', str(STANDINS / 'skopeo.py')]),
            STANDIN_OCI_ROOT=str(self.oci_root), CARGO_REGISTRY_TOKEN=TOKEN, CRATES_IO_OWNER='owner',
            PYTHONDONTWRITEBYTECODE='1')
        if registry:
            base['RELEASE_REGISTRY_URL'] = registry.url
            self.registry = registry
        base.update(extra)
        return base

    def pipeline(self, env, rebuilt=None, results=None, registry=None):
        """Run the publish jobs as the workflow chains them; stop where the workflow would skip.

        As in the workflow, the bundle job's verified files are an artifact: every later job gets its
        own fresh copy and verifies it again. Each job's output goes to a file that the stand-ins read
        when a request arrives, so the shared journal shows which marker was flushed before it.
        """
        self.runs += 1
        work = self.tmp / f'run-{self.runs}'
        work.mkdir()
        artifact = work / 'artifact-sealed'
        journal = work / 'journal.jsonl'
        run = Run(journal=journal)
        env = {**env, 'GITHUB_RUN_ID': str(4200 + self.runs), 'STANDIN_JOURNAL': str(journal)}
        run.run_id = env['GITHUB_RUN_ID']
        registry = registry or self.registry

        def handoff(name):
            copy = work / name / 'sealed'
            shutil.copytree(artifact, copy)
            return copy

        def job(name, *args, extra=None):
            output, log = work / f'{name}.output', work / f'{name}.log'
            if registry is not None:
                registry.journal, registry.observe = str(journal), str(log)
            with log.open('w') as out:
                result = subprocess.run([sys.executable, '-B', *map(str, args)], cwd=self.root, stdout=out,
                                        stderr=subprocess.STDOUT, text=True,
                                        env={**env, 'GITHUB_OUTPUT': str(output), 'STANDIN_OBSERVE': str(log),
                                             **(extra or {})})
            run.log += f'## {name}\n{log.read_text()}'
            run.codes[name] = result.returncode
            if output.exists():
                run.outputs.update(line.split('=', 1) for line in output.read_text().splitlines())
            return result.returncode == 0

        if not job('gate', 'ci/release.py', 'gate'):
            return run
        if not job('bundle', 'ci/release.py', 'fetch-bundle', artifact):
            return run
        target = Path(rebuilt) if rebuilt else work / 'rebuilt'
        # Windows can resolve bare bash to the WSL launcher. Run the same
        # Git for Windows shell as the workflow, even without WSL installed.
        bash = Path(git(self.root, '--exec-path')).parents[2] / 'bin/bash.exe' if os.name == 'nt' else 'bash'
        interpreters = {'python': sys.executable}
        shell_setup = ''.join(f'{name}() {{ {shlex.quote(Path(path).as_posix())} "$@"; }}\n'
                              for name, path in interpreters.items())
        jobs = yaml_subset.load((ROOT / inv.WORKFLOW).read_text('utf-8'))['jobs']
        statuses = {}
        for kind, job_id, label, producers in (
                ('archives', 'archives', 'Compare this archive', [r['target'] for r in json.loads(run.outputs['platforms'])]),
                ('crates', 'rehearse', 'Compare the rebuilt crates', ['crates'] if run.outputs['rebuild_crates'] == 'true' else [])):
            steps = [s for s in jobs[job_id]['steps'] if s.get('name') == label]
            legs = []
            for producer in producers:
                status = (results or {}).get(producer, (results or {}).get(kind, 'skipped'))
                if status == 'success':
                    leg = handoff(f'rebuild-{producer}').parent
                    shutil.copytree(self.root / 'ci', leg / 'ci')
                    directory = 'dist' if kind == 'archives' else 'crate-archives'
                    if (target / directory).exists():
                        shutil.copytree(target / directory, leg / directory)
                    for step in steps:
                        assert step['if'] == "inputs.mode == 'publish'"
                        result = subprocess.run([bash, '-e', '-o', 'pipefail', '-c', shell_setup + step['run']],
                                                cwd=leg, env={**env, 'TARGET': producer}, capture_output=True, text=True)
                        run.log += f'## {producer}\n{result.stdout}{result.stderr}'
                        if result.returncode:
                            status = 'failure'
                            break
                legs.append(status)
            statuses[job_id] = next((s for s in legs if s != 'success'), 'success' if legs else 'skipped')
        step, = jobs['compare']['steps']
        bindings = {f'${{{{ needs.{k}.result }}}}': v for k, v in statuses.items()}
        bindings.update({f'${{{{ needs.gate.outputs.{k} }}}}': v for k, v in run.outputs.items()})
        comparison = subprocess.run([bash, '-e', '-o', 'pipefail', '-c', step['run']],
                                    env={**env, **{k: bindings[v] for k, v in step['env'].items()}},
                                    stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        run.log += f'## compare\n{comparison.stdout}'
        run.codes['compare'] = comparison.returncode
        if run.codes['compare']:
            return run
        if not job('preflight', 'ci/release.py', 'preflight', handoff('preflight')):
            return run
        if run.outputs.get('assets') == 'true' and not job('assets', 'ci/release.py', 'publish-assets', handoff('assets')):
            return run
        if run.outputs.get('image') == 'true':
            sealed = handoff('image')
            skopeo = json.loads(env['RELEASE_SKOPEO_COMMAND'])
            login = subprocess.run([*skopeo, 'login', 'ghcr.io', '--username', 'actor', '--password-stdin'],
                                   input='token', text=True, env=env, capture_output=True)
            if login.returncode or not job('image', 'ci/image.py', 'push', sealed):
                return run
            # The workflow's anonymous pull of the pinned reference, read here through the copier.
            pinned = subprocess.run([sys.executable, '-B', 'ci/image.py', 'pinned', sealed], cwd=self.root, env=env,
                                    capture_output=True, text=True).stdout.strip()
            pull = subprocess.run([*skopeo, 'inspect', '--raw', f'docker://{pinned}'], env=env, capture_output=True)
            run.codes['anonymous pull'] = pull.returncode
            if pull.returncode:
                return run
        if run.outputs.get('crates') == 'true':
            job('crates', 'ci/release.py', 'publish-crates', handoff('crates'))
        return run

    def settle(self, env, run, children=None, release='', of_run=None):
        inventory = self.tmp / f'run-{of_run or self.runs}' / 'artifact-sealed' / inv.INVENTORY
        args = [sys.executable, '-B', 'ci/release.py', 'settle', str(inventory),
                '--children', children if children is not None else json.loads(env['DISPATCH_INPUTS'])['children'],
                *(['--release', str(release)] if release else [])]
        result = subprocess.run(args, cwd=self.root, capture_output=True, text=True, env=env)
        if result.returncode:
            raise AssertionError(result.stdout + result.stderr)
        table = result.stdout.split('child\tverdict\treason\n', 1)[1].split('\n\n', 1)[0]
        rows = [line.split('\t') for line in table.splitlines() if line]
        return {row[0]: row[1] for row in rows}, result.stdout

    def oci_journal(self):
        path = self.oci_root / 'journal.jsonl'
        return [json.loads(line) for line in path.read_text().splitlines()] if path.exists() else []

    def provider_writes(self):
        return [w for w in self.state.writes() if w['op'] != 'failed']
