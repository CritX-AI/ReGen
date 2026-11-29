# SPDX-License-Identifier: Apache-2.0
from pathlib import Path
import re
import sys
import tomllib
import tempfile
import tarfile
import zipfile
import unittest

WORKFLOWS = Path(__file__).resolve().parents[1] / '.github/workflows'
RELEASE = (WORKFLOWS / 'release.yml').read_text(encoding='utf-8')
CI = (WORKFLOWS / 'ci.yml').read_text(encoding='utf-8')
sys.path.insert(0, str(WORKFLOWS.parents[1] / 'ci'))
import dist


class ReleaseWorkflow(unittest.TestCase):
    def test_dispatch_permissions_and_concurrency(self):
        self.assertEqual(RELEASE.count('\non:'), 1)
        self.assertEqual(RELEASE.split('\non:\n')[1].split('\npermissions:')[0], '''  workflow_dispatch:
    inputs:
      version:
        description: Workspace version without the v prefix
        required: true
        type: string
      mode:
        description: Rehearse or publish the release
        required: true
        type: choice
        options: [rehearse, publish]
        default: rehearse''')
        self.assertEqual(RELEASE.count('permissions:'), 3)
        self.assertEqual(RELEASE.split('\npermissions:\n')[1].split('\ndefaults:')[0].strip('\n'), '''  contents: read
concurrency:
  group: release-crates
  cancel-in-progress: false''')

    def test_only_gated_publish_step_has_the_credential(self):
        chunks = re.split(r'^  ([\w-]+):\n', RELEASE.split('\njobs:\n')[1], flags=re.M)
        jobs = dict(zip(chunks[1::2], chunks[2::2]))
        writes = {'publish-assets': 'contents', 'publish-image': 'packages'}
        for name, job in jobs.items():
            permissions = re.findall(r'^      ([\w-]+): write$', job, re.M)
            self.assertEqual(permissions, [writes[name]] if name in writes else [])
            if name in (*writes, 'publish'):
                self.assertIn("    if: inputs.mode == 'publish' && github.ref == 'refs/heads/main'\n", job)
                self.assertIn('    environment: release\n', job)
            else:
                self.assertNotIn('environment:', job)
        self.assertIn('needs: publish-image', jobs['publish'])
        self.assertIn('needs: [image, publish-assets]', jobs['publish-image'])
        publish = jobs['publish']
        self.assertEqual(len(re.findall(r'\bsecrets\b', RELEASE, re.I)), 1)
        self.assertIn('''      - *checkout
      - *uv
      - *python
      - *toolchain
      - name: Publish missing versions
        env:
          CARGO_REGISTRY_TOKEN: ${{ secrets.CRATES_IO_TOKEN }}
          CRATES_IO_OWNER: ${{ vars.CRATES_IO_OWNER }}
        run: |
          set -euo pipefail
          python ci/release.py publish "$VERSION"''', publish)

    def test_release_actions_and_linux_bootstrap_match_ci(self):
        pattern = r'\buses:\s*([^\s#]+)'
        pins = re.findall(pattern, RELEASE)
        self.assertTrue(pins)
        for pin in pins:
            self.assertRegex(pin, r'@[a-f0-9]{40}$')
            self.assertIn(pin, [*re.findall(pattern, CI),
                                'actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9',
                                'actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333'])
        linux = CI.split('target: x86_64-unknown-linux-gnu\n', 1)[1].split('nextest_archive:', 1)[0]
        checksum = re.search(r'rustup_sha: ([a-f0-9]{64})', linux)[1]
        self.assertIn(f"'{checksum}  rustup-init' | sha256sum -c -", RELEASE)
        self.assertIn('rustup/archive/' + re.search(r'rustup/archive/([\d.]+)/', CI)[1] + '/', RELEASE)
        toolchain = RELEASE.split('      - &toolchain\n', 1)[1].split('      - name:', 1)[0]
        self.assertLess(toolchain.index('rustup toolchain install'), toolchain.index('rustup show active-toolchain'))

    def test_native_download_contract(self):
        manifest = tomllib.loads(dist.MANIFEST.read_text())['package']['metadata']['binstall']
        self.assertEqual(manifest['disabled-strategies'], ['quick-install'])
        repo = tomllib.loads((dist.ROOT / 'Cargo.toml').read_text())['workspace']['package']['repository']
        upload = re.search(r'^            dist/(regen-.+)$', RELEASE, re.M)[1]
        for target in dist.TARGETS:
            settings = manifest | manifest['overrides'].get(target, {})
            suffix = {'tgz': '.tar.gz', 'zip': '.zip'}[settings['pkg-fmt']]
            base, filename, binary = dist.names(target)
            values = {'repo': repo, 'version': '2.0.0', 'target': target, 'bin': 'regen',
                      'binary-ext': '.exe' if target == dist.WINDOWS else '', 'archive-suffix': suffix}
            def render(template):
                return re.sub(r'{\s*([\w-]+)\s*}', lambda m: values[m[1]], template)
            self.assertEqual(render(settings['pkg-url']), 'https://github.com/CritX-AI/ReGen/releases/download/v2.0.0/' + filename)
            self.assertEqual(render(settings['bin-dir']), f'{base}/{binary}')
            with tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp) / base
                root.mkdir()
                exe = root / binary
                exe.write_bytes(b'archive fixture')
                artifact = root.parent / filename
                dist.archive(root, artifact, exe)
                member = render(settings['bin-dir'])
                if target == dist.WINDOWS:
                    with zipfile.ZipFile(artifact) as archive:
                        self.assertEqual(archive.read(member), exe.read_bytes())
                else:
                    with tarfile.open(artifact) as archive:
                        self.assertEqual(archive.getmember(member).mode, 0o755)
                        self.assertEqual(archive.extractfile(member).read(), exe.read_bytes())
            row = RELEASE.split('- target: ' + target + '\n')[1].split('suffix: ')[1].splitlines()[0]
            self.assertEqual(upload.replace('${{ inputs.version }}', '2.0.0').replace('${{ matrix.target }}', target)
                             .replace('${{ matrix.suffix }}', row), filename)

    def test_copy_only_image(self):
        dockerfile = (dist.ROOT / 'Dockerfile').read_text()
        self.assertIn('builder=moby/buildkit:v0.35.1@sha256:baf6138eb8c37644800c7c913fba051e840ebb9ba13eaf92d92ef9a1712d0b4c', RELEASE)
        self.assertIn('docker buildx create --use --driver docker-container --driver-opt "image=$builder"', RELEASE)
        self.assertRegex(dockerfile, r'^FROM docker.io/library/debian:trixie-slim@sha256:[a-f0-9]{64}\n')
        self.assertNotRegex(dockerfile, r'(?im)^\s*RUN\b')


if __name__ == '__main__':
    unittest.main()
