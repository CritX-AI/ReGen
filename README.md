<!-- SPDX-License-Identifier: Apache-2.0 -->

# ReGen 2.0

![ReGen](assets/brand/regen-v3-rendezvous.svg#gh-dark-mode-only)
![ReGen](assets/brand/regen-v3-rendezvous-light.svg#gh-light-mode-only)

**Reproducible transformations between arbitrary formats, with baked-in traceability, coverage, and reversibility assessment.**

ReGen turns a document from one format into another and keeps track of what happened: which parts are carried over, which are left out, and whether you can get the original back. The same sources give the same bytes. Written in Rust; runs offline, without an account or a service. Read the [ReGen guide](https://regen.critx.ai/).

```sh
regen convert --from json --to toml --input input.json --output out
```

## Quickstart

Install Rust **1.100.0** or later and a native linker for your [system](https://regen.critx.ai/guide/start/#install). Run `cargo install --locked regen-cli` to install `regen` with the dependency versions this release was built and tested with.

Without a compiler, [install the full executable with cargo-binstall or run the container](https://regen.critx.ai/guide/start/#install-a-prebuilt-executable).

To build from a checkout and use the repository examples, run `git clone https://github.com/CritX-AI/ReGen` and `cd ReGen`. The checkout pins Rust 1.100.0 through rustup.

In a POSIX shell:

```sh
cargo build --locked --release -p regen-cli
export PATH="$PWD/target/release:$PATH"
```

On Windows, use Windows PowerShell 5.1 or PowerShell 7:

```powershell
cargo build --locked --release -p regen-cli
$env:Path = "$PWD\target\release;$env:Path"
```

JSON, YAML and TOML convert in either direction. JSON Lines converts to and from a JSON array, one element per record. For JSON Lines and YAML, go through a JSON array. JSON Lines and TOML have no route: TOML needs a table at the root, not an array. [Choose a pair and see what its writer keeps](https://regen.critx.ai/guide/convert/).

Convert a file, then check the way back:

```sh
echo '{"name": "Delta", "number": 9007199254740993, "enabled": false}' > input.json
regen convert --from json --to toml --input input.json --output out
regen roundtrip --from json --via toml --input input.json --output trip --preformat native --relation bytes
```

In PowerShell:

```powershell
[IO.File]::WriteAllText((Join-Path $PWD 'input.json'), '{"name": "Delta", "number": 9007199254740993, "enabled": false}' + "`n")
regen convert --from json --to toml --input input.json --output out
regen roundtrip --from json --via toml --input input.json --output trip --preformat native --relation bytes
```

```text
Installed out/result.toml
Roundtrip bytes: pass. Installed trip/formatted.json, forward.toml, reconstructed.json and regen-roundtrip.json.
```

Measure a conversion to see how much it carried, whether each value is still the same, and whether the way back restores it:

```sh
regen measure --from json --to toml --input input.json --output measured --inverse
```

In PowerShell:

```powershell
regen measure --from json --to toml --input input.json --output measured --inverse
```

```text
Convert: 3 of 3 values, 3 of 3 names, 1 of 1 containers carried; 6 of 6 same value, 8 of 8 same class, 8 of 8 same place, 1 of 1 in order, 6 of 6 same spelling; 76 units not carried; restored: values; 9 of 16 rules exercised. Installed measured/regen-metrics.json.
```

**`--output` is a directory, and ReGen replaces all of it.** Give each command its own.

## See a transformation

All three values reached the TOML file, including `9007199254740993` digit for digit. It’s the smallest positive integer a 64-bit float cannot represent exactly: reading it as a float would round it to `9007199254740992`. The 76 units not carried are JSON punctuation and spacing; TOML writes its own. `restored: values` means the way back returned the same values in compact JSON rather than with your original spacing. The byte check passed because `--preformat native` compared against that compact spelling. [Read the round-trip and coverage checks](https://regen.critx.ai/guide/verify/).

Format support is implemented in adapters, with popular markup languages and some open systems engineering formats provided out of the box. Need more? [Build 'em!](https://regen.critx.ai/guide/adapters/)

`regen measure` writes its counts to `measured/regen-metrics.json`. The picture below is from the [guide’s larger example](https://regen.critx.ai/guide/start/#see-a-transformation), not the command above. All 12 values come back from TOML, but only 11 reach the HTML report. In the guide, select **Render** to see which value the report leaves out, or **Refuse null** to see why TOML refuses a separate file containing `null`.

![The guide’s example: 12 of 12 values return through TOML, 11 reach the HTML report, and a separate JSON input with null is refused.](assets/readme/round-trip-light.png#gh-light-mode-only)
![The guide’s example: 12 of 12 values return through TOML, 11 reach the HTML report, and a separate JSON input with null is refused.](assets/readme/round-trip-dark.png#gh-dark-mode-only)

In the [guide’s example](https://regen.critx.ai/guide/start/#see-a-transformation), **Explore coverage** opens the whole chain, with a panel for each file and a joint for each measured step.

![Original JSON, formatted JSON, TOML and rebuilt JSON each contain 32 typed values; all three steps carry 12 of 12 measured values. The report has 33 byte ranges and receives 11 of 12 values, with 21 nodes in its template and 7 in its summary template. A separate JSON file with null has 5 typed values; TOML refuses it, 0 of 5.](assets/readme/chain-light.png#gh-light-mode-only)
![Original JSON, formatted JSON, TOML and rebuilt JSON each contain 32 typed values; all three steps carry 12 of 12 measured values. The report has 33 byte ranges and receives 11 of 12 values, with 21 nodes in its template and 7 in its summary template. A separate JSON file with null has 5 typed values; TOML refuses it, 0 of 5.](assets/readme/chain-dark.png#gh-dark-mode-only)

## Trace a result to its source

To find the rule behind a single value, add a trace to the same conversion:

```shell
regen measure --from json --to toml --input input.json --output explored --inverse --trace --explore
```

```text
Convert: 3 of 3 values, 3 of 3 names, 1 of 1 containers carried; 6 of 6 same value, 8 of 8 same class, 8 of 8 same place, 1 of 1 in order, 6 of 6 same spelling; 76 units not carried; restored: values; 9 of 16 rules exercised. Installed explored/regen-metrics.json and regen-trace.json and explore.html.
```

`explored/explore.html` opens on **Chain overview**. Choose **Element trace**, then **Find an element** (under **More tools** if hidden). Search for `9007199254740993` and select `number` under **Input**. Follow the arrows: **number → integer** into TOML, then **integer → number** back to JSON. All three files show the same digits. [Follow the path to its source bytes](https://regen.critx.ai/guide/trace/).

![Element trace shows 9007199254740993 in Input, Output and Reconstruction, joined by the number-to-integer and integer-to-number rules.](assets/readme/number-trace-light.png#gh-light-mode-only)
![Element trace shows 9007199254740993 in Input, Output and Reconstruction, joined by the number-to-integer and integer-to-number rules.](assets/readme/number-trace-dark.png#gh-dark-mode-only)

## Build a site or report

Create a two-page site from the starter’s JSON files and HTML template:

```shell
regen init --kind site --output my-site
regen run --root my-site
regen preview --root my-site
```

Open the printed local address to see the **Field notes** home page. Edit `my-site/home.json` and reload to see your changes. Press Enter to stop the preview; `my-site/public/index.html` also opens offline. [Build a site](https://regen.critx.ai/guide/site/) explains the files. For a [one-file report](https://regen.critx.ai/guide/report/), use `--kind report` and a new project directory instead.

To enable CSV tables, run `cargo install --locked regen-cli --features csv`. [Convert a requirement or test export](https://regen.critx.ai/guide/formats/#csv-tables) to JSON Lines or a JSON array; an identifier such as `007` stays text.

Enable the [XML and XHTML formats](https://regen.critx.ai/guide/agent-formats/#xml-and-xhtml). Enable `xml` to convert between an XML document and its JSON tree. Install both profiles, including XHTML character entities, with `cargo install --locked regen-cli --features xhtml`.

The `html-convert` feature converts CommonMark to HTML and representable HTML fragments back to Markdown. Raw HTML and link destinations are not sanitized. For tool reports, [map Clippy or SARIF](https://regen.critx.ai/guide/report-mapping/) with the default build, or JUnit XML with `xml`.

## Turn a specification into a model

Install ReqIF, Sphinx-Needs and SysML v2 with `cargo install --locked regen-cli --features reqif,rst,sysml-json` for both SysML text and API element arrays. The [release notes](https://regen.critx.ai/guide/release/) state their limits. This example exports a Sphinx-Needs specification to ReqIF for a supplier, builds a SysML v2 model from the exchange file, and traces every value through both steps:

| Step                                                   | ReGen measured                                                                                                |
| ------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------- |
| Specification to exchange file, `rst-needs` to `reqif` | 117 of 117 values carried, each at the same place; restored: bytes                                            |
| Exchange file to model, `reqif` to `sysml`             | 110 of 392 values carried; 848 units not carried, each under a named policy                                   |
| The chain, `regen trace --steps`                       | 484 typed values in the specification, 1,285 in the exchange file, 447 in the model, every link with its rule |

Run it and follow one requirement from the specification into the model: [Turn a specification into a model](https://regen.critx.ai/guide/model/).

## Read the guide in order

Each page continues where the previous one stops.

| Stage           | Page                                                                                 | You leave with                                                                                                  |
| --------------- | ------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------- |
| Transform       | [What ReGen does](https://regen.critx.ai/guide/)                                     | What ReGen converts, checks and builds                                                                          |
|                 | [Choose a task on the map](https://regen.critx.ai/guide/map/)                        | A path to the example you need                                                                                  |
|                 | [Install ReGen and convert a file](https://regen.critx.ai/guide/start/)              | A working `regen` and your first `result.toml`                                                                  |
|                 | [Convert between formats](https://regen.critx.ai/guide/convert/)                     | Every format pair, exact numbers, a refusal you can read                                                        |
| Check and trace | [Check round trip, coverage and reversibility](https://regen.critx.ai/guide/verify/) | A verdict: the document came back, and this much was carried                                                    |
|                 | [Trace a result to its source](https://regen.critx.ai/guide/trace/)                  | The input bytes and the step behind each output byte                                                            |
|                 | [Import a tool report](https://regen.critx.ai/guide/report-mapping/)                 | A diagnostic traced to its source location                                                                      |
| Requirements    | [Import a specification](https://regen.critx.ai/guide/requirement-set/)              | A requirement and its acceptance condition bound to the source                                                  |
|                 | [Convert and check requirements](https://regen.critx.ai/guide/requirements/)         | One requirement across three formats: ReqIF, Sphinx-Needs and SysML v2                                          |
|                 | [Turn a specification into a model](https://regen.critx.ai/guide/model/)             | A SysML v2 model from a Sphinx-Needs specification, measured and traced step by step                            |
| Build and share | [Build a site from JSON and a template](https://regen.critx.ai/guide/site/)          | A previewed site in `public/`                                                                                   |
|                 | [Build a one-file report](https://regen.critx.ai/guide/report/)                      | One `index.html` to mail or print                                                                               |
|                 | [Write a guide in Markdown](https://regen.critx.ai/guide/documentation/)             | A manual with navigation and live preview                                                                       |
|                 | [Draw a diagram from JSON](https://regen.critx.ai/guide/diagrams/)                   | A diagram readers click through                                                                                 |
| Inside ReGen    | [Architecture: crates and data flow](https://regen.critx.ai/guide/architecture/)     | The path your bytes take through the crates                                                                     |
|                 | [Crates: purpose, design and use](https://regen.critx.ai/guide/crates/)              | Each crate's quickstart, small and large                                                                        |
|                 | [Feature sets: choose a build](https://regen.critx.ai/guide/features/)               | The build that has what you need                                                                                |
|                 | [Format profiles: what ReGen reads](https://regen.critx.ai/guide/formats/)           | The input each reader accepts                                                                                   |
|                 | [Metrics: what ReGen counts](https://regen.critx.ai/guide/metrics/)                  | The counts behind a measurement                                                                                 |
|                 | [Adapters: add a format](https://regen.critx.ai/guide/adapters/)                     | How to add a format                                                                                             |
|                 | [Design decisions and trade-offs](https://regen.critx.ai/guide/decisions/)           | Why ReGen stops where it does, and what each rule costs                                                         |
|                 | [Qualification and testing](https://regen.critx.ai/guide/qualification/)             | The checks, and how to run them                                                                                 |
|                 | [Read the assurance case](https://regen.critx.ai/guide/assurance-case/)              | An [assurance case](https://regen.critx.ai/guide/glossary/#assurance-case) for ReGen: claims, evidence and gaps |
| Look up         | [Run ReGen: commands, MCP tools and skills](https://regen.critx.ai/guide/commands/)  | The same operation from a shell, an agent or a skill                                                            |
|                 | [Command reference](https://regen.critx.ai/guide/reference/)                         | Every everyday command on one page                                                                              |
|                 | [ReGen 2.0.0 release notes](https://regen.critx.ai/guide/release/)                   | The supported workflows and their scope                                                                         |
|                 | [Changelog](CHANGELOG.md)                                                            | The behavior of the released commands and readers                                                               |
|                 | [Glossary](https://regen.critx.ai/guide/glossary/)                                   | Definitions of the terms used in the guide                                                                      |
|                 | [Licenses and notices](https://regen.critx.ai/guide/license/)                        | Terms for using and sharing the files                                                                           |

## For coding agents and integrators

Exact contracts, limits, refusal codes and evidence boundaries are a separate track: start at [Agents: what to read](https://regen.critx.ai/guide/agent/). Five portable skills ship with it: [convert](skills/regen-convert/SKILL.md), [documentation](skills/regen-documentation/SKILL.md), [transformation verification](skills/regen-transformation-verification/SKILL.md), [adapter engineering](skills/regen-adapter-engineering/SKILL.md) and [logo Studio](skills/regen-logo-studio/SKILL.md). An agent reaches ReGen through a command, an MCP tool or a skill: [Commands, MCP tools and skills](https://regen.critx.ai/guide/agent-interfaces/).

The workspace has ten product packages and one test package. `regen-cli` builds the executable. Eight libraries build with Rust 1.98.1 or later and their tests run with Rust 1.100.0; `regen-assets` and the CLI use Rust 1.100.0. See [Crates: purpose, design and use](https://regen.critx.ai/guide/crates/).

## Status and license

Install ReGen on a [supported system](https://regen.critx.ai/guide/start/#install). The [2.0.0 release notes](https://regen.critx.ai/guide/release/) list the supported workflows and the limits of optional features.

Code and documentation are [Apache-2.0](LICENSE) with a [NOTICE](NOTICE). The ReGen artwork, fonts and third-party material keep their own terms: see [Licenses and notices](https://regen.critx.ai/guide/license/).

- [Contribution policy](CONTRIBUTING.md)
- [Security](SECURITY.md)
- [Changelog](CHANGELOG.md)

## Next

[Choose a task on the map](https://regen.critx.ai/guide/map/): find the example that answers your question.
