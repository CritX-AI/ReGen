#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Measure clean and single-file-edit site installations on a disposable Linux filesystem."""
import argparse
import errno
import fcntl
import hashlib
import json
import math
import os
from pathlib import Path
import runpy
import shutil
import stat
import struct
import subprocess
import tempfile
import time
import threading

FIXTURE = runpy.run_path(str(Path(__file__).with_name('generate-asset-workload.py')))
CASES = {'24MiB': (24 << 20, 1, 1), '1GiB-clone': ((1 << 30) + 1, 1, 1),
         '1GiB-stream': ((1 << 30) + 1, 1, 1), '130MiB': (130 << 20, 150, 4),
         '10GiB': (10 << 30, 640, 8)}


def measure(binary, root, inventory=True):
    with tempfile.TemporaryFile(dir=root.parent) as output:
        start = time.monotonic()
        command = [binary, 'run', '--root', root]
        if inventory:
            command.append('--json')
        with subprocess.Popen(command,
                              stdin=subprocess.DEVNULL, stdout=output) as child:
            _, status, usage = os.wait4(child.pid, 0)
            elapsed = time.monotonic() - start
            child.returncode = os.waitstatus_to_exitcode(status)
            if child.returncode:
                output.seek(0)
                raise RuntimeError(f'{command}: exit {child.returncode}: {output.read(4096)!r}')
        if not inventory:
            return {'seconds': elapsed, 'peak_rss_kib': usage.ru_maxrss}
        output.seek(0)
        result = json.load(output)
    return {'seconds': elapsed, 'peak_rss_kib': usage.ru_maxrss, 'trust': result['trust'],
            'installed_bytes': sum(entry['bytes'] for entry in result['inventory'])}


def physical_extents(stream):
    """Linux FIEMAP, without FIEMAP_FLAG_SYNC: sampling must not force writeback."""
    pieces = []
    start = 0
    buf = bytearray(32 + 128 * 56)
    while True:
        struct.pack_into('=QQIIII', buf, 0, start, (1 << 64) - 1 - start, 0, 0, 128, 0)
        try:
            fcntl.ioctl(stream.fileno(), 0xc020660b, buf)
        except OSError as error:
            if error.errno in (errno.ENOTTY, errno.EOPNOTSUPP, errno.EINVAL, errno.ENOSYS):
                return None
            raise
        count = struct.unpack_from('=I', buf, 20)[0]
        for i in range(count):
            offset = 32 + 56 * i
            logical, physical, length = struct.unpack_from('=QQQ', buf, offset)
            flags = struct.unpack_from('=I', buf, offset + 40)[0]
            if not physical or flags & (0x2 | 0x4 | 0x8 | 0x200):
                return None  # Unknown, delayed, encoded or inline: use allocated blocks.
            pieces.append((physical, physical + length))
            start = logical + length
            if flags & 1:
                return pieces
        if count < 128:
            return pieces


def used_bytes(root):
    seen = set()
    regions = []
    total = fallbacks = 0
    for folder, dirs, files in os.walk(root):
        for name in dirs + files:
            try:
                path = Path(folder) / name
                st = path.lstat()
                inode = st.st_dev, st.st_ino
                if inode in seen:
                    continue
                seen.add(inode)
                if stat.S_ISREG(st.st_mode):
                    with path.open('rb') as stream:
                        pieces = physical_extents(stream)
                    if pieces is not None:
                        regions.extend((st.st_dev, a, b) for a, b in pieces)
                        continue
                    fallbacks += 1
                total += st.st_blocks * 512
            except FileNotFoundError:
                continue
    device, end = None, 0
    for dev, a, b in sorted(regions):
        if dev != device:
            device, end = dev, 0
        total += max(0, b - max(end, a))
        end = max(end, b)
    return total, fallbacks


def storage(root, action):
    """Sample distinct data extents; report block fallbacks, not an exact device-wide peak."""
    initial, fallbacks = used_bytes(root)
    peak = initial
    failures = []
    stop = threading.Event()
    def observe():
        nonlocal peak, fallbacks
        try:
            while not stop.wait(0.005):
                value, opaque = used_bytes(root)
                peak, fallbacks = max(peak, value), max(fallbacks, opaque)
        except OSError as error:
            failures.append(error)
    thread = threading.Thread(target=observe)
    thread.start()
    try:
        action()
    finally:
        stop.set()
        thread.join()
    if failures:
        raise failures[0]
    end, opaque = used_bytes(root)
    return {'initial': initial, 'final': end, 'sampled_peak': max(peak, end),
            'block_fallback_files': max(fallbacks, opaque)}


def host_counts(test_binary, root, large):
    test = 'file_above_one_gib' if large else 'measured_files'
    command = [test_binary, '--exact', 'host::copies::install_tests::' + test, '--ignored']
    edit = root / 'edit'
    edit.write_bytes(b'a' * 4096)
    bindings = []
    for file in sorted((root / 'media').iterdir()):
        with file.open('rb') as stream:
            digest = hashlib.file_digest(stream, 'sha256').hexdigest()
        bindings.append(dict(format='regen.copy-binding/1', resource='media/' + file.name,
                             destination='assets/' + file.name, length=str(file.stat().st_size), sha256=digest))
    previous = json.dumps(bindings)
    for phase in ('clean', 'edit'):
        if phase == 'edit':
            (root / 'previous.json').write_text(previous)
            edit.write_bytes(b'b' * 4096)
        generated = dict(format='regen.copy-binding/1', resource='edit', destination='index.txt',
                         length=str(edit.stat().st_size), sha256=hashlib.sha256(edit.read_bytes()).hexdigest())
        (root / 'bindings.json').write_text(json.dumps(bindings + [generated]))
        subprocess.run(command, env={**os.environ, 'REGEN_COPY_FIXTURE': str(root)}, check=True,
                       stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, timeout=300)
        keys = ['read_bytes', 'written_bytes', 'hashed_bytes', 'synced_bytes', 'file_syncs',
                'directory_syncs', 'filesystem_syncs', 'journal_bytes']
        yield phase, dict(zip(keys, json.loads((root / 'counts.json').read_bytes()), strict=True))


def pairs(binary, scratch, name, count, host_tests):
    total, files, pages = CASES[name]
    with tempfile.TemporaryDirectory(dir=scratch) as area:
        root = Path(area) / 'site'
        FIXTURE['generate'](root, total, files, pages)
        if name == '1GiB-stream':
            # Incompatible source/destination CoW policy exercises the real fallback.
            media = root / 'media/clip-0000.bin'
            media.unlink()
            media.touch()
            subprocess.run(['chattr', '+C', media], check=True, stdin=subprocess.DEVNULL)
            FIXTURE['write_bytes'](media, total, 0)
        page = root / 'page-0.json'
        original = page.read_text()
        rows = []
        def reset():
            for name_to_remove in ['out', '.regen', '.regen-stage-out.pages']:
                directory = root / name_to_remove
                if directory.exists():
                    shutil.rmtree(directory)
        for pair in range(count):
            reset()
            page.write_text(original)
            os.sync()
            clean = measure(binary, root)
            page.write_text(original.replace('Page 0', f'Edited {pair}'))
            edit = measure(binary, root)
            rows.append({'clean': clean, 'edit': edit})
            print(json.dumps({'case': name, 'pair': pair, **rows[-1]}), flush=True)
        observed = {}
        for phase in ('clean', 'edit'):
            durations = sorted(row[phase]['seconds'] for row in rows)
            observed[phase] = {'p90_seconds': durations[math.ceil(0.9 * count) - 1],
                               'peak_rss_kib': max(row[phase]['peak_rss_kib'] for row in rows)}
            print(json.dumps({'case': name, 'phase': phase, 'samples': count, **observed[phase]}), flush=True)
        reset()
        page.write_text(original)
        clean_disk = storage(root, lambda: measure(binary, root))
        page.write_text(original.replace('Page 0', 'Edited disk sample'))
        edit_disk = storage(root, lambda: measure(binary, root))
        print(json.dumps({'case': name, 'data_extent_bytes': {'clean': clean_disk, 'edit': edit_disk}}), flush=True)
        checks = {}
        if name.startswith('1GiB-'):
            stream = name.endswith('-stream')
            checks['requested_transfer_observed'] = all(row['clean']['trust']['copies']['streamed'] == int(stream)
                                                         and row['clean']['trust']['copies']['cloned'] == 2 - int(stream)
                                                         for row in rows)
            checks['clean_transfer_rate'] = total / (1 << 30) / observed['clean']['p90_seconds'] >= (1 if stream else 1.5)
        if name in ('10GiB', '130MiB'):
            checks['edit_p90'] = observed['edit']['p90_seconds'] < (1 if name == '10GiB' else 0.15)
            checks['edit_did_not_restage_assets'] = all(not (row['edit']['trust']['copies']['streamed']
                                                             or row['edit']['trust']['copies']['cloned']) for row in rows)
        if host_tests:
            reset()
            host = dict(host_counts(host_tests, root, total // files > 1 << 30))
            print(json.dumps({'case': name, 'host': host}), flush=True)
            checks['no_edit_asset_writes'] = host['edit']['written_bytes'] == 4096
            if name == '10GiB':
                checks['edit_read_under_16_MiB'] = host['edit']['read_bytes'] < 16 << 20
        return observed, checks


def page_gates(args, binary):
    generate = runpy.run_path(str(Path(__file__).with_name('generate-site-workload.py')))['generate']
    if not args.edit or not args.replace:
        raise SystemExit('supply --edit FILE and --replace BEFORE AFTER with --page-project')
    expected = {}
    missed = False
    for workers in (1, 8):
        os.environ['REGEN_SITE_WORKERS'] = str(workers)
        previous = {}
        for size in (50, 500, 1000):
            samples = {'clean': [], 'edit': []}
            with tempfile.TemporaryDirectory(dir=args.scratch) as area:
                root = Path(area) / 'site'
                if size == 50:
                    shutil.copytree(args.page_project, root, symlinks=True,
                                    ignore=shutil.ignore_patterns('.git', '.regen', 'out', 'target', 'dist', 'node_modules', '.regen-stage-*'))
                    edit = (root / args.edit).resolve(strict=True)
                    if not edit.is_relative_to(root):
                        raise ValueError('edit must be a file inside the copied project')
                    before = edit.read_bytes()
                    old, new = (s.encode() for s in args.replace)
                    if before.count(old) != 1 or old == new:
                        raise ValueError('the project edit must replace one occurrence')
                    after = before.replace(old, new)
                else:
                    generate(root, size)
                    edit = root / 'en-0.json'
                    before = edit.read_bytes()
                    data = json.loads(before)
                    data['title'] += ' revised'
                    after = json.dumps(data).encode()
                if json.loads((root / 'regen.project.json').read_bytes())['output'] != 'out':
                    raise ValueError('the workload project must install to out/')
                for pair in range(args.pairs + 1):
                    for directory in ['out', '.regen', '.regen-stage-out.pages']:
                        path = root / directory
                        if path.exists():
                            shutil.rmtree(path)
                    for phase, content in [('clean', before), ('edit', after)]:
                        edit.write_bytes(content)
                        prefix = {'pages': size, 'workers': workers, 'phase': phase, 'pair': pair}
                        if pair == args.pairs:
                            disk = storage(root, lambda: measure(binary, root, False))
                            print(json.dumps({**prefix, 'data_extent_bytes': disk}), flush=True)
                            continue
                        row = measure(binary, root, False)
                        samples[phase].append(row)
                        files = {}
                        for file in sorted((root / 'out').rglob('*')):
                            if file.is_file():
                                with file.open('rb') as stream:
                                    files[file.relative_to(root / 'out').as_posix()] = (file.stat().st_size, hashlib.file_digest(stream, 'sha256').hexdigest())
                        if files != expected.setdefault((size, phase), files) or not files:
                            raise ValueError('installed site differs between equivalent builds')
                        if phase == 'edit' and files == expected[size, 'clean']:
                            raise ValueError('the edited source did not change the delivered site')
                        print(json.dumps({**prefix, **row, 'installed_bytes': sum(n for n, _ in files.values())}), flush=True)
            for phase, rows in samples.items():
                times = sorted(r['seconds'] for r in rows)
                p90 = times[math.ceil(0.9 * len(times)) - 1]
                rss = max(r['peak_rss_kib'] for r in rows)
                checks = {}
                if size == 50:
                    checks['time'] = p90 <= (0.35 if phase == 'clean' else 0.15)
                    checks['memory'] = rss <= (64 if phase == 'clean' else 48) * 1024
                else:
                    checks['pages_per_second'] = size / p90 >= 500
                summary = {'pages': size, 'workers': workers, 'phase': phase, 'p90_seconds': p90,
                           'pages_per_second': size / p90, 'peak_rss_kib': rss, 'checks': checks}
                if size == 1000:
                    growth = (rss - previous[phase]) / 500
                    summary['growth_kib_per_page'] = growth
                    checks['growth'] = growth <= 32
                previous[phase] = rss
                missed |= not all(checks.values())
                print(json.dumps(summary), flush=True)
    if missed:
        raise SystemExit('one or more page targets missed; see the per-case checks')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binary', type=Path)
    parser.add_argument('scratch', type=Path, help='existing directory on the test filesystem')
    parser.add_argument('--case', choices=CASES, action='append')
    parser.add_argument('--pairs', type=int, default=7)
    parser.add_argument('--host-tests', type=Path, help='regen-build unit-test executable for direct logical copy-byte counters')
    parser.add_argument('--page-project', type=Path, help='measure this 50-page project and generated 500/1000-page sites instead of copy workloads')
    parser.add_argument('--edit', help='relative path of the project content file to change')
    parser.add_argument('--replace', nargs=2, metavar=('BEFORE', 'AFTER'), help='one text replacement for the project edit')
    args = parser.parse_args()
    if args.pairs < 7:
        parser.error('p90 requires at least seven pairs')
    os.environ.pop('REGEN_EVIDENCE', None)
    binary = args.binary.resolve(strict=True)
    with binary.open('rb') as stream:
        print(json.dumps({'binary': str(binary), 'sha256': hashlib.file_digest(stream, 'sha256').hexdigest()}), flush=True)
    args.scratch = args.scratch.resolve(strict=True)
    if args.page_project:
        if args.case or args.host_tests:
            parser.error('--page-project selects page workloads instead of copy workloads')
        return page_gates(args, binary)
    if not args.host_tests:
        parser.error('copy workloads need --host-tests for direct byte counters')
    results = {}
    # The memory comparisons need a baseline on this binary and filesystem.
    cases = dict.fromkeys(['24MiB', *(args.case or CASES)])
    for case in cases:
        observed, checks = pairs(binary, args.scratch.resolve(strict=True), case, args.pairs, args.host_tests)
        if case.startswith('1GiB-') or case == '10GiB':
            for phase in ('clean', 'edit'):
                delta = observed[phase]['peak_rss_kib'] - results['24MiB'][0][phase]['peak_rss_kib']
                checks[phase + '_rss_delta'] = delta < 16384 if case == '10GiB' and phase == 'edit' else delta <= 8192
        results[case] = observed, checks
        print(json.dumps({'case': case, 'checks': checks}), flush=True)
    if any(not passed for _, checks in results.values() for passed in checks.values()):
        raise SystemExit('one or more copy targets missed; see the per-case checks')


if __name__ == '__main__':
    main()
