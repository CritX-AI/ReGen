# SPDX-License-Identifier: Apache-2.0
import io
import json
import os
from pathlib import Path
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'ci'))
import release
import release_assets


class Release(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(self.enterContext(tempfile.TemporaryDirectory()))

    def test_tree_order(self):
        ws = release.manifest(release.ROOT)['workspace']
        crates = release.plan(release.ROOT, ws['package']['version'])
        names = [c.name for c in crates]
        self.assertEqual(names[-1], 'regen-cli')
        members = [release.manifest(release.ROOT / p)['package'] for p in ws['members']]
        expected = {m['name'] for m in members if m.get('publish') is not False}
        vendors = {release.manifest(m.parent)['package']['name'] for m in (release.ROOT / 'vendor').rglob('Cargo.toml')}
        self.assertEqual(len(vendors), 9)
        self.assertTrue(all(n.startswith('regen-vendor-') for n in vendors))
        self.assertEqual(set(names), expected | vendors)
        for i, crate in enumerate(crates):
            self.assertLessEqual(crate.dependencies, set(names[:i]))

    def test_draft_publication_leaves_latest_to_github(self):
        tag = 'v2.0.0'
        (self.tmp / 'SHA256SUMS').write_bytes(b'fixture')
        def download(tag, record, directory):
            (directory / 'SHA256SUMS').write_bytes(b'fixture')
        with patch.object(release_assets, 'release', return_value=None), patch.object(release_assets, 'gh') as gh, \
             patch.object(release_assets, 'download', side_effect=download):
            release_assets.publish_assets(tag, self.tmp, 'new')
        self.assertEqual(gh.call_args.args, ('release', 'edit', tag, '--draft=false'))

    def test_resume_uses_published_archives_without_comparing_rebuilds(self):
        tag = 'v2.0.0'
        published = self.tmp / 'published'
        published.mkdir()
        for target in release_assets.TARGETS:
            (published / release_assets.names(target)[1]).write_bytes(target.encode())
        (published / 'SHA256SUMS').write_bytes(release_assets.checksums(published))
        record = {'id': 12, 'tag_name': tag, 'draft': False, 'assets': [
            {'name': p.name, 'digest': 'sha256:' + release_assets.digest(p)} for p in published.iterdir()]}
        def gh(*args):
            self.assertEqual(args[:4], ('release', 'download', tag, '--dir'))
            for path in published.iterdir():
                (Path(args[4]) / path.name).write_bytes(path.read_bytes())
        selected = self.tmp / 'selected'
        with patch.object(release_assets, 'release', return_value=record), patch.object(release_assets, 'gh', side_effect=gh):
            identity = release_assets.select_assets(tag, self.tmp / 'unused', selected)
            release_assets.publish_assets(tag, selected, identity)
            with self.assertRaisesRegex(ValueError, 'dispatch again'):
                release_assets.publish_assets(tag, selected, 'new')
            (published / 'SHA256SUMS').write_bytes(b'wrong\\n')
            with self.assertRaisesRegex(ValueError, 'investigate'):
                release_assets.publish_assets(tag, selected, identity)
            record['assets'].pop()
            with self.assertRaisesRegex(ValueError, 'missing'):
                release_assets.publish_assets(tag, selected, identity)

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
        with patch.dict(os.environ, GITHUB_REF='refs/heads/main', GITHUB_SHA='dispatch'), \
             patch.object(release.subprocess, 'check_output', side_effect=['dispatch', 'other']), \
             self.assertRaisesRegex(ValueError, 'v1.0.0'):
            release.check_commit('1.0.0', True)

    def test_archive_refuses_undeclared_or_oversize_file(self):
        self.fixture()
        crate = release.plan(self.tmp, '1.0.0')[0]
        archive = self.tmp / 'archive.crate'
        for name, size, limit, reason in [('secret', 10, 1000, 'outside'), ('Cargo.lock', 2000, 1000, 'oversized')]:
            with tarfile.open(archive, 'w:gz') as out:
                entry = tarfile.TarInfo(f'{crate.label}/{name}')
                entry.size = size
                out.addfile(entry, io.BytesIO(bytes(size)))
            with patch.object(release, 'LIMIT', limit), self.assertRaisesRegex(ValueError, reason):
                release.inspect_archive(crate, archive, self.tmp)

    def response(self, value):
        return io.BytesIO(json.dumps(value).encode())

    def index(self, version, content=b''):
        return self.response({'vers': version, 'cksum': release.hashlib.sha256(content).hexdigest()})

    def missing(self, code=404):
        return release.HTTPError('https://index.crates.io/', code, 'fixture', {}, None)

    def vcs_archive(self, crate, sha, path):
        buf = io.BytesIO()
        with tarfile.open(fileobj=buf, mode='w:gz') as tar:
            entry = tarfile.TarInfo(f'{crate.label}/.cargo_vcs_info.json')
            data = self.response({'git': {'sha1': sha}, 'path_in_vcs': path})
            entry.size = len(data.getvalue())
            tar.addfile(entry, data)
        buf.seek(0)
        return buf

    def metadata(self, name, version):
        return self.response({'crate': {'id': name}, 'versions': [{'num': version}]})

    def test_preflight_settles_later_crates_before_upload(self):
        self.fixture()
        crates = release.plan(self.tmp, '1.0.0')
        b = crates[1]
        for reason, owner, replies in [
            ('regen_b', 'us', [self.missing(), self.metadata('regen_b', '0.1.0')]),
            ('set CRATES_IO_OWNER', '', [self.index(b.version), self.metadata(b.name, b.version)]),
            ('not a registry owner', 'us', [self.index('0.1.0'), self.metadata(b.name, '0.1.0'),
                                             self.response({'users': [{'login': 'them'}]})]),
            ('not a registry owner', 'us', [self.index(b.version), self.metadata(b.name, b.version),
                                            self.response({'users': [{'login': 'them'}]}), self.vcs_archive(b, 'head', 'b')]),
            *(('same commit', 'us', [self.index(b.version), self.metadata(b.name, b.version),
                                      self.response({'users': [{'login': 'us'}]}), self.vcs_archive(b, sha, path)]) for sha, path in [('wrong', 'b'), ('head', 'a')]),
        ]:
            with self.subTest(reason=reason), patch.object(release, 'ROOT', self.tmp), \
                 patch.dict(os.environ, GITHUB_STEP_SUMMARY=str(self.tmp / 'summary'), CRATES_IO_OWNER=owner), \
                 patch.object(release, 'urlopen', side_effect=[self.missing(), self.missing(), *replies]), \
                 patch.object(release.subprocess, 'run') as run, \
                 self.assertRaisesRegex(ValueError, f'{b.name}.*{reason}'):
                release.publish(crates, self.tmp, 'fixture', 'head')
            run.assert_not_called()

    def test_index_failure_is_not_absence(self):
        self.fixture()
        crates = release.plan(self.tmp, '1.0.0')
        for error in (self.missing(429), TimeoutError()):
            with self.subTest(error=error), patch.object(release, 'urlopen', side_effect=error), \
                 patch.dict(os.environ, GITHUB_STEP_SUMMARY=str(self.tmp / 'summary')), \
                 patch.object(release.subprocess, 'run') as run, self.assertRaises(type(error)):
                release.publish(crates, self.tmp, 'fixture', 'head')
            run.assert_not_called()

    def test_resume_skips_exact_index_version_and_waits_for_new_one(self):
        self.fixture()
        a, b = release.plan(self.tmp, '1.0.0')
        archive = self.tmp / 'package.crate'
        archive.touch()
        replies = [self.index(a.version), self.metadata(a.name, a.version), self.response({'users': [{'login': 'us'}]}),
                   self.vcs_archive(a, 'head', 'a'),
                   self.index('0.1.0'), self.metadata(b.name, '0.1.0'), self.response({'users': [{'login': 'us'}]}),
                   self.missing(), self.index(b.version)]
        summary = self.tmp / 'summary'
        with patch.dict(os.environ, GITHUB_STEP_SUMMARY=str(summary), CRATES_IO_OWNER='us'), \
             patch.object(release, 'ROOT', self.tmp), patch.object(release, 'urlopen', side_effect=replies) as fetch, \
             patch.object(release, 'package', return_value=(archive, ['cargo', 'publish'])) as package, \
             patch.object(release.subprocess, 'run') as run, patch.object(release.time, 'sleep') as sleep:
            run.return_value = release.subprocess.CompletedProcess([], 0, stderr='')
            release.publish([a, b], self.tmp, 'fixture', 'head')
        for call in fetch.call_args_list:
            self.assertEqual(call.args[0].headers, {'User-agent': 'crate-release'})
        run.assert_called_once()
        package.assert_called_once_with(b, self.tmp, [])
        sleep.assert_called_once_with(5)
        self.assertIn('Skipped (already indexed): `regen-a-1.0.0`', summary.read_text())
        self.assertIn('Published: `regen-b-1.0.0`', summary.read_text())

    def test_index_checksum_mismatch_stops_before_next_crate(self):
        self.fixture()
        a, b = release.plan(self.tmp, '1.0.0')
        archive = self.tmp / 'package.crate'
        archive.write_bytes(b'inspected')
        with patch.dict(os.environ, GITHUB_STEP_SUMMARY=str(self.tmp / 'summary')), \
             patch.object(release, 'preflight', return_value=['New name', 'New name']), \
             patch.object(release, 'package', return_value=(archive, ['cargo', 'publish'])) as package, \
             patch.object(release, 'upload') as upload, \
             patch.object(release, 'urlopen', return_value=self.index(a.version, b'different')), \
             self.assertRaisesRegex(ValueError, f'{a.label}: published archive differs'):
            release.publish([a, b], self.tmp, 'fixture', 'head')
        package.assert_called_once_with(a, self.tmp, [])
        upload.assert_called_once()

    def test_token_reaches_only_the_upload(self):
        self.fixture()
        crate = release.plan(self.tmp, '1.0.0')[0]
        crate.vendor = True
        (self.tmp / 'Cargo.lock').write_text('')
        seen = []
        content = self.vcs_archive(crate, 'head', 'a').getvalue()

        def child(args, **kwargs):
            env = kwargs.get('env', os.environ)
            seen.append((args, env.get('CARGO_REGISTRY_TOKEN')))
            if args[0] == 'git':
                return 'head'
            if 'package' in args:
                target = args[args.index('--target-dir') + 1] / 'package'
                target.mkdir(parents=True)
                (target / f'{crate.label}.crate').write_bytes(content)
            return release.subprocess.CompletedProcess(args, 0, stderr='')

        with patch.object(release, 'ROOT', self.tmp), patch.object(release, 'plan', return_value=[crate]), \
             patch.object(sys, 'argv', ['release.py', 'publish', crate.version]), \
             patch.dict(os.environ, GITHUB_REF='refs/heads/main', GITHUB_SHA='head', CARGO_REGISTRY_TOKEN='fixture',
                        GITHUB_STEP_SUMMARY=str(self.tmp / 'summary'), CARGO_TARGET_DIR=str(self.tmp / 'target')), \
             patch.object(release, 'urlopen', side_effect=[self.missing(), self.missing(),
                                                           self.index(crate.version, content)]), \
             patch.object(release.subprocess, 'check_output', side_effect=child), \
             patch.object(release.subprocess, 'run', side_effect=child):
            release.main()
        self.assertTrue(any('update' in args for args, _ in seen))
        self.assertTrue(any(args[0] == 'git' for args, _ in seen))
        packaged, = [args for args, _ in seen if 'package' in args]
        self.assertEqual(['publish' if arg == 'package' else arg for arg in packaged], seen[-1][0])
        self.assertEqual([args for args, token in seen if token], [seen[-1][0]])
        for args, token in seen:
            self.assertEqual(token, 'fixture' if args[0] == 'cargo' and 'publish' in args and '--no-verify' in args
                             else None)

    def test_rate_limit_retries_only_the_registry_refusal(self):
        self.fixture()
        crate = release.plan(self.tmp, '1.0.0')[0]
        refusal = ('the remote server responded with an error (status 429 Too Many Requests): '
                   'You have published too many new crates in a short period of time.')
        dated = refusal + ' Please try again after Thu, 01 Jan 1970 00:00:10 GMT or email help@crates.io.'
        for state, message, delay in [('New name', dated, 11), ('New name', refusal, 605),
                                      ('Other versions', refusal, 65)]:
            out = io.StringIO()
            with self.subTest(state=state, message=message), patch.object(release.time, 'time', return_value=0), \
                 patch.object(release.subprocess, 'run', side_effect=[
                     release.subprocess.CompletedProcess([], 101, stderr=message),
                     release.subprocess.CompletedProcess([], 0, stderr='')]) as run, \
                 patch.object(release.time, 'sleep') as sleep:
                self.assertEqual(release.upload(['cargo', 'publish'], {}, crate, state, 700, out), 700 - delay)
                self.assertEqual(run.call_args_list[0], run.call_args_list[1])
                sleep.assert_called_once_with(delay)
                self.assertIn(f'{crate.label}: waiting {delay} seconds', out.getvalue())
        for message, error in [(refusal, ValueError), ('index returned 429', release.subprocess.CalledProcessError),
                               (refusal.replace('429', '403'), release.subprocess.CalledProcessError)]:
            with self.subTest(message=message), patch.object(release.subprocess, 'run', return_value=
                 release.subprocess.CompletedProcess([], 101, stderr=message)) as run, \
                 patch.object(release.time, 'sleep') as sleep, self.assertRaises(error):
                release.upload(['cargo', 'publish'], {}, crate, 'New name', 60, io.StringIO())
            run.assert_called_once()
            sleep.assert_not_called()


if __name__ == '__main__':
    unittest.main()
