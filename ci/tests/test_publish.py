# SPDX-License-Identifier: Apache-2.0
"""Publish dispatches end to end: the workflow's scripts against the provider, image and registry stand-ins."""
import json
import re
import subprocess
import sys
import tempfile
import unittest

import support
from registry import Registry

ALL = None
JOBS = ('gate', 'bundle', 'compare', 'preflight')


class Base(unittest.TestCase):
    assets_only = False

    def setUp(self):
        self.fixture = support.Fixture(self.enterContext(tempfile.TemporaryDirectory()), self.assets_only)
        self.registry = self.enterContext(Registry(token=support.TOKEN))

    def dispatch(self, children=ALL, files=None, reproducible=(), bundle_files=None, extra=None, **options):
        every = self.fixture.children()
        self.inventory = support.inventory_bytes(files or self.fixture.files, every, self.fixture.commit, reproducible)
        bundle = self.fixture.bundle(self.inventory, bundle_files, extra)
        ids = [c['id'] for c in every] if children is ALL else children
        if 'release-draft' not in ids and 'release' not in options:
            # A later dispatch of the version binds the release its first dispatch created for this inventory.
            options['release'] = self.fixture.recorded_draft(self.inventory)
        return self.fixture.env(self.inventory, bundle, ids, registry=self.registry, **options)

    def rules(self, *rules):
        (self.fixture.gh_root / 'fail.json').write_text(json.dumps(list(rules)))

    def assertNothingWritten(self):
        self.assertEqual(self.fixture.provider_writes(), [])
        self.assertEqual(self.fixture.oci_journal(), [])
        self.assertEqual(self.registry.uploads, [])

    def assertMarkers(self, run, children, outcome='applied', correlation=support.FIRST):
        self.assertEqual(run.marked('START', correlation), children)
        ends = [(m[1], m[2]) for m in run.markers(correlation) if m[0] == 'END']
        self.assertEqual(ends, [(c, outcome) for c in children])


class FullRelease(Base):
    def test_every_child_is_written_once_between_its_markers(self):
        env = self.dispatch()
        run = self.fixture.pipeline(env)
        self.assertEqual(run.codes, {**dict.fromkeys((*JOBS, 'assets', 'image'), 0), 'anonymous pull': 0, 'crates': 0},
                         run.log)
        children = [c['id'] for c in self.fixture.children()]
        self.assertMarkers(run, children)
        self.assertEqual(run.marked('SEND'), children)
        self.assertEqual(run.marked('FINISH'), ['assets', 'image', 'crates'])
        begin = [m for m in run.markers() if m[0] == 'BEGIN'][0]
        self.assertEqual(begin[1:3], ('assets', f'run={run.run_id}'))
        self.assertIn(f'inventory={support.sha256(self.inventory)}', begin[3])
        writes = self.fixture.provider_writes()
        self.assertEqual([w['op'] for w in writes], ['create-release', *['upload'] * 4, 'edit-release'])
        self.assertEqual(writes[-1]['fields'], {'draft': False})
        release = self.fixture.state.data['releases'][str(writes[0]['release'])]
        self.assertFalse(release['draft'])
        self.assertEqual([j['digest'] for j in self.fixture.oci_journal()], [self.fixture.manifest_digest])
        self.assertEqual([(n, v) for n, v, _ in self.registry.uploads], [('regen-a', '1.0.0'), ('regen-b', '1.0.0')])
        self.assertNotIn(support.TOKEN, run.log)

        # A later claim binds the existing release instead of selecting its creation.
        children = children[1:]
        again = self.fixture.env(self.inventory, json.loads(env['DISPATCH_INPUTS'])['bundle'], children, correlation=support.RESUME,
                                 release=writes[0]['release'], registry=self.registry)
        rerun = self.fixture.pipeline(again)
        self.assertEqual(set(rerun.codes.values()), {0}, rerun.log)
        self.assertMarkers(rerun, children, 'already-present-identical', support.RESUME)
        self.assertEqual(rerun.marked('SEND', support.RESUME), [])
        self.assertEqual(len(self.fixture.provider_writes()), 6)
        self.assertEqual(len(self.fixture.oci_journal()), 1)
        self.assertEqual(len(self.registry.uploads), 2)

    def test_each_request_arrives_after_its_send_line_and_is_read_back_before_its_end(self):
        run = self.fixture.pipeline(self.dispatch())
        events = run.events()
        writes = [(i, e) for i, e in enumerate(events) if (e['source'], e['op']) in
                  {('provider', 'create-release'), ('provider', 'upload'), ('provider', 'edit-release'),
                   ('image', 'copy'), ('registry', 'upload')}]
        self.assertEqual(len(writes), 9, events)
        kinds = {'create-release': 'release-draft', 'upload': 'asset:', 'edit-release': 'release-publish',
                 'copy': 'image', }
        for index, event in writes:
            with self.subTest(event=event):
                found = re.fullmatch(rf'SEND {support.FIRST} (\S+) 1', event['log'] or '')
                self.assertIsNotNone(found, f'request arrived after {event["log"]!r}')
                expected = 'crate:' if event['source'] == 'registry' else kinds[event['op']]
                self.assertTrue(found[1].startswith(expected), (found[1], expected))
                if event['op'] in ('upload', 'copy') and event['source'] != 'registry':
                    later = [e for e in events[index + 1:] if e['op'] in ('download', 'inspect')]
                    self.assertTrue(later and later[0]['log'] == event['log'], 'no read back before END')
        crate_reads = [e for e in events if e['source'] == 'registry' and e['op'] in ('index', 'download')
                       and (e['log'] or '').startswith(f'SEND {support.FIRST} crate:')]
        self.assertTrue(crate_reads)

    def test_tampered_extra_or_missing_bundle_member_stops_before_any_write(self):
        key = 'regen-a-1.0.0.crate'
        changed = dict(self.fixture.files, **{key: self.fixture.files[key][:-1] + bytes([self.fixture.files[key][-1] ^ 1])})
        missing = {k: v for k, v in self.fixture.files.items() if k != 'SHA256SUMS'}
        for name, options, reason in [
                ('tampered', {'bundle_files': changed}, f'bundle member {key} has provider digest'),
                ('extra', {'extra': {'notes.txt': b'x'}}, 'bundle member notes.txt is not in the inventory'),
                ('missing', {'bundle_files': missing}, 'bundle lacks SHA256SUMS')]:
            with self.subTest(name):
                run = self.fixture.pipeline(self.dispatch(**options))
                self.assertNotEqual(run.codes['bundle'], 0)
                self.assertNotIn('compare', run.codes)
                self.assertIn(reason, run.log)
                self.assertEqual(run.marked('START'), [])
                self.assertNothingWritten()

    def test_crates_only_dispatch_still_verifies_the_whole_bundle(self):
        name = support.ARCHIVES[0]
        changed = dict(self.fixture.files, **{name: b'other bytes'})
        run = self.fixture.pipeline(self.dispatch(['crate:regen-a@1.0.0'], bundle_files=changed))
        self.assertIn(f'bundle member {name} is incomplete or has the wrong length', run.log)
        self.assertNothingWritten()
        run = self.fixture.pipeline(self.dispatch(['crate:regen-a@1.0.0']))
        self.assertEqual(run.codes, {**dict.fromkeys(JOBS, 0), 'crates': 0}, run.log)
        self.assertMarkers(run, ['crate:regen-a@1.0.0'])
        self.assertEqual(self.fixture.provider_writes(), [])

    def test_destination_holding_other_bytes_stops_before_the_first_release_effect(self):
        layout, digest = support.oci_layout(b'other layer')
        (self.fixture.tmp / 'other.tar').write_bytes(layout)
        subprocess.run([sys.executable, '-B', str(support.STANDINS / 'skopeo.py'), 'copy', '--preserve-digests',
                        f'oci-archive:{self.fixture.tmp / "other.tar"}', f'docker://{support.IMAGE}'], check=True,
                       env={**support.os.environ, 'STANDIN_OCI_ROOT': str(self.fixture.oci_root)})
        run = self.fixture.pipeline(self.dispatch())
        self.assertNotEqual(run.codes['preflight'], 0)
        self.assertIn('never move the tag', run.log)
        self.assertNotIn('assets', run.codes)
        self.assertEqual(run.marked('BEGIN'), [])
        self.assertEqual(self.fixture.provider_writes(), [])
        self.assertEqual(len(self.fixture.oci_journal()), 1)
        self.registry.hold('regen-b', '1.0.0', b'other archive')
        (self.fixture.oci_root / 'ghcr.io').rename(self.fixture.tmp / 'moved')
        run = self.fixture.pipeline(self.dispatch())
        self.assertNotEqual(run.codes['preflight'], 0)
        self.assertIn('crate:regen-b@1.0.0: the index lists checksum', run.log)
        self.assertEqual(self.fixture.provider_writes(), [])
        self.assertEqual(self.registry.uploads, [])


    def test_an_image_that_is_not_one_local_manifest_stops_in_the_preflight(self):
        import test_image
        layout, digest = test_image.Members('test_only_one_local_platform_manifest_is_accepted').manifest_variant(
            lambda manifest: manifest.update(layers=None))
        files = dict(self.fixture.files, **{f'regen-{support.VERSION}-image.oci.tar': layout})
        children = self.fixture.children(files)
        for child in children:
            if child['id'] == 'image':
                child['manifest_digest'] = digest
        inventory = support.inventory_bytes(files, children, self.fixture.commit)
        run = self.fixture.pipeline(self.fixture.env(inventory, self.fixture.bundle(inventory, files),
                                                     [c['id'] for c in children], registry=self.registry))
        self.assertNotEqual(run.codes['preflight'], 0, run.log)
        self.assertIn('the manifest has no layer list', run.log)
        self.assertNotIn('assets', run.codes)
        self.assertEqual(self.fixture.provider_writes(), [])


    def test_transfer_must_be_a_separate_unpublished_release_with_unique_files(self):
        for fault, reason in [('destination', 'not the destination'), ('published', 'is published'),
                              ('duplicate', 'holds SHA256SUMS twice'), ('locator', 'wrong name')]:
            with self.subTest(fault=fault):
                env = self.dispatch()
                rid, aid = json.loads(env['DISPATCH_INPUTS'])['bundle'].split('/')
                state = self.fixture.state
                if fault == 'destination':
                    state.data['releases'][rid]['tag_name'] = support.TAG
                elif fault == 'published':
                    state.data['releases'][rid]['draft'] = False
                elif fault == 'duplicate':
                    state.add_asset(rid, 'SHA256SUMS', self.fixture.files['SHA256SUMS'])
                else:
                    state.data['assets'][aid]['name'] = 'other.json'
                state.save()
                run = self.fixture.pipeline(env)
                self.assertIn(reason, run.log)
                self.assertEqual(list(run.codes), ['gate', 'bundle'])
                self.assertNothingWritten()

    def test_omitted_required_comparison_and_wrong_child_order_stop_the_bundle(self):
        for env, reason in [(self.dispatch(reproducible=[support.ARCHIVES[0]]), 'missing required comparison'),
                            (self.dispatch(['release-draft', 'asset:SHA256SUMS', 'asset:' + support.ARCHIVES[0]]),
                             'use inventory order')]:
            run = self.fixture.pipeline(env)
            self.assertIn(reason, run.log)
            self.assertEqual(list(run.codes), ['gate', 'bundle'])
            self.assertNothingWritten()

class Dispatch(Base):
    def test_checks_before_any_write_permitted_job(self):
        other = 'b' * 40
        for name, change, reason in [
                ('expired', {'expires': '2020-01-01T00:00:00Z'}, 'dispatch expired'),
                ('workflow digest', {'workflow_sha256': '0' * 64}, 'not the dispatched'),
                ('commit input', {'commit': other}, 'GITHUB_SHA'),
                ('wrong event', {'GITHUB_EVENT_NAME': 'push'}, 'workflow dispatch'),
                ('foreign workflow', {'GITHUB_WORKFLOW_REF': 'another/repo/.github/workflows/release.yml'}, 'running workflow'),
                ('workflow commit', {'GITHUB_WORKFLOW_SHA': other}, 'GITHUB_WORKFLOW_SHA'),
                ('malformed crate', {'children': 'release-draft,crate:nothing'}, 'not a child id'),
                ('malformed asset', {'children': 'release-draft,asset:a/b'}, 'not a child id'),
                ('creation after image', {'children': 'image,release-draft'}, 'use inventory order'),
                ('branch ref', {'GITHUB_REF': 'refs/heads/main'}, 'dispatch publish at refs/tags/v1.0.0'),
                ('re-run', {'GITHUB_RUN_ATTEMPT': '2'}, 'never re-run'),
                ('unknown child', {'children': 'release-draft,crate:nothing@1.0.0'}, None),
                ('no destination', {'children': 'asset:SHA256SUMS'}, 'give the id of the release for the tag')]:
            with self.subTest(name):
                env = self.dispatch()
                inputs = json.loads(env['DISPATCH_INPUTS'])
                inputs.update({k: v for k, v in change.items() if not k.startswith('GITHUB_')})
                env['DISPATCH_INPUTS'] = json.dumps(inputs)
                env.update({k: v for k, v in change.items() if k.startswith('GITHUB_')})
                run = self.fixture.pipeline(env)
                if reason:
                    self.assertNotEqual(run.codes['gate'], 0, run.log)
                    self.assertIn(reason, run.log)
                    self.assertEqual(list(run.codes), ['gate'])
                else:
                    self.assertNotEqual(run.codes['bundle'], 0, run.log)
                    self.assertIn('crate:nothing@1.0.0 is not a child of the inventory', run.log)
                self.assertNothingWritten()

    def test_tag_that_is_not_the_dispatched_commit(self):
        state = self.fixture.state
        state.set_tag(support.TAG, 'c' * 40)
        state.save()
        run = self.fixture.pipeline(self.dispatch())
        self.assertIn(f'tag v1.0.0 points to {"c" * 40}, not the dispatched commit', run.log)
        self.assertEqual(list(run.codes), ['gate'])
        self.assertNothingWritten()

    def test_crate_children_are_held_by_the_repository_code(self):
        self.assertIn('\nCRATES_HELD = True\n', (support.CI / 'release.py').read_text())
        held = support.Fixture(self.fixture.tmp / 'held', crates_held=True)
        every = held.children()
        inventory = support.inventory_bytes(held.files, every, held.commit)
        env = held.env(inventory, held.bundle(inventory), ['crate:regen-a@1.0.0'], registry=self.registry,
                       release=held.recorded_draft(inventory))
        run = held.pipeline(env)
        self.assertEqual(list(run.codes), ['gate'])
        self.assertIn('crate children are held', run.log)
        self.assertEqual(self.registry.uploads, [])

    def test_a_malformed_credential_never_reaches_any_output(self):
        for token in ('short', 'registry-credential-7f3a\n', 'registry credential with spaces 7f3a', 'cred\x07ential-7f3a-0000'):
            with self.subTest(token=repr(token)):
                summary = self.fixture.tmp / f'summary-{len(token)}'
                env = self.dispatch(['crate:regen-a@1.0.0'], CARGO_REGISTRY_TOKEN=token, GITHUB_STEP_SUMMARY=str(summary))
                run = self.fixture.pipeline(env)
                self.assertNotEqual(run.codes['crates'], 0, run.log)
                self.assertIn('the crates.io credential in the crate publishing environment is malformed', run.log)
                fragment = token.strip()[:12]
                self.assertNotIn(fragment, run.log)
                self.assertNotIn(fragment, summary.read_text() if summary.exists() else '')
                self.assertEqual(self.registry.uploads, [])

    def test_each_platform_compares_its_own_missing_archive(self):
        for target in support.inv.ARCHIVES:
            key = support.inv.archive_key(support.VERSION, target)
            with self.subTest(target=target):
                run = self.fixture.pipeline(self.dispatch(['release-draft'], reproducible=[key], rebuild=key),
                                            results={target: 'success'})
                self.assertIn(f'rebuild differs from the sealed bytes for {key}', run.log)
                self.assertNotEqual(run.codes['compare'], 0)
                self.assertNothingWritten()

    def test_later_success_does_not_clear_a_cancelled_or_failed_leg(self):
        keys = support.ARCHIVES
        env = self.dispatch(['release-draft'], reproducible=keys, rebuild=','.join(keys))
        rebuilt = self.fixture.tmp / 'rebuilt'
        (rebuilt / 'dist').mkdir(parents=True)
        for key in keys:
            (rebuilt / 'dist' / key).write_bytes(self.fixture.files[key])
        for status in ('cancelled', 'failure'):
            with self.subTest(status=status):
                results = dict.fromkeys(support.inv.ARCHIVES, 'success')
                results['x86_64-unknown-linux-gnu'] = status
                run = self.fixture.pipeline(env, rebuilt, results)
                self.assertNotEqual(run.codes['compare'], 0, run.log)
                self.assertNothingWritten()

    def test_requested_archive_without_a_matrix_row_stops_at_gate(self):
        path = self.fixture.root / 'ci/release-platforms.json'
        matrix = json.loads(path.read_text())
        key = support.inv.archive_key(support.VERSION, matrix.pop()['target'])
        path.write_text(json.dumps(matrix))
        run = self.fixture.pipeline(self.dispatch(['release-draft'], reproducible=[key], rebuild=key))
        self.assertEqual(list(run.codes), ['gate'])
        self.assertIn(f'{key}: expected one release platform', run.log)
        self.assertNothingWritten()

    def test_only_the_requested_archive_can_stop_the_writers(self):
        key = support.ARCHIVES[0]
        rebuilt = self.fixture.tmp / 'rebuilt'
        (rebuilt / 'dist').mkdir(parents=True)
        env = self.dispatch(['release-draft'], reproducible=[key], rebuild=key)
        results = dict.fromkeys(support.inv.ARCHIVES, 'failure')
        results['x86_64-unknown-linux-gnu'] = 'success'
        run = self.fixture.pipeline(env, rebuilt, results)
        self.assertNotEqual(run.codes['compare'], 0)
        self.assertNothingWritten()
        (rebuilt / 'dist' / key).write_bytes(self.fixture.files[key])
        run = self.fixture.pipeline(env, rebuilt, results)
        self.assertEqual(run.codes['assets'], 0, run.log)

    def test_rebuild_with_one_changed_byte_writes_nothing(self):
        key = 'regen-a-1.0.0.crate'
        rebuilt = self.fixture.tmp / 'rebuilt'
        (rebuilt / 'crate-archives').mkdir(parents=True)
        data = bytearray(self.fixture.files[key])
        data[len(data) // 2] ^= 1
        (rebuilt / 'crate-archives' / key).write_bytes(bytes(data))
        run = self.fixture.pipeline(self.dispatch(reproducible=[key], rebuild=key), rebuilt, {'crates': 'success'})
        self.assertEqual(run.outputs['rebuild_crates'], 'true')
        self.assertNotEqual(run.codes['compare'], 0)
        self.assertIn(f'rebuild differs from the sealed bytes for {key}; nothing is written', run.log)
        self.assertEqual(list(run.codes), ['gate', 'bundle', 'compare'])
        self.assertNothingWritten()
        # A required comparison whose rebuild did not succeed also stops every write.
        run = self.fixture.pipeline(self.dispatch(reproducible=[key], rebuild=key), rebuilt, {'crates': 'failure'})
        self.assertNotEqual(run.codes['compare'], 0)
        self.assertNothingWritten()
        # Undeclared equality is diagnostic only; only the sealed copy can ship.
        run = self.fixture.pipeline(self.dispatch(['crate:regen-a@1.0.0'], rebuild=key), rebuilt, {'crates': 'success'})
        self.assertEqual(run.codes['compare'], 0, run.log)
        self.assertIn('not declared, differs', run.log)
        self.assertEqual(self.registry.uploads[0][2], support.sha256(self.fixture.files[key]))


class ReleaseChildren(Base):
    assets_only = True
    FIVE = ['release-draft', 'asset:one.tar.gz', 'asset:two.zip', 'asset:SHA256SUMS', 'release-publish']

    def test_a_dispatch_of_two_of_five_writes_only_those(self):
        run = self.fixture.pipeline(self.dispatch(self.FIVE[:2]))
        self.assertEqual(run.codes, {**dict.fromkeys(JOBS, 0), 'assets': 0}, run.log)
        self.assertMarkers(run, self.FIVE[:2])
        begin, = [m for m in run.markers() if m[0] == 'BEGIN']
        self.assertTrue(begin[3].endswith('children=release-draft,asset:one.tar.gz'), begin)
        self.assertEqual([(w['op'], w.get('name')) for w in self.fixture.provider_writes()],
                         [('create-release', None), ('upload', 'one.tar.gz')])
        release, = [r for r in self.fixture.state.data['releases'].values() if r['tag_name'] == support.TAG]
        self.assertTrue(release['draft'])

    def test_upload_without_a_known_length_is_refused_by_the_provider_stand_in(self):
        state = self.fixture.state
        release = state.add_release(support.TAG, support.TAG, '', draft=True)
        state.save()
        result = subprocess.run(
            [sys.executable, '-B', str(support.STANDINS / 'gh.py'), 'api', '--method', 'POST', '--input', '-',
             f'https://uploads.github.com/repos/{support.REPO}/releases/{release}/assets?name=x'],
            input=b'data', capture_output=True, env={**support.os.environ, 'STANDIN_GH_STATE': str(self.fixture.gh_root)})
        self.assertEqual(result.returncode, 1)
        self.assertIn(b'Length Required', result.stderr)

    def test_stopped_run_is_settled_and_the_rest_written_once(self):
        # The fifth tag lookup fails: gate, bundle and two children have checked the tag; the third child stops.
        self.rules({'op': 'ref:tags/v1.0.0', 'skip': 4, 'status': 502, 'message': 'Bad Gateway'})
        env = self.dispatch(self.FIVE)
        run = self.fixture.pipeline(env)
        self.assertNotEqual(run.codes['assets'], 0)
        self.assertEqual(run.marked('START'), self.FIVE[:3])
        self.assertEqual([(m[1], m[2]) for m in run.markers() if m[0] == 'END'],
                         [('release-draft', 'applied'), ('asset:one.tar.gz', 'applied'), ('asset:two.zip', 'failed')])
        self.assertEqual(run.marked('SEND'), self.FIVE[:3])
        self.assertEqual(run.marked('FINISH'), ['assets'])
        verdicts, text = self.fixture.settle(env, run)
        self.assertEqual(verdicts, {'release-draft': 'applied', 'asset:one.tar.gz': 'applied', 'asset:two.zip': 'open',
                                    'asset:SHA256SUMS': 'open', 'release-publish': 'open'}, text)
        release = text.split('Destination release: ')[1].split()[0]
        second = self.fixture.env(self.inventory, json.loads(env['DISPATCH_INPUTS'])['bundle'], self.FIVE[2:], correlation=support.RESUME,
                                  release=release, registry=self.registry)
        run = self.fixture.pipeline(second)
        self.assertEqual(run.codes['assets'], 0, run.log)
        self.assertMarkers(run, self.FIVE[2:], correlation=support.RESUME)
        writes = self.fixture.provider_writes()
        self.assertEqual([(w['op'], w.get('name')) for w in writes],
                         [('create-release', None), ('upload', 'one.tar.gz'), ('upload', 'two.zip'),
                          ('upload', 'SHA256SUMS'), ('edit-release', None)])
        self.assertFalse(any(w['op'].startswith('delete') for w in self.fixture.state.writes()))
        self.assertFalse(self.fixture.state.data['releases'][release]['draft'])
        verdicts, _ = self.fixture.settle(second, run, release=release)
        self.assertEqual(set(verdicts.values()), {'applied'})

    def test_a_killed_run_is_settled_from_the_destinations(self):
        self.rules({'op': 'upload:one.tar.gz', 'how': 'interrupt'})
        env = self.dispatch(self.FIVE)
        run = self.fixture.pipeline(env)
        self.assertNotEqual(run.codes['assets'], 0)
        self.assertEqual(run.marked('START'), self.FIVE[:2])
        self.assertEqual(run.marked('FINISH'), [])
        verdicts, text = self.fixture.settle(env, run)
        self.assertEqual(verdicts, {'release-draft': 'applied', 'asset:one.tar.gz': 'applied', 'asset:two.zip': 'open',
                                    'asset:SHA256SUMS': 'open', 'release-publish': 'open'}, text)

    def test_lost_reply_and_provider_refusal(self):
        self.rules({'op': 'upload:one.tar.gz', 'how': 'drop'},
                   {'op': 'upload:two.zip', 'how': 'error', 'status': 422, 'message': 'Validation Failed'})
        env = self.dispatch(self.FIVE)
        run = self.fixture.pipeline(env)
        ends = [(m[1], m[2], m[3]) for m in run.markers() if m[0] == 'END']
        self.assertEqual(ends[1][:2], ('asset:one.tar.gz', 'applied'))
        self.assertIn('reply lost', ends[1][2])
        self.assertEqual(ends[2][:2], ('asset:two.zip', 'refused'))
        self.assertIn('Validation Failed (HTTP 422)', ends[2][2])
        self.assertEqual(run.marked('START'), self.FIVE[:3])
        self.assertEqual(run.marked('FINISH'), ['assets'])
        self.assertEqual([w.get('name') for w in self.fixture.provider_writes() if w['op'] == 'upload'], ['one.tar.gz'])
        verdicts, _ = self.fixture.settle(env, run)
        # The refused asset is not at the destination: it is open, and sending it again is harmless.
        self.assertEqual(verdicts['asset:two.zip'], 'open')
        self.assertEqual(verdicts['asset:one.tar.gz'], 'applied')

    def test_refused_draft_creation_stops_the_job(self):
        self.rules({'op': 'create-release', 'how': 'error', 'status': 403,
                    'message': 'Resource not accessible by integration'})
        run = self.fixture.pipeline(self.dispatch(self.FIVE))
        self.assertEqual(run.marked('START'), ['release-draft'])
        end, = [m for m in run.markers() if m[0] == 'END']
        self.assertEqual(end[:3], ('END', 'release-draft', 'refused'))
        self.assertIn('Resource not accessible by integration (HTTP 403)', end[3])
        self.assertEqual(self.fixture.provider_writes(), [])

    def sealed_draft(self, **change):
        state = self.fixture.state
        inventory = support.inventory_bytes(self.fixture.files, self.fixture.children(), self.fixture.commit)
        fields = {'tag': support.TAG, 'name': support.TAG, 'body': self.fixture.recorded_body(inventory),
                  'target': self.fixture.commit, **change}
        release = state.add_release(fields['tag'], fields['name'], fields['body'], draft=True, target=fields['target'])
        state.save()
        return release

    def test_destination_asset_with_other_bytes_is_never_replaced(self):
        release = self.sealed_draft()
        state = self.fixture.state
        state.add_asset(release, 'one.tar.gz', b'not the sealed archive')
        state.save()
        run = self.fixture.pipeline(self.dispatch(self.FIVE[1:3], release=release))
        self.assertNotEqual(run.codes['bundle'], 0)
        self.assertIn('asset:one.tar.gz: destination holds other bytes', run.log)
        self.assertEqual(run.marked('BEGIN'), [])
        self.assertEqual(self.fixture.provider_writes(), [])
        # Creating the draft again while one exists for the tag is refused: bind it by id instead.
        run = self.fixture.pipeline(self.dispatch(self.FIVE[:1]))
        self.assertIn(f'release {release} already exists for {support.TAG}; bind it by id', run.log)
        self.assertEqual(self.fixture.provider_writes(), [])

    def test_a_resumed_draft_must_carry_every_sealed_field(self):
        for field, value in [('body', 'Other notes'), ('name', 'Other title')]:
            with self.subTest(field=field):
                state = self.fixture.state
                state.data['releases'], state.data['assets'] = {}, {}
                state.save()
                release = self.sealed_draft(**{field: value})
                for name in ('one.tar.gz', 'two.zip', 'SHA256SUMS'):
                    state = self.fixture.state
                    state.add_asset(release, name, self.fixture.files[name])
                    state.save()
                run = self.fixture.pipeline(self.dispatch(['release-publish'], release=release))
                self.assertNotEqual(run.codes['bundle'], 0, run.log)
                self.assertIn(f'release {release} records inventory none' if field == 'body' else
                              f'release {release} differs from the sealed draft', run.log)
                self.assertTrue(self.fixture.state.data['releases'][str(release)]['draft'])

    def test_a_second_release_for_the_tag_is_held_before_any_write(self):
        release = self.sealed_draft()
        self.sealed_draft()
        run = self.fixture.pipeline(self.dispatch(['asset:one.tar.gz'], release=release))
        self.assertNotEqual(run.codes['bundle'], 0)
        self.assertIn('exist for v1.0.0; hold the run', run.log)
        self.assertEqual(self.fixture.provider_writes(), [])

    def test_an_asset_only_resume_validates_every_existing_asset(self):
        release = self.sealed_draft()
        state = self.fixture.state
        state.add_asset(release, 'two.zip', b'not sealed')
        state.save()
        run = self.fixture.pipeline(self.dispatch(['asset:one.tar.gz'], release=release))
        self.assertNotEqual(run.codes['bundle'], 0)
        self.assertIn('asset:two.zip: destination holds other bytes', run.log)
        self.assertEqual(self.fixture.provider_writes(), [])

    def test_publication_is_read_back_and_a_concurrent_edit_is_held(self):
        release = self.sealed_draft()
        for name in ('one.tar.gz', 'two.zip', 'SHA256SUMS'):
            state = self.fixture.state
            state.add_asset(release, name, self.fixture.files[name])
            state.save()
        self.rules({'op': f'edit-release:{release}', 'how': 'tamper'})
        env = self.dispatch(['release-publish'], release=release)
        run = self.fixture.pipeline(env)
        end, = [m for m in run.markers() if m[0] == 'END']
        self.assertEqual(end[:3], ('END', 'release-publish', 'failed'))
        self.assertIn('read back differs from the sealed release', end[3])
        verdicts, _ = self.fixture.settle(env, run, release=release)
        self.assertEqual(verdicts, {'release-publish': 'held'})

    def test_publication_needs_the_whole_asset_set_before_any_write(self):
        run = self.fixture.pipeline(self.dispatch(['release-draft', 'asset:one.tar.gz', 'release-publish']))
        self.assertNotEqual(run.codes['bundle'], 0)
        self.assertIn('release-publish: the release would lack SHA256SUMS, two.zip', run.log)
        self.assertEqual(self.fixture.provider_writes(), [])


class OneInventoryPerVersion(Base):
    """Once anything of a version was written, its release records the inventory, and only that one proceeds."""

    def other_files(self):
        name = support.ARCHIVES[0]
        files = dict(self.fixture.files, **{name: b'a corrected archive'})
        files['SHA256SUMS'] = ''.join(f'{support.sha256(v)}  {k}\n' for k, v in sorted(files.items())
                                      if k.endswith(('.tar.gz', '.zip')) and 'image' not in k).encode()
        return files

    def test_another_inventory_for_the_version_is_refused_before_any_write(self):
        first = self.fixture.pipeline(self.dispatch(['release-draft', f'asset:{support.ARCHIVES[1]}']))
        self.assertEqual(first.codes['assets'], 0, first.log)
        release = first.outputs['release']
        recorded = self.inventory
        body = self.fixture.state.data['releases'][release]['body']
        self.assertEqual(body, f'Project 1.0.0\n\nInventory: sha256:{support.sha256(recorded)}')
        writes = len(self.fixture.provider_writes())
        files = self.other_files()
        for children in ([f'asset:{support.ARCHIVES[0]}'], ['image'], ['crate:regen-a@1.0.0']):
            with self.subTest(children=children):
                run = self.fixture.pipeline(self.dispatch(children, files=files, bundle_files=files, release=release))
                self.assertNotEqual(run.codes['bundle'], 0, run.log)
                self.assertIn(f'records inventory {support.sha256(recorded)}, not', run.log)
                self.assertIn('a correction is a new version', run.log)
                self.assertEqual(len(self.fixture.provider_writes()), writes)
                self.assertEqual(self.fixture.oci_journal(), [])
                self.assertEqual(self.registry.uploads, [])
        # The same inventory resumes.
        run = self.fixture.pipeline(self.dispatch(['image', 'crate:regen-a@1.0.0'], release=release))
        self.assertEqual((run.codes['image'], run.codes['crates']), (0, 0), run.log)

    def test_a_replayed_copy_of_the_sealed_layout_after_a_refused_inventory_keeps_the_sealed_digest(self):
        first = self.fixture.pipeline(self.dispatch(['release-draft', 'image']))
        self.assertEqual(first.codes['image'], 0, first.log)
        release = first.outputs['release']
        other_layout, other_digest = support.oci_layout(b'other layer')
        files = dict(self.fixture.files, **{f'regen-{support.VERSION}-image.oci.tar': other_layout})
        children = self.fixture.children(files)
        for child in children:
            if child['id'] == 'image':
                child['manifest_digest'] = other_digest
        inventory = support.inventory_bytes(files, children, self.fixture.commit)
        env = self.fixture.env(inventory, self.fixture.bundle(inventory, files), ['image'], release=release,
                               registry=self.registry)
        run = self.fixture.pipeline(env)
        self.assertNotEqual(run.codes['bundle'], 0)
        # A replay of the first run's copy, after the other inventory was refused: it carries the sealed layout.
        (self.fixture.tmp / 'late.tar').write_bytes(self.fixture.layout)
        subprocess.run([sys.executable, '-B', str(support.STANDINS / 'skopeo.py'), 'copy', '--preserve-digests',
                        f'oci-archive:{self.fixture.tmp / "late.tar"}', f'docker://{support.IMAGE}'], check=True,
                       env={**support.os.environ, 'STANDIN_OCI_ROOT': str(self.fixture.oci_root)})
        self.assertEqual({j['digest'] for j in self.fixture.oci_journal()}, {self.fixture.manifest_digest})
        verdicts, _ = self.fixture.settle(env, first, children='image', release=release, of_run=1)
        self.assertEqual(verdicts, {'image': 'applied'})
        self.assertNotEqual(other_digest, self.fixture.manifest_digest)

    def test_a_lost_reply_to_the_draft_creation_is_settled_by_the_listing(self):
        self.rules({'op': 'create-release', 'how': 'drop'})
        env = self.dispatch(['release-draft', f'asset:{support.ARCHIVES[0]}'])
        run = self.fixture.pipeline(env)
        self.assertEqual([(m[1], m[2]) for m in run.markers() if m[0] == 'END'], [('release-draft', 'failed')])
        verdicts, text = self.fixture.settle(env, run)
        self.assertEqual(verdicts['release-draft'], 'applied', text)
        bound = text.split('Destination release: ')[1].split()[0]
        # Dispatching the creation again is refused: the release must be bound by its id.
        again = self.fixture.pipeline(self.dispatch(['release-draft', f'asset:{support.ARCHIVES[0]}']))
        self.assertIn(f'release {bound} already exists for {support.TAG}; bind it by id', again.log)
        # A stray second draft for the tag is held, and the bound one is named.
        state = self.fixture.state
        state.add_release(support.TAG, support.TAG, 'Project 1.0.0', draft=True)
        state.save()
        verdicts, text = self.fixture.settle(env, run)
        self.assertEqual(verdicts['release-draft'], 'held', text)
        self.assertIn(f'Only release {bound} records this inventory; the duplicate binding stays held', text)
        held = self.fixture.pipeline(self.dispatch([f'asset:{support.ARCHIVES[0]}'], release=bound))
        self.assertIn(f'Only release {bound} records this inventory', held.log)

    def test_two_drafts_with_the_same_record_cannot_be_told_apart_by_it(self):
        inventory = support.inventory_bytes(self.fixture.files, self.fixture.children(), self.fixture.commit)
        state = self.fixture.state
        first = state.add_release(support.TAG, support.TAG, self.fixture.recorded_body(inventory), draft=True)
        second = state.add_release(support.TAG, support.TAG, self.fixture.recorded_body(inventory), draft=True)
        state.save()
        env = self.dispatch([f'asset:{support.ARCHIVES[0]}'], release=first)
        run = self.fixture.pipeline(env)
        self.assertNotEqual(run.codes['bundle'], 0)
        self.assertIn(f'Releases {first}, {second} all record this inventory, so the record cannot tell them apart', run.log)
        verdicts, text = self.fixture.settle(env, run, children='', release=first)
        self.assertEqual({v for c, v in verdicts.items() if c.startswith(('release', 'asset'))}, {'held'})
        self.assertIn('the record cannot tell them apart', text)
        self.assertEqual(self.fixture.provider_writes(), [])

    def test_settle_resolves_the_binding_once_for_any_selection(self):
        inventory = support.inventory_bytes(self.fixture.files, self.fixture.children(), self.fixture.commit)
        self.rules({'op': 'create-release', 'how': 'error', 'status': 500})
        env = self.dispatch(['release-draft'])
        run = self.fixture.pipeline(env)
        self.assertEqual(self.fixture.provider_writes(), [])
        # No release yet: publication is held (there is no draft to publish), the rest open; crates stay out
        # of the advice while they are held, as in the repository.
        script = self.fixture.root / 'ci' / 'release.py'
        script.write_text(script.read_text().replace('\nCRATES_HELD = False\n', '\nCRATES_HELD = True\n'))
        verdicts, text = self.fixture.settle(env, run, children='')
        self.assertEqual(verdicts['release-publish'], 'held', text)
        self.assertEqual(verdicts['release-draft'], 'open')
        self.assertIn('Destination release: none yet', text)
        self.assertIn('Do not start a second run by hand', text)
        # A release that records another inventory: held, and no dispatch is advised, also for image or crates.
        state = self.fixture.state
        other = state.add_release(support.TAG, support.TAG, 'Project 1.0.0\n\nInventory: sha256:' + 'f' * 64, draft=True)
        state.save()
        for selection in ('image', 'crate:regen-a@1.0.0'):
            with self.subTest(selection):
                verdicts, text = self.fixture.settle(env, run, children=selection)
                self.assertIn(f'Destination release: held: release {other} records inventory {"f" * 64}', text)
                self.assertNotIn('Dispatch again', text)
        # An explicit release id that cannot be read is held, with its advice, not a crash.
        state = self.fixture.state
        state.data['releases'] = {}
        state.save()
        verdicts, text = self.fixture.settle(env, run, children='', release='999999')
        self.assertIn('Destination release: held: release 999999 is not the release for v1.0.0', text)
        self.assertEqual(verdicts['release-publish'], 'held')
        self.assertIsNotNone(inventory)

    def test_settle_reads_the_bound_release_before_calling_publication_open(self):
        release = self.fixture.recorded_draft(support.inventory_bytes(self.fixture.files, self.fixture.children(),
                                                                      self.fixture.commit))
        env = self.dispatch(['release-publish'], release=release)
        run = self.fixture.pipeline(env)
        verdicts, _ = self.fixture.settle(env, run, release=release)
        self.assertEqual(verdicts, {'release-publish': 'open'})
        state = self.fixture.state
        state.add_asset(release, support.ARCHIVES[0], b'not the sealed archive')
        state.save()
        verdicts, text = self.fixture.settle(env, run, release=release)
        self.assertEqual(verdicts, {'release-publish': 'held'}, text)
        state = self.fixture.state
        state.data['releases'][str(release)]['body'] = 'Project 1.0.0'
        state.save()
        verdicts, text = self.fixture.settle(env, run, release=release)
        self.assertEqual(verdicts, {'release-publish': 'held'}, text)
        self.assertIn('records inventory none', text)
        conflict = {**env, 'GITHUB_REPOSITORY': 'someone/else'}
        with self.assertRaisesRegex(AssertionError, 'GITHUB_REPOSITORY names someone/else'):
            self.fixture.settle(conflict, run, release=release)


class Settlement(Base):
    """Settlement reads every destination: applied, open (may be sent again) or held. Logs decide nothing."""

    def setUp(self):
        super().setUp()
        # The assets job stops before its third child; image and crates never start.
        self.rules({'op': 'ref:tags/v1.0.0', 'skip': 4, 'status': 502, 'message': 'Bad Gateway'})
        self.env = self.dispatch()
        self.run_ = self.fixture.pipeline(self.env)

    def test_destinations_decide(self):
        verdicts, text = self.fixture.settle(self.env, self.run_)
        self.assertEqual(verdicts['release-draft'], 'applied')
        self.assertEqual(verdicts[f'asset:{support.ARCHIVES[0]}'], 'applied')
        self.assertEqual([c for c, v in verdicts.items() if v == 'open'],
                         [c['id'] for c in self.fixture.children()][2:], text)
        # The open children are dispatched again; whatever arrived already arrives identical, or not at all.
        release = text.split('Destination release: ')[1].split()[0]
        again = self.fixture.env(self.inventory, json.loads(self.env['DISPATCH_INPUTS'])['bundle'],
                                 [c['id'] for c in self.fixture.children()][2:], correlation=support.RESUME,
                                 release=release, registry=self.registry)
        run = self.fixture.pipeline(again)
        self.assertEqual(run.codes.get('crates'), 0, run.log)
        verdicts, _ = self.fixture.settle(self.env, run, release=release)
        self.assertEqual(set(verdicts.values()), {'applied'})

    def test_other_bytes_a_second_release_or_an_unreadable_destination_are_held(self):
        state = self.fixture.state
        release = next(r for r in state.data['releases'].values() if r['tag_name'] == support.TAG)
        state.add_asset(release['id'], support.ARCHIVES[1], b'other bytes')
        state.save()
        verdicts, _ = self.fixture.settle(self.env, self.run_, release=release['id'])
        self.assertEqual(verdicts[f'asset:{support.ARCHIVES[1]}'], 'held')
        state = self.fixture.state
        state.add_release(support.TAG, support.TAG, f'Project {support.VERSION}', draft=True)
        state.save()
        verdicts, _ = self.fixture.settle(self.env, self.run_)
        self.assertEqual({v for c, v in verdicts.items() if c.startswith(('release', 'asset'))}, {'held'})
        self.registry.hold('regen-a', support.VERSION, self.fixture.files['regen-a-1.0.0.crate'])
        self.registry.crates['regen-a'][support.VERSION]['visible_after'] = 10
        verdicts, text = self.fixture.settle(self.env, self.run_, children='crate:regen-a@1.0.0')
        self.assertEqual(verdicts, {'crate:regen-a@1.0.0': 'held'}, text)
        self.assertIn('the index does not list it yet', text)


if __name__ == '__main__':
    unittest.main()
