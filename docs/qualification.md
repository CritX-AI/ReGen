<!-- SPDX-License-Identifier: Apache-2.0 -->
# Qualification and testing

A JSON configuration can survive a round trip through TOML even if the converter put a value under the wrong key. Check the installed TOML against what your application expects before you check the way back.

Choose a [user path](#supported-user-paths) and [run the checks](#run-the-checks) on your build of ReGen 2.1. To see which results are already available and which questions remain open, [read the assurance case](#read-the-assurance-case). To write your own, see [Building assurance cases](assurance-cases.md).

## Supported user paths

The default CLI [smoke test](agents/qualification.md#build-checks) exercises these paths. Each needs a separate check in the application that consumes the result.

| Path | What the smoke test checks | What to check next |
| --- | --- | --- |
| Starter site or report | `init` and `run` produce `public/index.html`. A malformed edit leaves the previous output unchanged. After repair, `preview` starts and installs one build. | Open the preview, follow local links and edit a shared template. Check that the last good page stays available after an error and updates after repair. |
| JSON through TOML and back | `roundtrip` reconstructs `9007199254740993` and `false` under `json-values`. A second input containing `null` must fail without replacing the result. | Check the TOML keys, types and values in the receiving application. If you also need the original JSON spelling, compare the reconstructed bytes. |

For a new build, record the executable, features, platform, inputs and comparison you used. See [instructions for both paths](agents/qualification.md#supported-user-paths).

## Run the checks

From the checkout with its pinned Rust 1.100.1 toolchain, a native linker and the locked dependencies available offline, build and exercise the default CLI:

```sh
cargo build --release --locked --offline -p regen-cli
python3 scripts/native_ci.py smoke --profile default --binary target/release/regen
```

On Windows, use `target/release/regen.exe`. For a change to the command, MCP tool or skill contracts, use the first command below. The second runs the non-ignored workspace tests.

```sh
cargo test --locked --offline -p regen-cli --test mcp_parity --test skills
cargo test --locked --offline --workspace
```

### Choose additional checks

The checkout pins the upstream suites but does not include them. `python3 scripts/materialize_upstream.py` downloads and verifies them; `python3 scripts/native_ci.py conformance --target TARGET --output NEW_DIR` runs them. Ordinary `cargo test` reports their tests as ignored.

For a guide change, [check the rendered pages and citations](#check-it-yourself). The [hosted workflow](../.github/workflows/ci.yml) selects native suites on Linux, Windows Server and macOS. Linux also checks the guide, the transformation examples and the reader in Firefox and Chromium. The [release checks](agents/qualification.md#release-checks) distinguish those jobs from archive and image checks, reference engines and native Windows 11 runs.

## Included without full qualification

The [22 measurements](../examples/transformations/README.md#measurement-files) come from a [Linux development build](../examples/transformations/measurement-build.json) that reported version `2.1.0`. They supersede the incomplete 2.0.0 measurement set. Each result applies to its input, mapping and executable.

A test source or workflow specifies a check. Only a run record tells you which build ran it and how it ended. Neither the development measurements nor the [earlier platform runs](agents/qualification.md#current-status) establish results for the 2.1 release.

[Earlier development builds](evidence/2.0.0-commands.json) passed 108 of 108 Linux examples and seven native suites per system. At the 2.0.0 tag, [three hosted test jobs and one build-only job](evidence/2.0.0-hosted.json) succeeded. The 2.1 release checks for [documented commands](#doc-diagram-1-view-argument-G22-node-G25) and [hosted and native platforms](#doc-diagram-1-view-argument-G22-node-G26) remain open.

Check the [feature sets](features.md), [format profiles](formats.md) and [deferred checks](agents/qualification.md#deferred-qualification) before extending a result to other inputs. The [Changelog](../CHANGELOG.md) lists the changes since 2.0.0.

## Read the assurance case

**Open claim:** For the selected fixtures, ReGen 2.1 installs a complete artifact with the values, links or behavior the profile specifies. A refusal before installation leaves the previous output intact.

Start with the question you need to answer:

- **What should survive conversion?** [Sn3](#doc-diagram-1-view-argument-G2-node-Sn3) gives [expected JSON-to-TOML counts](../examples/transformations/expected/measure-json-to-toml.json), not a run result. [G3](#doc-diagram-1-view-argument-G3-node-G3) asks whether the installed model preserves the selected fields and connects each verification to the right requirement.
- **What if the last row is invalid?** [G31](#doc-diagram-1-view-argument-G31-node-G31) covers streaming. The CSV and JSON Lines tests require a late refusal to leave an existing destination unchanged and a new one absent.
- **What reaches the reader?** [G30](#doc-diagram-1-view-argument-G30-node-G30) covers one-way rendering, including editable figures, guide shells, browser models and derived assets.
- **What can I inspect later?** [G32](#doc-diagram-1-view-argument-G32-node-G32) separates the installed product from optional records. At `none` the product stands alone. `summary` gives counts and fingerprints. `complete` retains individual dispositions and origins where the operation tracks them. An independent comparison also needs a specified relation and an oracle.

Choose **Open challenge** in **Case key** for unresolved objections or **Diagram** to inspect the relations.

```regen-diagram
{
  "format": "regen.diagram/1",
  "id": "regen",
  "title": "ReGen 2.1 assurance case",
  "description": "ReGen 2.1: conversion fidelity, delivered pages, optional records and installation.",
  "root": "argument-G1",
  "views": [
    {
      "id": "argument-G1",
      "title": "ReGen 2.1 assurance case",
      "description": "For the selected fixtures, ReGen 2.1 installs a complete artifact with the values, links or behavior the profile specifies. A refusal before installation leaves the previous output intact.",
      "size": "fit",
      "layout": {
        "kind": "assurance_case"
      },
      "nodes": [
        {
          "id": "G1",
          "label": "ReGen delivers the requested artifact under the selected profile",
          "description": "For the selected fixtures, ReGen 2.1 installs a complete artifact with the values, links or behavior the profile specifies. A refusal before installation leaves the previous output intact.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "For the selected fixtures, ReGen 2.1 installs a complete artifact with the values, links or behavior the profile specifies. A refusal before installation leaves the previous output intact.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          },
          "child": "tested-environments",
          "focal": true
        },
        {
          "id": "S1",
          "label": "Check the product before interpreting its records",
          "description": "Match the checked product to the installation for the same build, inputs and settings.",
          "technical": "",
          "data": {
            "kind": "strategy",
            "statement": "Compare converted values and declared losses with the forward relation. Open rendered files in their readers. For the same build, inputs and settings, check the installed bytes, interface agreement, refusals and recovery.",
            "status": "challenged",
            "undeveloped": false,
            "uninstantiated": false
          },
          "child": "argument-S1"
        },
        {
          "id": "G2",
          "label": "Conversions preserve the values named by the relation",
          "description": "Check the selected values, positions and source units against the declared relation. A round trip requires a supported inverse; a forward mapping can exclude values under an explicit policy.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "Check the selected values, positions and source units against the declared relation. A round trip requires a supported inverse; a forward mapping can exclude values under an explicit policy.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          },
          "child": "argument-G2"
        },
        {
          "id": "G3",
          "label": "The model preserves selected fields and verification targets",
          "description": "Under the selected mapping, the installed model preserves requirement IDs, text, scope and status. Each verification targets the requirement specified in the source.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "Under the selected mapping, the installed model preserves requirement IDs, text, scope and status. Each verification targets the requirement specified in the source.",
            "status": "challenged",
            "undeveloped": false,
            "uninstantiated": false
          },
          "child": "argument-G3"
        },
        {
          "id": "G4",
          "label": "A build delivers checked pages, assets and figures",
          "description": "Check generated pages, exact copies, derived assets and figures at the output boundary. For incremental builds compare the result with a clean build on the same inputs.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "Check generated pages, exact copies, derived assets and figures at the output boundary. For incremental builds compare the result with a clean build on the same inputs.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          },
          "child": "argument-G4"
        },
        {
          "id": "G5",
          "label": "The renderer draws GSN notation and routes the test cases",
          "description": "The renderer draws GSN's core and dialectic notation, Away Goal and Module. The assurance-case examples in the layout tests use orthogonal routes within the bend budget.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "The renderer draws GSN's core and dialectic notation, Away Goal and Module. The assurance-case examples in the layout tests use orthogonal routes within the bend budget.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          },
          "child": "argument-G5"
        },
        {
          "id": "G6",
          "label": "Interfaces agree on the selected operations",
          "description": "Compare CLI and MCP records for matching inputs. Check file-backed commands separately, including late failures on streamed input and a local offline run.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "CLI and MCP agree on records and refusals for matching operations, inputs and views. The CLI installs no prefix after a bad final CSV or JSON Lines row. Check the offline example separately.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          },
          "child": "argument-G6"
        },
        {
          "id": "G22",
          "label": "Installation and record selection preserve the requested product",
          "description": "Check what reaches the output directory after success or refusal, then compare the selected records with their inputs and products. Keep platform observations separate.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "Check what reaches the output directory after success or refusal, then compare the selected records with their inputs and products. Keep platform observations separate.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          },
          "child": "argument-G22"
        },
        {
          "id": "C1",
          "label": "Platform records belong to the builds that produced them",
          "description": "ReGen 2.1 pins Rust 1.100.1. Sn8 records one measurement on a Linux development build. The 2.0.0 hosted tests used Rust 1.100.0 on Linux x86_64 with glibc 2.44, Windows Server 2025 x64 build 26100 and macOS 27.0.1 on Apple silicon. The Windows 11 suites ran before that tag.",
          "technical": "",
          "data": {
            "kind": "context",
            "statement": "ReGen 2.1 pins Rust 1.100.1. Sn8 records one measurement on a Linux development build. The 2.0.0 hosted tests used Rust 1.100.0 on Linux x86_64 with glibc 2.44, Windows Server 2025 x64 build 26100 and macOS 27.0.1 on Apple silicon. The Windows 11 suites ran before that tag.",
            "status": "supported",
            "uninstantiated": false
          }
        },
        {
          "id": "C2",
          "label": "Distinguish test designs from observed runs",
          "description": "A cited test identifies the inputs, comparison and refusal behavior to exercise. Only an execution record identifies the build, platform and actual result. The guide checks citation paths and digests.",
          "technical": "",
          "data": {
            "kind": "context",
            "statement": "A cited test identifies the inputs, comparison and refusal behavior to exercise. Only an execution record identifies the build, platform and actual result. The guide checks citation paths and digests.",
            "status": "supported",
            "uninstantiated": false
          }
        },
        {
          "id": "A1",
          "label": "The tests' fixtures represent the inputs a goal covers.",
          "description": "The claims extend only to inputs used in the fixtures.",
          "technical": "",
          "data": {
            "kind": "assumption",
            "statement": "The claims extend only to inputs used in the fixtures.",
            "status": "supported",
            "uninstantiated": false
          }
        },
        {
          "id": "J1",
          "label": "Each goal names the result its evidence addresses",
          "description": "Conversion fixtures and counts address preservation; a trace joins the steps of a JSON and TOML chain. Build and installation tests address the files written or kept. Diagram tests check GSN notation and example layouts. Interface tests compare CLI and MCP records for the same inputs.",
          "technical": "",
          "data": {
            "kind": "justification",
            "statement": "Conversion fixtures and counts address preservation; a trace joins the steps of a JSON and TOML chain. Build and installation tests address the files written or kept. Diagram tests check GSN notation and example layouts. Interface tests compare CLI and MCP records for the same inputs.",
            "status": "supported",
            "uninstantiated": false
          }
        }
      ],
      "edges": [
        {
          "id": "L-G1-S1",
          "from": "G1",
          "to": "S1",
          "relation": "supported_by"
        },
        {
          "id": "L-S1-G2",
          "from": "S1",
          "to": "G2",
          "relation": "supported_by"
        },
        {
          "id": "L-S1-G3",
          "from": "S1",
          "to": "G3",
          "relation": "supported_by"
        },
        {
          "id": "L-S1-G4",
          "from": "S1",
          "to": "G4",
          "relation": "supported_by"
        },
        {
          "id": "L-S1-G5",
          "from": "S1",
          "to": "G5",
          "relation": "supported_by"
        },
        {
          "id": "L-S1-G6",
          "from": "S1",
          "to": "G6",
          "relation": "supported_by"
        },
        {
          "id": "L-S1-G22",
          "from": "S1",
          "to": "G22",
          "relation": "supported_by"
        },
        {
          "id": "L-G1-C1",
          "from": "G1",
          "to": "C1",
          "relation": "in_context_of"
        },
        {
          "id": "L-G1-C2",
          "from": "G1",
          "to": "C2",
          "relation": "in_context_of"
        },
        {
          "id": "L-G1-A1",
          "from": "G1",
          "to": "A1",
          "relation": "in_context_of"
        },
        {
          "id": "L-S1-J1",
          "from": "S1",
          "to": "J1",
          "relation": "in_context_of"
        }
      ],
      "notes": [
        "Open G1 for the tested environments and the assumptions that G1, G2 and G3 share.",
        "Open S1 to compare the measured file with the installed conversion."
      ]
    },
    {
      "id": "argument-S1",
      "title": "Check the installed conversion",
      "description": "Does the installed TOML have the right values under the right keys, and is it the file the measurement describes?",
      "size": "fit",
      "layout": {
        "kind": "assurance_case"
      },
      "nodes": [
        {
          "id": "S1",
          "label": "Check the product before interpreting its records",
          "description": "Match the checked product to the installation for the same build, inputs and settings.",
          "technical": "",
          "data": {
            "kind": "strategy",
            "statement": "Compare converted values and declared losses with the forward relation. Open rendered files in their readers. For the same build, inputs and settings, check the installed bytes, interface agreement, refusals and recovery.",
            "status": "challenged",
            "undeveloped": false,
            "uninstantiated": false
          },
          "focal": true
        },
        {
          "id": "CG6",
          "label": "The measured file may differ from the installed product",
          "description": "A complete measurement keeps the converted file inside its ZIP.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "A correct measurement and a successful installation can refer to different bytes. Compare the ZIP's forward output with the file installed by convert for the same executable, input, mapping and loss policy.",
            "status": "planned",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "G2",
          "label": "Conversions preserve the values named by the relation",
          "description": "Check the selected values, positions and source units against the declared relation. A round trip requires a supported inverse; a forward mapping can exclude values under an explicit policy.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "Check the selected values, positions and source units against the declared relation. A round trip requires a supported inverse; a forward mapping can exclude values under an explicit policy.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          },
          "child": "argument-G2"
        },
        {
          "id": "S2",
          "label": "Check conversion fixtures, measurements and an element trace",
          "description": "Check the forward result separately from the round trip.",
          "technical": "",
          "data": {
            "kind": "strategy",
            "statement": "Compare the installed TOML by key, type and value with the JSON fixture before inversion. Check the expected measurements and follow one element through the chain.",
            "status": "challenged",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "CG4",
          "label": "An inverse can undo a forward error",
          "description": "The JSON fixture assigns an integer to number and the string Delta to name.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "Sn3 gives expectations, not a run. Swapping the values of number and name can keep every key and reverse cleanly, yet only four of six names and values match. Compare the installed TOML by key, type and value before inversion.",
            "status": "planned",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "GForward",
          "label": "Check the TOML by key before inversion",
          "description": "Read the installed file independently of the converter and its inverse.",
          "technical": "observed",
          "data": {
            "kind": "goal",
            "statement": "At the 2.1 release commit, read the installed TOML independently. The JSON fixture requires the integer 9007199254740993 at number, false at enabled and the string Delta at name. Compare the file with the measured forward output.",
            "status": "not_run",
            "undeveloped": true,
            "uninstantiated": false
          }
        }
      ],
      "edges": [
        {
          "id": "L-CG6-S1",
          "from": "CG6",
          "to": "S1",
          "relation": "challenges"
        },
        {
          "id": "L-S1-G2",
          "from": "S1",
          "to": "G2",
          "relation": "supported_by"
        },
        {
          "id": "L-G2-S2",
          "from": "G2",
          "to": "S2",
          "relation": "supported_by"
        },
        {
          "id": "L-CG4-S2",
          "from": "CG4",
          "to": "S2",
          "relation": "challenges"
        },
        {
          "id": "L-S2-GForward",
          "from": "S2",
          "to": "GForward",
          "relation": "supported_by"
        }
      ],
      "notes": [
        "Open G2 for Sn3 and the conversion fixtures."
      ]
    },
    {
      "id": "tested-environments",
      "title": "Test environments and assumptions of use",
      "description": "Which checks CI configures and what G1, G2 and G3 assume about inputs and outputs.",
      "size": "fit",
      "layout": {
        "kind": "assurance_case"
      },
      "nodes": [
        {
          "id": "A3",
          "label": "The selected profile defines the comparison",
          "description": "Check the receiving application separately.",
          "data": {
            "kind": "assumption",
            "statement": "The selected profile defines the comparison for each fixture. Another application can interpret the same file differently.",
            "status": "supported",
            "uninstantiated": false
          }
        },
        {
          "id": "A4",
          "label": "The operator selects the rules and code",
          "description": "Trust in authored content is separate from the limits on input data and the inert rendering check in G16.",
          "data": {
            "kind": "assumption",
            "statement": "The operator controls the host and selects the profiles, mappings, loss rules, templates, providers and adapters. Input data remain subject to limits and cannot authorize code execution.",
            "status": "supported",
            "uninstantiated": false
          }
        },
        {
          "id": "G28",
          "label": "CI suites shared across systems and their exceptions",
          "description": "The workflow configures the default, minimal, optional-format, full CLI, first-use, Node and Python suites on Linux x86_64, Windows Server 2025 x64 and macOS 27 on Apple silicon. Linux alone builds at the minimum Rust version, audits dependencies, checks formatting and lint sites, builds and checks the guide, tests the reader in Firefox and Chromium, checks exact-case output, and runs all twelve transformation groups with measurement-file verification.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "The workflow configures the default, minimal, optional-format, full CLI, first-use, Node and Python suites on all three hosted systems. Linux alone builds at the minimum Rust version, audits dependencies, checks formatting and lint sites, builds and checks the guide, tests the reader in Firefox and Chromium, checks exact-case output, and runs all twelve transformation groups with measurement-file verification. Windows omits the offline installation test (G6, G21), unchanged-rebuild reuse tests (G17), API-cache tests (G27) and asset-source custody tests. The separate Windows 11 checks are not part of this workflow. Sn24 records the hosted jobs at 2.0.0. G26 calls for new results at the 2.1 release commit.",
            "status": "supported",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "Sn21",
          "label": "CI jobs, shared suite steps and system conditions",
          "description": "CI jobs, shared suite steps and system conditions",
          "technical": "ci.yml: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "CI jobs, shared suite steps and system conditions",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": ".github/workflows/ci.yml",
              "sha256": "4351547715c59dbaeb8a603a73510c72b71f9e442bdf1e4438d4298f2304b4a7",
              "kind": "design",
              "class": "design_record"
            }
          }
        },
        {
          "id": "G2",
          "label": "Conversions preserve the values named by the relation",
          "description": "Check the selected values, positions and source units against the declared relation. A round trip requires a supported inverse; a forward mapping can exclude values under an explicit policy.",
          "data": {
            "kind": "goal",
            "status": "in_progress",
            "statement": "Check the selected values, positions and source units against the declared relation. A round trip requires a supported inverse; a forward mapping can exclude values under an explicit policy."
          },
          "child": "argument-G2"
        },
        {
          "id": "G3",
          "label": "The model preserves selected fields and verification targets",
          "description": "Under the selected mapping, the installed model preserves requirement IDs, text, scope and status. Each verification targets the requirement specified in the source.",
          "data": {
            "kind": "goal",
            "status": "challenged",
            "statement": "Under the selected mapping, the installed model preserves requirement IDs, text, scope and status. Each verification targets the requirement specified in the source."
          },
          "child": "argument-G3"
        },
        {
          "id": "G1",
          "label": "ReGen delivers the requested artifact under the selected profile",
          "description": "For the selected fixtures, ReGen 2.1 installs a complete artifact with the values, links or behavior the profile specifies. A refusal before installation leaves the previous output intact.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "For the selected fixtures, ReGen 2.1 installs a complete artifact with the values, links or behavior the profile specifies. A refusal before installation leaves the previous output intact.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          },
          "focal": true
        }
      ],
      "edges": [
        {
          "id": "L-G1-A3",
          "from": "G1",
          "to": "A3",
          "relation": "in_context_of"
        },
        {
          "id": "L-G1-A4",
          "from": "G1",
          "to": "A4",
          "relation": "in_context_of"
        },
        {
          "id": "L-G2-A3",
          "from": "G2",
          "to": "A3",
          "relation": "in_context_of"
        },
        {
          "id": "L-G2-A4",
          "from": "G2",
          "to": "A4",
          "relation": "in_context_of"
        },
        {
          "id": "L-G3-A3",
          "from": "G3",
          "to": "A3",
          "relation": "in_context_of"
        },
        {
          "id": "L-G3-A4",
          "from": "G3",
          "to": "A4",
          "relation": "in_context_of"
        },
        {
          "id": "L-G1-G28",
          "from": "G1",
          "to": "G28",
          "relation": "supported_by"
        },
        {
          "id": "L-G28-Sn21",
          "from": "G28",
          "to": "Sn21",
          "relation": "supported_by"
        }
      ],
      "notes": [
        "[.github/workflows/ci.yml](../assets/source/.github/workflows/ci.yml.txt)"
      ]
    },
    {
      "id": "argument-G2",
      "title": "Conversions preserve the values named by the relation",
      "description": "Check the selected values, positions and source units against the declared relation. A round trip requires a supported inverse; a forward mapping can exclude values under an explicit policy.",
      "size": "fit",
      "layout": {
        "kind": "assurance_case"
      },
      "nodes": [
        {
          "id": "G2",
          "label": "Conversions preserve the values named by the relation",
          "description": "Check the selected values, positions and source units against the declared relation. A round trip requires a supported inverse; a forward mapping can exclude values under an explicit policy.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "Check the selected values, positions and source units against the declared relation. A round trip requires a supported inverse; a forward mapping can exclude values under an explicit policy.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          },
          "focal": true
        },
        {
          "id": "S2",
          "label": "Check conversion fixtures, measurements and an element trace",
          "description": "Check the forward result separately from the round trip.",
          "technical": "",
          "data": {
            "kind": "strategy",
            "statement": "Compare the installed TOML by key, type and value with the JSON fixture before inversion. Check the expected measurements and follow one element through the chain.",
            "status": "challenged",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "G7",
          "label": "The tested JSON numbers keep their spelling",
          "description": "The JSON reader and writer preserve the tested number spellings. The reader distinguishes missing fields, null, false, zero and the empty string.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "The JSON reader and writer preserve the tested number spellings. The reader distinguishes missing fields, null, false, zero and the empty string.",
            "status": "supported",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "G8",
          "label": "JSON normalization and conversion through TOML preserve the fixture values",
          "description": "A compatible JSON fixture returns with the same values through TOML. That does not establish forward correctness: the inverse can undo the same mistake.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "JSON normalization preserves the fixture values in the installed file. A compatible fixture returns with the same values through TOML. That round trip is not a test of forward correctness: the inverse can undo the same mistake.",
            "status": "supported",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "G9",
          "label": "JSON-to-TOML counts are specified; landing counts are tested",
          "description": "The JSON-to-TOML example lists expected counts. For a different input, the landing example, the measurement tests reproduce counts derived by a separate script.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "The JSON-to-TOML example lists expected counts. For a different input, the landing example, the measurement tests reproduce counts derived by a separate script.",
            "status": "supported",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "G13",
          "label": "One trace joins the steps of the JSON and TOML example",
          "description": "One element trace covers JSON normalization, conversion to TOML and conversion back to JSON in the example chain.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "One element trace covers JSON normalization, conversion to TOML and conversion back to JSON in the example chain.",
            "status": "supported",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "G10",
          "label": "Check each format beyond the selected fixtures",
          "description": "The fixtures do not establish coverage of the full grammar.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "For each supported format, check the full grammar beyond the fixtures in this argument. Grammar-wide qualification remains open.",
            "status": "planned",
            "undeveloped": true,
            "uninstantiated": false
          }
        },
        {
          "id": "Sn1",
          "label": "JSON format regression tests",
          "description": "JSON format regression tests",
          "technical": "json.rs: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "JSON format regression tests",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-formats/tests/json.rs",
              "sha256": "fd15f30fbfb42148e148ce8ce5e5297691e35039418b22df27cb60bbb478a3fd",
              "kind": "design",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "Sn2",
          "label": "Command-line format tests",
          "description": "Command-line format tests",
          "technical": "formats.rs: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "Command-line format tests",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-cli/tests/formats.rs",
              "sha256": "f91ac037616b44a82cce911843fa17afe54a0ac6fc9350fdffb11e81bf43288f",
              "kind": "design",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "Sn3",
          "label": "Expected JSON-to-TOML counts",
          "description": "An independently authored expectation for one fixture, not a result from the 2.1 release build.",
          "technical": "measure-json-to-toml.json: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "The JSON-to-TOML fixture expects 8 of 8 typed values, 6 of 6 value comparisons and 51 of 59 source bytes carried.",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "examples/transformations/expected/measure-json-to-toml.json",
              "sha256": "b631ea94520b377b220bc0a040e249820acad48d0d2688324b9bb21bd6852387",
              "kind": "design",
              "class": "design_record"
            }
          }
        },
        {
          "id": "Sn7",
          "label": "Conversion-chain trace tests",
          "description": "Conversion-chain trace tests",
          "technical": "trace_chain.rs: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "Conversion-chain trace tests",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-cli/tests/trace_chain.rs",
              "sha256": "d1c70536d11d9a09939ba173056764b5fa3a7c51a155efb1c965acfb6fe0095e",
              "kind": "design",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "Sn4",
          "label": "Measurement tests for the landing example",
          "description": "The tests convert deployment.json to TOML and compare the measured counts with the landing example’s own fixture.",
          "technical": "measure.rs: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "The tests convert deployment.json to TOML and compare the measured counts with the landing example’s own fixture.",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-formats/tests/measure.rs",
              "sha256": "5a064c8fdcd9dd2a060838d3dcf8bc83f2cb3bc3b2f04ca8e644b20f266229c5",
              "kind": "design",
              "class": "technical_check"
            }
          }
        }
      ],
      "edges": [
        {
          "id": "L-G2-S2",
          "from": "G2",
          "to": "S2",
          "relation": "supported_by"
        },
        {
          "id": "L-S2-G7",
          "from": "S2",
          "to": "G7",
          "relation": "supported_by"
        },
        {
          "id": "L-S2-G8",
          "from": "S2",
          "to": "G8",
          "relation": "supported_by"
        },
        {
          "id": "L-S2-G9",
          "from": "S2",
          "to": "G9",
          "relation": "supported_by"
        },
        {
          "id": "L-S2-G13",
          "from": "S2",
          "to": "G13",
          "relation": "supported_by"
        },
        {
          "id": "L-S2-G10",
          "from": "S2",
          "to": "G10",
          "relation": "supported_by"
        },
        {
          "id": "L-G7-Sn1",
          "from": "G7",
          "to": "Sn1",
          "relation": "supported_by"
        },
        {
          "id": "L-G8-Sn2",
          "from": "G8",
          "to": "Sn2",
          "relation": "supported_by"
        },
        {
          "id": "L-G9-Sn3",
          "from": "G9",
          "to": "Sn3",
          "relation": "supported_by"
        },
        {
          "id": "L-G13-Sn7",
          "from": "G13",
          "to": "Sn7",
          "relation": "supported_by"
        },
        {
          "id": "L-G9-Sn4",
          "from": "G9",
          "to": "Sn4",
          "relation": "supported_by"
        }
      ],
      "notes": [
        "A3 and A4 in G1's detail view apply to this goal.",
        "Open S1 in the main view for the forward check and the challenge to S2.",
        "1 undeveloped element(s) in this view: each is a recorded gap.",
        "[crates/regen-formats/tests/json.rs](../assets/source/crates/regen-formats/tests/json.rs.txt)",
        "[crates/regen-cli/tests/formats.rs](../assets/source/crates/regen-cli/tests/formats.rs.txt)",
        "[examples/transformations/expected/measure-json-to-toml.json](../assets/source/examples/transformations/expected/measure-json-to-toml.json)",
        "[crates/regen-formats/tests/measure.rs](../assets/source/crates/regen-formats/tests/measure.rs.txt)",
        "[crates/regen-cli/tests/trace_chain.rs](../assets/source/crates/regen-cli/tests/trace_chain.rs.txt)"
      ]
    },
    {
      "id": "argument-G3",
      "title": "Requirements and verification targets",
      "description": "Under the selected mapping, the installed model preserves requirement IDs, text, scope and status. Each verification targets the requirement specified in the source.",
      "size": "fit",
      "layout": {
        "kind": "assurance_case"
      },
      "nodes": [
        {
          "id": "G3",
          "label": "The model preserves selected fields and verification targets",
          "description": "Under the selected mapping, the installed model preserves requirement IDs, text, scope and status. Each verification targets the requirement specified in the source.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "Under the selected mapping, the installed model preserves requirement IDs, text, scope and status. Each verification targets the requirement specified in the source.",
            "status": "challenged",
            "undeveloped": false,
            "uninstantiated": false
          },
          "focal": true
        },
        {
          "id": "S3",
          "label": "Check the mapping separately from the two profiles",
          "description": "In the ReqIF-to-SysML v2 fixture, the mapping selects verification links but excludes one run and its four passed links.",
          "technical": "",
          "data": {
            "kind": "strategy",
            "statement": "Check the profiles against their fixtures. Compare the model with the expected requirements and verification pairs derived from the ReqIF file and mapping. Reconcile omissions and rewrites with the loss policy and conversion rules.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "G11",
          "label": "The ReqIF tests specify accepted values, spelling and refusals",
          "description": "Check the profile against the expected JSON, canonical spelling and refusal codes.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "The ReqIF tests specify the expected JSON values, canonical spelling and refusal codes for invalid requirements.",
            "status": "supported",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "G12",
          "label": "The SysML v2 tests compare textual requirements and JSON",
          "description": "Reading the result with the same parser is not an independent check.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "The tests compare conversions in both directions with authored SysML v2 and JSON fixtures. A reader and writer can share a mistake.",
            "status": "supported",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "G14",
          "label": "Coverage and text agreement use different counts",
          "description": "The producer excluded 838 typed values. The host compared only mapped names and scalars, not the meaning of the links.",
          "technical": "observed",
          "data": {
            "kind": "goal",
            "statement": "For one ReqIF-to-SysML v2 fixture, the 2.1 development build mapped 447 of 1,285 typed values. The host reports canonical-text matches for 266 of the 305 mapped names and scalars: 195 of 195 names and 71 of 110 scalars.",
            "status": "supported",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "GMeasure",
          "label": "Repeat the measurement on the 2.1 release build",
          "description": "The retained development result does not cover the release build.",
          "technical": "observed",
          "data": {
            "kind": "goal",
            "statement": "At the 2.1 release commit, repeat the measurement with the same input, mapping and loss policy as Sn8. Record the producer, typed-value coverage and canonical-text agreement. Independently compare the installed model's selected fields and verification targets with the ReqIF file and mapping.",
            "status": "not_run",
            "undeveloped": true,
            "uninstantiated": false
          }
        },
        {
          "id": "CG5",
          "label": "The right number of links can hide a wrong target",
          "description": "Exchanging two verification targets preserves the link count.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "In the Sn8 fixture, a model with all 13 verification links could still assign two of them to the wrong requirements. Compare each verification ID and its target with the original ReqIF pair.",
            "status": "planned",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "Sn5",
          "label": "ReqIF profile regression tests",
          "description": "ReqIF profile regression tests",
          "technical": "reqif.rs: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "ReqIF profile regression tests",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-formats/tests/reqif.rs",
              "sha256": "3dcd7e570cf9359750deb462956c125a13109203e7fdd3a0fab4ba661e24885d",
              "kind": "design",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "Sn6",
          "label": "SysML v2 profile regression tests",
          "description": "SysML v2 profile regression tests",
          "technical": "sysml.rs: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "SysML v2 profile regression tests",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-formats/tests/sysml.rs",
              "sha256": "e3fbb22fa86fe0c6cc126e335b83e7025abf7996b803a202866e5288219c13f0",
              "kind": "design",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "Sn8",
          "label": "One ReqIF-to-SysML v2 development measurement",
          "description": "One of the 22 measurements in Sn23. The check shares parser code with the conversion and has no independent oracle.",
          "technical": "regen-metrics.json: observed_execution",
          "data": {
            "kind": "solution",
            "statement": "The metrics bind the ReqIF input and SysML output. Of 848 units not carried, 838 were typed values. Rules 6 and 41 account for 26 rewritten type references and 13 rewritten text tags. The companion ZIP contains the metrics and model. Its manifest identifies the producer, mapping and loss policy.",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "examples/transformations/inputs/requirements/projects/medical/measure/model/regen-metrics.json",
              "sha256": "8a3aab786b93f5a8452d248da2e5d121af64f39b877e1c5bde9a7765989b8fef",
              "kind": "observed",
              "class": "technical_check"
            }
          }
        }
      ],
      "edges": [
        {
          "id": "L-G3-S3",
          "from": "G3",
          "to": "S3",
          "relation": "supported_by"
        },
        {
          "id": "L-S3-G11",
          "from": "S3",
          "to": "G11",
          "relation": "supported_by"
        },
        {
          "id": "L-S3-G12",
          "from": "S3",
          "to": "G12",
          "relation": "supported_by"
        },
        {
          "id": "L-S3-G14",
          "from": "S3",
          "to": "G14",
          "relation": "supported_by"
        },
        {
          "id": "L-S3-GMeasure",
          "from": "S3",
          "to": "GMeasure",
          "relation": "supported_by"
        },
        {
          "id": "L-CG5-G3",
          "from": "CG5",
          "to": "G3",
          "relation": "challenges"
        },
        {
          "id": "L-G11-Sn5",
          "from": "G11",
          "to": "Sn5",
          "relation": "supported_by"
        },
        {
          "id": "L-G12-Sn6",
          "from": "G12",
          "to": "Sn6",
          "relation": "supported_by"
        },
        {
          "id": "L-G14-Sn8",
          "from": "G14",
          "to": "Sn8",
          "relation": "supported_by"
        }
      ],
      "notes": [
        "A3 and A4 in G1's detail view apply to this goal.",
        "[crates/regen-formats/tests/reqif.rs](../assets/source/crates/regen-formats/tests/reqif.rs.txt)",
        "[crates/regen-formats/tests/sysml.rs](../assets/source/crates/regen-formats/tests/sysml.rs.txt)",
        "[ReqIF to SysML v2 measurement (regen-metrics.json)](../assets/source/examples/transformations/inputs/requirements/projects/medical/measure/model/regen-metrics.json)"
      ]
    },
    {
      "id": "argument-G4",
      "title": "A build delivers checked pages, assets and figures",
      "description": "Check generated pages, exact copies, derived assets and figures at the output boundary. For incremental builds compare the result with a clean build on the same inputs.",
      "size": "fit",
      "layout": {
        "kind": "assurance_case"
      },
      "nodes": [
        {
          "id": "G4",
          "label": "A build delivers checked pages, assets and figures",
          "description": "Check generated pages, exact copies, derived assets and figures at the output boundary. For incremental builds compare the result with a clean build on the same inputs.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "Check generated pages, exact copies, derived assets and figures at the output boundary. For incremental builds compare the result with a clean build on the same inputs.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          },
          "focal": true
        },
        {
          "id": "S4",
          "label": "Check delivery, refusal and reuse separately",
          "description": "Inspect links and assets, compare copies and figures with their sources, and exercise refusal before installation. Check cache reuse separately from the contents of a fresh build.",
          "technical": "",
          "data": {
            "kind": "strategy",
            "statement": "Inspect links and assets, compare copies and figures with their sources, and exercise refusal before installation. Check cache reuse separately from the contents of a fresh build.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "G15",
          "label": "An incomplete site-build request leaves index.html intact",
          "description": "When regen site-build refuses an incomplete request, an index.html already in the output directory keeps its exact bytes.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "When regen site-build refuses an incomplete request, an index.html already in the output directory keeps its exact bytes.",
            "status": "supported",
            "undeveloped": false,
            "uninstantiated": false
          },
          "child": "argument-G15"
        },
        {
          "id": "G16",
          "label": "Active content in the HTML fixtures becomes inert text",
          "description": "The inert HTML renderer displays active, network and foreign content in its fixtures as text.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "The inert HTML renderer displays active, network and foreign content in its fixtures as text.",
            "status": "supported",
            "undeveloped": false,
            "uninstantiated": false
          },
          "child": "argument-G16"
        },
        {
          "id": "G17",
          "label": "An incremental build reuses a node only for unchanged declared inputs and…",
          "description": "An incremental build reuses a node only for unchanged declared inputs and writes what a cold build of the same inputs writes. The unchanged-rebuild tests check node reuse on Linux and macOS.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "An incremental build reuses a node only for unchanged declared inputs and writes what a cold build of the same inputs writes. The unchanged-rebuild tests check node reuse on Linux and macOS.",
            "status": "challenged",
            "undeveloped": false,
            "uninstantiated": false
          },
          "child": "argument-G17"
        },
        {
          "id": "G30",
          "label": "One-way outputs meet their delivery contracts",
          "description": "Inspect the finished page or figure. Check references, exact bytes and selected variants rather than a reconstruction of its source.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "Follow links and downloads from the installed page. Compare exact copies and selected asset variants with their expected bytes. Open the TikZ and CeTZ previews in their target tools and check the labels and connections.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          },
          "child": "argument-G30"
        },
        {
          "id": "Sn34",
          "label": "Load the browser model",
          "description": "Check ModelHost.open with supplied runtime observations, module restrictions and the selected identity.",
          "technical": "browser.test.mjs",
          "data": {
            "kind": "solution",
            "statement": "Check ModelHost.open with supplied runtime observations, module restrictions and the selected identity.",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-state/tests/browser.test.mjs",
              "sha256": "003a39330dea817cba6e1f100dcc8e9753b81604c39fd93b16ccdc78baa12624",
              "kind": "design",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "Sn35",
          "label": "Isolate worker calls",
          "description": "Check ModelWorker.open, cancellation and rejected responses without replaying a command.",
          "technical": "model-worker.test.mjs",
          "data": {
            "kind": "solution",
            "statement": "Check ModelWorker.open, cancellation and rejected responses without replaying a command.",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-dev/tests/dash_browser/model-worker.test.mjs",
              "sha256": "abf357517bf4761e0ff00cc87c5bc62d9f40768bfe122ac80482623e1f73159e",
              "kind": "design",
              "class": "technical_check"
            }
          }
        }
      ],
      "edges": [
        {
          "id": "L-G4-S4",
          "from": "G4",
          "to": "S4",
          "relation": "supported_by"
        },
        {
          "id": "L-S4-G15",
          "from": "S4",
          "to": "G15",
          "relation": "supported_by"
        },
        {
          "id": "L-S4-G16",
          "from": "S4",
          "to": "G16",
          "relation": "supported_by"
        },
        {
          "id": "L-S4-G17",
          "from": "S4",
          "to": "G17",
          "relation": "supported_by"
        },
        {
          "id": "L-S4-G30",
          "from": "S4",
          "to": "G30",
          "relation": "supported_by"
        },
        {
          "id": "L-G30-Sn34",
          "from": "G30",
          "to": "Sn34",
          "relation": "supported_by"
        },
        {
          "id": "L-G30-Sn35",
          "from": "G30",
          "to": "Sn35",
          "relation": "supported_by"
        }
      ],
      "notes": [
        "Open G17 for the input declaration assumption and challenges to reuse.",
        "Open G30 for the page, asset and figure checks on the release build.",
        "[crates/regen-state/tests/browser.test.mjs](../assets/source/crates/regen-state/tests/browser.test.mjs.txt)",
        "[crates/regen-dev/tests/dash_browser/model-worker.test.mjs](../assets/source/crates/regen-dev/tests/dash_browser/model-worker.test.mjs.txt)"
      ]
    },
    {
      "id": "argument-G15",
      "title": "An incomplete site-build request leaves index.html intact",
      "description": "When regen site-build refuses an incomplete request, an index.html already in the output directory keeps its exact bytes.",
      "size": "fit",
      "layout": {
        "kind": "assurance_case"
      },
      "nodes": [
        {
          "id": "G15",
          "label": "An incomplete site-build request leaves index.html intact",
          "description": "When regen site-build refuses an incomplete request, an index.html already in the output directory keeps its exact bytes.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "When regen site-build refuses an incomplete request, an index.html already in the output directory keeps its exact bytes.",
            "status": "supported",
            "undeveloped": false,
            "uninstantiated": false
          },
          "focal": true
        },
        {
          "id": "Sn9",
          "label": "Site command tests",
          "description": "Site command tests",
          "technical": "site.rs: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "Site command tests",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-cli/tests/site.rs",
              "sha256": "5cbe7f85071521fc0b886bd73df7807bde84c45593baa833353b995d78babc60",
              "kind": "design",
              "class": "technical_check"
            }
          }
        }
      ],
      "edges": [
        {
          "id": "L-G15-Sn9",
          "from": "G15",
          "to": "Sn9",
          "relation": "supported_by"
        }
      ],
      "notes": [
        "[crates/regen-cli/tests/site.rs](../assets/source/crates/regen-cli/tests/site.rs.txt)"
      ]
    },
    {
      "id": "argument-G16",
      "title": "Active content in the HTML fixtures becomes inert text",
      "description": "The inert HTML renderer displays active, network and foreign content in its fixtures as text.",
      "size": "fit",
      "layout": {
        "kind": "assurance_case"
      },
      "nodes": [
        {
          "id": "G16",
          "label": "Active content in the HTML fixtures becomes inert text",
          "description": "The inert HTML renderer displays active, network and foreign content in its fixtures as text.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "The inert HTML renderer displays active, network and foreign content in its fixtures as text.",
            "status": "supported",
            "undeveloped": false,
            "uninstantiated": false
          },
          "focal": true
        },
        {
          "id": "Sn10",
          "label": "Inert HTML rendering tests",
          "description": "Inert HTML rendering tests",
          "technical": "html_inert.rs: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "Inert HTML rendering tests",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-render/tests/html_inert.rs",
              "sha256": "7a913a23b69da91e730f88443111e9d4abe1fc35d49b4a615e433d897fc25d91",
              "kind": "design",
              "class": "technical_check"
            }
          }
        }
      ],
      "edges": [
        {
          "id": "L-G16-Sn10",
          "from": "G16",
          "to": "Sn10",
          "relation": "supported_by"
        }
      ],
      "notes": [
        "[crates/regen-render/tests/html_inert.rs](../assets/source/crates/regen-render/tests/html_inert.rs.txt)"
      ]
    },
    {
      "id": "argument-G17",
      "title": "An incremental build reuses a node only for unchanged…",
      "description": "An incremental build reuses a node only for unchanged declared inputs and writes what a cold build of the same inputs writes. The unchanged-rebuild tests check node reuse on Linux and macOS.",
      "size": "fit",
      "layout": {
        "kind": "assurance_case"
      },
      "nodes": [
        {
          "id": "G17",
          "label": "An incremental build reuses a node only for unchanged declared inputs and…",
          "description": "An incremental build reuses a node only for unchanged declared inputs and writes what a cold build of the same inputs writes. The unchanged-rebuild tests check node reuse on Linux and macOS.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "An incremental build reuses a node only for unchanged declared inputs and writes what a cold build of the same inputs writes. The unchanged-rebuild tests check node reuse on Linux and macOS.",
            "status": "challenged",
            "undeveloped": false,
            "uninstantiated": false
          },
          "focal": true
        },
        {
          "id": "Sn11",
          "label": "Memoization tests of the build plan",
          "description": "Memoization tests of the build plan",
          "technical": "memo.rs: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "Memoization tests of the build plan",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-build/tests/memo.rs",
              "sha256": "82ec495db91189d5bf06f8c8994736e892d781f152f8ea079ce8cf7104c9e2b7",
              "kind": "design",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "Sn12",
          "label": "Incremental documentation-build tests",
          "description": "Incremental documentation-build tests",
          "technical": "incremental.rs: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "Incremental documentation-build tests",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-cli/tests/incremental.rs",
              "sha256": "b242357ac49616ca90a435f0bc8f6d46c9ba706fde10f802952926083c6a5352",
              "kind": "design",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "G27",
          "label": "The documentation build's API cache reuses a rustdoc tree only for unchanged…",
          "description": "The documentation build's API cache reuses a rustdoc tree only for unchanged declared inputs, and a reused tree equals a cold build of the same inputs. The API-cache tests run on Linux and macOS.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "The documentation build's API cache reuses a rustdoc tree only for unchanged declared inputs, and a reused tree equals a cold build of the same inputs. The API-cache tests run on Linux and macOS.",
            "status": "challenged",
            "undeveloped": false,
            "uninstantiated": false
          },
          "child": "argument-G27"
        },
        {
          "id": "A2",
          "label": "The host declares all inputs to each reusable compiled provider",
          "description": "The evaluator cannot observe every read the provider makes.",
          "technical": "",
          "data": {
            "kind": "assumption",
            "statement": "For each compiled provider whose output can be reused, the host declares every input the provider reads.",
            "status": "challenged",
            "uninstantiated": false
          }
        },
        {
          "id": "CG1",
          "label": "An untested node can reuse stale output",
          "description": "The incremental tests cover selected build-plan operations, installation and documentation, not every node kind.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "A node outside the reuse tests can miss a change. Vary one input at a time for each reusable kind and compare its output with a cold build.",
            "status": "planned",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "CSn2",
          "label": "Build paths can change generated API links",
          "description": "The build directory is part of the key.",
          "technical": "documentation.md: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "An uncached build in another directory can change generated source links and the search index. Compare cold and reused trees at the same build path before attributing a difference to reuse.",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "docs/agents/documentation.md",
              "sha256": "a2cd6aa4617cf249202f5a07c07f13349dcb715ad5de9b19758f2278573adadc",
              "kind": "design",
              "class": "design_record"
            }
          }
        },
        {
          "id": "CSn3",
          "label": "Declared environment allow-list and key version of the API cache key, which…",
          "description": "Declared environment allow-list and key version of the API cache key, which leave other variables and the producing procedure unkeyed",
          "technical": "documentation_cache.py: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "Declared environment allow-list and key version of the API cache key, which leave other variables and the producing procedure unkeyed",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "scripts/documentation_cache.py",
              "sha256": "6da267ba6e74fecb743812d472c7bba4f7577adca1d74647007c6d8873a34d81",
              "kind": "design",
              "class": "design_record"
            }
          }
        },
        {
          "id": "CSn5",
          "label": "Documentation-script tests of the API helpers, without their wiring into the…",
          "description": "Documentation-script tests of the API helpers, without their wiring into the cached build path and the cache check",
          "technical": "test_documentation.py: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "Documentation-script tests of the API helpers, without their wiring into the cached build path and the cache check",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "scripts/test_documentation.py",
              "sha256": "22a71d382eb7c133265666e1344228270d168ee65154d2880b72c5cd8e0a09f3",
              "kind": "design",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "CSn1",
          "label": "Documented guarantee boundary of compiled-provider declarations and the…",
          "description": "Documented guarantee boundary of compiled-provider declarations and the stale-reuse limit",
          "technical": "operations.md: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "Documented guarantee boundary of compiled-provider declarations and the stale-reuse limit",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "docs/agents/operations.md",
              "sha256": "4d5add44b22e337dee3c22c59317e3bbb93c0d575733e1c58e5910c28de0a2b6",
              "kind": "design",
              "class": "design_record"
            }
          }
        },
        {
          "id": "Sn20",
          "label": "API cache tests with a stand-in for Cargo",
          "description": "The tests exercise the cache, not rustdoc output.",
          "technical": "test_documentation_cache.py: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "The tests use a stand-in for Cargo to check verified copies, equality with a fresh build and invalidation on changes to declared input classes.",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "scripts/test_documentation_cache.py",
              "sha256": "e90fa6929c54849c6a0f7fdb619f91f0b841830ca3ae98ea5accfed67560146f",
              "kind": "design",
              "class": "technical_check"
            }
          }
        }
      ],
      "edges": [
        {
          "id": "L-G17-Sn11",
          "from": "G17",
          "to": "Sn11",
          "relation": "supported_by"
        },
        {
          "id": "L-G17-Sn12",
          "from": "G17",
          "to": "Sn12",
          "relation": "supported_by"
        },
        {
          "id": "L-G17-G27",
          "from": "G17",
          "to": "G27",
          "relation": "supported_by"
        },
        {
          "id": "L-G17-A2",
          "from": "G17",
          "to": "A2",
          "relation": "in_context_of"
        },
        {
          "id": "L-CG1-G17",
          "from": "CG1",
          "to": "G17",
          "relation": "challenges"
        },
        {
          "id": "L-CSn2-G27",
          "from": "CSn2",
          "to": "G27",
          "relation": "challenges"
        },
        {
          "id": "L-CSn3-G27",
          "from": "CSn3",
          "to": "G27",
          "relation": "challenges"
        },
        {
          "id": "L-CSn5-G27",
          "from": "CSn5",
          "to": "G27",
          "relation": "challenges"
        },
        {
          "id": "L-CSn1-A2",
          "from": "CSn1",
          "to": "A2",
          "relation": "challenges"
        },
        {
          "id": "L-G27-Sn20",
          "from": "G27",
          "to": "Sn20",
          "relation": "supported_by"
        }
      ],
      "notes": [
        "1 challenge(s) to drawn elements are drawn in a child view or recorded in the case.",
        "[crates/regen-build/tests/memo.rs](../assets/source/crates/regen-build/tests/memo.rs.txt)",
        "[crates/regen-cli/tests/incremental.rs](../assets/source/crates/regen-cli/tests/incremental.rs.txt)",
        "[docs/agents/documentation.md](../assets/source/docs/agents/documentation.md.txt)",
        "[scripts/documentation_cache.py](../assets/source/scripts/documentation_cache.py.txt)",
        "[scripts/test_documentation.py](../assets/source/scripts/test_documentation.py.txt)",
        "[scripts/test_documentation_cache.py](../assets/source/scripts/test_documentation_cache.py.txt)",
        "[docs/agents/operations.md](../assets/source/docs/agents/operations.md.txt)"
      ]
    },
    {
      "id": "argument-G27",
      "title": "The documentation build's API cache reuses a rustdoc tree…",
      "description": "The documentation build's API cache reuses a rustdoc tree only for unchanged declared inputs, and a reused tree equals a cold build of the same inputs. The API-cache tests run on Linux and macOS.",
      "size": "fit",
      "layout": {
        "kind": "assurance_case"
      },
      "nodes": [
        {
          "id": "G27",
          "label": "The documentation build's API cache reuses a rustdoc tree only for unchanged…",
          "description": "The documentation build's API cache reuses a rustdoc tree only for unchanged declared inputs, and a reused tree equals a cold build of the same inputs. The API-cache tests run on Linux and macOS.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "The documentation build's API cache reuses a rustdoc tree only for unchanged declared inputs, and a reused tree equals a cold build of the same inputs. The API-cache tests run on Linux and macOS.",
            "status": "challenged",
            "undeveloped": false,
            "uninstantiated": false
          },
          "focal": true
        },
        {
          "id": "Sn20",
          "label": "API cache tests with a stand-in for Cargo",
          "description": "The tests exercise the cache, not rustdoc output.",
          "technical": "test_documentation_cache.py: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "The tests use a stand-in for Cargo to check verified copies, equality with a fresh build and invalidation on changes to declared input classes.",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "scripts/test_documentation_cache.py",
              "sha256": "e90fa6929c54849c6a0f7fdb619f91f0b841830ca3ae98ea5accfed67560146f",
              "kind": "design",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "CSn2",
          "label": "Build paths can change generated API links",
          "description": "The build directory is part of the key.",
          "technical": "documentation.md: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "An uncached build in another directory can change generated source links and the search index. Compare cold and reused trees at the same build path before attributing a difference to reuse.",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "docs/agents/documentation.md",
              "sha256": "a2cd6aa4617cf249202f5a07c07f13349dcb715ad5de9b19758f2278573adadc",
              "kind": "design",
              "class": "design_record"
            }
          }
        },
        {
          "id": "CSn3",
          "label": "Declared environment allow-list and key version of the API cache key, which…",
          "description": "Declared environment allow-list and key version of the API cache key, which leave other variables and the producing procedure unkeyed",
          "technical": "documentation_cache.py: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "Declared environment allow-list and key version of the API cache key, which leave other variables and the producing procedure unkeyed",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "scripts/documentation_cache.py",
              "sha256": "6da267ba6e74fecb743812d472c7bba4f7577adca1d74647007c6d8873a34d81",
              "kind": "design",
              "class": "design_record"
            }
          }
        },
        {
          "id": "CSn5",
          "label": "Documentation-script tests of the API helpers, without their wiring into the…",
          "description": "Documentation-script tests of the API helpers, without their wiring into the cached build path and the cache check",
          "technical": "test_documentation.py: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "Documentation-script tests of the API helpers, without their wiring into the cached build path and the cache check",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "scripts/test_documentation.py",
              "sha256": "22a71d382eb7c133265666e1344228270d168ee65154d2880b72c5cd8e0a09f3",
              "kind": "design",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "CG3",
          "label": "A cold API build can depend on intermediate files or job order",
          "description": "Public rustdoc jobs run serially to limit order effects.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "One matching pair can miss a dependency on intermediate files or job order. Repeat the comparison for each API scope with an empty build directory at the same path and vary job order where the producer permits it.",
            "status": "planned",
            "undeveloped": false,
            "uninstantiated": false
          }
        }
      ],
      "edges": [
        {
          "id": "L-G27-Sn20",
          "from": "G27",
          "to": "Sn20",
          "relation": "supported_by"
        },
        {
          "id": "L-CSn2-G27",
          "from": "CSn2",
          "to": "G27",
          "relation": "challenges"
        },
        {
          "id": "L-CSn3-G27",
          "from": "CSn3",
          "to": "G27",
          "relation": "challenges"
        },
        {
          "id": "L-CSn5-G27",
          "from": "CSn5",
          "to": "G27",
          "relation": "challenges"
        },
        {
          "id": "L-CG3-G27",
          "from": "CG3",
          "to": "G27",
          "relation": "challenges"
        }
      ],
      "notes": [
        "[scripts/test_documentation_cache.py](../assets/source/scripts/test_documentation_cache.py.txt)",
        "[docs/agents/documentation.md](../assets/source/docs/agents/documentation.md.txt)",
        "[scripts/documentation_cache.py](../assets/source/scripts/documentation_cache.py.txt)",
        "[scripts/test_documentation.py](../assets/source/scripts/test_documentation.py.txt)"
      ]
    },
    {
      "id": "argument-G5",
      "title": "The renderer draws GSN notation and routes the test cases",
      "description": "The renderer draws GSN's core and dialectic notation, Away Goal and Module. The assurance-case examples in the layout tests use orthogonal routes within the bend budget.",
      "size": "fit",
      "layout": {
        "kind": "assurance_case"
      },
      "nodes": [
        {
          "id": "G5",
          "label": "The renderer draws GSN notation and routes the test cases",
          "description": "The renderer draws GSN's core and dialectic notation, Away Goal and Module. The assurance-case examples in the layout tests use orthogonal routes within the bend budget.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "The renderer draws GSN's core and dialectic notation, Away Goal and Module. The assurance-case examples in the layout tests use orthogonal routes within the bend budget.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          },
          "focal": true
        },
        {
          "id": "S5",
          "label": "Check GSN notation and the routes in the layout examples",
          "description": "Check notation against the GSN rendering tests and count bends in the assurance-case examples drawn by the layout tests.",
          "technical": "",
          "data": {
            "kind": "strategy",
            "statement": "Check notation against the GSN rendering tests and count bends in the assurance-case examples drawn by the layout tests.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "G18",
          "label": "Each core GSN element, Away Goal and Module, relationship and decorator is…",
          "description": "Each core GSN element, Away Goal and Module, relationship and decorator is drawn in the standard's rendering with its identifier.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "Each core GSN element, Away Goal and Module, relationship and decorator is drawn in the standard's rendering with its identifier.",
            "status": "challenged",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "G19",
          "label": "The GSN layout examples stay within six bends per relation",
          "description": "In the assurance-case examples drawn by the layout tests, relations follow horizontal and vertical segments with at most six bends each.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "In the assurance-case examples drawn by the layout tests, relations follow horizontal and vertical segments with at most six bends each.",
            "status": "supported",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "CSn6",
          "label": "Defeated cross on a short segment",
          "description": "The center of the defeated cross sits 14 px past the midpoint of the relation’s longest segment, in the direction of travel. On a segment shorter than 28 px the center lies past the end; on one shorter than 40 px part of the 12 px cross does. That end is a bend unless the segment is the relation’s last.",
          "technical": "routing.rs: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "The center of the defeated cross sits 14 px past the midpoint of the relation’s longest segment, in the direction of travel. On a segment shorter than 28 px the center lies past the end; on one shorter than 40 px part of the 12 px cross does. That end is a bend unless the segment is the relation’s last.",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-render/src/diagram/routing.rs",
              "sha256": "043966d3c70f9d3ba90d7fbe1aebbbc14bfe466697522c1de96606f8a557d67d",
              "kind": "design",
              "class": "design_record"
            }
          }
        },
        {
          "id": "Sn13",
          "label": "GSN rendering and admission tests of the diagram renderer",
          "description": "GSN rendering and admission tests of the diagram renderer",
          "technical": "tests.rs: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "GSN rendering and admission tests of the diagram renderer",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-render/src/diagram/tests.rs",
              "sha256": "d824e284cfa120f29fdacb07c9696536c75978ad3adc1732ea0b29d72165ec6f",
              "kind": "design",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "Sn14",
          "label": "Layout-quality tests of the shipped diagram corpus",
          "description": "Layout-quality tests of the shipped diagram corpus",
          "technical": "graph_layout.rs: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "Layout-quality tests of the shipped diagram corpus",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-render/src/diagram/graph_layout.rs",
              "sha256": "5c886dc5bc83cd8f0b330cca0cd8dab09e4d23c3a2ed9e404381f12ff90b4362",
              "kind": "design",
              "class": "design_record"
            }
          }
        },
        {
          "id": "CSn7",
          "label": "Defeated-cross placement test of the renderer, which accepts a cross standing…",
          "description": "Defeated-cross placement test of the renderer, which accepts a cross standing off a short relation",
          "technical": "tests.rs: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "Defeated-cross placement test of the renderer, which accepts a cross standing off a short relation",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-render/src/diagram/tests.rs",
              "sha256": "d824e284cfa120f29fdacb07c9696536c75978ad3adc1732ea0b29d72165ec6f",
              "kind": "design",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "CG2",
          "label": "The complete GSN example routes one relation with ten bends, beyond the budget…",
          "description": "The complete GSN example routes one relation with ten bends, beyond the budget of six, and is exempt from the bend-budget test.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "The complete GSN example routes one relation with ten bends, beyond the budget of six, and is exempt from the bend-budget test.",
            "status": "challenged",
            "undeveloped": true,
            "uninstantiated": false,
            "defeated": true
          }
        },
        {
          "id": "CCSn1",
          "label": "Bend-budget layout tests that hold the complete GSN example",
          "description": "Bend-budget layout tests that hold the complete GSN example",
          "technical": "graph_layout.rs: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "Bend-budget layout tests that hold the complete GSN example",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-render/src/diagram/graph_layout.rs",
              "sha256": "5c886dc5bc83cd8f0b330cca0cd8dab09e4d23c3a2ed9e404381f12ff90b4362",
              "kind": "design",
              "class": "design_record"
            }
          }
        }
      ],
      "edges": [
        {
          "id": "L-G5-S5",
          "from": "G5",
          "to": "S5",
          "relation": "supported_by"
        },
        {
          "id": "L-S5-G18",
          "from": "S5",
          "to": "G18",
          "relation": "supported_by"
        },
        {
          "id": "L-S5-G19",
          "from": "S5",
          "to": "G19",
          "relation": "supported_by"
        },
        {
          "id": "L-CSn6-G18",
          "from": "CSn6",
          "to": "G18",
          "relation": "challenges"
        },
        {
          "id": "L-G18-Sn13",
          "from": "G18",
          "to": "Sn13",
          "relation": "supported_by"
        },
        {
          "id": "L-G19-Sn14",
          "from": "G19",
          "to": "Sn14",
          "relation": "supported_by"
        },
        {
          "id": "L-CSn7-G18-Sn13",
          "from": "CSn7",
          "to": "L-G18-Sn13",
          "relation": "challenges"
        },
        {
          "id": "L-CG2-G19-Sn14",
          "from": "CG2",
          "to": "L-G19-Sn14",
          "relation": "challenges"
        },
        {
          "id": "L-CCSn1-CG2",
          "from": "CCSn1",
          "to": "CG2",
          "relation": "challenges"
        }
      ],
      "notes": [
        "1 undeveloped element(s) in this view: each is a recorded gap.",
        "[crates/regen-render/src/diagram/routing.rs](../assets/source/crates/regen-render/src/diagram/routing.rs.txt)",
        "[crates/regen-render/src/diagram/tests.rs](../assets/source/crates/regen-render/src/diagram/tests.rs.txt)",
        "[crates/regen-render/src/diagram/graph_layout.rs](../assets/source/crates/regen-render/src/diagram/graph_layout.rs.txt)"
      ]
    },
    {
      "id": "argument-G6",
      "title": "Interfaces agree on the selected operations",
      "description": "Compare CLI and MCP records for matching inputs. Check file-backed commands separately, including late failures on streamed input and a local offline run.",
      "size": "fit",
      "layout": {
        "kind": "assurance_case"
      },
      "nodes": [
        {
          "id": "G6",
          "label": "Interfaces agree on the selected operations",
          "description": "Compare CLI and MCP records for matching inputs. Check file-backed commands separately, including late failures on streamed input and a local offline run.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "CLI and MCP agree on records and refusals for matching operations, inputs and views. The CLI installs no prefix after a bad final CSV or JSON Lines row. Check the offline example separately.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          },
          "focal": true
        },
        {
          "id": "S6",
          "label": "Compare common operations and test file-only routes",
          "description": "Use the same inputs and views for CLI and MCP. Exercise filesystem and streaming boundaries through the CLI that owns the installation.",
          "technical": "",
          "data": {
            "kind": "strategy",
            "statement": "Use the same inputs and views for CLI and MCP. Exercise filesystem and streaming boundaries through the CLI that owns the installation.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "G20",
          "label": "The parity tests compare command and tool records",
          "description": "Equal records can share an error in the conversion.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "The tests require equal CLI and MCP record bytes for matching operations and views, and an MCP error for a command exit code of 2 or higher.",
            "status": "supported",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "G21",
          "label": "Offline tests cover the JSON installation example",
          "description": "Sn16 specifies the commands and expected results.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "The tests require version and help output. On Linux and macOS they also require the CLI to install the offline JSON example and verify its inventory.",
            "status": "supported",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "Sn15",
          "label": "MCP and command parity tests",
          "description": "MCP and command parity tests",
          "technical": "mcp_parity.rs: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "MCP and command parity tests",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-cli/tests/mcp_parity.rs",
              "sha256": "865c9ef1633b831518fffe8e0e4dd4b7795f049f6ac0daf21bc6ebdd116eef4a",
              "kind": "design",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "Sn16",
          "label": "Offline command tests",
          "description": "Offline command tests",
          "technical": "offline.rs: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "Offline command tests",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-cli/tests/offline.rs",
              "sha256": "8e35c2616412f6eb47d6c9f945c8ce559eac6d9a35fba8a3a97cf314cdb41b9b",
              "kind": "design",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "G31",
          "label": "Large inputs obey the same format and refusal rules",
          "description": "Streaming changes when the reader can discard data. Check late errors, exact values and working limits separately for each input shape.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "Streaming changes when the reader can discard data. Check late errors, exact values and working limits separately for each input shape.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          },
          "child": "argument-G31"
        },
        {
          "id": "GInterface",
          "label": "Check both interfaces and late refusals on the release build",
          "description": "Both interfaces could report the same rounded integer.",
          "technical": "observed",
          "data": {
            "kind": "goal",
            "statement": "At the 2.1 release commit, run the CLI/MCP parity tests (Sn15) and late refusal tests (Sn36). Check each interface independently against the JSON fixture: TOML must keep the integer 9007199254740993 at number. A bad final CSV or JSON Lines row must leave a fresh destination absent and an existing one unchanged.",
            "status": "not_run",
            "undeveloped": true,
            "uninstantiated": false
          }
        }
      ],
      "edges": [
        {
          "id": "L-G6-S6",
          "from": "G6",
          "to": "S6",
          "relation": "supported_by"
        },
        {
          "id": "L-S6-G20",
          "from": "S6",
          "to": "G20",
          "relation": "supported_by"
        },
        {
          "id": "L-S6-G21",
          "from": "S6",
          "to": "G21",
          "relation": "supported_by"
        },
        {
          "id": "L-G20-Sn15",
          "from": "G20",
          "to": "Sn15",
          "relation": "supported_by"
        },
        {
          "id": "L-G21-Sn16",
          "from": "G21",
          "to": "Sn16",
          "relation": "supported_by"
        },
        {
          "id": "L-S6-G31",
          "from": "S6",
          "to": "G31",
          "relation": "supported_by"
        },
        {
          "id": "L-S6-GInterface",
          "from": "S6",
          "to": "GInterface",
          "relation": "supported_by"
        }
      ],
      "notes": [
        "[crates/regen-cli/tests/mcp_parity.rs](../assets/source/crates/regen-cli/tests/mcp_parity.rs.txt)",
        "[crates/regen-cli/tests/offline.rs](../assets/source/crates/regen-cli/tests/offline.rs.txt)"
      ]
    },
    {
      "id": "argument-G22",
      "title": "Installation preserves the product at each level",
      "description": "Check what reaches the output directory after success or refusal, then compare the selected records with their inputs and products. Keep platform observations separate.",
      "size": "fit",
      "layout": {
        "kind": "assurance_case"
      },
      "nodes": [
        {
          "id": "G22",
          "label": "Installation and record selection preserve the requested product",
          "description": "Check what reaches the output directory after success or refusal, then compare the selected records with their inputs and products. Keep platform observations separate.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "Check what reaches the output directory after success or refusal, then compare the selected records with their inputs and products. Keep platform observations separate.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          },
          "focal": true
        },
        {
          "id": "S7",
          "label": "Compare products, optional records and recorded runs",
          "description": "Use fixture tests for installation and evidence-level invariants. Use the retained execution records to assess platform coverage at the version they name.",
          "technical": "",
          "data": {
            "kind": "strategy",
            "statement": "Use fixture tests for installation and evidence-level invariants. Use the retained execution records to assess platform coverage at the version they name.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "G23",
          "label": "Selection keeps exact JSON values; projection and rename reject collisions",
          "description": "In the fixtures, selection preserves false, null and the integer 9007199254740993. Projection keeps a null field distinct from an omitted field. Renaming preserves the spelling 1.00e+2. Duplicate projection names and colliding renames are refused.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "In the fixtures, selection preserves false, null and the integer 9007199254740993. Projection keeps a null field distinct from an omitted field. Renaming preserves the spelling 1.00e+2. Duplicate projection names and colliding renames are refused.",
            "status": "supported",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "G29",
          "label": "Refusal before installation differs from interrupted replacement",
          "description": "After the old tree moves, the destination can be absent until recovery.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "The tests check file hashes and detect changed bytes. A refusal before installation leaves the previous output intact. After interruption at the old tree's rename, the expected state is uncertain until recovery finishes the new installation or restores the old one.",
            "status": "supported",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "G25",
          "label": "Match each documented example and check to a release run",
          "description": "The 108 Linux examples and native suites ran on two earlier development builds.",
          "technical": "observed",
          "data": {
            "kind": "goal",
            "statement": "Match every documented example and verification command to a recorded pass at the 2.1 release commit. Sn23 lists earlier examples, native and browser suites, and separate installation observations.",
            "status": "not_run",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "G26",
          "label": "Check the release matrix on hosted and native systems",
          "description": "The 2.0.0 selections overlap and include up to 42 skips per selection. The summary does not name the skipped tests.",
          "technical": "observed",
          "data": {
            "kind": "goal",
            "statement": "At the 2.1 release commit, each feature selection must pass its hosted jobs and native runs on Linux x86_64, Windows 11 x64 and macOS on Apple silicon. Name each skipped test and its reason. Windows Server does not cover Windows 11.",
            "status": "not_run",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "Sn23",
          "label": "Earlier test runs and 2.1 development measurements",
          "description": "The examples and native suites ran before the 2.0.0 tag. The replacement measurements came from a later development build, not a 2.1 release run.",
          "technical": "2.0.0-commands.json: observed_execution",
          "data": {
            "kind": "solution",
            "statement": "On November 29, 2026, 108 of 108 examples passed on Linux x86_64. Seven native suites passed on each of Linux x86_64, Windows 11 x64 and macOS 27 arm64. The 22 measurement records are from December 15, 2026, on Linux x86_64 with Rust 1.100.1. None of these results was measured at the 2.0.0 release commit.",
            "status": "in_progress",
            "uninstantiated": false,
            "evidence": {
              "path": "docs/evidence/2.0.0-commands.json",
              "sha256": "5b5fa7e0177a50c76f7202c1fddd0d2f299f740f22d978463f013a606d4d46e5",
              "kind": "observed",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "Sn24",
          "label": "Hosted jobs at the 2.0.0 tag",
          "description": "Run 46276564561 on November 29, 2026",
          "technical": "2.0.0-hosted.json: observed_execution",
          "data": {
            "kind": "solution",
            "statement": "Run 46276564561 at 647888c passed three test jobs and one build-only job. The Linux default selection passed 1,204 tests and skipped 20. The Firefox suite passed 63 of 63 on Linux and did not run on Windows Server or macOS. This workflow did not run Chromium.",
            "status": "in_progress",
            "uninstantiated": false,
            "evidence": {
              "path": "docs/evidence/2.0.0-hosted.json",
              "sha256": "c248ed44f5ba405daf39eb7a21f1fd0f95f8077474feccf67189a21acefcf934",
              "kind": "observed",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "Sn17",
          "label": "Baseline transform tests",
          "description": "Baseline transform tests",
          "technical": "baseline.rs: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "Baseline transform tests",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-build/tests/baseline.rs",
              "sha256": "b58ab41217904998b1dd4220c838ff2f430e1533d5bd1a66c8fd8d30ade8608b",
              "kind": "design",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "Sn22",
          "label": "Installation and recovery tests",
          "description": "Installation and recovery tests",
          "technical": "baseline.rs: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "Installation and recovery tests",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-build/tests/baseline.rs",
              "sha256": "b58ab41217904998b1dd4220c838ff2f430e1533d5bd1a66c8fd8d30ade8608b",
              "kind": "design",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "G32",
          "label": "Record selection preserves the product",
          "description": "Compare the product at none, summary and complete. Match counts with the selected population and verify individual records only when retained.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "Compare the product at none, summary and complete. Match counts with the selected population and verify individual records only when retained.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          },
          "child": "argument-G32"
        }
      ],
      "edges": [
        {
          "id": "L-G22-S7",
          "from": "G22",
          "to": "S7",
          "relation": "supported_by"
        },
        {
          "id": "L-S7-G23",
          "from": "S7",
          "to": "G23",
          "relation": "supported_by"
        },
        {
          "id": "L-S7-G25",
          "from": "S7",
          "to": "G25",
          "relation": "supported_by"
        },
        {
          "id": "L-S7-G26",
          "from": "S7",
          "to": "G26",
          "relation": "supported_by"
        },
        {
          "id": "L-G25-Sn23",
          "from": "G25",
          "to": "Sn23",
          "relation": "supported_by"
        },
        {
          "id": "L-G26-Sn24",
          "from": "G26",
          "to": "Sn24",
          "relation": "supported_by"
        },
        {
          "id": "L-G23-Sn17",
          "from": "G23",
          "to": "Sn17",
          "relation": "supported_by"
        },
        {
          "id": "L-S7-G29",
          "from": "S7",
          "to": "G29",
          "relation": "supported_by"
        },
        {
          "id": "L-G29-Sn22",
          "from": "G29",
          "to": "Sn22",
          "relation": "supported_by"
        },
        {
          "id": "L-S7-G32",
          "from": "S7",
          "to": "G32",
          "relation": "supported_by"
        }
      ],
      "notes": [
        "[docs/evidence/2.0.0-commands.json](../assets/source/docs/evidence/2.0.0-commands.json)",
        "[docs/evidence/2.0.0-hosted.json](../assets/source/docs/evidence/2.0.0-hosted.json)",
        "[crates/regen-build/tests/baseline.rs](../assets/source/crates/regen-build/tests/baseline.rs.txt)"
      ]
    },
    {
      "id": "argument-G30",
      "title": "One-way outputs meet their delivery contracts",
      "description": "Inspect the finished page or figure. Check references, exact bytes and selected variants rather than a reconstruction of its source.",
      "size": "fit",
      "layout": {
        "kind": "assurance_case"
      },
      "nodes": [
        {
          "id": "G30",
          "label": "One-way outputs meet their delivery contracts",
          "description": "Inspect the finished page or figure. Check references, exact bytes and selected variants rather than a reconstruction of its source.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "Follow links and downloads from the installed page. Compare exact copies and selected asset variants with their expected bytes. Open the TikZ and CeTZ previews in their target tools and check the labels and connections.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          },
          "focal": true
        },
        {
          "id": "Sn30",
          "label": "Copy and compact site assets",
          "description": "Compare exact files with the input bytes. Check content addresses against delivered assets, and replay compaction edits on the retained source.",
          "technical": "site_copies.rs",
          "data": {
            "kind": "solution",
            "statement": "Compare exact files with the input bytes. Check content addresses against delivered assets, and replay compaction edits on the retained source.",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-cli/tests/site_copies.rs",
              "sha256": "c776904962976bb92fd204eab13e5a1765a2f4892e8763077f72e97973aeb1ea",
              "kind": "design",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "CG7",
          "label": "A rebuilt page can still request the old stylesheet",
          "description": "An inventory can name the right asset even when the page links to the old one.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "Sn30 checks the initial link and the renamed stylesheet. The rebuilt page could still link to the old address. Follow its link after the delivered CSS changes and check the bytes it loads.",
            "status": "planned",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "Sn31",
          "label": "Resolve libraries and guide shells",
          "description": "Check template dependencies, shell selection, SCSS compilation before addressing, project limits and refusal of malformed model modules.",
          "technical": "site_components.rs",
          "data": {
            "kind": "solution",
            "statement": "Check template dependencies, shell selection, SCSS compilation before addressing, project limits and refusal of malformed model modules.",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-cli/tests/site_components.rs",
              "sha256": "b97468d06e737ee84a071fc8117bc0456cfe4c1b34b12d2f1ef21e83e05ca21f",
              "kind": "design",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "Sn32",
          "label": "Generate responsive images",
          "description": "Check the separate image provider against its recipe, including dimensions, original identity and refusal of invalid inputs.",
          "technical": "site_images.rs",
          "data": {
            "kind": "solution",
            "statement": "Check the separate image provider against its recipe, including dimensions, original identity and refusal of invalid inputs.",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "providers/site-images/tests/site_images.rs",
              "sha256": "af55de8ac5f741cb0396e33c890bf495135be4583be3ff644ab4d7a541cac8eb",
              "kind": "design",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "Sn33",
          "label": "Export editable figures",
          "description": "Compare the HTML source download and geometry, inspect TikZ and CeTZ output paths and preserve the previous figure on refusal.",
          "technical": "formats.rs",
          "data": {
            "kind": "solution",
            "statement": "Compare the HTML source download and geometry, inspect TikZ and CeTZ output paths and preserve the previous figure on refusal.",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-cli/tests/formats.rs",
              "sha256": "f91ac037616b44a82cce911843fa17afe54a0ac6fc9350fdffb11e81bf43288f",
              "kind": "design",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "GReader",
          "label": "Check the release pages and figures in their readers",
          "description": "Sn33 checks output paths and refusals. It does not typeset the figures.",
          "technical": "observed",
          "data": {
            "kind": "goal",
            "statement": "On the 2.1 release build, follow the installed pages' links and downloads, compare selected assets with their expected bytes and check labels and connections in the rendered TikZ and CeTZ previews (argument-G30).",
            "status": "not_run",
            "undeveloped": true,
            "uninstantiated": false
          }
        }
      ],
      "edges": [
        {
          "id": "L-G30-Sn30",
          "from": "G30",
          "to": "Sn30",
          "relation": "supported_by"
        },
        {
          "id": "L-CG7-G30-Sn30",
          "from": "CG7",
          "to": "L-G30-Sn30",
          "relation": "challenges"
        },
        {
          "id": "L-G30-Sn31",
          "from": "G30",
          "to": "Sn31",
          "relation": "supported_by"
        },
        {
          "id": "L-G30-Sn32",
          "from": "G30",
          "to": "Sn32",
          "relation": "supported_by"
        },
        {
          "id": "L-G30-Sn33",
          "from": "G30",
          "to": "Sn33",
          "relation": "supported_by"
        },
        {
          "id": "L-G30-GReader",
          "from": "G30",
          "to": "GReader",
          "relation": "supported_by"
        }
      ],
      "notes": [
        "[crates/regen-cli/tests/site_copies.rs](../assets/source/crates/regen-cli/tests/site_copies.rs.txt)",
        "[crates/regen-cli/tests/site_components.rs](../assets/source/crates/regen-cli/tests/site_components.rs.txt)",
        "[providers/site-images/tests/site_images.rs](../assets/source/providers/site-images/tests/site_images.rs.txt)",
        "[crates/regen-cli/tests/formats.rs](../assets/source/crates/regen-cli/tests/formats.rs.txt)",
        "See G4 for the browser model and worker tests (Sn34 and Sn35)."
      ]
    },
    {
      "id": "argument-G31",
      "title": "Large inputs obey the same format and refusal rules",
      "description": "Streaming changes when the reader can discard data. Check late errors, exact values and working limits separately for each input shape.",
      "size": "fit",
      "layout": {
        "kind": "assurance_case"
      },
      "nodes": [
        {
          "id": "G31",
          "label": "Large inputs obey the same format and refusal rules",
          "description": "Streaming changes when the reader can discard data. Check late errors, exact values and working limits separately for each input shape.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "Streaming changes when the reader can discard data. Check late errors, exact values and working limits separately for each input shape.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          },
          "focal": true
        },
        {
          "id": "Sn36",
          "label": "Refuse a malformed last record",
          "description": "A late row failure must leave the previous result intact even after earlier rows reached the stage.",
          "technical": "plain_stream.rs",
          "data": {
            "kind": "solution",
            "statement": "At evidence level none, the CSV and JSON Lines tests append a bad row after 32,768 valid rows. They require no output at a fresh destination and unchanged bytes at an occupied one.",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-cli/tests/plain_stream.rs",
              "sha256": "77c19e3fd019489ed535d3d71caef2e140aa5126f655959f99575cbff3c96330",
              "kind": "design",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "Sn37",
          "label": "Read streamed SQL rows",
          "description": "Read the result back under both capacities and test row working memory at its boundary.",
          "technical": "sql.rs",
          "data": {
            "kind": "solution",
            "statement": "Read the result back under both capacities and test row working memory at its boundary.",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-cli/tests/sql.rs",
              "sha256": "5e4c649501e070b43af14322f3c2a1a6432191cbfa45679243ab89968a1fb05e",
              "kind": "design",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "Sn38",
          "label": "Check TOML and markup",
          "description": "Exercise compact TOML 1.1 parsing, CommonMark event writing and HTML conversion under the selected memory and nesting budgets.",
          "technical": "formats.rs",
          "data": {
            "kind": "solution",
            "statement": "Exercise compact TOML 1.1 parsing, CommonMark event writing and HTML conversion under the selected memory and nesting budgets.",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-cli/tests/formats.rs",
              "sha256": "f91ac037616b44a82cce911843fa17afe54a0ac6fc9350fdffb11e81bf43288f",
              "kind": "design",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "Sn39",
          "label": "Keep packed attachments with the document",
          "description": "Check packed ReqIF conversion, attachment paths and the installed exchange as a unit.",
          "technical": "reqifz.rs",
          "data": {
            "kind": "solution",
            "statement": "Check packed ReqIF conversion, attachment paths and the installed exchange as a unit.",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-cli/tests/reqifz.rs",
              "sha256": "b8a92d0fca4df9cecbfb117d40a7ec43595c054ce32f263f75df2a61f442ace4",
              "kind": "design",
              "class": "technical_check"
            }
          }
        }
      ],
      "edges": [
        {
          "id": "L-G31-Sn36",
          "from": "G31",
          "to": "Sn36",
          "relation": "supported_by"
        },
        {
          "id": "L-G31-Sn37",
          "from": "G31",
          "to": "Sn37",
          "relation": "supported_by"
        },
        {
          "id": "L-G31-Sn38",
          "from": "G31",
          "to": "Sn38",
          "relation": "supported_by"
        },
        {
          "id": "L-G31-Sn39",
          "from": "G31",
          "to": "Sn39",
          "relation": "supported_by"
        }
      ],
      "notes": [
        "[crates/regen-cli/tests/plain_stream.rs](../assets/source/crates/regen-cli/tests/plain_stream.rs.txt)",
        "[crates/regen-cli/tests/sql.rs](../assets/source/crates/regen-cli/tests/sql.rs.txt)",
        "[crates/regen-cli/tests/formats.rs](../assets/source/crates/regen-cli/tests/formats.rs.txt)",
        "[crates/regen-cli/tests/reqifz.rs](../assets/source/crates/regen-cli/tests/reqifz.rs.txt)"
      ]
    },
    {
      "id": "argument-G32",
      "title": "Record selection preserves the product",
      "description": "Compare the product at none, summary and complete. Match counts with the selected population and verify individual records only when retained.",
      "size": "fit",
      "layout": {
        "kind": "assurance_case"
      },
      "nodes": [
        {
          "id": "G32",
          "label": "Record selection preserves the product",
          "description": "Compare the product at none, summary and complete. Match counts with the selected population and verify individual records only when retained.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "Compare the product at none, summary and complete. Match counts with the selected population and verify individual records only when retained.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          },
          "focal": true
        },
        {
          "id": "Sn40",
          "label": "Compare conversions across levels",
          "description": "Check the output bytes and retained companions at each level, including replacement of an earlier selection.",
          "technical": "evidence_levels.rs",
          "data": {
            "kind": "solution",
            "statement": "Check the output bytes and retained companions at each level, including replacement of an earlier selection.",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-cli/tests/evidence_levels.rs",
              "sha256": "666cc8b6cb7c7423f759b83be15f61fc1f224ca046bc8a695dbde637cfbf8d31",
              "kind": "design",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "Sn41",
          "label": "Reconcile measurement and trace counts",
          "description": "Compare live counts with complete records for the same conversion. Check trace output, inverses and set members separately.",
          "technical": "measure_levels.rs",
          "data": {
            "kind": "solution",
            "statement": "Compare live counts with complete records for the same conversion. Check trace output, inverses and set members separately.",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-cli/tests/measure_levels.rs",
              "sha256": "8249cf85b6bcaca0000f007f321093925352446405a8909df8c6bf21b933d20b",
              "kind": "design",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "Sn42",
          "label": "Check the archive before extraction",
          "description": "Read retained members against their bindings and refuse altered bytes or a conflicting destination.",
          "technical": "evidence.rs",
          "data": {
            "kind": "solution",
            "statement": "Read retained members against their bindings and refuse altered bytes or a conflicting destination.",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-cli/tests/evidence.rs",
              "sha256": "951b7b82b24dd4b82ca935f009bac2678faf1d6872b57803f652e69a9c8518f0",
              "kind": "design",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "Sn43",
          "label": "Evaluate an independent relation",
          "description": "Exercise a supplied comparator against a declared domain relation and its expected result. The producer’s own counts answer a different question.",
          "technical": "assurance_relation_api.rs",
          "data": {
            "kind": "solution",
            "statement": "Exercise a supplied comparator against a declared domain relation and its expected result. The producer’s own counts answer a different question.",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-build/tests/assurance_relation_api.rs",
              "sha256": "25477cb3358a44ade937a38416c401a5af46368aaa26165e0163317985c5a249",
              "kind": "design",
              "class": "technical_check"
            }
          }
        }
      ],
      "edges": [
        {
          "id": "L-G32-Sn40",
          "from": "G32",
          "to": "Sn40",
          "relation": "supported_by"
        },
        {
          "id": "L-G32-Sn41",
          "from": "G32",
          "to": "Sn41",
          "relation": "supported_by"
        },
        {
          "id": "L-G32-Sn42",
          "from": "G32",
          "to": "Sn42",
          "relation": "supported_by"
        },
        {
          "id": "L-G32-Sn43",
          "from": "G32",
          "to": "Sn43",
          "relation": "supported_by"
        }
      ],
      "notes": [
        "[crates/regen-cli/tests/evidence_levels.rs](../assets/source/crates/regen-cli/tests/evidence_levels.rs.txt)",
        "[crates/regen-cli/tests/measure_levels.rs](../assets/source/crates/regen-cli/tests/measure_levels.rs.txt)",
        "[crates/regen-cli/tests/evidence.rs](../assets/source/crates/regen-cli/tests/evidence.rs.txt)",
        "[crates/regen-build/tests/assurance_relation_api.rs](../assets/source/crates/regen-build/tests/assurance_relation_api.rs.txt)"
      ]
    }
  ]
}
```

### Check the targets in a measured model

[Sn8](#doc-diagram-1-view-argument-G3-node-Sn8) illustrates the difference between coverage and correctness. In one ReqIF-to-SysML v2 conversion, the development build mapped 447 of 1,285 typed values. Of the 305 mapped names and scalars, 266 matched by canonical text. The [mapping](../examples/transformations/inputs/requirements/projects/medical/mapping.json) selects verification links but excludes one run and its four `passed` links.

Swapping two targets would leave the link count unchanged. Open the installed model in the receiving tool and compare each verification and requirement ID pair with the source.

Match the executable digest and version in the [build record](../examples/transformations/measurement-build.json) to the producer in the [measurement packet](../examples/transformations/README.md#measurement-files), then compare the packet's copy of `regen-metrics.json` with Sn8. The metrics file alone does not identify the executable. [GMeasure](#doc-diagram-1-view-argument-G3-node-GMeasure) calls for a separate measurement and independent comparison on the 2.1 release build.

### Check it yourself

The `regen-diagram` block above is the case shipped in this repository. The guide build checks the diagram's structure and compares each solution digest with both the archived source and the copy its note links to.

To repeat the check, use Python 3.11 or newer, the checkout's pinned Rust 1.100.1 and a native linker. From the repository root, fetch the locked dependencies once while online, then build the guide offline. If `target/checked-guide` already exists, replace that path in the command with a new output directory.

```sh
cargo fetch --locked
python3 scripts/documentation.py --profile guide --output target/checked-guide
```

## Scope and open challenges

The [assumptions of use](assumptions.md) apply at different steps of the argument. A3 concerns interpretation by the receiving application ([RG-AoU-1](assumptions.md#ID-RG-AoU-1)). A4 separates trust in authored content ([RG-AoU-2](assumptions.md#ID-RG-AoU-2)) from control of the host ([RG-AoU-3](assumptions.md#ID-RG-AoU-3)) and selection of rules and code ([RG-AoU-4](assumptions.md#ID-RG-AoU-4)).

For reuse, A2 depends on complete input declarations ([RG-AoU-5](assumptions.md#ID-RG-AoU-5)). A1 limits the claims to the fixtures they cover ([RG-AoU-6](assumptions.md#ID-RG-AoU-6)). A historical result belongs to the build that produced it.

A round trip can undo a forward error (CG4), and a model can retain the right number of links but connect the wrong requirements (CG5). Compare the measured file with the installed product (CG6) and follow the rebuilt page's references to the current assets (CG7).

Six open challenges concern incremental builds. The host can omit an input from a provider's declaration, and the tests cover only some node kinds. API source pages can depend on the build directory. The cache key omits some environment and procedure inputs. The documentation tests leave the cache integration open, and reuse can differ from a cold build with another job order.

Two more concern the cross on a defeated GSN relation: it can extend beyond a short segment, and the placement test permits that result. The separate six-bend objection, CG2, has an answer: CCSn1 checks every relation in the complete example.

The [task map](map.md) lists additional commands and integrations. Use the [release checks](agents/qualification.md#release-checks) to select native checks for a particular build. Multi-megabyte complete ZIP writing time remains [unmeasured for general use](workload-size.md); the workload measurements describe their own inputs.

## Cited files

- CI: [`ci.yml`](../.github/workflows/ci.yml).
- evidence: [`2.0.0-commands.json`](../docs/evidence/2.0.0-commands.json), [`2.0.0-hosted.json`](../docs/evidence/2.0.0-hosted.json).
- regen-build: [`baseline.rs`](../crates/regen-build/tests/baseline.rs), [`memo.rs`](../crates/regen-build/tests/memo.rs).
- regen-cli: [`formats.rs`](../crates/regen-cli/tests/formats.rs), [`incremental.rs`](../crates/regen-cli/tests/incremental.rs), [`mcp_parity.rs`](../crates/regen-cli/tests/mcp_parity.rs), [`offline.rs`](../crates/regen-cli/tests/offline.rs), [`site.rs`](../crates/regen-cli/tests/site.rs), [`trace_chain.rs`](../crates/regen-cli/tests/trace_chain.rs).
- regen-formats: [`json.rs`](../crates/regen-formats/tests/json.rs), [`measure.rs`](../crates/regen-formats/tests/measure.rs), [`reqif.rs`](../crates/regen-formats/tests/reqif.rs), [`sysml.rs`](../crates/regen-formats/tests/sysml.rs).
- regen-render: [`graph_layout.rs`](../crates/regen-render/src/diagram/graph_layout.rs), [`routing.rs`](../crates/regen-render/src/diagram/routing.rs), [`tests.rs`](../crates/regen-render/src/diagram/tests.rs), [`html_inert.rs`](../crates/regen-render/tests/html_inert.rs).
- docs: [`documentation.md`](../docs/agents/documentation.md), [`operations.md`](../docs/agents/operations.md).
- examples: [`measure-json-to-toml.json`](../examples/transformations/expected/measure-json-to-toml.json), [`regen-metrics.json`](../examples/transformations/inputs/requirements/projects/medical/measure/model/regen-metrics.json).
- scripts: [`documentation_cache.py`](../scripts/documentation_cache.py), [`test_documentation.py`](../scripts/test_documentation.py), [`test_documentation_cache.py`](../scripts/test_documentation_cache.py).

### Additional 2.1 checks

- Sites and guides: [Copy and compact site assets](../crates/regen-cli/tests/site_copies.rs), [Resolve libraries and guide shells](../crates/regen-cli/tests/site_components.rs), [Generate responsive images](../providers/site-images/tests/site_images.rs).
- Browser: [Load the browser model](../crates/regen-state/tests/browser.test.mjs), [Isolate worker calls](../crates/regen-dev/tests/dash_browser/model-worker.test.mjs).
- File conversions: [Refuse a malformed last record](../crates/regen-cli/tests/plain_stream.rs), [Read streamed SQL rows](../crates/regen-cli/tests/sql.rs), [Keep packed attachments with the document](../crates/regen-cli/tests/reqifz.rs).
- Records and comparisons: [Compare conversions across levels](../crates/regen-cli/tests/evidence_levels.rs), [Reconcile measurement and trace counts](../crates/regen-cli/tests/measure_levels.rs), [Check the archive before extraction](../crates/regen-cli/tests/evidence.rs), [Evaluate an independent relation](../crates/regen-build/tests/assurance_relation_api.rs).
