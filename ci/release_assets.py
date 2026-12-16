# SPDX-License-Identifier: Apache-2.0
"""Write the sealed release children one by one.

A publish run writes the release draft, each sealed asset and the publication as separate
children of the bound destination release, which it addresses by id only. It never deletes
or replaces an asset: a destination that holds other bytes stops the job.
"""
import os
from pathlib import Path
import re
import shutil
import tempfile
from urllib.parse import quote

from release_inventory import (ARCHIVES, PRODUCT_REPOSITORY, Inventory, Log, ProviderError, Stop, archive_key,
                               check_dispatch, check_file, emit, gh, gh_json, paginate, run_children, select, sha256)


def asset_keys(directory: Path, repository: str, version: str) -> list[str]:
    """The native archives, verified editor packages for ReGen, then their combined checksums."""
    keys = sorted(archive_key(version, target) for target in ARCHIVES)
    if repository.casefold() == PRODUCT_REPOSITORY.casefold():
        import editor_assets
        editor_assets.verify(directory)
        keys.extend(editor_assets.ASSETS)
    return [*keys, 'SHA256SUMS']


def check_sealed_assets(inventory: Inventory, directory: Path) -> None:
    """Check the entire product seal even when this dispatch selects only one child."""
    if inventory.repository.casefold() == PRODUCT_REPOSITORY.casefold():
        expected = set(asset_keys(directory, inventory.repository, inventory.version))
        actual = {c.file for c in inventory.children if c.kind == 'release-asset'}
        if actual != expected:
            raise Stop(f'{min(actual ^ expected)}: release assets differ from the required set; check the seal')
    check_sums(inventory, directory)


def check_sums(inventory, sealed):
    """A sealed SHA256SUMS must list exactly the other sealed release assets with their inventory digests."""
    assets = [c.file for c in inventory.children if c.kind == 'release-asset']
    if 'SHA256SUMS' not in assets:
        return
    lines = check_file(sealed, inventory.files['SHA256SUMS']).decode('ascii').splitlines()
    listed = {}
    for line in lines:
        digest, _, name = line.partition('  ')
        listed[name] = digest
    expected = {name: inventory.files[name].sha256 for name in assets if name != 'SHA256SUMS'}
    if len(lines) != len(expected) or listed != expected:
        raise Stop('SHA256SUMS does not list exactly the sealed release assets with their inventory digests')


def get_release(repo, release_id):
    try:
        return gh_json('api', f'repos/{repo}/releases/{release_id}')
    except ProviderError as error:
        if error.status == 404:
            raise Stop(f'destination release {release_id} does not exist; settle the run before dispatching') from error
        raise


def release_assets(repo, release_id):
    return paginate(f'repos/{repo}/releases/{release_id}/assets?per_page=100')


def asset_state(repo, release_id, name, entry):
    """'present' with the expected bytes, 'absent', or ('other', reason). Downloads by asset id."""
    matches = [a for a in release_assets(repo, release_id) if a['name'] == name]
    if not matches:
        return 'absent'
    if len(matches) != 1:
        return ('other', f'release {release_id} holds {name} more than once')
    asset = matches[0]
    if asset.get('state') is not None and asset['state'] != 'uploaded':
        return ('other', f'asset {asset["id"]} is an incomplete upload in state {asset.get("state")}')
    # A missing state establishes nothing: the bytes are downloaded and compared below in every case.
    if asset.get('size') != entry.length or asset.get('digest') not in (None, f'sha256:{entry.sha256}'):
        return ('other', f'asset {asset["id"]} has {asset.get("size")} bytes and digest {asset.get("digest")}')
    content = gh('api', '-H', 'Accept: application/octet-stream', f'repos/{repo}/releases/assets/{asset["id"]}')
    if len(content) != entry.length or sha256(content) != entry.sha256:
        return ('other', f'asset {asset["id"]} downloads as sha256 {sha256(content)}')
    return 'present'


RECORDED = re.compile(r'\n\nInventory: sha256:([0-9a-f]{64})\Z')


def sealed_fields(inventory):
    """The release fields the inventory seals: tag, title, and notes that end with the inventory's digest.

    The digest in the notes is the record that a version has one inventory: the draft is created with it
    before any other write of the version, and every later dispatch must carry the same inventory. The
    commit is bound by the tag itself, which the gate and every send peel and compare; the release's
    target field is not used for a tag that already exists, so it binds nothing and is not compared.
    """
    draft = next(c for c in inventory.children if c.kind == 'release-draft')
    return {'tag_name': draft.fields['tag'], 'name': draft.fields['title'],
            'body': f'{draft.fields["notes"]}\n\nInventory: sha256:{inventory.digest}'}


def recorded_inventory(record):
    """The inventory digest a release records, or None."""
    found = RECORDED.search(record.get('body') or '')
    return found[1] if found else None


def field_differences(record, inventory):
    return [key for key, value in sealed_fields(inventory).items() if record.get(key) != value]


def draft_state(repo, release_id, inventory):
    """The creation child: a bound id must be a release with every sealed field."""
    if release_id:
        record = bound_release(repo, release_id, inventory)
        return 'present' if not isinstance(record, tuple) else record
    tag = sealed_fields(inventory)['tag_name']
    found = [r for r in paginate(f'repos/{repo}/releases?per_page=100') if r.get('tag_name') == tag]
    if not found:
        return 'absent'
    ids = ', '.join(str(r['id']) for r in found)
    return ('other', f'release {ids} already exists for {tag}; bind it by id with the draft input')


def several(releases, inventory):
    """What to do about more than one release for the tag; the recorded digest decides only when one matches."""
    matching = sorted((str(r['id']) for r in releases if recorded_inventory(r) == inventory.digest), key=int)
    if len(matching) == 1:
        return f'Only release {matching[0]} records this inventory; the duplicate binding stays held'
    if matching:
        return f'Releases {", ".join(matching)} all record this inventory, so the record cannot tell them apart'
    return 'None of them records this inventory; the release binding stays held'


def bound_release(repo, release_id, inventory):
    """The bound release with every sealed field, or ('other', why). Checked on every resume."""
    if not release_id:
        return ('other', 'no destination release is bound')
    record = get_release(repo, release_id)
    if str(record.get('id')) != str(release_id):
        return ('other', f'provider returned a different release for bound id {release_id}')
    recorded = recorded_inventory(record)
    if recorded != inventory.digest:
        return ('other', f'release {release_id} records inventory {recorded or "none"}, not {inventory.digest}: '
                         'a version has one inventory once anything of it was written; a correction is a new version')
    differ = field_differences(record, inventory)
    if differ:
        return ('other', f'release {release_id} differs from the sealed draft in {", ".join(differ)}')
    return record


def publish_state(repo, release_id, inventory, pending=()):
    """Published with the sealed fields and exactly the sealed assets is 'present'; such a draft is 'absent'.

    pending names assets that this dispatch writes before publication; their absence is expected.
    """
    record = bound_release(repo, release_id, inventory)
    if isinstance(record, tuple):
        return record
    names = {c.file for c in inventory.children if c.kind == 'release-asset'}
    present = [a['name'] for a in release_assets(repo, release_id)]
    if len(present) != len(set(present)) or set(present) - names:
        return ('other', f'release {release_id} holds assets outside the inventory or twice: {", ".join(sorted(present))}')
    missing = sorted(names - set(present))
    for name in sorted(names & set(present)):
        state = asset_state(repo, release_id, name, inventory.files[name])
        if state != 'present':
            return ('other', f'{name}: {state[1]}')
    if record.get('draft'):
        missing = [name for name in missing if name not in pending]
        if missing:
            return ('other', f'draft {release_id} lacks {", ".join(missing)}; write every asset child before publishing')
        return 'absent'
    if missing:
        return ('other', f'published release {release_id} lacks {", ".join(missing)}')
    return 'present'


def upload_address(record, repo, release_id):
    upload = record.get('upload_url', '').split('{', 1)[0]
    if upload != f'https://uploads.github.com/repos/{repo}/releases/{release_id}/assets':
        raise Stop(f'release {release_id} names an unexpected upload address {upload!r}; nothing was sent')
    return upload


def child_state(repo, release_id, inventory, child):
    if child.kind == 'release-draft':
        return draft_state(repo, release_id, inventory)
    if child.kind == 'release-publish':
        return publish_state(repo, release_id, inventory)
    record = bound_release(repo, release_id, inventory)
    if isinstance(record, tuple):
        return record
    upload_address(record, repo, release_id)
    state = asset_state(repo, release_id, child.file, inventory.files[child.file])
    if state == 'absent' and not record.get('draft'):
        return ('other', f'release {release_id} is published without {child.file}')
    return state


def preflight(dispatch, inventory, repo, directory):
    """Read-only, before the first release effect of any dispatch: the release destination as a whole.

    One release for the tag. The first dispatch of a version creates it (and records the inventory) before
    any other write; every later dispatch binds it by id, and it must record this inventory, carry the sealed
    fields and hold only sealed assets with identical bytes. When publication is dispatched, the assets
    already there and the ones this run writes are exactly the sealed set.
    """
    check_sealed_assets(inventory, directory)
    children = select(inventory, dispatch)
    tag = sealed_fields(inventory)['tag_name']
    releases = [r for r in paginate(f'repos/{repo}/releases?per_page=100') if r.get('tag_name') == tag]
    ids = sorted(str(r['id']) for r in releases)
    recorded = {str(r['id']): recorded_inventory(r) for r in releases}
    if len(releases) > 1:
        raise Stop(f'releases {", ".join(ids)} exist for {tag}; hold the run. {several(releases, inventory)}')
    if dispatch.release:
        if ids != [dispatch.release]:
            raise Stop(f'release {dispatch.release} is not the release for {tag} ({", ".join(ids) or "none exists"})')
        record = bound_release(repo, dispatch.release, inventory)
        if isinstance(record, tuple):
            raise Stop(f'{record[1]}; nothing is written in this run')
        names = [a['name'] for a in release_assets(repo, dispatch.release)]
        sealed = {c.file: inventory.files[c.file] for c in inventory.children if c.kind == 'release-asset'}
        if len(names) != len(set(names)) or set(names) - set(sealed):
            raise Stop(f'release {dispatch.release} holds assets outside the inventory or twice: {", ".join(sorted(names))}')
        for name in names:
            state = asset_state(repo, dispatch.release, name, sealed[name])
            if state != 'present':
                raise Stop(f'asset:{name}: destination holds other bytes ({state[1]}); nothing is written in this run')
        existing = set(names)
        if not record['draft'] and existing != set(sealed):
            raise Stop(f'published release {dispatch.release} lacks sealed assets; hold the release')
    else:
        if 'release-draft' not in {c.id for c in children}:
            raise Stop('release: name the release for the tag by id, or list release-draft: the first dispatch of a '
                       'version creates the draft and records the inventory before any other write')
        if releases:
            raise Stop(f'release {", ".join(ids)} already exists for {tag}; bind it by id with the draft input')
        existing = set()
    if 'release-publish' in {c.id for c in children}:
        projected = existing | {c.file for c in children if c.kind == 'release-asset'}
        lacking = sorted({c.file for c in inventory.children if c.kind == 'release-asset'} - projected)
        if lacking:
            raise Stop(f'release-publish: the release would lack {", ".join(lacking)}; dispatch those asset children too')
    emit(f'Preflight release {dispatch.release or "to be created"} for {tag}: records inventory {inventory.digest}, '
         f'{len(existing)} sealed assets present')


def provider_failure(error):
    return 'refused' if error.status and 400 <= error.status < 500 else 'failed'


def publish(dispatch, inventory, sealed, root, repo):
    """Write the dispatched release children in inventory order, with markers around each write."""
    children = select(inventory, dispatch, 'assets')
    check_sealed_assets(inventory, sealed)
    bound = {'id': dispatch.release}
    log = Log(dispatch.correlation, 'assets', inventory.digest)
    work = Path(tempfile.mkdtemp(prefix='release-assets-'))

    def prepare(child):
        return check_file(sealed, inventory.files[child.file]) if child.file else b''

    def state(child, data):
        found = child_state(repo, bound['id'], inventory, child)
        if child.kind == 'release-draft' and found == 'present':
            emit(f'Bound destination release {bound["id"]}')
        return found

    def final_check(child):
        check_dispatch(dispatch, root, repo)

    def write(child, data, send):
        if child.kind == 'release-draft':
            fields = sealed_fields(inventory)
            send()
            try:
                record = gh_json('api', '--method', 'POST', f'repos/{repo}/releases',
                                 *(a for key, value in fields.items() for a in ('-f', f'{key}={value}')), '-F', 'draft=true')
            except ProviderError as error:
                # A lost reply may still have created the draft: settle finds it by its tag.
                return provider_failure(error), str(error)
            bound['id'] = str(record['id'])
            if not record.get('draft') or field_differences(record, inventory):
                return 'failed', f'release={bound["id"]} was not created as the sealed draft'
            return 'applied', f'release={bound["id"]}'
        if child.kind == 'release-asset':
            upload = upload_address(get_release(repo, bound['id']), repo, bound['id'])
            # A file, not standard input, so that the request states the exact length of the verified bytes.
            body = work / child.file
            body.write_bytes(data)
            send()
            try:
                gh('api', '--method', 'POST', '-H', 'Content-Type: application/octet-stream', '--input', str(body),
                   f'{upload}?name={quote(child.file, safe="")}')
            except ProviderError as error:
                # The reply can be lost after the provider stored the asset: settle by reading it back.
                if asset_state(repo, bound['id'], child.file, inventory.files[child.file]) == 'present':
                    return 'applied', f'reply lost ({error}); read back identical'
                return provider_failure(error), str(error)
            finally:
                body.unlink()
            if asset_state(repo, bound['id'], child.file, inventory.files[child.file]) != 'present':
                return 'failed', 'read back differs from the sealed bytes'
            return 'applied', ''
        # Publication: the sealed fields and the exact asset set are checked once more right before the request.
        ready = publish_state(repo, bound['id'], inventory)
        if ready != 'absent':
            return 'failed', f'not published: {ready[1] if isinstance(ready, tuple) else "already published"}'
        send()
        try:
            gh('api', '--method', 'PATCH', f'repos/{repo}/releases/{bound["id"]}', '-F', 'draft=false')
        except ProviderError as error:
            if publish_state(repo, bound['id'], inventory) == 'present':
                return 'applied', f'reply lost ({error}); read back published'
            return provider_failure(error), str(error)
        after = publish_state(repo, bound['id'], inventory)
        if after != 'present':
            return 'failed', f'published, but the read back differs from the sealed release: {after[1] if isinstance(after, tuple) else after}; hold it'
        return 'applied', ''

    try:
        run_children(log, children, prepare, state, final_check, write)
    finally:
        shutil.rmtree(work, ignore_errors=True)
    if bound['id']:
        with open(os.environ.get('GITHUB_OUTPUT', os.devnull), 'a') as out:
            print(f'release={bound["id"]}', file=out)
