<!-- SPDX-License-Identifier: Apache-2.0 -->
# Read the assurance case

Start the [assurance case](glossary.md#assurance-case) at G1, the claim about ReGen on its three tested environments. C1 names the systems; G28 says which suites CI runs on all three and which on fewer. Follow [G2, the conversion argument](#doc-diagram-1-view-argument-G2), to G9, which distinguishes expected counts from tested measurements: [Sn3](#doc-diagram-1-view-argument-G2-node-Sn3) gives the [expected counts for the JSON-to-TOML example](../examples/transformations/expected/measure-json-to-toml.json); [Sn4](#doc-diagram-1-view-argument-G2-node-Sn4) tests measured counts against a separate expectation for the landing example.

## Read the case

Open a [goal](glossary.md#goal) to follow its support. Each [solution](glossary.md#solution) gives the file it cites and its digest. Use **Case key → Open challenge** to find the eight open [challenges](glossary.md#challenge), or **Diagram** to see the same argument drawn.

```regen-diagram
{
  "format": "regen.diagram/1",
  "id": "regen",
  "title": "ReGen assurance case",
  "description": "ReGen 2.0 on its three tested environments",
  "root": "argument-G1",
  "views": [
    {
      "id": "argument-G1",
      "title": "ReGen assurance case",
      "description": "ReGen 2.0 converts, measures, traces and documents as its guide describes on its three tested environments.",
      "size": "fit",
      "layout": {
        "kind": "assurance_case"
      },
      "nodes": [
        {
          "id": "G1",
          "label": "ReGen 2.0 converts, measures, traces and documents as its guide describes on…",
          "description": "ReGen 2.0 converts, measures, traces and documents as its guide describes on its three tested environments.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "ReGen 2.0 converts, measures, traces and documents as its guide describes on its three tested environments.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          },
          "child": "tested-environments",
          "focal": true
        },
        {
          "id": "S1",
          "label": "Argue from the six capabilities with goals below",
          "description": "Examine conversion, measurement and tracing; requirements profiles; site and report builds; GSN notation and example layouts; CLI and MCP agreement on the tested operations and an offline CLI run; and output installation.",
          "technical": "",
          "data": {
            "kind": "strategy",
            "statement": "Examine conversion, measurement and tracing; requirements profiles; site and report builds; GSN notation and example layouts; CLI and MCP agreement on the tested operations and an offline CLI run; and output installation.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "G2",
          "label": "Conversions between the supported formats preserve values and report what they…",
          "description": "Conversions between the supported formats preserve values and report what they change or lose.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "Conversions between the supported formats preserve values and report what they change or lose.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          },
          "child": "argument-G2"
        },
        {
          "id": "G3",
          "label": "What ReqIF to SysML v2 preserves is measured on one example",
          "description": "One retained measurement records what the ReqIF to SysML v2 conversion preserved for its example input. Profile tests check how each format represents requirements.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "One retained measurement records what the ReqIF to SysML v2 conversion preserved for its example input. Profile tests check how each format represents requirements.",
            "status": "supported",
            "undeveloped": false,
            "uninstantiated": false
          },
          "child": "argument-G3"
        },
        {
          "id": "G4",
          "label": "The tested HTML renders active content as inert text, and an…",
          "description": "The renderer turns active content in the HTML fixtures into inert text, and an incremental build writes what a cold build writes.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "The renderer turns active content in the HTML fixtures into inert text, and an incremental build writes what a cold build writes.",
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
          "label": "The CLI and MCP records agree on the tested inputs",
          "description": "The CLI and MCP server return the same record for the inputs and views in the parity tests. On Linux and macOS the CLI also runs the offline JSON installation example.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "The CLI and MCP server return the same record for the inputs and views in the parity tests. On Linux and macOS the CLI also runs the offline JSON installation example.",
            "status": "supported",
            "undeveloped": false,
            "uninstantiated": false
          },
          "child": "argument-G6"
        },
        {
          "id": "G22",
          "label": "Builds bind installed outputs and preserve them on refusal.",
          "description": "Builds bind installed outputs and preserve them on refusal.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "Builds bind installed outputs and preserve them on refusal.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          },
          "child": "argument-G22"
        },
        {
          "id": "C1",
          "label": "Tested environments with Rust 1.100.0",
          "description": "Tested environments, with Rust 1.100.0: Linux x86_64 (glibc 2.44 or later), Windows 11 x64 (build 26200 or later) and macOS 27 or later (Apple silicon). Hosted checks run in a Linux x86_64 container with glibc 2.44, on Windows Server 2025 x64 build 26100 and on macOS 27 on Apple silicon. Before release, a maintainer runs the checks on Windows 11 x64 build 26200 or later, outside the hosted workflow. G28 describes the workflow, not recorded runs. A retained record (Sn8) is one measurement, not one per system.",
          "technical": "",
          "data": {
            "kind": "context",
            "statement": "Tested environments, with Rust 1.100.0: Linux x86_64 (glibc 2.44 or later), Windows 11 x64 (build 26200 or later) and macOS 27 or later (Apple silicon). Hosted checks run in a Linux x86_64 container with glibc 2.44, on Windows Server 2025 x64 build 26100 and on macOS 27 on Apple silicon. Before release, a maintainer runs the checks on Windows 11 x64 build 26200 or later, outside the hosted workflow. G28 describes the workflow, not recorded runs. A retained record (Sn8) is one measurement, not one per system.",
            "status": "supported",
            "uninstantiated": false
          }
        },
        {
          "id": "C2",
          "label": "A cited test file is the verification design held in the repository; the case…",
          "description": "A cited test file is the verification design held in the repository; the case binds its exact bytes, not a run of it. The case argues structure and exact evidence bindings; the truth or sufficiency of an argument, Domain Acceptance and authority stay with their owners.",
          "technical": "",
          "data": {
            "kind": "context",
            "statement": "A cited test file is the verification design held in the repository; the case binds its exact bytes, not a run of it. The case argues structure and exact evidence bindings; the truth or sufficiency of an argument, Domain Acceptance and authority stay with their owners.",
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
        "Six capability goals open their own arguments. Open G1 for the test environments."
      ]
    },
    {
      "id": "tested-environments",
      "title": "Test suites on Linux, Windows and macOS",
      "description": "Which checks CI configures on each system.",
      "size": "fit",
      "layout": {
        "kind": "assurance_case"
      },
      "nodes": [
        {
          "id": "G28",
          "label": "CI suites shared across systems and their exceptions",
          "description": "On Linux x86_64 (glibc 2.44 container), Windows Server 2025 x64 (build 26100) and macOS 27 (Apple silicon), Native suite checks runs regen-default, regen-minimal, regen-optional-formats, regen-full, First-use examples, regen-node and regen-python. Linux only: library-msrv, Audit locked dependencies, Formatting and recorded lint sites, Build and check the guide, regen-embedded with Firefox, and the exact-case output test. Windows omits the offline installation test (G6, G21), unchanged-rebuild reuse tests (G17), API-cache tests (G27) and asset-source custody tests. A maintainer tests Windows 11 x64 build 26200 or later before release, outside this workflow.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "On Linux x86_64 (glibc 2.44 container), Windows Server 2025 x64 (build 26100) and macOS 27 (Apple silicon), Native suite checks runs regen-default, regen-minimal, regen-optional-formats, regen-full, First-use examples, regen-node and regen-python. Linux only: library-msrv, Audit locked dependencies, Formatting and recorded lint sites, Build and check the guide, regen-embedded with Firefox, and the exact-case output test. Windows omits the offline installation test (G6, G21), unchanged-rebuild reuse tests (G17), API-cache tests (G27) and asset-source custody tests. A maintainer tests Windows 11 x64 build 26200 or later before release, outside this workflow.",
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
              "sha256": "1fc2437a55d828ba972db678e1c881e078897da0554fbe3c16e861674f84898c",
              "kind": "design",
              "class": "design_record"
            }
          }
        },
        {
          "id": "G1",
          "label": "ReGen 2.0 converts, measures, traces and documents as its guide describes on…",
          "description": "ReGen 2.0 converts, measures, traces and documents as its guide describes on its three tested environments.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "ReGen 2.0 converts, measures, traces and documents as its guide describes on its three tested environments.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          },
          "focal": true
        }
      ],
      "edges": [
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
      "title": "Conversions between the supported formats preserve values…",
      "description": "Conversions between the supported formats preserve values and report what they change or lose.",
      "size": "fit",
      "layout": {
        "kind": "assurance_case"
      },
      "nodes": [
        {
          "id": "G2",
          "label": "Conversions between the supported formats preserve values and report what they…",
          "description": "Conversions between the supported formats preserve values and report what they change or lose.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "Conversions between the supported formats preserve values and report what they change or lose.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          },
          "focal": true
        },
        {
          "id": "S2",
          "label": "Check conversion fixtures, measurements and an element trace",
          "description": "Check the format regression tests and expected measurements, then follow one element through the JSON and TOML chain.",
          "technical": "",
          "data": {
            "kind": "strategy",
            "statement": "Check the format regression tests and expected measurements, then follow one element through the JSON and TOML chain.",
            "status": "in_progress",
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
          "description": "JSON normalization preserves the fixture values in the installed file. Converting a compatible JSON fixture to TOML and back gives the same values.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "JSON normalization preserves the fixture values in the installed file. Converting a compatible JSON fixture to TOML and back gives the same values.",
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
          "label": "Each supported format is qualified grammar-wide, beyond its passing cases.",
          "description": "Each supported format is qualified grammar-wide, beyond its passing cases.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "Each supported format is qualified grammar-wide, beyond its passing cases.",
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
              "sha256": "7fa9c4bfc1205085c56c215d103757501c3da02b7464e5f96e1d1d062c632b8c",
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
              "sha256": "c9b2511a2edb559dd03c2f2103954f53716355daebd10be8d82f6facca093b73",
              "kind": "design",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "Sn3",
          "label": "Independently authored JSON-to-TOML measurement expectation",
          "description": "Independently authored JSON-to-TOML measurement expectation",
          "technical": "measure-json-to-toml.json: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "Independently authored JSON-to-TOML measurement expectation",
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
              "sha256": "b94b20ce34ca0fbac3ee0ee365a79f3664f7d223974ef41967cc4e41229e10e4",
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
      "title": "What ReqIF to SysML v2 preserves is measured on one example",
      "description": "One retained measurement records what the ReqIF to SysML v2 conversion preserved for its example input. Profile tests check how each format represents requirements.",
      "size": "fit",
      "layout": {
        "kind": "assurance_case"
      },
      "nodes": [
        {
          "id": "G3",
          "label": "What ReqIF to SysML v2 preserves is measured on one example",
          "description": "One retained measurement records what the ReqIF to SysML v2 conversion preserved for its example input. Profile tests check how each format represents requirements.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "One retained measurement records what the ReqIF to SysML v2 conversion preserved for its example input. Profile tests check how each format represents requirements.",
            "status": "supported",
            "undeveloped": false,
            "uninstantiated": false
          },
          "focal": true
        },
        {
          "id": "S3",
          "label": "Check both profiles and the retained measurement",
          "description": "Check ReqIF and SysML v2 against their profile fixtures and read the retained measurement.",
          "technical": "",
          "data": {
            "kind": "strategy",
            "statement": "Check ReqIF and SysML v2 against their profile fixtures and read the retained measurement.",
            "status": "supported",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "G11",
          "label": "The ReqIF profile reads, refuses and spells requirements as its tests state.",
          "description": "The ReqIF profile reads, refuses and spells requirements as its tests state.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "The ReqIF profile reads, refuses and spells requirements as its tests state.",
            "status": "supported",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "G12",
          "label": "The SysML v2 textual requirements profile converts to and from JSON as its…",
          "description": "The SysML v2 textual requirements profile converts to and from JSON as its tests state.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "The SysML v2 textual requirements profile converts to and from JSON as its tests state.",
            "status": "supported",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "G14",
          "label": "One example project's ReqIF to SysML v2 measurement is retained",
          "description": "The ReqIF to SysML v2 conversion of one example project was measured and its record retained.",
          "technical": "observed",
          "data": {
            "kind": "goal",
            "statement": "The ReqIF to SysML v2 conversion of one example project was measured and its record retained.",
            "status": "supported",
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
          "label": "Retained measurement of one example project's ReqIF to SysML v2 conversion",
          "description": "Retained measurement record of one example project's ReqIF to SysML v2 conversion",
          "technical": "regen-metrics.json: observed_execution",
          "data": {
            "kind": "solution",
            "statement": "Retained measurement record of one example project's ReqIF to SysML v2 conversion",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "examples/transformations/inputs/requirements/projects/medical/measure/model/regen-metrics.json",
              "sha256": "02ffb4b190f1f9c0f5c070716e7656c4010736f715d2c99284a21df3ccee75e0",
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
        "[crates/regen-formats/tests/reqif.rs](../assets/source/crates/regen-formats/tests/reqif.rs.txt)",
        "[crates/regen-formats/tests/sysml.rs](../assets/source/crates/regen-formats/tests/sysml.rs.txt)",
        "[examples/transformations/inputs/requirements/projects/medical/measure/model/regen-metrics.json](../assets/source/examples/transformations/inputs/requirements/projects/medical/measure/model/regen-metrics.json)"
      ]
    },
    {
      "id": "argument-G4",
      "title": "Sites and reports build from their sources into inert…",
      "description": "The renderer turns active content in the HTML fixtures into inert text, and an incremental build writes what a cold build writes.",
      "size": "fit",
      "layout": {
        "kind": "assurance_case"
      },
      "nodes": [
        {
          "id": "G4",
          "label": "The tested HTML renders active content as inert text, and an…",
          "description": "The renderer turns active content in the HTML fixtures into inert text, and an incremental build writes what a cold build writes.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "The renderer turns active content in the HTML fixtures into inert text, and an incremental build writes what a cold build writes.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          },
          "focal": true
        },
        {
          "id": "S4",
          "label": "Argument over the site, renderer and incremental-build tests",
          "description": "Argument over the site, renderer and incremental-build tests",
          "technical": "",
          "data": {
            "kind": "strategy",
            "statement": "Argument over the site, renderer and incremental-build tests",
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
          "description": "The renderer turns active, network and foreign content in the HTML fixtures into inert text.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "The renderer turns active, network and foreign content in the HTML fixtures into inert text.",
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
          "id": "A2",
          "label": "Every compiled provider's declaration names every input the provider reads.",
          "description": "Every compiled provider's declaration names every input the provider reads.",
          "technical": "",
          "data": {
            "kind": "assumption",
            "statement": "Every compiled provider's declaration names every input the provider reads.",
            "status": "challenged",
            "uninstantiated": false
          }
        },
        {
          "id": "CG1",
          "label": "The incremental tests exercise only build-plan operations, installation and…",
          "description": "The incremental tests exercise only build-plan operations, installation and the documentation build with its API cache, not every node kind.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "The incremental tests exercise only build-plan operations, installation and the documentation build with its API cache, not every node kind.",
            "status": "planned",
            "undeveloped": false,
            "uninstantiated": false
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
              "sha256": "8ed89eef029414c33333326b6d39ddb8b271961dcfc650ee3feb36c3bd81aa1f",
              "kind": "design",
              "class": "design_record"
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
          "id": "L-CSn1-A2",
          "from": "CSn1",
          "to": "A2",
          "relation": "challenges"
        }
      ],
      "notes": [
        "3 Goal(s) open their own argument as a child view.",
        "[docs/agents/operations.md](../assets/source/docs/agents/operations.md.txt)"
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
              "sha256": "d50b5d4527ce057609b3c1a879e361cfb04c1be8aeeb9944941126dbe89fa6bf",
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
      "description": "The renderer turns active, network and foreign content in the HTML fixtures into inert text.",
      "size": "fit",
      "layout": {
        "kind": "assurance_case"
      },
      "nodes": [
        {
          "id": "G16",
          "label": "Active content in the HTML fixtures becomes inert text",
          "description": "The renderer turns active, network and foreign content in the HTML fixtures into inert text.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "The renderer turns active, network and foreign content in the HTML fixtures into inert text.",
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
          "label": "Memoisation tests of the build plan",
          "description": "Memoisation tests of the build plan",
          "technical": "memo.rs: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "Memoisation tests of the build plan",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-build/tests/memo.rs",
              "sha256": "a52c6d47376afca7797c17569a12d1424737dedc9ff99a432263790f32f9e182",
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
              "sha256": "38e32c89d1a5b29e2d6ff0eeec4abb7219540ad12fb260c06c03a808b3c53504",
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
          "label": "Every compiled provider's declaration names every input the provider reads.",
          "description": "Every compiled provider's declaration names every input the provider reads.",
          "technical": "",
          "data": {
            "kind": "assumption",
            "statement": "Every compiled provider's declaration names every input the provider reads.",
            "status": "challenged",
            "uninstantiated": false
          }
        },
        {
          "id": "CG1",
          "label": "The incremental tests exercise only build-plan operations, installation and…",
          "description": "The incremental tests exercise only build-plan operations, installation and the documentation build with its API cache, not every node kind.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "The incremental tests exercise only build-plan operations, installation and the documentation build with its API cache, not every node kind.",
            "status": "planned",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "CSn2",
          "label": "Documented difference of API source pages between cached and uncached build…",
          "description": "Documented difference of API source pages between cached and uncached build directories",
          "technical": "documentation.md: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "Documented difference of API source pages between cached and uncached build directories",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "docs/agents/documentation.md",
              "sha256": "e2d1180d2b767784370ce9490f2b1acfc85ae75f21beea6de778b13e5b596a03",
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
              "sha256": "95e7906bae39bce84b85b025489ef991c36047b4694290291aa31667d8f6079b",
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
              "sha256": "24b17475653fd5fed47319d97478b6080bbc01f5df3693c9e2e70c648a1e443a",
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
              "sha256": "8ed89eef029414c33333326b6d39ddb8b271961dcfc650ee3feb36c3bd81aa1f",
              "kind": "design",
              "class": "design_record"
            }
          }
        },
        {
          "id": "Sn20",
          "label": "API cache tests of the documentation scripts",
          "description": "API cache tests of the documentation scripts",
          "technical": "test_documentation_cache.py: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "API cache tests of the documentation scripts",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "scripts/test_documentation_cache.py",
              "sha256": "18c1f27a58b5b656de075374c135732c828d7af8dcd811349c4e99ca12219203",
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
          "label": "API cache tests of the documentation scripts",
          "description": "API cache tests of the documentation scripts",
          "technical": "test_documentation_cache.py: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "API cache tests of the documentation scripts",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "scripts/test_documentation_cache.py",
              "sha256": "18c1f27a58b5b656de075374c135732c828d7af8dcd811349c4e99ca12219203",
              "kind": "design",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "CSn2",
          "label": "Documented difference of API source pages between cached and uncached build…",
          "description": "Documented difference of API source pages between cached and uncached build directories",
          "technical": "documentation.md: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "Documented difference of API source pages between cached and uncached build directories",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "docs/agents/documentation.md",
              "sha256": "e2d1180d2b767784370ce9490f2b1acfc85ae75f21beea6de778b13e5b596a03",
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
              "sha256": "95e7906bae39bce84b85b025489ef991c36047b4694290291aa31667d8f6079b",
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
              "sha256": "24b17475653fd5fed47319d97478b6080bbc01f5df3693c9e2e70c648a1e443a",
              "kind": "design",
              "class": "technical_check"
            }
          }
        },
        {
          "id": "CG3",
          "label": "A reused API tree can differ from a cold build of the same inputs under…",
          "description": "A reused API tree can differ from a cold build of the same inputs under another Cargo job order or from an empty build directory, since the rustdoc and Cargo behaviour G27 rests on is inferred from built trees and was observed only in one cold and cached pair per API scope and two warm deploy-profile runs.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "A reused API tree can differ from a cold build of the same inputs under another Cargo job order or from an empty build directory, since the rustdoc and Cargo behaviour G27 rests on is inferred from built trees and was observed only in one cold and cached pair per API scope and two warm deploy-profile runs.",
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
          "description": "The centre of the defeated cross sits 14 px past the midpoint of the relation’s longest segment, in the direction of travel. On a segment shorter than 28 px the centre lies past the end; on one shorter than 40 px part of the 12 px cross does. That end is a bend unless the segment is the relation’s last.",
          "technical": "routing.rs: evidence_linked",
          "data": {
            "kind": "solution",
            "statement": "The centre of the defeated cross sits 14 px past the midpoint of the relation’s longest segment, in the direction of travel. On a segment shorter than 28 px the centre lies past the end; on one shorter than 40 px part of the 12 px cross does. That end is a bend unless the segment is the relation’s last.",
            "status": "supported",
            "uninstantiated": false,
            "evidence": {
              "path": "crates/regen-render/src/diagram/routing.rs",
              "sha256": "733ec719a9c8c9e4ee779fcd7394c00c3855f64307dcffc574859538d608e6a9",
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
              "sha256": "04ffc96ddfcd4d038ab282611cc7604d800f4d7f0b3752d9b1216ed8e10a5e6a",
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
              "sha256": "c415d733733fce75c27d6fbe20a77c6733f190e770a41cd8bb2c50982185346f",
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
              "sha256": "04ffc96ddfcd4d038ab282611cc7604d800f4d7f0b3752d9b1216ed8e10a5e6a",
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
              "sha256": "c415d733733fce75c27d6fbe20a77c6733f190e770a41cd8bb2c50982185346f",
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
      "title": "The CLI and MCP records agree on the tested inputs",
      "description": "The CLI and MCP server return the same record for the inputs and views in the parity tests. On Linux and macOS the CLI also runs the offline JSON installation example.",
      "size": "fit",
      "layout": {
        "kind": "assurance_case"
      },
      "nodes": [
        {
          "id": "G6",
          "label": "The CLI and MCP records agree on the tested inputs",
          "description": "The CLI and MCP server return the same record for the inputs and views in the parity tests. On Linux and macOS the CLI also runs the offline JSON installation example.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "The CLI and MCP server return the same record for the inputs and views in the parity tests. On Linux and macOS the CLI also runs the offline JSON installation example.",
            "status": "supported",
            "undeveloped": false,
            "uninstantiated": false
          },
          "focal": true
        },
        {
          "id": "S6",
          "label": "Argument over the frontend parity rows and the offline command tests",
          "description": "Argument over the frontend parity rows and the offline command tests",
          "technical": "",
          "data": {
            "kind": "strategy",
            "statement": "Argument over the frontend parity rows and the offline command tests",
            "status": "supported",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "G20",
          "label": "The MCP parity fixtures match the command output",
          "description": "For each operation and view in the parity tests, the MCP tool returns the same record bytes as the command.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "For each operation and view in the parity tests, the MCP tool returns the same record bytes as the command.",
            "status": "supported",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "G21",
          "label": "The CLI runs the offline JSON installation example",
          "description": "The executable reports its version and help; on Linux and macOS it installs the offline JSON example and verifies the installed inventory.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "The executable reports its version and help; on Linux and macOS it installs the offline JSON example and verifies the installed inventory.",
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
              "sha256": "286af9dcd5f41c56fd2b0e6a788bbd02f48c70a370e1050359b6a51a61be2a36",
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
              "sha256": "c298492903defec8d2fd6c29bad49f204ee1df1cf915eeacbac200a07acbd36e",
              "kind": "design",
              "class": "technical_check"
            }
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
        }
      ],
      "notes": [
        "[crates/regen-cli/tests/mcp_parity.rs](../assets/source/crates/regen-cli/tests/mcp_parity.rs.txt)",
        "[crates/regen-cli/tests/offline.rs](../assets/source/crates/regen-cli/tests/offline.rs.txt)"
      ]
    },
    {
      "id": "argument-G22",
      "title": "Builds bind installed outputs and preserve them on refusal.",
      "description": "Builds bind installed outputs and preserve them on refusal.",
      "size": "fit",
      "layout": {
        "kind": "assurance_case"
      },
      "nodes": [
        {
          "id": "G22",
          "label": "Builds bind installed outputs and preserve them on refusal.",
          "description": "Builds bind installed outputs and preserve them on refusal.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "Builds bind installed outputs and preserve them on refusal.",
            "status": "in_progress",
            "undeveloped": false,
            "uninstantiated": false
          },
          "focal": true
        },
        {
          "id": "S7",
          "label": "Argument over the build tests, naming the recorded-run gaps",
          "description": "Argument over the build tests, naming the recorded-run gaps",
          "technical": "",
          "data": {
            "kind": "strategy",
            "statement": "Argument over the build tests, naming the recorded-run gaps",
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
          "label": "Installed files are bound and failures preserve the previous output",
          "description": "Installation hashes each installed file and detects tampering. Failed or incomplete installation preserves the previous output in the fixtures. An interruption after renaming the old output leaves an explicit finish or restore choice.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "Installation hashes each installed file and detects tampering. Failed or incomplete installation preserves the previous output in the fixtures. An interruption after renaming the old output leaves an explicit finish or restore choice.",
            "status": "supported",
            "undeveloped": false,
            "uninstantiated": false
          }
        },
        {
          "id": "G25",
          "label": "Every documented example and verification command has a recorded pass.",
          "description": "Every documented example and verification command has a recorded pass.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "Every documented example and verification command has a recorded pass.",
            "status": "planned",
            "undeveloped": true,
            "uninstantiated": false
          }
        },
        {
          "id": "G26",
          "label": "A hosted CI run records a pass for the 2.0.0 feature matrix.",
          "description": "A hosted CI run records a pass for the 2.0.0 feature matrix.",
          "technical": "design_goal",
          "data": {
            "kind": "goal",
            "statement": "A hosted CI run records a pass for the 2.0.0 feature matrix.",
            "status": "planned",
            "undeveloped": true,
            "uninstantiated": false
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
              "sha256": "12a36bd249ab97b38e32f067eafeea63538abd305fb45b68e267a1f3587d0fef",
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
              "sha256": "12a36bd249ab97b38e32f067eafeea63538abd305fb45b68e267a1f3587d0fef",
              "kind": "design",
              "class": "technical_check"
            }
          }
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
        }
      ],
      "notes": [
        "2 undeveloped element(s) in this view: each is a recorded gap.",
        "[crates/regen-build/tests/baseline.rs](../assets/source/crates/regen-build/tests/baseline.rs.txt)"
      ]
    }
  ]
}
```

## Check it yourself

The `regen-diagram` block above is the case shipped in this repository. The guide build checks the diagram's structure and compares each solution digest with both the archived source and the copy its note links to. To repeat the check, use Python 3.11 or newer, Rust 1.100.0 and a native linker. From the repository root, fetch the locked dependencies once while online, then build the guide offline. If `target/checked-guide` already exists, replace that path in the command with a new output directory.

```sh
cargo fetch --locked
python3 scripts/documentation.py --profile guide --output target/checked-guide
```

This case has eight open challenges. Six are on incremental builds: the unchecked declarations of compiled providers (against the assumption A2), the node kinds the tests do not exercise, and, against the API cache, the build-directory dependence of API source pages, the environment variables and the producing procedure its key does not bind, the documentation-script tests that leave the cache wiring untested, and the possibility that a reused tree differs from a cold build under another job order or from an empty build directory, since the rustdoc and Cargo behaviour it rests on is inferred from built trees.

Two are on rendering: the cross that marks a defeated relation can extend past the end of the line segment it sits on, and the placement test accepts that. One challenge is defeated: CG2 says the complete GSN example exceeds six bends on a relation and is exempt from the test. CCSn1 answers it: the bend-budget test draws that example and checks every relation against the six-bend limit.

The [task map](map.md) includes paths outside this argument. Specification imports (`regen requirement-set`) and tool report imports (`regen map`) are in the default build and implemented for the documented examples. G8 converts one compatible JSON fixture to TOML and back with two `regen convert` calls. The case does not cover the `regen roundtrip --from json --via toml` command or the starter preview workflow end to end. The case has no goal or evidence for Sphinx-Needs. The JSON and TOML chain trace does not qualify byte tracing in general: trace record shapes may change between releases. Markdown guides and diagrams are implemented in the default build; the API-cache and GSN goals do not cover guide authoring or all diagram layouts. The bend-budget test does not draw this page’s own views. See the [release notes](release.md) for the status of each path.

The case makes no claim about CSV, XML, XHTML, CommonMark and HTML conversion, SysML API arrays, the all-features CLI, release archives and image, installing ReGen or recovering outside the tested build fixtures, or guide figures drawn from retained records; see [Qualification and testing](agents/qualification.md#release-checks) for their checks.

A test file shows what the test checks. For a record of a run, look for the result from the system and build you intend to use.

### Cited files

- CI: [`ci.yml`](../.github/workflows/ci.yml).
- regen-build: [`baseline.rs`](../crates/regen-build/tests/baseline.rs), [`memo.rs`](../crates/regen-build/tests/memo.rs).
- regen-cli: [`formats.rs`](../crates/regen-cli/tests/formats.rs), [`incremental.rs`](../crates/regen-cli/tests/incremental.rs), [`mcp_parity.rs`](../crates/regen-cli/tests/mcp_parity.rs), [`offline.rs`](../crates/regen-cli/tests/offline.rs), [`site.rs`](../crates/regen-cli/tests/site.rs), [`trace_chain.rs`](../crates/regen-cli/tests/trace_chain.rs).
- regen-formats: [`json.rs`](../crates/regen-formats/tests/json.rs), [`measure.rs`](../crates/regen-formats/tests/measure.rs), [`reqif.rs`](../crates/regen-formats/tests/reqif.rs), [`sysml.rs`](../crates/regen-formats/tests/sysml.rs).
- regen-render: [`graph_layout.rs`](../crates/regen-render/src/diagram/graph_layout.rs), [`routing.rs`](../crates/regen-render/src/diagram/routing.rs), [`tests.rs`](../crates/regen-render/src/diagram/tests.rs), [`html_inert.rs`](../crates/regen-render/tests/html_inert.rs).
- docs: [`documentation.md`](../docs/agents/documentation.md), [`operations.md`](../docs/agents/operations.md).
- examples: [`measure-json-to-toml.json`](../examples/transformations/expected/measure-json-to-toml.json), [`regen-metrics.json`](../examples/transformations/inputs/requirements/projects/medical/measure/model/regen-metrics.json).
- scripts: [`documentation_cache.py`](../scripts/documentation_cache.py), [`test_documentation.py`](../scripts/test_documentation.py), [`test_documentation_cache.py`](../scripts/test_documentation_cache.py).

## Next

[Run ReGen: commands, MCP tools and skills](commands.md): choose the command, tool or skill for your task.
