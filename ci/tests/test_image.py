# SPDX-License-Identifier: Apache-2.0
"""The sealed image layout is pushed unchanged to a local OCI layout through the copier stand-in."""
import contextlib
import io
import json
from datetime import datetime, timedelta, timezone
import os
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest.mock import patch

import support
import image
import release
from support import inv


class Layout(unittest.TestCase):
    def test_accepts_one_manifest_with_intact_blobs(self):
        data, digest = support.oci_layout()
        self.assertEqual(image.layout(data), digest)
        self.assertEqual(image.layout(data, digest), digest)
        with self.assertRaisesRegex(inv.Stop, 'not the sealed'):
            image.layout(data, 'sha256:' + '0' * 64)

    def test_refuses_changed_blobs_extra_manifests_and_missing_layers(self):
        data, digest = support.oci_layout()
        files = {}
        with tarfile.open(fileobj=io.BytesIO(data)) as archive:
            for member in archive:
                files[member.name] = archive.extractfile(member).read()
        layer = next(k for k, v in files.items() if k.startswith('blobs/') and v[:2] == b'\x1f\x8b')
        cases = [
            (dict(files, **{layer: files[layer] + b'x'}), 'does not match its digest'),
            ({k: v for k, v in files.items() if k != layer}, 'missing or has another size'),
            (dict(files, **{'index.json': json.dumps({'manifests': json.loads(files['index.json'])['manifests'] * 2}).encode()}),
             'exactly one image manifest'),
            ({k: v for k, v in files.items() if k != 'oci-layout'}, 'give an OCI layout'),
        ]
        for changed, reason in cases:
            with self.subTest(reason=reason), self.assertRaisesRegex(inv.Stop, reason):
                image.layout(support.plain_tar(changed), digest)


class Members(unittest.TestCase):
    def tar(self, entries):
        raw = io.BytesIO()
        with tarfile.open(fileobj=raw, mode='w') as out:
            for name, content in entries:
                info = tarfile.TarInfo(name)
                info.size = len(content)
                out.addfile(info, io.BytesIO(content))
        return raw.getvalue()

    def test_a_shadowing_or_aliasing_member_is_refused_before_anything_is_read(self):
        data, digest = support.oci_layout()
        other, _ = support.oci_layout(b'other')
        with tarfile.open(fileobj=io.BytesIO(data)) as archive:
            sealed = [(m.name, archive.extractfile(m).read()) for m in archive]
        with tarfile.open(fileobj=io.BytesIO(other)) as archive:
            foreign = [(m.name, archive.extractfile(m).read()) for m in archive]
        index = dict(foreign)['index.json']
        blobs = [entry for entry in foreign if entry[0].startswith('blobs/')]
        for name, entries in [('second index', sealed + blobs + [('index.json', index)]),
                              ('dotted index', sealed + blobs + [('./index.json', index)]),
                              ('first of two', [('index.json', index)] + blobs + sealed),
                              ('case alias', sealed + [('INDEX.json', index)]),
                              ('absolute', sealed + [('/index.json', index)]),
                              ('parent step', sealed + [('blobs/../index.json', index)])]:
            with self.subTest(name), self.assertRaisesRegex(inv.Stop, 'canonical|duplicates or aliases'):
                image.layout(self.tar(entries), digest)
        link = io.BytesIO()
        with tarfile.open(fileobj=link, mode='w') as out:
            for entry_name, content in sealed:
                info = tarfile.TarInfo(entry_name)
                info.size = len(content)
                out.addfile(info, io.BytesIO(content))
            info = tarfile.TarInfo('blobs/sha256/link')
            info.type, info.linkname = tarfile.SYMTYPE, 'index.json'
            out.addfile(info)
        with self.assertRaisesRegex(inv.Stop, 'link or special'):
            image.layout(link.getvalue(), digest)

    def test_case_aliased_directories_and_json_keys_are_refused(self):
        data, digest = support.oci_layout()
        with tarfile.open(fileobj=io.BytesIO(data)) as archive:
            sealed = [(m.name, archive.extractfile(m).read()) for m in archive]
        with self.assertRaisesRegex(inv.Stop, 'duplicates or aliases'):
            image.layout(self.tar(sealed + [('Blobs/sha256/' + '0' * 64, b'x')]), digest)
        index = json.loads(dict(sealed)['index.json'])
        descriptor = index['manifests'][0]
        other, other_digest = support.oci_layout(b'other')
        aliased = json.dumps(index).replace(f'"digest": "{descriptor["digest"]}"',
                                            f'"digest": "{descriptor["digest"]}", "Digest": "{other_digest}"')
        self.assertIn('"Digest"', aliased)
        entries = [(n, aliased.encode() if n == 'index.json' else c) for n, c in sealed]
        with self.assertRaisesRegex(inv.Stop, "key 'Digest' is duplicated or case-aliased"):
            image.layout(self.tar(entries), digest)

    def test_the_copier_reads_a_layout_the_job_wrote_with_one_descriptor(self):
        data, digest = support.oci_layout()
        extra = b'a valid but unrelated blob'
        with tarfile.open(fileobj=io.BytesIO(data)) as archive:
            entries = [(m.name, archive.extractfile(m).read()) for m in archive]
        entries.append((f'blobs/sha256/{support.sha256(extra)}', extra))
        with tempfile.TemporaryDirectory() as tmp:
            target = Path(tmp) / 'layout'
            image.write_layout(self.tar(entries), digest, target)
            written = sorted(p.relative_to(target).as_posix() for p in target.rglob('*') if p.is_file())
            index = json.loads((target / 'index.json').read_text())
        self.assertNotIn(f'blobs/sha256/{support.sha256(extra)}', written)
        self.assertEqual(len(written), 5)  # oci-layout, index.json, manifest, config, one layer
        manifest_blob = dict(entries)[f'blobs/sha256/{digest[7:]}']
        self.assertEqual(index['manifests'], [{'mediaType': json.loads(manifest_blob)['mediaType'], 'digest': digest,
                                               'size': len(manifest_blob)}])

    def manifest_variant(self, change):
        """A layout whose manifest is changed, with index and blob names that still match its digest."""
        data, _ = support.oci_layout()
        with tarfile.open(fileobj=io.BytesIO(data)) as archive:
            files = {m.name: archive.extractfile(m).read() for m in archive}
        index = json.loads(files['index.json'])
        name = 'blobs/sha256/' + index['manifests'][0]['digest'][7:]
        manifest = json.loads(files.pop(name))
        change(manifest)
        blob = json.dumps(manifest).encode()
        files[f'blobs/sha256/{support.sha256(blob)}'] = blob
        index['manifests'][0].update(digest='sha256:' + support.sha256(blob), size=len(blob),
                                     mediaType=manifest.get('mediaType', index['manifests'][0]['mediaType']))
        files['index.json'] = json.dumps(index).encode()
        return self.tar(files.items()), 'sha256:' + support.sha256(blob)

    def test_only_one_local_platform_manifest_is_accepted(self):
        foreign = 'application/vnd.docker.image.rootfs.foreign.diff.tar.gzip'
        cases = [
            ('an index', lambda m: m.update(mediaType='application/vnd.oci.image.index.v1+json', manifests=[])),
            ('index fields', lambda m: m.update(manifests=[])),
            ('external URLs', lambda m: m['layers'][0].update(urls=['https://example.invalid/layer'])),
            ('a foreign layer', lambda m: m['layers'][0].update(mediaType=foreign)),
            ('null layers', lambda m: m.update(layers=None)),
            ('missing layers', lambda m: m.pop('layers')),
            ('no media type', lambda m: m.pop('mediaType')),
        ]
        for name, change in cases:
            with self.subTest(name):
                data, digest = self.manifest_variant(change)
                with self.assertRaisesRegex(inv.Stop, 'not one platform image manifest|no layer list|not a local|exactly one image manifest'):
                    image.layout(data, digest)

    def test_a_crate_archive_with_a_duplicate_member_is_refused(self):
        raw = io.BytesIO()
        with tarfile.open(fileobj=raw, mode='w:gz') as out:
            for content in (b'[package]\nname = "x"\nversion = "1.0.0"\n', b'[package]\nname = "y"\nversion = "1.0.0"\n'):
                info = tarfile.TarInfo('x-1.0.0/Cargo.toml')
                info.size = len(content)
                out.addfile(info, io.BytesIO(content))
        with self.assertRaisesRegex(inv.Stop, 'duplicates or aliases'):
            release.metadata(raw.getvalue())


class Push(unittest.TestCase):
    def setUp(self):
        self.fixture = support.Fixture(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.object(image, 'ROOT', self.fixture.root))
        self.count = 0

    def push(self, files=None, children=None, expires='2099-01-01T00:00:00Z'):
        files = files or self.fixture.files
        every = children or self.fixture.children(files)
        inventory = support.inventory_bytes(files, every, self.fixture.commit)
        env = self.fixture.env(inventory, self.fixture.bundle(inventory, files), ['image'], expires=expires,
                               release=self.fixture.recorded_draft(inventory))
        self.count += 1
        sealed = self.fixture.tmp / f'sealed-{self.count}'
        out = io.StringIO()
        with patch.dict(os.environ, env, clear=True), contextlib.redirect_stdout(out):
            inv.fetch_bundle(inv.dispatch_from_env(), support.REPO, sealed)
            try:
                image.push(sealed)
                error = None
            except inv.Stop as stop:
                error = str(stop)
        markers = support.read_markers(out.getvalue().splitlines(), support.FIRST)
        return [m[:3] for m in markers if m[0] in ('START', 'END')], error, out.getvalue()

    def served(self):
        layout = self.fixture.oci_root / 'ghcr.io/critx-ai/regen'
        index = json.loads((layout / 'index.json').read_text())
        return [(m['annotations']['org.opencontainers.image.ref.name'], m['digest']) for m in index['manifests']]

    def test_push_keeps_the_manifest_digest_and_is_not_repeated(self):
        markers, error, out = self.push()
        self.assertIsNone(error, out)
        self.assertEqual(markers, [('START', 'image', None), ('END', 'image', 'applied')])
        self.assertEqual(self.served(), [(support.TAG, self.fixture.manifest_digest)])
        markers, error, out = self.push()
        self.assertEqual(markers, [('START', 'image', None), ('END', 'image', 'already-present-identical')])
        self.assertEqual(len(self.fixture.oci_journal()), 1)

    def test_lost_reply_failure_and_other_image_at_the_tag(self):
        rules = self.fixture.oci_root / 'fail.json'
        rules.write_text(json.dumps([{'op': 'copy', 'how': 'drop'}]))
        markers, error, out = self.push()
        self.assertIsNone(error, out)
        self.assertIn('reply lost', out)
        self.assertEqual(markers[-1], ('END', 'image', 'applied'))
        fresh = support.Fixture(self.fixture.tmp / 'second')
        self.fixture = fresh
        self.enterContext(patch.object(image, 'ROOT', fresh.root))
        (fresh.oci_root / 'fail.json').write_text(json.dumps([{'op': 'copy', 'how': 'error'}]))
        markers, error, out = self.push()
        self.assertEqual(markers[-1], ('END', 'image', 'failed'))
        self.assertIn('unexpected status 500', error)
        self.assertEqual(fresh.oci_journal(), [])
        other, _ = support.oci_layout(b'other')
        files = dict(fresh.files, **{f'regen-{support.VERSION}-image.oci.tar': other})
        children = fresh.children(files)
        children[next(i for i, c in enumerate(children) if c['id'] == 'image')]['manifest_digest'] = image.layout(other)
        self.push(files, children)
        markers, error, out = self.push()
        self.assertEqual(markers, [])
        self.assertIn('never move the tag', error)
        self.assertEqual(len(fresh.oci_journal()), 1)

    def test_the_copier_runs_with_the_time_left_before_the_expiry(self):
        (self.fixture.oci_root / 'fail.json').write_text(json.dumps([{'op': 'copy', 'how': 'slow', 'seconds': 20}]))
        soon = (datetime.now(timezone.utc) + timedelta(seconds=8)).strftime('%Y-%m-%dT%H:%M:%SZ')
        markers, error, out = self.push(expires=soon)
        self.assertEqual(markers[-1][:3], ('END', 'image', 'failed'))
        self.assertIn('the copier did not finish within the', out)
        self.assertEqual(self.fixture.oci_journal(), [])

    def test_only_the_project_image_reference_is_written(self):
        children = self.fixture.children()
        for child in children:
            if child['id'] == 'image':
                child['reference'] = f'ghcr.io/someone/else:{support.TAG}'
        markers, error, _ = self.push(children=children)
        self.assertEqual(markers, [])
        self.assertIn(f'not {image.IMAGE}:{support.TAG}', error)
        self.assertEqual(self.fixture.oci_journal(), [])


if __name__ == '__main__':
    unittest.main()
