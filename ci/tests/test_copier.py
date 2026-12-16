# SPDX-License-Identifier: Apache-2.0
"""The real image copier, where it is installed: it sends the manifest of the layout the job writes.

Kept apart from the release test modules that every platform's CI loads: where the copier is absent this
test is skipped, and says so.
"""
import io
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile
import unittest

import support
import image


@unittest.skipIf(shutil.which('skopeo') is None, 'skopeo is not installed: the real copier is not exercised here')
class RealCopier(unittest.TestCase):
    def tar(self, entries):
        raw = io.BytesIO()
        with tarfile.open(fileobj=raw, mode='w') as out:
            for name, content in entries:
                info = tarfile.TarInfo(name)
                info.size = len(content)
                out.addfile(info, io.BytesIO(content))
        return raw.getvalue()

    def test_copier_version(self):
        version = subprocess.run(['skopeo', '--version'], capture_output=True, text=True, check=True).stdout.strip()
        print(f'\n{version}')
        self.assertTrue(version.startswith('skopeo version'))

    def test_the_real_copier_sends_the_manifest_of_the_written_layout(self):
        data, digest = support.oci_layout()
        with tarfile.open(fileobj=io.BytesIO(data)) as archive:
            entries = [(m.name, archive.extractfile(m).read()) for m in archive]
        other, _ = support.oci_layout(b'other')
        with tarfile.open(fileobj=io.BytesIO(other)) as archive:
            entries += [(m.name, archive.extractfile(m).read()) for m in archive if m.name.startswith('blobs/')]
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            image.write_layout(self.tar(entries), digest, root / 'layout')
            env = dict(os.environ, HOME=tmp, XDG_RUNTIME_DIR=tmp, XDG_CONFIG_HOME=tmp, TMPDIR=tmp)
            subprocess.run(['skopeo', '--insecure-policy', 'copy', '--preserve-digests', f'oci:{root / "layout"}',
                            f'oci:{root / "destination"}:v1'], check=True, capture_output=True, env=env)
            raw = subprocess.run(['skopeo', 'inspect', '--raw', f'oci:{root / "destination"}:v1'], check=True,
                                 capture_output=True, env=env).stdout
        self.assertEqual('sha256:' + support.sha256(raw), digest)
