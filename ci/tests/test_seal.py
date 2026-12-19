# SPDX-License-Identifier: Apache-2.0
"""Exercise the complete seal with a small recorded fetch and controlled package bytes."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import support
import release
import release_seal


class CrateSeal(unittest.TestCase):
    def setUp(self):
        fixture = support.Fixture(self.enterContext(tempfile.TemporaryDirectory()))
        self.root, self.output = fixture.root, fixture.tmp / 'seal'
        self.prior = fixture.tmp / 'fetch'
        self.files = {k: v for k, v in fixture.files.items() if k.endswith('.crate')}
        self.provider = self.files['regen-a-1.0.0.crate']
        pin = (release.ROOT / 'rust-toolchain.toml').read_bytes()
        (self.root / 'rust-toolchain.toml').write_bytes(pin)
        (self.root / 'CHANGELOG.md').write_text('## 0.9.0\n')
        fork = self.root / 'vendor/fork'
        fork.mkdir(parents=True)
        (fork / 'Cargo.toml').write_text('[package]\nname="regen-vendor-fork"\nversion="1.0.0-regen.1"\ninclude=["src"]\n')
        lock = self.root / 'Cargo.lock'
        current = lock.read_text()
        lock.write_text(current.replace('1.0.0', '0.9.0') + '\n[[package]]\nname="regen-vendor-fork"\nversion="1.0.0-regen.1"\n')
        support.git(self.root, 'add', '.')
        support.git(self.root, 'commit', '-qm', 'Published')
        support.git(self.root, 'tag', 'v0.9.0')
        lock.write_text(current)
        support.git(self.root, 'commit', '-qam', 'Update workspace')

        prior = self.prior / 'evidence'
        registry = prior / 'cargo-home/registry'
        cache = registry / 'cache/index.crates.io-test'
        cache.mkdir(parents=True)
        fetched = []
        for name, version in [('regen-a', '0.9.0'), ('regen-b', '0.9.0'), ('regen-vendor-fork', '1.0.0-regen.1')]:
            data = support.crate_archive(name, version, 'a' * 40, 'src')
            (cache / f'{name}-{version}.crate').write_bytes(data)
            line = json.dumps(release.index_line(data)).encode()
            index = registry / 'index/index.crates.io-test/.cache' / release.index_path(Path('.'), name).relative_to('index')
            index.parent.mkdir(parents=True, exist_ok=True)
            index.write_bytes(b'\x03\x02\0\0\0etag\0' + version.encode() + b'\0' + line + b'\0')
            fetched.append(dict(name=name, version=version, sha256=support.sha256(data), index_line_sha256=support.sha256(line)))
        (prior / 'receipt.json').write_text(json.dumps({'fetched': fetched}))
        # If Cargo discovers this parent config it cannot use the private build or public registry.
        config = fixture.tmp / '.cargo/config.toml'
        config.parent.mkdir()
        config.write_text('[build]\nrustc-wrapper="foreign-wrapper"\nbuild-dir="foreign-build"\n'
                          '[source.crates-io]\nreplace-with="foreign"\n[source.foreign]\ndirectory="foreign-src"\n'
                          '[registries.crates-io]\nindex="https://foreign.invalid/index"\n')
        self.enterContext(patch.dict(os.environ, CARGO_TARGET_DIR='foreign-target', CARGO_BUILD_BUILD_DIR='foreign-build',
                                     CARGO_REGISTRY_TOKEN='foreign-token', CARGO_BUILD_RUSTC_WRAPPER='foreign-wrapper',
                                     CARGO_REGISTRIES_CRATES_IO_INDEX='https://foreign.invalid/index'))
        real_run = subprocess.run

        def tools(argv, **kwargs):
            if argv[0] != 'cargo':
                return real_run(argv, **kwargs)
            self.assertEqual({k for k in kwargs['env'] if k.startswith('CARGO_')}, {'CARGO_HOME'})
            if 'get' in argv or ('--version' in argv and 'install' not in argv):
                return real_run(argv, **kwargs)
            self.assertNotIn('RUSTC_BOOTSTRAP', kwargs['env'])
            if 'install' in argv:
                return subprocess.CompletedProcess(argv, 29)
            if 'package' in argv and '--list' not in argv:
                directory = Path(argv[argv.index('--target-dir') + 1]) / 'package'
                directory.mkdir(parents=True, exist_ok=True)
                packages = self.files if '--workspace' in argv else {'regen-a-1.0.0.crate': self.provider}
                for name, data in packages.items():
                    (directory / name).write_bytes(data)
            return subprocess.CompletedProcess(argv, 0, stdout='Cargo.toml\n' if '--list' in argv else '')

        self.enterContext(patch.object(subprocess, 'run', side_effect=tools))

    def seal(self):
        return release_seal.seal(self.root, support.VERSION, self.output, False, self.prior)

    def refused(self, reason):
        with self.assertRaisesRegex(ValueError, reason):
            self.seal()
        receipt = json.loads((self.output / 'evidence/receipt.json').read_text())
        self.assertRegex(receipt['error'], reason)
        self.assertEqual(receipt['status'], 'incomplete')
        self.assertEqual(receipt['sealed'], {})
        self.assertEqual(list(self.output.glob('*.crate')), [])

    def test_batch_must_match_staged_provider(self):
        self.provider = support.crate_archive('regen-a', support.VERSION, 'b' * 40, 'a')
        self.refused('regen-a-1.0.0: workspace package differs')

    def test_packaged_lock_must_have_a_verified_provider(self):
        self.files['regen-b-1.0.0.crate'] = support.crate_archive('regen-b', support.VERSION, 'a' * 40, 'b',
                                                                locked={'regen-a': '0' * 64})
        self.refused('regen-b-1.0.0: no verified provider for regen-a')

    def test_replay_must_match_cited_fetch(self):
        receipt = self.prior / 'evidence/receipt.json'
        data = json.loads(receipt.read_text())
        data['fetched'][0]['index_line_sha256'] = '0' * 64
        receipt.write_text(json.dumps(data))
        self.refused('offline registry inputs differ from the cited fetch')

    def test_failed_install_keeps_every_archive_private(self):
        self.output = self.root / 'crate-archives'
        with self.assertRaises(subprocess.CalledProcessError) as error:
            release_seal.seal(self.root, support.VERSION, self.output, True, self.prior)
        self.assertEqual(error.exception.returncode, 29)
        receipt = json.loads((self.output / 'evidence/receipt.json').read_text())
        install = receipt['commands'][-1]
        self.assertEqual(install['cwd'], receipt['cargo_home'])
        self.assertNotIn('foreign', json.dumps(install['config']))
        self.assertEqual(install['config']['build']['rustc-wrapper'], '')
        self.assertEqual(install['config']['source']['crates-io'], {'replace-with': 'sealed'})
        self.assertEqual(install['exit'], 29)
        self.assertIn('29', receipt['error'])
        self.assertEqual(receipt['sealed'], {})
        self.assertEqual(list(self.output.glob('*.crate')), [])

    def test_private_settings_apply_to_every_command_including_fork_checks(self):
        self.output = self.root / 'crate-archives'
        receipt = self.seal()
        self.assertEqual(release.manifest(self.output / 'evidence')['workspace']['exclude'], ['released', 'cargo-home'])
        self.assertEqual(receipt['sealed'], {name: support.sha256(data) for name, data in self.files.items()})
        for name, data in self.files.items():
            self.assertEqual((self.output / name).read_bytes(), data)
        self.assertEqual(sum('--list' in c['argv'] for c in receipt['commands']), 2)
        for command in receipt['commands']:
            config = command['config']
            self.assertEqual(command['mode'], 'replay')
            self.assertTrue(config['net']['offline'])
            self.assertEqual(config['build'], {'target-dir': str(self.output / 'evidence/target'),
                                               'build-dir': str(self.output / 'evidence/build'),
                                               'rustc-wrapper': '', 'rustc-workspace-wrapper': ''})
            self.assertNotIn('foreign', json.dumps(config))
            self.assertEqual(command['exit'], 0)
