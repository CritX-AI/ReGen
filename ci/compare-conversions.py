#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Compare a full patch build with the published regen on PATH; emit TSV on stdout."""
import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

FIXTURES = Path(__file__).resolve().parents[1] / 'examples/transformations/inputs'
CASES = (
    ('normalize.json', 'json', 'json'), ('toml-compatible.json', 'json', 'toml'),
    ('aliases.yaml', 'yaml', 'json'), ('test-records.csv', 'csv', 'jsonl'),
    ('records.jsonl', 'jsonl', 'json'), ('datetime.toml', 'toml', 'toml'),
    ('article.md', 'commonmark', 'html'), ('note.xml', 'xml', 'json'),
    ('requirements/lock.reqif', 'reqif', 'reqif'), ('requirements/lock.sysml', 'sysml', 'sysml'),
    ('requirements/lock.rst', 'rst-needs', 'rst-needs'),
    ('requirements/lock.needs.json', 'needs-json', 'needs-json'),
    ('requirements/sysml-json/elements.json', 'sysml-json', 'json'),
    ('yaml-header', 'yaml-frontmatter', 'yaml-frontmatter'),
    ('toml-header', 'toml-frontmatter', 'toml-frontmatter'), ('entities', 'xhtml', 'xhtml'),
    ('padded-json', 'json', 'json'), ('dense-json', 'json', 'json'),
)
INLINE = {
    'yaml-header': b'---\ntitle: Test\n---\n# A\n\n[ref]: /x\n\n[a][ref]\n\n```js\nfalse\n```\n',
    'toml-header': b'+++\r\nname = "A"\r\n+++\r\n# Body\r\n',
    'entities': b'<html xmlns="http://www.w3.org/1999/xhtml" title="&nbsp;">&Alpha;<![CDATA[&euro;]]><!--&euro;--><?p &euro;?>&amp;euro;</html>',
    'dense-json': json.dumps({f'field_{i:04d}': 'observed sample ' * 8
                              for i in range(1000)}).encode(),
    'padded-json': b'{}' + b' ' * 131071,
}
HASH = rb'[a-f0-9]{64}'
IMPLEMENTATION = re.compile(rb'("implementation":\{"adapter_id":"[^"]+","version":")[^"]+("'
                            rb',"package_sha256":")' + HASH + rb'(","descriptor_sha256":")' + HASH +
                            rb'(","runtime_closure":\{"sha256":")' + HASH + rb'(","bytes":)')


def comparable(name, data):
    if name == 'format-inventory.json':
        return re.sub(rb'^(\{"format":"regen.outputs/1","request_id":"format-)' + HASH,
                      rb'\1HASH', data, count=1)
    if name == 'format-provenance.json':
        # The compact carrier's third slot is the same invocation identity as the map member.
        data = re.sub(rb'^(\["regen.provenance.compact/1","[^"]+","|\{"format":"regen.provenance/1","invocation_sha256":")' + HASH,
                      rb'\1HASH', data, count=1)
        return IMPLEMENTATION.sub(rb'\1VERSION\2HASH\3HASH\4HASH\5', data)
    return data


def main(binary):
    old, new = shutil.which('regen'), Path(binary).resolve(strict=True)
    if not old or subprocess.check_output([old, '--version']).strip() != b'regen 2.0.0':
        sys.exit('Expected the published regen 2.0.0 on PATH')
    if new.samefile(old):
        sys.exit('Expected a separate patch build')
    print('fixture\tfrom\tto\tinput_bytes\told_exit\tnew_exit\tstdout_equal\tfiles\tartifact_sha256\tresult')
    failed = False
    for fixture, source, target in CASES:
        data = INLINE[fixture] if fixture in INLINE else (FIXTURES / fixture).read_bytes()
        with tempfile.TemporaryDirectory() as work:
            cwd = Path(work)
            (cwd / 'input').write_bytes(data)
            args = ['convert', '--from', source, '--to', target, '--input', 'input', '--output', 'out']
            if source == 'rst-needs':
                shutil.copyfile(FIXTURES / 'requirements/ubproject.toml', cwd / 'ubproject.toml')
                args += ['--needs-config', 'ubproject.toml']
            results = []
            for executable, label in ((old, 'old'), (new, 'new')):
                p = subprocess.run([executable, *args], cwd=cwd, stdout=subprocess.PIPE)
                results.append(p)
                if p.returncode == 0:
                    (cwd / 'out').rename(cwd / label)
            left, right = results
            stdout_equal = left.stdout == right.stdout
            same = stdout_equal and left.returncode == right.returncode == 0
            count, digest = 0, '-'
            if left.returncode == right.returncode == 0:
                files = sorted((cwd / 'old').iterdir())
                count = len(files)
                same &= [p.name for p in files] == sorted(p.name for p in (cwd / 'new').iterdir())
                for path in files:
                    other = cwd / 'new' / path.name
                    before = path.read_bytes()
                    if not path.name.startswith('format-'):
                        digest = hashlib.sha256(before).hexdigest()
                    same &= other.is_file() and comparable(path.name, before) == comparable(path.name, other.read_bytes())
            print(fixture, source, target, len(data), left.returncode, right.returncode, stdout_equal,
                  count, digest, 'passed' if same else 'failed', sep='\t', flush=True)
            failed |= not same
    return failed


if __name__ == '__main__':
    sys.exit(main(*sys.argv[1:]))
