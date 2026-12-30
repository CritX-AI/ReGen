# SPDX-License-Identifier: Apache-2.0
"""Only unexecuted ignored tests may accompany an observed pass on CERT exit 1."""
import argparse
from contextlib import redirect_stderr, redirect_stdout
import io
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import support
import cert_gate

PASSED = dict(required=True, criterion='test-member', outcome='pass', reason='observed_pass')
IGNORED = dict(required=True, criterion='test-member', outcome='unknown', reason='ignored')


def examination(*obligations: object) -> str:
    return json.dumps({'format': 'critx.examination/1', 'obligations': obligations})


class JUnitGate(unittest.TestCase):
    def setUp(self) -> None:
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.args = argparse.Namespace(cert=None, discovery=root / 'list.json', report=root / 'results.xml')

    def check(self, status: int, *messages: str) -> None:
        out, err = io.StringIO(), io.StringIO()
        with redirect_stdout(out), redirect_stderr(err):
            if status:
                with self.assertRaises(SystemExit) as failure:
                    cert_gate.check_junit(self.args)
                self.assertEqual(failure.exception.code, status)
                self.assertEqual(out.getvalue(), '')
            else:
                cert_gate.check_junit(self.args)
                self.assertEqual(err.getvalue(), '')
        for message in messages:
            self.assertIn(message, err.getvalue() if status else out.getvalue())

    def simulate(self, code: int, output: str, status: int, *messages: str, stderr: str = '') -> None:
        self.args.cert = support.CI / 'cert_gate.py'
        self.args.discovery.write_text('{}', encoding='utf-8')
        self.args.report.write_text('<testsuites/>', encoding='utf-8')
        result = subprocess.CompletedProcess([], code, output, stderr)
        with patch.object(subprocess, 'run', return_value=result):
            self.check(status, *messages)

    def test_only_required_observed_passes_and_ignored_members_count(self) -> None:
        self.simulate(0, examination(PASSED, PASSED), 0, '2 passed, 0 ignored')
        optional = dict(IGNORED, required=False, outcome='fail', reason='failed')
        coverage = dict(PASSED, criterion='test-coverage')
        self.simulate(1, examination(PASSED, coverage, optional, IGNORED), 0, '1 observed_pass, 1 ignored')
        self.simulate(1, examination(IGNORED, coverage, dict(PASSED, required=False)), 1, '0 observed_pass')
        self.simulate(1, examination(PASSED, dict(IGNORED, required=False)), 1, '0 ignored')

    def test_one_more_unmet_obligation_blocks_an_otherwise_valid_suite(self) -> None:
        for change in (
            dict(criterion='population'), dict(outcome='fail'), dict(reason='missing_member'),
            dict(reason='skipped'), dict(reason='not_executed'), dict(reason='ambiguous_member'),
            dict(outcome='fail', reason='failed'), dict(outcome='fail', reason='divergent'),
        ):
            with self.subTest(change=change):
                bad = dict(IGNORED, target='other', **change)
                self.simulate(1, examination(PASSED, IGNORED, bad), 1, 'other', bad['reason'])

    def test_invalid_examinations_cannot_pass(self) -> None:
        for code in (0, 1):
            valid = examination(PASSED) if code == 0 else examination(PASSED, IGNORED)
            with self.subTest(code=code):
                duplicate = valid.replace('"required": true', '"required": false, "required": true')
                self.simulate(code, duplicate, 1, 'duplicate JSON key')
                self.simulate(code, valid.replace('examination/1', 'examination/2'), 1, 'expected critx.examination/1')
                self.simulate(code, 'truncated{', 1, 'truncated{', 'bad output', stderr='bad output')
        self.simulate(1, examination(), 1, 'non-empty')
        for invalid in (None, {}, {'required': 0}, {'required': 'false'}):
            with self.subTest(invalid=invalid):
                self.simulate(1, examination(PASSED, IGNORED, invalid), 1, 'required')

    def test_refusal_or_process_error_preserves_diagnostics(self) -> None:
        for code in (2, -9):
            with self.subTest(code=code):
                self.simulate(code, examination(PASSED, IGNORED), 1, f'exit status {code}',
                              'critx.examination/1', 'refused', stderr='refused')

    def test_examination_byte_limit(self) -> None:
        output = examination(PASSED, IGNORED)
        with patch.object(cert_gate, 'MAX_EXAMINATION_BYTES', len(output)):
            self.simulate(1, output, 0, '1 observed_pass, 1 ignored')
            self.simulate(1, output + ' ', 1, 'byte limit')

    @unittest.skipUnless(shutil.which('critx-cert'), 'critx-cert is not installed')
    def test_nextest_discovery_against_junit(self) -> None:
        mixed = {'run': False, 'opt': True}
        extra = mixed | {'extra': False}
        for discovered, reported, status, message in (
            ({'run': False}, {'run': ''}, 0, 'cert_gate: PASS (1 passed, 0 ignored)'),
            (mixed, {'run': ''}, 0, 'cert_gate: PASS (1 observed_pass, 1 ignored)'),
            ({'opt': True}, {}, 1, '0 observed_pass'),
            (extra, {'run': ''}, 1, 'missing_result'),
            (mixed, {'run': '', 'extra': ''}, 1, 'undiscovered_result'),
            (extra, {'run': '', 'extra': '<failure/>'}, 1, 'failed'),
            (extra, {'run': '', 'extra': '<flakyFailure/>'}, 1, 'divergent'),
            (extra, {'run': '', 'extra': '<skipped/>'}, 1, 'skipped'),
        ):
            with self.subTest(message=message):
                cases = {name: {'ignored': ignored} for name, ignored in discovered.items()}
                discovery = {'rust-suites': {'suite': {'status': 'listed', 'testcases': cases}}}
                self.args.discovery.write_text(json.dumps(discovery), encoding='utf-8')
                tests = ''.join(f'<testcase classname="suite" name="{name}">{result}</testcase>'
                                for name, result in reported.items())
                self.args.report.write_text(
                    f'<testsuites><testsuite name="suite" tests="{len(reported)}">{tests}</testsuite></testsuites>',
                    encoding='utf-8',
                )
                self.check(status, message)
