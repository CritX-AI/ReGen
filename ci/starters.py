# SPDX-License-Identifier: Apache-2.0
"""Exercise the two-command starters outside the checkout with only the built CLI."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
from documentation import LinkAuditFailure, check_links


def snapshot(root):
    return {p.relative_to(root).as_posix(): p.read_bytes() for p in root.rglob('*') if p.is_file()}


def retry_permission(operation, *args):
    for delay in (0.05, 0.1, 0.2, 0.4, 0.8):
        try:
            return operation(*args)
        except PermissionError:
            time.sleep(delay)
    return operation(*args)


def copy_and_read(public, copy, kind, baseline):
    links = {}

    def reference(row):
        if row['outcome'] == 'verified_local':
            links.setdefault(row['source'], set()).add(row['target'])

    check_links(public, baseline, observe=reference)
    pending = ['index.html']
    while pending:
        name = pending.pop()
        dest = copy / name
        if not dest.exists():
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(public / name, dest)
            pending.extend(links.get(name, ()))
    copied = snapshot(copy)
    expected = ({'index.html', 'regen-render.json'} if kind == 'report' else {
        'index.html', 'editing/index.html', 'regen-site.json', 'assets/site.css',
        'assets/fonts.css', 'assets/font-notices.txt', 'assets/artwork-notice.txt', 'assets/LICENSE',
        'assets/brand/logo.svg', 'assets/brand/mono.svg', 'assets/brand/motion.svg'})
    assert copied.keys() == expected, copied.keys() ^ expected
    check_links(copy, copied)
    if kind == 'report':
        (copy / 'regen-render.json').unlink()
        try:
            check_links(copy, snapshot(copy))
        except LinkAuditFailure as error:
            assert error.report['counts']['required_failure'] == 1, error.report
            finding, = error.report['findings_sample']
            assert (finding['source'], finding['kind'], finding['target']) == (
                'index.html', 'navigation', 'regen-render.json'), finding
        else:
            raise AssertionError('Expected the HTML-only report to have one broken observation link')


def exercise(binary, work, kind):
    # No shell, tools on PATH, credentials or user configuration in the starter session.
    env = {k: os.environ[k] for k in ('SystemRoot', 'WINDIR') if k in os.environ}
    env.update(PATH='', HOME=str(work), USERPROFILE=str(work), TMPDIR=str(work), TEMP=str(work), TMP=str(work))

    def run(*args, cwd=work, expected=0):
        p = subprocess.run([binary, *args], cwd=cwd, env=env, input=b'', capture_output=True, timeout=30)
        assert p.returncode == expected, (args, p.returncode, p.stdout, p.stderr)
        return p.stderr

    project = work / kind
    run('init', '--kind', kind, '--output', kind)
    build = ('run', '--root', kind)
    source = project / ('home.json' if kind == 'site' else 'report.json')
    original = source.read_bytes()

    def refusal(stderr):
        if kind == 'site':
            assert b'"message":"site data home.json: expected string"' in stderr, stderr
        else:
            assert stderr.startswith(b'regen: check render source "report.json"\n'), stderr

    run(*build)
    public = project / 'public'
    baseline = snapshot(public)
    copy_and_read(public, work / f'copied-{kind}', kind, baseline)
    run(*build)
    assert snapshot(public) == baseline, 'repeat run'
    existing = snapshot(project)
    run('init', '--kind', kind, '--output', kind, expected=2)
    assert snapshot(project) == existing, 'init must not change an existing project'

    (project / 'unrelated.txt').write_text('Not a declared input.')
    os.utime(source, (946684800, 946684800))
    run(*build)
    assert snapshot(public) == baseline, 'unrelated file and mtime'
    changed = json.loads(original)
    marker = 'Changed starter heading'
    if kind == 'site':
        changed['data']['heading'] = marker
    else:
        changed['title'] = marker
    source.write_text(json.dumps(changed), encoding='utf-8')
    run(*build)
    last_good = snapshot(public)
    assert marker.encode() in last_good['index.html'] and last_good != baseline
    source.write_bytes(b'{broken')
    diagnostic = run(*build, expected=2)
    assert snapshot(public) == last_good, 'bad edit replaced the good output'
    refusal(diagnostic)
    source.write_bytes(original)
    run(*build)
    assert snapshot(public) == baseline, 'restore'

    moved = retry_permission(project.rename, work / f'relocated-{kind}')
    retry_permission(shutil.rmtree, moved / 'public')
    run('run', '--root', moved.name)
    assert snapshot(moved / 'public') == baseline, 'relocation'
    run('run', cwd=moved)
    assert snapshot(moved / 'public') == baseline, 'invocation directory'
    if kind == 'site':
        for mode, count in [('dev', 2), ('quick', 0)]:
            run('run', '--mode', mode, cwd=moved)
            files = snapshot(moved / 'public')
            assert json.loads(files['regen-site.json'])['generation']['mode'] == mode
            assert mode.encode() in files['regen-tailored-build.txt']
            assert sum(p.startswith('regen-site-pages/') for p in files) == count
            for name, page in files.items():
                if name.endswith('.html'):
                    assert f'<!--regen-tailored-build/1 {mode}-->'.encode() in page, name
    else:
        (work / 'data.json').write_text(json.dumps({'text': '<script>alert(1)</script><img src=x>'}))
        (work / 'plain.html').write_text('<!doctype html><html lang="en"><head><title>Plain report</title>'
                                         '</head><body><p>{{ text }}</p></body></html>')
        run('render', '--template', 'plain.html', '--input', 'data.json', '--output', 'plain')
        page = (work / 'plain/index.html').read_text(encoding='utf-8')
        assert '&lt;script&gt;' in page and '&lt;img' in page and '<script>' not in page and '<img' not in page
        (work / 'inputs').mkdir()
        (work / 'inputs/bad.json').write_bytes(b'{broken')
        diagnostic = run('render', '--template', 'plain.html', '--input', 'inputs/bad.json',
                         '--output', 'plain', expected=2)
        assert diagnostic.startswith(b'regen: check render source "inputs/bad.json"\n'), diagnostic

    manifest = moved / 'regen.project.json'
    config = json.loads(manifest.read_bytes())
    config['output'] = 'watch'
    manifest.write_text(json.dumps(config), encoding='utf-8')
    (moved / source.name).write_bytes(b'{broken')
    refusal(run('preview', '--root', moved.name, '--ticks', '1', expected=2))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binary', type=Path)
    args = parser.parse_args()
    for kind in ('site', 'report'):
        with tempfile.TemporaryDirectory(prefix='regen-starter-', ignore_cleanup_errors=True) as tmp:
            work = Path(tmp).resolve()
            assert not work.is_relative_to(ROOT), 'Select a temporary directory outside the checkout'
            exercise(args.binary.resolve(strict=True), work, kind)
            print(f'{kind}: passed')
