#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Measure clean site builds and locate their complete-evidence byte boundary on Linux."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import runpy
import subprocess
import sys
import tempfile
import time


GENERATOR = Path(__file__).with_name('generate-site-workload.py')
GENERATE = runpy.run_path(str(GENERATOR))['generate']
SIZES = (1_000, 5_000, 16_384)
COPIES = 65_536
LARGE_PROBE = 32_768
MAX_PAGES = {'bounded': SIZES[-1], 'large': 262_144}
MAX_GROWTH_KIB = 32
RECORDS = dict(summary='regen-summary.json', complete='regen-evidence.zip')
CONFORMANCE_TEST = 'site_cli::enabled::conformance::summary_at_bounded_page_ceiling'
SVG = b'<svg xmlns="http://www.w3.org/2000/svg"><g id="mark"/></svg>'
EVIDENCE_BUDGET = r'(?P<budget>report_bytes|provenance_bytes|spool_bytes)'
REFUSALS = (
    re.compile(r'complete site evidence ' + EVIDENCE_BUDGET + r': observed (?P<observed>\d+) bytes; allowed (?P<allowed>\d+) bytes;'),
    re.compile(r'complete/\S+ needs at least (?P<observed>\d+) bytes; ' + EVIDENCE_BUDGET + r' limit (?P<allowed>\d+) bytes;'),
)


def log(**row):
    print(json.dumps(row), flush=True)


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def generate_copy_site(root, pages, copies):
    GENERATE(root, pages)
    source = root / 'copied'
    source.mkdir()
    (source / 'mark.svg').write_bytes(SVG)
    files = [dict(resource='copied/mark.svg', destination='reference/mark.svg')]
    for i in range(copies - 1):
        name = f'{i:05}.txt'
        (source / name).write_bytes(f'{i:04x}'.encode('ascii'))
        files.append(dict(resource=f'copied/{name}', destination=f'reference/{name}'))
    config = root / 'site.json'
    data = json.loads(config.read_bytes())
    data['files'] = files
    with config.open('w', encoding='utf-8') as stream:
        json.dump(data, stream, separators=(',', ':'))
        stream.write('\n')
    template = root / 'page.html'
    text = template.read_text(encoding='utf-8')
    template.write_text(text.replace('</main>', '<a href="/reference/mark.svg#mark">Mark</a></main>'), encoding='utf-8')


def observe(command, workers):
    # wait4 accounts for this child only. Nothing writes --json's verbose inventory.
    with tempfile.TemporaryFile() as stdout, tempfile.TemporaryFile() as stderr:
        start = time.monotonic()
        with subprocess.Popen(command, env={**os.environ, 'REGEN_SITE_WORKERS': str(workers)},
                              stdin=subprocess.DEVNULL, stdout=stdout, stderr=stderr) as child:
            _, status, usage = os.wait4(child.pid, 0)
            elapsed = time.monotonic() - start
            child.returncode = os.waitstatus_to_exitcode(status)
        stdout.seek(0)
        stderr.seek(0)
        return dict(exit_code=child.returncode, seconds=elapsed, peak_rss_kib=usage.ru_maxrss,
                    stdout=stdout.read().decode('utf-8', 'replace').strip(),
                    stderr=stderr.read().decode('utf-8', 'replace').strip())


def evidence_refusal(row):
    if row['exit_code'] != 5:
        return None
    for line in row['stderr'].splitlines():
        for pattern in REFUSALS:
            match = pattern.search(line)
            if not match or not any(option in line[match.end():] for option in ('--evidence summary', '--capacity large')):
                continue
            observed, allowed = int(match['observed']), int(match['allowed'])
            if observed > allowed:
                return dict(budget=match['budget'], observed_bytes=observed, allowed_bytes=allowed)
    return None


def verify_delivery(root, pages, copies, evidence):
    out = root / 'out'
    html = count = size = 0
    for directory, _, names in os.walk(out):
        for name in names:
            html += name == 'index.html'
            count += 1
            size += (Path(directory) / name).stat().st_size
    if html != pages or count != pages + copies + 1 or not (out / 'sitemap.xml').is_file():
        raise ValueError(f'expected {pages} pages, {copies} copies and a sitemap; found {html} pages among {count} installed files')
    if copies:
        if (out / 'reference/mark.svg').read_bytes() != SVG:
            raise ValueError('installed SVG differs from the fragment-checked source')
        if copies > 1:
            last = copies - 2
            if (out / f'reference/{last:05}.txt').read_bytes() != f'{last:04x}'.encode('ascii'):
                raise ValueError('the last copy differs from its source')
    result = dict(installed_files=count, installed_bytes=size)
    for level, name in RECORDS.items():
        record = root / '.regen/runs/out' / name
        if record.is_file() != (level == evidence):
            raise ValueError(f'unexpected companion state for {record}')
        if level == evidence:
            result['record_bytes'] = record.stat().st_size
            if not result['record_bytes']:
                raise ValueError(f'empty companion record {record}')
        if level == evidence == 'summary':
            summary = json.loads(record.read_bytes())
            if (summary['format'], summary['operation'], summary['outputs']['count'], summary['outputs']['bytes']) != (
                    'regen.run-summary/1', 'regen.site', count, size):
                raise ValueError('the summary does not describe the installed site')
            result['output_set_sha256'] = summary['outputs']['set_sha256']
    return result


def probe(args, pages, evidence, capacity='bounded', copies=0, *, bilingual=True):
    with tempfile.TemporaryDirectory(dir=args.scratch, prefix='site-capacity-') as area:
        root = Path(area) / 'site'
        if copies:
            generate_copy_site(root, pages, copies)
        else:
            GENERATE(root, pages, bilingual=bilingual)
        command = [args.binary, 'run', '--root', root, '--evidence', evidence]
        if capacity != 'bounded':
            command.extend(('--capacity', capacity))
        row = dict(event='probe', pages=pages, copies=copies, evidence=evidence, languages=2 if bilingual else 1,
                   capacity=f'regen.site-capacity.{capacity}/2', **observe(command, args.workers))
        if row['exit_code'] == 0:
            try:
                row.update(verify_delivery(root, pages, copies, evidence))
            except (OSError, ValueError, KeyError) as error:
                log(**row, verification_error=str(error))
                raise
        elif evidence == 'complete':
            refusal = evidence_refusal(row)
            if refusal:
                if (root / 'out').exists() or (root / '.regen/runs/out' / RECORDS['complete']).exists():
                    raise ValueError('a refused complete build published delivery or evidence')
                row['refusal'] = refusal
        log(**row)
        if row['exit_code'] != 0 and 'refusal' not in row:
            reason = 'outside the complete-evidence byte boundary' if evidence == 'complete' else 'unexpectedly'
            raise ValueError(f'site build failed {reason}; see the probe')
        return row


def matrix(args):
    passed = True
    for evidence in ('none', 'summary'):
        previous = None
        for pages in SIZES:
            row = probe(args, pages, evidence)
            if previous:
                growth = (row['peak_rss_kib'] - previous['peak_rss_kib']) / (pages - previous['pages'])
                within = growth <= MAX_GROWTH_KIB
                log(event='growth', evidence=evidence, from_pages=previous['pages'], to_pages=pages,
                    kib_per_page=growth, maximum_kib_per_page=MAX_GROWTH_KIB, passed=within)
                passed &= within
            previous = row
    if not passed:
        raise ValueError('peak RSS growth exceeded 32 KiB per additional page')


def exact_boundary(sample, ceiling):
    # For this increasing workload, bracket the refusal then probe single-page increments by bisection.
    success = sample(2)
    if 'refusal' in success:
        raise ValueError('the two-page baseline did not admit complete evidence')
    while success['pages'] < ceiling:
        candidate = sample(min(ceiling, 2 * success['pages']))
        if 'refusal' in candidate:
            failure = candidate
            break
        success = candidate
    else:
        raise ValueError('the generated page count bound was reached before an evidence byte refusal')
    while failure['pages'] - success['pages'] > 1:
        candidate = sample((success['pages'] + failure['pages']) // 2)
        if 'refusal' in candidate:
            failure = candidate
        else:
            success = candidate
    return success, failure


def complete(args, capacity):
    accepted, refused = exact_boundary(
        lambda n: probe(args, n, 'complete', capacity, bilingual=False), MAX_PAGES[capacity],
    )
    # Exercise a published remedy on exactly the first rejected input, at the same capacity.
    probe(args, refused['pages'], 'summary', capacity, bilingual=False)
    log(event='complete_boundary', capacity=accepted['capacity'], accepted_pages=accepted['pages'],
        accepted_record_bytes=accepted['record_bytes'], refused_pages=refused['pages'],
        working_remedy='--evidence summary', **refused['refusal'])


def conformance(args):
    artifacts = Path(tempfile.mkdtemp(dir=args.scratch, prefix='site-capacity-artifacts-'))
    log(event='conformance_artifacts', path=str(artifacts), test=str(args.conformance_test), sha256=digest(args.conformance_test))
    with tempfile.TemporaryDirectory(dir=args.scratch, prefix='site-capacity-') as area:
        root = Path(area) / 'site'
        GENERATE(root, SIZES[-1])
        env = dict(os.environ, REGEN_CAPACITY_CONFORMANCE_ROOT=str(root),
                   REGEN_CAPACITY_CONFORMANCE_ARTIFACTS=str(artifacts), REGEN_SITE_WORKERS=str(args.workers))
        command = [args.conformance_test, '--ignored', '--exact', CONFORMANCE_TEST, '--nocapture']
        result = subprocess.run(command, env=env, stdin=subprocess.DEVNULL, capture_output=True, text=True, check=False)
        log(event='conformance', exit_code=result.returncode, stdout=result.stdout, stderr=result.stderr)
        result.check_returncode()
        verify_delivery(root, SIZES[-1], 0, 'summary')
    names = ('plan.json', 'invocation.json', 'inventory.json', RECORDS['summary'])
    log(event='conformance_documents', artifacts={name: dict(bytes=(artifacts / name).stat().st_size,
        sha256=digest(artifacts / name)) for name in names})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binary', type=Path, help='release regen executable')
    parser.add_argument('scratch', type=Path, help='existing directory on the test filesystem')
    parser.add_argument('--case', choices=('all', 'matrix', 'pages', 'copies', 'large', 'complete', 'conformance'), default='all')
    parser.add_argument('--conformance-test', type=Path, help='release regen binary unit-test executable; required for all/conformance')
    parser.add_argument('--pages', type=int, help='page count for one clean probe (--case pages)')
    parser.add_argument('--evidence', choices=('none', 'summary'), help='evidence level for --case pages')
    parser.add_argument('--capacity', choices=MAX_PAGES, help='capacity for --case pages or --case complete')
    parser.add_argument('--workers', type=int, default=8, help='set REGEN_SITE_WORKERS for every build')
    args = parser.parse_args()
    if sys.platform != 'linux':
        parser.error('measurement uses Linux wait4 peak RSS in KiB')
    if not 1 <= args.workers <= 8:
        parser.error('--workers must be between 1 and 8')
    if args.case in ('all', 'conformance') and not args.conformance_test:
        parser.error('--conformance-test is required for all/conformance')
    if args.case == 'pages' and (not args.pages or args.pages < 2 or args.pages % 2):
        parser.error('--case pages requires an even --pages count of at least two')
    if args.case != 'pages' and (args.pages is not None or args.evidence):
        parser.error('--pages and --evidence apply only to --case pages')
    if args.capacity and args.case not in ('pages', 'complete'):
        parser.error('--capacity applies only to --case pages or --case complete')
    args.binary = args.binary.resolve(strict=True)
    args.scratch = args.scratch.resolve(strict=True)
    if args.conformance_test:
        args.conformance_test = args.conformance_test.resolve(strict=True)
    log(event='configuration', binary=str(args.binary), binary_sha256=digest(args.binary),
        fixture_sha256=digest(GENERATOR), driver_sha256=digest(Path(__file__)), workers=args.workers)
    if args.case == 'pages':
        probe(args, args.pages, args.evidence or 'summary', args.capacity or 'bounded')
    if args.case in ('all', 'matrix'):
        matrix(args)
    if args.case in ('all', 'copies'):
        probe(args, SIZES[-1], 'none', copies=COPIES)
    if args.case in ('all', 'large'):
        probe(args, LARGE_PROBE, 'summary', 'large')
    if args.case in ('all', 'complete'):
        for capacity in (args.capacity,) if args.capacity else MAX_PAGES:
            complete(args, capacity)
    if args.case in ('all', 'conformance'):
        conformance(args)


if __name__ == '__main__':
    main()
