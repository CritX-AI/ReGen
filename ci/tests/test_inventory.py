# SPDX-License-Identifier: Apache-2.0
"""The inventory reader refuses anything its schema does not allow, and the schema says what the reader reads."""
import json
import tempfile
import unittest

import support
from support import inv

COMMIT = 'a' * 40


def document(fixture_files=None):
    files = fixture_files or {'one.tar.gz': b'one', 'SHA256SUMS': b'sums', 'x-1.0.0.crate': b'crate'}
    children = support.release_children(['one.tar.gz', 'SHA256SUMS']) + [
        {'id': 'crate:x@1.0.0', 'kind': 'crate', 'file': 'x-1.0.0.crate', 'name': 'x', 'version': '1.0.0',
         'cksum': support.sha256(files['x-1.0.0.crate'])}]
    return json.loads(support.inventory_bytes(files, children, COMMIT))


def encode(value):
    return json.dumps(value).encode()


class Reader(unittest.TestCase):
    def test_reads_a_valid_inventory_in_order(self):
        data = encode(document())
        inventory = inv.load_inventory(data, support.sha256(data))
        self.assertEqual([c.id for c in inventory.children],
                         ['release-draft', 'asset:one.tar.gz', 'asset:SHA256SUMS', 'release-publish', 'crate:x@1.0.0'])
        self.assertEqual(inventory.files['one.tar.gz'].length, 3)
        with self.assertRaisesRegex(ValueError, 'digest .* differs from the dispatched'):
            inv.load_inventory(data, '0' * 64)

    def refuses(self, change, reason, raw=None):
        value = document()
        if change:
            change(value)
        with self.assertRaisesRegex(ValueError, reason):
            inv.load_inventory(raw if raw is not None else encode(value))

    def test_refuses_unknown_members_at_every_level(self):
        self.refuses(lambda v: v.update(extra=1), "unknown member 'extra'")
        self.refuses(lambda v: v['files'][0].update(mode=1), r"files\[0\] has unknown member 'mode'")
        self.refuses(lambda v: v['children'][1].update(label='x'), r"children\[1\] has unknown member 'label'")
        self.refuses(lambda v: v['children'][0].pop('notes'), "lacks member 'notes'")
        self.refuses(lambda v: v.update(format='other/1'), 'format must be')

    def test_refuses_duplicates(self):
        self.refuses(None, "duplicate member 'version'",
                     raw=encode(document())[:-1] + b', "version": "1.0.0"}')
        self.refuses(lambda v: v['files'].append(dict(v['files'][0])), "duplicate file key 'one.tar.gz'")
        self.refuses(lambda v: v['children'].insert(2, dict(v['children'][1])), "duplicate child 'asset:one.tar.gz'")

    def test_refuses_a_child_naming_a_file_the_inventory_does_not_hold(self):
        self.refuses(lambda v: v['children'].insert(2, {'id': 'asset:two.zip', 'kind': 'release-asset', 'file': 'two.zip'}),
                     "names file 'two.zip', which the inventory does not hold")
        self.refuses(lambda v: v['files'].append({'key': 'loose', 'length': 0, 'sha256': '0' * 64}),
                     "file 'loose' is written by no child")
        self.refuses(lambda v: v['children'][1].update(id='asset:other'), "must be 'asset:one.tar.gz'")

    def test_refuses_wrong_types_order_and_checksums(self):
        self.refuses(lambda v: v['files'][0].update(length=True), 'nonnegative integer')
        self.refuses(lambda v: v['files'][0].update(length=-1), 'nonnegative integer')
        self.refuses(lambda v: v['files'][0].update(sha256='A' * 64), 'sha256 must be')
        self.refuses(lambda v: v['files'][0].update(key='../x'), 'key must be')
        self.refuses(lambda v: v['files'][0].update(key='inventory.json'), 'reserved')
        self.refuses(lambda v: v['files'][0].update(reproducible='yes'), 'true or false')
        self.refuses(lambda v: v.update(commit='abc'), 'commit must be')
        self.refuses(lambda v: v['children'].reverse(), 'out of order')
        self.refuses(lambda v: v['children'][-1].update(cksum='0' * 64), 'cksum differs')
        self.refuses(lambda v: v['children'][0].update(tag='v9.9.9'), 'tag must be v1.0.0')
        self.refuses(lambda v: v['children'].pop(0), 'need the release-draft child')
        self.refuses(None, 'not a JSON number', raw=encode(document()).replace(b'"length": 3', b'"length": NaN'))
        self.refuses(None, 'not UTF-8 JSON', raw=b'\xff')

    def test_sealed_directory_holds_exactly_the_inventory_files(self):
        with tempfile.TemporaryDirectory() as tmp:
            files = {'one.tar.gz': b'one', 'SHA256SUMS': b'sums', 'x-1.0.0.crate': b'crate'}
            data = encode(document(files))
            for name, content in files.items():
                (support.Path(tmp) / name).write_bytes(content)
            (support.Path(tmp) / inv.INVENTORY).write_bytes(data)
            inv.load_sealed(tmp, support.sha256(data))
            (support.Path(tmp) / 'one.tar.gz').write_bytes(b'onE')
            with self.assertRaisesRegex(inv.Stop, 'one.tar.gz: sealed bytes differ'):
                inv.load_sealed(tmp, support.sha256(data))
            (support.Path(tmp) / 'one.tar.gz').write_bytes(b'one')
            (support.Path(tmp) / 'stray').write_bytes(b'')
            with self.assertRaisesRegex(inv.Stop, 'stray: not in the inventory'):
                inv.load_sealed(tmp, support.sha256(data))


class Schema(unittest.TestCase):
    def test_schema_names_the_members_the_reader_reads(self):
        schema = json.loads((support.CI / 'release_inventory.schema.json').read_text())
        self.assertEqual(schema['properties']['format']['const'], inv.FORMAT)
        self.assertEqual(schema['required'], list(inv.TOP_MEMBERS))
        self.assertFalse(schema['additionalProperties'])
        definitions = schema['$defs']
        self.assertEqual(set(definitions['file']['properties']), set(inv.FILE_MEMBERS))
        self.assertEqual(definitions['file']['required'], [k for k, r in inv.FILE_MEMBERS.items() if r])
        for kind, members in inv.CHILD_MEMBERS.items():
            with self.subTest(kind=kind):
                self.assertFalse(definitions[kind]['additionalProperties'])
                self.assertEqual(definitions[kind]['required'], list(members))
                self.assertEqual(set(definitions[kind]['properties']), set(members))
                self.assertEqual(definitions[kind]['properties']['kind'], {'const': kind})
        self.assertEqual({r['$ref'].rsplit('/', 1)[1] for r in schema['properties']['children']['items']['oneOf']},
                         set(inv.CHILD_MEMBERS))
        self.assertEqual(definitions['key']['pattern'], f'^{inv.KEY.pattern}$')
        self.assertEqual(definitions['sha256']['pattern'], f'^{inv.SHA256.pattern}$')


if __name__ == '__main__':
    unittest.main()
