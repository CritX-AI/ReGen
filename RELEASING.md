<!-- SPDX-License-Identifier: Apache-2.0 -->
# Releasing ReGen

The release tool records each step and starts the hosted **Release ReGen** job. Only this job publishes the release, assets, image and crates. Do not start a publishing run yourself.

- A **release round** is the record of one release, including what was sent and what each destination returned.
- The **sheet** lists the proposed writes for the owner's single answer, including their files, checksums, readers and deadline.
- A **child** is one part of a write, such as a named asset or crate.
- A **held step** is a write that the release tool will not send again on its own.
- **Releasing a held step** lets the tool send its remaining parts once, within the original deadline.
- A **reading** checks what a destination actually holds against the sealed files.

Publication writes to three destinations. Deleting a GitHub release or image tag cannot recall downloaded copies. Treat a crates.io upload as permanent: the registry does not replace a version, allows deletion only under narrow conditions, and permits yanking. An interruption does not by itself require a new version. [Read the destinations](#after-an-interrupted-publication) first. Never move a release tag.

## Set once before the first release

The owner configures tag restrictions, dispatch access, image visibility and the credential environment once before the first release. A release round does not change these settings. It checks what it can observe, including an anonymous image pull.

- **Creating release tags.** A tag ruleset for `refs/tags/v*` restricts creation; the owner alone may bypass it.
- **Changing release tags.** A second tag ruleset for `refs/tags/v*` restricts updates and deletions, with no bypass for anyone.
- **Who may dispatch.** Anyone with write access to the repository can dispatch a workflow, so write access is given only to people the owner trusts to dispatch a release. The workflow does not identify who dispatched it.
- **Environment `crates-io`.** Store `CRATES_IO_TOKEN` here and restrict deployments to tags `v*`. Only the crate publishing job receives it. No additional reviewer or account is required.
- **Repository variable `CRATES_IO_OWNER`.** Set it to the crates.io login that owns the crates. Both preflight and the crate publishing job read it.
- **Image visibility.** Make `ghcr.io/critx-ai/regen` public. If the anonymous pull fails after a successful push, correct the visibility and [read the destinations](#after-an-interrupted-publication). The image is already applied; do not dispatch it again.

## Before each release

A pull request into `main` runs `library-msrv`, `x86_64-unknown-linux-gnu`, `x86_64-pc-windows-msvc` and `aarch64-apple-darwin`. A push to a branch such as `2.1` alone does not. Require all four checks on the latest revision in the `main` branch ruleset to block a merge on missing or failing results. The workflow schedules jobs; it cannot enforce a merge rule. Linux also builds Diagram Studio and the inspector extensions. These checks do not replace the native seal or release rehearsal.

- The owner has answered the sheet for this release's version and inventory, including the files, lengths, checksums, destinations, readers and expiry.
- The native macOS checks have passed at the release commit.
- The release commit carries the [frozen measurements](#freeze-the-example-measurements) of its own release executable.

Before any publishing job with write permission starts, the gate checks the tag `refs/tags/v<version>`, its commit, the workflow digest and the deadline. The job checks again immediately before each write to the release, image or registry. The upload of the verified same-run copy has no separate deadline check. Only the crate publishing job receives the registry credential.

## One inventory per version

The first publication creates the destination draft before any other distribution write. Its tag and title are `v<version>`. Its body is the sealed notes, a blank line and `Inventory: sha256:<hex>` with no trailing newline. The job compares all three fields. A later dispatch names that same release by ID. After any publication write, a correction that changes the inventory needs a new version.

## Change the version

The workspace version is the one version of the workspace's crates: `regen --version`, the MCP server and the adapters that write the records take it from there. Change it before the measurement step, which records it.

1. In the workspace `Cargo.toml`, set `version` under `[workspace.package]` and every exact requirement on a crate of this workspace under `[workspace.dependencies]`.
2. Give each fork a version that no release carried with other packaged files. A fork under `vendor/` has its own version, the upstream version with a `-regen.N` suffix, and crates.io publishes a version only once: a version that a release tag carries must, now, have exactly the packaged files that release had, the files `cargo package --list` names and their bytes, apart from the `.cargo_vcs_info.json` and `Cargo.lock` that Cargo writes itself. A tracked file outside the package may change at the same version; a changed packaged file, or a file added to or removed from the package, needs a new version, the suffix raised by one above the highest the fork has had. A version no release carried is new. Forks are matched by package name, so a fork that moved is still compared with its releases. The comparison needs the whole release history offline: a full clone, not a shallow one, with a tag `v<release>` for every release the changelog names below the version (`git fetch --tags origin` provides them). Without it the check refuses. List each fork against every release tag:

```sh
python3 ci/release.py forks <version>
```

Each row names the fork, its version and either `new`, the releases whose packaged files it has, or the releases it differs from. For a fork that differs, change its `version`, every exact requirement on it (in the workspace `Cargo.toml`, `crates/regen-render/Cargo.toml`, `fuzz/Cargo.toml` and the other forks' manifests), its version in `crates/regen-formats/source-provenance/manifest.json` or `crates/regen-render/source-provenance/manifest.json`, the texts that state its version (its own README, changelog or license notice and the fork tables in `docs/agents/crates.md`, `docs/agents/features.md`, `docs/agents/formats.md` and `crates/regen-render/README.md`) and the release named in each fork README's pointer to `source-provenance/`. Then regenerate both patches with the pinned upstream archives (`python3 scripts/materialize_upstream.py --suite crates`, then `regenerate.py` and `regenerate.py --check` in each `source-provenance/` directory). The implementation names in contracts and records, such as `html5ever/0.40.1-regen.1` and `tera/1.20.1-regen.2`, stay in a patch release: they are bound into contract digests and records. `ci/release.py order`, `rehearse` and `seal-crates` run the same comparison and refuse a fork version that a release carried with other packaged files.
3. Let the locks follow, offline:

```sh
cargo update --workspace --offline
cargo update --offline -p <each fork whose version changed>
cargo update --offline --manifest-path fuzz/Cargo.toml -p regen-core -p regen-db -p regen-formats -p regen-render -p <each changed fork in the fuzz lock>
git diff --unified=0 Cargo.lock fuzz/Cargo.lock
```

Every changed line of the two locks is the `version` of a package of this workspace or of a fork; any other change means a dependency moved, and the release waits until that is undone.
4. Update `version` in each `package.manifest.json` under `extensions/` and in `extensions/regen-browser/package.json`. Update the dependency examples in `docs/crates.md` and `extensions/regen-assets/README.md`. In `docs/start.md`, update the output of `regen --version`, the release link, archive directory and image tag. Leave install commands unversioned. Keep earlier versions in historical notes and measurements. Use `git grep -n -F <previous version>` to find remaining references.
5. Write the changelog section for the version.

Commit changes to a file cited by the assurance case together with its updated SHA-256 citation, and run the guide assembly to check the binding.

Run `cargo check --workspace --all-targets --locked --offline` with the updated locks. Follow the [local build checks](docs/agents/qualification.md#build-checks) and check that `regen --version` prints `regen <version>`. The measurement step below updates the 22 records, the build record and the agent index.

For 2.0.x patches only, the [archived comparison procedure](docs/release.md#check-your-local-build) uses `ci/compare-conversions.py`. It requires `regen 2.0.0` on `PATH` and a separate patch executable.

## Prepare the editor extensions

Use the [inspector build instructions](extensions/regen-inspector/README.md) to install the pinned WebAssembly target and `wasm-bindgen` CLI, cache dependencies and build offline. The editor and browser add-ons have independent versions. For 2.1 the release assets are `critx.regen-2.1.2.vsix`, `regen-dev-inspector-chromium-2.1.0.zip` and `regen-dev-inspector-firefox-2.1.0.xpi`.

For a new Firefox version, submit the **unsigned ZIP** as the add-on for self-distribution and the **`-source.zip`** as review material. Keep both out of the release. Save the Mozilla-signed XPI outside the checkout without extracting or repacking it. Verify installation in Firefox, then record the unsigned and signed SHA-256 values in `ci/editor_assets.py` for review. A filename change does not change the signature.

CI checks the unsigned Firefox build against the submitted ZIP. Linux sealing builds the VSIX and Chromium ZIP from the same sources and checks the signed XPI against the submitted payload. Mozilla can reformat the manifest and add its signature files. The reviewed XPI digest still covers every byte. Only the three installable files go into the release inventory and `SHA256SUMS`. There is no separate manual upload to GitHub.

## Freeze the example measurements

The 22 measurement records under `examples/transformations`, their packet `measurement-files.tar.xz`, the build record `measurement-build.json` and the pages that state it name the executable that measured them. Until this step has run, they name a build from before the release commit. Run it once the product sources of the release are final, and make its result the release commit.

1. Build the release executable from the commit whose product sources you release, with the pinned toolchain. Note that commit's full ID and the numeric version `rustc --version` reports. The examples need the `reqif`, `rst`, `sysml`, `csv`, `xml` and `html-convert` features; the full build has them. Build the default CLI as well (`cargo build --locked --release -p regen-cli --bin regen`): it writes the agent index.
2. From the repository root, with absolute paths to both executables and a new directory for the guide:

```sh
REGEN=/absolute/path/to/the/release/regen
BUILD_COMMIT=<full commit ID of that build>
BUILD_RUST_VERSION=<numeric rustc version of that build, for example 1.100.1>
GUIDE=/absolute/path/to/a/new/directory
python3 -B examples/transformations/measurements.py --binary "$REGEN" --commit "$BUILD_COMMIT" --rust-version "$BUILD_RUST_VERSION"
python3 -B scripts/agent_index.py write --regen "$PWD/target/release/regen"
python3 -B scripts/agent_index.py check --regen "$PWD/target/release/regen"
python3 -B examples/transformations/measurements.py --verify
python3 -B scripts/documentation.py --profile guide --output "$GUIDE"
python3 -B scripts/check_guide_pages.py "$GUIDE"
```

The first command measures all 22 examples again and replaces the records, the packet, the showcase files, the build record, the pages that state it and the two assurance case citations it changes. The two `agent_index.py` commands rewrite and check both index files. `measurements.py --verify` checks that the records are exactly the ones the producers write, that every packet member has the length and SHA-256 its record names, and that the pages state the build record. The guide build refuses an assurance case whose citations do not match the cited files, and `check_guide_pages.py` checks the built pages.
3. Commit the result. It changes example data and pages, not product sources; the build record names the commit the executable was built from. This commit is the release commit.

## Prepare the sealed files

Use the same clean checkout and full commit ID on each owner's machine, with full release tag history. Run from the checkout root. Use a new collection directory **outside** the checkout. Each platform writes its archive, a single-file `SHA256SUMS` and a `commit` receipt in its target subdirectory. These commands do not use Actions or write to a registry.

| Machine | Prerequisites | Command |
| --- | --- | --- |
| Windows 11 x64 | Git, Python 3.14, pinned Rust 1.100.1, MSVC and Windows SDK, cargo-binstall 1.28.0 | `py -3.14 -B ci/dist.py seal --target x86_64-pc-windows-msvc --commit <sha> --output C:\seal` |
| macOS 27 arm64 | Git, Python 3.14, pinned Rust, Xcode with SDK, cargo-binstall | `python3 -B ci/dist.py seal --target aarch64-apple-darwin --commit <sha> --output /work/seal` |
| Linux x86-64 | Git, Python 3.14, pinned Rust, native build tools, binutils, cargo-binstall, Docker with Buildx and OCI image store | `python3 -B ci/dist.py seal --target x86_64-unknown-linux-gnu --commit <sha> --output /work/seal --signed-xpi /work/regen-dev-inspector-firefox-2.1.0.xpi` |

The archive builder needs the workspace dependencies cached for a locked, offline Cargo build. Each platform unpacks, exercises and installs its archive over loopback. Collect the Windows and macOS target directories before running the Linux command. Linux checks all three receipts, combines their checksums and checks the Linux executable in a single-manifest OCI layout. Docker needs the pinned base and builder images.

Cache the `linux/amd64` image named by `FROM` in `Dockerfile` before sealing. Linux sealing, rehearsal and comparison builds use `ci/dist.py` to read `/usr/lib/x86_64-linux-gnu/libm.so.6` from that image as `libm.so` in a temporary directory. `cargo rustc` links the full CLI with `-- -L native=DIR`. This keeps the PNG renderer compatible with the runtime math library. Sealing never pulls the base for this step. Hosted builds pass `--pull-base` to fetch it if absent. For an archive-only check on Linux, run `python3 -B ci/dist.py build --target x86_64-unknown-linux-gnu --output dist` and then `python3 -B ci/dist.py install --target x86_64-unknown-linux-gnu --output dist`. These commands do not produce a seal.

To run just the Linux crate step from the same commit, use a new directory outside the full seal's collection:

```sh
python3 -B ci/release.py seal-crates <version> /work/crate-check
```

Only the fetch phase of crate sealing reads the public registry. It runs `cargo fetch --locked` for the workspace, reads the previous release's crate versions with `cargo info --registry crates-io`, and fetches the published packaged locks for separately rooted forks that need rebuilding. The output's `evidence/receipt.json` records each Cargo command, its working directory, effective configuration and exit status. Cargo uses private cache, target and build directories under `evidence/`. Packaging and installation then run offline. Nothing is uploaded.

To repeat the crate step without a network read, add `--offline-from /work/crate-check` and use a **new output directory**. The new receipt identifies the earlier fetch by digest; a replay is not a new observation of crates.io.

`sealed/` holds the three platform archives, three editor and browser packages, combined sums, `regen-<version>-image.oci.tar`, the final `.crate` files and `inventory.json`. Scan and retain these exact files before the owner's decision. To declare a required rebuild, run `python3 -B ci/release.py inventory /work/seal/sealed --commit <sha> --version <version> --reproducible <archive-key>` before freezing the digest; repeat the flag for each required key. Omitted fork versions need matching index and downloaded archive evidence. Account for all 19 publishable packages: ten workspace crates and nine parser and template forks. Exclude the allocation test crate, the site-image provider and its two private image forks.

## What the hosted checks share

The release push goes to `main`, which starts all four required jobs. For separate testing of `maint/2.0`, push the checked commit to a branch such as `ci/all/2.0.1`; `maint/2.0` itself does not trigger those jobs. Put creation and deletion of that branch on the same sheet. The commit pushed must already suppress unjudged file uploads; the sheet states what its run uploads. Check the push event, workflow digest, commit and successful MSRV, Linux, Windows and macOS jobs before tagging. A skipped job is not a pass. Hosted Windows Server does not replace Windows 11. Dispatch a rehearsal at the checked `ci/all/` branch. It neither needs nor creates the version tag.

| Files | Who receives them |
| --- | --- |
| Native CI starter measurements, browser TAP and preview PNGs | Stay on their runner. The checks, job results and logs remain. |
| Rehearsal archives, per-platform sums, crate archives, release assets, checked image and assembled bundle | No Actions artifact. There is no cross-platform rehearsal bundle to download. |
| Rebuilt archives and crates | Compared on their producing runner against `sealed`; only results and digests leave the runner. A missing or unequal required rebuild stops every distribution writer. |
| `sealed` in a publishing run | Only `inventory.json` and every file key it names, after complete verification. The dispatch sheet must name these files and the Actions audience: signed-in readers with repository read access, including readers of a public repository. Retention: one day. The bundle job records the run and artifact IDs. |

For diagnosis, use the failed job's SHA, platform, command, status and log, then reproduce that check on the owner's machine at the same commit to retain files or inspect screenshots. A run conclusion or log marker is not a publication receipt.

## How publication proceeds

The round creates an unpublished transfer draft, uploads the named inventory and files, and reads them back by ID. This is separate from the destination release. After settlement, when no run needs the transfer, the round deletes only that bound transfer ID and verifies absence. Transfer creation, each upload and cleanup are on the sheet; do not perform them by hand.

Both dispatch modes bind `version`, `mode`, `correlation`, `commit` and `workflow_sha256`. The API `ref` names the `ci/all/` branch for rehearsal or the version tag for publication. Publication also binds `inventory_sha256`, the UTC deadline `expires`, `bundle` (transfer release ID/inventory asset ID), `draft`, `children` and `rebuild`. The last two lists are comma-separated; `rebuild` may be empty. `draft` is empty exactly when `release-draft` is selected. The title ends with `correlation`, not the run number.

The read-only gate checks the dispatch identity. The bundle job reads the entire transfer, even for one child. Its token needs contents write scope to read unpublished releases. More than one destination release at the tag, different fields, incomplete or unexpected assets, or different bytes stop distribution. Preflight reads image and crate destinations; publishing jobs use only the verified files. Child order is `release-draft`, `asset:<file>` for the platform and extension files in inventory order, then `asset:SHA256SUMS`, `release-publish`, `image`, then `crate:<name>@<version>` in provider order. A request admitted before expiry may finish later.

## Why crates remain held

Do not start a release round that includes crates while `CRATES_HELD` is true. Do not omit crates to complete a release. Lift the hold only in a reviewed commit citing the receipt of a **complete native seal at its parent commit**, with archives installed on all three platforms. Start the release at that reviewed commit or later. A hosted rehearsal tests installation but cannot supply this receipt. Only a publishing run compares requested rebuilds with the sealed files.

The complete seal's `receipt.json` binds the inventory and the Linux crate receipt by SHA-256. Check these five items in the crate receipt:

1. The installed `regen-cli` used its packaged lock, a new installation directory and the sealed overlay offline; the installed executable reported the release version.
2. Each upstream dependency has a public index line and downloaded archive, with the line digest and the archive checksum checked against its lock.
3. There is one freshly prepared crates.io index and archive cache.
4. Every sealed crate has a comparison of its packaged dependency, feature and version fields against the already published crate and its public index entry, with differences listed for review.
5. Pinned Cargo produced the final workspace archives in one `cargo package --workspace` invocation, excluding unpublished members. With crates.io replaced by the local registry, Cargo cannot see interdependent members of its own batch. The sealer stages the providers in dependency order and requires each staged archive to be byte-identical by SHA-256 to its final workspace archive. Separately rooted forks use the local registry.

An incomplete receipt, an unavailable comparison version or the crate step alone does not lift the hold.

## After an interrupted publication

Read the destinations without writing. Use the retained inventory and files, `gh` with draft read access, and `skopeo`:

```sh
python3 -B ci/release.py settle /work/seal/sealed/inventory.json --release <destination-id>
```

Omit `--release` if creation had no reply. Check the release binding and each child’s verdict. `applied` means the destination holds the sealed bytes; `open` means they are absent. `held` means the reading could not establish either state, for example because two releases share the tag, the bytes differ or the destination is unreadable.

Absence alone does not authorize another send. The release round accounts for earlier attempts, including lost replies. Only after the owner releases the held step and a new reading confirms what is missing may the tool send the remaining parts, at the same commit, workflow, inventory and deadline. Do not re-run jobs, extend the deadline, dispatch by hand or delete a stray draft.

Final verification reads every destination again. At the real provider, record whether the dispatched annotated tag peels to the bound commit and how its SHA appears in the run context. Check draft-token access, create/upload/readback, registry permissions and rate limits, the tag-only environment, clean locked install, archive execution on all three systems and anonymous image pull and run. Stand-ins establish none of these provider or client observations.
