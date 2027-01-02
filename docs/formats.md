<!-- SPDX-License-Identifier: Apache-2.0 -->
# Format profiles: what ReGen reads

Choose a profile for each side of a conversion. It sets the grammar, number representation and source locations. For example, a [CSV or TSV table](#csv-and-tsv-tables) treats `007` as text, while a [SQL dump](#sql-dumps) can carry a column type as well as a value. To compare launch declarations across platforms, use [deployment review](#review-deployment-configurations).

## CritX Foundation

Choose a Foundation profile by the information you need to keep. The `foundation` feature checks each record against the selected format. JSON, YAML and TOML exchange the structured records when the target can represent every value. Keep the structured source for an exact argument, plan or examination.

| Profile | What you can exchange |
| --- | --- |
| `inventory` | File keys, byte lengths and SHA-256 digests as CSV or JSON Lines |
| `packet` | Wire packets and their attestation, derivation, disclosure and openings records. Only public file bindings project to inventory. |
| `plan` | Work plans and declarative verification recipes. Criteria and steps project to Sphinx-Needs and policy checks. |
| `policy` | CERT criteria derived from pinned deployments, structured requirements, plans or assurance cases. CSV carries flat checks. |
| `test-discovery` | Test suites, case names, discovery status and ignored flags |
| `assurance-case` | GSN nodes as `id,kind,status,statement,evidence,sha256` rows or Sphinx-Needs items. Reimporting rows starts a new case without support links. |
| `examination` | Obligations as rows or Sphinx-Needs items, and cited artifacts as inventory entries |
| `record` | Repository graphs, architectural overlays, briefs, lifecycle, review, handoff, measurement, equivalence and other [supported records](agents/formats.md#critx-foundation). |
| `add-bundle` | CritX ADD handoff bundles (`critx.add-bundle/2` and historical `critx.add-bundle/1`). Project their bound artifacts to an inventory or packet. |

To export an assurance case to `inventory` or `packet`, pass `--mapping inventory.json`. A citation specifies a path and digest. ReGen checks both against the supplied inventory to obtain the byte length. It refuses missing or conflicting bindings and never opens a path from the argument.

The CLI and MCP also accept `cert-policy` and `critx-cert-policy` for `policy`. Select `binder` or `add-bundle` to restrict input to that family. Their `critx-` aliases remain available. Use [surgical edits](convert.md#edit-and-restore-a-file) to retain the original formatting.

## Export repository records

Use `record` to validate a Foundation 0.4.0 repository graph, architectural overlay or orientation brief. ReGen checks the supplied JSON locally. A path in the graph identifies an original file. ReGen never opens that path during conversion.

A `critx.repo-graph/2` inventory lists each original from `nodes[].source` once, in key order. An ADD inventory also includes the bound guidelines lock, assurance case, graph, optional overlay and infrastructure inventory, reviews, transformations and gate evidence. If references to one key disagree about its length or digest, conversion stops.

```sh
regen convert --from record --to inventory --input repo-graph.json --output files
regen project --from add-bundle --to csv --via auto --input bundle.json --output evidence
```

A `critx.repo-brief/1` table lists each field by section and item ID. The table retains missing sections and omission counts so a reader can tell what the brief covers. Use JSON Lines for further processing or a markup table for review.

```sh
regen normalize --format record --to jsonl --input repo-brief.json --output rows
regen convert --from record --to markdown --via auto --input repo-brief.json --output review
```

To inspect dependencies and note freshness together, [open a repository diagram](diagrams.md#generate-repository-overview-books).

## Find a checked conversion

The [supported conversions table](convert.md#supported-conversions) identifies direct pairs, checked chains and single-format normalizations. The default build also includes `binder`, `yaml-frontmatter` and `toml-frontmatter`. Run `regen capabilities` for the installed profiles and routes. For a smaller build, check the [required features](features.md).

```sh
regen capabilities --select formats
```

Select a format to see its restrictions. For a pair without a checked conversion, [measure your converter’s output](metrics.md) as a candidate.

```regen-diagram
{
  "format": "regen.diagram/1",
  "id": "format-profiles",
  "title": "Format profiles",
  "description": "Select a format for its profile and what stops a conversion.",
  "root": "profiles",
  "views": [
    {
      "id": "profiles",
      "title": "Formats and their checked routes",
      "description": "Arrows connect checked conversions. Open a format family for details, or Deployment for the separate workload review routes.",
      "layout": {"kind":"architecture","direction":"right","groups":[{"id":"default","label":"Structured data and tables"},{"id":"families","label":"Open a format family"}]},
      "size": "fit",
      "nodes": [
        {"id":"yaml","label":"YAML","technical":"yaml12-core-single-string-keys","group":"default","data":{"kind":"component","role":"input"},"description":"YAML 1.2.2 core, one document, string keys. Aliases are written as their value; .inf and .nan stop a conversion to JSON (yaml_json_nonfinite)."},
        {"id":"json","label":"JSON","technical":"json-rfc8259-unique-utf8","group":"default","data":{"kind":"component","role":"input"},"focal":true,"description":"RFC 8259 JSON with unique member names and UTF-8. Numbers keep their exact digits: 9007199254740993 arrives as written."},
        {"id":"toml","label":"TOML","technical":"toml11","group":"default","data":{"kind":"component","role":"input"},"description":"TOML 1.1. From JSON, a null, a root that is not an object, an integer outside the signed 64-bit range or a decimal beyond the float range stops the run (json_toml_null, json_toml_root, json_toml_integer, json_toml_float); to JSON, a typed datetime or inf/nan does (toml_json_datetime, toml_json_nonfinite)."},
        {"id":"jsonl","label":"JSON Lines","technical":"jsonl-utf8-any-value","group":"default","data":{"kind":"component","role":"input"},"description":"One JSON value per line. Convert to one ordered JSON array, or write each array element as one record. Objects with identical ordered string fields also write to CSV or TSV."},
        {"id":"csv","label":"CSV and TSV","technical":"csv, tsv","group":"default","data":{"kind":"component","role":"input"},"description":"The csv feature provides csv-rfc4180-header-utf8 and tsv-header-utf8. Both require named columns and preserve text fields."},
        {"id":"xml-family","label":"XML and XHTML","group":"families","child":"xml-tree","data":{"kind":"component","role":"input"},"description":"Included in the default build. Exchange an ordered XML tree with JSON or read XHTML with its named entities."},
        {"id":"text-family","label":"Markup and metadata","group":"families","child":"documents","data":{"kind":"component","role":"input"},"description":"Included in the default build. Convert CommonMark, AsciiDoc, reStructuredText and YAML/TOML front matter directly or through HTML fragments, XHTML documents, XML, and JSON."},
        {"id":"req","label":"Requirements","group":"families","child":"requirements","data":{"kind":"component","role":"input"},"description":"Included in the default build. Open the requirements profiles to see which ones exchange a requirements view with JSON."},
        {"id":"deployment","label":"Deployment","group":"families","child":"launch-review","data":{"kind":"component","role":"input"},"description":"Included in the default build. Convert bidirectionally across 10 deployment and CM formats and JSON, YAML, or TOML."}
      ],
      "edges": [
        {"id":"yaml-json","from":"yaml","to":"json","label":"BOTH WAYS"},
        {"id":"json-toml","from":"json","to":"toml","label":"BOTH WAYS"},
        {"id":"yaml-toml","from":"yaml","to":"toml","label":"BOTH WAYS"},
        {"id":"jsonl-json","from":"jsonl","to":"json","label":"BOTH WAYS"},
        {"id":"csv-jsonl","from":"csv","to":"jsonl","label":"BOTH WAYS"},
        {"id":"csv-json","from":"csv","to":"json","label":"BOTH WAYS"}
      ]
    },
    {
      "id":"xml-tree","title":"XML and XHTML","description":"XML exchanges an ordered tree with JSON. XHTML goes through XML, not directly to JSON.",
      "layout":{"kind":"architecture","direction":"right","groups":[{"id":"xml","label":"XML documents"},{"id":"default","label":"Structured representation"}]},
      "size":"fit",
      "nodes":[
        {"id":"xhtml","label":"XHTML","technical":"xhtml10-entities-utf8","group":"xml","data":{"kind":"component","role":"input"},"description":"An html root in the XHTML namespace. Recognizes XHTML 1.0 named character entities; conversion to XML loses their spelling."},
        {"id":"xml","label":"XML","technical":"xml10-ns10-utf8","group":"xml","data":{"kind":"component","role":"input"},"description":"UTF-8 XML with namespaces. Conversion to XHTML requires an XHTML html root. Returning from JSON restores ReGen's XML normal form."},
        {"id":"tree","label":"JSON tree","technical":"json-rfc8259-unique-utf8","group":"default","data":{"kind":"component","role":"store"},"description":"Ordered children, qualified names, namespaces and attributes. Only a JSON document in this tree format can be written as XML."}
      ],
      "edges":[{"id":"entities","from":"xhtml","to":"xml","label":"BOTH WAYS"},{"id":"tree-xml","from":"xml","to":"tree","label":"BOTH WAYS"}]
    },
    {
      "id":"documents","title":"Markup and metadata","description":"CommonMark, AsciiDoc and plain reStructuredText convert directly to one another and to HTML fragments. Front matter converts between YAML and TOML headers and JSON.",
      "layout":{"kind":"architecture","direction":"right","groups":[{"id":"default","label":"Text and front matter"},{"id":"extra","label":"HTML and XML"}]},
      "size":"fit",
      "nodes":[
        {"id":"commonmark","label":"CommonMark","technical":"commonmark0312","group":"default","data":{"kind":"component","role":"input"},"description":"CommonMark 0.31.2 with standalone GFM pipe tables. Exchanges directly with AsciiDoc, reStructuredText and HTML body fragments."},
        {"id":"asciidoc","label":"AsciiDoc","technical":"asciidoc-blocks-utf8","group":"default","data":{"kind":"component","role":"input"},"description":"Bounded deterministic AsciiDoc headings, inline spans, lists, code blocks, quotes, admonitions, and pipe tables."},
        {"id":"rst","label":"reStructuredText","technical":"rst-docutils023-blocks","group":"default","data":{"kind":"component","role":"input"},"description":"Plain Docutils markup with checked block and inline conversions. Use rst-needs for Sphinx-Needs."},
        {"id":"frontmatter","label":"Front matter","technical":"commonmark0312-frontmatter","group":"default","data":{"kind":"component","role":"input"},"description":"YAML and TOML front matter convert bidirectionally with each other and JSON while preserving the CommonMark body."},
        {"id":"html","label":"HTML fragment","technical":"whatwg-html-body-fragment-utf8-noscript","group":"extra","data":{"kind":"component","role":"input"},"description":"A body fragment with scripting disabled. Exchanges directly with CommonMark, AsciiDoc, reStructuredText and XHTML."},
        {"id":"xhtml","label":"XHTML document","technical":"xhtml10-entities-utf8","group":"extra","data":{"kind":"component","role":"input"},"description":"Exchanges XHTML with XML, and exchanges a document with an HTML body fragment without extra document metadata."},
        {"id":"xml","label":"XML document","technical":"xml10-ns10-utf8","group":"extra","data":{"kind":"component","role":"input"},"description":"XML must already have an html root in the XHTML namespace to become XHTML."}
      ],
      "edges":[{"id":"rst-html","from":"rst","to":"html","label":"BOTH WAYS"},{"id":"cm-rst","from":"commonmark","to":"rst","label":"BOTH WAYS"},{"id":"adoc-rst","from":"asciidoc","to":"rst","label":"BOTH WAYS"},{"id":"cm-adoc","from":"commonmark","to":"asciidoc","label":"BOTH WAYS"},{"id":"render","from":"commonmark","to":"html","label":"BOTH WAYS"},{"id":"adoc-html","from":"asciidoc","to":"html","label":"BOTH WAYS"},{"id":"wrap","from":"html","to":"xhtml","label":"BOTH WAYS"},{"id":"xml-source","from":"xhtml","to":"xml","label":"BOTH WAYS"}]
    },
    {
      "id": "requirements",
      "title": "Requirements formats",
      "description": "Routes to the JSON requirements view. For needs.json, go through Sphinx-Needs. Each arrow works in both directions. ReqIF, Sphinx-Needs, SysML text and SysML elements also convert directly to one another. ReqIF can write a Sphinx-Needs configuration as TOML. Use --conversion to map JSON records to the requirements view.",
      "layout": {"kind":"architecture","direction":"right","groups":[{"id":"files","label":"Specification and model profiles"},{"id":"view","label":"Shared JSON view"}]},
      "size": "fit",
      "nodes": [
        {"id":"reqif","label":"ReqIF","technical":"reqif12-xsd20110401-utf8","group":"files","data":{"kind":"component","role":"input"},"description":"ReqIF 1.2 with its XHTML text. Written as result.reqif with a media type browsers do not run."},
        {"id":"rst-needs","label":"Sphinx-Needs","technical":"rst-needs","group":"files","data":{"kind":"component","role":"input"},"description":"Use rst-sphinx-needs92 and the project configuration for Sphinx-Needs directives."},
        {"id":"needs","label":"needs.json","technical":"needs-json-format1","group":"files","data":{"kind":"component","role":"input"},"description":"The Sphinx-Needs exchange file. Convert it to rst-needs before converting to the JSON requirements view."},
        {"id":"sysml","label":"SysML v2","technical":"sysml20-textual-requirements","group":"files","data":{"kind":"component","role":"input"},"description":"Select sysml for textual notation."},
        {"id":"api","label":"SysML elements","technical":"sysml20-api-20250201-elements","group":"files","data":{"kind":"component","role":"input"},"description":"Select sysml-json for Systems Modeling API element arrays."},
        {"id":"view","label":"Requirements view","technical":"json-rfc8259-unique-utf8","group":"view","data":{"kind":"component","role":"store"},"focal":true,"description":"JSON items with type, title, text and attributes, and links as source and target triples."}
      ],
      "edges": [
        {"id":"reqif-view","from":"reqif","to":"view"},
        {"id":"rst-view","from":"rst-needs","to":"view"},
        {"id":"needs-rst","from":"needs","to":"rst-needs"},
        {"id":"sysml-view","from":"sysml","to":"view"},
        {"id":"api-view","from":"api","to":"view"}
      ]
    },
    {
      "id": "launch-review",
      "title": "Deployment and CM profiles",
      "description": "All 10 deployment profiles convert bidirectionally with one another and with JSON, YAML, and TOML via regen convert, without mutating hosts or clusters.",
      "layout": {"kind":"architecture","direction":"right"},
      "size": "fit",
      "nodes": [
        {"id":"orchestrators","label":"Compose, Kubernetes, Pod","technical":"compose, k8s, pod","data":{"kind":"component","role":"input"},"description":"Single- and multi-service container orchestrator declarations with SHA-256 image pins."},
        {"id":"hosts","label":"NixOS and Quadlet","technical":"nixos, quadlet","data":{"kind":"component","role":"input"},"description":"NixOS virtualisation.oci-containers JSON and Podman Quadlet systemd units."},
        {"id":"iac","label":"Terraform, Ansible, Puppet, Chef, Salt","technical":"terraform, ansible, puppet, chef, salt","data":{"kind":"component","role":"input"},"description":"Declarative IaC and CM profiles with fail-closed screening against imperative shell and template escapes."},
        {"id":"spec","label":"JSON, YAML and TOML","technical":"critx.workload-spec/2","data":{"kind":"component","role":"store"},"focal":true,"description":"Canonical structured workload specification exchanged bidirectionally with every deployment profile."}
      ],
      "edges": [
        {"id":"orch-hosts","from":"orchestrators","to":"hosts","label":"BOTH WAYS"},
        {"id":"orch-iac","from":"orchestrators","to":"iac","label":"BOTH WAYS"},
        {"id":"hosts-iac","from":"hosts","to":"iac","label":"BOTH WAYS"},
        {"id":"orch-spec","from":"orchestrators","to":"spec","label":"BOTH WAYS"},
        {"id":"hosts-spec","from":"hosts","to":"spec","label":"BOTH WAYS"},
        {"id":"iac-spec","from":"iac","to":"spec","label":"BOTH WAYS"}
      ]
    }
  ]
}
```

For model exchanges, check the [requirements conversions and inverses](agents/formats.md#requirements-conversions). `sysml-json` selects [API element arrays](agents/formats.md#sysml-v2-element-arrays), `sysml` selects text and `json` selects the requirements view. For diagrams, [TikZ and CeTZ](diagrams.md#use-a-figure-in-a-paper) are editable outputs, not input profiles for LaTeX or Typst.

### Check the root and value types

A reader can accept a document that the target writer cannot represent. [Format profiles and providers](agents/formats.md) gives the complete rules and refusals.

| Conversion | What stops it | Diagnostic |
| --- | --- | --- |
| YAML to TOML | A root other than a mapping, or a null value | `yaml_toml_root`, `yaml_toml_null` |
| YAML to TOML | An integer or float outside TOML’s range | `yaml_toml_integer`, `yaml_toml_float` |
| TOML to YAML | A typed date or time | `toml_yaml_datetime` |
| TOML to YAML | Negative NaN or float overflow | `toml_yaml_nonfinite` |
| JSON to JSON Lines | A root other than an array | `json_jsonl_root` |

### Choose the operation for a format family

Check the route’s declared inverse before relying on a return conversion. A requirements view can preserve identifiers and directed links even when the writer changes the document layout. [Report mapping](report-mapping.md) and [diagram rendering](diagrams.md) produce findings and views with their own source references.

```regen-diagram
{
  "format":"regen.diagram/1", "id":"profile-families", "root":"families",
  "title":"Format families and projections",
  "description":"Select a family to inspect what its reader preserves.",
  "views":[{
    "id":"families", "title":"Typed profiles and declared inverses", "size":"fit",
    "description":"Conversion routes specify the values an inverse can recover. Report readers and diagram renderers have separate output contracts.",
    "layout":{"kind":"architecture","direction":"right"},
    "nodes":[
      {"id":"reports","label":"Report mappers","technical":"regen map","description":"Import tool reports, telemetry samples and instrumented decisions as JSON findings with source byte ranges."},
      {"id":"data","label":"Structured data","technical":"JSON, YAML, TOML, CSV, TSV, SQL","data":{"kind":"component","role":"input"},"description":"Check the root type, exact number range and table shape for the chosen pair."},
      {"id":"markup","label":"Markup","technical":"CommonMark, HTML, XML","data":{"kind":"component","role":"input"},"description":"Writers work with document blocks, inline content or ordered trees. Check the supported elements before selecting an inverse."},
      {"id":"requirements","label":"Requirements","technical":"ReqIF, Sphinx-Needs, SysML","data":{"kind":"component","role":"input"},"description":"A shared requirements view carries IDs, typed fields and directed link endpoints."},
      {"id":"workload","label":"Deployment and orchestration","technical":"critx.workload-spec/2","data":{"kind":"component","role":"input"},"description":"A workload projection carries service declarations. Review startup order and observed readiness separately."},
      {"id":"records","label":"Foundation and CERT","technical":"Inventory, policy, case","data":{"kind":"component","role":"input"},"description":"Record profiles check schema and binding fields. A derived policy retains selected criteria."},
      {"id":"views","label":"Architecture and GSN","technical":"regen diagram, regen gsn","data":{"kind":"component","role":"store"},"description":"Render architecture models or project a linked set of assurance cases. Keep the originals for inspection."},
      {"id":"route","label":"Typed conversion profiles","technical":"regen convert","focal":true,"description":"A route pairs a specific reader and writer. Check its mapping, representable values and loss rules."},
      {"id":"inverse","label":"Reversible projections","technical":"regen roundtrip","data":{"kind":"component","role":"store"},"description":"For a route with an inverse, compare the reconstructed values and the original bytes separately."}
    ],
    "edges":[
      {"id":"import","from":"reports","to":"data","label":"Findings"},
      {"id":"values","from":"data","to":"route","label":"Values"},
      {"id":"blocks","from":"markup","to":"route","label":"Document"},
      {"id":"links","from":"requirements","to":"route","label":"IDs and links"},
      {"id":"services","from":"workload","to":"route","label":"Services"},
      {"id":"schemas","from":"records","to":"route","label":"Records"},
      {"id":"argument","from":"records","to":"views","label":"GSN case"},
      {"id":"return","from":"route","to":"inverse","label":"Inverse"}
    ]
  }]
}
```

## Convert plain reStructuredText

Select `rst` for Docutils markup and `rst-needs` for Sphinx-Needs directives. Plain RST exchanges headings, paragraphs, inline markup, links, images, nested lists, quotes, code, admonitions and transitions with CommonMark, AsciiDoc and HTML. For tables, use HTML or AsciiDoc. Unsupported directives, computed roles and substitutions stop the conversion.

```sh
regen convert --from rst --to commonmark --input manual.rst --output markdown
regen roundtrip --from rst --via html --input manual.rst --output checked
regen convert --from xml --via xhtml,html --to rst --input manual.xml --output restored --evidence none
```

For XHTML, pass `--via html` in either direction. For XML, use `--via html,xhtml` going out and `--via xhtml,html` coming back. The direct JSON conversion retains the Docutils document view. YAML and TOML use `--via json`.

The five requirements profiles are `reqif`, `rst-needs`, `needs-json`, `sysml` and `sysml-json`. All pairs have routes in both directions. When converting `needs-json` to ReqIF through `rst-needs`, supply the missing specification identifier in the [mapping](agents/formats.md#resources).

## Review deployment configurations

Deployment profiles convert directly to each other and to and from JSON, YAML and TOML. Compose exchanges service rows directly with CSV and JSON Lines. TSV, markup formats and SQL dumps use CSV as an intermediate format. You can also derive `policy`, `inventory`, `packet` or `record`. See [Transform and rebuild deployments](deployment.md) and [Compare projections and derive policies](deployment-audit.md).

ReGen never applies an output, evaluates Nix, or starts a service; `critx-workflow` consumes ReGen's deterministic outputs to stage and provision runner and verification infrastructure.

## SQL dumps

The default build includes the `sql` preview for converting PostgreSQL plain dumps (`sql-pg`, COPY or INSERT) and SQLite shell dumps (`sql-sqlite`, `.dump`) offline; add `--strict` to refuse omissions.

For a round trip through JSON, keep the schema and typed cells together. To edit rows or change column types, export plain rows and a separate mapping. To switch engines without editing rows, check the [type rules](#accepted-types-per-direction) first.

| Conversion | From, to | What it writes |
| --- | --- | --- |
| `csv-to-sql` | `csv`, dump | One `records` table with quoted column names and `TEXT NOT NULL` cells |
| `sql-to-csv` | dump, `csv` | Scalar values in declared column order and input row order |
| `sql-to-json-typed` | dump, `json` (the default) | The typed form: schema and typed rows, exact |
| `sql-to-json-rows` | dump, `json` | Plain rows: an array of objects per table |
| `sql-to-toml-mapping` | dump, `toml` (the default) | The table mapping that reads those plain rows back |
| `sql-to-toml-typed` | dump, `toml` | The typed form in TOML (`regen.db.typed-dump/1`), invertible with `toml-to-sql-typed` |
| `json-typed-to-sql` | `json`, dump (the default) | A dump from the typed JSON form, without a mapping or type inference |
| `toml-to-sql-typed` | `toml`, dump (the default) | A dump from the typed TOML form, without a mapping or type inference |
| `json-rows-to-sql` | `json`, dump | A dump from plain rows, with `--mapping tables.toml` (`mapping` in MCP) |
| `sql-pg-to-sqlite` (default) | `sql-pg`, `sql-sqlite` | A SQLite dump with `INTEGER` columns for PostgreSQL integers |
| `sql-pg-to-sqlite-explicit-keys` | `sql-pg`, `sql-sqlite` | A SQLite dump with `INT` columns for PostgreSQL integers |
| `sql-sqlite-to-pg` | `sql-sqlite`, `sql-pg` | A PostgreSQL dump with `int8` for both `INT` and `INTEGER` |
| `same-profile` | dump, the same dump | The dump in the writer's one spelling |

### Exchange one ordered table

Use `csv` to preserve column order, row order and literal strings such as `007`. The writer emits one `INSERT` per row and doubles embedded quotes. Empty or duplicate headers, multiple tables, binary cells and SQL `NULL` stop the conversion. CSV output uses ReGen’s canonical quoting and LF endings. A dump reconstructed through CSV has text columns and loses the original schema.

```sh
regen convert --from csv --to sql-sqlite --input readings.csv --output dump
regen convert --from sql-sqlite --via auto --to commonmark --input dump/result.sql --output table
```

Both dump profiles exchange rows with TSV through CSV. Select `--via auto` for the [checked chains](convert.md#supported-conversions). An ADD bundle can supply inventory rows for a dump, but those rows alone cannot reconstruct the bundle. A destination still requires its own columns. For example, a Compose service table cannot supply Sphinx-Needs requirements.

### The typed form

`regen.db.typed-dump/1` carries the schema and typed cells. Its `basis` identifies dump text, not a capture with observed database consistency. It shares the capture format’s cell encoding where applicable and also represents nonfinite PostgreSQL decimals (such as `{"t":"decimal-nonfinite","v":"NaN"}`) and infinite SQLite reals.

Use `json-typed-to-sql` to reconstruct a dump without a mapping. See `sql.plain_rows` for the alternative conversion and mapping.

### Export and reload plain rows

For a PostgreSQL dump named `app.sql`, export the rows and their mapping separately, then reconstruct a dump:

```sh
regen convert --from sql-pg --to json --conversion sql-to-json-rows --input app.sql --output rows
regen convert --from sql-pg --to toml --input app.sql --output mapping
regen convert --from json --to sql-pg --conversion json-rows-to-sql --mapping mapping/result.toml --input rows/result.json --output back
```

Plain rows use strings for integers outside JSON’s safe range and preserve decimal scale (`"3.140"`, `"-0.001"`). Nonfinite decimals and floats use `NaN`, `Infinity` or `-Infinity`. Dates and times use PostgreSQL text; binary uses base64. SQLite values outside their column’s storage class carry a tag, such as `{"text":"x"}` in a `BLOB` column.

## Move a dump between engines

For a direct conversion, ReGen selects the destination type from the source column declaration. If a column contains values that do not fit that type, [export plain rows](#export-and-reload-plain-rows) and adapt the mapping before loading them.

### Adapt a mapping for another engine

The mapping names its `engine`, `postgresql` or `sqlite`. For the same engine, or no `engine`, schema names stay unchanged. To change engines, edit the column types. ReGen swaps the default namespaces `main` and `public` and reports ignored fields: SQLite’s `strict`, `without_rowid` and `storage`, or PostgreSQL’s `unlogged`.

When loading a tagged SQLite value into PostgreSQL, ReGen checks its storage class against the destination column. Use the `int` tag for integers, `float` for `real` or `double precision`, `bytes` for `bytea` and `text` for other types. A mismatch identifies the table, row and column. For example, a SQLite `TEXT` column holding `X'61'` and `ordinary` exports as `{"t":[{"v":{"bytes":"YQ=="}},{"v":"ordinary"}]}`.

- For PostgreSQL `text`, replace the tagged bytes with `"a"`.
- For `bytea`, keep `{"bytes":"YQ=="}` or use `"YQ=="`. Encode `"ordinary"` as `"b3JkaW5hcnk="` because untagged strings in this column are base64.

### Accepted types per direction

Every column needs a destination type, even in an empty table. `regen rules --from sql-pg --to sql-sqlite` and its reverse list the rules and losses.

By default, `sql-pg-to-sqlite` declares PostgreSQL integers as `INTEGER`. A single-column primary key of this type aliases SQLite’s `rowid`, so SQLite generates a key when an `INSERT` omits it.

Use `--conversion sql-pg-to-sqlite-explicit-keys` to declare all PostgreSQL integers as `INT`. In the resulting `STRICT` tables, a single-column `INT` primary key is independent of `rowid` and requires an explicit value. When converting back from PostgreSQL, choose the behavior you need because `int8` carries no record of the original SQLite declaration.

| From `sql-pg` | To `sql-sqlite` | Rule and loss |
| --- | --- | --- |
| `smallint`, `integer`, `bigint` | `INTEGER` (default) or `INT` | Both store signed 64-bit integers |
| `text`, `varchar(n)` | `TEXT` | The length is not carried |
| `numeric`, `numeric(p,s)` | `TEXT` | Positional text with its stored scale; `NaN` and the infinities by name; the type's precision and scale are not carried |
| `real`, `double precision` | `REAL` | The same value, `real` widened exactly; the infinities are written as SQLite's overflow literals. `NaN` (SQLite stores it as NULL) and negative zero (SQLite stores it as zero) refuse |
| `date`, `timestamp`, `timestamptz` | `TEXT` | ISO 8601 text with six fractional digits; `timestamptz` as the UTC instant with `Z`, not the offset it was written with; a year before 1 as a signed year |
| `boolean` | `INT` | 0 and 1 |
| `uuid`, `json`, `jsonb` | `TEXT` | Their text; `json` byte for byte, `jsonb` written again compactly with sorted keys |
| `bytea` | `BLOB` | None |

| From `sql-sqlite`, by declared type | To `sql-pg` | Rule and loss |
| --- | --- | --- |
| `INT`, `INTEGER`, any other type with INTEGER affinity (`BIGINT`, `TINYINT`) | `int8` | The declared name and `rowid` key generation are lost |
| `TEXT`, any other type with TEXT affinity (`VARCHAR(255)`, `NCHAR(2)`, `CLOB`) | `text` | The declared name and length are not carried; NUL refuses |
| `REAL`, any other type with REAL affinity (`DOUBLE`, `FLOAT`) | `float8` | The same bits, infinities included; the declared name is not carried |
| `DATE` or `DATETIME` holding only text | `text` | The text as written; no time zone, epoch or calendar meaning is inferred |
| `JSON` holding only text | `text` | The JSON text as written; its JSON meaning is not checked |
| Any other type with NUMERIC affinity (`NUMERIC`, `DECIMAL(10,2)`, `BOOLEAN`, a `DATE` holding integers) | `numeric` | An integer becomes its exact decimal, a real the decimal of its shortest round-trip spelling, an infinite real numeric infinity; any declared scale is not carried |
| `BLOB`, no declared type, STRICT `ANY` | `bytea` | The declared name is not carried |

SQLite affinity can admit values the target type cannot store. For example, text `'true'` in a `BOOLEAN` column stops the conversion. The diagnostic names the table, zero-based input row and column. Export plain rows, set the destination type in the mapping and use `json-rows-to-sql`.

### Check PostgreSQL numbers and timestamps

- A numeric value has at most 131,072 digits before the point and 16,383 after it.
- Dates and timestamps start at 4714-11-24 BC and end at 5874897-12-31 and 294276-12-31 respectively. Both must be finite.
- Write `YYYY-MM-DD` with at least four year digits and ` BC` for years before 1. Use `HH:MM:SS` with up to six fractional digits and offsets `+HH`, `+HH:MM`, `+HH:MM:SS` or `+HHMM` (`+0015` means fifteen minutes). ReGen refuses two-digit years, `24:00:00`, a `T` separator and offsets such as `+515` or `+001500`.

### What the records contain

Before loading a dump, check `convenience.sql` in `--json` for omitted clauses, excluded tables and row counts, ignored mapping fields and counts per rule. A complete record binds the input span and output inventory with a single document-level provenance edge. It cannot establish that a specific cell or constraint survived.

ReGen counts omitted statements and clauses by class. Inline `DEFAULT` and `CHECK` clauses are omitted as `default_clause` and `check_clause`; the output table no longer supplies those defaults or enforces those checks. `STRICT` and `WITHOUT ROWID` are SQLite-specific. Unrecognized statements count as `other` with leading keywords. In particular, `DELETE` and `UPDATE` do not run: inserted rows remain unchanged.

Primary, unique and foreign keys require all referenced objects. Unnamed keys receive table-specific names. A later primary key makes earlier NULL values invalid. PostgreSQL also requires `NOT NULL` for a SQLite primary key.

Between engines, a foreign key needs matching mapped types; an `INTEGER` referencing `TEXT` would become `bigint` referencing `text`. Missing targets and incompatible references count as `foreign_key` omissions.

SQLite dumps create every table before inserting rows. ReGen creates and loads parent tables before their children, breaking ties by schema and table name. It appends any remaining tables in name order and sorts each table’s rows by their canonical encoding. Cycles and self-references can still require deferred constraint checks.

Load the result in the receiving engine to check your interpretation. ReGen’s fixtures compare values and keys in both engines. Other inputs can depend on collations, affinity, expressions, sequences, identity, ownership and privileges.

## Size a SQL dump conversion

Use the CLI for large dumps. It streams rows, including multi-row `INSERT` statements. MCP converts in memory. Check the largest row as well as the file size. For the CLI, allow scratch space if the sort exceeds its memory budget.

### Limits

The following limits apply in both directions:

| Limit | `--capacity bounded` | `--capacity large` |
| --- | --- | --- |
| Input file and output file | 16 MiB each | 64 MiB each |
| Decoded bytes of one cell | 4 MiB | 16 MiB |
| One row, encoded, as read and as written | 8 MiB | 32 MiB |
| Decoded content of one row | 16 MiB | 64 MiB |
| One statement | 16 MiB | 64 MiB |
| One COPY line | 64 KiB | 64 KiB |
| Tokens per statement | 29,360,128 | 117,440,512 |
| One identifier in a SQLite dump or a mapping | 256 bytes | 256 bytes |
| One identifier read from or written to PostgreSQL, the most it keeps of a name | 63 bytes | 63 bytes |
| Schema | 8 MiB | 8 MiB |
| Table mapping the command writes, checked whole by ReGen's TOML reader | 699,040 bytes (about 683 KiB) | 2,796,192 bytes (about 2.7 MiB) |
| Table mapping read with `--mapping` | 8 MiB | 8 MiB |
| Tables, and columns of one table | 256 each | 256 each |
| Keys (primary, unique and foreign) of one table | 768 | 768 |
| Nesting of one JSONB value (arrays and objects around a value) | 64 | 64 |
| Nesting of one JSON value (arrays and objects open at once) | 64 | 64 |
| Nesting of one JSONB value in the typed form, which writes each level as two JSON levels within the JSON reader's 64 | 28 | 28 |
| Rows of one dump, which a file within its limit cannot reach | 2^48 | 2^48 |
| Rows held in memory by the MCP tool | 64 MiB | 256 MiB |
| Rows sorted in memory before the command writes them to its sort directory | 32 MiB | 128 MiB |
| Rows held while sorted runs are merged | 224 MiB | 896 MiB |
| The command's sort directory | 2 GiB | 2 GiB |

### Estimate row size and memory

Count the typed encoding `[{"t":"text","v":"…"},…]` plus a newline on both input and output. Two text values of 4 MiB minus 21 bytes each make an 8 MiB row. A PostgreSQL row can exceed the limit even if the corresponding SQLite text fits. Decoded content counts text and binary bytes; JSONB adds 1,024 bytes per node plus strings, keys and numbers.

Content limits do not bound process memory. A Linux debug build measured one row on every route: two text values at the row limit, two `bytea` values of three quarters of the cell limit less 96 bytes, or JSONB at the decoded-content limit. Peak resident memory was highest for `bytea` from dump to dump: 137 MiB at `bounded`, 434 MiB at `large`.

### Size the mapping and JSON files

The TOML writer’s whole-file check allows the capacity’s memory less 4 KiB, divided by 384. At about 60 bytes plus the name per column, roughly 2,600 columns with 200-byte names fit under `bounded`. Handwritten `--mapping` inputs can reach 8 MiB.

The JSON reader admits 1,000,000 values per file, including objects, arrays, members and scalars. A one-column table fits about 333,000 plain rows (one value per row plus two per cell) or 166,000 typed rows (about six per row). For larger tables, convert directly between dumps.

### Allow scratch space for sorting

A sort that fits in memory needs no run file. Otherwise allow scratch space for each row’s typed size, table names or ID and 8 bytes. A 3.9 MB dump of a million one-column integer rows used about 82 MB to write a dump at `bounded`, 41 MB at `large` and about 206 MB to write the typed form.

The [CLI](agents/cli.md#normalize-and-convert) uses a separate `regen-sort-` directory under the system temporary directory. Unix restricts access to the owner; Windows inherits the temporary directory’s access rules. ReGen reports cleanup failures by path. A killed run can leave a directory you can remove after it stops.

## Compare three round trips

Compare the CSV, XML and HTML examples at the intermediate step and after reconstruction. The [measurement check](../examples/transformations/README.md#measurement-verification) runs both directions in scratch with your executable and compares the resulting metrics with the figure downloads.

### CSV and TSV tables

Select `csv` for comma-separated fields or `tsv` for tab-separated fields. Both profiles require a header of distinct, nonempty names and the same number of fields in every row. Each field is text, so `007` stays the string `"007"`. In TSV a comma is ordinary text. Quote fields containing a tab, line break or double quote and double each embedded quote.

CSV and TSV convert directly to each other and to and from JSON Lines and JSON arrays. Supply identical ordered string fields in every object. A mismatch stops the conversion at that record. CSV also exchanges single-table HTML fragments directly. For TSV, select `--via auto` to reach HTML through CSV. See the [table profiles](agents/formats.md#csv-and-tsv) for the limits and byte offsets.

For TOML, supply one nonempty `[[records]]` array of tables with no other root fields. JSON Lines preserves representable typed members. CSV and TSV require the same ordered names and string values in every row.

A standalone CommonMark pipe table has a header, a separator row such as `| --- | --- |` and equal-width data rows. The writer encodes literal pipes, backslashes, whitespace and inline markup characters as character references. The HTML reader checks the rendered table before accepting the Markdown.

ReGen writes cells beginning with `=`, `+`, `-`, `@`, a tab or a carriage return unchanged. A spreadsheet may evaluate them as formulas. Import them as text or neutralize them in the receiving tool ([RG-AoU-1](assumptions.md#ID-RG-AoU-1)); prefixing them here would change the data.

```regen-showcase
{"producer":"csv-round-trip","layout":"stack"}
```

Follow `007` through JSON Lines and back. Both steps carry all the typed values. Their records count spelling left out under `normalization-loss`; the way back restores the normalized CSV bytes, including the quotes around a cell that contains a comma.

```sh
regen measure --from csv --to jsonl --input examples/transformations/inputs/test-records.csv --output csv-forward \
  --destination test-records.jsonl --inverse --trace
```

```text
Convert: 3 of 3 values, 3 of 3 names, 2 of 2 containers carried; 6 of 6 same value, 9 of 9 same class, 9 of 9 same place, 2 of 2 in order, 1 of 6 same spelling; 58 units not carried; restored: bytes; 12 of 15 rules exercised. Installed csv-forward/regen-metrics.json and regen-trace.json. Evidence none from the default: no record kept.
```

### XML and XHTML

Exchange a UTF-8 XML document with its ordered JSON tree, or use `xhtml` for an `html` root in the XHTML namespace and XHTML 1.0 named entities. Neither reader validates a vocabulary or fetches a DTD; see [profiles and refusals](agents/formats.md#xml-and-xhtml).

```regen-showcase
{"producer":"xml-round-trip","layout":"stack"}
```

The JSON tree keeps the comment and processing instruction. The way back writes ReGen's XML normal form: the attributes are sorted, `<empty></empty>` becomes `<empty/>`, and the comment and instruction are gone. The original spelling does not return.

```sh
regen measure --from xml --to json --input examples/transformations/inputs/note.xml --output xml-forward \
  --destination note-tree.json --inverse --trace
```

```text
Convert: 20 of 20 values, 0 of 0 names, 6 of 6 containers carried; 20 of 20 same value, 27 of 27 same class, 1 of 27 same place, 5 of 6 in order, 0 of 20 same spelling; 188 units not carried; restored: values; 16 of 26 rules exercised. Installed xml-forward/regen-metrics.json and regen-trace.json. Evidence none from the default: no record kept.
```

### HTML fragments

The `html` profile (`html-convert`, included by default) reads UTF-8 HTML as a body fragment with scripting disabled, and pairs with `xhtml` to [exchange a fragment with an XHTML document](convert.md#convert-markup-through-xhtml). The XHTML writer supplies the document wrapper; the reverse operation requires body content that can stand alone. See [supported elements and attributes](agents/formats.md#html-fragments-and-xhtml-documents).

CommonMark conversion passes through raw HTML and link destinations. Open only trusted output as a page. The reverse writer accepts rectangular tables with plain cells and refuses scripts, styles, foreign elements and unrepresentable attributes. HTML normalization serializes explicit body elements and text, then compares the parsed trees. Use [front matter profiles](convert.md#markdown-with-front-matter) to check Markdown metadata.

```regen-showcase
{"producer":"markdown-round-trip","layout":"stack"}
```

The render step carries all 16 content values. The document and its occurrence map have no named loss policy. On the way back those two comparisons fail again and 25 HTML units have no established match.

The return comparison checks the reconstructed Markdown. The link and code block return with the same values, but the writer uses different escapes and fences. The HTML-to-Markdown conversion declares no inverse of its own.

```sh
regen measure --from commonmark --to html --input examples/transformations/inputs/article.md --output html-forward \
  --destination article.html --inverse --trace
```

```text
Convert: 16 of 16 values, 0 of 0 names, 0 of 1 containers carried; 16 of 16 same value, 16 of 16 same class, 16 of 16 same place, 0 of 0 in order, 5 of 16 same spelling; 118 units not carried; restored: values; 11 of 30 rules exercised. Installed html-forward/regen-metrics.json and regen-trace.json. Evidence none from the default: no record kept.
```
