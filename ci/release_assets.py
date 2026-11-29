# SPDX-License-Identifier: Apache-2.0
"""Select checked archives or resume from the published release, without overwriting it."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

from dist import TARGETS, digest, names


def gh(*args):
    return subprocess.check_output(['gh', *args], text=True)


def release(tag):
    # Paginate rather than treating a failed lookup (including auth or network) as absence.
    pages = json.loads(gh('api', '--paginate', '--slurp', 'repos/{owner}/{repo}/releases?per_page=100'))
    matches = [r for page in pages for r in page if r['tag_name'] == tag]
    if len(matches) > 1:
        raise ValueError(f'multiple releases for {tag}; resolve duplicate drafts before continuing')
    return matches[0] if matches else None


def checksums(directory):
    return ''.join(f'{digest(directory / file)}  {file}\n' for file in sorted(names(t)[1] for t in TARGETS)).encode('ascii')


def download(tag, record, directory):
    files = {names(t)[1] for t in TARGETS} | {'SHA256SUMS'}
    if {a['name'] for a in record['assets']} != files:
        raise ValueError(f'{tag}: missing or unexpected assets; use a new version, never replace a published asset')
    gh('release', 'download', tag, '--dir', directory)
    if (directory / 'SHA256SUMS').read_bytes() != checksums(directory):
        raise ValueError(f'{tag}: archive differs from SHA256SUMS; investigate and release a new version')
    for asset in record['assets']:
        if asset['digest'] != 'sha256:' + digest(directory / asset['name']):
            raise ValueError(f'{tag}: asset digest mismatch; investigate before continuing')


def select_assets(tag, built, destination):
    record = release(tag)
    destination.mkdir()
    if record and not record['draft']:
        download(tag, record, destination)
        return str(record['id'])
    for target in TARGETS:
        name = names(target)[1]
        job = built / f'archive-{target}'
        shutil.copyfile(job / name, destination / name)
        expected = f'{digest(destination / name)}  {name}\n'.encode('ascii')
        if (job / 'SHA256SUMS').read_bytes() != expected:
            raise ValueError(f'{name}: archive differs from its job checksum; re-run the archive job')
    (destination / 'SHA256SUMS').write_bytes(checksums(destination))
    return 'new'


def publish_assets(tag, directory, selected):
    record = release(tag)
    if record and not record['draft']:
        if selected != str(record['id']):
            raise ValueError(f'{tag} was published after selection; dispatch again to use its archives')
        with tempfile.TemporaryDirectory() as tmp:
            download(tag, record, Path(tmp))
            if (Path(tmp) / 'SHA256SUMS').read_bytes() != (directory / 'SHA256SUMS').read_bytes():
                raise ValueError(f'{tag}: published assets changed during the run; investigate and use a new version')
        return
    if selected != 'new':
        raise ValueError(f'{tag}: selected release is no longer published; investigate before continuing')
    if record:
        gh('api', '--method', 'DELETE', f'repos/{{owner}}/{{repo}}/releases/{record["id"]}')
    gh('release', 'create', tag, '--draft', '--verify-tag', '--title', tag, '--notes', f'ReGen {tag[1:]}')
    gh('release', 'upload', tag, *sorted(directory.iterdir()))
    with tempfile.TemporaryDirectory() as tmp:
        download(tag, release(tag), Path(tmp))
        if (Path(tmp) / 'SHA256SUMS').read_bytes() != (directory / 'SHA256SUMS').read_bytes():
            raise ValueError(f'{tag}: draft readback differs; rerun to replace the draft')
    gh('release', 'edit', tag, '--draft=false')


def assets(action, tag):
    selected = Path('selected')
    if action == 'select-assets':
        record_id = select_assets(tag, Path('built'), selected)
        with open(os.environ['GITHUB_OUTPUT'], 'a') as out:
            print(f'record={record_id}', file=out)
    else:
        publish_assets(tag, selected, os.environ['SELECTED_RECORD'])
