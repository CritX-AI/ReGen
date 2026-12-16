# SPDX-License-Identifier: Apache-2.0
import json
from pathlib import Path
import runpy
import tempfile
import unittest


DRIVER = runpy.run_path(str(Path(__file__).with_name('measure-site-capacity.py')))


class SiteCapacityBoundary(unittest.TestCase):
    def test_adjacent_probes_include_odd_page_counts(self):
        def sample(pages):
            row = dict(pages=pages)
            if pages > 37:
                row['refusal'] = dict(budget='report_bytes')
            return row

        success, failure = DRIVER['exact_boundary'](sample, 128)
        self.assertEqual((success['pages'], failure['pages']), (37, 38))

    def test_unrelated_refusals_do_not_establish_a_complete_boundary(self):
        renderer = ('regen: complete site evidence provenance_bytes: observed 101 bytes; '
                    'allowed 100 bytes; use --evidence summary to build without the complete record')
        archive = ('regen: complete/page-report needs at least 201 bytes; spool_bytes limit 200 bytes; '
                   'use --capacity large or --evidence summary. Previous output unchanged.')
        classify = DRIVER['evidence_refusal']
        self.assertEqual(classify(dict(exit_code=5, stderr=renderer)),
                         dict(budget='provenance_bytes', observed_bytes=101, allowed_bytes=100))
        self.assertEqual(classify(dict(exit_code=5, stderr=archive)),
                         dict(budget='spool_bytes', observed_bytes=201, allowed_bytes=200))
        for exit_code, diagnostic in [
            (-9, renderer),
            (5, renderer.replace('provenance_bytes', 'output_bytes')),
            (5, renderer.replace('101 bytes', '100 bytes')),
            (5, renderer.replace('--evidence summary', 'try again')),
        ]:
            with self.subTest(exit_code=exit_code, diagnostic=diagnostic):
                self.assertIsNone(classify(dict(exit_code=exit_code, stderr=diagnostic)))

    def test_odd_fixture_targets_existing_routes(self):
        with tempfile.TemporaryDirectory() as area:
            root = Path(area) / 'site'
            DRIVER['GENERATE'](root, 5, bilingual=False)
            config = json.loads((root / 'site.json').read_bytes())
            routes = {'/' + (page['slug'] + '/' if page['slug'] else '') for page in config['pages']}
            self.assertEqual(routes, {'/', '/en-1/', '/en-2/', '/en-3/', '/en-4/'})
            for page in config['pages']:
                data = json.loads((root / page['data']).read_bytes())
                self.assertIn(data['next'], routes)
