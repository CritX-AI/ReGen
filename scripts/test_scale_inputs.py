# SPDX-License-Identifier: Apache-2.0
import csv
import io
import json
import os
from pathlib import Path
import signal
import sys
import tempfile
import tomllib
import unittest
from unittest.mock import patch
import xml.etree.ElementTree as ET

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'examples/transformations'))
import scale_inputs as scale
import scale as driver
from scale import sample


class ScaleInputs(unittest.TestCase):
    def sample(self, fmt, **options):
        buf = io.StringIO(newline='')
        scale.generate(buf, fmt, 'small', **options)
        return buf.getvalue()

    def test_population_and_references(self):
        needs = json.loads(self.sample('needs-json'))['versions']['1']
        self.assertEqual(len(needs['needs']), needs['needs_amount'])
        for need in needs['needs'].values():
            self.assertTrue(set(need['verifies']) <= needs['needs'].keys())
        for fmt in ('xhtml', 'xml'):
            self.assertEqual(len(ET.fromstring(self.sample(fmt)).findall('.//{*}p')), 8)
        reqif = ET.fromstring(self.sample('reqif'))
        objects = {o.attrib['IDENTIFIER'] for o in reqif.findall('.//{*}SPEC-OBJECT')}
        self.assertEqual(len(objects), 8)
        self.assertTrue(all(ref.text in objects for ref in reqif.findall('.//{*}SPEC-OBJECT-REF')))
        self.assertIsNotNone(reqif.find('.//{*}SPEC-HIERARCHY/{*}CHILDREN/{*}SPEC-HIERARCHY'))
        self.assertIsNotNone(reqif.find('.//{*}object'))
        api = json.loads(self.sample('sysml-json'))
        ids = {e['@id'] for e in api}
        self.assertEqual(len(ids), len(api))
        self.assertTrue(all(e['documentedElement']['@id'] in ids for e in api if e['@type'] == 'Documentation'))

    def test_equivalent_records_and_seed(self):
        lines = [json.loads(s) for s in self.sample('jsonl').splitlines()]
        self.assertEqual(json.loads(self.sample('json', variant='array')), lines)
        # TOML has no null; the records bound for TOML carry none.
        plain = [{k: v for k, v in line.items() if v is not None} for line in lines]
        self.assertEqual(tomllib.loads(self.sample('toml'))['module']['requirements'], plain)
        document = json.loads(self.sample('json'))
        while 'requirements' not in document:
            document = document['module']
        self.assertEqual(document['requirements'], plain)
        texts = [t for t in self.sample('yaml').split('      text: |-\n        ')[1:]]
        self.assertEqual([t.partition('\n')[0] for t in texts], [line['text'] for line in lines])
        self.assertEqual([r['id'] for r in csv.DictReader(io.StringIO(self.sample('csv')))], [r['id'] for r in lines])
        for fmt in scale.COUNTS:
            with self.subTest(fmt=fmt):
                self.assertEqual(self.sample(fmt), self.sample(fmt))
                self.assertNotEqual(self.sample(fmt), self.sample(fmt, seed=2))

    def test_dictionary_width_is_independent_of_population(self):
        root = ET.fromstring(self.sample('reqif', width=432, count=3))
        definitions = [e for e in root.iter() if e.tag.split('}')[-1].startswith('ATTRIBUTE-DEFINITION-') and 'IDENTIFIER' in e.attrib]
        self.assertEqual(len(definitions), 432)
        self.assertEqual(len(root.findall('.//{*}SPEC-OBJECT')), 3)
        table = list(csv.reader(io.StringIO(self.sample('csv', width=60, count=2))))
        self.assertEqual([len(r) for r in table], [60, 60, 60])

    def test_engineering_shapes(self):
        for line in map(json.loads, self.sample('jsonl').splitlines()):
            self.assertIsInstance(line['valid'], bool)
            self.assertIsInstance(line['reading'], float)
            self.assertIsNone(line['waived'])
        # Block style throughout: no flow mapping, every text a literal block scalar.
        yaml = self.sample('yaml')
        self.assertNotIn('{', yaml)
        self.assertEqual(yaml.count('text: |-'), 8)
        self.assertIn('      verifies:\n        - R', yaml)
        self.assertIn('      valid: ', yaml)
        root = ET.fromstring(self.sample('reqif', width=9))
        for spec in root.findall('.//{*}SPEC-OBJECT'):
            refs = {e.text for e in spec.iter() if e.tag.split('}')[-1].startswith('ATTRIBUTE-DEFINITION-') and e.tag.endswith('-REF')}
            self.assertEqual(refs, {'ad.req.ReqIF.ForeignID', 'ad.req.ReqIF.Text', 'ad.req.status', 'ad.req.ReqIF.Name', 'ad.req.priority', 'ad.c7', 'ad.c8'})
            self.assertIsNotNone(spec.find('.//{*}ENUM-VALUE-REF'))
            self.assertIsNotNone(spec.find('.//{*}ul/{*}li'))
        self.assertIsNotNone(root.find('.//{*}table/{*}tr/{*}td'))


class MatrixFailures(unittest.TestCase):
    def test_roundtrip_uses_its_own_plain_time(self):
        def record(operation, evidence, seconds):
            return dict(source='json', target='toml', capacity='bounded', seed=1, depth=None,
                        width=None, size='large', input_bytes=100, operation=operation,
                        evidence=evidence, runs=[dict(exit=0, timed_out=False, seconds=seconds,
                                                      evidence_bytes=0)])

        plain = [record('roundtrip', 'none', 2), record('convert', 'none', 1)]
        for evidence, ceiling in [('summary', 4.05), ('complete', 10)]:
            with self.subTest(evidence=evidence):
                self.assertEqual(driver.matrix_failures([*plain, record('roundtrip', evidence, ceiling)]), [])
                misses = driver.matrix_failures([*plain, record('roundtrip', evidence, ceiling + .01)])
                self.assertEqual(len(misses), 1)
                self.assertIn(f'roundtrip at {evidence} missed its time target', misses[0])


@unittest.skipUnless(hasattr(os, 'pidfd_open'), 'the benchmark samples processes through a pidfd (Linux)')
class Sample(unittest.TestCase):
    def test_a_stop_is_decided_by_the_deadline_and_the_wait_status(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            program = root / 'program'
            program.write_text('#!/bin/sh\ncase "$1" in sleep) exec sleep 5;; kill) kill -KILL $$;; esac\n')
            program.chmod(0o755)
            stopped = sample(program, root, ['sleep'], 0.3)
            self.assertTrue(stopped['timed_out'])
            self.assertEqual(stopped['exit'], -signal.SIGKILL)
            self.assertIsNone(stopped['seconds'])
            # A process that ends itself by the same signal before the deadline was not stopped.
            killed = sample(program, root, ['kill'], 5)
            self.assertFalse(killed['timed_out'])
            self.assertEqual(killed['exit'], -signal.SIGKILL)
            completed = sample(program, root, ['exit'], 5)
            self.assertEqual((completed['exit'], completed['timed_out']), (0, False))

    def test_large_plain_targets_distinguish_size_speed_and_outcome(self):
        size = 10_000_000
        at = dict(exit=0, timed_out=False, seconds=.060 + size / 50_000_000, rss_bytes=(64 << 20) + 8*size)
        self.assertEqual(driver.plain_limits('json', size, [at]), [])
        self.assertEqual(len(driver.plain_limits('json', size, [{**at, 'seconds': at['seconds'] + .01, 'rss_bytes': at['rss_bytes'] + 1}])), 2)
        self.assertEqual(len(driver.plain_limits('json', size, [{**at, 'exit': 5}, {**at, 'timed_out': True, 'seconds': None}])), 2)

    def test_completed_child_is_not_timed_out_during_record_publication(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            program = root / 'program'
            program.write_text('#!/bin/sh\nexit 3\n')
            program.chmod(0o755)
            delayed = """
import builtins, time
open_file = builtins.open
def delayed_open(path, mode='r', *args, **kwargs):
    if mode == 'w':
        time.sleep(0.4)
    return open_file(path, mode, *args, **kwargs)
builtins.open = delayed_open
""" + driver.LAUNCHER
            with patch.object(driver, 'LAUNCHER', delayed):
                result = sample(program, root, ['exit'], 0.2)
            self.assertEqual((result['exit'], result['timed_out']), (3, False))

    def test_the_peak_is_the_measured_process_own(self):
        # This process grows well beyond a small program; the sampled peak is still the small program's.
        held = bytearray(96 << 20)
        held[::4096] = b'x' * len(held[::4096])
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            completed = sample(Path('/bin/true'), root, ['--'], 5)
        self.assertEqual(completed['exit'], 0)
        self.assertLess(completed['rss_bytes'], 3 << 20, completed)
        del held
