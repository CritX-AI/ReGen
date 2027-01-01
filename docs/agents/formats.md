<!-- SPDX-License-Identifier: Apache-2.0 -->
# Format profiles and providers

> **Agent track.** Exact contracts for coding agents and integrators. To get ReGen running, read [Getting started: installing ReGen](../start.md).

Choose the source and target [profiles](#profiles), then look up the pair in the [supported conversions](#supported-conversions). Two readers do not imply a conversion. Check the target's limits and losses before choosing an inverse or interpreting a refusal. [Deployment review formats](#deployment-review-formats) use a separate CLI operation.

TikZ and CeTZ are [diagram rendering targets](diagrams.md#command-and-products), not conversion profiles or LaTeX and Typst readers.

Run `regen capabilities` to see which profiles and conversions your executable provides. The data examples use `json`, `jsonl`, `csv`, `tsv`, `yaml` and `toml`. F denotes the forward operation (Serialize) and C the independently selected comparator.

## Feature and dependency selection

`regen-formats` enables no format feature by default; generic `regen-core` and `regen-build` consumers acquire no format parser.

| Feature | Also enables | Pinned parser dependencies: package (alias), version, features; upstream defaults off |
| --- | --- | --- |
| `json` | none | none |
| `foundation` | `json` | none |
| `csv` | `jsonl` | none |
| `tsv` | `csv` | none |
| `sql` | `json` | Embedding supplies the dump codecs |
| `jsonl` | `json` | none |
| `yaml` | `json` (control decoder) | `regen-vendor-granit-parser` (`granit-parser`), `2.0.0-regen.3`, `std,comments`; `regen-vendor-serde-saphyr` (`serde-saphyr`), `2.0.0-regen.2`, `deserialize,serialize` |
| `toml` | `json` (control decoder) | `toml`, `1.1.8+spec-1.1.0`, `parse,serde,display,preserve_order`; `toml_edit`, `0.24.1+spec-1.1.0`, `parse,display` and `toml_parser =1.1.5` |
| `markdown` | `json` (control decoder) | `pulldown-cmark`, `0.13.6`, `html` |
| `frontmatter` | `markdown`, `yaml`, `toml` | those of the three |
| `xml` | `json` | none; bounded XML reader |
| `xhtml` | `xml` | none; built-in XHTML 1.0 entity sets |

- XML and XHTML profiles (included in the default build): [XML and XHTML](#xml-and-xhtml).
- Optional features `requirements`, `reqif`, `rst`, `sysml` and `sysml-json` (`requirements` is the shared view): [feature table](features.md#regen-formats). Their profiles, conversions, limits and evidence: [Requirements formats](#requirements-formats).
- `serde`, `serde_json`: shared workspace pins. Digests and notices come from supplied bytes, not version strings.
- CLI build selections and `format_feature` (exit 3; *observed* for `commonmark`, `yaml-frontmatter`, `toml-frontmatter`): [CLI contract](cli.md#feature-selection). Unknown format name: usage error, exit 2 (*observed*).

### YAML parser provenance

Both YAML consumers select the same patched scanner through exact direct dependencies, without a downstream root `[patch]`. The granit-parser 2.0.0 variant `regen-yaml-eof.2` preserves physical block-scalar line breaks without adding LF at nonempty or indentation-only EOF. The serde-saphyr fork changes only package metadata, dependency selection and source disclosure; the Serde implementation is upstream source.

`crates/regen-formats/source-provenance` pins the unmodified registry archives by URL, size and SHA-256. It contains the source delta [`eof-block-scalar.patch`](../../crates/regen-formats/source-provenance/eof-block-scalar.patch) and vendor-tree bindings [`manifest.json`](../../crates/regen-formats/source-provenance/manifest.json), not the archives. [`regenerate.py`](../../crates/regen-formats/source-provenance/regenerate.py) generates source artifacts only, using the archives from `python3 scripts/materialize_upstream.py --suite crates`. `regenerate.py --check` compares without writing.

The fork package identities distinguish these bytes from stock upstream packages. They establish neither registry availability or name ownership nor publication authorization or extracted-package qualification.

## Profiles

A format outside the core catalog carries its own profile document, bound by its digest; the core catalog’s bytes do not change.

| `Profile` variant | CLI name | Profile id | Feature | Grammar |
| --- | --- | --- | --- | --- |
| `Json` | `json` | `json-rfc8259-unique-utf8` | `json` | RFC 8259 JSON, unique member names, UTF-8 |
| `Jsonl` | `jsonl` | `jsonl-utf8-any-value` | `jsonl` | JSON Lines framing over RFC 8259 records |
| `Yaml` | `yaml` | `yaml12-core-single-string-keys` | `yaml` | YAML 1.2.2 core resolution, one document, string keys |
| `Toml` | `toml` | `toml11` | `toml` | TOML 1.1 |
| `CommonMark` | `commonmark` | `commonmark0312` | `markdown` | CommonMark 0.31.2 with standalone GFM pipe tables |
| `AsciiDoc` | `asciidoc` | `asciidoc-blocks-utf8` | `markdown` | Bounded deterministic AsciiDoc headings, inline spans, lists, code blocks, quotes, admonitions, and pipe tables |
| `Rst` | `rst` | `rst-docutils023-blocks` | `rst` | reStructuredText as Docutils 0.23 reads it |
| `Html` | `html` | `whatwg-html-body-fragment-utf8-noscript` | `html-convert` | WHATWG HTML tree construction, UTF-8 body fragment, scripting disabled; see [known differences](#html-fragments) |
| `YamlFrontmatter` | `yaml-frontmatter` | `commonmark0312-frontmatter` | `markdown` and `yaml` | YAML metadata framing, CommonMark body |
| `TomlFrontmatter` | `toml-frontmatter` | `commonmark0312-frontmatter` | `markdown` and `toml` | TOML metadata framing, CommonMark body |
| `Csv` | `csv` | `csv-rfc4180-header-utf8` | `csv` | RFC 4180 records with a unique header and text fields, UTF-8 |
| `Tsv` | `tsv` | `tsv-header-utf8` | `csv` | Tab-separated UTF-8 records with a unique header and text fields |
| `SqlPg` | `sql-pg` | `sql-pg-plain-utf8` | `sql` | PostgreSQL plain dump with COPY or INSERT rows |
| `SqlSqlite` | `sql-sqlite` | `sql-sqlite-dump-utf8` | `sql` | SQLite shell `.dump` with INSERT rows |
| `Xml` | `xml` | `xml10-ns10-utf8` | `xml` | XML 1.0 Fifth Edition with Namespaces 1.0 Third Edition, UTF-8 |
| `Xhtml` | `xhtml` | `xhtml10-entities-utf8` | `xhtml` | The XML profile with an XHTML `html` root and XHTML named entities |
| `Reqif` | `reqif` | `reqif12-xsd20110401-utf8` | `reqif` | ReqIF 1.2, `reqif.xsd` of 2011-04-01, UTF-8 |
| `RstNeeds` | `rst-needs` | `rst-sphinx-needs92` | `rst` | Docutils markup with need directives of Sphinx-Needs 9.2.0 |
| `NeedsJson` | `needs-json` | `needs-json-format1` | `rst` | `needs.json` as the exchange contract `ub-needs-exchange` 1.1.0 reads it |
| `SysmlJson` | `sysml-json` | `sysml20-api-20250201-elements` | `sysml-json` | Systems Modeling API element array and its requirements view |
| `Sysml` | `sysml` | `sysml20-textual-requirements` | `sysml` | SysML 2.0 textual notation: the requirement members, the rest carried |
| `CritxInventory` .. `CritxRecord` | [Foundation readers](#critx-foundation), including `binder` and `add-bundle` | CLI name | `foundation` | Closed Foundation 0.4.0 and historical UTF-8 JSON |
| `CertPolicy` .. `CertExamination` | Four [CritX CERT profiles](#critx-cert) (`policy`, `test-discovery`, `assurance-case`, `examination`) | `critx-cert-policy/1`, `critx.test-discovery/1`, `critx.assurance-case/2`, `critx.examination/1` | `foundation` | Closed CritX CERT UTF-8 JSON schemas |
| `Compose` .. `Salt` | `compose` .. `salt` (10 names) | `<name>-workload-v2` | `workload` | Bounded deterministic deployment and CM profiles over `critx.workload-spec/2` |

- *Observed* in `format-inventory.json` (first four rows): binding version `1.0.0`; media types `application/json`, `application/x-ndjson`, `application/yaml`, `application/toml`. CommonMark ids are read from `Profile::id` in [`crates/regen-formats/src/lib.rs`](../../crates/regen-formats/src/lib.rs); not compiled into the observed build.
- Frontmatter variants share one frozen composition profile id; each is configured independently before parsing; delimiter content never selects a mode.
- With `--output` and `--evidence none`, `convert` and `normalize` use the selected reader and writer directly. CSV, TSV and JSON Lines stream to CSV, TSV, JSON Lines or JSON. A named requirements mapping retains the table. The installer verifies the staged product. No evaluator receipt or second host format check is produced.
- Adapter IDs take the form `regen-formats-<profile id>`, for example `regen-formats-toml11`. Use the version and digest in the retained implementation record to identify the build.

## XML and XHTML

Supply one UTF-8 document with an optional BOM. Depth is at most 64 or the caller's lower limit. Each element admits up to 64 attributes including namespace declarations. Names are at most 256 bytes.

ReGen carries a single document type declaration in the prolog verbatim but never loads a `SYSTEM` or `PUBLIC` identifier. Attributes the unread DTD would default are absent from the tree, output and measurement. Token-typed attributes get CDATA whitespace normalization. A reference to an entity declared only there is refused (`xml_entity`).

Another processor can load the retained DTD and apply it to the output. ReqIF uses a separate reader policy that refuses **all** document type declarations (`xml_doctype`).

| From | To | Checked conversion and boundary |
| --- | --- | --- |
| XML or XHTML | Same profile | `same-profile`: ReGen's XML normal form |
| XML | JSON | `xml-to-json-checked`: ordered tree; inverse restores ReGen's XML normal form. Default maximum depth: 31 elements, or 30 with an attribute on the deepest element |
| JSON | XML | `json-to-xml-checked`: only the tree below; `xml_tree` identifies a member or value that does not fit |
| XHTML | XML | `xhtml-to-xml-checked`: named XHTML entities become numeric references; the name spelling is lost |
| XML | XHTML | `xml-to-xhtml-checked`: the root must already be `html` in `http://www.w3.org/1999/xhtml` |
| HTML | XHTML | `html-to-xhtml-checked`: wrap a supported [body fragment](#html-fragments) in an XHTML document |
| XHTML | HTML | `xhtml-to-html-checked`: the body must stand alone without document metadata |

There is no direct XML pair with Markdown, reStructuredText, YAML or TOML (`conversion_profile`), nor a direct XHTML/JSON pair. A [chain](../convert.md#convert-markup-through-xhtml) can carry the ordered XML representation through JSON or reach a Markdown document through XHTML and HTML. XHTML carries the element and attribute vocabulary without validating it. Script and style character data is text, not code that ReGen executes; the output is not sanitized for opening in a browser.

### XML normal form and source spans

The XML writer sorts namespace declarations by prefix and other attributes by namespace URI and local name. It uses double quotes, omits redundant bindings and writes empty elements as `<name/>`. Text and attribute escapes preserve decoded characters. Literal line endings and attribute whitespace follow XML normalization.

Normalization discards character-reference spelling, CDATA delimiters, comments, processing instructions, the BOM, XML declaration and whitespace outside the root. Inside the root, whitespace between tags is character data. XHTML normalization keeps occurrences of its additional named entities in attributes and text; CDATA contains no references.

Syntax tokens cover the input from the BOM onward. Text merged across a comment or instruction has no single source span; the separate syntax tokens keep their own spans.

### Ordered JSON tree

The JSON tree is a document object with a `children` array. An element has `name` (qualified name), `namespace` (URI, or the empty string), `attributes` (in source order) and `children` (in document order). Each attribute has `name`, `namespace` and `value`; namespace declarations use `http://www.w3.org/2000/xmlns/`. The local part of `name` and the URI give the expanded name.

Text is a string. A comment is `{"comment":"note"}`, a processing instruction is `{"target":"layout","instruction":"compact"}`, and a document type is `{"doctype":"<!DOCTYPE note>"}` before the root. Comment and instruction data use LF for CRLF and CR (XML 2.11). Extra members are refused, not ignored.

The measurement links each XML comment to its JSON string, each processing instruction to its target and data strings, the document type to its declaration string and each namespace declaration to its attribute object. The markup around those values is spelling. On the way back, JSON wrappers, arrays and member names stay in the denominator even when XML needs no separate value for them.

JSON → XML → JSON restores the tree only if it is already in normal form. ReGen's XML normal form sorts namespace declarations and attributes, omits comments, processing instructions and redundant namespace declarations (including `xmlns:xml`), drops empty strings and merges adjacent text. JSON member order is not preserved.

For `<note id='7'>A &amp; B</note>` the tree is:

```json
{"children":[{"name":"note","namespace":"","attributes":[{"name":"id","namespace":"","value":"7"}],"children":["A & B"]}]}
```

The way back writes `<note id="7">A &amp; B</note>`. See the [namespaced example](../../examples/transformations/inputs/note.xml) and its [expected tree](../../examples/transformations/expected/note-tree.json).

### XML and tree refusals

The JSON reader rejects malformed JSON before tree conversion.

| Code | Cause or remedy |
| --- | --- |
| `utf8`, `xml_encoding`, `xml_version` | Invalid bytes, encoding other than UTF-8, or XML version other than 1.0 |
| `xml_internal_subset`, `xml_entity` | Remove the bracketed DTD subset or replace an unknown entity with a character reference. |
| `xml_namespace` | Invalid qualified name or binding, or duplicate expanded attribute |
| `xml_character`, `xml_syntax` | Illegal character, reference, comment or character-data delimiter; other malformed XML |
| `xhtml_root`, `xml_tree` | Wrong XHTML root; wrong JSON tree shape or inconsistent namespace |
| `limit_exceeded` | Grammar or execution limit |

### XML suite selection and outcomes

The [W3C suite pins](../../crates/regen-formats/tests/upstream/xml/cases.json) select all mandatory, namespace-enabled XML 1.0 Fifth Edition and Namespaces 1.0 cases with a UTF-8 document entity whose well-formedness can be decided without reading a DTD or external entity. Invalid means invalid against a DTD, not necessarily malformed. Separately counted negative controls stop at an internal subset, encoding boundary or reference to an entity declared only externally. Optional-error and other-edition cases have no mandatory outcome here.

| Collection | Read | Well-formedness refusals | Internal-subset refusals | Encoding or external-entity boundary | Out |
| --- | ---: | ---: | ---: | ---: | ---: |
| `eduni/errata-2e` | 2 | 0 | 1 | 3 | 28 |
| `eduni/errata-3e` | 0 | 0 | 1 | 0 | 12 |
| `eduni/errata-4e` | 10 | 47 | 6 | 8 | 322 |
| `eduni/misc` | 0 | 0 | 4 | 3 | 2 |
| `eduni/namespaces/1.0` | 15 | 15 | 6 | 0 | 12 |
| `eduni/namespaces/1.1` | 0 | 0 | 0 | 0 | 8 |
| `eduni/namespaces/errata-1e` | 0 | 0 | 3 | 0 | 0 |
| `eduni/xml-1.1` | 0 | 0 | 0 | 0 | 57 |
| `ibm` | 11 | 83 | 327 | 4 | 503 |
| `ibm/xml-1.1` | 0 | 0 | 0 | 0 | 208 |
| `japanese` | 1 | 0 | 0 | 0 | 11 |
| `oasis` | 55 | 96 | 109 | 31 | 57 |
| `sun` | 29 | 9 | 47 | 1 | 73 |
| `xmltest` | 22 | 87 | 97 | 4 | 155 |

Of 1137 selected cases, 145 are accepted. The manifest breaks down exclusions by reason for each collection. Subset-boundary refusals are not evidence for faults inside a DTD. `valid-not-sa-031`, for example, refers to an entity declared only in the unread external subset. For the 33 accepted inputs with suite output, the test compares all document content: 11 match the whole output, two match after the external notation declarations, and 20 differ only by the specified DTD-defaulted attribute. This tests the profile, not general XML processor conformance.

## Public APIs and composition

Direct entry points:

- `source_units(profile, original_bytes, artifact_id, limits, cancellation, visitor)`: streams frozen `UnitRef` views to the visitor.
- `serialize(profile, original_bytes, limits, cancellation, final_newline)`: grammar-aware normalized serialization, not a hidden source archive.
- `compare(profile, left, right, equivalence_policy, limits, cancellation)`: evaluates the complete selected relation.
- `render_markdown(profile, original_bytes, limits, cancellation)`: CommonMark HTML under the separately pinned raw-HTML and link-preserving policy.

Measurement, under the same features: `rules` (rule tables as data: `rules::all`, `rules::adapter`, `rules::Table`), `model` (`model::declared`, `model::Model`) and `measure` (`measure::conversion`, `measure::pair` for a supplied source and candidate, `measure::refusal`, `measure::agreement`, `measure::set`, `measure::laws`, `measure::trace`, `measure::elements`) compute the [transformation metrics](metrics.md) and element traces from bound bytes and native records.

JSON data path: borrowed exact-number `json::{Document,Node,Value}` API, no `serde_json::Value` data intermediate; serializers retain exact numeric tokens. Equivalence policies, selected separately: exact mathematical value, exact spelling, explicitly selected IEEE rounding.

### Register providers for a plan

Follow the [registry and execution identity rules](operations.md#registry-and-execution-identity):

1. `provider::with_descriptor(profile, observed_package_sha256, config_schema_binding, result_schema_binding, actual_dependencies, actual_notices, closure)` constructs a borrowed descriptor for the exact embedding. `observed_package_sha256: &str`: SHA-256 of the package bytes the embedding observed, not a version-derived identity or custody evidence; the registry still checks the actual `PackageIdentity`.
2. In the closure: `FormatProvider::new(descriptor, profile)`.
3. Register in the embedding's existing `regen_build::ProviderRegistry`: `register(Some(node_id), &provider, &actual_execution_identity, &limits)`. `regen-formats` has no global registry and no second dispatcher.
4. Execute the already-admitted plan while these borrows live. Several providers in one registry: nest descriptor scopes.

- The descriptor binds Serialize's explicit checked-conversion input media, and CommonMark Render output to `html-pinned-tree-construction`, not the Markdown input profile.
- Parser, index and compare selections are separate ordinary operations, not callbacks around F.

### Correlated implementations

- YAML typed observer (`with_saphyr_descriptor`, same observed digest, no executable reread or copy; `FormatProvider::new_saphyr_comparator`) shares the primary YAML implementation's granit parser dependency, also when selected independently.
- JSON, TOML and CommonMark direct comparators share their profile's parsing implementation (disclosed).
- Independent selection is not independent implementation: retain these correlations in native observations as evidence limitations.

## Control and report seam

### Contract artifacts

In `crates/regen-formats/contracts/`: exact offline bytes, used as closed BoundDocument extension schemas; no new shared wire wrapper. Schema ids *observed*, version `1.0.0`.

- [`csv-profile.json`](../../crates/regen-formats/contracts/csv-profile.json) and [`tsv-profile.json`](../../crates/regen-formats/contracts/tsv-profile.json) bind `csv-rfc4180-header-utf8` and `tsv-header-utf8` respectively.
- [`html-profile.json`](../../crates/regen-formats/contracts/html-profile.json): hashed for `whatwg-html-body-fragment-utf8-noscript` profile bindings.
- [`xml-profiles.json`](../../crates/regen-formats/contracts/xml-profiles.json): hashed for `xml10-ns10-utf8` and `xhtml10-entities-utf8` profile bindings.
- [`requirements/sysml-api-profile.json`](../../crates/regen-formats/contracts/requirements/sysml-api-profile.json): hashed for `sysml20-api-20250201-elements` profile bindings.
- [`config.schema.json`](../../crates/regen-formats/contracts/config.schema.json), `urn:regen:formats:config:1`: operation configurations. *Observed* Serialize: `regen.serialize-config/1`, `unsupported: reject`, `final_newline: true`.
- [`results.schema.json`](../../crates/regen-formats/contracts/results.schema.json), `urn:regen:formats:results:1`: frozen source-unit and disposition arrays; frozen inventory, provenance and dimension objects.
- [`conversion.schema.json`](../../crates/regen-formats/contracts/conversion.schema.json), `urn:regen:formats:conversion:1`: format-owned checked-conversion document.
- [`loss.schema.json`](../../crates/regen-formats/contracts/loss.schema.json), `urn:regen:formats:loss:1`: format-owned loss document. *Observed* policy id `normalization-loss`, version `1.0.0`.
- [`commonmark-html-policy.json`](../../crates/regen-formats/contracts/commonmark-html-policy.json), no schema id, `COMMONMARK_HTML_POLICY_BYTES`: independently pinned CommonMark rendering policy.

### Contracts for transformation metrics

Use the following schemas for [transformation metrics](metrics.md):

| Schema | ID and bytes | Content |
| --- | --- | --- |
| [`adapter-rules.schema.json`](../../crates/regen-formats/contracts/adapter-rules.schema.json) | `urn:regen:formats:adapter-rules:2` (`rules::SCHEMA_BYTES`) | Rule table as data |
| [`format-model.schema.json`](../../crates/regen-formats/contracts/format-model.schema.json) | `urn:regen:formats:format-model:2` (`model::SCHEMA_BYTES`) | Typed-value kinds and classes for one profile |
| [`measure-cases.schema.json`](../../crates/regen-formats/contracts/measure-cases.schema.json) | `urn:regen:formats:measure-cases:2` (`measure::CASES_SCHEMA_BYTES`) | Frozen population for `regen measure --cases` |
| [`element-list.schema.json`](../../crates/regen-formats/contracts/element-list.schema.json) | `urn:regen:formats:element-list:1` (`measure::elements::SCHEMA_BYTES`) | Caller's list of typed values for an artifact this build cannot read |
| [`rule-trace.schema.json`](../../crates/regen-formats/contracts/rule-trace.schema.json) | `urn:regen:formats:rule-trace:2` (`measure::elements::RULE_TRACE_SCHEMA_BYTES`) | Candidate's account of the rule each element followed |

### Operations and declared reports

- Parse: frozen ParseConfig. Index: ExtractConfig with all static branches and retain-unknown malformed intervals; emits the declared `source-units` JSON `UnitRef[]`.
- Compare: frozen CompareConfig, every policy field checked against the independently prebound invocation policy; emits `comparison` (frozen semantic-round-trip DimensionResult, exact ordered comparison artifacts). Application domain relations are not implemented as generic equality.
- Serialize: frozen SerializeConfig plus the exact format-owned conversion and loss documents; declared `output-inventory`, `dispositions`, `provenance` reports use the frozen shapes and hash the exact serialized Invocation bytes. The host independently re-extracts output units and reconciles the original denominator.
- JSON report writing: cancellation, limit exhaustion, sink and provider failures stay distinct terminal dispositions; a failed streaming report is never closed as successful, nor its error replaced by later writes.

### Installed report files

ReGen 2.2 does not install format records as separate files. With `--evidence complete`, `regen normalize`, `regen convert`, `regen measure`, `regen roundtrip` and `regen trace` retain them under the same names inside `regen-evidence.zip`. Find each conversion's records under its stage (`forward/`, `inverse/`, `preformat/`, `case/N/forward/`, `layer/N/forward/`). See [compact records](#compact-records) and the [run record](run-record.md).

The following *observed* shapes describe the inventory and the logical per-unit reports:

- `format-inventory.json` (`output-inventory`): `format: regen.outputs/1`; `request_id` (`format-<sha256>`); `entries[]` of `artifact` (`id`, `role`, `media_type`, `profile` with `id`, `version`, `sha256`; `bytes`, `sha256`, `display_name`) and `kind`; `inverse_mode`; `disclosure_state`; `disclosures`; `source_carrying_codec`. Values: one `result` entry, `primary` / `primary_required`; `primary_output_only`; `complete`; `[]`; `false`. Identity of the installed primary output only.
- `format-dispositions.json` (`dispositions`): array of `DispositionRecord`: `unit` (`id`, `universe`, `universe_version`, `span` with `artifact_id`, `sha256`, `start`, `end`; `occurrence`, `path`), `disposition`, `outputs[]`, `policy` (`id`, `version`, `sha256`) or `null`, `reason`. Universes: `source_bytes`, `syntax`, `typed_values`, `lexical_trivia`. Dispositions: `mapped`, `passthrough`, `excluded` (policy `normalization-loss`). F's declared outcome for every original source unit; denominator retained. F assertions, not checked preservation: they need contextual C checking, and the host must check the actual bytes of `passthrough` rows.
- `format-provenance.json` (`provenance`): `format: regen.provenance/1`; `invocation_sha256`; `edges[]` of `output` and `sources[]` (`kind`, `selector` with `span` and `json_pointer`, `unit`), `relation` (`normalization`), `operation` (`implementation` with `adapter_id`, `version`, `package_sha256`, `descriptor_sha256`, `runtime_closure`; `operation`; `profile`; `config` with `artifact` and `schema`), `reason`. Declared output-to-source edges bound to the exact operation identity and Invocation bytes; typed contributors resolve at native semantic addresses; syntax and rendering contributions stay whole-document or artifact-scoped, unchecked.

### Compact records

A compact run states each unit once and refers to it by index. Keep all five records together; dispositions and provenance require both unit tables.

- `format-inventory.json`: unchanged, `regen.outputs/1`.
- `format-dispositions.json`: `["regen.dispositions.compact/2", universe_version, source_artifacts, output_artifacts, reasons, ...rows]`, each row `[source_reference, disposition, output_references, policy or null, reason_index]`.
- `format-provenance.json`: `["regen.provenance.compact/1", …]`, the edges of the per-unit provenance with their sources by reference; carrier `urn:regen:compact-provenance:1`.
- `format-source-units.json` and `format-output-units.json`: `regen.source-units.compact/2`, the unit tables of the source and of the output that the dispositions and the provenance refer to.

- The report's `convenience.records` reads `compact`; the result schema is `urn:regen:formats:compact-results:1`. The compact carriers of the assurance stages: [compact carriers](assurance.md#compact-carriers).
- `regen measure` and `regen trace` can read either form. In `/1` metrics, a compact run's `size.record_bytes` has five parts, one per record. The `/2` products omit retained sizes; inspect the [stage members](run-record.md#limits-and-expansion) instead.
- Use `--evidence complete` to retain the records. The provider chooses the representation for the selected profile.
- `format-source-units.json` and `format-output-units.json` are reserved destination names, as the other three, `regen-summary.json` and `regen-evidence.zip` are: `--destination` that is one of them, in any letter case, or whose first directory is one, is refused with `usage`; a deeper directory of such a name is an ordinary path.

### Unit and location rules

- Unchanged byte-owned units name exact, independently reproducible output counterparts; normalized JSON, YAML, TOML and JSONL units name actual output native-node occurrences at complete semantic addresses.
- The private index binds frozen unit identities during extraction, never from opaque paths, unit ids, report order or standalone substring parsing.
- Implied TOML units retain `span:null`.
- Positively compared native units may use KnownLocation with that exact nullable UnitRef and a selector over the real full source or output artifact context (not a unit-owned range).
- Unresolved or coarse origins: UnknownLocation, never zero-span navigation. CommonMark HTML origin: artifact-scoped.
- Source-unit selectors: `json_pointer:null` with exact byte spans; the whole independently parsed JSON context may use `""`; non-JSON formats never acquire synthetic JSON roots.
- NUL-bearing JSON data keys stay valid data; unavailable control pointers stay null.

### Checked mappings

Declaring `checked-mappings` on a Compare invocation selects the contextual batch transport ([Contextual mappings](assurance.md#contextual-mappings)). Ledger owners: exact single-artifact extractor nodes in the manifest. The format checker C:

- re-extracts each full artifact; checks exact ledgers, disposition pairs and F provenance; resolves identities to borrowed native nodes and semantic addresses;
- checks mapping keys, container members, array and JSONL record positions, root and empty identities, alias-expanded occurrences, exact numeric tags and precision, typed datetimes;
- needs as independently supplied C resources the exact F config, selected conversion and loss artifacts and schema bytes (cross-profile proofs), plus the exact authorized normalization policy and complete native document equivalence (exclusion checks); consumption and unbound policy meanings stay Unknown;
- binds its actual Invocation and operation in the checked map; leaves Unknown: CommonMark non-root coalescing, reference and rendering correspondence, unresolved coarse origins.

### Checked policy dispositions

Optional, predeclared, unique `checked-policy-dispositions` report of the first-party contextual comparator: frozen `DispositionRecord` rows ([Loss selection and authorization](assurance.md#loss-selection-and-authorization)), only for original-ledger exclusions checked against the exact F serialization config, conversion and loss resources and the selected loss binding. Scope: source representation (source-byte, syntax, trivia occurrences) and native alias-reference occurrences. Per exclusion: no output claims; the independently parsed native documents preserve exact values, including precision and negative zero.

## Deployment review formats

All ten deployment and configuration-management profiles (`compose`, `quadlet`, `k8s`, `pod`, `nixos`, `ansible`, `terraform`, `puppet`, `chef`, and `salt`, enabled by default under feature `workload`) participate as first-class `Profile`s in `regen convert`, `regen normalize`, `regen roundtrip`, `regen trace`, `regen measure`, `regen rules`, `regen model`, and `regen convert --via` chains. Each profile supports normalization and direct conversions to and from the other deployment profiles, JSON, YAML and TOML (`critx.workload-spec/2`).

For per-field disposition receipts (`critx.workload-review/2`), canonical four-field `critx.public-workload/1` checks across `pod`, `nixos`, and `quadlet`, detached stack obligation verdicts (`critx.stack-verdict/1`), and static startup-wave analyses (`critx.rollout-review/1`), pass `--public-data` and `--ack-projection-only` to `regen workload`. ReGen never applies candidates, evaluates external runtimes, resolves images, or mutates live systems; see the [CLI grammar, file inventory, and refusal codes](cli.md#workload-review) and the [deployment guide](../deployment.md).

## CritX Foundation

The `foundation` feature enables the CritX Foundation profiles and the narrower readers. The readers reject duplicate JSON keys and check the receiving schema after conversion. TOML refuses null with `json_toml_null` and requires representable numbers.

| Format | Accepted records and projections |
| --- | --- |
| `inventory` | `critx.inventory/1` with ordered entries containing `key`, `byte_len` and bare lowercase SHA-256. CSV and JSON Lines use `key,bytes,sha256`. The alternate `files` map requires ordered keys. |
| `packet` | `critx-wire.packet/1` with roots, relations and 1 to 255 occurrences. Also accepts the version 1 wire attestation, derivation, disclosure and openings records. `binder` and `critx-binder` restrict the reader to those four records. Inventory projection requires complete public file bindings. |
| `plan` | `critx.plan/1` with revision, criteria, scope and orchestration, or `critx.verification-recipe/1`. Sphinx-Needs receives one `req` per criterion or step. |
| `record` | The preceding formats, wire trust pins, assurance plans, profiles, native envelopes, runs, decisions, critic verdicts, release authorizations, reviews, review requirements, proof receipts, ADD handoffs, target measurements, instrumentation equivalence and the four [CERT record types](#critx-cert). |

The `add-bundle` and `critx-add-bundle` readers accept ADD bundles up to 1 MiB. The broader `record` reader accepts the same versions. ReGen checks gate order, trace counts, policy version, authority boundaries and single-original bindings before inventory or packet projection. Equal references collapse by key. Conflicting lengths or digests stop projection.

| ADD version | Required graph reference | Optional overlay reference | Stale count in `trace_summary` |
| --- | --- | --- | --- |
| `critx.add-bundle/2` | `critx.repo-graph/2` | `repo_graph_overlay` of type `critx.repo-graph-overlay/1` | `stale_overlay_notes` |
| `critx.add-bundle/1` | `critx.repo-graph/1` | `repo_graph_forge` of type `critx.repo-graph-forge/1` | `stale_forged_notes` |

Keep the fields of each version together. The reader rejects mixed versions. Both `authority_boundary.domain_acceptance` and `authority_boundary.release_authorized` must be false in the current ADD and repository records.

The `record` reader validates these closed Foundation 0.4.0 records within the selected input limits.

- `critx.repo-graph/2` accepts up to 16 MiB. ReGen checks ordered IDs, containment, edge endpoints, target definitions and input references. The inventory projection sorts unique source bindings by key. CSV and JSON Lines use `key,bytes,sha256`.
- `critx.repo-graph-overlay/1` accepts up to 4 MiB. ReGen checks subsystem membership lists, declarations, annotations and citation ranges. Resolving external references and checking freshness require the [matching graph](../diagrams.md#generate-repository-overview-books).
- `critx.repo-brief/1` accepts up to 8192 bytes. CSV and JSON Lines use `section,id,value`. The section gives the field path. The ID identifies the enclosing item or its position in a list. A brief supplies orientation data and can omit original file bindings.

Use `--via auto` for chained projections. The `project --from` and `normalize --format` commands also accept a target with `--to` for these Foundation inputs. Omitting `--to` on `normalize` preserves the record format.

Foundation 0.3.0 defines three additional records with an `id`, a positive `revision`, a bound `inventory` and an `authority` object. Keep the authority flags false. The inventory identifies the original bytes by key, byte length and SHA-256. ReGen checks the record and projects its references. CERT examines the originals separately.

- `critx.verification-recipe/1` declares a nonempty `steps` array. Use unique, nonblank step IDs. ReGen preserves the declared order, including IDs out of lexical order. Each step identifies its `pillar` (`test`, `static_analysis`, `model_check` or `prover`), `language` (`c`, `cpp`, `rust` or `polyglot`), `strength` (`V1` through `V5`), tool, inputs, outputs and requirements. Conversion preserves the declarations without executing the tools.
- `critx.target-measurement/1` (FND-08) identifies the observation `environment`. Its `provenance` binds the artifact and stimulus and names the target and clock domain. `samples` binds the stream and names the sequence and timestamp columns. Each entry in `channels` identifies the observed column, unit, scale, minimum sample count and applicable scaled bounds.
- `critx.instrumentation-equivalence/1` (FND-09) binds `uninstrumented_artifact`, `instrumented_artifact`, a shared `stimulus_corpus`, `uninstrumented_trace` and `instrumented_trace`. It records the environment, instrumentation kind and probe isolation. Compare the traces under the declared timing budget when present.

Widen to `record` and narrow only to a matching profile. Normalization uses Foundation's recursively sorted compact JSON without a final newline. Use `foundation-values` for normalized equality, or `bytes` for exact reconstruction. A binding identifies declared bytes. Audit the originals separately with CERT before relying on them.

For the local interoperability check, run `python3 scripts/check_foundation.py` with the release CLI and sibling Foundation and CERT checkouts. It compares the canonical Foundation records, audits two inventories and verifies the ADD bundle. The packet analysis selects both binder carriers and verifies disclosure commitments with the private openings. The script identifies any unsupported standalone report readers.

### CritX CERT

The four CERT readers belong to the same Foundation group. Each accepts `json`, `yaml`, `toml` and `record` under the target value constraints. Both `cert-policy` and `critx-cert-policy` select `policy`.

| Format (`profile`) | Closed schema and projections |
| --- | --- |
| `policy` (`critx-cert-policy/1`) | Requires `release: "Hephaestus"` and 1 to 1,024 unique token-ID `criteria` (`artifact_valid`, `binding_matches`, `binding_field_equals`, `declared_field_equals`, `metric`, `assurance_case_structure`, `assurance_case_evidence_binding`, `assurance_case_completeness`), plus optional `parameters` and `metrics` (metric names cannot begin with `cert.`). Exchanges flat criteria bidirectionally with `csv` (`id,check,target_kind,target,pointer,expected`); nested `metric` criteria refuse CSV export fail-closed with `cert_policy_csv_metric`. |
| `test-discovery` (`critx.test-discovery/1`) | Non-blank `producer` up to 256 characters and non-empty unique `suites` (`status` in `listed`, `skipped`, `unavailable`) with unique `(classname, name)` cases and Boolean `ignored`. Exchanges bidirectionally with `csv` (`producer,suite,status,classname,name,ignored`). |
| `assurance-case` (`critx.assurance-case/2`) | Bounded GSN `/2` argument (`case` header with `id`, `title`, `subject`, `root_goal`, `revision`, `nodes`, `links`, and optional `authority_boundary` requiring `false` flags). Projects deterministically to `policy` (`artifact_valid`, `assurance_case_structure`, `assurance_case_evidence_binding`, `assurance_case_completeness`, and `binding_matches` per unique solution `evidence.path`). |
| `examination` (`critx.examination/1`) | Canonical `critx-cert` output (`purpose` in `audit`, `report`, `assess`, `analyze`, `validate`, `verify`, `test`, plus `basis`, `profile`, `policy`, `checks`, `subjects`, `inventory`, `expected`, `options`, `readers`, `checker`, and `obligations`). Exchanges `csv` obligations (`purpose,criterion,target,required,outcome,reason`) and projects `rst-needs` verification items and `inventory` byte bindings (refusing empty bindings with `cert_examination_empty_bindings`). |

The `assurance-case` table carries `id,kind,status,statement,evidence,sha256` in node order. The evidence columns hold a solution path and its `sha256:` digest. Import creates revision 1 with the first goal as root, no links and no authority. Goals use `design_goal`. Imported solutions carry `synthetic` design records with the `evidence_linked` dimension. Keep the original argument for link structure, revision history and evidence classification. To select actual entries for solution evidence and context citations, supply a matching `critx.inventory/1` with `--mapping`. ReGen checks every path and digest before using the inventory length.

Importing obligation rows creates a standalone `regen-table-projection` examination without readers or evidence. Requirement rows (`id,kind,title,status,links,statement`) can instead seed planned goals, `not_checked` obligations or declarative `test` steps with language `polyglot` and strength `V1`. A recipe table can specify `id,pillar,language,strength` directly.

Policy derivation uses the source’s explicit fields. Requirements supply `cert_*` attributes. ReGen excludes prose by default and refuses an empty result with `cert_policy_empty`. Plans name evidence subjects. Recipe steps use the declared `output` or the step ID as the binding key. Deployment criteria address `workload.json` by service ID. The required `/services/<id>/image` check binds the service key and image pin. ReGen escapes the ID as an RFC 6901 reference token and checks `read_only_rootfs` when true and `ports` when nonempty under the same key. Unpinned images give `cert_policy_unpinned_image`.

## Supported conversions

Named checked conversions. Codes, exits and conversion ids *observed* for the default formats: conversion refusals in this table and unsupported pairs exit 3. A malformed source or XML tree exits 2. Reports: [Installed report files](#installed-report-files).

| From, to | Conversion id | Behavior and refusals |
| --- | --- | --- |
| Any profile to itself | `same-profile` | The profile's input rejections ([Per-format behaviour](#per-format-behaviour)). `regen normalize`, or `regen convert` with equal `--from` and `--to` (*observed*: `json`, `yaml`, `toml`). |
| JSON to TOML | `json-to-toml-checked` | `json_toml_null`: any `null`, including an array element. `json_toml_root`: root is not an object. `json_toml_integer`: integer outside the signed 64-bit range. `json_toml_float`: finite decimal overflows the TOML float range (`1e400`). |
| YAML to JSON | `yaml-to-json-checked` | `yaml_json_nonfinite`: `.inf`, `.nan`. |
| TOML to JSON | `toml-to-json-checked` | `toml_json_datetime`: any typed datetime (offset date-time, local date, local time *observed*). `toml_json_nonfinite`: `inf`, `nan`. |
| JSON to YAML | `json-to-yaml-checked` | Every accepted JSON value; strings and keys are double quoted. Written for YAML 1.2 core readers; a YAML 1.1 reader reads `1e3` as a string. JSON and TOML write YAML flow mappings with implicit keys unless their quoted spelling exceeds 1,024 characters. |
| YAML to TOML | `yaml-to-toml-checked` | `yaml_toml_root`: not a mapping. `yaml_toml_null`: null. `yaml_toml_integer`: outside signed 64-bit. `yaml_toml_float`: finite decimal exceeds TOML float range. Aliases expand and explicit infinities and NaN are carried. |
| TOML to YAML | `toml-to-yaml-checked` | `toml_yaml_datetime`: typed date or time. `toml_yaml_nonfinite`: signed negative NaN or a decimal parsed as infinity. Explicit positive and negative infinity and unsigned NaN are carried. |
| JSON Lines to JSON | `jsonl-to-json-checked` | No framing guess: one array, one element per record, including nested values. Empty stream gives `[]`. |
| JSON to JSON Lines | `json-to-jsonl-checked` | `json_jsonl_root`: root is not an array. Empty array gives zero bytes. Order, duplicates, and nested values stay intact. |
| CSV and TSV | `csv-to-tsv-checked`, `tsv-to-csv-checked` | Keep header order, row order and decoded text. Requote fields for the target delimiter. |
| CSV or TSV to JSON Lines or JSON | `csv-to-jsonl-checked`, `csv-to-json-checked`, `tsv-to-jsonl-checked`, `tsv-to-json-checked` | `csv_header_only`: no record can carry the names. |
| JSON Lines or JSON to CSV or TSV | `jsonl-to-csv-checked`, `json-to-csv-checked`, `jsonl-to-tsv-checked`, `json-to-tsv-checked` | `csv_no_records`, `csv_object`, `csv_no_columns`, `csv_empty_name`, `csv_columns`, `csv_string`, `csv_nul`, `csv_array` ([CSV and TSV](#csv-and-tsv)). |
| SQL dump to JSON | `sql-to-json-typed` (default), `sql-to-json-rows` | The typed form `regen.db.typed-dump/1` (schema and typed rows, `basis`: dump text, consistency not observed; not a capture package), or an array of objects per table. |
| CSV and SQL dump | `csv-to-sql`, `sql-to-csv` | One `records` table of non-null text columns. CSV export preserves statement order and refuses multiple tables, NULL and binary cells. |
| CSV, TSV or JSON Lines and TOML | `csv-to-toml-checked`, `tsv-to-toml-checked`, `jsonl-to-toml-checked`, `toml-to-csv-checked`, `toml-to-tsv-checked`, `toml-to-jsonl-checked` | Supply a single nonempty `[[records]]` array. CSV and TSV require equal ordered keys and string values. |
| SQL dump to TOML | `sql-to-toml-mapping` (default), `sql-to-toml-typed` | Writes the plain-rows table mapping by default, or the lossless typed form `regen.db.typed-dump/1` in TOML under `sql-to-toml-typed`. |
| JSON or TOML to SQL dump | `json-typed-to-sql` (default), `json-rows-to-sql`, `toml-to-sql-typed` (default from `toml`) | Reconstructs a dump from the typed JSON or TOML form without a mapping; plain rows only with `--mapping tables.toml` (`mapping` in MCP). |
| PostgreSQL to SQLite | `sql-pg-to-sqlite` (default), `sql-pg-to-sqlite-explicit-keys` | The default maps `int2`, `int4` and `int8` to `INTEGER`. Single-column primary keys of this type alias `rowid`. Set `"conversion": "sql-pg-to-sqlite-explicit-keys"` in MCP to map these types to `INT` and require explicit keys. |
| SQLite to PostgreSQL | `sql-sqlite-to-pg` | Both `INT` and `INTEGER` map to `int8`, which loses the distinction between explicit and generated keys. Other declared types use SQLite affinity, with `DATE`, `DATETIME` and `JSON` columns holding only text kept as text. In either direction, `sql_rule_missing` names both formats, the table and the column, type or row, and the plain-rows next step. |
| CommonMark to HTML | `commonmark-to-html-checked` | The pinned Markdown renderer. Raw HTML and link destinations pass into the output; no sanitizer runs. |
| HTML to CommonMark | `html-to-commonmark-checked` | Unrepresentable native content or a different read-back tree; see [HTML fragments](#html-fragments). |
| Plain RST with CommonMark, AsciiDoc or HTML in either direction | `<from>-to-<to>-checked` | Checked block values and UTF-8 spans. See [plain RST](#plain-rst). |
| AsciiDoc to CommonMark or HTML and back | `<from>-to-<to>-checked` | Bounded deterministic AsciiDoc block and inline exchange with CommonMark and HTML fragments. |
| YAML and TOML frontmatter, among themselves and with JSON | `<from>-to-<to>` / `<from>-to-json-checked` / `json-to-<to>-checked` | Converts frontmatter mappings under YAML/TOML value rules while preserving the CommonMark body byte for byte, or exchanges `{frontmatter, body}` with JSON. |
| CSV to HTML, HTML to CSV | `csv-to-html-checked`, `html-to-csv-checked` | Exchanges RFC 4180 tables with single-table `<table><thead><tr><th>...</th></tr></thead><tbody>...</tbody></table>` fragments; refuses embedded cell carriage returns (`csv_html_cr`), attributes (`html_table_attribute`), non-table fragments (`html_table_fragment`), missing `<thead>` (`html_table_section`), ragged rows (`html_table_width`) and nested cell tags (`html_table_cell`). |
| Compose with CSV or JSON Lines, and Compose to `inventory` | `compose-to-csv-checked`, `csv-to-compose-checked`, `compose-to-jsonl-checked`, `jsonl-to-compose-checked`, `compose-to-critx-inventory-checked` | Exchanges 10-column service rows (`service,image,ports,user,read_only,restart,cpus,memory,depends_on,spec`), refusing scalar/spec contradictions (`workload_row_mismatch`), or emits canonical `critx.inventory/1` digests for `compose.yaml` and `services/<id>.container`. |
| Sphinx-Needs RST with CSV, and `plan` to Sphinx-Needs RST | `rst-needs-to-csv-checked`, `csv-to-rst-needs-checked`, `critx-plan-to-rst-needs-checked` | Exchanges `id,kind,title,status,links,statement` requirement rows under `--needs-config` or the built-in Sphinx-Needs defaults (excluding outer document outline headers by default unless `--loss` selects `residue="refuse"`, and refusing non-need prose with `req_residue_refused` unless `residue="exclude"`), and projects `critx.plan/1` criteria into `req` directives. |
| Foundation review tables and policy derivation | `critx-assurance-case-to-csv-checked`, `csv-to-critx-assurance-case-checked`, `critx-assurance-case-to-critx-inventory-checked` and related modes in `regen capabilities` | [Foundation record profiles](#critx-foundation) describe each table and the fields that survive. |
| Deployment profiles, among themselves and with JSON, YAML, or TOML | `<from>-to-<to>-checked` | Bidirectional transformations across all 10 deployment profiles and `critx.workload-spec/2` JSON, YAML, and TOML; refuses mutable tags (`sha256_pin_required`), inline secrets, imperative host hooks, and multi-service stacks targeting `pod` (`workload_pod_multi_service`). |
| XML to JSON, JSON to XML | `xml-to-json-checked`, `json-to-xml-checked` | [Document and tree refusals](#xml-and-xhtml) |
| XML to XHTML, XHTML to XML | `xml-to-xhtml-checked`, `xhtml-to-xml-checked` | Document refusals and `xhtml_root` |
| HTML to XHTML, XHTML to HTML | `html-to-xhtml-checked`, `xhtml-to-html-checked` | [Body and document constraints](#html-fragments-and-xhtml-documents) |
| Requirements formats, among themselves and to and from JSON | [Requirements conversions](#requirements-conversions) | The codes listed there. |
| Any other pair | none | `conversion_profile`. For JSON Lines and YAML, pass `--via json`. |

### Rule tables and declared inverses

[Transformation metrics](metrics.md) use the rule tables and format models. The following entries were *observed* with `regen rules` and `regen model`:

| Conversion | Rule table | Declared inverse | Rule metrics |
| --- | --- | --- | --- |
| `same-profile`, JSON | 11 rules | none | Computed |
| `json-to-toml-checked` | 16 rules | `toml-to-json-checked`: `bytes` for preformatted input, `json-values` otherwise, except that an integer written `-0` returns as `0` | Computed |
| `toml-to-json-checked` | 14 rules | none | Computed |
| JSON to YAML; JSON to JSON Lines; JSON Lines to JSON | 12, 13, 12 rules | Reverse pair: native preformatted bytes, otherwise ordered values | Computed |
| YAML to JSON; YAML to TOML; TOML to YAML | 14, 19, 16 rules | Reverse pair: source values, not layout. See the spelling exceptions below. | Computed |
| `same-profile` for YAML, TOML and JSON Lines | 12, 19, 12 rules | None | Computed |
| `same-profile`, CSV and TSV | 14 rules | None | Computed |
| PostgreSQL and SQLite dump conversions | See `type_rules` in `regen rules --from sql-pg --to sql-sqlite` and its reverse | No inverse is asserted for a change of engine | Counts of non-null values per selected type rule are in `convenience.sql.rules` |
| CSV and TSV in either direction | 14 rules | Reverse pair, `bytes` for native preformatted input, otherwise `csv-values` or `tsv-values` | Computed |
| CSV or TSV to JSON Lines or JSON | 15 rules | Reverse pair, `bytes` for native preformatted input, otherwise `csv-values` or `tsv-values` | Computed |
| JSON Lines or JSON to CSV or TSV | 15 or 16 rules | Reverse pair, `bytes` for native preformatted input, otherwise `jsonl-values` or `json-values` | Computed |
| `commonmark-to-html-checked` | Markdown blocks, inline events and raw pieces | `html-to-commonmark-checked`: compare rendered values for the accepted subset, not Markdown bytes | Computed |
| `html-to-commonmark-checked` | Native occurrences and representability refusals | none | Computed |
| `html-to-xhtml-checked` | Body text, element names and attribute values | `xhtml-to-html-checked`: `document-values` for the fragment | Computed |
| `xhtml-to-html-checked` | Supported body occurrences; document framing is outside the relation | none | Computed |

- `regen roundtrip` uses conversions in both directions and, outside requirements profiles, a declared inverse. The exception is the opt-in [TOML via JSON check](cli.md#check-a-toml-projection-into-json), which compares the actual reconstruction under explicit `--relation toml-values` without declaring an inverse. CommonMark via HTML and HTML via XHTML work with `document-values`; HTML via CommonMark and XHTML via HTML exit 3 with `roundtrip_profile`. Packed `.reqifz` inputs exit 3 with `chain_packed`; use direct conversion to keep attachments or supply an unpacked `.reqif` file for `roundtrip`.
- A table states what every kind of source unit becomes: carried to a target kind, refused with a code, or excluded. It is a description for readers and tools; conversions do not consult it. `rules::tests::tables_agree_with_the_conversions_on_the_example_corpus` and `rules::tests::round_trip_relations_hold_as_declared` hold the compiled tables to the conversions (authored tests; [qualification](qualification.md)).
- Format models are declared for `json` (8 kinds), `toml` (15 kinds), `yaml` and `jsonl` (9 kinds each), `csv` and `tsv` (5 kinds each with `csv`), `html` (with `html-convert`), `xml` and `xhtml` (12 kinds each with their features), and the six requirements profiles with their features. YAML occurrence and alias ordinals identify units, not additional kinds.
- The markup kinds of CommonMark apply only when it is read beside HTML. `regen model --format commonmark` declares no standalone model. In the CLI the HTML reader is composed into the provider; a library embedding supplies `regen_render::html::conversion::READER` in its context and provider. The format crate never depends on the render crate.
- `regen measure` runs the direct conversions and normalizations listed by `regen capabilities`. With a supplied `--candidate` it measures any pair: two formats this build reads without a conversion between them, and a format it cannot read from a supplied element list ([a supplied candidate](metrics.md#measure-a-supplied-candidate)). Where its host reads an artifact it uses the profile's own parser, as the comparators under [correlated implementations](#correlated-implementations) do.

### Numeric spelling and normalization losses

YAML through JSON or TOML changes the spelling of hexadecimal and octal integers, numbers with a leading plus or zeros, decimals missing a digit on either side of the point, and integer-looking explicit floats. For example, `!!float 1` returns as the integer `1` via JSON and as `1.0` via TOML. Via TOML, integer `-0` becomes `0` and nonfinite values return as `.inf`, `-.inf` or `.nan`.

TOML through YAML changes the spelling of hexadecimal, octal and binary integers, numbers with underscores or a leading plus (including +inf and +nan), and integer -0.

Refusal, *observed* for `json_toml_null`: disposition `unsupported`, `installation: not_attempted`, no new output directory, installed result unchanged; diagnostic `phase: input` with an input span ([failure document](cli.md#output-channels)). Stop the chain, retain the diagnostic; nothing is stringified, defaulted or given an invented encoding ([Refusal instead of substitution](evidence.md#refusal-instead-of-substitution)).

For a CSV or TSV source the `losses` field lists the excluded syntax kinds: `bom`, `quote`, `delimiter`, `record-end`, `terminal-lf` and `no-terminal-lf`. The rule exercise shows which occurred. Other sources report `syntax-and-trivia-normalized; aliases-expanded; references-inlined`:

- Syntax and trivia normalization: formatting and escape spelling rewritten (*observed* also comments, key quoting, container layout); source-byte, syntax and trivia units are `excluded` under `normalization-loss`.
- Alias expansion: each YAML alias occurrence is written as its value and `excluded` (*observed* path `yaml`, `alias-expansion`); a structural loss, distinct from changing the referenced typed value.
- Reference inlining: CommonMark references expanded ([CommonMark](#commonmark)).
- Final newline: selected explicitly (`final_newline: true` in the generated control).
- Not source-byte preservation. Output bytes: [Writer bytes](#writer-bytes).

### Value examples and conversion chains

The following values were *observed* unless marked as authored:

- YAML to JSON, [`aliases.yaml`](../../examples/transformations/inputs/aliases.yaml): `{"number":9007199254740993,"base":[false,null,"é"],"copy":[false,null,"é"]}`.
- YAML to JSON: `0x1F`, `0o17`, `012`, `1e3`, `~`, `on`, `1.0`, `-0.0`, `!!float 1` give `31`, `15`, `12`, `1e3`, `null`, `"on"`, `1.0`, `-0.0`, `1`.
- TOML to JSON: `-0.0`, `1.0000000000000000001`, `0x10`, `1_000` give `-0.0`, `1.0000000000000000001`, `16`, `1000`.
- JSON to TOML: `9223372036854775807`, `-9223372036854775808`, `-0`, `1.5e3`, `1E2`, `1.0000000000000000001`, `-0.0` keep their lexemes.
- JSON to TOML to JSON, [`toml-compatible.json`](../../examples/transformations/inputs/toml-compatible.json): `{"number":9007199254740993,"enabled":false,"name":"Delta"}`.
- Corpus chain `signed-floats-to-toml` / `signed-floats-to-json` (authored): `-0.0`, `0.0`, `1.0000000000000000001` checked without binary64 rounding.

For a chain, feed the actual first result into the second conversion. Keep both output directories and request `--evidence complete` for the stage reports. Hand-written TOML or floating-point approximations would change the input under test.

## Per-format behaviour

### Rules for every profile

- Every artifact retains source-byte, syntax and typed roots, even when empty.
- Lexical leaves partition the original bytes exactly once, including terminal trivia and CRLF; syntax and container parents do not inflate that denominator.
- Malformed original intervals stay visible; no repaired-tree validity is claimed.
- Bounds and cancellation are checked at parsing, alias, traversal, output, report and allocation boundaries; a limit failure never shrinks a required population into success.
- *Observed*: invalid input exits 2 at stage `original_format_validity`, phase `input`; a limit exits 5. The CLI's generated plan carries `depth: 64`, `alias_depth: 32`, `expansion_nodes: 1000000`, `units: 1000000`.
- `convert` and `normalize` at `--evidence none` take the plain path (`source::RunPath::Plain`): each artifact is checked by its own reader alone (`regen_formats::check`) and the conversion writes its result alone. No inventory, unit reference, record or address index is built, and `units` does not apply (`Limits::without_unit_ceiling`); the reader's `source::Budget` bounds memory, depth, one scalar, expansion and fields per record. A refusal there states the limit, the needed and the allowed quantity and a remedy. Every other run keeps the unit ceiling.

### Writer bytes

String escaping per writer; listed code points *observed*. Decoded scalars and types never change.

| Writer | Escapes | Writes literally |
| --- | --- | --- |
| JSON | `"`, `\`, C0 controls | Everything else, including DEL, C1, U+2028, U+2029, U+FEFF, noncharacters |
| YAML (double-quoted values and keys) | Controls, DEL, C1, Unicode line-break-sensitive characters, BOM, noncharacters; lowercase `\u` escapes for U+0001, U+007F, U+0085, U+2028, U+2029, U+FEFF, U+FFFE | Other characters, for example `é` |
| TOML from JSON or TOML | C0 controls and DEL (`\u0001`, `\u007f`) | U+0085, U+2028, U+2029, U+FEFF (BOM), U+FFFE |
| TOML from YAML | C0 controls, DEL, C1, U+2028, U+2029, U+FEFF, U+FFFE and U+FFFF | Other characters |

JSON output is compact through one writer for `normalize`, `convert` and `roundtrip`:

- No space after `,` or `:`; one final LF; values, member order and number lexemes unchanged (`1.50`, `-0`, `1E+2`).
- `result.json` of `regen convert` from YAML or TOML: byte-identical to `regen normalize --format json` output for equal values.
- Same writer: `reconstructed.json` of `regen roundtrip`, and `formatted.json` under `--preformat native` (the input rewritten first; equals `reconstructed.json` under `--relation bytes`). Details: [CLI contract](cli.md#roundtrip).

### HTML fragments

The `html-convert` feature selects `html5ever` through the HTML reader of `regen-render`. The embedding supplies this reader to the format provider. It always reads an HTML `body` fragment with scripting off and no form ancestor. It never guesses between document and fragment, runs scripts, processes styles, fetches resources or compares browsers.

The reader's input, storage, depth, unit and cancellation limits apply. `normalize --format html` supports canonical serialization of a body fragment. It writes the explicit elements and decoded text, escapes character data and checks the parsed tree on readback. It preserves terminal whitespace and refuses implied tags or a changed tree.

The [html5lib tree check](../../crates/regen-render/tests/upstream_html.rs) covers documents and other fragment contexts as well as `body`. It requires 3,549 matching trees in 3,553 mode runs. The [four differences](../../crates/regen-render/tests/upstream/html5lib/divergences.json) require a script to change attributes or write markup into the document. Enabling the scripting flag changes parsing rules but never runs script code.

In a `select` fragment, the [in-body rule](https://html.spec.whatwg.org/multipage/parsing.html#parsing-main-inbody) diagnoses and ignores an `input` start tag. ReGen retains its source token. The check covers this rule in `tests_innerHTML_1.dat` case 76, not input handling inside tables, templates or foreign content. In `webkit02.dat` cases 45–48, the selected option's children appear in `selectedcontent` even when another option or end of input closes the option. These [clones](https://html.spec.whatwg.org/multipage/form-elements.html#the-selectedcontent-element) have no authored source range.

#### Render CommonMark and locate raw HTML

`commonmark-to-html-checked` writes the pinned renderer's bytes, including raw block and inline HTML; a link is not a fetch. Source event spans are offsets in the original Markdown. Writer positions and native HTML token positions locate generated opening tags. An implied node has no source span; an event with no individual output unit is not proof that a value arrived. HTML tag spelling, Markdown delimiters, reference definitions and inter-block layout are not byte-preservation claims. A standalone GFM pipe table requires outer delimiters, a plain separator row and a consistent column count.

Consecutive lines of a raw block are measured together. Where original and emitted bytes agree, complete token and text intervals are paired. The convert report at `--evidence summary` or `complete` counts carried and unknown raw pieces under `convenience.raw_pieces`; at `none` the report has no such member, because no disposition is built to count. Neither count measures execution or semantic preservation.

A partial interval remains unpaired. HTML block boundary events and reference definitions are syntax. A link or image destination and its title have separate typed values paired with their output attributes. A carried URL is not a safety check.

#### Read the Markdown candidate back

`html-to-commonmark-checked` uses the Markdown writer for plain rectangular tables, headings, paragraphs, emphasis, strong text, links, images, lists, quotes, literal code, breaks and thematic rules. It renders the candidate and reads it back. Element order, namespaces, decoded text and attributes must agree. Attribute order and whitespace-only layout directly inside the fragment container, lists, block quotes and table structure are not significant.

A round trip checks the two CommonMark renderings for byte equality, not the original Markdown spelling. Accepted raw HTML may render differently after restoration: tag or attribute case, void-element slashes, quoting, character references and layout can change.

One LF immediately after `br` is the renderer's break layout, not a second line break. Spaces elsewhere in inline content, and code text including its trailing LF, are not trimmed.

Against the 652 pinned CommonMark 0.31.2 examples, the rendered trees matched the published HTML oracles in 652 cases. The inverse returned an equal CommonMark rendering in 533 cases. None needed the raw-spelling exception; 119 were refused: 49 read-back differences, 40 parse recoveries, 16 unsupported elements, seven attributes, six comments or declarations and one wrapper. No cases were dropped. These observations use the same HTML reader as the conversion.

| Refusal | What to change |
| --- | --- |
| `html_markdown_recovery` | Correct the HTML parser diagnostic. |
| `html_markdown_wrapper` | Supply body contents, not document wrappers. |
| `html_markdown_node` | Remove the comment, declaration or processing instruction. |
| `html_markdown_foreign` | Supply HTML without embedded SVG or MathML. |
| `html_markdown_element` | Use a plain table with one header row or supported CommonMark elements. Remove wrappers, scripts and styles. |
| `html_markdown_attribute` | Remove attributes without a counterpart. Links admit `href` and `title`, images `src`, `alt` and `title`, ordered lists `start`, and fenced code a single `language-…` class. |
| `html_markdown_list` | Supply a representable nonnegative list start. |
| `html_markdown_code` | Use literal code text; in a `pre`, wrap it in one `code` element. |
| `html_markdown_relation` | The candidate's rendered tree differs. Keep the HTML, or supply a representable fragment. |

#### HTML fragments and XHTML documents

Enable `html-convert` and `xhtml` together. The HTML input is a body fragment, not a document with `html`, `head` or `body` tags. The XHTML writer places the fragment inside `<html xmlns="http://www.w3.org/1999/xhtml"><body>…</body></html>`. The reverse conversion accepts this unprefixed root, with an optional empty `head` before the single `body`. Only XML whitespace can accompany those elements. Additional envelope attributes, other namespace declarations, a standalone declaration, a doctype, comments and processing instructions do not fit this exchange.

The supported body includes text and the following elements:

- Blocks: `h1` through `h6`, `p`, `blockquote`, `pre`, `div`, `section`, `article`, `ul`, `ol`, `li`.
- Inline content: `a`, `em`, `strong`, `b`, `i`, `s`, `small`, `sub`, `sup`, `kbd`, `samp`, `code`, `span`, `mark`, `del`, `ins`.
- Empty elements: `br`, `hr`, `img`.

All accept `class`, `id`, `title`, `lang`, `dir`, `role`, `data-*` and `aria-*`. The suffix must contain at least one character and can use lowercase ASCII letters, digits, hyphens, underscores and periods. `ol` also accepts `start`, `type` and `reversed`, `li` accepts `value`, `img` accepts `alt`, `width`, `height` and `src`, and `a` accepts `rel`, `hreflang` and `href`. Destinations can be relative or use HTTP, HTTPS or `mailto`. ReGen neither fetches nor sanitizes them.

Both writers parse the result and compare the body trees. Element names and nesting, sibling order, decoded text including body whitespace, and attribute names and decoded values must agree. Attribute order, entity spelling, source layout outside the body and the optional empty head need not return. The fragment writer adds no final newline. The XML limit of 64 open elements includes the wrapper. An earlier XML step in a [chain](../convert.md#convert-markup-through-xhtml) applies its own [normalization rules](#xml-and-xhtml) before this comparison.

| Refusal | What to change |
| --- | --- |
| `html_xhtml_structure` | Supply a fragment with explicit matching tags and no parser repairs. |
| `html_xhtml_envelope` | Keep document metadata separately or retain the XHTML document. |
| `html_xhtml_node`, `html_xhtml_element` | Use only the listed HTML elements and text, without foreign namespaces. |
| `html_xhtml_attribute` | Keep supported unprefixed attributes and destinations. |
| `html_xhtml_void`, `html_xhtml_character` | Leave void elements empty and supply text valid in XML 1.0. |
| `html_xhtml_relation` | The output parses differently. Correct the nesting, text or attributes or keep the source. |

`regen roundtrip --from html --via xhtml --input fragment.html --output checked` compares `document-values`. Use `--preformat native` to normalize the HTML fragment first. The XHTML-to-HTML mode has no declared inverse. `measure` and `trace` can pair body element names, text and attribute values. A synthetic wrapper does not supply an original source location.

### JSON

- Accepts: every root kind and empty containers.
- Preserves: unique decoded names, exact arbitrary-precision numbers, scalar Unicode distinctions, member order.
- Normalizes: whitespace and escape spelling; number spellings and decoded Unicode stay exact. *Observed*: `{ "b" : 1.0 , "a":[ ] }` becomes `{"b":1.0,"a":[]}`.

Rejects (codes *observed*):

- `bom`: UTF-8 BOM.
- `duplicate_key`: duplicate member name.
- `utf8`: invalid UTF-8.
- `json_syntax`: unpaired surrogate escape; invalid numeric grammar (`01`); any other grammar error.
- `limit_exceeded`, exit 5: nesting beyond the depth limit (64 nested containers complete; 65 refuse).

### CSV and TSV

Enable `csv` for CSV (`text/csv`) and TSV (`text/tab-separated-values`). The `tsv` feature enables `csv`. The first record names the columns. Names are nonempty, unique and case-sensitive. Spaces are data. The reader skips one initial UTF-8 BOM. Every value is text, including an empty field, `false` and `007`.

CSV separates fields with a comma. TSV uses a tab (0x09) and treats unquoted commas as text. LF or CRLF ends a record. Inside quotes the delimiter, CR and LF are text, and two double quotes encode one. The reader allows at most 4,096 fields per record and 1,048,576 decoded UTF-8 bytes per field. Field spans include the original quotes and count bytes from the start of the supplied file, including any BOM.

The last record need not have a terminator. An empty line, including a trailing blank line, is one empty field. It normalizes to `""` in a one-column table and stops a wider table with `csv_width`. A space before an opening quote stops with `csv_quote`.

ReGen writes cells beginning with `=`, `+`, `-`, `@`, a tab or a carriage return unchanged. A spreadsheet may evaluate them as formulas. Import them as text or neutralize them in the receiving tool; prefixing them here would change the data.

Normalization drops the BOM and optional quotes, doubles embedded quotes and uses LF between records. It quotes a field if empty, starting with U+FEFF, or containing the target delimiter, a double quote, CR or LF. The command writes a final LF. Embedded line endings do not change. A header alone normalizes, but neither JSON target accepts it: with no object to hold the member names the header would be lost (`csv_header_only`, byte 0 even with a BOM). `csv_empty_name` and `csv_nul` exit 2 when reading CSV or TSV and 3 when converting JSON Lines.

#### CSV, TSV and JSON Lines diagnostics

The shared CSV and TSV reader uses the same `csv_*` diagnostic codes for both profiles.

| Code | Position and action |
| --- | --- |
| `utf8`, `csv_nul` | First invalid UTF-8 byte, or NUL. Supply valid UTF-8 without NUL. |
| `csv_header`, `csv_empty_name`, `csv_duplicate_name` | End of an empty input or start of the offending name. Supply one nonempty, distinct name per column. |
| `csv_width` | First extra field or short record's end. Match the header width. |
| `csv_quote`, `csv_unterminated`, `csv_after_quote` | Unexpected quote, opening quote without a close, or first byte after the close. Quote the whole field and double literal quotes. |
| `csv_line_end` | Bare CR outside quotes. Use CRLF or LF. |
| `limit_exceeded` | At most 4,096 fields per record, 1,048,576 decoded UTF-8 bytes per field and 100,000 data records, subject also to the run's input, memory, unit and output limits. The memory budget counts repeated header bytes for each record’s name and value addresses, labels and JSON member names; `--capacity large` raises it on commands that offer the option. |
| `csv_no_records`, `csv_object`, `csv_no_columns` | From JSON Lines: empty stream, non-object record or empty first object. Supply at least one nonempty object. |
| `csv_columns`, `csv_empty_name` | From JSON Lines: first differing name, short object's closing brace, or empty member name. Keep the first object's names and order. |
| `csv_string`, `csv_nul` | Start of the non-string value or NUL-bearing name or value. Supply text without NUL; nothing is stringified. |
| `csv_html_cr` | Into HTML: carriage return inside a header or cell (`\r`), which WHATWG input-stream preprocessing would normalize to `\n`. Normalize cell line breaks to LF before converting to HTML. |

For the [TSV input](../../examples/transformations/inputs/test-records.tsv), `regen convert --from tsv --to csv --input inputs/test-records.tsv --output rows` quotes the comma in `Åsa, Li` and keeps the embedded tab in the next field. The first identifier remains `007`.

`regen convert --from csv --to jsonl --input inputs/test-records.csv --output out` writes `{"id":"007","result":"false","note":"needs review, again"}` and LF. `--to json` puts the same ordered objects in an array. The return trip through JSON Lines restores normalized CSV bytes. See the [input](../../examples/transformations/inputs/test-records.csv) and [expected JSON Lines](../../examples/transformations/expected/test-records.jsonl).

### JSONL

- Accepts: one JSON value of any kind per physical line (scalars and arrays *observed*); LF and CRLF delimiters; an empty stream (*observed*: empty output).
- Preserves: record ordinal, order and multiplicity (both significant); LF, CRLF and terminal delimiter spans.
- Normalizes: each record through the JSON writer; delimiters become LF with a terminal LF (*observed*). Unchanged same-profile intervals are reported `passthrough` (*observed*).

Rejects (codes *observed*):

- `jsonl_blank_line`: blank physical line.
- `bom`: BOM.
- `json_syntax`: malformed record (never skipped); JSON record spanning several lines.

### YAML

- Accepts: complete pinned event and scanner grammar: core scalar resolution, single-document validation, directives, tags, all scalar styles, comments, anchors, bounded alias expansion; an empty stream as a `null` root (*observed*).
- Preserves: string-key uniqueness; alias occurrence spans, bound to the original alias independently of expanded values; integer nodes' admitted arbitrary-precision spelling.
- Core resolution: `no`, `yes`, `on`, `off` are strings; `true`, `false` booleans; leading-zero integers decimal (`012` is twelve).
- Plain `<<`: literal string key, never merge expansion (*observed*: `<<: *b` normalizes to a member named `"<<"`).
- Normalizes: reconstructed containers and explicitly typed scalars, no whole-source passthrough; numeric tags keep an integer-looking float a float. *Observed*: `a: &x [1, 0x10]`, `b: *x` and a comment become `{"a": [!!int 1, !!int 0x10], "b": [!!int 1, !!int 0x10]}`; floats are written `!!float 1.0`. Output is UTF-8.

Rejects (codes *observed*):

- `duplicate_key`: duplicate string key.
- `yaml_multiple_documents`: several documents.
- `yaml_tag`: custom, custom merge or non-core tag (`!custom`, `!!merge`, `!!set`, `!!binary`).
- `yaml_nonstring_key`: integer, null or collection key.
- `yaml_alias_cycle`: undefined, unfinished or cyclic alias.
- `yaml_version`: `%YAML 1.0`, `%YAML 1.3`, any other minor; the specification's recommendation to attempt higher minors with a warning is not implemented.
- `yaml_syntax`: duplicate or malformed version directive; unsupported major (`%YAML 2.0`).
- Excessive aliases, resource exhaustion: reject; code not observed.

#### YAML version directives and observer agreement

- Absent, `%YAML 1.2`, `%YAML 1.1`: same YAML 1.2.2 core resolution and line-break rules. Explicit 1.1 is accepted per [§6.8.1](https://yaml.org/spec/1.2.2/#681-yaml-directives), without 1.1 boolean, legacy-octal or sexagesimal resolution or a scanner grammar switch.
- NEL (U+0085), LS (U+2028), PS (U+2029): scalar content, not physical line breaks, also under explicit 1.1 ([§5.4](https://yaml.org/spec/1.2.2/#54-line-break-characters)).
- No success API (`Document::parse`, source units, index, serialization, comparison) has a compatibility-warning channel, including for 1.1 non-ASCII line-break incompatibilities.

serde-saphyr observer (separately selected): strict booleans; no legacy octal numbers; merge spelling under the dependency's explicit literal-key (`AsOrdinary`) policy. For `012` it infers a float and reports `Unsupported` with `yaml_saphyr_type_disagreement`, never typed equivalence, under either admitted version directive.

#### YAML character domains and original byte offsets

- Single- and double-quoted input: `nb-json` domain ([YAML 1.2.2 §5.1](https://yaml.org/spec/1.2.2/#51-character-set)): literal DEL, C1 characters and noncharacters are data; raw C0 controls other than tab and physical line breaks reject. Plain scalars, block scalars, comments: narrower `c-printable` domain. Borrowed and iterator-backed input alike.
- Encoding detection: UTF-8, UTF-16LE/BE, UTF-32LE/BE, in [§5.2](https://yaml.org/spec/1.2.2/#52-character-encodings) order, from an explicit BOM or the leading ASCII/null pattern. Invalid or truncated code units and unpaired surrogates reject: no replacement characters, no prefix acceptance. Admission and cancellation precede decoding.
- `yaml::Document::source()`: decoded UTF-8 presentation, borrowed from the document. Node spans, lexical partitions, semantic source indices and diagnostics address the **original input bytes** (BOMs, UTF-16 surrogate pairs and CRLF included): never index the decoded view with them for wide-encoded input; only wide encodings allocate that bounded presentation.

#### Block scalar endings and numeric conversion

EOF is not an implicit line break.

- Strip, clip and keep (literal and folded) use the actual final content break (LF or CRLF, normalized to LF); clip and keep append no LF when the last content line ends at EOF (*observed*: `a: |`, `  x`, `  y` without final LF yields `"x\ny"`).
- An indentation-only EOF tail after a nonempty content line adds no empty-line break; real trailing empty lines follow the chomping mode.
- Productions: [§8.1.1.2, production 165](https://yaml.org/spec/1.2.2/#8112-block-chomping-indicator); content productions 173 and 182; [production 70](https://yaml.org/spec/1.2.2/#64-empty-lines) (an empty content line needs an actual `b-as-line-feed`) and 168 (only such lines are retained). The header break is not content.
- Native typed view, checked JSON conversion, normalized YAML and typed observer must agree on these values; source bytes and occurrence spans stay original. The pinned JEF9/02 and L24T/01 oracles conflict: [Held YAML oracle conflicts](#held-yaml-oracle-conflicts).

Integer radix conversion is deferred: parsing, source indexing and same-profile serialization leave hexadecimal and octal scalars unconverted; JSON conversion and exact-value consumers request decimal on demand (base-1,000,000,000 limbs; allocation bounded before growth; cancellation checked at each chunk and each 1024-limb work block). No subquadratic claim; no machine-number precision restriction.

### TOML

- Accepts: pinned 1.1 grammar: new escapes, optional seconds, multiline and trailing-comma inline tables, every key, table and array-of-tables (AOT) form, typed datetimes, nonfinite floats; a leading UTF-8 BOM and an empty document (*observed*).
- Preserves: exact scalar view keeps finite numeric lexemes and every fractional-second digit; native upstream float and nanosecond accessors alone do not.
- Types: integer, float, datetime, string, absence and null are not collapsed into a JSON funnel; integer, float and Boolean do not merge.
- Zero: integer `-0`, `+0`, `0` are one integer under value comparison (contextual source-unit comparison included), distinct under exact-spelling policy. Floating `-0.0` keeps its separately selected IEEE signed-zero policy.
- Normalizes: may write tables and AOT as inline tables and arrays; complete typed comparison relates both forms. *Observed*: quoted keys; `[t]` becomes `"t" = {"n" = 1}`; `[[aot]]` becomes `"aot" = [{"k" = 1}, {"k" = 2}]`; lexemes `-0`, `+0`, `07:32` and a 12-digit fraction are kept; `"\e\x41"` becomes `"\u001bA"`.
- `Document::raw` and `Document::scalar` require native-node ownership, not merely an in-bounds span: foreign or cloned nodes reject even when spans and document lengths coincide, also for nested arrays, inline tables, ordinary tables and AOT values.

The [checked JSON projection](cli.md#check-a-toml-projection-into-json) reports numbers a binary64 receiver cannot represent exactly. `regen_formats::toml::fits_binary64` checks a signed decimal token of up to 1,200 bytes using integer arithmetic. After canceling factors of five, the odd significand can have at most 53 bits. Its lowest and highest set bits must lie between exponents −1074 and 1023. Both signs of zero fit. The short decimal `5e-324` rounds to the smallest positive subnormal, whose exact value is 2⁻¹⁰⁷⁴.

#### Inline pairs and diagnostic precedence

- Permitted (TOML 1.1): physical newlines and comments between inline-table pairs, including after trailing commas, and within array, inline-table and multiline-string values.
- Not permitted: a physical newline within a key, or between a key, its equals sign and the start of its value, also for dotted and quoted keys and pairs nested in arrays or inline tables. Escaped newlines in quoted keys remain data.
- Refusal: `InvalidInput` / `toml_inline_pair_layout`, Input phase, at the first offending newline's original byte offset (the CR for CRLF), keeping the ordinary provider's Source diagnostic binding. Code, phase, both offsets *observed*; exit 2.
- Order: input, memory and UTF-8 admission first; lexical depth exhaustion at the selected `Limits.depth` anywhere in the scan precedes layout rejection.
- The grammar parser enforces `Limits.depth` on descent into arrays and inline tables, including during error recovery. Both named capacities allow at most 64 open collections. The standalone TOML reader accepts an explicit depth up to 128. A dotted key can extend an existing dotted table. It cannot reopen an implicit parent created by a table header.
- Other grammar is the pinned parser's: a duplicate key gives `toml_syntax` with the parser's message (*observed*).

### CommonMark

Available with the `markdown` feature.

- The reader accepts the pinned block, inline, reference, raw-HTML, fence, escape and entity alternatives and standalone GFM pipe tables with at most 4,096 columns.
- Preserves: reference definitions, duplicate unrendered ones included, stay source occurrences even where serialization expands references.
- Normalizes: reconstructs grammar, including nested list and block-quote context and collision-safe fences; hides no raw copy.
- Final newline can be domain-visible for raw HTML: select it explicitly and assess the resulting relation; rendered bytes are not always preserved. Plain mode never reports metadata errors.
- `markdown::partition` accepts original byte slices; `markdown::Document::source()` returns the original `&[u8]`, not a whole-file UTF-8 view. Delimiter, metadata, body, reference and lexical spans address that slice.
- Malformed region: diagnostics use its encoding and stop at its original boundary; it keeps unknown original-byte intervals; other regions keep their lexical partitions.
- Writer: decoded data stays separate from lexical controls (whitespace entities never become indentation or paragraph separators); setext headings, emphasis context, list tightness and markers and empty block quotes are kept; email autolinks become explicit `mailto:` destinations; only writer-generated gaps may shrink at container boundaries; raw HTML and code whitespace are data.
- Rendering supplies the missing raw-HTML block-boundary newline; it rewrites no source data and sanitizes no HTML.

### YAML and TOML frontmatter

The default build can [normalize and index](../convert.md#markdown-with-front-matter) a Markdown body with a YAML header (`yaml-frontmatter`, `---`) or a TOML header (`toml-frontmatter`, `+++`). Neither profile converts to a different format. In a build without default features, `frontmatter` selects all three parsers.

- Framing precedes child decoding. Delimiter lines are exact raw bytes, never reinterpreted in the metadata's encoding; metadata and body decode independently.
- Opener: ASCII opening delimiter at byte zero; no leading BOM or whitespace is stripped to find it. No opener, or plain mode: the whole original CommonMark source is used.
- Closer: first subsequent exact matching line, ended by LF, CRLF or EOF.
- YAML metadata admits its own UTF-8, UTF-16 or UTF-32 encoding; TOML metadata and the CommonMark body are UTF-8.
- Original metadata and body offsets include CRLF; wide metadata does not shift body reference identities.
- A valid standalone YAML document need not stay valid after raw framing appends a newline: those bytes are decoded without stripping or repairing the suffix.

## Plain RST

The `rst` feature installs `rst-docutils023-blocks`. Add `markdown` for `rst-to-commonmark-checked`, `commonmark-to-rst-checked`, `rst-to-asciidoc-checked` and `asciidoc-to-rst-checked`. Add `html-convert` for `rst-to-html-checked` and `html-to-rst-checked`. Each conversion reparses its output and compares ordered block and inline values.

Select `rst-values` for a round trip starting in RST. On the CommonMark and HTML routes through RST, `document-values` compares the ordered block and inline values. It ignores layout whitespace between HTML blocks, line wrapping and tight versus loose list spelling. Use `bytes` to check original spelling.

The six heading levels use `=`, `-`, `~`, `^`, `"` and `'` underlines. The reader accepts emphasis, strong text, literal spans, explicit links, image directives with alt text, bullet and numbered lists, quotes, literal and code blocks, transitions and five standard admonitions. Rectangular simple and pipe tables require a table-capable peer. The reader limits block nesting to 24 levels and respects smaller caller limits. Unsupported constructs stop with a declared refusal, including `rst_directive`, `rst_inline`, `rst_structure`, `rst_table`, `rst_commonmark_table`, `rst_markup_peer` and `rst_unrepresentable`. Inspect `regen rules --from html --to rst` for the specific unsupported HTML elements.

XHTML uses the HTML intermediate. XML uses HTML then XHTML, reversing the sequence on import. The existing JSON document view and native normalization retain their separate reader. YAML and TOML use JSON as the only intermediate.

## Requirements formats

ReqIF, reStructuredText with Sphinx-Needs, `needs.json` and SysML v2 share a requirements view. A requirement keeps one address across formats, so you can measure the supported conversions element by element.

The default build includes `reqif`, `rst-needs`, `needs-json`, `sysml` and `sysml-json` ([feature sets](features.md)). Run these examples from `examples/transformations/inputs/requirements/`. [`requirements_pages.rs`](../../crates/regen-cli/tests/requirements_pages.rs) runs each command with the built binary and compares its output with the quotation (`…` elides).

```sh
regen capabilities --select formats
```

```text
{"format":"regen.view/1", … {"name":"reqif","read":true,"profile":"reqif12-xsd20110401-utf8","model":true},{"name":"rst-needs","read":true,"profile":"rst-sphinx-needs92","model":true},{"name":"needs-json","read":true,"profile":"needs-json-format1","model":true},{"name":"sysml","read":true,"profile":"sysml20-textual-requirements","model":true}…]}}
```

| CLI name | Media type | Result file | Grounds |
| --- | --- | --- | --- |
| `reqif` | `application/x-reqif` | `result.reqif` | OMG ReqIF 1.2 (formal/2016-07-01), `reqif.xsd` (dtc/11-04-05) and its XHTML driver (dtc/11-04-06); prostep ivip Implementation Guide 1.10, non-normative |
| `rst-needs` | `text/x-rst` | `result.rst` | reStructuredText as shipped in Docutils 0.23; Sphinx-Needs 9.2.0 |
| `needs-json` | `application/json` | `needs.json` | *The `needs.json` exchange contract*, `ub-needs-exchange` 1.1.0, in Sphinx-Needs 9.2.0 |
| `sysml-json` | `application/json` | `result.sysml.json` | Systems Modeling API metamodel `20250201` |
| `sysml` | `text/x-sysml` | `result.sysml` | OMG SysML 2.0 Part 1 (formal/2026-03-02), KerML 1.0 (formal/2026-03-01) |

- The ReqIF media type is deliberately no XML type: a `.reqif` served as XML would let a browser run the XHTML inside it.
- Each reader is ReGen's own code; the build takes no XML, RST or SysML crate. No reader opens a URL or a file a document names.

### The requirements view

- One tree for every profile ([`requirements-view.schema.json`](../../crates/regen-formats/contracts/requirements/requirements-view.schema.json)): `/items/ID` with `type`, `title`, `text`, `attributes/NAME`; `/links/TYPE/SOURCE/TARGET`; `/documents/N` with an `outline` of items, headings, text and carried units. `/items/REQ-R01/text` is the same requirement's text in all four formats.
- Item key: the ReqIF `IDENTIFIER`, the need's `:id:`, or, in textual SysML, the short name where it is unique in the file and the qualified name otherwise. An element export uses the short name, then the requirement identifier, then the qualified name. It refuses items that share a short name (`sysml_json_member`, exit 2) instead of keying them by qualified name; give them distinct short names or export their packages separately. Keys are carried as written: no case folding, no replacement.
- A link is its triple, so one requirement verified by four cases is four links. Direction is fixed: `verifies` runs from the case, `satisfies` from the design element, `derives` from the derived requirement.
- What only one format has stays in a member named after it (`reqif`, `rst`, `needs`, `sysml`) and changes no shared address.
- Rich text: nodes `{"e": NAME, "c": [...]}` and string runs. Shared constructs carry XHTML names in every format (`p ul ol li em strong code pre a sub sup br`); a format's own keep theirs.
- Nothing is computed that the file does not state: no default applied, no title derived, no Python, template, filter or dynamic function run. Absent stays absent.
- `X-to-json-checked` writes the view as JSON; `json-to-X-checked` reads it back. Dates are written as their lexeme in a JSON string.

### Resources

| Option | MCP argument | Document | Read by |
| --- | --- | --- | --- |
| `--needs-config FILE` | `needs_config` | TOML with a `[needs]` table: the file Sphinx-Needs loads with `needs_from_toml` | `rst-needs`, `needs-json`; never `rst` |
| `--mapping FILE` | `mapping` | `regen.requirements-mapping/1` ([schema](../../crates/regen-formats/contracts/requirements/requirements-mapping.schema.json)); `regen.records-mapping/2` for reversible record conversions (`minted` required even when empty; `/1` accepted on read for compatibility; [schema](../../crates/regen-formats/contracts/requirements/records-mapping.schema.json)) and forward-only [table imports](../decisions.md#compare-two-conversions-of-the-same-table) (`minted` omitted; [schema](../../crates/regen-formats/contracts/requirements/table-mapping.schema.json)) | Conversions between formats |
| `--loss FILE` | `loss` | `regen.requirements-loss/2` ([schema](../../crates/regen-formats/contracts/requirements/requirements-loss.schema.json)) | Conversions between formats |

- `convert`, `normalize`, `roundtrip`, `measure` and `trace` take all three; each is captured and bound into the invocation by digest. A profile that reads no resource ignores it. `regen capabilities --select resources` lists them.

#### Configure Sphinx-Needs

Without `--needs-config` no directive is a need. ReGen never searches for configuration, reads it from `conf.py` or executes it. [`sphinx-needs-config-keys.json`](../../crates/regen-formats/contracts/requirements/sphinx-needs-config-keys.json) classifies each 9.2.0 option:

- Read: `types`, `fields`, `links`, `id_regex`, `id_required`, `title_optional`, …
- Computed: accepted and recorded. Conversion out of RST refuses with `rst_needs_config_computed` unless `computed: authored-only`.
- Unused: no effect.

An unknown key gives `sphinx_needs_config_key`; a value of the wrong shape gives `sphinx_needs_config`.

- `id_regex` is matched by a bounded matcher of a Python-regex subset (literals, `.`, classes, groups, `|`, `?`, `*`, `+`, `{m,n}`, `^`, `$`; at most 256 characters); a pattern outside it is `sphinx_needs_id_regex`.
- `[regen.rst.directives]` in the same file maps a directive name to `"body"`, `"literal"` or `"none"`, which settles `rst_directive_ambiguous` for it. Sphinx-Needs reads only its own table.

#### Map types and select losses

| Mapping member | Meaning |
| --- | --- |
| `identity` | Use `identifier`; `foreign-id` gives `requirements_mapping`. |
| `reqif` | `timestamp`, `source_tool`, `title`, `foreign_id`, datatype bounds, attributes read as text, title and heading, and renames of types, links and attributes |
| `needs` | Renames of types, links and fields |
| `sysml` | Map each type to `requirement`, `verification`, `part` or their definitions; map links to `satisfy`, `verify`, `derive`, `refine` or `dependency`. Rename attributes. A `null` entry omits the type, link type or attribute under `mapping-exclusion`. |

A missing required target value stops conversion with `req_reqif_timestamp`, `req_reqif_datatype_bounds` or `req_sysml_type`.

The closed loss document requires all three members: `residue` `exclude|refuse`, `text` `reduce|refuse`, `computed` `authored-only|refuse`. Without `--loss` the caller selects none of these options. See [Requirements losses](#requirements-losses) for policies applied by the conversion or mapping.

### ReqIF

- Reads one XML 1.0 document in UTF-8 (a BOM accepted) whose root is `REQ-IF` in the namespace `http://www.omg.org/spec/ReqIF/20110401/reqif.xsd`, `REQ-IF-VERSION` `1.0`, with every complex type of `reqif.xsd`. Beyond XML Schema validity, the profile enforces ReqIF graph and typing constraints: duplicate relation endpoints (`reqif_relation_duplicate`), wrong-kind or conflicting references (`reqif_reference`), values outside their declared datatype or repeated for a single definition (`reqif_value`), and disallowed XHTML markup (`reqif_xhtml`). Unsafe XML constructs and limit violations are also refused.
- With the `reqif` feature, the CLI commands `convert`, `normalize`, `measure`, and `trace` read a `.reqifz` input as a ZIP exchange; chained `--via` conversions and `roundtrip` refuse packed `.reqifz` inputs with `chain_packed` (exit 3). Exactly one regular file must end in `.reqif` (case-insensitive). For `reqifz_multiple_documents`, extract the named component you intend to convert. Names must be portable and distinct without regard to ASCII case. Encrypted members, links and special files are refused.
- The evaluator sees the XML member. Unit addresses, spans and artifact digests refer to those bytes, not ZIP offsets. `convert` and `normalize` stream other regular members as opaque copies and install them with the result. Their paths, sizes and SHA-256 digests are in the command's `exchange` report. A plain `.reqif` never opens sibling attachments. Inline `data:` URIs remain XML attribute text.
- MCP `regen_measure`, `regen_measure_set`, and `regen_trace` accept rooted `.reqifz` files for artifacts declared as ReqIF. MCP `regen_convert` returns `next.action: use_cli` for a `.reqifz` source; use the CLI to install the result and its attachments together.

#### ReqIF keys, carried values and unresolved references

Use `LONG-NAME` as the key for a spec type, attribute definition or enumeration value only if it is present, nonempty, unique in scope and not an identifier. Otherwise the key is `IDENTIFIER`; the residue entry records `keyed-by: identifier` and retains any stated name as `long-name`.

ReGen recognizes `ReqIF.Text` as the item's `text` and `ReqIF.Name` as its `title` by `LONG-NAME`. Use `reqif.text_attribute` and `reqif.title_attribute` in the mapping to name alternatives.

- Carried as data: a value outside `MIN`, `MAX` or `MAX-LENGTH`; a second value of a single-valued enumeration (as a set); XHTML `class`, `id` and `headers`; namespace prefixes on XHTML (resolved); each child of `TOOL-EXTENSIONS` as one opaque unit; `IS-SIMPLIFIED` with the original value; `object` data, `href` and `xsi:schemaLocation` as strings, never opened.
- Unresolved references: a `LOCAL-REF` that names no element of the document is carried under its identifier, and `/reqif/unresolved` maps each missing identifier to the reference that names it; a value whose definition is missing is one opaque unit (`reqif/opaque`). Nothing is inferred about the missing element. Records carry `unresolved_references:N`.

#### ReqIF refusals

The profile implements the exchange document of clauses 9 to 11, not the exchange protocol of clause 8. Input refusals exit 2 except `limit_exceeded`, which exits 5. Each has a fixture under `reqif/refused/`.

| Code | Input boundary |
| --- | --- |
| `utf8`, `xml_encoding`, `xml_version`, `xml_syntax`, `xml_namespace`, `xml_character` | XML input rules, including a declared encoding other than UTF-8 |
| `xml_doctype`, `xml_entity` | Any document type declaration (no DTD or entity declaration); any entity other than the five predefined |
| `reqif_schema`, `reqif_version`, `reqif_identifier` | Content disallowed by the schema, wrong version or invalid identifier |
| `reqif_reference` | Reference to an element of another kind, or references of two kinds naming the same missing identifier |
| `reqif_value` | Value outside its datatype, or two values of one definition on one element |
| `reqif_xhtml` | Element outside the driver's modules |
| `reqif_relation_duplicate` | Two relations of one type between the same items |

Conversion into JSON refuses `INF`, `-INF` or `NaN` with `reqif_json_nonfinite`.

#### Pack an exchange and inspect refusals

From `examples/transformations/inputs/requirements/`, pack the supplied XML document, then use that exchange as input:

```sh
regen normalize --format reqif --input lock.reqif --destination project.reqifz --output bundled
regen convert --from reqif --to json --input bundled/project.reqifz --output json
regen normalize --format reqif --input bundled/project.reqifz --output packed
regen normalize --format reqif --input bundled/project.reqifz --destination result.reqif --output unpacked
```

```text
Installed bundled/project.reqifz. Evidence none from the default: no record kept.
Installed json/result.json. Evidence none from the default: no record kept.
Installed packed/result.reqifz. Evidence none from the default: no record kept.
Installed unpacked/result.reqif. Evidence none from the default: no record kept.
```

An XML refusal has the same code inside or outside an exchange:

```sh
regen normalize --format reqif --input reqif/refused/xml_doctype.reqif --output refused
```

```text
regen: conversion: xml_doctype: a document type declaration (byte 39)
regen: provider_operation: compiled provider did not complete
```

```sh
regen measure --from reqif --to reqif --input reqif/unresolved-object.reqif --output fragment \
  --select caveats
```

```text
{"format":"regen.view/1", … "selected":{"caveats":["single_input","producer_asserted_mapping","correlated_parser","no_independent_oracle","opaque_not_validated","unresolved_references:1"]}}
```

### reStructuredText and Sphinx-Needs

- `rst` reads the block structure of reStructuredText as Docutils 0.23 defines it; `rst-needs` reads the same and, under `--needs-config`, the need directives of Sphinx-Needs 9.2.0.
- Parsed: sections (a top-level section is a document with its label as `id`, a deeper one a heading; levels by order of first use), paragraphs, bullet lists, enumerated lists (arabic, `#`, letters and roman numerals, written back in the enumeration read), definition and field lists, literal blocks, block quotes, transitions, and inline markup by the specification's recognition rules.
- A need directive must name a configured type with matching case. `.. REQ::` where `req` is declared gives `rst_syntax_unsupported`: Sphinx-Needs creates no need for it. The argument supplies `title`, `:id:` the required key and the body `text`. Nested needs nest in the outline. The field schema types each option as a string, integer, number, boolean, date or list with `;`. Link options give `/links/OPTION/ID/TARGET`; `TARGET[condition]` stays as written.
- Carried as written and never interpreted: a directive outside the built-in table, comments, hyperlink targets, substitution definitions, footnotes, citations, tables, line blocks, option lists, doctest blocks. `.. include::` is carried unexpanded where it stands; records carry `unexpanded_includes:N`.

#### Distinguish authored needs from build results

A build can produce needs or values that the file does not state. ReGen reads and carries computed directives (`needtable`, `needextend`, `needimport`, …), templates and dynamic values (`[[…]]`) but refuses to convert them out of RST with `rst_needs_computed_directive`, `rst_needs_template` or `rst_needs_dynamic_value`. Computed configuration gives `rst_needs_config_computed` unless the caller selects `computed: authored-only`.

- Refused on input, exit 2: `utf8`, `rst_syntax_unsupported` (what Docutils reports as an error), `rst_title_level`, `rst_directive_ambiguous` (a carried unit holds a line that reads as a need directive), `rst_inline_ambiguous` (inline markup beside a non-ASCII character whose Unicode category decides it), `sphinx_needs_config`, `sphinx_needs_config_key`, `sphinx_needs_id_regex`, `sphinx_needs_id_missing`, `sphinx_needs_id_duplicate`, `sphinx_needs_id`, `sphinx_needs_option`, `sphinx_needs_value`, `sphinx_needs_title_missing`; `limit_exceeded`, exit 5.

```sh
regen measure --from rst-needs --to rst-needs --input rst/manual.rst \
  --needs-config rst/ubproject.toml --output manual --select caveats
```

```text
{"format":"regen.view/1", … "selected":{"caveats":["single_input","producer_asserted_mapping","correlated_parser","no_independent_oracle","opaque_not_validated","unexpanded_includes:2"]}}
```

### `needs.json`

- Read as `ub-needs-exchange` 1.1.0 specifies: a JSON object; `format_version` absent or `1`; `current_version` and its records; `needs_schema` defaults merged under each record; a legacy `description` as `content`. `content` is parsed as RST; another `doctype` is `needs_json_doctype`.
- Links: fields whose schema property has `field_type: links`; without a schema, the link types of `--needs-config`, else `links`. Back links, the fields a build computes and values that are objects are residue; every other field is an attribute, `null` included.
- Stricter than the contract, each a refusal: a duplicated key (`duplicate_key`); a finding the contract reports and reads past (`needs_json_record_not_object`, `needs_json_id_mismatch`, `needs_json_defaults_removed_without_schema`); `NaN`, `Infinity`, lone surrogates. The contract's own refusals keep their names with the prefix `needs_json_`; a record without a string `title` and `type` is `needs_json_record`.
- Written as the needs builder writes: keys sorted, `", "` and `": "`, non-ASCII escaped, one line; a need without a title as `"title": ""`, the one value the format demands. A file with more than one version is refused in same-profile writing (`needs_json_versions`).
- The direct peer is `rst-needs`. Use `--via rst-needs` for the JSON document view, SysML or ReqIF. A Needs exchange has no specification identifier. For ReqIF, supply `reqif.specification_id` in the mapping alongside the timestamp, tool and title. The writer accepts this identifier only for one unlabeled document and checks its syntax and uniqueness.

```sh
regen convert --from rst-needs --to needs-json --input rst/trace.rst \
  --needs-config rst/ubproject.toml --output built
```

```text
Installed built/needs.json. Evidence none from the default: no record kept.
```

### SysML v2

- The whole lexical grammar of KerML 1.0 with the SysML reserved words; any `.sysml` file either tokenizes or is `sysml_lexical`.
- Members read: packages (a top-level one is a document, a nested one a heading), imports (residue, never followed), requirement, part and verification definitions and usages with `doc` and literal attributes, and the relations `satisfy`, `objective { verify }`, `#derivation connection`, `#refinement dependency` and `dependency`. Every other member is carried as its source text, bracket-balanced and not parsed.
- References resolve lexically, without the members a definition or usage inherits from the model libraries: a name equal to an inherited library feature (`self`, `subj`, `start`, `done`) is read as the file's own element. Records carry this in the profile's validity statement.
- Refused on input, exit 2: `utf8`, `sysml_lexical`, `sysml_unbalanced`, `sysml_syntax`, `sysml_item_key` (two items with one key); `limit_exceeded`, exit 5. A carried member that names a requirement, a verification or a relation between them refuses every conversion out of SysML: `sysml_opaque_requirement`.
- The textual reader resolves a name only through namespaces it read completely; an import, a specialization or an unread member stops it, and the statement stays opaque (`sysml_opaque_requirement` on conversion, exit 3). An export states the engine's resolution as a link, so the two views of one model differ in that link, and converting the export to text can refuse `req_sysml_reference_undeclared` (exit 3).
- For Systems Modeling API elements, select `sysml-json` rather than textual `sysml`.

#### Choose keys that the destination accepts

ReqIF and RST needs require an identifier as each converted item's key. Give every requirement, part and verification, including definitions, a short name (`part def <HW1> 'Fuel pump'`, `requirement <R1> 'Max speed'`). Give each top-level package one too (`package <SPEC> Name`).

Without a short name, a textual item in a package uses its qualified name, which contains `::`. ReqIF refuses it with `sysml_reqif_identifier` (exit 3); RST needs refuses it with `sysml_needs_id` (exit 3) unless `id_regex` admits it. Text and the JSON view accept qualified keys. A valid key still cannot make an opaque requirement convertible:

```sh
regen convert --from sysml --to reqif --input sysml/carried.sysml --output carried \
  --mapping witness/mapping.json --loss witness/reduce.loss.json
```

```text
regen: conversion: sysml_opaque_requirement: a member the profile does not read names a requirement, a verification or a relation between them: converting around it could lose a requirement (byte 789)
regen: provider_operation: compiled provider did not complete
```

### SysML v2 element arrays

`sysml-json` reads one UTF-8 JSON array of element payloads or `{identity,payload}` records. Each payload has a nonempty string `@id` and `@type`; its record identity is an object holding only the matching `@id`. Supply an array, not an API page, commit or project wrapper. Nothing is fetched. The writer's member names and wire types follow the [Systems Modeling API schemas](https://github.com/Systems-Modeling/SysML-v2-API-Services/tree/0af711b14bbcea7b240bb0a3a65817ae68302092/conf/json/schema/metamodel) (`20250201`). The reader checks identity, ownership and the members it projects, not complete metaclass objects.

`owningRelationship` names the relationship, not the owner of its related element. `owningRelatedElement` names the element that owns a relationship. Their opposites `ownedRelationship` and `ownedRelatedElement` supply containment order; owning membership ends also identify parent and child.

If supplied, `owner`, `owningNamespace`, `owningMembership` and `ownedElement` must agree with those ends. A package or an independently keyed item can start the outline when its owning relationship is outside the export. Library records with external ownership stay in the records; members of a locally owned library package are read like other members. Every ownership end of a non-root element without this exemption must resolve locally.

#### Whole-file and named-root exports

The [destination key rules](#choose-keys-that-the-destination-accepts) apply to element arrays too. An exported requirement can use its requirement identifier if it lacks a short name. Without either, an item in a package uses its qualified name.

With the pinned Pilot Implementation 2026-09.1, use `python3 scripts/reference_engines.py run sysml-v2-pilot FILE --export-elements --result OUT` for whole-file payloads. Use Jupyter `%export NAME` or `--export-root NAME` instead of `--export-elements` for named-root records. A named package may omit its enclosing namespace and sibling statements.

Its items keep the keys they have in the whole file. Writing text refuses `req_sysml_view` (exit 3) where an item is keyed by its qualified name and the export omits an enclosing package; export the whole file (`--export-elements`) for that conversion. The [reference-engine test](../../crates/regen-formats/tests/sysml_json_engine.rs) compares project items, values, links and ordered outlines. It sets aside API records, imports, default public visibility and opaque outline members that hide no requirement.

#### Project items, documentation and attributes

Packages give the document and outline. Named requirement, part and verification definitions and usages give items. Use the short name or requirement ID as key, then the payload's `qualifiedName`, then the path of declared names. Spell each name as in SysML text (`'Vehicle requirements'::'Max speed'`). No `@id` enters a key.

Conflicting keys or a control character other than tab, newline, backspace or form feed in a path name give `sysml_json_member` (exit 2). ReGen never changes a key between export forms. An item without a declared name or short name stays in the records. The declared name supplies the title.

- Local typing, specialization, subsetting, redefinition and literal multiplicity give notation residue when the declaration can be spelled. Otherwise the declaration remains in the records without a partial specialization.
- All documentation of an item joins in its text; the textual reader uses its first `doc` and carries later ones. Blank lines separate paragraphs. Each line loses leading and trailing space, tab and form feed; consecutive lines join with one space. A direct, named attribute assigned a string, integer, rational or Boolean literal gives a view attribute.

  Unary `-` with one numeric literal gives its negative. Default and initial values, other expressions, quantities, enumeration values, valueless or redefining attributes, and attributes or documentation inside another feature stay in the records. Conversions out declare `format-residue-loss` once for the element records (`/sysml`), not per construct. Subjects, constraints and untagged connections are not requirement links.

#### Resolve local references and link endpoints

`documentation`, an attached `Documentation.documentedElement`, an attribute's `FeatureValue.value` and a projected unary operator's `argument` must resolve locally. Consulted `MetadataUsage.metadataDefinition` targets must also be local; their qualified names distinguish refinement and derivation tags. An owning `Annotation` may supply the annotated element.

| Relationship | Endpoints |
| --- | --- |
| `Dependency` | `client` and `supplier` |
| `SatisfyRequirementUsage` | `satisfiedRequirement` and `satisfyingFeature` for `satisfy R by P`, or `owningType` for `satisfy R` inside a part |
| `RequirementVerificationMembership` | `verifiedRequirement` |
| Derivation-tagged `ConnectionUsage` | `connectorEnd`, `ownedReferenceSubsetting` and `ReferenceSubsetting.referencedFeature` |

The Pilot supplied the explicit subject both inside a part and at package level. For an explicit `by` subject it writes a local subject parameter whose `FeatureValue.value` is a `FeatureReferenceExpression`. Its `referent` names the satisfying part and must agree with `satisfyingFeature` when both are present. The containing part cannot substitute for this endpoint.

An export records the engine's resolution as a link, even where an import, specialization or unread member blocks [textual resolution](#sysml-v2). Writing that link as text can give `req_sysml_reference_undeclared` (exit 3).

#### Preserve captured rows or generate identities

`sysml.elements` carries each input row, including fields outside the projection. The first row selects payloads or whole records; a row of the other form gives `sysml_json_member` (exit 2). Write-back returns the input form only when the projection agrees. ReGen refuses inconsistent edits rather than overwriting either copy.

A `carried-element` syntax unit counts each unrecognized metaclass. ReGen does not validate these elements against their metaclass. Captured IDs survive write-back. For generated identities:

- The writer uses `/file` for the file namespace. Append `/{role}:{size}:{name}` per path component, with `size` the decimal UTF-8 byte length of `name`. A `package` uses its declared name, or short name if it has no name; `unnamed-package` uses its zero-based ordinal among unnamed siblings. An `item` uses its requirements-view key, never its title. For `/file/package:4:Demo/item:1:R`, SHA-256 of the UTF-8 path is `764061a37633bd0509187884123f9f54a1dec79c52577d1faee127ba3898875c`. Take the first 16 bytes, set the version nibble to 8 and the high two variant bits to `10`: `764061a3-7633-8d05-8918-7884123f9f54`.
- A named `attribute` and numbered `documentation` extend the item path. `value`, named for its literal metaclass, extends the attribute path. `membership`, named for its membership metaclass, extends the path of the member it owns. `implicit` uses `result` or `subjectParameter`.

  Links start at the source's UUID string (not its path) and append the link kind and target UUID as a component. The shared verification objective uses `implicit:9:objective` under the verification UUID. Derivation ends add `original` or `derive` with the endpoint UUID. Other components are `relationship` (`annotation`, `references`, `typing`) and `metadata` (classifier name); a local classifier starts at `/library:{size}:{library}`. Captured IDs are preserved.

#### Element graph diagnostics and limits

Input refusals exit 2. `json_syntax`, `duplicate_key`, `utf8` and `bom` retain the JSON reader's offsets. Unsupported conversions exit 3.

| Code | Cause or remedy |
| --- | --- |
| `sysml_json_shape`, `sysml_json_member` | Supply one array. Correct the indicated member or conflicting owner. |
| `sysml_json_duplicate_id` | Give the second element a different identity. |
| `sysml_json_reference`, `sysml_json_owning_cycle` | Include the required local element or break the ownership cycle. |
| `json_sysml_json_null` | Omit a null attribute rather than inventing a literal. |
| `req_sysml_graph` | The mapped ReqIF or Sphinx-Needs view has no faithful element graph. |
| `json_sysml_json_shape` | Supply an agreeing requirements view or remove a construct the element writer cannot reproduce. |
| `req_loss_unselected` | Text conversion would discard API-only values. Retain the JSON view or explicitly select `format-residue-loss`. |

The graph obeys the run's byte, memory, unit and ownership-depth limits. The writer charges one unit and 192 bytes per generated metaclass member and bounds output bytes separately. `limit_exceeded` exits 5.

`sysml-to-sysml-json` refuses textual members the element writer cannot represent, including actions and typed attributes without a literal. Selecting a loss policy does not admit them.

#### Not supported

- `sysml_json_opaque_requirement` (exit 2) refuses a negated satisfaction, a satisfaction without projected ends, a dependency without exactly one projected client and supplier, or a tagged derivation with a non-item end. A verification outside a case objective has no source: to a projected requirement it refuses; to another element it stays in the records. Unsupported satisfactions include `satisfy R by vehicle.engine` (a feature chain), a satisfying attribute, port or action, and `satisfy R;` inside an unnamed part. Keep the model in its source format; selecting residue loss does not change these refusals.
- Unnamed items stay in the records. A relation between one and a projected item refuses (exit 2); a dependency, satisfaction or derivation between unnamed elements stays in the records. A named item inside one is read with its qualified key but placed in no outline, so writing text or RST needs refuses it.
- If a service returns elements in pages, join them into one array; an array missing a required owner refuses `sysml_json_reference` (exit 2).
- Exports of other Pilot releases and other tools have not been checked. A standard-library classifier is recognised in the Pilot's spelling: a library-flagged record with a qualified name and no ownership members. Another writer's spelling can make such a record an item.
- A `library package` reads as a package; text written from it declares `package`, and its library status leaves with the dropped records.

#### Generated elements

A generated array is ReGen's element form of a requirements view. ReGen reads it back; no SysML v2 tool is established to read it as the same model.

| Not derived by this writer | What is written instead |
| --- | --- |
| Inherited types and library features | No library expansion. Unset array members are `[]`; unset scalar members are `null`. |
| Ordinary qualified names and membership defaults | Unset `qualifiedName` and Boolean members are `null`. Visibility is set when the view states it, not inferred as `public`. |
| Lexical position of a dependency or connection statement | The view stores endpoints, not the statement's containing namespace. The writer does not reconstruct its owning membership. |
| Library subject/result parameters | Local implicit parameter elements with generated identities. |
| Satisfaction | The source item owns a feature membership for the satisfaction; `satisfyingFeature` names the subject. The writer does not reconstruct a `by` expression. |
| Dependency and derivation | Written at the root; derivation ends are `ReferenceUsage` elements. |
| Library tags | Typed by local stand-in definitions in a nonstandard package with generated identities, not by the model library's own elements. |
| Documentation | Owned through an `Annotation`, not the Pilot's `OwningMembership`. |

These limits matter when another tool consumes generated elements. Retain the original element records to preserve information that is absent from the view.

### Requirements conversions

The engine test converts exports with `residue: exclude` (`format-residue-loss`), `text: refuse` and `computed: refuse`, using the source directory's mapping and needs configuration. Into RST needs, present but empty documentation refuses `req_needs_value` (exit 3). A negated satisfaction at package level or inside a part refuses all three directions on input (exit 2).

| Conversion | From, to | Declared inverse |
| --- | --- | --- |
| `same-profile` | Each of the six to itself | None |
| `reqif-to-json-checked`, `json-to-reqif-checked` | `reqif` and `json` | Each other's |
| `rst-needs-to-json-checked`, `json-to-rst-needs-checked` | `rst-needs` or `rst`, and `json` | Each other's |
| `sysml-json-to-json-checked`, `json-to-sysml-json-checked` | API elements and the JSON requirements view, including carried elements | Each other's |
| `sysml-to-sysml-json`, `sysml-json-to-sysml` | A generated array is ReGen's element form of a requirements view. ReGen reads it back; no SysML v2 tool is established to read it as the same model. | Text to elements to text, for accepted requirements |
| `reqif-to-sysml-json`, `sysml-json-to-reqif`, `rst-needs-to-sysml-json`, `sysml-json-to-rst-needs` | The textual profile's mappings and selected losses. A generated array is ReGen's element form of a requirements view. ReGen reads it back; no SysML v2 tool is established to read it as the same model. | None |
| `sysml-to-json-checked`, `json-to-sysml-checked` | `sysml` and `json` | Each other's |
| `reqif-to-rst-needs`, `rst-needs-to-reqif` | `reqif` and `rst-needs` | Each other's |
| `reqif-to-sysml` | `reqif` to `sysml` | None |
| `sysml-to-reqif` | `sysml` to `reqif` | `reqif-to-sysml` |
| `rst-needs-to-sysml` | `rst-needs` to `sysml` | None |
| `sysml-to-rst-needs` | `sysml` to `rst-needs` | `rst-needs-to-sysml` |
| `rst-needs-to-needs-json` | `rst-needs` to `needs-json` | None |
| `needs-json-to-rst-needs` | `needs-json` to `rst-needs` | `rst-needs-to-needs-json` |
| `rst-needs-to-csv-checked`, `csv-to-rst-needs-checked` | `rst-needs` and `csv` (`id,kind,title,status,links,statement`) | Each other's |
| `critx-plan-to-rst-needs-checked` | `plan` (`critx.plan/1` criteria) to `rst-needs` | None |
| `reqif-to-needs-config` | `reqif` to `toml`, by `--conversion` | None |
| `csv-table-to-requirements`, `tsv-table-to-requirements`, `jsonl-table-to-requirements`, `json-table-to-requirements` | Table to the JSON requirements view, by `--conversion` and `--mapping` | None |
| `json-records-to-requirements` | `json` to `json`, by `--conversion` | `requirements-to-json-records` |
| `requirements-to-json-records` | `json` to `json`, by `--conversion` | None |

- `--from` and `--to` select a conversion; `--conversion MODE` names one the two formats do not select alone (the record conversions, `reqif-to-needs-config`). `regen capabilities --select conversions` lists them with their inverse.
- From ReqIF or Sphinx-Needs into SysML no conversion declares an inverse: rich text, enumerations, dates and the types the mapping leaves out do not return. `--inverse` there answers `inverse_undeclared`.
- `reqif-to-rst-needs` restores a ReqIF file to the byte exactly where its identifiers, definitions and timestamps follow the derivation the writer uses (`ot.TYPE`, `ad.TYPE.NAME`, `rel.TYPE.SOURCE.TARGET`, the mapping's timestamp). The identifiers of a file another tool wrote do not return through RST.
- `reqif-to-needs-config` writes the `[needs]` TOML from the ReqIF definitions: types, fields with their schema and enumerations, link types.
- The record conversions turn a project's own JSON into the view and back under `regen.records-mapping/2` ([schema](../../crates/regen-formats/contracts/requirements/records-mapping.schema.json); `minted` required even when empty, and `/1` accepted on read for compatibility): which array holds records, which member is the identifier, the text, each attribute's kind, each link's type and direction, and what is excluded. Forward-only table imports (`*-table-to-requirements`) also use `regen.records-mapping/2` ([schema](../../crates/regen-formats/contracts/requirements/table-mapping.schema.json)) with `minted` omitted. A member the mapping does not name is `records_member_unmapped`.

```sh
regen convert --from json --to json --conversion json-records-to-requirements \
  --input witness/records.json --mapping witness/records-mapping.json --output view
```

```text
Installed view/result.json. Evidence none from the default: no record kept.
```

#### Read the conversion rules

Each rule table states when a source kind maps to a target kind, is excluded under a policy or is refused with a code. `regen rules --from X --to Y` prints the table and its metrics. `tests/requirements_contracts.rs` compares these tables with `crates/regen-formats/contracts/requirements/rules/` and the format models. The tables describe the conversion for readers and measurements; the conversion does not consult them.

```sh
regen rules --from reqif --to sysml --detail summary
```

```text
{"format":"regen.view/1","view":"summary", … "record":{"format":"regen.rule-tables/1","tables":[{"id":"reqif-to-sysml","source":"reqif12-xsd20110401-utf8","target":"sysml20-textual-requirements", … "conflicts":[],"caveats":[]}],"without_table":[]}, …
```

- A rule that carries a value and changes it says so: `"value": "rewritten"` (a type renamed by the mapping, a ReqIF `div` that becomes a paragraph). A value at the same address that differs is then `mapped` with the rule's reason; under any other rule it is `failed`.
- A conversion that carries a value to another address states it (`Context::moved`, for example a paragraph that leaves the `div` holding it): the value is mapped to the unit at that address, compared there, and the trace links the two addresses under the rule.
- An exclusion names its rule (`Context::exclude_by`). Every reason has one fixed form, `rule CONVERSION/SOURCE/TARGET#RULE: …`, for an exclusion, a rewritten value and a moved one alike, so a reader attributes a value by equality with that text.

#### Rule exercise and stated exceptions

The release gate [`requirements_cases.rs`](../../crates/regen-cli/tests/requirements_cases.rs) measures the frozen `cases.CONVERSION.SET.json` sets with witnesses under `witness/`. It requires every case to meet its expectation, every refusal to be declared and located, and every kind pair to be declared. Each typed value of a completed case must map or be excluded by a named policy.

The gate requires exercise of every rule in its nine tables except those it names with a reason. Examples:

- `rst-needs-to-reqif`: three rules derive a second output from one value (an identifier also written as `ReqIF.ForeignID`, a relation identifier, a hierarchy node identifier). A record links one output per value.
- Record conversions: the array of records and the object of items represent one container in two shapes and never compare equal.
- `reqif-to-needs-config`: the rule for a multi-valued value written as a boolean never fires. The writer uses the schema's array type.

The eight `sysml-json` conversions are outside these sets. Their tests check that every rule that fires is declared and that declared inverses hold. Some declared rows cannot fire, including `sysml/meta-list` in `sysml-json-to-sysml`.

### Requirements losses

A conversion between two requirements formats drops a value only under a named policy, and every excluded unit carries that policy in its disposition.

| Policy | Leaves out | Selected by |
| --- | --- | --- |
| `normalization-loss` | Spelling: XML comments and prefixes, attribute order, white space, RST adornments and wrapping, SysML notes and layout | Always |
| `format-residue-loss` | What only the source format has, and carried units outside items | `residue: exclude` |
| `rich-text-reduction` | Text constructs the target cannot spell; the runs stay | `text: reduce` |
| `authored-values-only` | Nothing in the file: it records that defaults, predicates, derived fields or global options (Sphinx-Needs) or `DEFAULT-VALUE` (ReqIF) exist and were not applied | `computed: authored-only` |
| `needs-computed-fields` | Back links and build-computed fields of a `needs.json` | `residue: exclude` |
| `outline-loss` | Sections and nesting, into `needs.json` | The conversion (*observed*: `rst-needs` to `needs-json` without `--loss`) |
| `mapping-exclusion` | Items, links and attributes of a type the mapping maps to `null` | The mapping |

- The first value only an unselected policy may drop stops the conversion with `req_loss_unselected`, exit 3. Its message names the policy and the document to write. Without `--loss`, every conversion from ReqIF into RST or SysML stops this way at the header. Into flat CSV requirement rows (`rst-needs-to-csv-checked`), top-level document outline headers (`id`, `title`, `kind`) are omitted by default unless `--loss` sets `residue: "refuse"`, whereas non-item prose or sections outside needs always stop with `req_residue_refused` unless `residue: "exclude"` is selected.

#### Refusals that a loss policy cannot override

| Target | Refusal |
| --- | --- |
| Another format | Conditional link (`needs_link_condition`) |
| ReqIF or SysML | Directive in a need's content (`rst_reqif_content_directive`, `rst_sysml_content_directive`) |
| RST | `object`, table or other block (`reqif_rst_text_construct`); a link other than `http`, `https`, `mailto`, `ftp` or relative (`reqif_rst_link_scheme`) |
| RST | Item in no outline or in two (`req_rst_item_placement`); list member containing the separator (`req_needs_list_item`); missing required title (`req_needs_title_missing`) |
| SysML | List (`req_sysml_list`); text containing `*/` (`req_sysml_text_comment_end`, because KerML has no escape for it) |

### Requirements records

- The records follow the same [compact record selection](#compact-records) as every conversion.
- Caveats a record over these formats can carry ([metrics record](metrics.md#the-metrics-record)): `opaque_not_validated` always; `unresolved_references:N` for a ReqIF side that is a fragment; `unexpanded_includes:N` for an RST side; `pairs_by_address` in pair mode.
- Pair mode (`--candidate`) has no records of the conversion, so it links elements by address: a value a conversion moved reads as ended at its address and another as carried in its place.

The synthetic conformance fixtures `set-a` through `set-d` cover different structural mappings, round trips and loss policies. Run the paired comparison from `examples/transformations/inputs/requirements`.

```sh
regen measure --from reqif --to sysml --input projects/set-d/set-d.reqif \
  --candidate projects/set-d/set-d.sysml --output paired --select caveats
```

```text
{"format":"regen.view/1", … "selected":{"caveats":["single_input","correlated_parser","no_independent_oracle","pairs_by_address","opaque_not_validated"]}}
```

- The record conversions and `reqif-to-needs-config` move most of their values between names and values, and state those moves. Over their frozen sets, in typed values:

| Conversion | Population | Mapped | Excluded | Failed | Unknown |
| --- | --- | --- | --- | --- | --- |
| `json-records-to-requirements` | 72 | 44 | 24 | 0 | 4 |
| `requirements-to-json-records` | 144 | 47 | 97 | 0 | 0 |
| `reqif-to-needs-config` | 1,782 | 107 | 1,675 | 0 | 0 |

- The array of records and the object of items are one container in two shapes, so the two never compare equal; the 4 unknown values come from it. Every other conversion accounts for every typed value of its frozen sets.

### Requirements limits

- A measurement or evidence record admits 1,000,000 units per artifact at `bounded` and 4,000,000 at `large`: typed values and the groups of leaves and syntax. A population refusal names the capacity that fits the observed count or advises splitting the artifact.
- Commands naming a requirements format already default to `--capacity large` (64 MiB per report, 1 GiB accounted memory). Use `--evidence none` for the product without a companion. `roundtrip` still writes its comparison. See [Tuning size limits](workload-size.md).
- [ReqIF archives](#reqif) require an exchange-aware command. Markdown content in `needs.json` is not read. You cannot select a version other than `current_version`, a TOML table other than `[needs]` or `identity: foreign-id`.

### Requirements evidence

Reading back a file ReGen wrote checks agreement between its reader and writer on that file. Repeated writes can check determinism. A shared mistake can pass both checks (`correlated_parser`, `no_independent_oracle`). The tables distinguish results on pinned files from comparisons with other engines.

| Pinned suite | Material | Observed on 2026-11-11 |
| --- | --- | --- |
| `reqif`, `reqif-tools` | strictdoc `reqif` samples; exports of DOORS, Enterprise Architect, ReqIF Studio, Polarion; Eclipse RMF builds | Of the 26 files `xmllint` accepts against `reqif.xsd`, 25 are read, each written back valid against the schema; the 26th declares an encoding other than UTF-8. Schema-invalid files are refused |
| `docutils` | Docutils 0.23 specification and functional-test sources | 73 files: 72 read, 1 refused (`rst_inline_ambiguous`) |
| `sphinx-needs` | Sphinx-Needs 9.2.0 documentation sources and the `needs.json` reading corpus | 289 files: 287 read, 2 refused (`rst_syntax_unsupported`); corpus 92 cases: 82 as the contract expects, 10 refused by the stricter profile |
| `sysml` | SysML v2 Release 2026-09.1 | 310 files read: 1,338 items, 2 links, 2,540 carried members, 73 of which refuse conversion out |

| Reference engine | Agreement observed |
| --- | --- |
| Docutils 0.23 | Single-file block structure agrees on 69 of the 72 readable Docutils sources; 3 are not comparable because Docutils reports an error or disables file insertion |
| Sphinx 9.2.0 with Sphinx-Needs 9.2.0 | The 289 pinned sources comprise 46 standalone documentation pages and 243 project sources across 157 project groups. The runner statically configures 151 projects and explicitly skips 6 non-TOML projects (`sphinx_needs_outcomes.json`, `sphinx_projects.json`). Of the 289 files, 90 agree on needs and fields (63 non-empty matches and 27 zero-need files) and 4 agree on a joint refusal; 178 hit a stricter static ReGen refusal (122 computed config, 25 missing ID, 16 computed directive, 5 dynamic value, 3 unsupported RST syntax, 2 ambiguous directive, 2 duplicate ID, 2 value typing, 1 template), 14 are incomparable (6 non-TOML config, 5 config differences, 3 Sphinx refusals), and 3 differ only where Sphinx retains a nested need inside the holding need's content. Single-file Docutils runs check standalone RST block trees, whereas Sphinx-Needs comparisons run configured multi-file project builds. |
| `xmllint` with `reqif.xsd` | Schema validity of every pinned input and of each file written from one, as above |
| strictdoc `reqif` 0.1.0 | Items, links, documents and values equal on the files both read (64 XHTML values compared as trees, 153 other values; none differs); the parser fails on four fragment files ReGen reads |
| SysML v2 Pilot Implementation 2026-09.1 | Accepts textual fixtures and their canonical notation; supplies whole-file and named-root element exports for the requirements comparisons. |

- The synthetic inputs under `projects/` chain ReqIF, RST and SysML in ten measured steps. On these files `accounting.reconciled` passes and `exercise.undeclared` is 0. The hosted Linux job is configured to run all twelve groups of the [example library](../../examples/transformations/README.md) and check the files named by the measurements. On Windows and macOS the runner is manual.
- The frozen case sets of the nine ReqIF, RST and SysML text conversion tables are held by the release gate [`requirements_cases.rs`](../../crates/regen-cli/tests/requirements_cases.rs): every rule exercised but the stated exceptions, every value accounted for but those [listed above](#requirements-records).
- Pins, engines and the commands that run them: [qualification](qualification.md#reusable-qualification-work). A number here is an observation on these files; it is no qualification of a format.

## Regression sources

Paths below are relative to `crates/regen-formats/`.

- `tests/profiles.rs`: hand-authored behaviour expectations for every profile, the checked conversions, limits and cancellation.
- `tests/data_regressions.rs`: decoded-value round trips of keys and strings, literal `<<`, exact large-number conversion, foreign and cloned TOML node rejection, terminal provider and report-sink errors; TOML inline-pair layout through Parse, source indexing, Serialize and Compare (exact original-byte offsets for LF and CRLF, admission precedence, the fixed 64-frame boundary); YAML block scalars (authored values bound before observing parser events, typed observer, native nodes, checked JSON conversion, normalized output and both comparison paths; no independent-implementation claim).
- Same file, ignored `yaml_radix_cancellation_grace`: admits 200,000, 400,000 and 800,000 hexadecimal and octal digits under the bounded limits, requests cancellation during decimal conversion, requires `Cancelled` within the selected `cancel_grace_ms`, reports latency per size. Early completion fails as inconclusive; the external `timeout 90s` also bounds admission and recovery. No permanent wall-clock test, no callback-count assertion.
- `tests/policy_regressions.rs`: first-party ordinary comparator over independently extracted complete ledgers: normalization success, exact companion-artifact evidence, forged typed and consumed exclusions, foreign loss-binding bytes, IEEE-rounded numeric mutation. A direct checker fixture, not native build-plan schema admission: host and native integration gates stay required.
- `tests/markdown_regressions.rs`: minimized expectations for CommonMark writer context transitions; does not copy, replace or narrow the upstream corpus.
- `src/semantic/tests.rs`: emission-time native identities against repeated independent source extraction, including aliases, TOML implicit tables, AOT, datetimes and the explicit conversions. No enumerated witness-population coverage.
- `examples/conformance.rs`: streams the tracked `regen.case-manifest/1` one case at a time; checks input and oracle lengths and SHA-256 against the materialized files; reads only caller-supplied paths; emits deterministic JSONL observations; exits unsuccessfully on mismatch. Consumes format acceptance, source partitions, normalized relations and strict HTML bytes (from the predeclared oracle artifact), not the YAML and TOML tagged or value oracles nested in `source`; no HTML-tree conformance. Normalizer comparison and Markdown round trip are marked correlated and supply no upstream expected values; a strict HTML-byte mismatch from incidental spelling is not a CommonMark grammar failure; the policy helper is test-local metadata, not a native schema- or byte-admitted Invocation.

## Upstream suites and source inventory

**CSV.** [csv-spectrum](https://github.com/max-mapper/csv-spectrum/tree/d30e80f8b99d2eecb3778f1d7b9ed1cb425502ec): all twelve CSV/JSON pairs. Eleven compare to the upstream objects. `location_coordinates` has a double quote inside an unquoted coordinate; the profile refuses it as `csv_quote`. The [case manifest](../../crates/regen-formats/tests/upstream/csv-spectrum/cases.json) records both classes. This corpus does not establish general spreadsheet interoperability.

### Test targets

- `regen-formats/tests/upstream.rs`: JSON, YAML, TOML, csv-spectrum and the JSONL and frontmatter compositions; consumes the typed YAML and TOML oracles.
- `regen-render/tests/upstream_commonmark.rs`: complete CommonMark corpus; consumes all CommonMark HTML oracles by HTML-tree comparison.
- Both: offline; upstream-authored inputs and expectations; input and oracle lengths and SHA-256 checked; fixed case counts, every selected case visited; a changed disposition needs a nonempty, case-specific profile or resource explanation.
- Both read upstream files that the repository pins and does not carry ([Materialization](#materialization)). Every test that needs them is an ignored test whose reason names the materializer, so `cargo test` reports the suite as not run, never as passed. With `--ignored` and no materialization the test fails and names the command.
- `regen-formats/tests/upstream_pins.rs`, `regen-render/tests/upstream_pins.rs`: always run, offline. Pins and digest manifests are well formed; every file a case binds is pinned at the same size and SHA-256; `tests/upstream/` and `source-provenance/` hold nothing but pins.

### Pinned suites

- [JSONTestSuite](https://github.com/nst/JSONTestSuite/tree/1ef36fa01286573e846ac449e8683f8833c5b26a) at `1ef36fa01286573e846ac449e8683f8833c5b26a`: all 318 `test_parsing/*.json`; upstream `y_` / `n_` acceptance classifications, `i_` implementation-defined decisions reported separately. MIT, materialized `json/LICENSE`.
- [W3C XML Conformance Test Suite, release 20130923](https://www.w3.org/XML/Test/xmlts20130923.tar.gz): Cases selected across the archive. [Class counts and limits](#xml-and-xhtml). Run `python3 scripts/materialize_upstream.py --suite xml`, then `cargo test -p regen-formats --features xml --test upstream_xml -- --ignored`.
- [yaml-test-suite data](https://github.com/yaml/yaml-test-suite/tree/6ad3d2c62885d82fc349026c136ef560838fdf3d) at `6ad3d2c62885d82fc349026c136ef560838fdf3d`: all 402 `in.yaml` files, including numbered variants; original `in.json`, `error`, event and token streams, emitted YAML and titles materialized where upstream supplies them. MIT, materialized `yaml/LICENSE`.
- [toml-test v2.1.0](https://github.com/toml-lang/toml-test/tree/08ed8697864548b3cdb4b8decbf496bef47e1c82) at `08ed8697864548b3cdb4b8decbf496bef47e1c82`: all 680 TOML inputs selected by upstream `files-toml-1.1.0`, with all 214 valid typed JSON oracles (the 214 `.json` entries are oracles, not test cases). MIT, materialized `toml/LICENSE`.
- [CommonMark 0.31.2](https://github.com/commonmark/commonmark-spec/tree/9103e341a973013013bb1a80e13567007c5cef6f) at `9103e341a973013013bb1a80e13567007c5cef6f`: all 652 official spec examples, extracted from the materialized `spec.txt`; independently supplied expected HTML. The tracked case manifest keeps section names and line numbers as references, no example text. Spec and examples CC-BY-SA-4.0, Copyright (C) 2014–16 John MacFarlane; complete mixed upstream notice in the materialized `commonmark/LICENSE`.

### Pin files and custody

`crates/regen-formats/tests/upstream/` contains the following pins, not the upstream files:

- [`sources.json`](../../crates/regen-formats/tests/upstream/sources.json) (`regen.upstream-pins/1`): per suite, repository URL, exact revision, tag where the upstream tag archive names that revision, each archive's URL, size and SHA-256, license identifier, attribution, selection, the bound license file.
- `<suite>/files.json` (`regen.upstream-files/1`): path, size and SHA-256 of every file a materialization contains, and the archive member it is copied or derived from.
- `<suite>/cases.json`: upstream expectation, separate from the selected profile's expected disposition; `case_matching` records the upstream and the selected denominators. Identifiers, references and digests only: YAML titles are bound by the digest of their upstream file, not copied.
- [`NOTICE`](../../crates/regen-formats/tests/upstream/NOTICE): each suite's license, attribution and the changes materialization makes.
- `yaml/LICENSE`: the YAML data branch carries no license file; its MIT notice is pinned from [the same project's main source](https://github.com/yaml/yaml-test-suite/blob/da267a5c4782e7361e82889e76c0dc7df0e1e870/License).

Custody:

- The repository, its source archives and the crates packaged from it carry none of this material. A materialization is local test material, not runtime format data, not relicensed Apache; extracted CommonMark Markdown, HTML and specification remain CC-BY-SA-4.0 with John MacFarlane's attribution and the complete upstream notice.
- Import selection and expectations never execute ReGen; original event and oracle bytes are length- and digest-bound, never replaced with candidate serialization.
- Use these suites for parser regressions; generate no second specification corpus; extend the [curated example library](../../examples/transformations/README.md) with readable cases.

### JSON suite

- `y_object_duplicated_key.json`, `y_object_duplicated_key_and_value.json`: valid upstream syntax, rejected by the unique-name profile.
- `i_structure_500_nested_arrays.json`, `n_structure_100000_opening_arrays.json`, `n_structure_open_array_object.json`: exceed the selected `Limits::bounded()` depth of 64 before a full grammar decision; expect `LimitExceeded`. No other resource failure becomes a pass.
- Other upstream `i_` inputs may complete or be invalid; unsupported features, resource failures and unavailable dispositions do not satisfy that classification.

### YAML suite

Selects **402 / 402**, the full pinned denominator: **94** upstream syntax rejections, **59** explicit profile rejections of valid upstream syntax, **249** expected completions.

Profile rejections, identified in `tests/import_upstream.py` from pinned input and upstream events: the single-document, string-key, core-tag and 1.1/1.2-directive boundaries, not candidate-derived exceptions or upstream grammar failures.

- 19: multi-document streams (inputs that also use custom tags or non-string keys are counted once, here).
- 26: null or collection mapping keys.
- 13: single-document inputs with non-core or application tags, including `!!set`, `!!binary`, `!!omap`.
- 1: BEC7's `%YAML 1.3`.

Expected completions:

- 242 with nonempty upstream `in.json`: independent decoded-value checks.
- Five zero-document streams (8G76, 98YD, AVM7, HWV9, QT73): empty `in.json`, exact `+STR` / `-STR` events; projected to a null root.
- UKK6/02 (no `in.json`): its `=VAL <!> :` event specifies an empty non-specific-tagged string.
- 4ABK (no `in.json`): its flow-mapping events specify three string keys (`unquoted`, `http://foo.com`, `omitted value`) with one string value and two null values; missing values do not make the keys null.
- UKK6/02 and 4ABK bind those exact event streams and independently authored JSON values; no permissive missing-oracle fallback.

### Held YAML oracle conflicts

Both pinned inputs end in three spaces. The suite expects the same value as for each corresponding LF-terminated input. ReGen distinguishes them: [YAML 1.2.2, productions 165–168](https://yaml.org/spec/1.2.2/#8112-block-chomping-indicator) preserve physical breaks under keep chomping and allow end of input instead of a final break under clip or keep.

- JEF9/02, exact input bytes `b"- |+\n   "`: pinned upstream value `["\n"]`; physical-break contract `[""]` (the unterminated indentation is not a production-70 empty line; the header LF is not content).
- L24T/01, exact input bytes `b"foo: |\n  x\n   "`: pinned upstream value `{"foo":"x\n \n"}`; physical-break contract `{"foo":"x\n "}` (one space exceeds the two-column content indent, but production 165's EOF alternative adds no final LF).

The [JEF9 source](https://github.com/yaml/yaml-test-suite/blob/da267a5c4782e7361e82889e76c0dc7df0e1e870/src/JEF9.yaml) inherits the previous variant's JSON expectation. The [L24T source](https://github.com/yaml/yaml-test-suite/blob/da267a5c4782e7361e82889e76c0dc7df0e1e870/src/L24T.yaml) explicitly repeats it. The [PyYAML scanner](https://github.com/yaml/pyyaml/blob/main/lib/yaml/scanner.py#L975-L1049) and [LibYAML scanner](https://github.com/yaml/libyaml/blob/master/src/scanner.c#L2865-L3029) also distinguish physical breaks from end of input. This source comparison is independent of ReGen's two YAML readers, which share a scanner.

- The default run classifies only these two exact input and oracle byte bindings as **held upstream-oracle conflicts** and prints each mismatch with its explanation.
- Required result: **400 matched / 2 held / 402 selected**, never "402 passed".
- Fails, needs explicit review: any other mismatch; a parser or conversion error in a held case; changed bindings; unexpected conflict ids; a held oracle that now matches.
- The classification is recorded in `cases.json` and reproduced by the importer; it alters no disposition, expected value or input.
- `conformance` runs `yaml_held_upstream_oracles_known_differences`. Both physical EOF results must match their pinned replacements and differ from the upstream values.
- The runner passes `--skip yaml_held_upstream_oracles_strict_upstream_equality` and records the exclusion with `yaml-test-suite/JEF9/02` and `yaml-test-suite/L24T/01` in `CHECKS.json`. The separate equality test compares the original upstream values and fails while the conflicts remain.
- A clean default result is not resolution of the conflicts or full YAML conformance.

### TOML suite

- Checks the native typed tree against the independent tagged-JSON protocol: collections, exact string, integer and bool kinds, floats and all four datetime kinds.
- As in upstream `json.go`: finite floats by binary64 equality; NaN signs not distinct; datetimes by instant or local component equality at nanosecond precision. ReGen's exact-number, signed-zero, spelling and arbitrary-fraction preservation tests stay separate.

### CommonMark suite

- Extraction follows upstream example fences and the specified visible arrow-to-tab decoding; expected HTML is copied from the specification, never produced by the candidate; the 652 oracle files keep their byte and digest bindings.
- Original and normalized Markdown renders are both tree-compared with the pinned expected HTML (html5ever; declared-recovery whole-document parsing, scripting disabled; text whitespace and comments preserved, attribute order ignored; [`regen-render` inventory](../../crates/regen-render/README.md)). Negative checks: changed text, attributes, structure, whitespace, comments.
- Raw HTML byte equality is not the acceptance criterion: literal text quotes and `&quot;` entities are one HTML text value. The official Python normalizer's quote asymmetry (`handle_data()` versus `output_char()`) gets no patched copy, quote replacer or candidate-specific pass exception.

### Conversion composition test

- Independent YAML `in.json` values of SYW4, 74H7, 57H4 and WZ62 across actual YAML→JSON→TOML→JSON operations; retains core types, empty and escaped keys and nested collections.
- The upstream TOML local-date and nonfinite fixtures reject as JSON with exact unsupported diagnostics and source offsets.

### Materialization

[`scripts/materialize_upstream.py`](../../scripts/materialize_upstream.py): the one command that reproduces the pinned material, and the only place that uses the network ([Commands](#commands)). Standard library only.

- Suites: `json`, `yaml`, `toml`, `commonmark` (this crate), `html5lib` ([`regen-render`](../../crates/regen-render/README.md)), `crates` (the unmodified registry archives behind the vendored forks).
- Per suite: downloads each pinned archive from its recorded HTTPS URL with a fixed user agent and no credentials, cookies or redirects; verifies size and SHA-256 before opening it; reads only the selected regular members; derives the CommonMark example pairs from `spec.txt`; verifies every file against `files.json` in a new staging directory; moves the suite into place only when complete. Nothing from an archive is executed.
- Output: `.regen-upstream/<suite>/` at the repository root, or `REGEN_UPSTREAM_DIR`. Ignored by git and by every source inventory and archive.
- Any mismatch or unavailable pin: nonzero exit, no partial suite, other suites unaffected.
- An existing suite is re-verified file by file (missing, changed, extra or linked files refuse) without the network; `--offline` never downloads.

### Importer

`tests/import_upstream.py`: standard-library pin author ([Commands](#commands)); never downloaded or run by the offline tests.

- Inputs: `json.tar.gz`, `yaml.tar.gz`, `toml.tar.gz` and `commonmark.tar.gz` from the exact `https://codeload.github.com/OWNER/REPO/tar.gz/REVISION` URLs recorded in `sources.json`, and `yaml-license` from the pinned raw GitHub license URL behind the YAML license link above.
- Verifies the supplied archives' SHA-256; refuses an existing destination; writes pins only (`sources.json`, `NOTICE`, each `cases.json` and `files.json`), no upstream file. No network client, renderer, candidate-output input or expected-result regeneration route.
- Its output for the current pins is byte-identical to the tracked directory; the materializer derives the same files independently and refuses a difference.
- Refresh: review source pins, licenses, classification changes and the hardcoded denominator assertions; never replace expectations with observed output.

## Importing a requirement set

`regen requirement-set --emit set` writes compact sorted JSON without a trailing newline. The source binding covers the original file, not rendered text. In Markdown, `Domain` and comma-separated `Targets` declare scope. A `Property` such as `base.json#REQ-LOCK-1` inherits only empty scope fields from the element of the set supplied with `--property base.json`. Unresolved properties are errors; platform names in prose do not declare scope.

For the native door-lock examples, select the installed format instead. The ReqIF and Sphinx-Needs sources lack acceptance conditions and strength, and their IDs are not of the form `REQ-AREA-1`. The supplied mapping declares those values by **native ID**, never by position. It cannot rename a conforming ID. The set binds the mapping and the Sphinx-Needs configuration when used.

```sh
regen requirement-set --format reqif --input examples/transformations/inputs/requirements/lock.reqif --mapping examples/specification/lock-mapping.json
regen requirement-set --format rst-needs --input examples/transformations/inputs/requirements/lock.rst --needs-config examples/transformations/inputs/requirements/ubproject.toml --mapping examples/specification/lock-mapping.json
regen requirement-set --format sysml --input examples/specification/lock.sysml
```

The SysML source declares its own conforming IDs, acceptance and strength. On mapped imports, `mapped_claims` identifies acceptance or strength supplied by the bound mapping. Markdown always supplies its own claims.

The report lists skipped native IDs in `skipped`; a mapping naming an absent item is refused. Each imports the same two IDs and requirement texts. If a reader is unavailable, select a build with `imports` and `reqif`, `rst`, `sysml` or `sysml-json`. `regen_requirement_set` takes the same inputs as supplied artifacts over MCP; `key` names an inline artifact for binding without reading a file.

`RequirementSet::path` takes a requirement ID and typed modules and checks with their qualified paths, original doc comments and source byte bindings. A module counts only `//! Implements: REQ-LOCK-1`. A check counts `Verifies: REQ-LOCK-1` in either `///` or `//!` documentation. Each link names its `path` and `source`; `missing` lists the absent kinds (`implements`, `verifies`), not a test result. An unknown ID is refused. The caller collects these tags from source.

## Mapping a tool report

Select one built-in `--format` or one TOML `--mapping`. The built-in [verification readers](../report-mapping.md#import-c-c-and-rust-verification-results) use the original report for every `bytes` span. The source path in a diagnostic only identifies a binding. Without a binding, a location keeps its reported coordinates with `basis` set to `reported`. With a binding, `byte_start` and `byte_end` address the supplied source. An explicit column selects a point. A line alone selects the line without its terminator.

| Reader | Accepted input and interpretation |
| --- | --- |
| `ctest-xml` | Unqualified `Site/Testing/Test` elements with `Name` and a `Status` of `passed`, `failed`, `skipped` or `notrun`. The optional `FullName` identifies the entry in `TestList`. |
| `cppcheck-xml` | `results` version 2 with an `errors` element. Each `error` requires `id`, `severity` and `msg`. Each `location` requires `file` and can supply `line`, `column` and a hexadecimal `sha256`. |
| `clang-tidy` | UTF-8 diagnostic lines or a YAML `Diagnostics` sequence. A YAML entry supplies `DiagnosticName`, `Level` and `DiagnosticMessage` with `Message`, `FilePath` and a zero-based `FileOffset` or one-based `Line` and optional `Col`. Clang columns count UTF-8 bytes. The other verification readers count Unicode code points. |
| `cbmc-json` | JSON object or event array. Each `result` or `properties` entry supplies a `property` and `status`, with optional `description` and `sourceLocation`. A successful completion needs an explicit `cProverStatus` of `SUCCESS` and at least one reported check. |
| `kani-json` | JSON harness records, a `harnesses` array with checks or properties, or UTF-8 summary lines for harnesses, checks and `VERIFICATION`. Cover checks accept a Boolean `reachable` or an explicit status. If supplied together, they must agree. |
| `telemetry-csv` | UTF-8 CSV with LF or CRLF, an optional leading BOM, at least two unique nonblank printable ASCII names and at least one full-width row. No comment syntax. NUL, malformed quotes and ragged records stop the import. Values stay strings. The rule is `subsystem:channel`, the channel alone, or `sample:N` for a missing or blank channel. `N` is the one-based `fields.row_index.value`. |
| `instrumentation-jsonl` | At least one UTF-8 JSON object, one per nonblank line. Require nonblank strings `stimulus_id` (unique after decoding) and `decision`. Optional members are `outputs` (object), `final_state` (string), `fault_latched` (boolean), `exit_code` (signed 64-bit integer), `elapsed_us` and `probe_events` (unsigned 64-bit integers). Preserve additional members. Refuse duplicate keys and private serializer keys. |

For [measurements and decisions](../report-mapping.md#map-measurements-and-runtime-decisions), `sources` binds the original report as `report`. These readers ignore analyzed-file bindings. Each `rows[].bytes` range includes the complete logical record except its terminator. `fields.data.member_bytes` maps JSON Pointers to the original cells or top-level JSON values, including any quotes. The CSV summary includes up to six columns. Each summary token retains up to 48 characters. Use `fields.data.value` for comparisons.

The [measurement fixtures](../../crates/regen-formats/src/report_map/verification/measurements/tests.rs) give exact ranges for multiline fields, escaped names and duplicate IDs. The [CLI and MCP tests](../../crates/regen-cli/tests/in_process/mcp.rs) compare the returned report bytes and refusal diagnostics.

The model-checking readers preserve the property ID as the SARIF rule ID. Check `fields.obligation` for `property`, `unwinding-assertion`, `cover`, `harness`, `summary`, `invocation` or `verification`. A check inherits its enclosing harness only when it omits the owner. The reader rejects conflicting owner fields. An explicit class takes precedence over the property ID and description. A Kani summary retains the failed and total check counts. A failed or unresolved obligation prevents successful completion. Mapping a producer's verdict confers no proof credit.

Choose the [Clippy mapping](../../examples/report-mapping/clippy-jsonl.toml) for a Cargo stream, the [SARIF mapping](../../examples/report-mapping/sarif.toml) for a SARIF 2.1.0 JSON document, or the [JUnit mapping](../../examples/report-mapping/junit.toml) for XML. A catalog can pin the trusted tool, reader, policy and mapping. Both CLI and MCP admit the mapping before reading the report or any bound file.

Select `source` (`json`, `jsonl`, `yaml`, `toml`, `sarif@2.1.0` or `junit`) and the output `dialect` (`sarif@2.1.0` or `junit`). JSONL records form one array in physical line order. Put row and run selectors before the TOML tables:

```toml
source = "jsonl"
dialect = "sarif@2.1.0"
rows = '$[*][reason="compiler-message"]'
completion = '$[*][reason="build-finished"].success:boolean'

[fields]
rule = { select = "message.code.code:string", optional = true }
text = "message.message:string"
level = { select = "message.level:string", translate = { error = "error", warning = "warning", note = "note", failure-note = "note", help = "note" } }
package = "package_id:string"
target = "target.name:string"

[locations]
rows = "message.spans[*][is_primary=true]"
file = "file_name:string"
byte_start = "byte_start:integer"
byte_end = "byte_end:integer"
```

### Select rows, fields and completion

Select members with `.key`, iterate an array with `[*]`, and keep exact scalar matches with `[key=value]` after iteration. Filter keys use `[A-Za-z0-9_-]+`. A missing or null member does not match. Other members must have the literal's JSON type; numbers match only the same lexeme (`1`, `1.0` and `1e0` are distinct). A non-object candidate, an unrepresentable member such as a TOML datetime, or a type mismatch is refused.

An array selected by `rows` without iteration contributes each element. Scalar selectors accept `string`, `integer` or `boolean` without coercion. For optional fields or an explicit enum translation use, for example, `level = { select = "message.level:string", optional = true, translate = { warning = "warning", error = "error" } }`. Missing or null members on optional paths stay absent. A translation must list every selected value.

SARIF levels are `none`, `note`, `warning`, `error`; JUnit outcomes are `passed`, `failed`, `skipped`, `error`. Zero spans give no sites. Each JUnit `case` uses the selected `suite`, `class`, `case`, `outcome` and `text` slots. Only `junit_implicit_pass` can supply an outcome without a selected value. Every selected scalar carries a half-open byte range **in the original report**, distinct from the source-file byte range the diagnostic describes.

Put any `completed_subjects` and `omissions` selectors next to `completion`; all three start at `$`, even for zero finding rows. `completion` requires one value; the lists may select many. On refusal, inspect the code, `mapping_line` (one-based) and `byte_offset` (zero-based, absent or null without an input location). `next.action` distinguishes `fix_mapping`, `fix_report` and `raise_limit`; the last names the budget in `next.limit`. Never substitute a success value. Completion is not a verdict about unreported subjects.

### SARIF runs and result fields

For `source = "sarif@2.1.0"`, supply JSON with `version: "2.1.0"` and inline `runs[].results`. Row and column-kind selectors start at each run. In `[fields]`, `$` selects from the run (for example `driver = "$.tool.driver.name:string"`); other selectors start at the result. Only `[fields]` of this source accept `:strings` (an array of strings) and `:suppressions` (an array of objects with a required string `kind` and optional strings `status` and `justification`). A non-array, wrong element type or missing `kind` is refused. Array fields have a report span and `member_bytes` keyed by JSON Pointer.

The SARIF result slots `rule`, `kind`, `level`, `baselineState` and `text` take strings; `arguments` takes `:strings`, and `suppressions` takes `:suppressions`. The mapping compiler refuses a slot of the wrong type. `rule` fills `ruleId`; `text` and `arguments` fill `message.text` and `message.arguments`. Other field names, including `driver`, stay in `fields`; `result` carries no `rule` object. The shipped mapping keeps run order, zero-based `run_index`, and state and message arguments as written (SARIF 2.1.0 §§3.11, 3.27, 3.35). It does not substitute arguments, infer a level, resolve message IDs or validate the SARIF schema.

Each `invocations[].executionSuccessful == false` emits a `sarif.invocation.failed` error row, even with zero analyzer findings. Count this row as an execution failure when interpreting an empty `results` array.

The SARIF mapping reads primary physical locations. It omits `relatedLocations`, `codeFlows`, `fixes`, `properties`, rule metadata, default levels, other invocation details and notifications. Results in external property files, results with only a message ID and index-only artifact references are refused. Supply inline results, literal message text and direct artifact URIs.

### Bind SARIF regions to source files

Use `[regions]` instead of `[locations]` for SARIF-shaped sites. `rows` selects locations relative to the result; `physical_location` selects the physical object. Locations without physical or logical information, logical-only locations and address-only locations contribute to `non_file_locations`, not sites.

Bind every selected artifact URI, even for a byte range. CLI `--source URI=FILE` splits at the last `=`; `FILE` cannot contain `=`. MCP `sources` pairs `uri` with an `artifact`; Rust accepts `apply_with_sources(mapping, raw, &files, &limits, cancel)`.

URI strings are opaque, case-sensitive keys compared byte for byte after JSON string parsing. ReGen never opens or fetches a URI and never expands percent escapes or base IDs. The file still passes the root's path, symlink and size checks. CLI and MCP allow `report_bytes` separately for the report and for the sum of bound files.

The `sources` list identifies each used binding by URI, SHA-256 and byte length. A site's `basis` is `bytes`, `lines` or `artifact` (no region: `[0, length)`). `byte_start` and `byte_end` address the bound file; their `bytes` spans address the region or whole-file location in the report. `reported_region` and the SARIF-shaped result keep the stated coordinates. A byte pair needs no text decoding, but if the report also gives line coordinates both must agree. Snippet text and the artifact table's `sha-256` must match the bound bytes.

### Interpret SARIF coordinates and line breaks

Lines and columns are one-based, with an exclusive end column. Without `endLine`, use the start line. Missing columns extend to the start or end of the line, excluding its terminator. An explicit column can address the insertion point after the final terminator (§3.30.2). A leading UTF-8 BOM occupies no column.

SARIF 2.1.0 §3.14.27 requires a column unit for text results and defines no default. `column_units` records each run's selection (one document-wide unit for other sources) or `unit_independent` when either unit gives the same answer. `utf16CodeUnits` counts a supplementary character twice; `unicodeCodePoints` counts it once. ReGen checks redundant character offsets and lengths in the same unit. An offset of `-1` is unset; an omitted byte length is zero (§§3.30.9–3.30.12).

`newline_rules` records one entry per SARIF run. `stated_crlf_lf` means the run states the supported `newlineSequences` set, CRLF and LF (§3.14.26); `unsupported_for_lines` means it states something else, so only byte regions can map. `default_with_caution` means the member is absent. The standard defaults to CRLF and LF; a lone CR, NEL, line separator or paragraph separator would be an ordinary character. Because some producers count these as breaks without stating it, ReGen refuses a line coordinate past one under the default. Supply a capture that states the supported set, or byte coordinates.

### JUnit XML cases and explicit outcomes

There is no single JUnit XML standard. `source = "junit"` needs the `xml` feature and uses the same bounded XML reader as the XML-to-JSON conversion. Selectors see an array of case records, not serialized JSON or XPath. Element, attribute-value and character-data spans address the original XML. Check `regen capabilities` for `junit` under the `regen.map` operation's `mappings`.

The root must be an unqualified `testsuite` or `testsuites`. Each unqualified `testcase` must be a direct child of an unqualified `testsuite`. `suite` is that suite's `name`; `name` (required by this mapping), `classname`, `time`, `file` and `line` come from the case. Attribute values remain strings. Cases appear in document order.

Each direct `failure`, `error` or `skipped` child supplies its element name (`kind`), `type`, `message` and text-only content (`body`, including CDATA). A body containing child elements is not selected. `rows = "$[*]"` keeps every case, with one row per explicit outcome. Rows from one case share its `bytes`. A diagnostic-only mapping can select `$[*][kind="failure"]`. Clippy selects compiler messages, not passing checks; SARIF retains explicitly reported pass results.

### JUnit passes by convention

Without `junit_implicit_pass`, a case with no outcome child supplies no `kind`. To state a pass by convention, set `junit_implicit_pass = "passed"` before `[fields]` and select `kind:string` in the `outcome` slot (use `optional = true` to include cases without `kind`). The record header repeats `junit_implicit_pass: "passed"`.

With no outcome child, only `properties`, `system-out` and `system-err` children are allowed for a pass. `status` must be absent or `run` and `result` absent or `completed`. In 2.2, a present `disabled` or `skipped` attribute must be `false` or `0`; a present `executed` or `enabled` must be `true` or `1`. Any other spelling blocks inference.

Explicit outcome children keep their own rows. A pass inferred by convention has `case.outcome: "passed"` and `case.outcome_basis: "junit_implicit_pass"`, with the enclosing case span at `bytes` and no `fields.outcome`. Otherwise `ambiguous_outcome_at` locates the blocking value or child in the XML. Neither form establishes that the test ran.

ReGen does not reconcile suite totals or interpret `properties`, `system-out` or `system-err`. Other unrecognized element children of a case, including `rerunFailure`, `flakyFailure`, `rerunError` and `flakyError`, are counted once per occurrence under their XML names in the report's `ignored_case_children`. They are not outcomes.

### JUnit source locations and refusals

With pytest, `-o junit_family=xunit1` (or `legacy`) writes zero-based test locations; the default `xunit2` omits them. For another producer, compare one reported line with its test definition. Set `junit_line_base` to `0` or `1` accordingly.

Each selected `file` needs its exact binding. A decimal `line` selects the test's line, excluding a UTF-8 BOM and LF or CRLF, not the failing statement. A file without a line gives an `artifact` site over the entire file. Without a file, a row has no range and counts one `non_file_locations`. No classname, stack trace or message supplies a position.

Set `junit_line_base = "none"` to keep outcomes without mapping positions. No source bindings are read, and every row counts one `non_file_locations` even if it names a file and line. The report records the applied `junit_line_base` in either mode. JUnit mappings cannot specify a producer's line-break set.

| JUnit refusal | CLI exit | What to do |
| --- | --- | --- |
| `imports_unavailable`, `xml_unavailable` | 3 | Enable `imports` and `xml` (both default). |
| `mapping_junit_root`, `mapping_junit_parent`, `mapping_missing_member` | 2 | Supply an unqualified suite root and place each named case directly in its suite. |
| `mapping_grammar` | 2 | Set the line base; omit `locations` and `regions` for a JUnit source. Use `junit_implicit_pass` only with value `"passed"`, JUnit source and dialect, and an `outcome` slot selecting `kind:string`. |
| `mapping_source_missing`, `host_path`, `symlink` | 2 | Bind the exact reported file to a regular file inside the root. |
| `mapping_line_column`, `mapping_source_encoding` | 2 | Supply a decimal line that exists under the declared base and the original UTF-8 file. |
| `mapping_junit_newline` | 2 | A possible unstated break makes the line ambiguous. Use `junit_line_base = "none"` to map outcomes without positions. |
| `xml_syntax`, `xml_character`, `xml_entity`, `xml_namespace`, `xml_version`, `xml_encoding`, `xml_internal_subset`, `utf8` | 2 | Supply a well-formed document within the [XML profile](#xml-and-xhtml). Inspect the input byte offset. |
| `limit_exceeded`, `cancelled` | 5, 6 | Inspect the named budget or retry a cancelled call. No partial report is returned. |

### Report and region diagnostics

Mapping grammar, selector, type, cardinality, filter, translation and dialect errors are invalid input (exit 2). A successful import exits 0 even when a reported test failed.

| Region or report refusal | What to supply |
| --- | --- |
| `mapping_version`, `mapping_missing_member`, `mapping_expected_array`, `mapping_type`, `mapping_cardinality` | Supply version 2.1.0, the selected members and arrays, and the expected field types and counts. |
| `mapping_dialect_value` | Use `none`, `note`, `warning` or `error` for `level`, or translate the reported value. |
| `mapping_artifact_uri` | Supply a direct URI, not just an index. If one URI has different base IDs, disambiguate the URIs. |
| `mapping_source_missing`, `host_path`, `symlink`, `mapping_source_encoding` | Bind the exact URI to a regular file inside the root; for line coordinates use the original UTF-8 bytes. |
| `mapping_column_unit`, `mapping_line_column` | Use a supported column unit and existing lines and columns. A column cannot split a surrogate pair. |
| `mapping_byte_range`, `mapping_character_offset` | Supply matching line and byte ranges, integer coordinates and a byte offset for a byte length. A character offset alone is not mapped. |
| `mapping_source_mismatch` | Bind the revision matching the snippet and the reported SHA-256. |
| `mapping_grammar`, `mapping_selector` | Choose one location table, valid paths, and a string selector for `column_kind`. |
| `ctest_root`, `ctest_list`, `ctest_test`, `ctest_status` | Supply a dashboard report with unique test names and explicit execution statuses. |
| `cppcheck_version`, `cppcheck_error`, `cppcheck_severity`, `cppcheck_location` | Supply XML v2 with findings directly under `errors` and supported severity and location fields. |
| `clang_tidy_diagnostic`, `clang_tidy_level` | Supply complete diagnostic lines or exported fixes with a recognized severity. |
| `verification_report`, `verification_verdict`, `cbmc_status`, `kani_status`, `kani_summary` | Supply complete check records and a single, consistent overall verdict. |
| `limit_exceeded`, `cancelled` | Inspect the named limit or retry the cancelled call. No partial report is returned. |

### Mapping budgets and interfaces

Each used bound file counts its length against `work` once, including its digest and any line index. An explicit column costs the bytes scanned from the start of its line. Default endpoints come from the index without a scan. A redundant character offset counts the checked prefix through the range end. Member comparisons and selector visits also count.

`regen_map` accepts a `source` artifact and either a `format` name or a `mapping` artifact. In Rust, enable `regen-formats/report-map` and call `report_map::map_builtin(format, raw, &files, &limits, cancel)` or `report_map::apply(mapping, raw, &limits, cancel)`. XML readers also need the `xml` feature.

The defaults allow 64 KiB of mapping, 4 MiB of report, 64 steps per selector, 100,000 rows per selection and total sites, 16 million work units and 8 MiB of output. The verification readers charge report bytes, retained text, visits and source resolution against `work`. Only TOML mappings use the mapping and selector budgets. The report records the effective limits. Select them with `--mapping-bytes`, `--report-bytes`, `--steps`, `--rows`, `--work` and `--output-bytes`, or the underscore names under MCP `limits`.

MCP permits zero through 4 MiB per input, 1,024 steps, 100,000 rows, 16 million work and 8 MiB output, inclusive. `max_result_bytes` separately bounds the response. Larger budgets require the CLI or Rust API.

The native parsers keep their own storage and nesting limits (maximum depth 64), independent of selector length. Over-limit inputs are refused, not truncated. Ctrl-C cancels the command; the tool honours request cancellation. Arbitrary XML and CSV are not mapped.

## Composition and other profiles

The four base corpora supply inputs for framing tests. JSON Lines and frontmatter add their own rules; neither has an official composition corpus here.

- **JSONL**: [JSON Lines](https://jsonlines.org/) framing over RFC 8259 JSON records. Tests compose eight named JSONTestSuite values with LF and CRLF, then a repeated `-0` / false / Unicode four-record stream with both terminal-delimiter policies. Asserted: original-byte record and delimiter spans, ordinals, record count, normalized values, source bytes; invalid, blank, BOM and multiline interior records reject without skipping; reordering or deletion is not equivalent. No official JSONL corpus (framing rules are ReGen's; JSON acceptance and values come from upstream fixtures); no exhaustive malformed-boundary or resource populations.
- **YAML and TOML CommonMark frontmatter**: eight metadata inputs (YAML SYW4, 229Q, WZ62, 2AUY; TOML `valid/string/simple.toml`, `valid/datetime/local-date.toml`, `valid/float/inf-and-nan.toml`, `valid/key/escapes.toml`) × CommonMark 001, 100, 300, 652 × LF and CRLF delimiter lines = **64 compositions**: exact metadata, body and source spans bound; original and normalized rendering checked against upstream HTML. Four malformed-metadata compositions: YAML 236B and TOML `invalid/array/double-comma-01.toml`, each with LF and CRLF. Framing is a ReGen contract, not CommonMark or an official corpus; wide-encoding metadata, absent or BOM-prefixed openers, delimiter collisions and closing-boundary combinations stay in separate, non-exhaustive regressions.

### Rendering and asset test inventories

Use each linked inventory for integration details, pins, cases and commands:

- **HTML** (`regen-render`, `html`): [WHATWG tree construction](https://html.spec.whatwg.org/multipage/parsing.html) through pinned html5ever; fixtures [html5lib-tests](https://github.com/html5lib/html5lib-tests), [WPT HTML parsing](https://github.com/web-platform-tests/wpt/tree/master/html/syntax/parsing); [`regen-render`](../../crates/regen-render/README.md). CommonMark HTML-byte checks here are not tree-construction conformance or browser, layout or script tests.
- **Tera** (`regen-render`, `tera`, composed by `site`): Tera 1.20.1; upstream source tests retained in `vendor/regen-render/tera/src/{parser,renderer}/tests`; expectations from [Tera upstream](https://github.com/Keats/tera), not Jinja compatibility fixtures; [`regen-render`](../../crates/regen-render/README.md). Unsafe-insertion and non-exact binary64-context rejections are profile boundaries; no official Tera language corpus, no all-tests compatibility.
- **Output contexts** (`regen-render::encode`: HTML-text, JSON-document, CSS-string, JavaScript-string and module, plain-text): contextual encoders, not CSS or JS parsers; RFC 8259 for JSON document values, [CSS Syntax](https://www.w3.org/TR/css-syntax-3/) and [ECMAScript](https://tc39.es/ecma262/) for string escaping and module grammar. No grammar corpora: no WPT CSS parser run, no [Test262](https://github.com/tc39/test262) runtime conformance; authored encoding and security tests apply.
- **Opaque asset copy**: byte custody, not a grammar; no conformance corpus. Byte identity and declared operation checks apply.

## Commands

CLI flags, exits, installed files, `normalize` and `convert` examples, `formats` group run: [CLI contract](cli.md#normalize-and-convert). `regen rules`, `regen model` and `regen measure`: [transformation metrics](metrics.md#commands).

**Check it.** Test the formats with all features, check the minimal crates, then run a materialized suite:

```sh
cargo test -p regen-formats --all-features
cargo check -p regen-core --no-default-features
cargo check -p regen-build --no-default-features
cargo check -p regen-formats --no-default-features
cargo run -p regen-formats --all-features --example conformance -- crates/regen-formats/tests/upstream/<suite>/cases.json .regen-upstream
```

### Focused profile and policy checks

```sh
cargo test -p regen-formats --all-features --test data_regressions
cargo test -p regen-formats --no-default-features --features json --test data_regressions
cargo test -p regen-formats --no-default-features --features json --test policy_regressions
cargo test -p regen-formats --no-default-features --features toml --test data_regressions
cargo check -p regen-formats --no-default-features --features markdown
timeout 90s cargo test -p regen-formats --all-features --test data_regressions yaml_radix_cancellation_grace -- --ignored --exact --nocapture
```

### Run the pinned suites offline

Materialize once with network access. Ordinary tests report unmaterialized suites as ignored; explicitly selecting them with `--ignored` requires the files.

```sh
python3 scripts/materialize_upstream.py
cargo test --locked --offline -p regen-formats --all-features --test upstream -- --ignored --skip yaml_held_upstream_oracles_strict_upstream_equality --nocapture
cargo test --locked --offline -p regen-formats --no-default-features --features json --test upstream -- --ignored
cargo test --locked --offline -p regen-render --no-default-features --features html --test upstream_commonmark --test upstream_html -- --ignored --nocapture
```

The same suites with retained receipts, and the pins alone (no materialization needed):

```sh
python3 scripts/native_ci.py conformance --target x86_64-unknown-linux-gnu --output target/candidate-checks/upstream-conformance
cargo test --locked --offline -p regen-formats -p regen-render --test upstream_pins
python3 scripts/materialize_upstream.py --offline
```

Check upstream formats and the CLI examples:

```sh
cargo +1.100.1 test --locked --offline -p regen-formats --all-features --test upstream -- --ignored --skip yaml_held_upstream_oracles_strict_upstream_equality --nocapture
python3 examples/transformations/run.py --binary "$(pwd)/target/debug/regen" --group core --group formats
```

### Investigate held oracles and refresh pins

The strict comparison requires the materialized `yaml` suite. Expect failure while the [oracle conflicts](#held-yaml-oracle-conflicts) remain unresolved:

```sh
cargo +1.100.1 test --locked --offline -p regen-formats --all-features --test upstream yaml_held_upstream_oracles_strict_upstream_equality -- --ignored --exact --nocapture
```

Re-author the pins after a deliberate review; path relative to `crates/regen-formats/`, rules under [Importer](#importer):

```sh
tests/import_upstream.py ARCHIVE_DIRECTORY NEW_OUTPUT_DIRECTORY
```

## Evidence and scope boundaries

Generic record boundaries: [Evidence and authority](evidence.md#what-each-record-establishes). Specific here:

- A completed `regen normalize` or `regen convert` establishes format validity only (*observed* `format_validity: actual_inputs_and_outputs_checked_by_registered_parser`). Other evaluation fields read `not_run` or `not_claimed`: [Evaluation result](operations.md#evaluation-result). Domain preservation: [Assurance experiments](assurance.md).
- Open: every admitted grammar alternative stays in the denominator; every required family, operation, universe and case-class cell needs classified witnesses and an independent oracle; constant-true comparison, replay, original-access isolation and malformed mapping proposals need actual ordinary-provider challenges; CommonMark non-root contextual proof and the full population and oracle obligations remain explicit gates.
- A metrics record (`regen measure`) counts what a conversion did with the bound bytes, per part and with the host's own reading of both artifacts. It is a development signal for these inputs: [what a metric establishes](metrics.md#what-a-metric-establishes).
- Other format families, platform executables and receiving applications require their own checks. These results do not establish coverage across all profiles.
