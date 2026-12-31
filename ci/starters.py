# SPDX-License-Identifier: Apache-2.0
"""Exercise the two-command starters outside the checkout with only the built CLI."""
import argparse
import hashlib
import html
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
from documentation import LinkAuditFailure, check_links

REPORT_FILES = {'index.html', 'regen-render.json'}
SITE_FILES = {
    'index.html', 'editing/index.html', 'sitemap.xml', 'assets/site.css', 'assets/LICENSE', 'assets/NOTICE'}
SHARED_INPUTS = {'regen.project.json', 'components.html', 'reader.js'}
STARTER_INPUTS = {
    'site': SHARED_INPUTS | {'site.json', 'home.json', 'guide.json', 'language.json', 'shared.json',
                             'page.html', 'site.css', 'LICENSE', 'NOTICE'},
    'report': SHARED_INPUTS | {'report.html', 'report.json', 'report.css.html', 'licenses.html'},
}
RUN_DIR = Path('.regen/runs/public')
ARCHIVE = RUN_DIR / 'regen-evidence.zip'
SUMMARY = RUN_DIR / 'regen-summary.json'


def snapshot(root):
    return {p.relative_to(root).as_posix(): p.read_bytes() for p in root.rglob('*') if p.is_file()}


def binding(data):
    return {'bytes': len(data), 'sha256': hashlib.sha256(data).hexdigest()}


def check_starter(kind, inputs, public):
    # Cover unused files left in the editable project as well as assets inlined in HTML.
    assert inputs.keys() == STARTER_INPUTS[kind], inputs.keys() ^ STARTER_INPUTS[kind]
    for files in (inputs, public):
        for name, data in files.items():
            text = data.lower()
            for marker in (b'@font-face', b'data:font', b'data:image', b'base64,', b'ibm plex',
                           b'<picture', b'<img', b'data-regen-motion', b'regen-v3-', b'brand/'):
                assert marker not in text, (name, marker)
    styles = public['assets/site.css' if kind == 'site' else 'index.html']
    assert b'system-ui' in styles
    # Compare against the packaged originals, including the full Apache terms.
    crate = ROOT / 'crates/regen-cli'
    if kind == 'site':
        for name in ('LICENSE', 'NOTICE'):
            assert public[f'assets/{name}'] == inputs[name] == (crate / name).read_bytes(), name
    else:
        report = html.unescape(public['index.html'].decode('utf-8')).replace('\r\n', '\n')
        for name in ('LICENSE', 'NOTICE'):
            assert (crate / name).read_text(encoding='utf-8').rstrip() in report, name


def site_outputs(files):
    # Both fixtures copy their assets and generate the pages and sitemap.
    rows = [dict(role='copy' if name.startswith('assets/') else 'product', key=name, **binding(data))
            for name, data in files.items()]
    return sorted(rows, key=lambda row: (row['role'], row['key']))


def check_archive(binary, root, files, env=None):
    # Use the product's bounded reader before opening any member. Measure the
    # actual ZIP, not the sum of its uncompressed member lengths.
    path = root / ARCHIVE
    listing = json.loads(subprocess.check_output(
        [binary, 'evidence', 'list', ARCHIVE.as_posix(), '--json'], cwd=root, env=env,
        stdin=subprocess.DEVNULL, timeout=30))
    with path.open('rb') as stream:
        identity = {'bytes': path.stat().st_size, 'sha256': hashlib.file_digest(stream, 'sha256').hexdigest()}
    assert listing['archive'] == identity and listing['operation'] == 'regen.site', listing
    with ZipFile(path) as archive:
        manifest = json.loads(archive.read('manifest.json'))
        assert manifest['format'] == 'regen.run-evidence/1' and manifest['evidence'] == 'complete'
        assert manifest['outputs'] == site_outputs(files), manifest['outputs']
        assert listing['members'] == manifest['members']
        names = [row['path'] for row in manifest['members']]
        assert archive.namelist() == ['manifest.json', *names], archive.namelist()
        assert len(set(names)) == len(names) and 'manifest.json' not in names
        index = None
        shards = {}
        for row in manifest['members']:
            name = row['path']
            data = archive.read(name)
            assert binding(data) == {'bytes': row['bytes'], 'sha256': row['sha256']}, row
            if name == 'regen-site.json':
                index = json.loads(data)
            elif name.startswith('regen-site-pages/'):
                shards[name] = json.loads(data)['page']['destination']
        assert index and index['format'] == 'regen.site-report/2' and index['generation']['mode'] == 'full'
        pages = index['page_reports']
        assert sorted(page['destination'] for page in pages) == sorted(p for p in files if p.endswith('.html'))
        assert shards == {page['report']['destination']: page['destination'] for page in pages}
        assert len(shards) == len(pages)
        assert {'run.json', 'offline-packet.json', 'site-processing.json', 'native-observation.json'} <= set(names)
    return identity['bytes']


def check_site_result(result, files, level, origin):
    companion = {'none': None, 'summary': SUMMARY, 'complete': ARCHIVE}[level]
    assert result['evidence'] == {'level': level, 'origin': origin,
                                  'companion': companion.as_posix() if companion else None}, result['evidence']
    inventory = result['inventory']
    assert [row['path'] for row in inventory] == sorted(files), inventory
    for row in inventory:
        assert binding(files[row['path']]) == {'bytes': row['bytes'], 'sha256': row['sha256']}, row


def check_summary(data, files):
    summary = json.loads(data)
    assert summary['format'] == 'regen.run-summary/1' and summary['operation'] == 'regen.site'
    assert summary['evidence'] == 'summary'
    rows = [[row['role'], row['key'], row['bytes'], row['sha256']] for row in site_outputs(files)]
    digest = hashlib.sha256(json.dumps(rows, separators=(',', ':')).encode()).hexdigest()
    assert summary['outputs'] == {'count': len(files), 'bytes': sum(map(len, files.values())),
                                  'set_sha256': digest}, summary['outputs']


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
    # The sitemap is delivered, but not a link a reader follows from the home page.
    expected = REPORT_FILES if kind == 'report' else SITE_FILES - {'sitemap.xml'}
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
        return p.stderr if expected else p.stdout

    project = work / kind
    run('init', '--kind', kind, '--output', kind)
    inputs = snapshot(project)
    build = ('run', '--root', kind)
    source = project / ('home.json' if kind == 'site' else 'report.json')
    original = source.read_bytes()

    def refusal(stderr, name=source.name):
        cause = (f'site data {name}: expected string' if kind == 'site' else
                 f'check render source "{name}": validation failed')
        assert cause.encode() in stderr, stderr

    run(*build)
    public = project / 'public'
    baseline = snapshot(public)
    expected = SITE_FILES if kind == 'site' else REPORT_FILES
    assert baseline.keys() == expected, baseline.keys() ^ expected
    check_starter(kind, inputs, baseline)
    assert not (project / '.regen/runs').exists()
    copy_and_read(public, work / f'copied-{kind}', kind, baseline)
    result = json.loads(run(*build, '--json'))
    assert snapshot(public) == baseline, 'repeat run'
    if kind == 'site':
        check_site_result(result, baseline, 'none', 'default')
    else:
        assert result['render'] == json.loads(baseline['regen-render.json'])
        assert result['render']['observations']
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
        for mode, level in [('dev', 'complete'), ('quick', 'none'), ('full', 'complete')]:
            diagnostic = run('run', '--mode', mode, cwd=moved, expected=2)
            assert f'--mode {mode} was removed; use --evidence {level}'.encode() in diagnostic, diagnostic
            assert snapshot(moved / 'public') == baseline and not (moved / RUN_DIR).exists()
        for level, record in [('summary', SUMMARY), ('complete', ARCHIVE), ('none', None)]:
            result = json.loads(run('run', '--root', moved.name, '--evidence', level, '--json'))
            assert snapshot(moved / 'public') == baseline, level
            check_site_result(result, baseline, level, 'explicit')
            kept = snapshot(moved / RUN_DIR)
            assert kept.keys() == ({record.name} if record else set()), kept.keys()
            if level == 'summary':
                check_summary(kept[SUMMARY.name], baseline)
            elif level == 'complete':
                check_archive(binary, moved, baseline, env)
                (moved / source.name).write_bytes(b'{broken')
                refusal(run('run', '--evidence', level, cwd=moved, expected=2))
                assert snapshot(moved / 'public') == baseline, 'bad edit replaced the good site'
                assert snapshot(moved / RUN_DIR) == kept, 'bad edit replaced the good record'
                (moved / source.name).write_bytes(original)
    else:
        diagnostic = run('run', '--evidence', 'complete', cwd=moved, expected=2)
        assert b'--evidence applies to a site or guide build' in diagnostic, diagnostic
        assert snapshot(moved / 'public') == baseline and not (moved / RUN_DIR).exists()
        (work / 'data.json').write_text(json.dumps({'text': '<script>alert(1)</script><img src=x>'}))
        (work / 'plain.html').write_text('<!doctype html><html lang="en"><head><title>Plain report</title>'
                                         '</head><body><p>{{ text }}</p></body></html>')
        render = ('render', '--template', 'plain.html', '--output', 'plain', '--input')
        run(*render, 'data.json')
        plain = snapshot(work / 'plain')
        assert plain.keys() == REPORT_FILES, plain.keys()
        page = plain['index.html'].decode('utf-8')
        assert '&lt;script&gt;' in page and '&lt;img' in page and '<script>' not in page and '<img' not in page
        (work / 'inputs').mkdir()
        (work / 'inputs/bad.json').write_bytes(b'{broken')
        diagnostic = run(*render, 'data.json', '--evidence', 'complete', expected=2)
        assert b'unknown argument --evidence' in diagnostic, diagnostic
        assert snapshot(work / 'plain') == plain
        refusal(run(*render, 'inputs/bad.json', expected=2), 'inputs/bad.json')
        assert snapshot(work / 'plain') == plain, 'bad input replaced the good render'

    manifest = moved / 'regen.project.json'
    config = json.loads(manifest.read_bytes())
    config['output'] = 'watch'
    manifest.write_text(json.dumps(config), encoding='utf-8')
    preview = ('preview', '--root', moved.name, '--ticks', '1')
    diagnostic = run(*preview, '--evidence', 'complete', expected=2)
    assert b'unknown argument --evidence' in diagnostic, diagnostic
    run(*preview)
    current = moved / 'watch/current'
    good = snapshot(current)
    assert good.keys() == expected, good.keys()
    (moved / source.name).write_bytes(b'{broken')
    diagnostic = run(*preview, expected=2)
    assert b'regen: build failed:' in diagnostic, diagnostic
    refusal(diagnostic)
    assert snapshot(current) == good, 'bad edit replaced the good preview'
    assert snapshot(moved / 'public') == baseline and not (moved / '.regen/runs/watch').exists()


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
