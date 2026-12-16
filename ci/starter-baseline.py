# SPDX-License-Identifier: Apache-2.0
"""Measure fresh and repeat installs. Cold denotes a new output, not flushed OS caches."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tempfile
import time

from starters import ARCHIVE, REPORT_FILES, ROOT, RUN_DIR, SITE_FILES, check_archive, snapshot


EXAMPLE_SITE_FILES = {
    'index.html', 'bearbeiten/index.html', 'en/index.html', 'en/edit/index.html',
    'assets/site.css', 'assets/fonts.css', 'assets/font-notices.txt', 'sitemap.xml'}


def measure(command, cwd):
    start = time.perf_counter_ns()
    with subprocess.Popen(command, cwd=cwd, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL) as child:
        if sys.platform == 'win32':
            import ctypes as c
            from ctypes import wintypes as w

            class Counters(c.Structure):
                _fields_ = [('size', w.DWORD), ('faults', w.DWORD), ('peak_working_set', c.c_size_t),
                            ('remaining', c.c_size_t * 7)]

            child.wait(timeout=60)
            elapsed = time.perf_counter_ns() - start
            counters = Counters()
            counters.size = c.sizeof(counters)
            if not c.windll.psapi.GetProcessMemoryInfo(w.HANDLE(child._handle), c.byref(counters), counters.size):
                raise c.WinError()
            peak = counters.peak_working_set
        else:
            _, status, usage = os.wait4(child.pid, 0)
            elapsed = time.perf_counter_ns() - start
            child.returncode = os.waitstatus_to_exitcode(status)
            peak = usage.ru_maxrss * (1 if sys.platform == 'darwin' else 1024)
        if child.returncode:
            raise subprocess.CalledProcessError(child.returncode, command)
        if not peak:
            raise RuntimeError(f'No peak memory reading for {command}')
    return {'wall_ns': elapsed, 'peak_resident_bytes': peak}


def baseline(binary, work):
    rows = []
    for fixture in ('starter-site', 'starter-report', 'examples/site', 'examples/document'):
        cwd = work / fixture
        if fixture.startswith('starter-'):
            subprocess.run([binary, 'init', '--kind', fixture.removeprefix('starter-'), '--output', fixture],
                           cwd=work, check=True, stdout=subprocess.DEVNULL)
            args = ['run']
        else:
            shutil.copytree(ROOT / fixture, cwd)
            args = (['site', '--config', 'site.json'] if fixture == 'examples/site' else
                    ['render', '--template', 'page.html', '--input', 'data.json']) + ['--output', 'public']
        site = fixture in ('starter-site', 'examples/site')
        if site:
            args.extend(['--evidence', 'complete'])
            expected = SITE_FILES if fixture == 'starter-site' else EXAMPLE_SITE_FILES
        else:
            expected = REPORT_FILES
        for state in ('cold', 'warm'):
            row = measure([binary, *args], cwd)
            installed = snapshot(cwd / 'public')
            assert installed.keys() == expected, (fixture, installed.keys() ^ expected)
            if state == 'cold':
                cold = installed
            else:
                assert installed == cold, f'{fixture}: repeat changed the delivered files'
            files = {name: len(data) for name, data in installed.items()}
            if site:
                assert set((cwd / RUN_DIR).iterdir()) == {cwd / ARCHIVE}, fixture
                record_path = ARCHIVE.as_posix()
                record_bytes = check_archive(binary, cwd, installed)
            else:
                assert not (cwd / RUN_DIR).exists(), fixture
                assert json.loads(installed['regen-render.json'])['observations'], fixture
                record_path = 'public/regen-render.json'
                record_bytes = files['regen-render.json']
            # Output counts the public tree. Only a report delivers its record there.
            rows.append(dict(fixture=fixture, install=state, argv=args, **row, output_bytes=sum(files.values()),
                             record_path=record_path, record_bytes=record_bytes, files=files))
    return rows


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binary', type=Path)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix='regen-baseline-') as tmp, binary.open('rb') as exe:
        record = {'target': os.getenv('TARGET') or f'{sys.platform}-{platform.machine()}', 'system': platform.platform(),
                  'machine': platform.machine(), 'revision': subprocess.check_output(
                      ['git', 'rev-parse', 'HEAD'], cwd=ROOT, text=True).strip(),
                  'executable_sha256': hashlib.file_digest(exe, 'sha256').hexdigest(),
                  'cold': 'new output directory; operating system caches not flushed',
                  'warm': 'same command, inputs and installed output', 'runs': baseline(binary, Path(tmp))}
        args.output.write_text(json.dumps(record, indent=2) + '\n', encoding='utf-8')
