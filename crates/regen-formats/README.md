<!-- SPDX-License-Identifier: Apache-2.0 -->
# `regen-formats`

> [!NOTE]
> This package is the format library in the ReGen suite. For the `regen` command, install [`regen-cli`](../regen-cli/README.md) with `cargo install --locked regen-cli`. See the [installation guide](https://regen.critx.ai/guide/start/#install).

Select a format profile to read, write or compare structured data and markup.
Each reader retains its own value model, including exact JSON numbers. To
locate values in the original bytes, use the profile's source-unit extractor.

The library enables no features by default. Select the features for both
ends of a conversion and any intermediate formats.

| Feature | Selected route |
| --- | --- |
| `json` | Unique-key UTF-8 JSON with exact numeric tokens and borrowed source views |
| `foundation` | [Foundation 0.4.0 projections](../../docs/formats.md#critx-foundation) for `record`, `inventory`, `packet`, `plan`, `policy`, `test-discovery`, `assurance-case` (GSN `/2`) and `examination`. The `add-bundle` reader accepts `critx.add-bundle/2` and `critx.add-bundle/1` using [Apache-2.0 constraints](NOTICE) without linking Foundation. |
| `jsonl` | Ordered physical-line JSON records; selects JSON |
| `csv`, `tsv` | Ordered string fields in CSV and TSV. Exchange rows with JSON Lines, JSON arrays, TOML `[[records]]` or SQL dumps. The `tsv` feature selects `csv`, which supplies both readers. |
| `yaml` | YAML core values with string keys. Use `yaml::DocumentStream` for up to 256 documents, each with its own anchors. |
| `toml` | Selected TOML 1.1 operations; selects JSON and pinned TOML dependencies |
| `markdown`, `html-convert` | CommonMark with rectangular pipe tables and bounded AsciiDoc (`asciidoc`). Add `html-convert` for HTML fragment exchange. |
| `frontmatter` | Explicitly selected YAML/TOML metadata framing with a CommonMark body |
| `xml`, `xhtml` | Ordered XML trees in JSON. The `xhtml` feature includes `xml` and checks the XHTML profile. |
| `sql` | PostgreSQL and SQLite dump profiles. [Ordered table exchange](../../docs/formats.md#exchange-one-ordered-table) uses CSV directly and routes TSV through CSV. |
| `reqif`, `rst` | ReqIF and Sphinx-Needs (`rst-needs`, `needs-json`). Combine `rst` and `markdown` for plain reStructuredText (`rst`) conversions with CommonMark and AsciiDoc. |
| `sysml`, `sysml-json` | SysML v2 text and API element arrays |
| `requirement-set` | Extract requirements from Markdown tables into `regen.requirement-set/1`. |
| `workload` | Ten bidirectional deployment profiles share `critx.workload-spec/2`. The four-tier `critx.workload-review/2` records field dispositions. Rollout analysis checks `OrchestratorRollout` availability bounds. Combine with `foundation` to [derive `critx-cert-policy/1`](../../docs/deployment-audit.md#derive-deterministic-critx-cert-policies) from pinned deployments. |
| `report-map` | [Offline report readers](../../docs/report-mapping.md) for LCOV, Cobertura, LLVM-cov, GCC JSON, Open Test Reporting, CycloneDX 1.6, Kani and CBMC, plus mappings for Clippy, SARIF 2.1.0 and JUnit XML. XML readers also need `xml`. |

All crate features and what they enable: [Feature sets and builds](https://regen.critx.ai/guide/agent-features/).

## Use the profile, not the filename

Check `Profile` for the implemented routes and which ones this build includes.
For example, `json::Document` keeps exact decimal values and original byte
coordinates without converting through `serde_json::Value`. `source_units`
streams the source inventory to your visitor. Count lexical leaves when
reconciling the bytes; parent syntax nodes and typed roots overlap those
leaves. Malformed and unsupported inputs retain their distinct dispositions.

Use `provider` to supply a provider and select the parser, extractor and
comparator separately. The package supplies `CONFIG_SCHEMA_BYTES`,
`RESULT_SCHEMA_BYTES`, `CONVERSION_SCHEMA_BYTES` and `LOSS_SCHEMA_BYTES`
directly; they are not network schema locations.

### Resolve occurrences against the original bytes

Contextual mapping accepts full frozen unit and disposition reports or their
lossless compact-v2 representations. Before resolving occurrence references,
the mapper re-extracts the source and output. Artifact dictionaries and complete
unit identities must match those independent ledgers. Only the declared role or
display alias may change in transit; identity, profile and bytes must match.

Keep the producer's original report bytes as evidence. A checked loss produces
a separate full logical disposition report. Malformed references, reassigned
owners or missing occurrences prevent publication of checked mappings or loss
authorization.

## Rule tables, format models and metrics

Inspect a checked conversion's rules with `rules::all` or `rules::adapter`
(`regen.adapter-rules/2`, `rules::SCHEMA_BYTES`). For a supplied table, use
`rules::Table` with `conflicts` and `check`. Tables describe conversions for
readers and tools; the converter does not consult them.

`model` lists the typed-value kinds a profile's extractor emits and assigns
each a format-neutral class (`regen.format-model/2`, `model::SCHEMA_BYTES`).
`model::declared_beside` selects the model for a profile and its conversion
peer. Models cover JSON, JSON Lines, YAML, TOML, CSV, TSV, SQL dumps (`sql-pg`
and `sql-sqlite`), CritX Foundation and CERT records, deployment profiles and
requirements formats. Markup models cover HTML, XML, XHTML, AsciiDoc and plain
reStructuredText. CommonMark has markup kinds beside HTML, AsciiDoc or plain RST.

Choose a `measure` operation according to the artifacts you have:

| Task | API |
| --- | --- |
| Measure an executed conversion or record a refusal | `measure::conversion` or `measure::refusal` |
| Compare a source with a supplied candidate | `measure::pair`; each side can use a reader or a caller's list (`measure::elements`, `regen.element-list/1` and `regen.rule-trace/2`) |
| Compare with an expected output | `measure::agreement` |
| Check round-trip and normal-form relations | `measure::laws` |
| Measure a frozen population | `measure::set` (`regen.measure-cases/2`, `measure::CASES_SCHEMA_BYTES`) |
| Follow elements through a transformation | `measure::trace` with deterministic reduction |

Read each count with its denominator, basis, scope and checker. There is no
composite score. When host and adapter share the profile's parser, the checks
are correlated; look for `correlated_parser`. Counts over a supplied list
carry `checked_by: declared`; the host cannot establish that the list is
complete. `regen-core` defines the records, which may change between releases.
See [transformation metrics](../../docs/agents/metrics.md) for definitions,
commands and the scope of each check.

## Normalization is not preservation proof

Keep the original and normalized artifacts under distinct identities.
Check the policies and losses for syntax and trivia changes, alias expansion,
reference resolution and cross-format conversion. For example, conversion
from YAML or TOML to JSON rejects unsupported relations rather than inventing
a JSON type.

Use the [format profiles and pinned corpora](../../docs/agents/formats.md) for
normative populations and known disagreements, and the
[ordinary commands](../../docs/agents/cli.md#normalize-and-convert) for
real consumer invocations. The documentation site's `regen-docs-markdown/1`
adapter separately enables tables, strikethrough and task lists; it does **not**
change or qualify this crate's generic CommonMark profile.

Five [bounded Kani harnesses](../../docs/agents/qualification.md#bounded-rust-checks)
check the table and route implementations. Three in `src/csv_record/grammar/proofs.rs`
cover TSV cell and table admission and rectangular round trips. Two in
`src/route/formal.rs` check route composition and intermediate path capacity.
The [Lean 4.33.0 correspondence replay](../../docs/agents/qualification.md#lean-agreement)
compares CLI results with model predictions for selected inputs, including
accepted tables and refusals.

## Upstream conformance suites

The crate is tested against JSONTestSuite, yaml-test-suite, toml-test and the
CommonMark 0.31.2 specification examples. **The repository pins these suites
and carries none of their files.** `tests/upstream/` holds the pins: source
repository, exact revision, archive URL and SHA-256, license and attribution
in [`sources.json`](tests/upstream/sources.json), the size and SHA-256 of every
file used in each `files.json`, ReGen's case selection in each `cases.json`,
and the [`NOTICE`](tests/upstream/NOTICE).

Materialize once, then run offline, from the repository root:

```sh
python3 scripts/materialize_upstream.py
cargo test --locked --offline -p regen-formats --all-features --test upstream -- \
  --ignored --skip yaml_held_upstream_oracles_strict_upstream_equality
```

The first command downloads and verifies the archives, then writes the files
into the git-ignored `.regen-upstream/` directory. Subsequent runs verify every
file offline. Without these files, `cargo test` reports each suite as ignored
and gives the materialization command as the reason. `tests/upstream_pins.rs`
always checks the pins. See [upstream suites](../../docs/agents/formats.md#upstream-suites-and-source-inventory)
for counts, held cases and materialization rules.

To reconstruct the YAML fork's patch and manifest, materialize the pinned archives with `python3 scripts/materialize_upstream.py --suite crates`, then run `python3 crates/regen-formats/source-provenance/regenerate.py` (`--check` compares without writing). Reconstruction requires a Git checkout and reads only tracked files under `vendor/regen-formats/`; stage new fork files first.
