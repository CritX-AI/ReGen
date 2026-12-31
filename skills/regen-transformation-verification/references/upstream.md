# Upstream conformance

A parser suite checks the named input profile. It does not check the intended output of a conversion.

## Use upstream conformance only for its applicable contract

Read `docs/agents/formats.md`, “Upstream suites and source inventory”, “Commands”, and “Composition and other profiles”. The suites are pinned, not carried: `crates/regen-formats/tests/upstream` holds `sources.json`, each `cases.json` and `files.json` and the `NOTICE`, and no upstream file; preserve them, with their source/oracle lengths/hashes, licenses and attributions. `python3 scripts/materialize_upstream.py` downloads the pinned archives and verifies every file into `.regen-upstream/`; it is the one network step and a routine part of verification. Without a materialization the suite tests are ignored: unobserved cells, not passes.

| Pinned source | Required accounting and oracle boundary |
| --- | --- |
| [JSONTestSuite 1ef36fa](https://github.com/nst/JSONTestSuite/tree/1ef36fa01286573e846ac449e8683f8833c5b26a) | 318 parsing inputs; keep `y_`, `n_`, and implementation-defined `i_` classifications separate from the selected unique-name/resource profile. |
| [yaml-test-suite 6ad3d2c](https://github.com/yaml/yaml-test-suite/tree/6ad3d2c62885d82fc349026c136ef560838fdf3d) | 402 selected inputs; retain upstream versus profile rejection and typed/event expectations. The documented JEF9/02 and L24T/01 physical-EOF conflicts remain two held mismatches: 400 matched / 2 held / 402 selected is not 402 passes or full YAML conformance. |
| [toml-test v2.1.0 / 08ed869](https://github.com/toml-lang/toml-test/tree/08ed8697864548b3cdb4b8decbf496bef47e1c82) | 680 TOML inputs and 214 valid typed JSON oracles; oracle files are not 214 additional cases. Binary64/nanosecond upstream comparison does not establish exact-number/arbitrary-fraction preservation. |
| [CommonMark 0.31.2 / 9103e34](https://github.com/commonmark/commonmark-spec/tree/9103e341a973013013bb1a80e13567007c5cef6f) | 652 examples with independently supplied expected HTML; retain original spec references and CC-BY-SA notices. HTML-tree comparison and strict HTML-byte comparison are different relations. Neither establishes browser layout/script behavior. |
| csv-spectrum d30e80f | 11 of 12 CSV pairs match the upstream objects; `location_coordinates` is refused as `csv_quote`. This does not establish spreadsheet interoperability. |
| W3C XML Conformance Test Suite 20130923 | Checks selected cases against the UTF-8 XML profile, not DTD or schema validity. |

To run one suite, use `python3 scripts/materialize_upstream.py --suite NAME` with the name below, then its test command under the workspace's Cargo guard:

| Name | Test command |
| --- | --- |
| `json` | `cargo test -p regen-formats --features json --test upstream json_test_suite -- --ignored --exact` |
| `yaml` | `cargo test -p regen-formats --features json,yaml --test upstream yaml_test_suite_selected_core_profile -- --ignored --exact` |
| `toml` | `cargo test -p regen-formats --features json,toml --test upstream toml_oracle::toml_test_1_1_decoding -- --ignored --exact` |
| `commonmark` | `cargo test -p regen-render --features html --test upstream_commonmark -- --ignored` |
| `csv-spectrum` | `cargo test -p regen-formats --features json,csv --test upstream csv_spectrum -- --ignored --exact` |
| `xml` | `cargo test -p regen-formats --features xml --test upstream_xml -- --ignored` |

When the toolchain and dependencies are available, run the pinned suites through the project's bounded runner instead of bare Cargo lines:

```sh
python3 scripts/materialize_upstream.py
python3 scripts/native_ci.py conformance --target x86_64-unknown-linux-gnu \
  --output "$SCRATCH/upstream-conformance"
```

Use the host target and a new output directory. The runner verifies the materialization offline, runs the format, CommonMark and HTML suites with one test thread, and retains bounded logs and `CHECKS.json` (`regen.native-checks/1`). Each suite has a 30-minute deadline.

`conformance` runs `yaml_held_upstream_oracles_known_differences` and passes `--skip yaml_held_upstream_oracles_strict_upstream_equality`. The receipt names both tests and the held IDs `yaml-test-suite/JEF9/02` and `yaml-test-suite/L24T/01`. The first test requires the pinned physical EOF results to differ from upstream. Run the separate equality check only to investigate those differences.

The runner still compiles and tests with Cargo: where the workspace's instructions route Cargo through a validation guard or a job limit, start it through that guard, and run a single suite from `docs/agents/formats.md`, “Commands”, the same way. Never start it beside another validation. No built `regen` command runs these suites.

These do not cover every profile. JSONL/frontmatter use explicitly declared composition rules; HTML/Tera use the owning `crates/regen-render/README.md` inventory. A string encoder is not a CSS/JavaScript parser and cannot claim WPT/Test262 runtime conformance. Opaque copy needs exact byte custody, not a language grammar suite. The streaming formats `conformance` example's normalized relation is correlated and its strict HTML-byte check is not the typed upstream integration or HTML-tree test.
