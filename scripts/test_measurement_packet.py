# SPDX-License-Identifier: Apache-2.0
import hashlib
import io
import json
from pathlib import Path
import sys
import tarfile
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'examples/transformations'))
import measurements as m


class MeasurementPacket(unittest.TestCase):
    def test_only_named_regular_files_with_the_recorded_bytes_are_accepted(self):
        name, body = 'sidecar', b'abc'
        good = (name, body, tarfile.REGTYPE)
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / 'regen-metrics.json').write_text(json.dumps({'evidence': [
                {'id': name, 'bytes': len(body), 'sha256': hashlib.sha256(body).hexdigest()}]}))

            def packet(entries):
                with tarfile.open(root / m.PACKET, 'w:xz') as archive:
                    for key, data, kind in entries:
                        info = tarfile.TarInfo(key)
                        info.size, info.type = len(data), kind
                        if kind == tarfile.SYMTYPE:
                            info.linkname = 'elsewhere'
                        archive.addfile(info, io.BytesIO(data))

            packet([good])
            m.verify_members(root)
            for reason, entries, message in [
                ('missing', [], 'missing'),
                ('unnamed', [good, ('other', body, tarfile.REGTYPE)], 'unexpected member'),
                ('duplicate', [good, good], 'unexpected member'),
                ('shortened', [(name, body[:-1], tarfile.REGTYPE)], 'length or digest'),
                ('same-length altered', [(name, b'abd', tarfile.REGTYPE)], 'length or digest'),
                ('symbolic link', [(name, b'', tarfile.SYMTYPE)], 'unexpected member'),
                ('parent path', [('../' + name, body, tarfile.REGTYPE)], 'unexpected member'),
            ]:
                with self.subTest(reason=reason):
                    packet(entries)
                    with self.assertRaisesRegex(ValueError, message):
                        m.verify_members(root)

    def test_a_record_removed_with_its_members_fails_the_population_check(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            self.assertEqual(len(m.population()), 22)
            for record in m.population():
                dest = root / record
                dest.parent.mkdir(parents=True)
                dest.write_text(json.dumps({'evidence': [
                    {'id': 'sidecar', 'bytes': 3, 'sha256': hashlib.sha256(b'abc').hexdigest()}]}))
                dest.with_name('sidecar').write_bytes(b'abc')
            m.pack(root, m.members(root))
            m.verify(root)
            removed = m.produce.HERE.relative_to(m.LIBRARY) / 'set-a/production/rst/regen-metrics.json'
            (root / removed).unlink()
            (root / removed.with_name('sidecar')).unlink()
            m.pack(root, m.members(root))
            m.verify_members(root)
            with self.assertRaisesRegex(ValueError, 'missing .*' + removed.as_posix()):
                m.verify(root)

    def test_only_showcase_downloads_are_compared_and_updated(self):
        with tempfile.TemporaryDirectory() as tmp:
            library = Path(tmp)
            paths = set(m.showcase_metrics())
            self.assertEqual(len(paths), 11)
            self.assertEqual(paths, {p.relative_to(m.LIBRARY) for p in m.LIBRARY.rglob('regen-metrics.json')})
            m.check_showcases(m.LIBRARY, library, update=True)
            m.check_showcases(m.LIBRARY, library)
            record = library / 'showcases/xml/return/regen-metrics.json'
            record.write_bytes(record.read_bytes() + b' ')
            with self.assertRaisesRegex(ValueError, 'showcases/xml/return/regen-metrics.json'):
                m.check_showcases(m.LIBRARY, library)
            self.assertEqual(paths, {p.relative_to(library) for p in library.rglob('*') if p.is_file()})
