# SPDX-License-Identifier: Apache-2.0
"""The publication plan, the rehearsal, sealing by hand and the dispatch inputs."""
import contextlib
from datetime import datetime, timedelta, timezone
import io
import json
import os
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest.mock import patch
import zipfile

import support
import dist
import editor_assets
import release
import release_assets
from support import inv


class Plan(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(self.enterContext(tempfile.TemporaryDirectory()))

    def test_tree_order(self):
        ws = release.manifest(release.ROOT)['workspace']
        crates = release.plan(release.ROOT, ws['package']['version'])
        names = [c.name for c in crates]
        self.assertEqual(names[-1], 'regen-cli')
        self.assertEqual(len(names), 18)
        self.assertTrue({'regen-host', 'regen-db'} <= set(names))
        members = [release.manifest(release.ROOT / p)['package'] for p in ws['members']]
        expected = {m['name'] for m in members if m.get('publish') is not False}
        packages = (release.manifest(m.parent)["package"] for m in (release.ROOT / 'vendor').rglob('Cargo.toml'))
        vendors = {pkg["name"]: pkg for pkg in packages}
        self.assertEqual(len(vendors), 11)
        self.assertTrue(all(n.startswith('regen-vendor-') for n in vendors))
        local = {name for name, pkg in vendors.items() if pkg.get("publish") is False}
        self.assertEqual(local, {"regen-vendor-image", "regen-vendor-zune-jpeg"})
        self.assertTrue(all(pkg.get("include") for pkg in vendors.values()))
        self.assertEqual(set(names), expected | (vendors.keys() - local))
        for i, crate in enumerate(crates):
            self.assertLessEqual(crate.dependencies, set(names[:i]))

    def fixture(self, extra='', name='regen-b'):
        (self.tmp / 'Cargo.toml').write_text('[workspace]\nmembers=["a","b"]\n[workspace.package]\nversion="1.0.0"\n')
        for path, crate, deps in [('a', 'regen-a', extra), ('b', name, '')]:
            root = self.tmp / path
            root.mkdir(exist_ok=True)
            (root / 'Cargo.toml').write_text(f'[package]\nname="{crate}"\nversion.workspace=true\ninclude=["src"]\n{deps}')

    def test_dependency_forms(self):
        for section in ['dependencies', 'build-dependencies', 'dev-dependencies', 'target.\'cfg(unix)\'.build-dependencies']:
            with self.subTest(section=section):
                self.fixture(f'[{section}]\nrenamed={{package="regen-b", version="=1.0.0", path="../b"}}')
                self.assertEqual([c.name for c in release.plan(self.tmp, '1.0.0')], ['regen-b', 'regen-a'])

    def test_refuses_cycles_and_unversioned_dev_paths(self):
        self.fixture('[build-dependencies]\nregen-b="1"')
        with (self.tmp / 'b/Cargo.toml').open('a') as f:
            f.write('[dev-dependencies]\nregen-a="1"')
        with self.assertRaisesRegex(ValueError, 'cycle.*regen-a.*regen-b'):
            release.plan(self.tmp, '1.0.0')
        self.fixture('[dev-dependencies]\nregen-b={path="../b"}')
        with self.assertRaisesRegex(ValueError, 'regen-a.*regen-b.*version'):
            release.plan(self.tmp, '1.0.0')

    def test_refuses_wrong_name_version_or_tag(self):
        self.fixture(name='regent')
        with self.assertRaisesRegex(ValueError, 'regent'):
            release.plan(self.tmp, '1.0.0')
        with self.assertRaisesRegex(ValueError, 'workspace version'):
            release.plan(self.tmp, '2.0.0')
        for ref, tagged in [('refs/heads/main', 'dispatch'), ('refs/tags/v1.0.0', 'other')]:
            with self.subTest(ref=ref), patch.dict(os.environ, GITHUB_REF=ref, GITHUB_SHA='dispatch'), \
                    patch.object(release.subprocess, 'check_output', side_effect=['dispatch', tagged]), \
                    self.assertRaisesRegex(ValueError, 'dispatch at the tag v1.0.0'):
                release.check_commit('1.0.0', True)

    def git(self, *args, cwd=None):
        release.subprocess.run(['git', '-c', 'user.name=t', '-c', 'user.email=t@example.invalid', *args],
                               cwd=cwd or self.tmp, check=True, stdout=release.subprocess.DEVNULL,
                               stderr=release.subprocess.DEVNULL, stdin=release.subprocess.DEVNULL)

    def fork(self, where, version, code, notes='notes\n', extra=None):
        """A fork that packages src/ and its manifest; NOTES.md is tracked but not packaged."""
        root = self.tmp / where
        if root.exists():
            release.shutil.rmtree(root)
        (root / 'src').mkdir(parents=True)
        (root / 'Cargo.toml').write_text(f'[package]\nname="regen-vendor-fork"\nversion="{version}"\nedition="2021"\n'
                                         'include=["src", "Cargo.toml"]\n')
        (root / 'src/lib.rs').write_text(code)
        (root / 'NOTES.md').write_text(notes)
        if extra:
            (root / 'src/extra.rs').write_text(extra)
        return release.Crate('regen-vendor-fork', version, root, ['src', 'Cargo.toml'], True, set())

    def release(self, version):
        (self.tmp / 'CHANGELOG.md').write_text(''.join(f'## {v}\n\n' for v in self.released + [version]))
        self.git('add', '-A')
        self.git('commit', '-q', '-m', version)
        self.git('tag', f'v{version}')
        self.released.append(version)

    def check(self, crates, version):
        (self.tmp / 'CHANGELOG.md').write_text(''.join(f'## {v}\n\n' for v in self.released + [version]))
        return release.check_forks(self.tmp, crates, version, self.tmp / '.work')

    def history(self):
        self.released = []
        self.git('init', '-q')
        (self.tmp / '.gitignore').write_text('.work/\n')
        crate = self.fork('vendor/x/fork', '1.0.0-regen.1', 'pub fn one() {}\n')
        self.release('1.0.0')
        return crate

    def test_released_fork_inside_workspace_output(self):
        (self.tmp / 'Cargo.toml').write_text('[workspace]\nexclude = ["vendor/x"]\n')
        crate = self.history()
        work = self.tmp / 'crate-archives/evidence'
        _, rows = release.check_forks(self.tmp, [crate], '1.0.1', work)
        self.assertEqual(rows, [(crate, ['v1.0.0'], [])])

    def test_a_released_fork_version_keeps_its_packaged_files(self):
        self.history()
        refused = 'released with other packaged files.*regen-vendor-fork 1.0.0-regen.1 .released in v1.0.0'
        with self.assertRaisesRegex(ValueError, refused):
            self.check([self.fork('vendor/x/fork', '1.0.0-regen.1', 'pub fn two() {}\n')], '1.0.1')
        # A tracked file outside the package may change at the released version.
        _, rows = self.check([self.fork('vendor/x/fork', '1.0.0-regen.1', 'pub fn one() {}\n', 'changed\n')], '1.0.1')
        self.assertEqual(rows[0][1:], (['v1.0.0'], []))
        # A file added inside the package changes the package.
        with self.assertRaisesRegex(ValueError, refused):
            self.check([self.fork('vendor/x/fork', '1.0.0-regen.1', 'pub fn one() {}\n', extra='\n')], '1.0.1')
        _, rows = self.check([self.fork('vendor/x/fork', '1.0.0-regen.2', 'pub fn two() {}\n')], '1.0.1')
        self.assertEqual(rows[0][1:], ([], []))

    def test_an_older_version_is_not_reused_with_other_files(self):
        self.history()
        self.fork('vendor/x/fork', '1.0.0-regen.2', 'pub fn two() {}\n')
        self.release('1.0.1')
        with self.assertRaisesRegex(ValueError, r'1\.0\.0-regen\.1 \(released in v1\.0\.0\)'):
            self.check([self.fork('vendor/x/fork', '1.0.0-regen.1', 'pub fn three() {}\n')], '1.0.2')
        _, rows = self.check([self.fork('vendor/x/fork', '1.0.0-regen.1', 'pub fn one() {}\n')], '1.0.2')
        self.assertEqual(rows[0][1:], (['v1.0.0'], []))

    def test_a_fork_is_found_by_package_name_when_moved_added_or_removed(self):
        self.history()
        moved = self.tmp / 'vendor/x/fork'
        release.shutil.rmtree(moved)
        _, rows = self.check([self.fork('vendor/y/renamed', '1.0.0-regen.1', 'pub fn one() {}\n')], '1.0.1')
        self.assertEqual(rows[0][1:], (['v1.0.0'], []))
        with self.assertRaisesRegex(ValueError, 'released in v1.0.0'):
            self.check([self.fork('vendor/y/renamed', '1.0.0-regen.1', 'pub fn two() {}\n')], '1.0.1')
        # Removed in 1.0.1: nothing to compare; brought back with the 1.0.0 version and other files: refused.
        release.shutil.rmtree(self.tmp / 'vendor')
        self.release('1.0.1')
        self.assertEqual(self.check([], '1.0.2')[1], [])
        with self.assertRaisesRegex(ValueError, 'released in v1.0.0'):
            self.check([self.fork('vendor/z/again', '1.0.0-regen.1', 'pub fn two() {}\n')], '1.0.2')
        # A package no release carried is new.
        added = release.Crate('regen-vendor-other', '0.1.0-regen.1', self.tmp / 'vendor/z/again', [], True, set())
        (added.path / 'Cargo.toml').write_text('[package]\nname="regen-vendor-other"\nversion="0.1.0-regen.1"\n'
                                               'edition="2021"\ninclude=["src", "Cargo.toml"]\n[workspace]\n')
        self.assertEqual(self.check([added], '1.0.2')[1][0][1:], ([], []))

    def test_the_release_history_must_be_complete(self):
        self.history()
        with self.assertRaisesRegex(ValueError, 'full clone'):
            shallow = self.tmp / '.work' / 'shallow'
            self.git('clone', '-q', '--depth', '1', '--no-local', self.tmp.as_uri(), str(shallow))
            release.check_forks(shallow, [], '1.0.1', self.tmp / '.work' / 'list')
        self.git('tag', '-d', 'v1.0.0')
        with self.assertRaisesRegex(ValueError, 'v1.0.0 named in CHANGELOG.md are missing'):
            self.check([], '1.0.1')

    def test_archive_refuses_undeclared_or_oversize_file(self):
        self.fixture()
        crate = release.plan(self.tmp, '1.0.0')[0]
        archive = self.tmp / 'archive.crate'
        for name, size, limit, reason in [('secret', 10, 1000, 'outside'), ('Cargo.lock', 2000, 1000, 'size limit')]:
            with tarfile.open(archive, 'w:gz') as out:
                entry = tarfile.TarInfo(f'{crate.label}/{name}')
                entry.size = size
                out.addfile(entry, io.BytesIO(bytes(size)))
            with patch.object(release, 'LIMIT', limit), self.assertRaisesRegex(ValueError, reason):
                release.inspect_archive(crate, archive, self.tmp)

    def test_packaged_interop_table_requires_its_own_grant(self):
        root = release.ROOT / 'crates/regen-formats'
        crate = release.Crate('regen-formats', '2.2.0', root, ['contracts', 'NOTICE'], False, set())
        table = 'contracts/foundation-shapes.json'
        originals = {name: (root / name).read_bytes() for name in (table, 'NOTICE')}
        archive = self.tmp / 'formats.crate'
        for changed in [None, table, 'NOTICE']:
            with tarfile.open(archive, 'w:gz') as out:
                for name, body in originals.items():
                    if changed == name:
                        body = body.replace(b'"records"', b'"changed"') if name == table else b'Apache-2.0'
                    entry = tarfile.TarInfo(f'{crate.label}/{name}')
                    entry.size = len(body)
                    out.addfile(entry, io.BytesIO(body))
            if changed is None:
                release.inspect_archive(crate, archive, self.tmp / 'admitted')
            else:
                with self.subTest(changed=changed), self.assertRaisesRegex(ValueError, 'grant notice'):
                    release.inspect_archive(crate, archive, self.tmp / 'refused')

    def test_the_overlay_holds_crates_io_lines_verbatim_and_sealed_crates_in_index_form(self):
        import release_seal
        sha = support.sha256(b'bytes')
        line = '{"name":"dep","vers":"1.0.0","deps":[],"cksum":"' + sha + '","features":{},"yanked":false}'
        registry = self.tmp / 'home/registry'
        cache = registry / 'index/index.crates.io-test/.cache/3/d'
        cache.mkdir(parents=True)
        (cache / 'dep').write_bytes(b'\x03\x02\x00\x00\x00etag: "x"\x001.0.0\x00' + line.encode() + b'\x00')
        self.assertEqual(release.cached_index_lines(cache / 'dep'), [line])
        overlay = self.tmp / 'overlay'
        overlay.mkdir()
        archive = support.crate_archive('regen-a', '1.0.0', 'a' * 40, 'a')
        release.overlay_add(overlay, archive)
        entry = json.loads((overlay / 'index/re/ge/regen-a').read_text())
        self.assertEqual((entry['name'], entry['vers'], entry['cksum']), ('regen-a', '1.0.0', support.sha256(archive)))
        self.assertEqual((overlay / 'regen-a-1.0.0.crate').read_bytes(), archive)
        archives = registry / 'cache/index.crates.io-test'
        archives.mkdir(parents=True)
        path = archives / 'dep-1.0.0.crate'
        path.write_bytes(b'bytes')
        locked = {('dep', '1.0.0'): sha}
        receipt = {'fetched': []}
        release_seal.populate(registry.parent, overlay, locked, receipt)
        self.assertEqual((overlay / 'index/3/d/dep').read_bytes(), (line + '\n').encode())
        self.assertEqual(receipt['fetched'], [dict(name='dep', version='1.0.0', sha256=sha,
                                                  index_line_sha256=support.sha256(line.encode()))])
        path.write_bytes(b'other')
        with self.assertRaisesRegex(ValueError, 'must agree'):
            release_seal.populate(registry.parent, overlay, locked, receipt)
        (registry / 'cache/other').mkdir()
        with self.assertRaises(ValueError):
            release_seal.populate(registry.parent, overlay, locked, receipt)


class Sealing(unittest.TestCase):
    def editor_packages(self):
        packages = Path(self.enterContext(tempfile.TemporaryDirectory()))
        (packages / editor_assets.VSIX).write_bytes(b'editor')
        (packages / editor_assets.CHROMIUM).write_bytes(b'chromium')
        unsigned = packages / editor_assets.UNSIGNED
        signed = packages / 'owner-return.xpi'
        for path in (unsigned, signed):
            with zipfile.ZipFile(path, 'w') as bundle:
                bundle.writestr('manifest.json', b'{"version":"2.2.0"}')
                if path == signed:
                    bundle.writestr('META-INF/signature', b'return')
        self.enterContext(patch.object(editor_assets, 'build', return_value=packages))
        self.enterContext(patch.object(editor_assets, 'UNSIGNED_SHA256', dist.digest(unsigned)))
        self.enterContext(patch.object(editor_assets, 'XPI_SHA256', dist.digest(signed)))
        return signed

    def test_only_linux_seal_takes_a_signed_file_outside_the_seal(self):
        directory = Path(self.enterContext(tempfile.TemporaryDirectory()))
        inside = directory / 'sealed' / 'signed.xpi'
        inside.parent.mkdir()
        inside.write_bytes(b'old seal')
        for target, path in [(dist.LINUX, None), (dist.LINUX, inside), (dist.MACOS, inside)]:
            with self.subTest(target=target, path=path), self.assertRaisesRegex(ValueError, '--signed-xpi'):
                dist.seal(target, 'a' * 40, directory, path)
            self.assertFalse((directory / target).exists())

    def test_native_seals_collect_only_installed_archives_from_the_requested_commit(self):
        import image
        import native_ci
        fixture = support.Fixture(self.enterContext(tempfile.TemporaryDirectory()))
        directory = fixture.tmp / 'collection'
        signed = self.editor_packages()
        installed = []

        def build(target, config, work):
            binary = work / dist.names(target)[2]
            binary.write_bytes(target.encode())
            return binary

        def package(target, binary, output, config):
            key = dist.names(target)[1]
            (output / key).write_bytes(binary.read_bytes())
            (output / 'SHA256SUMS').write_bytes(f'{dist.digest(output / key)}  {key}\n'.encode())

        def install(target, output):
            self.assertEqual((output / dist.names(target)[1]).read_bytes(), target.encode())
            installed.append(target)

        def seal_crates(version, sealed):
            (sealed / 'evidence').mkdir(parents=True)
            (sealed / 'evidence/receipt.json').write_text('{}')
            for name, data in fixture.files.items():
                if name.endswith('.crate'):
                    (sealed / name).write_bytes(data)
            return dict(sealed={p.name: dist.digest(p) for p in sealed.glob('*.crate')}, published_forks={})

        def check_image(sealed, commit):
            self.assertEqual(commit, fixture.commit)
            self.assertEqual(set(installed), set(dist.TARGETS))
            (sealed / f'regen-{support.VERSION}-image.oci.tar').write_bytes(fixture.layout)

        with patch.object(dist, 'ROOT', fixture.root), patch.object(release, 'ROOT', fixture.root), \
                patch.object(dist, 'version', return_value=support.VERSION), \
                patch.object(native_ci, 'native_target') as host, patch.object(dist, 'package', side_effect=package), \
                patch.object(dist, 'install', side_effect=install), patch.object(image, 'build', side_effect=check_image), \
                patch.object(release, 'seal_crates', side_effect=seal_crates), \
                patch.dict(os.environ, CARGO_TARGET_DIR=str(fixture.tmp / 'target')):
            with patch.object(dist, 'build_binary', side_effect=build):
                with self.assertRaisesRegex(ValueError, 'exact requested commit'):
                    dist.seal(dist.WINDOWS, '0' * 40, directory)
                for target in (dist.WINDOWS, dist.MACOS, dist.LINUX):
                    dist.seal(target, fixture.commit, directory, signed if target == dist.LINUX else None)
                    host.assert_called_with(target)
            inventory = inv.load_sealed(directory / 'sealed', None)
            self.assertEqual(inventory.commit, fixture.commit)
            expected = [*sorted(support.ARCHIVES), 'critx.regen-2.2.0.vsix', 'regen-dev-inspector-chromium-2.2.0.zip',
                        'regen-dev-inspector-firefox-2.2.0.xpi', 'SHA256SUMS']
            self.assertEqual([c.id for c in inventory.children if c.kind == 'release-asset'],
                             [f'asset:{name}' for name in expected])
            self.assertEqual((directory / 'sealed' / editor_assets.XPI).read_bytes(), signed.read_bytes())
            self.assertEqual([inventory.files[dist.names(t)[1]].sha256 for t in dist.TARGETS],
                             [support.sha256(t.encode()) for t in dist.TARGETS])
            sealed = directory / 'sealed'
            with self.assertRaisesRegex(ValueError, 'not a rebuildable key'):
                release.make_inventory(sealed, support.VERSION, fixture.commit, inventory.repository, [editor_assets.XPI])
            (sealed / editor_assets.XPI).write_bytes(b'changed')
            with self.assertRaisesRegex(ValueError, 'SHA-256'):
                release.make_inventory(sealed, support.VERSION, fixture.commit, inventory.repository, [])
            self.assertEqual(dist.digest(sealed / inv.INVENTORY), inventory.digest)

    def test_collect_requires_the_checked_archive_of_the_same_commit_from_each_system(self):
        commit = 'a' * 40
        signed = self.editor_packages()
        for fault in ('bytes', 'commit', 'xpi', None):
            root = Path(self.enterContext(tempfile.TemporaryDirectory()))
            for target in dist.TARGETS:
                src = root / target
                src.mkdir()
                archive = src / dist.names(target)[1]
                archive.write_bytes(target.encode())
                (src / 'SHA256SUMS').write_bytes(f'{dist.digest(archive)}  {archive.name}\n'.encode())
                (src / 'commit').write_text(commit)
            if fault == 'bytes':
                archive.write_bytes(b'changed')
            elif fault == 'commit':
                (src / 'commit').write_text('b' * 40)
            if fault:
                with self.assertRaisesRegex(ValueError, 'SHA-256' if fault == 'xpi' else 'checked native receipt'):
                    dist.collect(root, commit, signed.parent / editor_assets.UNSIGNED if fault == 'xpi' else signed)
                self.assertFalse((root / 'sealed').exists())
            else:
                dest = dist.collect(root, commit, signed)
                expected = {dist.names(t)[1]: support.sha256(t.encode()) for t in dist.TARGETS}
                expected.update({editor_assets.VSIX: support.sha256(b'editor'),
                                 editor_assets.CHROMIUM: support.sha256(b'chromium'), editor_assets.XPI: dist.digest(signed)})
                self.assertEqual((dest / 'SHA256SUMS').read_bytes(),
                                 ''.join(f'{expected[name]}  {name}\n' for name in sorted(expected)).encode('ascii'))
                for target in dist.TARGETS:
                    self.assertEqual((dest / dist.names(target)[1]).read_bytes(), target.encode())

    def test_product_bundle_stops_before_transfer_with_a_native_only_inventory(self):
        self.enterContext(patch.object(support, 'REPO', 'CritX-AI/ReGen'))
        fixture = support.Fixture(self.enterContext(tempfile.TemporaryDirectory()))
        inventory = support.inventory_bytes(fixture.files, fixture.children(), fixture.commit)
        run = fixture.pipeline(fixture.env(inventory, fixture.bundle(inventory), ['release-draft']))
        self.assertNotEqual(run.codes['bundle'], 0, run.log)
        self.assertIn(editor_assets.VSIX, run.log)
        self.assertEqual(fixture.provider_writes(), [])

    def test_product_preflight_refuses_incomplete_or_substituted_assets_even_for_draft_only(self):
        fixture = support.Fixture(self.enterContext(tempfile.TemporaryDirectory()))
        version = dist.version()
        self.enterContext(patch.object(support, 'REPO', 'CritX-AI/ReGen'))
        self.enterContext(patch.object(support, 'VERSION', version))
        self.enterContext(patch.object(support, 'TAG', f'v{version}'))
        self.enterContext(patch.object(editor_assets, 'XPI_SHA256', support.sha256(b'signed')))
        assets = {dist.names(t)[1]: t.encode() for t in dist.TARGETS}
        assets.update({editor_assets.VSIX: b'editor', editor_assets.CHROMIUM: b'chromium', editor_assets.XPI: b'signed'})
        for fault, reason in [('missing', editor_assets.CHROMIUM), ('substitute', 'SHA-256'),
                              ('extra', editor_assets.UNSIGNED), ('duplicate sum', 'SHA256SUMS')]:
            files = assets.copy()
            if fault == 'missing':
                del files[editor_assets.CHROMIUM]
            elif fault == 'substitute':
                files[editor_assets.XPI] = b'other return'
            elif fault == 'extra':
                files[editor_assets.UNSIGNED] = b'unreviewed'
            lines = [f'{support.sha256(data)}  {key}\n' for key, data in sorted(files.items())]
            if fault == 'duplicate sum':
                lines.append(lines[-1])
            files['SHA256SUMS'] = ''.join(lines).encode('ascii')
            sealed = fixture.tmp / fault
            sealed.mkdir()
            for key, data in files.items():
                (sealed / key).write_bytes(data)
            inventory = support.inventory_bytes(files, support.release_children(files), fixture.commit)
            (sealed / inv.INVENTORY).write_bytes(inventory)
            env = fixture.env(inventory, '12/34', ['release-draft'])
            with self.subTest(fault=fault), patch.dict(os.environ, env, clear=True), \
                    self.assertRaisesRegex((ValueError, inv.Stop), reason):
                release.preflight(sealed)

    def test_inventory_by_hand_lists_every_child_in_write_order(self):
        fixture = support.Fixture(self.enterContext(tempfile.TemporaryDirectory()))
        directory = fixture.tmp / 'candidate'
        directory.mkdir()
        for name, content in fixture.files.items():
            (directory / name).write_bytes(content)
        with patch.object(release, 'ROOT', fixture.root):
            digest = release.make_inventory(directory, support.VERSION, fixture.commit, support.REPO,
                                            ['regen-a-1.0.0.crate'])
            data = (directory / inv.INVENTORY).read_bytes()
            inventory = inv.load_inventory(data, digest)
            self.assertEqual([c.kind for c in inventory.children],
                             ['release-draft', *['release-asset'] * 4, 'release-publish', 'image', 'crate', 'crate'])
            self.assertEqual(inventory.children[4].id, 'asset:SHA256SUMS')
            self.assertEqual(inventory.child('image').fields['manifest_digest'], fixture.manifest_digest)
            self.assertTrue(inventory.files['regen-a-1.0.0.crate'].reproducible)
            self.assertFalse(inventory.files['regen-b-1.0.0.crate'].reproducible)
            (directory / 'regen-b-1.0.0.crate').unlink()
            with self.assertRaisesRegex(ValueError, 'missing workspace crate'):
                release.make_inventory(directory, support.VERSION, fixture.commit, support.REPO, [])
            (directory / 'regen-b-1.0.0.crate').write_bytes(fixture.files['regen-b-1.0.0.crate'])
            (directory / 'notes.txt').write_text('x')
            with self.assertRaisesRegex(ValueError, 'notes.txt: not a release file'):
                release.make_inventory(directory, support.VERSION, fixture.commit, support.REPO, [])


class DispatchInputs(unittest.TestCase):
    BASE = dict(version='1.0.0', mode='publish', correlation=support.FIRST, commit='a' * 40,
                workflow_sha256='b' * 64, inventory_sha256='c' * 64, expires='2099-01-01T00:00:00Z',
                children='release-draft,asset:x', bundle='12/34', draft='', rebuild='')

    def test_reads_valid_inputs(self):
        dispatch = inv.parse_dispatch(self.BASE)
        self.assertEqual(dispatch.children, ('release-draft', 'asset:x'))
        self.assertEqual((dispatch.bundle_release, dispatch.bundle_asset), ('12', '34'))
        self.assertEqual(dispatch.expires, datetime(2099, 1, 1, tzinfo=timezone.utc))

    def test_optional_publication_inputs(self):
        required = {k: v for k, v in self.BASE.items() if k not in ('draft', 'rebuild')}
        expected = inv.parse_dispatch(self.BASE)
        for optional in ({}, {'draft': None}, {'rebuild': None}, {'draft': None, 'rebuild': None},
                         {'draft': '', 'rebuild': ''}):
            with self.subTest(optional=optional):
                self.assertEqual(inv.parse_dispatch(required | optional), expected)
        resume = dict(required, children='asset:x', draft='45', rebuild='regen-a-1.0.0.crate')
        dispatch = inv.parse_dispatch(resume)
        self.assertEqual((dispatch.release, dispatch.rebuild), ('45', ('regen-a-1.0.0.crate',)))
        with self.assertRaisesRegex(ValueError, 'give the id'):
            inv.parse_dispatch(dict(required, children='asset:x'))

    def test_only_optional_strings_can_default(self):
        for key in ('inventory_sha256', 'bundle', 'expires', 'children'):
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, 'lacks input'):
                inv.parse_dispatch({k: v for k, v in self.BASE.items() if k != key})
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, 'object of strings'):
                inv.parse_dispatch(self.BASE | {key: None})
        for key in ('draft', 'rebuild'):
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, 'object of strings'):
                inv.parse_dispatch(self.BASE | {key: False})

    def test_refuses_each_malformed_input(self):
        for change, reason in [
                ({'mode': 'rehearse'}, 'does not take publication'), ({'version': 'v1.0.0'}, 'without the v prefix'),
                ({'commit': 'abc'}, 'full 40-digit'), ({'workflow_sha256': ''}, 'sha256 of'),
                ({'expires': '2099-01-01 00:00'}, 'UTC time'), ({'children': ''}, 'at least one'),
                ({'children': 'release-draft,asset:x,asset:x'}, 'each child once'),
                ({'children': 'release-draft asset:x'}, 'is not a child id'),
                ({'children': 'tag-move'}, 'is not a child id'),
                ({'children': 'asset:x'}, 'give the id of the release for the tag'),
                ({'bundle': '0/34'}, 'draft release id'), ({'draft': '45'}, 'must be empty'),
                ({'children': 'image', 'draft': '12'}, 'must not be the transfer'),
                ({'correlation': 'a b'}, 'effect hex digest'), ({'rebuild': 'a-1.0.0.crate,a-1.0.0.crate'}, 'once'),
                ({'rebuild': 'regen-1.0.0-image.oci.tar'}, 'not a rebuildable key'),
                *[({'rebuild': name}, 'not a rebuildable key') for name in editor_assets.ASSETS]]:
            with self.subTest(change=change), self.assertRaisesRegex(ValueError, reason):
                inv.parse_dispatch(dict(self.BASE, **change))
        self.assertEqual(inv.parse_dispatch(dict(self.BASE, rebuild='regen-a-1.0.0.crate,'
                                                                   'regen-1.0.0-x86_64-pc-windows-msvc.zip')).rebuild,
                         ('regen-a-1.0.0.crate', 'regen-1.0.0-x86_64-pc-windows-msvc.zip'))

    def test_archive_keys_follow_the_packaged_names(self):
        self.assertEqual(list(inv.ARCHIVES), list(dist.TARGETS))
        for target in dist.TARGETS:
            self.assertEqual(inv.archive_key(dist.version(), target), dist.names(target)[1])

    def test_rate_limit_waits_follow_the_answers_header(self):
        with patch.object(release.time, 'time', return_value=0):
            self.assertEqual(release.rate_limit_wait({'Retry-After': '30'}, 600), 31)
            self.assertEqual(release.rate_limit_wait({'Retry-After': 'Thu, 01 Jan 1970 00:00:10 GMT'}, 600), 11)
            self.assertEqual(release.rate_limit_wait({}, 600), 605)
            self.assertEqual(release.rate_limit_wait({'retry-after': 'soon'}, 60), 65)

    def test_index_failure_is_not_absence(self):
        for error in (release.HTTPError('https://index.example/', 429, 'busy', {}, None), TimeoutError()):
            with self.subTest(error=error), patch.object(release, 'urlopen', side_effect=error), \
                    patch.dict(os.environ, {}, clear=True), self.assertRaises(type(error)):
                release.crate_state(release.Registry(), 'regen-a', '1.0.0', b'', 'owner')


class Markers(unittest.TestCase):
    def test_markers_are_read_only_at_the_start_of_a_line(self):
        lines = ['START run-1 a', '2026-12-02T10:00:00.1234567Z END run-1 a applied',
                 'publish-assets\tWrite the listed release children\t2026-12-02T10:00:01.0Z START run-1 b',
                 '::error::gh: START run-1 c', 'note START run-1 d', 'END run-1 b refused HTTP 422: START run-1 x',
                 'FINISH run-1 assets completed', 'START run-2 e']
        self.assertEqual(support.read_markers(lines, 'run-1'), [
            ('START', 'a', None, ''), ('END', 'a', 'applied', ''), ('START', 'b', None, ''),
            ('END', 'b', 'refused', 'HTTP 422: START run-1 x'), ('FINISH', 'assets', 'completed', '')])

    def test_end_lines_carry_one_line_of_detail(self):
        out = io.StringIO()
        log = inv.Log('run-1', 'assets', 'd' * 64, out, env={})
        child = inv.Child('asset:x', 'release-asset', {'file': 'x'})
        log.end(child, 'refused', 'first line\nSTART run-1 y')
        self.assertEqual(out.getvalue(), 'END run-1 asset:x refused first line START run-1 y\n')
        self.assertEqual(support.read_markers(out.getvalue().splitlines(), 'run-1'),
                         [('END', 'asset:x', 'refused', 'first line START run-1 y')])
        with self.assertRaisesRegex(ValueError, 'unknown outcome'):
            log.end(child, 'skipped')


class Recheck(unittest.TestCase):
    """The dispatch is checked again immediately before each write."""

    def setUp(self):
        self.fixture = support.Fixture(self.enterContext(tempfile.TemporaryDirectory()), assets_only=True)
        every = self.fixture.children()
        self.inventory = support.inventory_bytes(self.fixture.files, every, self.fixture.commit)
        self.env = self.fixture.env(self.inventory, self.fixture.bundle(self.inventory), [c['id'] for c in every])

    def publish(self, **patches):
        out = io.StringIO()
        with patch.dict(os.environ, self.env, clear=True), contextlib.redirect_stdout(out):
            dispatch = inv.dispatch_from_env()
            sealed = self.fixture.tmp / 'sealed'
            inventory = inv.fetch_bundle(dispatch, support.REPO, sealed)
            with contextlib.ExitStack() as stack:
                for name, value in patches.items():
                    stack.enter_context(patch.object(inv, name, side_effect=value))
                try:
                    release_assets.publish(dispatch, inventory, sealed, self.fixture.root, support.REPO)
                    error = None
                except inv.Stop as stop:
                    error = str(stop)
        return support.read_markers(out.getvalue().splitlines(), support.FIRST), error

    def test_a_slow_read_that_crosses_the_expiry_stops_before_the_request(self):
        start, crossed = datetime.now(timezone.utc), []
        real = release_assets.asset_state

        def slow_read(*args):
            crossed.append(True)
            return real(*args)
        with patch.object(release_assets, 'asset_state', side_effect=slow_read):
            markers, error = self.publish(now=lambda: start + timedelta(days=365 * 100) if crossed else start)
        self.assertEqual([m[1] for m in markers if m[0] == 'START'], ['release-draft', 'asset:one.tar.gz'])
        self.assertEqual([m[1] for m in markers if m[0] == 'SEND'], ['release-draft', 'asset:one.tar.gz'])
        self.assertEqual([(m[1], m[2]) for m in markers if m[0] == 'END'][-1], ('asset:one.tar.gz', 'failed'))
        self.assertIn('dispatch expired', error)
        self.assertEqual(markers[-1], ('FINISH', 'assets', 'stopped', 'run=4200'))
        self.assertEqual([w['op'] for w in self.fixture.provider_writes()], ['create-release'])

    def test_tag_moved_during_the_run_stops_before_the_next_request(self):
        moved = iter([self.fixture.commit, self.fixture.commit, 'd' * 40])
        real = inv.peel_tag
        markers, error = self.publish(peel_tag=lambda repo, tag: next(moved) if real(repo, tag) else None)
        self.assertEqual([m[1] for m in markers if m[0] == 'SEND'], ['release-draft', 'asset:one.tar.gz', 'asset:two.zip'])
        self.assertEqual([(m[1], m[2]) for m in markers if m[0] == 'END'][-1], ('asset:two.zip', 'failed'))
        self.assertIn(f'points to {"d" * 40}', error)
        self.assertEqual(len(self.fixture.provider_writes()), 2)


if __name__ == '__main__':
    unittest.main()
