<!-- SPDX-License-Identifier: Apache-2.0 -->
# Qualification and testing

The checks run locally before a commit, in hosted CI, in the release workflow or by hand before release. Select a check for what it covers and the command that runs it.

```regen-diagram
{
  "format": "regen.diagram/1",
  "id": "qualification",
  "title": "How ReGen is checked",
  "description": "Select a check for what it covers and how to run it.",
  "root": "checks",
  "views": [
    {
      "id": "checks",
      "title": "From a change to a release",
      "description": "Before a commit, on push and pull request, in the dispatched release workflow, and by hand. Open a workflow for its steps.",
      "layout": {
        "kind": "architecture",
        "direction": "right"
      },
      "size": "fit",
      "nodes": [
        {
          "id": "local",
          "label": "Before a commit",
          "description": "The installed hook checks the staged tree: formatting, lint sites on Linux x86_64, Python tests, workspace and doc tests, then a default CLI build and smoke test.",
          "technical": "scripts/pre_commit.py"
        },
        {
          "id": "ci",
          "child": "ci",
          "description": "Every push and pull request to main. Select a step to see what runs on each system.",
          "label": "Native suite checks",
          "technical": "Push or pull request"
        },
        {
          "id": "release",
          "child": "release",
          "description": "The dispatched workflow checks the archives, packaged crates and image. Only publish mode publishes them.",
          "label": "Release ReGen"
        },
        {
          "id": "manual",
          "label": "By hand before release",
          "description": "Windows 11 release run, upstream conformance suites, reference engines, process and WebAssembly fixtures, Miri and fuzzing. The transformation example runner and the Chromium reading-options check also run by hand."
        }
      ],
      "edges": [
        {
          "id": "local-ci",
          "from": "local",
          "to": "ci"
        },
        {
          "id": "ci-release",
          "from": "ci",
          "to": "release"
        }
      ]
    },
    {
      "id": "ci",
      "title": "Native suite checks",
      "description": "Every push and pull request to main. Select a step to see what runs on each system.",
      "layout": {
        "kind": "architecture",
        "direction": "down"
      },
      "size": "fit",
      "nodes": [
        {
          "id": "matrix",
          "label": "Native checks",
          "description": "Hosted checks run in a Linux x86_64 container with glibc 2.44, on Windows Server 2025 x64 build 26100 and on macOS 27 on Apple silicon. Before release, a maintainer runs the checks on Windows 11 x64 build 26200 or later, outside the hosted workflow. Each system runs regen-default, regen-minimal, regen-optional-formats, regen-full, First-use examples, regen-node and regen-python.",
          "technical": "Native suite checks",
          "focal": true
        },
        {
          "id": "setup",
          "label": "Runner setup",
          "description": "Reclaim disk from unused Linux host software; Record available disk; Prepare Arch checkout tools; Check macOS image or Check Windows image. The jobs use actions/checkout and astral-sh/setup-uv, then Select native Python, Install catalog Node, Install native Rust tools and Write the Cargo overlay. Remove the optional format build outputs follows the optional suite; Record remaining disk closes the job."
        },
        {
          "id": "policy",
          "label": "Toolchain and dependencies",
          "description": "library-msrv: Build the published libraries and CLI at their minimum Rust versions; Build the packaged forks as roots at their minimum Rust version. Linux also runs Audit locked dependencies and Formatting and recorded lint sites."
        },
        {
          "id": "guide",
          "label": "Guide build",
          "description": "Build and check the guide runs the landing example, checks local links and resources, case citations, required pages and the index. External links are listed, not fetched.",
          "technical": "Build and check the guide"
        },
        {
          "id": "browser",
          "label": "Browser checks",
          "description": "regen-embedded runs Firefox on Linux: command copying, camera controls, assurance outline addresses and toolbar fit. The reading-options case, including no-script appearance, and the standalone coverage explorer checks run by hand.",
          "technical": "regen-embedded"
        }
      ],
      "edges": []
    },
    {
      "id": "release",
      "title": "Release ReGen",
      "description": "The dispatched workflow checks the archives, packaged crates and image. Only publish mode publishes them.",
      "layout": {
        "kind": "architecture",
        "direction": "down"
      },
      "size": "fit",
      "nodes": [
        {
          "id": "rehearse",
          "label": "Build and rehearse",
          "description": "archives: Prepare Linux build tools, Select native Python, Install pinned native tools, Build and install the archive. rehearse: Test release contracts, Install the pinned Rust toolchain, Build from the crate archives. image: Select release assets, Build and check the image. Jobs use actions/checkout and astral-sh/setup-uv for sources and Python, actions/upload-artifact and actions/download-artifact for archives, release assets and the checked image."
        },
        {
          "id": "publish",
          "label": "Publish",
          "description": "publish-assets: Publish the checked release assets. publish-image: Push the checked image, then Log out. publish: Publish missing versions. Publishing uses the same checkout, Python and toolchain steps as rehearsal where needed."
        }
      ],
      "edges": []
    }
  ]
}
```

## Run the checks

From the checkout, with the pinned toolchain the checkout selects:

```sh
cargo test --locked --offline --workspace
cargo test --locked --offline -p regen-cli --test mcp_parity --test skills
python3 scripts/documentation.py --profile guide --output /tmp/regen-guide
```

The first runs the workspace’s non-ignored tests, the second holds commands, tools and skills to one record, the third builds and link-checks this guide.

The upstream suites are pinned, not carried. `python3 scripts/materialize_upstream.py` downloads and verifies them; `python3 scripts/native_ci.py conformance --target TARGET --output NEW_DIR` runs them. Ordinary `cargo test` reports their tests as ignored.

## Next

[Read the assurance case](assurance-case.md): follow a conversion claim to its evidence and gaps.

What 2.0.0 supports, which user paths to check and every check recipe: [Qualification and testing](agents/qualification.md) in the agent track.
