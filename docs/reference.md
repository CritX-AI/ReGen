<!-- SPDX-License-Identifier: Apache-2.0 -->
# Command reference

`regen --help` prints the short list and `regen --help-expert` the complete one.

## Commands

| Command | Does | Writes |
| --- | --- | --- |
| [`init`](#init-run-preview) | Creates a site or report project | A new project directory |
| [`run`](#init-run-preview) | Builds the project | The manifest’s `output` directory |
| [`preview`](#init-run-preview) | Builds a site or document, serves it locally and rebuilds on save | `public/current/` |
| [`convert`](#convert-and-normalize) | Converts one format into another | `result.EXT` and three `format-*.json` |
| [`normalize`](#convert-and-normalize) | Rewrites a document in its format's tidy spelling | `result.EXT` and three `format-*.json` |
| [`roundtrip`](#roundtrip) | Converts there and back and compares | `forward.toml`, `reconstructed.json`, `regen-roundtrip.json` |
| [`measure`](verify.md) | Converts and counts what was carried, kept the same and restored | `result.EXT`, three `format-*.json`, `regen-metrics.json` |
| [`select`, `extract-text`](#select-and-extract-text) | Picks one value by JSON Pointer | `result.json` or `result.txt` |
| [`project` and friends](#reshape-json) | Reshapes JSON by a small configuration | `result.json` |
| [`render`](#render-site-watch) | Renders one document from JSON and a template | `index.html`, `regen-render.json` |
| [`site`](#render-site-watch) | Builds a site from a site configuration | Pages, assets, `regen-site.json` |
| [`watch`](#render-site-watch) | Re-renders one document when its files change | `current/index.html` |
| [`diagram`](#diagram) | Draws a diagram book | `index.html`, `diagram-data.json`, `regen-diagram.json` |
| [`docs-dev`, `inspect`](#docs-dev-and-inspect) | Previews a Markdown guide; serves a generated one | A new session directory |

## Shared options

| Option | Meaning | Default |
| --- | --- | --- |
| `--root DIR` | The directory all other paths are relative to | The current directory |
| `--input FILE` | The source document | Required |
| `--output DIR` | Where results go; **replaced as a whole** | Required |
| `--json` | Prints the full record of what the command did | Off; a one-line result |

Site and documentation commands also take `--capacity bounded|large` and `--mode full|dev|quick`. `full` generates everything and is the default. `dev` and `quick` are faster, smaller and incomplete: the output says so on every page, and verification refuses it. `site`, and `run` or `preview` of a site, start `bounded`; `run` of a guide, `documentation` and `docs-dev` start `large`. A document project takes neither option.

Paths stay inside `--root`. The parent of `--output` must exist. On success a command prints `Installed …` and exits 0; when it stops, the previous contents of `--output` are still there.

`changed_source` means the named file changed while ReGen was reading it, so ReGen cannot use that read for the record. Wait until the editor, generator or build writing that file has finished, then run again.

## init, run, preview

```sh
regen init --kind site --output my-site
regen run --root my-site
regen preview --root my-site
```

| Option | Meaning | Default |
| --- | --- | --- |
| `init --kind site\|report` | Which starter to create | Required |
| `init --output DIR` | The new project directory; must not exist | Required |
| `--project FILE` | Use another project file | `regen.project.json` in the root |
| `preview --http IP:PORT` | Where to serve | A free port on `127.0.0.1` |
| `preview --ticks N` | Stop after N checks, for scripts | Runs until you press Enter |

The project file names what to build:

```json
{
  "format": "regen.project/1",
  "kind": "site",
  "config": "site.json",
  "input": null,
  "template": null,
  "resources": {"presentation.js.html": "presentation.js"},
  "output": "public"
}
```

A site sets `config`; a report (`"kind": "document"`) sets `input` and `template`. `resources` maps each name a template includes to its file. **Restart `preview` after changing the project file**; content, templates, styles and `site.json` are picked up while it runs. A `guide` manifest names a chapter selection and a plain-text template; `run` builds both editions and `preview` does not serve them.

## convert and normalize

```sh
regen convert --from json --to toml --input input.json --output out
regen normalize --format json --input input.json --output tidy
```

| Format | Name | In the default build |
| --- | --- | --- |
| JSON | `json` | Yes |
| JSON Lines | `jsonl` | Yes |
| YAML | `yaml` | Yes |
| TOML | `toml` | Yes |
| CommonMark | `commonmark` | Yes |
| Markdown with YAML or TOML front matter | `yaml-frontmatter`, `toml-frontmatter` | Yes |

| `convert` from | to |
| --- | --- |
| `json` | `toml` |
| `yaml` | `json` |
| `toml` | `json` |
| `json` | `yaml` |
| `yaml` | `toml` |
| `toml` | `yaml` |
| `jsonl` | `json` |
| `json` | `jsonl` |

`normalize` works within every format. Other pairs stop with `conversion_profile`. A value the target format lacks stops the conversion and names the value: JSON `null` to TOML (`json_toml_null`), a TOML date to JSON (`toml_json_datetime`).

The output directory holds:

| File | Contents |
| --- | --- |
| `result.toml`, `result.json`, … | The converted document |
| `format-inventory.json` | What was written, with digest |
| `format-dispositions.json` | Every part of the input: `mapped` or `excluded` |
| `format-provenance.json` | Which output bytes came from which input bytes |
| `format-source-units.json`, `format-output-units.json` | For an input over 128 KiB, or with `--records compact`, except Markdown: the parts of the input and of the output that the two records above name by number |

JSON output is compact: no spaces after `,` and `:`. Numbers keep their digits.

## roundtrip

```sh
regen roundtrip --from json --via toml --input input.json --output trip
```

| Option | Meaning | Default |
| --- | --- | --- |
| `--from FORMAT --via FORMAT` | JSON via TOML, YAML or JSON Lines; YAML via JSON or TOML; TOML via YAML; JSON Lines via JSON. With `csv` enabled, ReGen also checks CSV via JSON Lines and JSON Lines via CSV. Requirements profiles can also use a conversion each way. | Required |
| `--relation FORMAT-values` | Same source values, order and number spelling | The default is the source relation: `json-values`, `yaml-values`, `toml-values`, `jsonl-values` or `csv-values`. |
| `--relation bytes` | Identical file | |
| `--preformat native` | Write the input in the writer's spelling first and compare against that | Off |

Prints `Roundtrip RELATION: pass.` and exits 0, or `roundtrip_relation_failed` and exits 2 with nothing written. See [Check round trip, coverage and reversibility](verify.md).

## select and extract-text

```sh
regen select --input input.json --pointer /number --output picked
regen extract-text --input input.json --pointer /name --output name
```

`select` writes the value inside a one-element list: `[9007199254740993]`. `extract-text` writes a string's text to `result.txt` and stops on anything that is not a string. The pointer is a [JSON Pointer](https://www.rfc-editor.org/rfc/rfc6901): `''` is the whole document, `/a/0` the first element of `a`, `~1` a `/` inside a name and `~0` a `~`.

## Reshape JSON

```sh
regen project --input examples/baseline/input.json \
  --config examples/baseline/project.json --output target/packet
```

| Command | Does | Example configuration |
| --- | --- | --- |
| `project` | Copies named fields into a new object | [`project.json`](../examples/baseline/project.json) |
| `rename` | Renames members of an object | [`rename.json`](../examples/transformations/configs/rename.json) |
| `collect` | Gathers records from several documents into one list | [`collect.json`](../examples/transformations/configs/collect.json) |
| `order` | Sorts records, keeping exact numbers | [`order.json`](../examples/transformations/configs/order.json) |
| `index` | Groups records by a key | [`index.json`](../examples/transformations/configs/index.json) |
| `resolve` | Replaces references with values from named documents | [`resolve.json`](../examples/transformations/configs/resolve.json) |

`collect` and `resolve` take more documents as `--source NAME=FILE`. The [example library](../examples/transformations/README.md) chains these commands and lists the expected results.

## render, site, watch

```sh
regen render --input examples/document/data.json \
  --template examples/document/page.html --output target/document-example
regen site --config examples/site/site.json --output target/site-example
regen watch --input examples/document/data.json \
  --template examples/document/page.html --output target/document-watch
```

| Option | Meaning |
| --- | --- |
| `render --input DATA.json --template FILE.html` | The data and the [Tera](https://keats.github.io/tera/docs/#templates) template; top-level keys are template values |
| `site --config SITE.json` | The site configuration; its file paths are relative to that file |
| `--source NAME=FILE` | A file the template includes, under the name the template uses |
| `watch --http IP:PORT` | Also serve the document locally |
| `watch --ticks N` | Stop after N checks |

`run` and `preview` are the same builds driven by a project file; use them for anything you keep. See [Build a site from JSON and a template](site.md) and [Build a one-file report](report.md).

## diagram

```sh
regen diagram --input orders.json --output orders
```

| Option | Meaning |
| --- | --- |
| `--view ID` | Open on this view |
| `--config FILE` | Appearance, palette and starting view; excludes `--view` |

See [Draw a diagram from JSON](diagrams.md).

## docs-dev and inspect

```sh
regen docs-dev --source-root . --output /tmp/regen-docs --session docs-1
```

| Option | Meaning | Default |
| --- | --- | --- |
| `--source-root DIR` | The project with `docs/guide-pages.json` | Required |
| `--output NEW_DIR` | A new directory for this session | Required |
| `--session ID` | A name for this session | Required |
| `--resource-root DIR` | Where the page shell comes from | The source root |
| `--http IP:PORT` | Where to serve | A free port on `127.0.0.1` |

Both commands print one JSON line with the `url` to open and stop when you press Enter. `regen inspect --root DIR --inventory FILE --layout regen-guide --session ID` serves an already generated guide exactly as listed in its inventory. See [Write a guide in Markdown](documentation.md).

## Exit codes

| Code | Meaning |
| --- | --- |
| 0 | Done; output installed |
| 2 | Invalid input or usage |
| 3 | Unsupported in this build or for these formats |
| 4 | A needed file was not declared |
| 5 | A size or count limit was exceeded |
| 6 | Cancelled |
| 7 | A host or provider failure |
| 8 | The output directory is in an old or uncertain state |

After exit 8, or whenever a message mentions recovery, run the command it prints (`regen recover --root DIR --output DIR --action observe --json`) and read the result before building into that directory again. The steps are in [installation and recovery](agents/installation.md).

## Builds

Install with `cargo install --locked regen-cli`, or build from a checkout with `cargo build --locked --release -p regen-cli`. Both use the dependency versions tested for this release and accept the same feature flags:

| You need | Build with |
| --- | --- |
| Everything above | Default features |
| `regen graph`, a viewer for supplied lineage graphs | `--features graph` |
| Smallest binary, JSON only | `--no-default-features`. Add `--features markdown` for CommonMark, or `--features frontmatter` for all three Markdown formats. |

A command that is not in your build says so and names the feature. Smaller builds and every feature: [Feature sets: choose a build](features.md).

## More commands

`regen graph`, `transform`, `build`, `verify-inventory`, `recover`, `identity`, `catalog`, `source-index`, `editor-session` and the `executable-*` commands are for integrations. They are specified in the [CLI contract](agents/cli.md) in the agent track, with every limit and refusal code.

## Next

[ReGen 2.0.0 release notes](release.md): check the supported paths and the limits of the included features.
