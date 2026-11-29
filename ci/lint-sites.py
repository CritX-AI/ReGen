#!/usr/bin/env python3
"""Check the Linux workspace Clippy site record; --write records the current sites."""
import argparse
from collections import Counter, defaultdict
from functools import cache
import hashlib
import json
from pathlib import Path
import re
import platform
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
RECORD = ROOT / "ci/lint-sites.tsv"
PROFILES = [[], ["--no-default-features"], ["--features", "regen-cli/reqif,regen-cli/rst,regen-cli/sysml"], ["--all-features"]]
HEADER = '# profiles: ' + '; '.join(' '.join(profile) or 'default' for profile in PROFILES)
ITEM = re.compile(r"^( *)(?:(?:pub(?:\([^)]*\))?|unsafe|async|default|const|extern \"[^\"]*\") )*(?:(?:fn|struct|enum|union|trait|mod|type|static|const|macro_rules!)\s*([\w]+)|impl(?:<[^>]*>)?\s+([^{}]+))")


@cache
def source(path):
    return path.read_text(encoding="utf-8").splitlines()


@cache
def enclosing(path, line):
    # rustfmt puts enclosing items at successively smaller indentations.
    lines = source(path)
    depth = len(lines[line]) - len(lines[line].lstrip()) + 1
    items = []
    for index in range(line, -1, -1):
        text = lines[index]
        if not text.strip():
            continue
        indent = len(text) - len(text.lstrip())
        if indent >= depth:
            continue
        match = ITEM.match(text)
        if match:
            items.append((match[2] or match[3]).strip())
            depth = indent
        elif text.lstrip().startswith("}"):
            depth = indent
        if not depth:
            break
    return "::".join(reversed(items)) or "<module>"


def collect(records, sites):
    finished = False
    for record in records:
        message = json.loads(record)
        if message['reason'] == 'build-finished':
            finished = message['success']
        if message['reason'] != 'compiler-message':
            continue
        diag = message['message']
        if diag['level'] not in ('warning', 'error'):
            continue
        if diag['level'] == 'error':
            raise RuntimeError(diag['rendered'])
        manifest = Path(message['manifest_path'])
        if not manifest.is_relative_to(ROOT) or manifest.is_relative_to(ROOT / 'vendor'):
            continue
        lint = (diag['code'] or {}).get('code')
        if not lint:
            raise RuntimeError(diag['rendered'])
        for span in (s for s in diag['spans'] if s['is_primary']):
            # A macro's defining span can be outside the consuming crate.
            while not (ROOT / span['file_name']).is_file() and span.get('expansion'):
                span = span['expansion']['span']
            path = (ROOT / span['file_name']).resolve()
            relative = path.relative_to(ROOT).as_posix()
            line = span['line_start'] - 1
            item = enclosing(path, line)
            # Bind the source spelling, not the line number. Preserve multiplicity
            # of identical expressions; coalesce a site compiled in several targets.
            spelling = '\n'.join(s['text'].strip() for s in span['text'])
            key = (lint, manifest.parent.name, relative, item, hashlib.sha256(spelling.encode()).hexdigest()[:16])
            sites[key].add((line, span['column_start'], span['line_end'], span['column_end']))
    if not finished:
        raise RuntimeError('incomplete Clippy stream')


def base_record(revision):
    # Resolve the commit first: an unavailable revision is not a missing record.
    resolved = subprocess.run(['git', 'rev-parse', '--verify', '--quiet', '--end-of-options',
                               revision + '^{commit}'], stdout=subprocess.PIPE, text=True)
    if resolved.returncode:
        sys.exit(f'Cannot resolve lint comparison base {revision!r}.')
    commit = resolved.stdout.strip()
    path = RECORD.relative_to(ROOT).as_posix()
    if subprocess.check_output(['git', 'ls-tree', '--full-tree', commit, '--', path]):
        lines = subprocess.check_output(['git', 'show', f'{commit}:{path}'], text=True).splitlines()
        if lines[:1] == [HEADER]:
            return lines
    print(f'{commit} has no comparable lint record; checking current sites only')
    return None


def totals(lines):
    counts = Counter()
    for line in lines[1:]:
        lint, crate, _, _, _, count = line.split('\t')
        counts[lint, crate] += int(count)
    return counts


def check_totals(lines, base):
    current = totals(lines)
    previous = totals(base) if base is not None else Counter()
    print('lint\tcrate\tbase\tcurrent')
    for key in sorted(current.keys() | previous.keys()):
        print(*key, previous[key] if base is not None else '-', current[key], sep='\t')
    if base is not None and current - previous:
        sys.exit('lint totals exceed the base record: ' + str(dict(current - previous)))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--write', action='store_true')
    parser.add_argument('--config', help='Cargo config overlay, if needed')
    parser.add_argument('--base', help='compare per-lint, per-crate totals with this Git revision')
    args = parser.parse_args()
    if sys.platform != 'linux' or platform.machine() != 'x86_64':
        parser.error('this site record covers Linux x86_64 only')
    sites = defaultdict(set)
    for profile in PROFILES:
        command = ['cargo', 'clippy', *(['--config', args.config] if args.config else []), '--workspace', '--all-targets', '--locked', '--offline', '--target', 'x86_64-unknown-linux-gnu', *profile, '--message-format=json']
        with subprocess.Popen(command, cwd=ROOT, stdout=subprocess.PIPE, text=True, encoding='utf-8') as proc:
            collect(proc.stdout, sites)
            if proc.wait():
                raise SystemExit(proc.returncode)
    lines = ['\t'.join((*k, str(len(v)))) for k, v in sorted(sites.items())]
    lines.insert(0, HEADER)
    check_totals(lines, base_record(args.base) if args.base else None)
    if args.write:
        RECORD.write_text('\n'.join(lines) + '\n', encoding='utf-8', newline='\n')
    else:
        recorded = RECORD.read_text(encoding='utf-8').splitlines()
        if recorded[:1] != [HEADER]:
            sys.exit('lint record does not start with the current profiles')
        previous = set(recorded[1:])
        current = set(lines[1:])
        for sign, changes in [('+', current - previous), ('-', previous - current)]:
            for line in sorted(changes):
                print(sign, line)
        if previous != current:
            sys.exit('lint record differs: fix new sites and remove resolved sites')
    for column in (0, 1):
        counts = Counter()
        for key, locations in sites.items():
            counts[key[column]] += len(locations)
        print(dict(sorted(counts.items())))


if __name__ == '__main__':
    main()
