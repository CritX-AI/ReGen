# SPDX-License-Identifier: Apache-2.0
"""Prepare the crate portion of a native seal. Only the fetch phase uses the registry."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tomllib

import release as rel


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def registry_lock(path):
    entries = tomllib.loads(path.read_text('utf-8'))['package']
    if any(p.get('source') not in (None, rel.CRATES_IO_SOURCE) for p in entries):
        raise ValueError(f'{path}: fetch only dependencies locked to crates.io')
    return {(p['name'], p['version']): p['checksum'] for p in entries if p.get('source')}


def cache_root(home):
    index, = (home / 'registry/index').iterdir()
    archives, = (home / 'registry/cache').iterdir()
    if not index.name.startswith('index.crates.io-') or index.name != archives.name:
        raise ValueError('the private Cargo home must contain one matching crates.io index and archive cache')
    return index.name


def populate(home, overlay, locked, receipt):
    source = cache_root(home)
    receipt['registry_cache'] = source
    for (name, version), expected in sorted(locked.items()):
        archive = home / 'registry/cache' / source / f'{name}-{version}.crate'
        dest = rel.index_path(overlay, name)
        sparse = home / 'registry/index' / source / '.cache' / dest.relative_to(overlay / 'index')
        line, = (line for line in rel.cached_index_lines(sparse) if json.loads(line)['vers'] == version)
        row = json.loads(line)
        checksum = digest(archive)
        if row['name'] != name or row['cksum'] != checksum or (expected is not None and checksum != expected):
            raise ValueError(f'{name} {version}: the lock, index and archive must agree')
        dest.parent.mkdir(parents=True, exist_ok=True)
        with dest.open('ab') as out:
            out.write(line.encode() + b'\n')
        shutil.copyfile(archive, overlay / archive.name)
        receipt['fetched'].append(dict(name=name, version=version, sha256=checksum,
                                       index_line_sha256=rel.inv.sha256(line.encode())))
        locked[name, version] = checksum


def fields(row):
    deps = [{**d, 'registry': d.get('registry'), 'kind': d.get('kind') or 'normal',
             'features': sorted(d['features'])} for d in row['deps']]
    return dict(version=row['vers'], dependencies=sorted(deps, key=lambda d: json.dumps(d, sort_keys=True)),
                features={k: sorted(v) for k, v in (row['features'] | row.get('features2', {})).items()})


def seal(root, version, output, install, offline_from=None):
    output = output.resolve()
    output.mkdir(parents=True)  # Never reuse a previous cache, overlay or receipt.
    work = output / 'evidence'
    home, overlay = work / 'cargo-home', work / 'overlay'
    home.mkdir(parents=True)
    # Keep extracted packages independent when the seal sits inside the source workspace.
    (work / 'Cargo.toml').write_text('[workspace]\nexclude = ["released", "cargo-home"]\n')
    overlay.mkdir()
    target, pending = work / 'target', work / 'checked'
    pending.mkdir()
    pin = tomllib.loads((root / 'rust-toolchain.toml').read_text())['toolchain']['channel']
    # Config discovery starts at cwd, not the manifest. Use absolute manifests from the filesystem root.
    cwd = Path(work.anchor)
    env = {k: os.environ[k] for k in ('PATH', 'TMPDIR', 'SYSTEMROOT', 'TEMP', 'TMP') if k in os.environ}
    env.update(HOME=str(work), CARGO_HOME=str(home), RUSTUP_TOOLCHAIN=pin,
               RUSTUP_HOME=os.environ.get('RUSTUP_HOME', str(Path.home() / '.rustup')))
    settings_file = work / 'cargo-config.toml'
    build = {'target-dir': str(target), 'build-dir': str(work / 'build'),
             'rustc-wrapper': '', 'rustc-workspace-wrapper': ''}
    registry = {'protocol': 'sparse', 'index': 'sparse+https://index.crates.io/'}
    settings_file.write_text('[build]\n' + ''.join(f'{k} = {json.dumps(v)}\n' for k, v in build.items())
                             + '[registries.crates-io]\n' + ''.join(f'{k} = {json.dumps(v)}\n' for k, v in registry.items()))
    offline = offline_from is not None
    mode = 'replay' if offline else 'fetch'
    head = rel.git_text(root, 'rev-parse', 'HEAD').strip()
    receipt = dict(commit=head, toolchain=pin, cargo_home=str(home), commands=[], fetched=[], sealed={},
                   mode=mode, published_forks={}, comparisons={}, status='incomplete')

    def cargo(*args, capture=False):
        config = ['--config', str(settings_file), '--config', f'net.offline={str(offline).lower()}']
        args = list(map(str, args))
        while args[:1] == ['--config']:
            config.extend(args[:2])
            del args[:2]
        cmd = ['cargo', *config, *args]
        # Registry install restarts config discovery at CARGO_HOME. Probe that same hierarchy and
        # pass settings on the command line so the restart cannot restore a parent's build settings.
        install_call = args[0] == 'install'
        call_dir = home if install_call else cwd
        entry = dict(cwd=str(call_dir), argv=cmd, mode=mode, offline=offline)
        receipt['commands'].append(entry)
        # On this Cargo, config get is still unstable. Only this read-only probe gets bootstrap.
        probe = ['cargo', *config, '-Z', 'unstable-options', 'config', 'get', '--format=json-value']
        settings = subprocess.run(probe, cwd=call_dir, env={**env, 'RUSTC_BOOTSTRAP': '1'}, stdin=subprocess.DEVNULL,
                                  text=True, stdout=subprocess.PIPE)
        entry['config_get'] = dict(argv=probe, exit=settings.returncode)
        settings.check_returncode()
        effective = json.loads(settings.stdout)
        if install_call:
            # Unused registries and sources cannot supply a crate. Do not retain their credentials.
            effective['registries'] = {'crates-io': effective['registries']['crates-io']}
            effective['source'] = {name: effective['source'][name] for name in ('crates-io', 'sealed')}
            expected = dict(build=build, registries={'crates-io': registry}, net={'offline': True},
                            source={'crates-io': {'replace-with': 'sealed'}, 'sealed': {'local-registry': str(overlay)}})
            for key in ('alias', 'term'):
                effective.pop(key, None)
            if effective != expected:
                keys = sorted(k for k in effective.keys() | expected.keys() if effective.get(k) != expected.get(k))
                raise ValueError(f'parent Cargo settings affect installation ({", ".join(keys)}); '
                                 'use an output directory outside that configuration')
        entry['config'] = effective
        print('+', subprocess.list2cmdline(cmd), flush=True)
        result = subprocess.run(cmd, cwd=call_dir, env=env, stdin=subprocess.DEVNULL, text=True,
                                stdout=subprocess.PIPE if capture else None)
        entry['exit'] = result.returncode
        result.check_returncode()
        return result.stdout.strip() if capture else None

    def clean_source():
        paths = ['.']
        if output.is_relative_to(root):
            paths.append(':(exclude,top)' + output.relative_to(root).as_posix())
        if rel.git_text(root, 'rev-parse', 'HEAD').strip() != head or rel.git_text(root, 'status', '--porcelain', '--', *paths):
            raise ValueError('seal crates from the unchanged checked commit')

    checked = {}
    moved = []
    try:
        if any((cwd / '.cargo' / name).exists() for name in ('config', 'config.toml')):
            raise ValueError(f'seal on a machine without Cargo configuration at {cwd / ".cargo"}')
        crates = rel.plan(root, version)
        clean_source()
        if offline_from is not None:
            # Replay only the observed registry bytes, never Cargo config, credentials or extracted sources.
            prior = offline_from.resolve() / 'evidence'
            data = (prior / 'receipt.json').read_bytes()
            receipt['offline_from_receipt_sha256'] = rel.inv.sha256(data)
            expected_fetch = json.loads(data)['fetched']
            for kind in ('index', 'cache'):
                shutil.copytree(prior / 'cargo-home/registry' / kind, home / 'registry' / kind)
        actual = cargo('--version', capture=True)
        if actual.split()[1] != pin:
            raise ValueError(f'expected Cargo {pin}, got {actual}')
        receipt['cargo'] = actual
        # All online commands are Cargo reads in this fresh home. Published locks supply the
        # standalone forks' dev-dependencies, which are absent from the source workspace lock.
        locked = registry_lock(root / 'Cargo.lock')
        patches = work / 'workspace.toml'
        patches.write_text('[patch.crates-io]\n' + ''.join(
            f'{c.name} = {{ path = {json.dumps(str(c.path))} }}\n' for c in crates if not c.vendor))
        cargo('--config', patches, 'fetch', '--locked', '--manifest-path', root / 'Cargo.toml')
        populate(home, overlay, locked, receipt)
        workspace_keys = set(locked)
        source = receipt['registry_cache']
        tags = rel.release_tags(root, version)
        previous = {}
        for tag in tags:
            for p in tomllib.loads(rel.git_text(root, 'show', f'{tag}:Cargo.lock'))['package']:
                if 'source' not in p:
                    previous[p['name']] = p['version']
        baseline = {}
        for crate in crates:
            name = crate.name
            if name not in previous:
                raise ValueError(f'{name}: no published comparison version in the release history')
            old = previous[name]
            cargo('info', '--registry', 'crates-io', f'{name}@{old}')
            path = rel.index_path(overlay, name).relative_to(overlay / 'index')
            served = {row['vers']: row for row in map(json.loads, rel.cached_index_lines(
                home / 'registry/index' / source / '.cache' / path))}
            baseline[name] = served[old]
            locked[name, old] = served[old]['cksum']
            if crate.vendor and crate.version in served:
                if crate.version != old:
                    cargo('info', '--registry', 'crates-io', f'{name}@{crate.version}')
                receipt['published_forks'][crate.label] = locked[name, crate.version] = served[crate.version]['cksum']
            elif crate.vendor:
                src = home / 'registry/src' / source / f'{name}-{old}'
                for key, checksum in registry_lock(src / 'Cargo.lock').items():
                    if key in locked and locked[key] != checksum:
                        raise ValueError(f'{key}: published and source locks disagree')
                    locked[key] = checksum
                cargo('fetch', '--locked', '--manifest-path', src / 'Cargo.toml')
        offline = True
        populate(home, overlay, {k: v for k, v in locked.items() if k not in workspace_keys}, receipt)
        if offline_from is not None and receipt['fetched'] != expected_fetch:
            raise ValueError('offline registry inputs differ from the cited fetch receipt')
        staged = receipt['staged_providers'] = {}
        rel.check_forks(root, crates, version, work, cargo)
        config = work / 'overlay.toml'
        config.write_text('[source.crates-io]\nreplace-with = "sealed"\n[source.sealed]\n'
                          f'local-registry = {json.dumps(str(overlay))}\n[net]\noffline = true\n')
        args = ['--config', config]
        pack = ['package', '--no-verify', '--offline', '--target-dir', target]

        def retain(crate):
            archive = target / 'package' / f'{crate.label}.crate'
            data = archive.read_bytes()
            row = rel.index_line(data)
            _, files = rel.read_crate(data)
            for p in tomllib.loads(files['Cargo.lock'].decode())['package']:
                if (p['name'], p['version']) == (crate.name, crate.version) and 'source' not in p:
                    continue
                if p.get('source') != rel.CRATES_IO_SOURCE or locked.get((p['name'], p['version'])) != p['checksum']:
                    raise ValueError(f'{crate.label}: no verified provider for {p["name"]} {p["version"]}')
            old = baseline[crate.name]
            published = (overlay / f'{crate.name}-{old["vers"]}.crate').read_bytes()
            after = fields(row)
            comparison = dict(published_version=old['vers'], published_sha256=old['cksum'])
            for label, before in [('index', fields(old)), ('manifest', fields(rel.index_line(published)))]:
                comparison[label + '_differences'] = {k: {'published': before[k], 'packaged': after[k]}
                                                       for k in before if before[k] != after[k]}
            receipt['comparisons'][crate.label] = comparison
            if crate.label in staged:
                if row['cksum'] != staged[crate.label]:
                    raise ValueError(f'{crate.label}: workspace package differs from the provider used to resolve it')
            else:
                rel.overlay_add(overlay, data)
            archive.rename(pending / archive.name)
            locked[crate.name, crate.version] = checked[archive.name] = row['cksum']

        for crate in crates:
            if crate.vendor and crate.label not in receipt['published_forks']:
                lock = work / 'locks' / crate.name / 'Cargo.lock'
                lock.parent.mkdir(parents=True)
                shutil.copyfile(home / 'registry/src' / source / f'{crate.name}-{previous[crate.name]}/Cargo.lock', lock)
                cargo(*args, '--config', f'resolver.lockfile-path={json.dumps(str(lock))}', *pack,
                      '--manifest-path', crate.path / 'Cargo.toml')
                retain(crate)
        # Cargo's multi-package registry does not override a crates.io source replacement.
        # Supply interdependent providers first; only the final workspace run supplies release files.
        workspace = [c for c in crates if not c.vendor]
        needed = set().union(*(c.dependencies for c in workspace))
        for crate in workspace:
            if crate.name in needed:
                cargo(*args, 'package', '--no-verify', '--offline', '--locked', '--registry', 'crates-io',
                      '-p', crate.name, '--target-dir', target / 'providers', '--manifest-path', root / 'Cargo.toml')
                data = (target / 'providers/package' / f'{crate.label}.crate').read_bytes()
                rel.overlay_add(overlay, data)
                staged[crate.label] = rel.inv.sha256(data)
        excluded = [pkg['name'] for member in rel.manifest(root)['workspace']['members'] for path in root.glob(member)
                    if (pkg := rel.manifest(path)['package']).get('publish') is False]
        cargo(*args, *pack, '--workspace', *(a for name in excluded for a in ('--exclude', name)),
              '--locked', '--registry', 'crates-io', '--manifest-path', root / 'Cargo.toml')
        receipt['workspace_package'] = 'passed'
        for crate in crates:
            if not crate.vendor:
                retain(crate)
        if install:
            clean = work / 'install'
            clean.mkdir()
            cargo(*args, 'install', '--locked', '--offline', '--debug', '--root', clean, '--target-dir', target / 'install',
                  'regen-cli', '--version', f'={version}')
            binary = clean / 'bin/regen'
            result = subprocess.check_output([binary, '--version'], cwd=clean, text=True).strip()
            if result != f'regen {version}':
                raise ValueError(f'installed program reported {result!r}')
            receipt['installed'] = dict(argv=[str(binary), '--version'], stdout=result, sha256=digest(binary))
        clean_source()
        for name in checked:
            (pending / name).rename(output / name)
            moved.append(name)
        receipt['sealed'] = checked
        receipt['status'] = 'crate step complete' if install else 'rebuild only'
        return receipt
    except Exception as error:
        for name in moved:
            (output / name).rename(pending / name)
        receipt['error'] = str(error)
        raise
    finally:
        (work / 'receipt.json').write_text(json.dumps(receipt, indent=2) + '\n', encoding='utf-8')
