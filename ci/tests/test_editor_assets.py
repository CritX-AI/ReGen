# SPDX-License-Identifier: Apache-2.0
"""Signing may reformat the manifest and add signatures, not change the browser code."""

from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZipFile

import support
import editor_assets as editor


class FirefoxHandoff(unittest.TestCase):
    def setUp(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.unsigned, self.signed = root / editor.UNSIGNED, root / editor.XPI
        self.files = {'manifest.json': b'{"version":"2.1.0"}', 'content.js': b'const ready = true;'}
        self.pin(self.unsigned, self.files, 'UNSIGNED_SHA256')
        self.files.update({'manifest.json': b'{ "version": "2.1.0" }\n', 'META-INF/mozilla.sf': b'signature metadata'})

    def pin(self, path, files, key):
        with ZipFile(path, 'w') as archive:
            for name, data in files.items():
                archive.writestr(name, data)
        self.enterContext(patch.object(editor, key, support.sha256(path.read_bytes())))

    def test_exact_return_not_just_identical_extracted_files(self):
        self.pin(self.signed, self.files, 'XPI_SHA256')
        editor.check_payload(self.unsigned, self.signed)
        with ZipFile(self.signed, 'a') as archive:
            archive.comment = b'repackaged'
        with self.assertRaisesRegex(ValueError, 'SHA-256'):
            editor.check_payload(self.unsigned, self.signed)

    def test_separately_pinned_packages_must_describe_the_same_extension(self):
        for change in ({'content.js': b'const ready = false;'}, {'extra.js': b'new script'},
                       {'manifest.json': b'{"version":"2.1.1"}'}):
            with self.subTest(change=change):
                self.pin(self.signed, self.files | change, 'XPI_SHA256')
                with self.assertRaisesRegex(ValueError, 'signing changed'):
                    editor.check_payload(self.unsigned, self.signed)
