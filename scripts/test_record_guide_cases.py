#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import record_guide_cases


class RecordGuideCasesTests(unittest.TestCase):
    def test_record_all_invokes_document_engine_showcase_and_writes_projects(self):
        with tempfile.TemporaryDirectory(prefix='regen-test-record-cases-') as tmp:
            root = Path(tmp) / 'repo'
            root.mkdir()
            binary = Path(tmp) / 'regen'
            binary.write_bytes(b'fake')
            record_path = root / 'projects.json'
            expected_projects = {
                'format': 'regen.documentation-project-cases/1',
                'regen_version': '2.1.0',
                'executable_sha256': '0' * 64,
                'cases': {name: {} for name in (
                    'transformations/inputs/requirements/projects/set-d',
                    'transformations/inputs/requirements/projects/set-c',
                    'transformations/showcases/csv',
                    'transformations/showcases/xml',
                    'transformations/showcases/html',
                    'documentation/showcase/value-trace',
                    'specification',
                    'report-mapping',
                )},
            }
            expected_doc = {
                'format': 'regen.documentation-showcase-recorded/1',
                'record': 'examples/documentation/showcase/document-engine.json',
                'bytes': 123,
                'sha256': '1' * 64,
                'deployment': {'record': 'examples/documentation/showcase/deployment-review.json',
                               'bytes': 456, 'sha256': '2' * 64},
            }
            with mock.patch.object(record_guide_cases, 'record', return_value=expected_projects) as mock_projects, \
                    mock.patch.object(
                        record_guide_cases.subprocess,
                        'check_output',
                        return_value=json.dumps(expected_doc).encode('utf-8'),
                    ) as mock_doc:
                doc_result, projects_result = record_guide_cases.record_all(
                    binary, root=root, record_path=record_path
                )

            self.assertEqual(doc_result, expected_doc)
            self.assertEqual(projects_result, expected_projects)
            mock_projects.assert_called_once()
            self.assertEqual(mock_projects.call_args.args[0], binary)
            mock_doc.assert_called_once_with(
                [str(binary.resolve()), 'documentation', '--record-showcase', str(root.resolve())],
                timeout=300,
            )
            self.assertEqual(json.loads(record_path.read_text(encoding='utf-8')), expected_projects)

    def test_record_all_skips_document_engine_and_write_when_project_replay_fails(self):
        with tempfile.TemporaryDirectory(prefix='regen-test-record-cases-') as tmp:
            root = Path(tmp) / 'repo'
            root.mkdir()
            binary = Path(tmp) / 'regen'
            binary.write_bytes(b'fake')
            record_path = root / 'projects.json'
            record_path.write_text('{"previous":true}\n', encoding='utf-8')
            with mock.patch.object(record_guide_cases, 'record', side_effect=ValueError('mismatch')), \
                    mock.patch.object(record_guide_cases.subprocess, 'check_output') as mock_doc:
                with self.assertRaises(ValueError):
                    record_guide_cases.record_all(binary, root=root, record_path=record_path)
            mock_doc.assert_not_called()
            self.assertEqual(record_path.read_text(encoding='utf-8'), '{"previous":true}\n')

    def test_record_all_leaves_projects_untouched_when_document_engine_fails(self):
        with tempfile.TemporaryDirectory(prefix='regen-test-record-cases-') as tmp:
            root = Path(tmp) / 'repo'
            root.mkdir()
            binary = Path(tmp) / 'regen'
            binary.write_bytes(b'fake')
            record_path = root / 'projects.json'
            record_path.write_text('{"previous":true}\n', encoding='utf-8')
            with mock.patch.object(record_guide_cases, 'record', return_value={'cases': {}}), \
                    mock.patch.object(
                        record_guide_cases.subprocess,
                        'check_output',
                        side_effect=subprocess.CalledProcessError(1, ['regen']),
                    ):
                with self.assertRaises(subprocess.CalledProcessError):
                    record_guide_cases.record_all(binary, root=root, record_path=record_path)
            self.assertEqual(record_path.read_text(encoding='utf-8'), '{"previous":true}\n')

    def test_main_passes_binary_to_record_all(self):
        with mock.patch.object(record_guide_cases, 'record_all') as mock_all:
            record_guide_cases.main(['--binary', '/tmp/regen-bin'])
        mock_all.assert_called_once_with(Path('/tmp/regen-bin'))


if __name__ == '__main__':
    unittest.main()
