# SPDX-License-Identifier: Apache-2.0
"""Shared bytes: producer checks, then the actual workflow mapping into the gate."""
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import support
import release
import release_assets
import yaml_subset

CONTRACT = Path(__file__).with_name('contract')
WORKFLOW = yaml_subset.load((support.ROOT / support.inv.WORKFLOW).read_text('utf-8'))


def wire(value):
    return (json.dumps(value, sort_keys=True, separators=(',', ':')) + '\n').encode('utf-8')


def produced(fixture):
    sealed = fixture.tmp / 'sealed'
    sealed.mkdir()
    for key, data in fixture.files.items():
        (sealed / key).write_bytes(data)
    with patch.object(release, 'ROOT', fixture.root):
        release.make_inventory(sealed, support.VERSION, fixture.commit, support.REPO, [support.ARCHIVES[0]])
    data = (sealed / 'inventory.json').read_bytes()
    inventory = support.inv.load_inventory(data)
    env = fixture.env(data, '12/34', ['release-draft'], rebuild=support.ARCHIVES[0])
    with patch.dict(os.environ, env, clear=True):
        release_assets.publish(support.inv.dispatch_from_env(), inventory, sealed, fixture.root, support.REPO)
    creation, = fixture.provider_writes()
    return data, wire(creation['fields'])


class Contract(unittest.TestCase):
    def setUp(self):
        self.fixture = support.Fixture(self.enterContext(tempfile.TemporaryDirectory()), contract=True)
        self.enterContext(patch.object(release, 'ROOT', self.fixture.root))

    def test_inventory_and_destination_fields_are_the_writers_bytes(self):
        data, fields = produced(self.fixture)
        self.assertEqual(data, (CONTRACT / 'inventory.json').read_bytes())
        self.assertEqual(fields, (CONTRACT / 'destination.json').read_bytes())
        inventory = support.inv.load_inventory(data)
        record = json.loads(fields)
        self.assertTrue(record['body'].endswith('\n\nInventory: sha256:' + inventory.digest))
        for body in ('other notes' + record['body'], record['body'] + '\n', record['body'] + ' suffix'):
            self.assertEqual(release_assets.field_differences({**record, 'body': body}, inventory), ['body'])

    def gate(self, request):
        inputs = request['inputs']
        env = self.fixture.env(b'', '', [])
        del env['DISPATCH_INPUTS']
        ref = request['ref']
        env['GITHUB_REF'] = ref if ref.startswith('refs/') else ('refs/tags/' if ref == support.TAG else 'refs/heads/') + ref
        env['GITHUB_WORKFLOW_REF'] = f'{support.REPO}/{support.inv.WORKFLOW}@{env["GITHUB_REF"]}'
        output = self.fixture.tmp / 'outputs'
        output.write_text('')
        env['GITHUB_OUTPUT'] = str(output)
        mapping = {k: v for k, v in WORKFLOW['env'].items() if v == '${{ toJSON(github.event.inputs) }}'}
        env.update({k: json.dumps(inputs) for k in mapping})
        title = WORKFLOW['run-name'].replace('${{ inputs.correlation }}', inputs['correlation'])
        self.assertEqual(title.split()[-1], inputs['correlation'])
        with patch.dict(os.environ, env, clear=True):
            release.gate()
            values = dict(line.split('=', 1) for line in output.read_text().splitlines())
            self.assertEqual(WORKFLOW['jobs']['gate']['outputs'],
                             {k: '${{ steps.check.outputs.' + k + ' }}' for k in values})
            return support.inv.dispatch_from_env(), values

    def test_both_dispatch_requests_through_the_gate(self):
        data = (CONTRACT / 'inventory.json').read_bytes()
        inventory = support.inv.load_inventory(data)
        for name, start in [('first-publish', 0), ('partial-resume', 2)]:
            with self.subTest(name=name):
                raw = (CONTRACT / (name + '.json')).read_bytes()
                request = json.loads(raw)
                self.assertEqual(raw, wire(request))
                self.assertEqual(set(request), {'inputs', 'ref'})
                self.assertEqual(set(request['inputs']), set(WORKFLOW['on']['workflow_dispatch']['inputs']))
                with patch.object(release, 'CRATES_HELD', True), self.assertRaisesRegex(release.Stop, 'crate children are held'):
                    self.gate(request)
                dispatch, values = self.gate(request)
                self.assertEqual([row['target'] for row in json.loads(values.pop('platforms'))], ['x86_64-unknown-linux-gnu'])
                self.assertEqual(values, dict(assets='true', image='true', crates='true',
                                              rebuild_archives='true', rebuild_crates='false'))
                self.assertEqual(dispatch.inventory_digest, inventory.digest)
                support.inv.check_inventory_binding(inventory, dispatch, inventory.repository)
                self.assertEqual(support.inv.select(inventory, dispatch), inventory.children[start:])

    def test_rehearsal_and_unknown_or_contradictory_inputs(self):
        first = json.loads((CONTRACT / 'first-publish.json').read_bytes())
        inputs = {k: first['inputs'][k] for k in ('version', 'correlation', 'commit', 'workflow_sha256')}
        inputs['mode'] = 'rehearse'
        with patch.object(support.inv, 'peel_tag', side_effect=AssertionError('rehearsal read the version tag')):
            for ref, optional in [('main', {}), ('ci/all/test', {'draft': None, 'rebuild': None})]:
                with self.subTest(ref=ref):
                    dispatch, values = self.gate(dict(ref=ref, inputs=inputs | optional))
                    self.assertEqual(dispatch.mode, 'rehearse')
                    self.assertCountEqual([row['target'] for row in json.loads(values.pop('platforms'))], support.inv.ARCHIVES)
                    self.assertEqual(values, dict(assets='false', image='false', crates='false',
                                                  rebuild_archives='false', rebuild_crates='false'))
            for ref in ('refs/tags/main', first['ref'], 'main-preview', 'ci/all/', 'ci/linux/test'):
                with self.subTest(ref=ref), self.assertRaisesRegex(release.Stop, 'main or a ci/all/ branch'):
                    self.gate(dict(ref=ref, inputs=inputs))
            with self.assertRaisesRegex(release.Stop, 'dispatch publish at refs/tags/'):
                self.gate(dict(ref='main', inputs=first['inputs']))
        resume = json.loads((CONTRACT / 'partial-resume.json').read_bytes())
        for change, error in [({'children': 'release-draft,' + resume['inputs']['children']}, 'must be empty'),
                              ({'draft': resume['inputs']['bundle'].split('/')[0]}, 'must not be the transfer')]:
            with self.subTest(change=change), self.assertRaisesRegex(ValueError, error):
                self.gate({**resume, 'inputs': {**resume['inputs'], **change}})
        for key in ('workflow_digest', 'inventory_digest', 'release', 'unknown'):
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, 'unknown dispatch input'):
                self.gate(dict(ref=first['ref'], inputs={**inputs, key: ''}))
        for key in ('expires', 'children', 'draft', 'inventory_sha256', 'rebuild', 'bundle'):
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, 'publication inputs'):
                self.gate(dict(ref=first['ref'], inputs={**inputs, key: '1'}))
