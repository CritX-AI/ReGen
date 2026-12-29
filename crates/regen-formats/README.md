<!-- SPDX-License-Identifier: Apache-2.0 -->
# `regen-formats`

> [!NOTE]
> This package is the format library in the ReGen suite. For the `regen` command, install [`regen-cli`](../regen-cli/README.md) with `cargo install --locked regen-cli`. See the [installation guide](https://regen.critx.ai/guide/start/#install).

Select a format profile to read, write or compare structured data and markup.
Each reader retains its own value model, including exact JSON numbers. To
locate values in the original bytes, use the profile's source-unit extractor.

Start with the features for your inputs and outputs:

| Feature | Selected route |
| --- | --- |
| `json` | Unique-key UTF-8 JSON with exact numeric tokens and borrowed source views |
| `foundation` | CritX record shapes and projections, using [Apache-2.0 constraints](NOTICE) and JSON without a Foundation dependency |
| `jsonl` | Ordered physical-line JSON records; selects JSON |
| `yaml` | Selected YAML core/string-key profile; selects JSON and explicit pinned YAML dependencies |
| `toml` | Selected TOML 1.1 operations; selects JSON and pinned TOML dependencies |
| `markdown` | CommonMark without implicit frontmatter or GFM; selects JSON and pinned pulldown-cmark |
| `frontmatter` | Explicitly selected YAML/TOML metadata framing with a CommonMark body |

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
The corresponding features provide models for JSON, JSON Lines, YAML, TOML,
CSV, TSV, HTML, XML, XHTML and the six requirements profiles. CommonMark has markup
kinds only beside HTML.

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
