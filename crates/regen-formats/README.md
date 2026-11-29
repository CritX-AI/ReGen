<!-- SPDX-License-Identifier: Apache-2.0 -->
# regen-formats

Explicit source-bound parsers, serializers, source-unit extractors and comparators.
There is no global registry and no mandatory universal JSON data representation.
The default feature set is empty; select the format that the consumer needs.

| Feature | Selected route |
| --- | --- |
| `json` | Unique-key UTF-8 JSON with exact numeric tokens and borrowed source views |
| `jsonl` | Ordered physical-line JSON records; selects JSON |
| `yaml` | Selected YAML core/string-key profile; selects JSON and explicit pinned YAML dependencies |
| `toml` | Selected TOML 1.1 operations; selects JSON and pinned TOML dependencies |
| `markdown` | CommonMark without implicit frontmatter or GFM; selects JSON and pinned pulldown-cmark |
| `frontmatter` | Explicitly selected YAML/TOML metadata framing with a CommonMark body |

All crate features and what they enable: [Feature sets and builds](https://regen.critx.ai/guide/agent-features/).

## Use the profile, not the filename

`Profile` names exact implemented routes and reports whether each feature is
compiled in. `json::Document` retains exact decimal values and original-byte
coordinates rather than coercing through `serde_json::Value`. `source_units`
streams original source inventories to a caller-supplied visitor. Lexical leaves
reconcile the original bytes; parent syntax/typed roots are not extra leaf bytes.
Malformed and unsupported inputs retain their real disposition.

The `provider` module exposes the ordinary supplied-provider seam. Parser,
extractor and comparator selection remain separate. `CONFIG_SCHEMA_BYTES`,
`RESULT_SCHEMA_BYTES`, `CONVERSION_SCHEMA_BYTES` and `LOSS_SCHEMA_BYTES` are
actual package-owned controls, not network schema locations.

Contextual mapping accepts full frozen unit/disposition reports and their
lossless compact-v2 carriers. It re-extracts the actual source and output before
resolving canonical occurrence references; exact artifact dictionaries and
complete unit identities must match those independent ledgers. Mapping transport
may change only the declared role/display alias, not identity, profile or bytes.
Original report bytes remain evidence. A checked loss is emitted as a new full
logical disposition report, not substituted for the producer's compact bytes.
Malformed references, rebound owners and missing occurrences reject before
checked mappings or loss authorization can be published.

## Rule tables, format models and metrics

Three modules describe and measure what a conversion does, under the same
format features:

| Module | Holds |
| --- | --- |
| `rules` | The general rules of each checked conversion as data (`regen.adapter-rules/1`, `rules::SCHEMA_BYTES`): `rules::all`, `rules::adapter`, and `rules::Table` for a supplied table with `conflicts` and `check`. A table describes a conversion for readers and tools; conversions do not consult it |
| `model` | Format models (`regen.format-model/1`, `model::SCHEMA_BYTES`): the typed-value kinds a profile's extractor emits, each with a format-neutral class. Declared for JSON, JSON Lines, YAML, TOML, CSV, HTML, XML, XHTML and the six requirements profiles with their features. CommonMark has markup kinds only beside HTML |
| `measure` | Transformation metrics and element traces: `measure::conversion` for one executed conversion, `measure::pair` for a supplied source and candidate (each side read by this crate or listed by the caller: `measure::elements`, `regen.element-list/1` and `regen.rule-trace/1`), `measure::refusal` for one that stopped, `measure::agreement` against a supplied reference, `measure::laws` for round-trip and normal-form relations, `measure::set` for a frozen population (`regen.measure-cases/1`, `measure::CASES_SCHEMA_BYTES`), and `measure::trace` with its deterministic reduction |

Every metric is a count over a named denominator with its basis, scope and
checker, and no composite score exists. The measuring host reads both artifacts
with the profile's own parser, so its checks are correlated with an adapter
that shares that parser; records carry `correlated_parser`. A number over a
supplied element list is the caller's declaration and is recorded as
`checked_by: declared`; completeness of a list is never established. The record
contracts live in `regen-core` and their shapes may change between releases. Definitions, commands and what
a metric establishes: [transformation metrics](../../docs/agents/metrics.md).

## Normalization is not preservation proof

Syntax/trivia changes, alias expansion, reference resolution and cross-format
conversion have explicit policies and losses. YAML→JSON or TOML→JSON cannot
silently invent JSON types; unsupported relations reject. Original bytes and
normalization products have different identities. Shared parser code is
correlated evidence even when used by independently selected operations.

Use the [format profiles and pinned corpora](../../docs/agents/formats.md) for
normative populations and known disagreements, and the
[ordinary commands](../../docs/agents/cli.md#normalize-and-convert) for
real consumer invocations. The documentation site's `regen-docs-markdown/1`
adapter separately enables tables, strikethrough and task lists; it does **not**
change or qualify this crate's generic CommonMark profile.

To reconstruct the YAML fork's patch and manifest, materialize the pinned archives with `python3 scripts/materialize_upstream.py --suite crates`, then run `python3 crates/regen-formats/source-provenance/regenerate.py` (`--check` compares without writing). Reconstruction requires a Git checkout and reads only tracked files under `vendor/regen-formats/`; stage new fork files first.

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
  --ignored --skip yaml_held_upstream_oracles_strict
```

The first command downloads the pinned archives, verifies them and writes the
files into the git-ignored `.regen-upstream/` directory; run again, it
re-verifies every file without the network. Without a materialization
`cargo test` reports each suite as an ignored test with that command as its
reason, not as passed. `tests/upstream_pins.rs` always runs and checks the
pins. Counts, held cases and the materializer's rules:
[upstream suites](../../docs/agents/formats.md#upstream-suites-and-source-inventory).
