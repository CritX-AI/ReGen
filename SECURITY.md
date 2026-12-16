# Security policy

Security fixes target the latest stable release of ReGen. Run it on a host you control. It is not a general sandbox for hostile input.

## Runtime trust boundaries

- Pure operations consume explicit declarations and bytes. Filesystem stores and installation require a stable, authorized root without malicious concurrent writers; path/symlink checks do not establish race-free OS custody. If a write cannot be confirmed, report what was written and what could be read back. See [baseline recovery limits](docs/agents/installation.md).
- In-process providers are trusted code, not a security boundary. Explicit native process registration and platform backends have different confinement and memory-control guarantees; unsupported policies must remain unavailable. See [executable adapters](docs/agents/adapters.md).
- Templates and generated pages can contain active content. HTML escaping, minification, output equality and typed comparison are not interchangeable with sanitization or security proof. The separately derived inert renderer has its own loss and admission boundaries.
- ReGen makes no security claim for third-party engines it starts, and a passing smoke run does not cover every input.

## Relevant security reports

Report reproducible **unexpected file access or overwrite, unintended code execution, escaping failures in supported HTML contexts, editor-open requests escaping their site, or release/artifact-integrity bypasses**.

Authored active content, explicitly registered trusted code, a compromised host and hostile concurrent source mutation are outside the corresponding documented trust assumptions. Report violations of a claimed confinement, admission, custody or authorization boundary with an exact source revision and reproduction.

## Version scope and reporting

[Report a vulnerability privately on GitHub](https://github.com/CritX-AI/ReGen/security/advisories/new). Do not disclose vulnerabilities in public issues or pull requests.

Include the ReGen version, OS/architecture, what went wrong, its impact and a minimal shareable reproduction. Keep credentials, personal paths and exploit details out of public discussions.

## Exact pins

The [Rust](https://www.rust-lang.org/) toolchain is pinned to **1.100.1**. `Cargo.lock` records the dependency graph and checksums. Explicit `regen-vendor-*` fork packages retain upstream archives, licenses and reconstruction provenance; they are not unmodified upstream packages.

Pins prevent surprise upgrades, not malicious dependencies.

A checksum detects changed bytes; it is not a signature.

[Build checks](docs/agents/qualification.md#build-checks) describes how to check your local executable.
