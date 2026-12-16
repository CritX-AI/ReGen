# SPDX-License-Identifier: Apache-2.0
"""Sealed crates against the registry stand-in: metadata, rate limits, lost replies, a lagging index."""
import contextlib
from datetime import timedelta
import http.client
import io
import json
import os
import tempfile
import unittest
from unittest.mock import patch

import support
from registry import Registry
import release
from support import inv

A, B = 'crate:regen-a@1.0.0', 'crate:regen-b@1.0.0'


class Crates(unittest.TestCase):
    def setUp(self):
        self.fixture = support.Fixture(self.enterContext(tempfile.TemporaryDirectory()))
        self.registry = self.enterContext(Registry(token=support.TOKEN))
        self.sleeps = []
        self.enterContext(patch.object(release.time, 'sleep', side_effect=self.sleeps.append))
        self.enterContext(patch.object(release, 'ROOT', self.fixture.root))
        self.enterContext(patch.object(release, 'CRATES_HELD', False))

    def publish(self, children=(A, B), files=None, order=None):
        files = files or self.fixture.files
        every = self.fixture.children(files)
        if order:
            every = [c for c in every if c['kind'] != 'crate'] + [next(c for c in every if c['id'] == i) for i in order]
        inventory = support.inventory_bytes(files, every, self.fixture.commit)
        env = self.fixture.env(inventory, self.fixture.bundle(inventory, files), list(children), registry=self.registry,
                               release=self.fixture.recorded_draft(inventory))
        self.count = getattr(self, 'count', 0) + 1
        sealed = self.fixture.tmp / f'sealed-{self.count}'
        out = io.StringIO()
        with patch.dict(os.environ, env, clear=True), contextlib.redirect_stdout(out):
            inv.fetch_bundle(inv.dispatch_from_env(), support.REPO, sealed)
            try:
                release.publish_crates(sealed, env['CARGO_REGISTRY_TOKEN'])
                error = None
            except inv.Stop as stop:
                error = str(stop)
        markers = support.read_markers(out.getvalue().splitlines(), support.FIRST)
        self.sends = [m[1] for m in markers if m[0] == 'SEND']
        return [(m[0], m[1], m[2], m[3]) for m in markers if m[0] in ('START', 'END')], error, out.getvalue()

    def ends(self, markers):
        return [(m[1], m[2]) for m in markers if m[0] == 'END']

    def test_metadata_frame_follows_the_publish_reference(self):
        """Cargo Book, Registry Web API, Publish: every member, and each dependency's members, as listed there."""
        manifest = b"""[package]
edition = "2024"
name = "x"
version = "1.2.3"
authors = ["A <a@example.invalid>"]
description = "A crate"
license = "Apache-2.0"
repository = "https://example.invalid/x"
readme = "README.md"
keywords = ["k"]
categories = ["c"]
links = "native-x"
rust-version = "1.100.0"

[features]
default = ["fast"]
fast = ["dep:opt"]

[dependencies.renamed]
version = "=2.0.0"
package = "original"
default-features = false
features = ["f"]

[dependencies.opt]
version = "1"
optional = true

[build-dependencies.cc]
version = ">= 1.2, < 2"

[target."cfg(unix)".dependencies.libc]
version = "0.2"

[dev-dependencies.helper]
version = "~0.3"
"""
        data = support.tar_gz({'x-1.2.3/Cargo.toml': manifest, 'x-1.2.3/README.md': b'# x\n'})
        meta, _ = release.metadata(data)
        dep = {'features': [], 'optional': False, 'default_features': True, 'target': None, 'kind': 'normal',
               'registry': None, 'explicit_name_in_toml': None}
        self.assertEqual(meta, {
            'name': 'x', 'vers': '1.2.3',
            'deps': [dict(dep, name='original', version_req='=2.0.0', features=['f'], default_features=False,
                          explicit_name_in_toml='renamed'),
                     dict(dep, name='opt', version_req='^1', optional=True),
                     dict(dep, name='cc', version_req='>=1.2, <2', kind='build'),
                     dict(dep, name='helper', version_req='~0.3', kind='dev'),
                     dict(dep, name='libc', version_req='^0.2', target='cfg(unix)')],
            'features': {'default': ['fast'], 'fast': ['dep:opt']}, 'authors': ['A <a@example.invalid>'],
            'description': 'A crate', 'documentation': None, 'homepage': None, 'readme': '# x\n',
            'readme_file': 'README.md', 'keywords': ['k'], 'categories': ['c'], 'license': 'Apache-2.0',
            'license_file': None, 'repository': 'https://example.invalid/x', 'badges': {}, 'links': 'native-x',
            'rust_version': '1.100.0'})
        self.assertEqual(set(meta), Registry.MEMBERS)
        self.assertTrue(all(set(d) == Registry.DEP_MEMBERS for d in meta['deps']))
        body = release.upload_body(meta, data)
        size = int.from_bytes(body[:4], 'little')
        self.assertEqual(json.loads(body[4:4 + size]), meta)
        self.assertEqual(int.from_bytes(body[4 + size:8 + size], 'little'), len(data))
        self.assertEqual(body[8 + size:], data)
        Registry.manifest(data, meta)
        for change, reason in [({'rust_version': '>=1.100'}, 'without an operator'), ({'extra': 1}, 'reference'),
                               ({'deps': [dict(meta['deps'][0], kind='other')]}, 'kind'),
                               ({'deps': [dict(meta['deps'][0], registry='https://other.invalid')]}, 'another registry'),
                               ({'deps': meta['deps'][1:]}, 'differ from the archive manifest')]:
            with self.subTest(reason=reason), self.assertRaisesRegex(ValueError, reason):
                Registry.manifest(data, {**meta, **change})
        self.assertEqual([release.version_req(r) for r in ('1', '=1.0.229', '>= 1.2, < 2', '*', '~0.3')],
                         ['^1', '=1.0.229', '>=1.2, <2', '*', '~0.3'])
        local = support.tar_gz({'x-1.0.0/Cargo.toml': b'[package]\nname = "x"\nversion = "1.0.0"\n'
                                                      b'[dependencies.y]\npath = "../y"\nversion = "1"\n'})
        with self.assertRaisesRegex(inv.Stop, 'dependency y must be a crates.io version'):
            release.metadata(local)
        with self.assertRaisesRegex(inv.Stop, 'top directory z-1.0.0 differs'):
            release.metadata(support.tar_gz({'z-1.0.0/Cargo.toml': b'[package]\nname = "x"\nversion = "1.0.0"\n'}))

    def test_the_frame_is_sent_with_the_reference_media_type(self):
        data = self.fixture.files['regen-a-1.0.0.crate']
        body = release.upload_body(release.metadata(data)[0], data)
        with patch.dict(os.environ, RELEASE_REGISTRY_URL=self.registry.url):
            status, _, reply = release.Registry().put('/crates/new', body, support.TOKEN)
        self.assertEqual(status, 200, reply)
        connection = http.client.HTTPConnection('127.0.0.1', int(self.registry.url.rsplit(':', 1)[1]))
        connection.request('PUT', '/api/v1/crates/new', body=body, headers={
            'Authorization': support.TOKEN, 'Content-Type': 'application/json', 'Accept': 'application/json'})
        response = connection.getresponse()
        self.assertEqual(response.status, 415)
        self.assertIn(b'application/octet-stream', response.read())
        connection.close()

    def test_uploads_in_order_with_the_token_only_in_the_request(self):
        markers, error, out = self.publish()
        self.assertIsNone(error, out)
        self.assertEqual(self.ends(markers), [(A, 'applied'), (B, 'applied')])
        self.assertEqual([u[:2] for u in self.registry.uploads], [('regen-a', '1.0.0'), ('regen-b', '1.0.0')])
        self.assertEqual([u[2] for u in self.registry.uploads],
                         [support.sha256(self.fixture.files[f'{n}-1.0.0.crate']) for n in ('regen-a', 'regen-b')])
        self.assertNotIn(support.TOKEN, out)
        puts = [r for r in self.registry.requests if r[0] == 'PUT']
        self.assertEqual(len(puts), 2)

    def test_rate_limit_before_admission_waits_within_the_budget(self):
        self.registry.rate_limits, self.registry.retry_after = 2, '7'
        markers, error, out = self.publish()
        self.assertIsNone(error, out)
        self.assertEqual(self.sleeps, [8, 8])
        self.assertEqual(self.ends(markers), [(A, 'applied'), (B, 'applied')])
        self.assertEqual(len(self.registry.uploads), 2)
        self.assertIn(f'{A}: HTTP 429; waiting 8 seconds as the registry asks', out)
        self.registry = self.enterContext(Registry(token=support.TOKEN))
        self.registry.rate_limits, self.registry.retry_after = 1, '7'
        with patch.object(release, 'WAIT_BUDGET', 5):
            markers, error, out = self.publish([A])
        self.assertEqual(markers[-1][:3], ('END', A, 'refused'))
        self.assertEqual(self.registry.uploads, [])
        self.assertIn('exceeds the remaining budget', markers[-1][3])

    def test_lost_reply_is_settled_from_the_index(self):
        self.registry.drop = {'regen-a@1.0.0'}
        markers, error, out = self.publish()
        self.assertIsNone(error, out)
        self.assertEqual(self.ends(markers), [(A, 'applied'), (B, 'applied')])
        self.assertIn('reply lost', markers[1][3])
        self.assertEqual(len(self.registry.uploads), 2)

    def test_lagging_index_is_awaited_and_then_given_up(self):
        self.registry.lag = 3
        markers, error, out = self.publish([A])
        self.assertIsNone(error, out)
        self.assertEqual(self.ends(markers), [(A, 'applied')])
        self.assertEqual(self.sleeps, [release.INDEX_INTERVAL] * 3)
        self.registry.lag = 10
        with patch.object(release, 'INDEX_POLLS', 2):
            markers, error, out = self.publish([B])
        self.assertEqual(self.ends(markers), [(B, 'failed')])
        self.assertIn('not visible in the index', markers[-1][3])

    def test_refusal_or_other_bytes_after_upload_stop_everything_after(self):
        self.registry.refuse = {'regen-a@1.0.0': (403, 'this crate is reserved')}
        markers, error, out = self.publish()
        self.assertEqual(self.ends(markers), [(A, 'refused')])
        self.assertIn('this crate is reserved', markers[-1][3])
        self.assertEqual(self.registry.uploads, [])
        self.registry.refuse = {}
        self.registry.corrupt = {'regen-a@1.0.0'}
        markers, error, out = self.publish()
        self.assertEqual(self.ends(markers), [(A, 'failed')])
        self.assertIn('the registry holds other bytes', markers[-1][3])
        self.assertEqual([u[0] for u in self.registry.uploads], ['regen-a'])

    def test_existing_versions_are_compared_never_replaced(self):
        self.registry.hold('regen-a', '1.0.0', self.fixture.files['regen-a-1.0.0.crate'])
        markers, error, out = self.publish()
        self.assertIsNone(error, out)
        self.assertEqual(self.ends(markers), [(A, 'already-present-identical'), (B, 'applied')])
        self.assertEqual([u[0] for u in self.registry.uploads], ['regen-b'])
        other = Registry(token=support.TOKEN)
        with other:
            self.registry = other
            other.hold('regen-a', '1.0.0', b'other archive bytes')
            markers, error, out = self.publish()
        self.assertEqual(markers, [])
        self.assertIn(f'{A}: destination holds other bytes', error)
        self.assertEqual(other.uploads, [])

    def test_archives_are_checked_before_the_first_write(self):
        foreign = support.crate_archive('regen-b', '1.0.0', 'f' * 40, 'b', deps=['regen-a'])
        files = dict(self.fixture.files, **{'regen-b-1.0.0.crate': foreign})
        markers, error, _ = self.publish(files=files)
        self.assertEqual(markers, [])
        self.assertIn(f'{B}: the archive was not packaged from {self.fixture.commit} at b', error)
        markers, error, _ = self.publish(children=[B, A], order=[B, A])
        self.assertEqual(markers, [])
        self.assertIn('depends on regen-a, which the inventory uploads later', error)
        outside = support.tar_gz({'regen-a-1.0.0/Cargo.toml': b'[package]\nname = "regen-a"\nversion = "1.0.0"\n',
                                  'regen-a-1.0.0/secret.txt': b'x',
                                  'regen-a-1.0.0/Cargo.lock': b'version = 4\n\n[[package]]\nname = "regen-a"\nversion = "1.0.0"\n',
                                  'regen-a-1.0.0/.cargo_vcs_info.json':
                                      f'{{"git": {{"sha1": "{self.fixture.commit}"}}, "path_in_vcs": "a"}}'.encode()})
        markers, error, _ = self.publish(files=dict(self.fixture.files, **{'regen-a-1.0.0.crate': outside}))
        self.assertEqual(markers, [])
        self.assertIn('secret.txt is outside package.include', error)
        self.assertEqual(self.registry.uploads, [])

    def test_any_rate_limit_answer_is_waited_out_and_sent_again(self):
        self.registry.rate_limits, self.registry.retry_after = 1, '7'
        self.registry.rate_limit_body = b'{"errors":[{"detail":"see https://crates.io/docs/rate-limits"}]}'
        markers, error, out = self.publish([A])
        self.assertIsNone(error, out)
        self.assertEqual(self.ends(markers), [(A, 'applied')])
        self.assertEqual(self.sends, [A, A])
        self.assertEqual(self.sleeps, [8])
        self.assertEqual(len(self.registry.uploads), 1)

    def test_a_slow_read_that_crosses_the_expiry_sends_nothing(self):
        start, crossed = inv.now(), []
        real = release.crate_state

        def slow_read(*args):
            crossed.append(True)  # the destination read takes long enough to pass the expiry
            return real(*args)
        with patch.object(release, 'crate_state', side_effect=slow_read), \
                patch.object(inv, 'now', side_effect=lambda: start + timedelta(days=365 * 100) if crossed else start):
            markers, error, out = self.publish([A])
        self.assertEqual(self.ends(markers), [(A, 'failed')])
        self.assertIn('dispatch expired', markers[-1][3])
        # The SEND line is flushed first and the clock read after it: no request follows.
        self.assertEqual(self.sends, [A])
        self.assertEqual([r for r in self.registry.requests if r[0] == 'PUT'], [])

    def test_a_slow_connection_that_crosses_the_expiry_transmits_nothing(self):
        start, connected = inv.now(), []
        real = http.client.HTTPConnection.connect

        def slow_connect(connection):
            real(connection)
            connected.append(True)  # opening the connection takes long enough to pass the expiry
        with patch.object(http.client.HTTPConnection, 'connect', slow_connect), \
                patch.object(inv, 'now', side_effect=lambda: start + timedelta(days=365 * 100) if connected else start):
            markers, error, out = self.publish([A])
        self.assertTrue(connected)
        self.assertEqual(self.ends(markers), [(A, 'failed')])
        self.assertIn('dispatch expired', markers[-1][3])
        self.assertEqual(self.sends, [A])
        self.assertEqual([r for r in self.registry.requests if r[0] == 'PUT'], [])
        self.assertEqual(self.registry.uploads, [])

    def test_a_credential_that_cannot_form_a_header_is_never_quoted(self):
        bad = 'registry-credential-7f3a\n'
        with patch.object(release, 'checked_token', side_effect=lambda token: token):
            inventory = support.inventory_bytes(self.fixture.files, self.fixture.children(), self.fixture.commit)
            env = self.fixture.env(inventory, self.fixture.bundle(inventory), [A], registry=self.registry,
                                   release=self.fixture.recorded_draft(inventory))
            out = io.StringIO()
            with patch.dict(os.environ, env, clear=True), contextlib.redirect_stdout(out), \
                    contextlib.redirect_stderr(out):
                inv.fetch_bundle(inv.dispatch_from_env(), support.REPO, self.fixture.tmp / 'sealed-header')
                with self.assertRaises(inv.Stop) as stop:
                    release.publish_crates(self.fixture.tmp / 'sealed-header', bad)
        self.assertIn('the upload request could not be built from the configured credential', out.getvalue())
        self.assertNotIn('registry-credential', out.getvalue())
        self.assertNotIn('registry-credential', str(stop.exception))
        self.assertNotIn('registry-credential', repr(stop.exception.__context__))

    def test_each_retry_is_marked_and_rechecks_the_dispatch_and_destination(self):
        self.registry.rate_limits, self.registry.retry_after = 2, '7'
        checks = []
        real = inv.check_dispatch
        with patch.object(inv, 'check_dispatch', side_effect=lambda *a: checks.append(1) or real(*a)):
            markers, error, out = self.publish([A])
        self.assertIsNone(error, out)
        self.assertEqual(self.sends, [A, A, A])
        self.assertEqual(len(checks), 3)
        # Between the requests, the index and the registry are read again (the registry's own request record).
        trail = [('PUT' if m == 'PUT' else 'index' if p.startswith('/index/') else 'api' if p.startswith('/api/') else p)
                 for m, p, _ in self.registry.requests if m == 'PUT' or p.startswith(('/index/', '/api/'))]
        puts = [i for i, t in enumerate(trail) if t == 'PUT']
        self.assertEqual(len(puts), 3)
        for before, after in zip(puts, puts[1:]):
            self.assertIn('index', trail[before + 1:after], trail)
        self.assertEqual(self.sleeps, [8, 8])
        self.assertEqual(len(self.registry.uploads), 1)

    def test_a_wait_past_the_expiry_is_not_taken(self):
        self.registry.rate_limits, self.registry.retry_after = 1, '3600'
        later = (inv.now() + timedelta(minutes=30)).strftime('%Y-%m-%dT%H:%M:%SZ')
        inventory = support.inventory_bytes(self.fixture.files, self.fixture.children(), self.fixture.commit)
        env = self.fixture.env(inventory, self.fixture.bundle(inventory), [A], registry=self.registry, expires=later,
                               release=self.fixture.recorded_draft(inventory))
        out = io.StringIO()
        with patch.dict(os.environ, env, clear=True), contextlib.redirect_stdout(out):
            inv.fetch_bundle(inv.dispatch_from_env(), support.REPO, self.fixture.tmp / 'sealed-expiry')
            with self.assertRaises(inv.Stop):
                release.publish_crates(self.fixture.tmp / 'sealed-expiry', support.TOKEN)
        end = [m for m in support.read_markers(out.getvalue().splitlines(), support.FIRST) if m[0] == 'END']
        self.assertEqual(end[0][2], 'refused')
        self.assertIn('passes the dispatch expiry', end[0][3])
        self.assertEqual(self.sleeps, [])

    def test_success_with_errors_is_a_refusal(self):
        self.registry.errors_with_ok = {'regen-a@1.0.0': 'invalid upload request'}
        markers, error, out = self.publish([A])
        self.assertEqual(self.ends(markers), [(A, 'refused')])
        self.assertIn('invalid upload request', markers[-1][3])

    def test_the_credential_never_reaches_the_output(self):
        self.registry.refuse = {'regen-a@1.0.0': (403, f'token {support.TOKEN} is not valid')}
        markers, error, out = self.publish([A])
        self.assertEqual(self.ends(markers), [(A, 'refused')])
        self.assertNotIn(support.TOKEN, out)
        self.assertNotIn(support.TOKEN, error)
        self.assertIn('token *** is not valid', out)

    def test_the_packaged_lock_must_name_the_registry_and_the_sealed_checksum(self):
        sealed_a = support.sha256(self.fixture.files['regen-a-1.0.0.crate'])
        local = 'version = 4\n\n[[package]]\nname = "regen-a"\nversion = "1.0.0"\n\n[[package]]\nname = "regen-b"\nversion = "1.0.0"\n'
        for name, lock, reason in [
                ('local path', local, 'names regen-a 1.0.0 without the crates.io source'),
                ('any checksum', None, 'names regen-a 1.0.0 without the crates.io source'),
                ('no lock', False, 'carries no Cargo.lock')]:
            with self.subTest(name):
                if lock is None:
                    archive = support.crate_archive('regen-b', '1.0.0', self.fixture.commit, 'b', deps=['regen-a'],
                                                    locked={'regen-a': '0' * 64})
                else:
                    raw = support.crate_archive('regen-b', '1.0.0', self.fixture.commit, 'b', deps=['regen-a'],
                                                locked={'regen-a': sealed_a})
                    files = {}
                    with support.tarfile.open(fileobj=io.BytesIO(raw), mode='r:gz') as tar:
                        for member in tar:
                            files[member.name] = tar.extractfile(member).read()
                    if lock is False:
                        del files['regen-b-1.0.0/Cargo.lock']
                    else:
                        files['regen-b-1.0.0/Cargo.lock'] = lock.encode()
                    archive = support.tar_gz(files)
                markers, error, _ = self.publish(files=dict(self.fixture.files, **{'regen-b-1.0.0.crate': archive}))
                self.assertEqual(markers, [])
                self.assertIn(reason, error)
                self.assertEqual(self.registry.uploads, [])
        markers, error, out = self.publish()
        self.assertIsNone(error, out)
        self.assertEqual(self.ends(markers), [(A, 'applied'), (B, 'applied')])

    def test_a_workspace_crate_outside_the_inventory_must_be_the_version_crates_io_serves(self):
        a = self.fixture.files['regen-a-1.0.0.crate']
        files = {k: v for k, v in self.fixture.files.items() if k != 'regen-a-1.0.0.crate'}
        children = [c for c in self.fixture.children(self.fixture.files) if c['id'] != A]
        inventory = support.inventory_bytes(files, children, self.fixture.commit)
        env = self.fixture.env(inventory, self.fixture.bundle(inventory, files), [B], registry=self.registry,
                               release=self.fixture.recorded_draft(inventory))
        for held, expect in [(None, 'names regen-a 1.0.0 without'), (b'other', 'names regen-a 1.0.0 without'), (a, None)]:
            with self.subTest(held=bool(held)):
                if held is not None:
                    self.registry.crates.pop('regen-a', None)
                    self.registry.hold('regen-a', '1.0.0', held)
                self.count = getattr(self, 'count', 0) + 1
                out = io.StringIO()
                with patch.dict(os.environ, env, clear=True), contextlib.redirect_stdout(out):
                    inv.fetch_bundle(inv.dispatch_from_env(), support.REPO, self.fixture.tmp / f'sealed-outside-{self.count}')
                    try:
                        release.publish_crates(self.fixture.tmp / f'sealed-outside-{self.count}', support.TOKEN)
                        error = None
                    except inv.Stop as stop:
                        error = str(stop)
                if expect:
                    self.assertIn(expect, error or '')
                else:
                    self.assertIsNone(error, out.getvalue())
                    self.assertEqual([u[0] for u in self.registry.uploads], ['regen-b'])

    def test_a_lock_without_a_package_table_or_its_own_entry_is_refused(self):
        for name, lock, reason in [('no packages', 'version = 4\n', 'has no package table'),
                                   ('not rooted', 'version = 4\n\n[[package]]\nname = "regen-c"\nversion = "1.0.0"\n',
                                    'does not name the crate itself'),
                                   ('incomplete', 'version = 4\n\n[[package]]\nname = "regen-a"\nversion = "1.0.0"\n'
                                    'dependencies = ["missing"]\n', 'has no entry for it')]:
            with self.subTest(name):
                raw = support.crate_archive('regen-a', '1.0.0', self.fixture.commit, 'a')
                files = {}
                with support.tarfile.open(fileobj=io.BytesIO(raw), mode='r:gz') as tar:
                    for member in tar:
                        files[member.name] = tar.extractfile(member).read()
                files['regen-a-1.0.0/Cargo.lock'] = lock.encode()
                markers, error, _ = self.publish(files=dict(self.fixture.files, **{'regen-a-1.0.0.crate': support.tar_gz(files)}))
                self.assertEqual(markers, [])
                self.assertIn(reason, error)

    def test_the_hold_refuses_at_each_entry_point(self):
        inventory = support.inventory_bytes(self.fixture.files, self.fixture.children(), self.fixture.commit)
        env = self.fixture.env(inventory, self.fixture.bundle(inventory), [A], registry=self.registry,
                               release=self.fixture.recorded_draft(inventory))
        out = io.StringIO()
        with patch.dict(os.environ, env, clear=True), contextlib.redirect_stdout(out), \
                patch.object(release, 'CRATES_HELD', True), patch.object(release, 'ROOT', self.fixture.root):
            dispatch = inv.dispatch_from_env()
            sealed = self.fixture.tmp / 'sealed-held'
            inventory_read = inv.fetch_bundle(dispatch, support.REPO, sealed)
            for name, call in [('gate', release.gate), ('preflight', lambda: release.preflight_crates(dispatch, inventory_read, sealed)),
                               ('writer', lambda: release.publish_crates(sealed, support.TOKEN))]:
                with self.subTest(name), self.assertRaisesRegex(inv.Stop, 'crate children are held'):
                    call()
        self.assertEqual(self.registry.uploads, [])
        self.assertEqual([r for r in self.registry.requests if r[0] == 'PUT'], [])

    def test_retry_after_is_read_case_insensitively_from_bounded_input(self):
        with patch.object(release.time, 'time', return_value=0):
            self.assertEqual(release.rate_limit_wait({'RETRY-AFTER': '30'}, 60), 31)
            self.assertEqual(release.rate_limit_wait({'retry-after': '9' * 20}, 60), 65)
            self.assertEqual(release.rate_limit_wait({'Retry-After': 'x' * 100}, 60), 65)
            self.assertEqual(release.rate_limit_wait({'Retry-After': '1', 'retry-after': '2'}, 60), 65)

    def test_rate_limit_waits_per_crate_are_bounded(self):
        self.registry.rate_limits, self.registry.retry_after = 50, '0'
        markers, error, out = self.publish([A])
        self.assertEqual(self.ends(markers), [(A, 'refused')])
        self.assertIn(f'after {release.MAX_RETRIES} waits', markers[-1][3])
        self.assertEqual(len(self.sleeps), release.MAX_RETRIES)

    def test_registry_override_is_loopback_only(self):
        for url in ('http://example.org', 'https://127.0.0.1:1', 'http://127.0.0.1:1/api'):
            with self.subTest(url=url), patch.dict(os.environ, RELEASE_REGISTRY_URL=url), \
                    self.assertRaisesRegex(ValueError, 'loopback stand-in'):
                release.Registry()
        with patch.dict(os.environ, {}, clear=True):
            self.assertEqual(release.Registry().api, 'https://crates.io/api/v1')


if __name__ == '__main__':
    unittest.main()
