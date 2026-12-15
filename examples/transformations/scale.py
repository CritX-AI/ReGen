# SPDX-License-Identifier: Apache-2.0
"""Linux release benchmark. Run one command at a time under a memory limit (the published measurements used 8 GiB).
Each process is started by a small launcher, so that its peak memory is its own and not this script's.

python3 scale.py --binary /abs/release/regen --work /scratch --log /scratch/runs.jsonl
A fresh temporary root per input and fresh output per sample. No generated input is retained.
A process still running at --seconds is stopped: its point has no completion time and is not a refusal, and
its second sample is not run. Every record states the limit it ran under.
"""
import argparse
import hashlib
import itertools
import json
import os
from pathlib import Path
import shutil
import statistics
import sys
import tempfile
import time
import zipfile

from scale_inputs import CLASSES, COUNTS, TEMPLATES, generate

REQ = {'reqif', 'rst-needs', 'sysml', 'sysml-json'}
TARGETS = {
    'json': ['toml', 'yaml', 'jsonl', 'xml', 'sql-pg', 'sql-sqlite', 'rst', *sorted(REQ)],
    'yaml': ['json', 'toml'], 'toml': ['json', 'yaml'], 'jsonl': ['json', 'csv'],
    'csv': ['jsonl', 'json'], 'xml': ['json', 'xhtml'], 'xhtml': ['xml'],
    'commonmark': ['html'], 'html': ['commonmark'], 'rst': ['json'], 'needs-json': ['rst-needs'],
    'sql-pg': ['sql-sqlite', 'json', 'toml'], 'sql-sqlite': ['sql-pg', 'json', 'toml'],
    **{f: ['json', *sorted(REQ - {f})] for f in REQ}, 'yaml-frontmatter': [], 'toml-frontmatter': [],
}
TARGETS['rst-needs'].append('needs-json')
TARGETS['reqif'].append('toml')
EVIDENCE = {'regen-summary.json', 'regen-evidence.zip'}


# A fresh shell forks the measured child. The pipe keeps that child alive and
# unexecuted until this Python subreaper adopts it, so wait4 sees its true peak.
LAUNCHER = """
import ctypes, os, select, signal, subprocess, sys, time
record, deadline, *argv = sys.argv[1:]
libc = ctypes.CDLL(None, use_errno=True)
if libc.prctl(36, 1, 0, 0, 0):  # PR_SET_CHILD_SUBREAPER
    raise OSError(ctypes.get_errno(), 'prctl(PR_SET_CHILD_SUBREAPER)')
ready, start_child = os.pipe()
out = os.dup(1)
start = time.monotonic_ns()
try:
    launch = subprocess.run(
        ['/bin/sh', '-c', f'''
        (read -r go && exec "$@" {ready}<&- {out}>&-) <&{ready} >&{out} &
        printf '%s\\n' "$!"
        ''', 'launcher', *argv],
        stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, pass_fds=(ready, out), check=True,
    )
    pid = int(launch.stdout)
    os.setpgid(pid, pid)
    handle = os.pidfd_open(pid)
    os.write(start_child, b'go\\n')
finally:
    os.close(ready)
    os.close(start_child)
    os.close(out)
try:
    stopping = not select.select([handle], [], [], max(0, float(deadline) - (time.monotonic_ns() - start) / 1e9))[0]
    if stopping:
        # The child has not been reaped. Its pid cannot name a different process group.
        try:
            os.killpg(pid, signal.SIGKILL)
        except ProcessLookupError:
            os.kill(pid, signal.SIGKILL)
    _, status, usage = os.wait4(pid, 0)
finally:
    os.close(handle)
seconds = (time.monotonic_ns() - start) / 1e9
stopped = stopping and os.waitstatus_to_exitcode(status) == -signal.SIGKILL
with open(record + '.tmp', 'w') as out:
    out.write(f'{status} {usage.ru_maxrss} {seconds} {int(stopped)}')
os.replace(record + '.tmp', record)
"""


def sample(binary, root, cmd, deadline):
    out = root / 'out'
    record = root / 'launcher'
    record.unlink(missing_ok=True)
    with (root / 'stdout').open('wb') as stdout, (root / 'stderr').open('wb') as stderr:
        actions = [(os.POSIX_SPAWN_DUP2, stdout.fileno(), 1), (os.POSIX_SPAWN_DUP2, stderr.fileno(), 2)]
        launcher = [sys.executable, '-I', '-S', '-c', LAUNCHER, str(record), str(deadline), str(binary), *cmd, '--root', str(root)]
        pid = os.posix_spawn(sys.executable, launcher, os.environ, file_actions=actions)
        _, launched = os.waitpid(pid, 0)
    if launched or not record.exists():
        raise RuntimeError(f'measurement launcher failed (exit {os.waitstatus_to_exitcode(launched)}): {record}')
    status, rss, elapsed, stopped = record.read_text().split()
    timed_out = stopped == '1'
    rc = os.waitstatus_to_exitcode(int(status))
    files = {f.relative_to(out).as_posix(): f.stat().st_size for f in out.rglob('*') if f.is_file()}
    evidence = sum(v for k, v in files.items() if k in EVIDENCE)
    stdout_size = (root / 'stdout').stat().st_size
    product = sum(files.values()) - evidence + (stdout_size if cmd[0] == 'trace' and rc == 0 else 0)
    msg = (root / 'stderr').read_text(errors='replace').strip()
    return dict(exit=rc, timed_out=timed_out, seconds=None if timed_out else float(elapsed), rss_bytes=int(rss)*1024,
                product_bytes=product, evidence_bytes=evidence, stdout_bytes=stdout_size, files=files, diagnostic=msg)


def sha256(stream):
    return hashlib.file_digest(stream, 'sha256').hexdigest()


def zip_members(path):
    with zipfile.ZipFile(path) as archive:
        members = {}
        for info in archive.infolist():
            if not info.is_dir():
                if info.filename in members:
                    raise zipfile.BadZipFile(f'duplicate member {info.filename!r}')
                with archive.open(info) as member:
                    members[info.filename] = dict(bytes=info.file_size, sha256=sha256(member))
        return members


def run_reqifz(a, log):
    """Measure installed packed or unpacked results and independently hash their attachments."""
    targets = a.targets or ('reqifz', 'reqif', 'json')
    with tempfile.TemporaryDirectory(dir=a.work) as tmp:
        root = Path(tmp)
        input_path = root / 'input.reqifz'
        os.link(a.reqifz, input_path)
        nbytes = input_path.stat().st_size
        with input_path.open('rb') as stream:
            input_sha256 = sha256(stream)
        input_members = zip_members(input_path)
        documents = [name for name in input_members if name.lower().endswith('.reqif')]
        if len(documents) != 1:
            sys.exit('the packed ReqIF benchmark needs exactly one .reqif member')
        document, = documents
        attachments = {k: v for k, v in input_members.items() if k != document}
        missed = False
        for target in targets:
            if not room(a, a.repeat):
                sys.exit(f'budget reached before packed ReqIF to {target} was complete')
            primary = f'result.{target}'
            cmd = ['convert', '--from', 'reqif', '--to', 'json'] if target == 'json' else ['normalize', '--format', 'reqif']
            cmd += ['--input', input_path.name, '--output', 'out', '--destination', primary,
                    '--capacity', 'bounded', '--evidence', 'none']
            out = root / 'out'
            runs = []
            for _ in range(a.repeat):
                if out.exists():
                    shutil.rmtree(out)
                got = sample(a.binary, root, cmd, a.seconds)
                runs.append(got)
                got['file_count'] = len(got['files'])
                if got['exit'] or got['timed_out']:
                    missed = True
                    if got['timed_out']:
                        break
                    continue
                got['input_mb_per_second'] = nbytes / 1_000_000 / got['seconds']
                files = {}
                for name, length in got['files'].items():
                    with (out / name).open('rb') as stream:
                        files[name] = dict(bytes=length, sha256=sha256(stream))
                got['file_sha256'] = {k: v['sha256'] for k, v in files.items()}
                if target == 'reqifz':
                    try:
                        members = zip_members(out / primary)
                    except (OSError, zipfile.BadZipFile) as e:
                        got['verification_error'] = str(e)
                        members = {}
                    got['packed_members'] = members
                    got['attachments_verified'] = (set(files) == {primary} and document in members
                                                   and {k: v for k, v in members.items() if k != document} == attachments)
                else:
                    got['attachments_verified'] = primary in files and {k: v for k, v in files.items() if k != primary} == attachments
                missed |= not got['attachments_verified']
            record = dict(source='reqifz', target=target, operation=cmd[0], capacity='bounded', evidence='none',
                          cmd=cmd, deadline_seconds=a.seconds, binary_sha256=a.binary_sha256,
                          input_bytes=nbytes, input_sha256=input_sha256, input_members=input_members, runs=runs)
            if target == 'reqifz':
                digests = [r.get('file_sha256', {}).get(primary) for r in runs]
                record['output_digests_match'] = len(digests) == a.repeat and None not in digests and len(set(digests)) == 1
                missed |= not record['output_digests_match']
            print(json.dumps(record, separators=(',', ':')), file=log, flush=True)
    if missed:
        sys.exit('one or more packed ReqIF samples failed; see the log')


def room(a, processes):
    """Whether `processes` more processes, each at most --seconds, end within --budget-seconds."""
    return a.until is None or time.monotonic() + processes * a.seconds < a.until


NAMED = {
    'sql-to-json-rows': [('sql-pg', 'json'), ('sql-sqlite', 'json')],
    'jsonl-table-to-requirements': [('jsonl', 'json')],
}


def plain_limits(fmt, nbytes, runs):
    """Large plain command targets. A refusal or stop is a miss, never a throughput sample."""
    failures = []
    floors = dict.fromkeys(('json', 'csv', 'jsonl', 'xml', 'xhtml'), 50)
    floors.update(dict.fromkeys(('yaml', 'toml', 'sql-pg', 'sql-sqlite', 'reqif', 'needs-json', 'sysml-json'), 20))
    for i, observation in enumerate(runs, 1):
        if observation['exit'] or observation['timed_out']:
            failures.append(f'sample {i}: command did not complete successfully')
            continue
        if nbytes >= 8_000_000 and observation['seconds'] > 0.060 + nbytes / (floors.get(fmt, 10) * 1_000_000):
            failures.append(f'sample {i}: throughput below {floors.get(fmt, 10)} MB/s')
        multiplier = 16 if fmt in REQ | {'rst', 'needs-json'} else 8
        if fmt not in {'csv', 'jsonl', 'sql-pg', 'sql-sqlite'} and observation['rss_bytes'] > (64 << 20) + multiplier * nbytes:
            failures.append(f'sample {i}: process peak above 64 MiB + {multiplier} times input')
    return failures


ROWS = {'csv', 'jsonl', 'sql-pg', 'sql-sqlite'}


def matrix_failures(records):
    """Compare only commands with the same route, input shape and capacity."""
    baselines = {}
    row_peaks = {}
    failures = []
    for r in records:
        if r.get('preparation_failed') or r['size'] != 'large':
            continue
        route = (r['source'], r['target'], r['capacity'], r['seed'], r['depth'], r['width'])
        ok = [s for s in r['runs'] if not s['exit'] and not s['timed_out']]
        if not ok or r['evidence'] not in ('default', 'none'):
            continue
        if r['operation'] in ('convert', 'normalize', 'roundtrip'):
            kind = 'roundtrip' if r['operation'] == 'roundtrip' else 'convert'
            baselines[route, r['input_bytes'], kind] = statistics.median(s['seconds'] for s in ok)
            if r['source'] in ROWS and kind == 'convert':
                row_peaks[route, r['operation'], r['count'] or 100_000] = max(s['rss_bytes'] for s in ok)
    for r in records:
        if r.get('preparation_failed') or r['size'] != 'large':
            continue
        route = (r['source'], r['target'], r['capacity'], r['seed'], r['depth'], r['width'])
        if r['source'] in ROWS and r['operation'] in ('convert', 'normalize') and r['evidence'] in ('default', 'none'):
            small = row_peaks.get((route, r['operation'], 100_000))
            if small is not None and (r['count'] == 1_000_000 or r['input_bytes'] > 1 << 30):
                if any(abs(s['rss_bytes'] - small) > 16 << 20 for s in r['runs']):
                    failures.append(f'{route}: row-count peak RSS difference exceeds 16 MiB')
        elif r['operation'] in ('measure', 'trace') or r['evidence'] in ('summary', 'complete'):
            kind = 'roundtrip' if r['operation'] == 'roundtrip' else 'convert'
            baseline = baselines.get((route, r['input_bytes'], kind))
            if baseline is None:
                failures.append(f'{route}: missing successful plain {kind} for evidence timing')
                continue
            ceiling = 5 * baseline if r['evidence'] == 'complete' else 2 * baseline + 0.050
            for s in r['runs']:
                if s['exit'] or s['timed_out'] or s['seconds'] > ceiling:
                    failures.append(f'{route}: {r["operation"]} at {r["evidence"]} missed its time target')
                if r['evidence'] == 'summary' and s['evidence_bytes'] > 4096:
                    failures.append(f'{route}: summary above 4 KiB')
    return failures


def run(a, fmt, size, target, settings, log, mode=None):
    """Measure one route; False where the budget left points of it unmeasured (nothing is recorded for them)."""
    if not room(a, 1):
        return False
    with tempfile.TemporaryDirectory(dir=a.work) as tmp:
        root = Path(tmp)
        for name in ('ubproject.toml', 'mapping.json', 'loss.json'):
            shutil.copyfile(TEMPLATES / name, root / name)
        variant = 'array' if target == 'jsonl' else 'strings' if target == 'csv' else None
        if mode == 'jsonl-table-to-requirements':
            variant = 'strings'
        special = fmt == 'json' and target in REQ | {'rst', 'xml', 'sql-pg', 'sql-sqlite'}
        with (root / 'input').open('w', encoding='utf-8', newline='') as f:
            generate(f, target if special else fmt, size, a.seed, depth=a.depth, count=a.count, variant=variant, width=a.width)
        options = []
        if {fmt, target} & (REQ | {'rst', 'needs-json'}):
            options = ['--needs-config', 'ubproject.toml', '--mapping', 'mapping.json', '--loss', 'loss.json']
        if mode:
            options += ['--conversion', mode]
            if mode == 'jsonl-table-to-requirements':
                mapping = {'format': 'regen.records-mapping/2', 'sets': [{
                    'records': '', 'type': 'req', 'id': 'id', 'text': 'text',
                    'exclude': ['module', 'priority', 'verifies', 'samples', 'valid', 'reading', 'waived'],
                }]}
                (root / 'columns.json').write_text(json.dumps(mapping))
                options += ['--mapping', 'columns.json']
        if special:
            prep = ['convert','--from',target,'--to','json','--input','input','--output','out',*options]
            got = sample(a.binary, root, prep, a.seconds)
            if got['exit']:
                print(json.dumps(dict(preparation_failed=True, source=fmt, target=target, size=size, seed=a.seed,
                                      binary_sha256=a.binary_sha256, capacity='default', evidence='default',
                                      deadline_seconds=a.seconds, cmd=prep, input_bytes=(root/'input').stat().st_size,
                                      **got)), file=log, flush=True)
                if size in ('large', 'extreme') and any(cap in ('default', 'bounded') and level in ('default', 'none')
                                                         for cap, level in settings):
                    a.checked_samples += 1
                    a.missed = True
                return True
            (root/'out/result.json').replace(root/'input')
            shutil.rmtree(root/'out')
        nbytes = (root/'input').stat().st_size
        for cap, level in settings:
            for op in a.ops:
                if op == 'normalize' and fmt != target or op == 'roundtrip' and fmt == target:
                    continue
                if fmt == target == 'html':
                    continue
                if not room(a, a.repeat):
                    return False
                cmd = [op, '--format', fmt] if op == 'normalize' else [op,'--from',fmt,'--via' if op == 'roundtrip' else '--to',target]
                cmd += ['--input','input',*options]
                if fmt == 'reqif' and target == 'toml':
                    cmd += ['--conversion','reqif-to-needs-config']
                if op != 'trace' or level not in ('default','none'):
                    cmd += ['--output','out']
                if op == 'trace' and a.max_elements is not None:
                    cmd += ['--max-elements', str(a.max_elements)]
                if cap != 'default':
                    cmd += ['--capacity',cap]
                if level != 'default':
                    cmd += ['--evidence',level]
                runs = []
                for _ in range(a.repeat):
                    if (root/'out').exists():
                        shutil.rmtree(root/'out')
                    if op == 'trace' and '--output' in cmd:
                        (root/'out').mkdir()
                    got = sample(a.binary, root, cmd, a.seconds)
                    runs.append(got)
                    if got['timed_out'] or got['exit'] < 0:
                        # A killed install may leave a journal in this disposable root.
                        for p in root.glob('.regen-*'):
                            shutil.rmtree(p) if p.is_dir() else p.unlink()
                    if got['timed_out']:
                        # A second stop would add no completion time.
                        break
                record = dict(source=fmt, target=target, size=size, count=a.count, depth=a.depth, width=a.width, seed=a.seed, capacity=cap,
                              evidence=level, operation=op, deadline_seconds=a.seconds, cmd=cmd, input_bytes=nbytes, runs=runs)
                record['binary_sha256'] = a.binary_sha256
                if ((size == 'large' and cap in ('default', 'bounded'))
                    or (size == 'extreme' and (fmt in ROWS and cap in ('default', 'bounded') or cap == 'large'))) and level in ('default', 'none') and op in ('convert', 'normalize'):
                    a.checked_samples += len(runs)
                    record['plain_limit_failures'] = plain_limits(fmt, nbytes, runs)
                    if a.check_plain and size == 'large' and fmt in ROWS and a.count is None:
                        a.row_input_bytes = nbytes
                    if a.check_gib and nbytes <= 1 << 30:
                        record['plain_limit_failures'].append('generated row workload did not exceed 1 GiB')
                    a.missed |= bool(record['plain_limit_failures'])
                for key in ('seconds','rss_bytes','product_bytes','evidence_bytes'):
                    values = [r[key] for r in runs if not r['timed_out']]
                    record[key] = [min(values),statistics.median(values),max(values)] if values else []
                    record[key+'_per_input_byte'] = [v/nbytes for v in record[key]] if nbytes else []
                print(json.dumps(record, separators=(',',':')), file=log, flush=True)
    return True


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--binary',type=Path,required=True)
    p.add_argument('--work',type=Path,required=True)
    p.add_argument('--log',type=Path,required=True,help='new JSON Lines result file')
    p.add_argument('--reqifz',type=Path,metavar='FILE',help='benchmark this packed ReqIF archive instead of the matrix; use the same filesystem as --work')
    p.add_argument('--formats',nargs='+',choices=COUNTS,default=list(COUNTS))
    p.add_argument('--sizes',nargs='+',choices=CLASSES,default=CLASSES)
    p.add_argument('--ops',nargs='+',choices=('convert','normalize','measure','trace','roundtrip'),default=('convert','normalize','measure','trace','roundtrip'))
    p.add_argument('--targets',nargs='+',help='filter destinations; self means the source format; with --reqifz use reqifz, reqif or json')
    p.add_argument('--settings',choices=('all','default','explicit'),default='all')
    p.add_argument('--conversion', choices=NAMED, help='measure only this named forward route')
    p.add_argument('--check-plain', action='store_true', help='exit unsuccessfully on missed large plain command targets')
    p.add_argument('--seed',type=int,default=1)
    p.add_argument('--count',type=int)
    p.add_argument('--depth',type=int)
    p.add_argument('--width',type=int,help='CSV column or ReqIF attribute-definition count')
    p.add_argument('--max-elements',type=int,help='trace listing limit; default is chosen by the executable')
    p.add_argument('--seconds',type=int,default=60,help='per process; a stopped process is neither a time nor a refusal')
    p.add_argument('--repeat',type=int,default=2)
    p.add_argument('--budget-seconds',type=int,help='start no process that could end after this many seconds')
    a = p.parse_args()
    if a.repeat < 2 or a.seconds < 1:
        p.error('need at least two samples and a positive deadline')
    a.until = None if a.budget_seconds is None else time.monotonic() + a.budget_seconds
    a.binary = a.binary.resolve(strict=True)
    with a.binary.open('rb') as exe:
        a.binary_sha256 = sha256(exe)
    os.environ.pop('REGEN_EVIDENCE', None)
    if a.reqifz:
        if a.targets and set(a.targets) - {'reqifz', 'reqif', 'json'}:
            p.error('--reqifz targets are reqifz, reqif and json')
        if a.conversion or a.check_plain:
            p.error('--reqifz cannot be combined with --conversion or --check-plain')
        a.reqifz = a.reqifz.resolve(strict=True)
        with a.log.open('x') as log:
            run_reqifz(a, log)
        return
    a.missed = False
    a.row_input_bytes = 0
    a.check_gib = False
    a.checked_samples = 0
    if a.conversion:
        a.ops = ['convert']
    settings = [('default','default')] if a.settings != 'explicit' else []
    if a.settings != 'default':
        settings += list(itertools.product(('bounded','large'),('none','summary','complete')))
    with a.log.open('x') as log:
        for size in a.sizes:
            for fmt in a.formats:
                for target in [fmt, *TARGETS[fmt]]:
                    if a.targets and target not in a.targets and not (target == fmt and 'self' in a.targets):
                        continue
                    if a.conversion and (fmt, target) not in NAMED[a.conversion]:
                        continue
                    if not run(a,fmt,size,target,settings,log,a.conversion):
                        sys.exit(f'budget reached before {fmt} to {target} ({size}) was complete')
                    if a.check_plain and size == 'large' and fmt in ROWS and a.count is None and a.row_input_bytes:
                        # Reuse the large shape: the extreme generator changes width and depth as well as row count.
                        old_ops = a.ops
                        a.ops = [op for op in a.ops if op in ('convert', 'normalize')]
                        plain = [(cap, level) for cap, level in settings if cap in ('default', 'bounded') and level in ('default', 'none')]
                        counts = [1_000_000]
                        if fmt in ('csv', 'jsonl'):
                            counts.append(max(1_000_001, (110_000 * (1 << 30)) // a.row_input_bytes + 1))
                        for a.count in counts:
                            a.check_gib = a.count > 1_000_000
                            if not run(a, fmt, size, target, plain, log, a.conversion):
                                sys.exit(f'budget reached before the {a.count}-row command')
                        a.count, a.ops = None, old_ops
                        a.row_input_bytes = 0
                        a.check_gib = False
    if a.check_plain:
        with a.log.open() as stream:
            misses = matrix_failures([json.loads(line) for line in stream])
        if misses:
            sys.exit('\n'.join(dict.fromkeys(misses)))
    if a.check_plain and not a.checked_samples:
        sys.exit('no large plain command samples were checked')
    if a.check_plain and a.missed:
        sys.exit('one or more measured plain command targets were missed; see the log')


if __name__ == '__main__':
    main()
