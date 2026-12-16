# SPDX-License-Identifier: Apache-2.0
import hashlib
import io
import json
import os
from pathlib import Path
import re
import shutil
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
        target = Path(os.environ.get('CARGO_TARGET_DIR', m.LIBRARY.parents[1] / 'target'))
        binary = Path(os.environ.get('REGEN_BIN', target / 'debug' / ('regen.exe' if os.name == 'nt' else 'regen')))
        self.assertTrue(binary.is_file(), f'Build regen-cli or set REGEN_BIN to its default build: {binary}')
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for record in m.LIBRARY.rglob('regen-metrics.json'):
                (root / record.relative_to(m.LIBRARY)).parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(record, root / record.relative_to(m.LIBRARY))
            shutil.copyfile(m.LIBRARY / m.PACKET, root / m.PACKET)
            m.verify(root, binary)
            removed = m.produce.HERE.relative_to(m.LIBRARY) / 'amr/production/rst/regen-metrics.json'
            with tarfile.open(root / m.PACKET, 'r:xz') as archive:
                names = set(archive.getnames())
                archive.extractall(root, filter='data')
            (root / removed).unlink()
            kept = m.members(root)
            for name in names - set(kept):
                self.assertTrue(name.startswith(removed.parent.as_posix() + '/'))
                (root / name).unlink()
            m.pack(root, kept)
            m.verify_members(root, binary)  # the members of the 21 remaining records alone still verify
            with self.assertRaisesRegex(ValueError, r'missing \[' + removed.as_posix() + r'\], not produced \[\]'):
                m.verify(root, binary)

    def test_publications_helper_writes_page_facts_and_binds_each_citation_to_its_file(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            library = root / 'examples/transformations'
            for rel in ('examples/transformations/README.md', 'docs/qualification.md', m.SUMMARY):
                (root / rel).parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(m.LIBRARY.parents[1] / rel, root / rel)
            build = json.loads((m.LIBRARY / m.BUILD).read_bytes())
            build.update(date='2030-01-02', system='test system', commit='a' * 40, rust_version='1.123.4',
                         reported_version='3.2.1', features=['csv'], executable_sha256='1' * 64)
            (library / m.BUILD).write_text(m.json_text(build))
            record = library / m.MODEL
            record.parent.mkdir(parents=True)
            record.write_text(json.dumps({'implementation': {'version': '3.2.1', 'package_sha256': '1' * 64}}))
            with self.assertRaisesRegex(ValueError, 'does not match'):
                m.verify_publications(library)
            for path, text in m.publications(library, library):
                path.write_bytes(text.encode())
            m.verify_publications(library)
            self.assertIn('2030-01-02 on test system with a build of commit aaaaaaa (Rust 1.123.4)',
                          (library / 'README.md').read_text(encoding='utf-8'))
            summary = root / m.SUMMARY
            self.assertEqual(json.loads(summary.read_bytes())['replacement_measurements']['features'], ['csv'])
            case = (root / 'docs/qualification.md').read_text(encoding='utf-8')
            self.assertIn('The 22 measurement records are from January 2, 2030, on test system with Rust 1.123.4. '
                          'None of these results was measured at the 2.0.0 release commit.', case)
            self.assertNotIn(build['commit'][:7], case)
            views = json.loads(re.findall(r'^```regen-diagram\n(.*?)^```$', case, re.M | re.S)[0])['views']
            cited = {(node['data']['evidence']['path'], node['data']['evidence']['sha256'])
                     for view in views for node in view['nodes'] if 'evidence' in node['data']}
            for path, source in ((m.SUMMARY, summary), ('examples/transformations/' + m.MODEL, record)):
                self.assertEqual({digest for cited_path, digest in cited if cited_path == path},
                                 {hashlib.sha256(source.read_bytes()).hexdigest()})
            record.write_text(json.dumps({'implementation': {'version': '3.2.0', 'package_sha256': '1' * 64}}))
            with self.assertRaisesRegex(ValueError, 'build record disagree'):
                m.verify_publications(library)
