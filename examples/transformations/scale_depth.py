# SPDX-License-Identifier: Apache-2.0
"""Bracket the first unsuccessful conversion on single-chain inputs. Linux; run one command at a time under a memory limit."""
import argparse
import hashlib
import os
import json
from pathlib import Path
import shutil
import tempfile

from scale import COUNTS, TEMPLATES, sample
from scale_inputs import generate

DEADLINE = 12  # seconds per process; a stopped process counts as not successful


def chain(out, fmt, d):
    seq = '[' * d + '1' + ']' * d
    if fmt in ('json', 'yaml', 'jsonl'):
        out.write(seq + '\n')
    elif fmt == 'toml':
        out.write('x=' + seq + '\n')
    elif fmt in ('xml', 'xhtml'):
        out.write('<html xmlns="http://www.w3.org/1999/xhtml">' + '<div>'*(d-1) + 'x' + '</div>'*(d-1) + '</html>')
    elif fmt in ('html', 'commonmark', 'yaml-frontmatter', 'toml-frontmatter'):
        if fmt == 'html':
            out.write('<blockquote>'*d + '<p>x</p>' + '</blockquote>'*d)
        else:
            if fmt.endswith('frontmatter'):
                out.write('---\nx: 1\n---\n' if fmt.startswith('yaml') else '+++\nx=1\n+++\n')
            out.write('> '*d + 'x\n')
    elif fmt == 'sysml':
        out.write(''.join(f'package M{i} {{ ' for i in range(d)) + 'requirement <R1> R; ' + '}'*d)
    elif fmt == 'reqif':
        generate(out, fmt, 'small', count=d, depth=d)
    elif fmt in ('rst', 'rst-needs'):
        for i in range(d):
            indent = '   '*i
            out.write(f'{indent}.. req:: Channel {i}\n{indent}   :id: R{i}\n\n' if fmt == 'rst-needs' else f'{indent}- level {i}\n\n')
    elif fmt == 'needs-json':
        out.write('{"current_version":"v","versions":{"v":{"needs":{"R":{"id":"R","type":"req","title":"r","content":"", "custom":{"v":'+seq+'}}}}}}')
    elif fmt == 'sysml-json':
        out.write('[{"@id":"00000000-0000-4000-8000-000000000001","@type":"StateUsage","opaque":'+seq+'}]')
    else:
        raise ValueError(f'no nested value in the {fmt} table workload')


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--binary',type=Path,required=True)
    p.add_argument('--work',type=Path,required=True)
    p.add_argument('--log',type=Path,required=True)
    p.add_argument('--max-depth',type=int,default=128)
    a = p.parse_args()
    binary = a.binary.resolve(strict=True)
    with binary.open('rb') as executable:
        digest = hashlib.file_digest(executable, 'sha256').hexdigest()
    os.environ.pop('REGEN_EVIDENCE', None)
    with a.log.open('x') as log, tempfile.TemporaryDirectory(dir=a.work) as tmp:
        root = Path(tmp)
        shutil.copyfile(TEMPLATES/'ubproject.toml',root/'ubproject.toml')
        for fmt in COUNTS:
            if fmt in ('csv','sql-pg','sql-sqlite'):
                continue
            targets = {
                'json': ['json', 'yaml', 'toml', 'jsonl', 'xml'],
                'html': ['commonmark'], 'commonmark': ['commonmark', 'html'],
                'xml': ['xml', 'json', 'xhtml'], 'xhtml': ['xhtml', 'xml'],
                'sysml': ['sysml', 'json', 'sysml-json'],
                'rst-needs': ['rst-needs', 'json', 'needs-json'],
            }.get(fmt, [fmt, 'json'] if fmt in ('yaml','toml','jsonl','reqif','rst','sysml-json') else [fmt])
            for target in targets:
                cmd = (['normalize','--format',fmt] if fmt == target else ['convert','--from',fmt,'--to',target]) + ['--input','input','--output','out']
                if fmt == 'rst-needs':
                    cmd += ['--needs-config','ubproject.toml']
                def probe(d):
                    with (root/'input').open('w',encoding='utf-8') as f:
                        if fmt == 'json' and target == 'xml':
                            f.write('{"children":[' + '{"name":"x","namespace":"","attributes":[],"children":[' * d
                                    + '"text"' + ']}' * (d+1))
                        elif fmt == 'json' and target == 'toml':
                            f.write('{"x":' + '['*d + '1' + ']'*d + '}')
                        else:
                            chain(f, fmt, d)
                    runs = []
                    for _ in range(2):
                        if (root/'out').exists():
                            shutil.rmtree(root/'out')
                        runs.append(sample(binary,root,cmd,DEADLINE))
                    print(json.dumps(dict(source=fmt,target=target,depth=d,deadline_seconds=DEADLINE,cmd=cmd,input_bytes=(root/'input').stat().st_size,binary_sha256=digest,runs=runs)),file=log,flush=True)
                    return all(r['exit'] == 0 for r in runs)
                lo, hi = 0, 1
                while hi <= a.max_depth and probe(hi):
                    lo, hi = hi, min(2*hi,a.max_depth) if hi < a.max_depth else hi+1
                if lo == a.max_depth:
                    continue
                while hi-lo > 1:
                    mid = (hi+lo)//2
                    if probe(mid):
                        lo = mid
                    else:
                        hi = mid


if __name__ == '__main__':
    main()
