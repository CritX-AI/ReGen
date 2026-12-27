# SPDX-License-Identifier: Apache-2.0
"""The release workflow's structure: one trigger, gated writers, pinned actions and narrow secrets."""
from pathlib import Path
import re
import sys
import tarfile
import tempfile
import tomllib
import unittest
import zipfile

import support  # noqa: F401  (puts ci/ on the path)
import yaml_subset

WORKFLOWS = support.ROOT / '.github/workflows'
RAW = (WORKFLOWS / 'release.yml').read_bytes()
TEXT = RAW.decode('utf-8')
CI_TEXT = (WORKFLOWS / 'ci.yml').read_text(encoding='utf-8')
WORKFLOW = yaml_subset.load(TEXT)
JOBS = WORKFLOW['jobs']
WRITERS = {'publish-assets': 'ci/release.py publish-assets sealed', 'publish-image': 'ci/image.py push sealed',
           'publish-crates': 'ci/release.py publish-crates sealed'}
WRITER_BASE = ("${{ !cancelled() && needs.gate.result == 'success' && needs.compare.result == 'success' && "
               "needs.preflight.result == 'success'")
DONE = "contains(fromJSON('[\"success\",\"skipped\"]'), needs.{}.result)"
# Exactly these jobs, with exactly these dependencies, conditions, permissions and environments.
BUILD_IF = ("${{ !cancelled() && needs.gate.result == 'success' && (inputs.mode == 'rehearse' || "
            "(needs.bundle.result == 'success' && needs.gate.outputs.rebuild_%s == 'true')) }}")
JOBS_ALLOWED = {
    'gate': (None, None, None, None),
    'archives': (['gate', 'bundle'], BUILD_IF % 'archives', None, None),
    'rehearse': (['gate', 'bundle'], BUILD_IF % 'crates', None, None),
    'bundle': ('gate', "inputs.mode == 'publish'", {'contents': 'write'}, None),
    'compare': (['gate', 'bundle', 'archives', 'rehearse'],
                "${{ !cancelled() && inputs.mode == 'publish' && needs.gate.result == 'success' && "
                "needs.bundle.result == 'success' }}", None, None),
    'preflight': (['gate', 'bundle'],
                  "${{ !cancelled() && inputs.mode == 'publish' && needs.gate.result == 'success' && "
                  "needs.bundle.result == 'success' }}", {'contents': 'read', 'packages': 'read'}, 'release'),
    'publish-assets': (['gate', 'compare', 'preflight'], WRITER_BASE + " && needs.gate.outputs.assets == 'true' }}",
                       {'contents': 'write'}, None),
    'publish-image': (['gate', 'compare', 'preflight', 'publish-assets'],
                      WRITER_BASE + ' && ' + DONE.format('publish-assets') + " && needs.gate.outputs.image == 'true' }}",
                      {'contents': 'read', 'packages': 'write'}, None),
    'publish-crates': (['gate', 'compare', 'preflight', 'publish-assets', 'publish-image'],
                       WRITER_BASE + ' && ' + DONE.format('publish-assets') + ' && ' + DONE.format('publish-image') +
                       " && needs.gate.outputs.crates == 'true' }}", None, 'release'),
}
# Review the workflow and the runner configuration it consumes together.
WORKFLOW_SHA256 = '344f193ad6b91b3913e937b8f7239797397926dde6c1725b091ba1a47e0222d8'
# Steps that may carry a condition, with exactly that condition; no step or job may continue on error.
STEP_CONDITIONS = {
    ('archives', 'Prepare Linux build tools'): "runner.os == 'Linux'",
    ('archives', 'Trust the checkout inside the Linux container'): "runner.os == 'Linux'",
    ('archives', 'Check the Linux archive in the image'): "inputs.mode == 'rehearse' && runner.os == 'Linux'",
    ('archives', 'Read verified files for comparison'): "inputs.mode == 'publish'",
    ('archives', 'Compare this archive'): "inputs.mode == 'publish'",
    ('rehearse', 'Rehearse editor and browser packages'): "inputs.mode == 'rehearse'",
    ('rehearse', 'Read verified files for comparison'): "inputs.mode == 'publish'",
    ('rehearse', 'Compare the rebuilt crates'): "inputs.mode == 'publish'",
    ('publish-image', 'Log out'): 'always()',
}
# The run's own token: only these steps receive it, as GH_TOKEN.
TOKEN_STEPS = {('gate', 'Check the dispatch before any write-permitted job'),
               ('bundle', 'Fetch the transfer bundle, verify it and read the release destination'),
               ('preflight', 'Check the image and crate destinations without writing'),
               ('publish-assets', 'Write the listed release children'), ('publish-image', 'Push the sealed image layout'),
               ('publish-crates', 'Upload the listed sealed crates')}
# The one place a secret may appear: (job, step name, env name) and the exact expression.
SECRET_ALLOWED = [('publish-crates', 'Upload the listed sealed crates', 'CARGO_REGISTRY_TOKEN',
                   '${{ secrets.CRATES_IO_TOKEN }}')]
VARS_ALLOWED = {('preflight', 'CRATES_IO_OWNER'), ('publish-crates', 'CRATES_IO_OWNER')}


def ancestors(jobs, name):
    needs = jobs[name].get('needs') or []
    needs = [needs] if isinstance(needs, str) else needs
    found = set(needs)
    for need in needs:
        found |= ancestors(jobs, need)
    return found


def run_texts(job):
    return [step['run'] for step in job.get('steps', []) if 'run' in step]


def walk(value, path=()):
    """Every key and scalar of the parsed workflow with its path."""
    if isinstance(value, dict):
        for key, item in value.items():
            yield path + (key,), key
            yield from walk(item, path + (key,))
    elif isinstance(value, list):
        for index, item in enumerate(value):
            yield from walk(item, path + (index,))
    elif isinstance(value, str):
        yield path, value


def violations(text):
    """Every path by which something other than a checked dispatch could write or see a secret.

    Fails closed: text the reader does not fully understand is a violation, not a pass.
    """
    try:
        workflow = yaml_subset.load(text)
    except yaml_subset.YamlError as error:
        return [f'unreadable workflow: {error}']
    found = []
    if set(workflow) != {'name', 'run-name', 'on', 'permissions', 'concurrency', 'defaults', 'env', 'jobs'}:
        found.append(f'top-level keys: {sorted(workflow)}')
    if list(workflow['on']) != ['workflow_dispatch'] or list(workflow['on']['workflow_dispatch']) != ['inputs']:
        found.append(f'triggers: {sorted(workflow["on"])}')
    if workflow.get('permissions') != {'contents': 'read'}:
        found.append(f'workflow permissions: {workflow.get("permissions")}')
    jobs = workflow['jobs']
    if list(jobs) != list(JOBS_ALLOWED):
        found.append(f'jobs: {list(jobs)}')
    for name, job in jobs.items():
        if name not in JOBS_ALLOWED:
            continue
        needs, condition, permissions, environment = JOBS_ALLOWED[name]
        actual = (job.get('needs'), job.get('if'), job.get('permissions'), job.get('environment'))
        for label, want, got in zip(('needs', 'condition', 'permissions', 'environment'),
                                    (needs, condition, permissions, environment), actual):
            if want != got:
                found.append(f'{name}: {label} {got!r} differs from the allowed {want!r}')
        if 'uses' in job or 'secrets' in job:
            found.append(f'{name}: calls another workflow')
        if 'continue-on-error' in job:
            found.append(f'{name}: continue-on-error')
        for index, step in enumerate(job.get('steps', [])):
            label = step.get('name') or f'{step.get("uses")}#{index}'
            if 'continue-on-error' in step:
                found.append(f'{name}: step {label} has continue-on-error')
            if 'if' in step and STEP_CONDITIONS.get((name, label)) != step['if']:
                found.append(f'{name}: step {label} has the condition {step["if"]!r}')
            if (name, label) in STEP_CONDITIONS and step.get('if') != STEP_CONDITIONS[(name, label)]:
                found.append(f'{name}: step {label} lost its condition')
            tokens = [k for k, v in (step.get('env') or {}).items() if re.search(r'github\s*(\.\s*token|\[)', str(v))]
            for key, value in (step.get('with') or {}).items():
                if re.search(r'github\s*(\.\s*token|\[)|GITHUB_TOKEN', str(value)):
                    tokens.append(f'with.{key}')
            if tokens and (tokens != ['GH_TOKEN'] or (name, label) not in TOKEN_STEPS):
                found.append(f'{name}: step {label} receives the run token as {tokens}')
            if 'GITHUB_TOKEN' in str(step.get('run', '')) or 'GITHUB_TOKEN' in str(step.get('env', {})):
                found.append(f'{name}: step {label} names GITHUB_TOKEN')
            uses = step.get('uses')
            if uses is not None and not re.fullmatch(r'[\w.-]+/[\w.-]+@[0-9a-f]{40}', uses):
                found.append(f'{name}: action not pinned by commit: {uses}')
            if str(uses).startswith('actions/checkout@') and step.get('with', {}).get('persist-credentials') is not False:
                found.append(f'{name}: checkout keeps credentials')
        for script in run_texts(job):
            for expression in re.findall(r'\$\{\{(.*?)\}\}', script, re.S):
                found.append(f'{name}: expression {expression.strip()} inside a script')
    for name in ('gate', 'bundle', 'compare', 'preflight', *WRITERS):
        if name in jobs and name != 'gate' and 'gate' not in ancestors(jobs, name):
            found.append(f'{name}: does not depend on gate')
    for name in WRITERS:
        if name in jobs and not {'bundle', 'compare', 'preflight'} <= ancestors(jobs, name):
            found.append(f'{name}: does not depend on the verification')
    secrets, variables = [], set()
    for path, item in walk(workflow):
        if re.search(r'\bsecrets\b', item, re.I):
            secrets.append((path, item))
        for variable in re.findall(r'\bvars\s*(?:\.\s*(\w+)|\[\s*[\'"](\w+))', item):
            job = path[1] if len(path) > 1 and path[0] == 'jobs' else None
            variables.add((job, variable[0] or variable[1]))
        if path == ('env', 'DISPATCH_INPUTS') and item == '${{ toJSON(github.event.inputs) }}':
            continue
        if re.search(r'github\s*\.\s*event\b|github\s*\[|\bhead_ref\b', item):
            found.append(f'untrusted context at {path}: {item}')
    allowed = []
    for job, step_name, variable, expression in SECRET_ALLOWED:
        steps = [i for i, step in enumerate(jobs.get(job, {}).get('steps', [])) if step.get('name') == step_name]
        allowed += [(('jobs', job, 'steps', i, 'env', variable), expression) for i in steps]
    if secrets != allowed or len(allowed) != len(SECRET_ALLOWED):
        found.append(f'secret references: {secrets}')
    if variables != VARS_ALLOWED:
        found.append(f'variables: expected {sorted(VARS_ALLOWED)}, got {sorted(variables)}')
    for variable in ('RELEASE_GH_COMMAND', 'RELEASE_SKOPEO_COMMAND', 'RELEASE_REGISTRY_URL', 'STANDIN_'):
        if variable in text:
            found.append(f'test override {variable} set')
    return found


class Structure(unittest.TestCase):
    def test_the_workflow_file_is_the_reviewed_one(self):
        # The bytes as committed, which the dispatch's workflow digest also covers.
        self.assertEqual(support.sha256(RAW), WORKFLOW_SHA256,
                         'release.yml changed: review the change and update WORKFLOW_SHA256 in the same commit')
        self.assertEqual(support.sha256((support.CI / 'release-platforms.json').read_bytes()),
                         '3caab504120a773411bf27c4fbf1e8f6caacf51cee8790bd57d707cfcb4942e2')
        self.assertNotEqual(support.sha256(RAW.replace(b'\n', b'\r\n')), WORKFLOW_SHA256)
        self.assertIn('.github/workflows/release.yml text eol=lf',
                      (support.ROOT / '.gitattributes').read_text(encoding='utf-8').splitlines())

    def test_no_path_but_a_checked_dispatch_reaches_a_write_or_a_secret(self):
        self.assertEqual(violations(TEXT), [])

    def test_a_skipped_check_a_tolerated_failure_or_a_passed_token_fails(self):
        gate_step = '      - name: Check the dispatch before any write-permitted job\n        id: check\n'
        preflight_step = '      - name: Check the image and crate destinations without writing\n'
        comparison_step = '      - name: Require each requested comparison job to pass\n'
        changes = [
            (gate_step, gate_step + '        if: false\n', 'has the condition'),
            (preflight_step, preflight_step + '        continue-on-error: true\n', 'continue-on-error'),
            (comparison_step + '        env:\n', comparison_step + '        env:\n          T: ${{ github.token }}\n',
             'receives the run token'),
        ]
        for old, new, reason in changes:
            with self.subTest(reason=reason):
                self.assertIn(old, TEXT)
                changed = TEXT.replace(old, new, 1)
                self.assertNotEqual(support.sha256(changed.encode()), WORKFLOW_SHA256)
                self.assertTrue(any(reason in v for v in violations(changed)), violations(changed))

    def test_each_check_fires_on_a_changed_workflow(self):
        leak = "      - name: Leak\n        env:\n          T: ${{ %s }}\n        run: echo\n"
        gate_step = '      - name: Check the dispatch before any write-permitted job\n'
        changes = [
            ('on:\n  workflow_dispatch:\n', 'on:\n  push:\n    tags:\n      - v*\n  workflow_dispatch:\n', 'triggers'),
            ('on:\n  workflow_dispatch:\n', 'on:\n  release:\n    types:\n      - published\n  workflow_dispatch:\n', 'triggers'),
            ('on:\n  workflow_dispatch:\n', 'on:\n  pull_request_target:\n  workflow_dispatch:\n', 'triggers'),
            ('on:\n  workflow_dispatch:\n', 'on:\n  workflow_call:\n  workflow_dispatch:\n', 'triggers'),
            ('on:\n  workflow_dispatch:\n', 'on:\n  workflow_dispatch: {}\n  push:\n', 'unreadable'),
            ('permissions:\n  contents: read\nconcurrency', 'permissions: write-all\nconcurrency', 'workflow permissions'),
            ('  publish-assets:\n    needs:\n      - gate\n      - compare\n      - preflight\n',
             '  publish-assets:\n    needs:\n      - gate\n      - preflight\n', 'needs'),
            ("&& needs.compare.result == 'success' && needs.preflight.result == 'success' && needs.gate.outputs.assets",
             "&& (needs.compare.result == 'success' || true) && needs.preflight.result == 'success' && needs.gate.outputs.assets",
             'condition'),
            ('  compare:\n    needs:', '  compare:\n    permissions:\n      packages: write\n    needs:', 'permissions'),
            ('    environment: release\n', '', 'environment'),
            ('    environment: release\n    runs-on: ubuntu-26.04\n    timeout-minutes: 330\n',
             '    environment: crates-io\n    runs-on: ubuntu-26.04\n    timeout-minutes: 330\n', 'environment'),
            ('  bundle:\n    needs: gate\n', '  bundle:\n    needs: gate\n    environment: release\n', 'environment'),
            ('uses: actions/checkout@de0fac2e4500dabe0009e67214ff5f5447ce83dd', 'uses: actions/checkout@v6', 'not pinned'),
            (gate_step, '      - "uses": actions/upload-artifact@v4\n' + gate_step, 'unreadable'),
            (gate_step, leak % "secrets['CRATES_IO_TOKEN']" + gate_step, 'secret references'),
            (gate_step, leak % 'toJSON(secrets)' + gate_step, 'secret references'),
            ('      - name: Check the image and crate destinations without writing\n',
             leak % 'secrets.CRATES_IO_TOKEN' + '      - name: Check the image and crate destinations without writing\n',
             'secret references'),
            ('        run: python -B ci/release.py publish-crates sealed\n',
             '        run: python -B ci/release.py publish-crates sealed\n' + leak % 'secrets.CRATES_IO_TOKEN',
             'secret references'),
            ("  CARGO_INCREMENTAL: '0'\n", "  CARGO_INCREMENTAL: '0'\n  TOKEN: ${{ secrets.CRATES_IO_TOKEN }}\n",
             'secret references'),
            ('run: python -B ci/release.py fetch-bundle sealed', 'run: python -B ci/release.py fetch-bundle ${{ inputs.bundle }}',
             'inside a script'),
            ('          persist-credentials: false\n', '          persist-credentials: true\n', 'keeps credentials'),
            (gate_step, leak % 'github.event.inputs.bundle' + gate_step, 'untrusted context'),
            (gate_step, leak % 'vars.OTHER' + gate_step, 'variables'),
            ('          CRATES_IO_OWNER: ${{ vars.CRATES_IO_OWNER }}\n', '', 'variables'),
            ('        options:\n          - rehearse\n          - publish\n', '        options: [rehearse, publish]\n', 'unreadable'),
        ]
        for old, new, reason in changes:
            with self.subTest(reason=reason, new=new[:60]):
                self.assertIn(old, TEXT)
                self.assertTrue(any(reason in v for v in violations(TEXT.replace(old, new, 1))), reason)

    def test_dispatch_inputs_reach_scripts_through_the_environment(self):
        inputs = WORKFLOW['on']['workflow_dispatch']['inputs']
        self.assertEqual(set(inputs), {'version', 'mode', 'correlation', 'commit', 'workflow_sha256', 'inventory_sha256',
                                       'expires', 'children', 'bundle', 'draft', 'rebuild'})
        self.assertLessEqual(len(inputs), 25)
        self.assertEqual(inputs['mode']['options'], ['rehearse', 'publish'])
        self.assertEqual(WORKFLOW['concurrency'], {'group': 'release-crates', 'cancel-in-progress': False})
        self.assertEqual(WORKFLOW['env']['DISPATCH_INPUTS'], '${{ toJSON(github.event.inputs) }}')
        self.assertEqual(WORKFLOW['run-name'].split()[-2:], ['inputs.correlation', '}}'])

    def test_the_copier_limit_is_the_image_jobs_timeout(self):
        import image
        self.assertEqual(JOBS['publish-image']['timeout-minutes'] * 60, image.JOB_SECONDS)

    def test_writers_run_their_scripts_in_kind_order(self):
        self.assertIn('python -B ci/release.py fetch-bundle sealed', run_texts(JOBS['bundle']))
        self.assertIn('python -B ci/release.py gate', run_texts(JOBS['gate']))
        self.assertIn('python -B ci/release.py preflight sealed', '\n'.join(run_texts(JOBS['preflight'])))
        for name, command in WRITERS.items():
            self.assertIn(command, '\n'.join(run_texts(JOBS[name])))
            downloads = [s['with'] for s in JOBS[name]['steps'] if s.get('uses', '').startswith('actions/download-artifact@')]
            self.assertEqual(downloads, [{'name': 'sealed', 'path': 'sealed'}])
        step, = [s for s in JOBS['publish-crates']['steps'] if s.get('name') == 'Upload the listed sealed crates']
        self.assertEqual(set(step['env']), {'GH_TOKEN', 'CARGO_REGISTRY_TOKEN', 'CRATES_IO_OWNER'})

    def test_publish_takes_sealed_bytes_only(self):
        for name in ('bundle', 'compare', 'preflight', *WRITERS):
            for text in run_texts(JOBS[name]):
                self.assertNotRegex(text, r'cargo (package|publish)|docker (build|buildx build|push|load)|buildx')
        for step in (s for job in JOBS.values() for s in job.get('steps', []) if 'uses' in s):
            self.assertIn(step['uses'], [*re.findall(r'\buses:\s*([^\s#]+)', CI_TEXT),
                                         'actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9',
                                         'actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333'])

    def test_only_the_verified_same_run_transfer_is_uploaded(self):
        for match in re.findall(r'actions/upload-artifact@([^\s]+)', CI_TEXT):
            self.assertEqual(match, 'cf430e030ddbb5b0abf93d22962f4752f3646cd9')
        uploads = [(name, step['with']) for name, job in JOBS.items() for step in job['steps']
                   if step.get('uses', '').startswith('actions/upload-artifact@')]
        self.assertEqual(uploads, [('bundle', {'name': 'sealed', 'path': 'sealed/', 'retention-days': 1,
                                                'if-no-files-found': 'error'})])


class Contracts(unittest.TestCase):
    """Rehearsal contracts kept from the earlier workflow."""

    def test_release_actions_and_linux_bootstrap_match_ci(self):
        linux = CI_TEXT.split('target: x86_64-unknown-linux-gnu\n', 1)[1].split('nextest_archive:', 1)[0]
        platforms = support.inv.strict_json((support.CI / 'release-platforms.json').read_bytes(), 'release platforms')
        self.assertIn('container: ' + platforms[0]['container']['image'], linux)
        checksum = re.search(r'rustup_sha: ([a-f0-9]{64})', linux)[1]
        self.assertIn(f"'{checksum}  rustup-init' | sha256sum -c -", TEXT)
        self.assertIn('rustup/archive/' + re.search(r'rustup/archive/([\d.]+)/', CI_TEXT)[1] + '/', TEXT)
        step, = [s for s in JOBS['rehearse']['steps'] if s.get('name') == 'Install the pinned Rust toolchain']
        self.assertLess(step['run'].index('rustup toolchain install'), step['run'].index('rustup show active-toolchain'))

    def test_native_download_contract(self):
        import dist
        manifest = tomllib.loads(dist.MANIFEST.read_text())['package']['metadata']['binstall']
        self.assertEqual(manifest['disabled-strategies'], ['quick-install'])
        repo = tomllib.loads((dist.ROOT / 'Cargo.toml').read_text())['workspace']['package']['repository']
        for target in dist.TARGETS:
            settings = manifest | manifest['overrides'].get(target, {})
            suffix = {'tgz': '.tar.gz', 'zip': '.zip'}[settings['pkg-fmt']]
            base, filename, binary = dist.names(target)
            self.assertEqual(filename, support.inv.archive_key(dist.version(), target))
            values = {'repo': repo, 'version': dist.version(), 'target': target, 'bin': 'regen',
                      'binary-ext': '.exe' if target == dist.WINDOWS else '', 'archive-suffix': suffix}

            def render(template):
                return re.sub(r'{\s*([\w-]+)\s*}', lambda m: values[m[1]], template)
            self.assertEqual(render(settings['pkg-url']), f'https://github.com/CritX-AI/ReGen/releases/download/v{dist.version()}/' + filename)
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
        self.assertEqual(JOBS['archives']['strategy']['matrix'], {'include': '${{ fromJSON(needs.gate.outputs.platforms) }}'})

    def test_linux_tls_can_name_only_the_required_interpreter(self):
        import dist
        loader = 'ld-linux-x86-64.so.2'
        headers = f'      [Requesting program interpreter: /lib64/{loader}]\n'
        libs = '  NEEDED               libc.so.6\n'
        tls = libs + f'  NEEDED               {loader}\n'
        symbols = '(GLIBC_2.3)  __tls_get_addr\n(GLIBC_2.41)  symbol\n'
        self.assertEqual(dist.linux_abi(headers, libs, symbols), (['libc.so.6'], (2, 41)))
        self.assertEqual(dist.linux_abi(headers, tls, symbols), ([loader, 'libc.so.6'], (2, 41)))
        for header in ('', headers * 2, headers.replace('/lib64/', '/tmp/')):
            with self.assertRaisesRegex(ValueError, 'interpreter'):
                dist.linux_abi(header, tls, symbols)
        for dynamic, table in [(tls + '  NEEDED libextra.so\n', symbols), (tls.replace(loader, '/tmp/' + loader), symbols),
                               (tls.replace('libc.so.6', loader), symbols), (tls, ''),
                               (tls, symbols + '(GLIBC_PRIVATE)  private\n'), (tls, symbols + '(GLIBC_2.42)  newer\n')]:
            with self.assertRaisesRegex(ValueError, 'dependencies'):
                dist.linux_abi(headers, dynamic, table)

    def test_copy_only_image(self):
        import dist
        dockerfile = (dist.ROOT / 'Dockerfile').read_text()
        import image
        self.assertRegex(image.BUILDER, r'^mirror\.gcr\.io/moby/buildkit:v[\d.]+@sha256:[0-9a-f]{64}$')
        self.assertRegex(dockerfile, r'^FROM mirror\.gcr\.io/library/debian:trixie-slim@sha256:[a-f0-9]{64}\n')
        self.assertNotRegex(dockerfile, r'(?im)^\s*RUN\b')


class Reader(unittest.TestCase):
    def test_subset_refuses_what_it_does_not_fully_implement(self):
        for text, reason in [('a: {b: 1}\n', 'flow collections'), ('a:\n  - [1, 2]\n', 'flow collections'),
                             ('a: !tag b\n', 'unsupported scalar'), ('a: &x\n  b: 1\nc:\n  <<: *x\n', 'plain key'),
                             ('a: b\n  c\n', 'multi-line'), ('a: 1\na: 2\n', 'duplicate'), ('---\na: 1\n', 'document'),
                             ('a:\n\tb: 1\n', 'tabs'), ('a: b: c\n', 'plain scalar'), ('"a": 1\n', 'plain key'),
                             ('a:\n  - "uses": x\n', 'quoted keys'), ('a: |-\n  x\n', 'block scalar header'),
                             ('a: >\n  x\n', 'block scalar header'), ('a: |2\n  x\n', 'block scalar header'),
                             ('a: "x\\ty"\n', 'double-quoted'), ('a: 1.5\n', 'readers differ'), ('a: yes\n', 'readers differ'),
                             ('a: 0x10\n', 'readers differ'), ('a: *missing\n', 'alias'), ('a: &x 1\nb: &x 2\n', 'twice')]:
            with self.subTest(text=text), self.assertRaisesRegex(yaml_subset.YamlError, reason):
                yaml_subset.load(text)
        self.assertEqual(yaml_subset.load("on:\n  x:\n    - &s\n      a: 'b'\n    - *s\n    - |\n      l1\n\n      l2\n"),
                         {'on': {'x': [{'a': 'b'}, {'a': 'b'}, 'l1\n\nl2\n']}})


if __name__ == '__main__':
    unittest.main()
