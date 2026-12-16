# Contribution policy

Original ReGen code and documentation use [Apache-2.0](LICENSE). Preserve required notices and the separate grants for third-party material; see [NOTICE](NOTICE) and [license details](docs/license.md).

Report bugs in [GitHub issues](https://github.com/CritX-AI/ReGen/issues), ask questions in [discussions](https://github.com/CritX-AI/ReGen/discussions), and report vulnerabilities privately as [SECURITY.md](SECURITY.md) describes. Pull requests are open; the maintainer decides what goes upstream.

After changing the Quickstart or first-run guide, run `python3 ci/first-use.py` (`py -3 ci/first-use.py` on Windows). It runs the blocks for your system in its native shell and compares the output with the page.

Pull requests run the [native checks](docs/agents/qualification.md#routine-checks-and-release-checks). Review the browser diagnostics separately: a green build can still carry warnings for individual browsers.
