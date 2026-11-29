---
name: regen-documentation
description: Builds and checks documentation, sites, reports, diagrams and Markdown guides with ReGen, and reads what a build installed or refused. Use for "build this site", "render this report", "start a ReGen project", "draw this diagram", "preview the guide", "why did the build fail".
license: Apache-2.0
---

# ReGen documentation

Build pages for people with `regen`: a starter site or report, one document from data and a template, a multi-language site, a diagram, a Markdown guide. Every build installs a complete output directory or refuses and leaves the earlier one unchanged.

## Interfaces

| Operation | Command | Tool |
| --- | --- | --- |
| What this build can build | `regen capabilities` | `regen_capabilities` |
| Start a site or a report project | `regen init --kind site --output DIR` | None: it writes a project for a person |
| Build a project | `regen run --root DIR` | None: it installs pages for a person |
| Render one document from data and a template | `regen render --input DATA.json --template PAGE.html --output DIR` | None: it installs a page for a person |
| Build a multi-page, multi-language site | `regen site --config SITE.json --output DIR` | None: it installs pages for a person |
| Draw a diagram | `regen diagram --input SOURCE.json --output DIR` | None: it installs a page for a person |
| Draw a graph | `regen graph --input FILE --output DIR` | None: it installs a page for a person |
| Rebuild one document when its sources change | `regen watch --input DATA.json --template PAGE.html --output DIR` | None: it runs until a person stops it |
| Preview a site or document project while editing | `regen preview --root DIR` | None: it serves a loopback listener until a person presses Enter |
| Develop a Markdown guide | `regen docs-dev --source-root DIR --output NEW_DIR --session ID` | None: it serves a loopback listener until a person presses Enter |
| Assemble a guide from prepared inputs | `regen documentation SOURCE_ROOT PREPARED_INPUT_ROOT NEW_ASSEMBLY_STAGE` | None: it installs a guide for a person |

Use the tool when the session offers it and either the server has a root or the bytes are small enough to supply exactly: at most 8 KiB of text a model retypes. Otherwise run the command by the path the workspace selects. Both return the same record. A file that will be bound as evidence is written by a command, never retyped by a model. Expect the command when the output exceeds 64 KiB or the record exceeds `max_result_bytes`.

Only `regen capabilities` has a tool: building writes trees of pages, which the server never does. Run the commands in a shell. A build prints one line per installed entry point, `Installed DIR/index.html`; a refusal prints `regen: CODE: MESSAGE` on standard error, and with `--json` the failure document on standard output, with an exit code from 2 to 8.

## Fail closed

- A command whose feature this build lacks refuses before reading a file (`site_unavailable`, `graph_unavailable`, exit 3). Report it as not built; never substitute another command.
- `--output` is replaced whole. Point it at a new or dedicated directory outside the sources; an overlap is refused (`input_output_overlap`).
- A tailored build (`--mode dev` or `quick`) says so on every page and is not a complete build: never verify, assemble or publish it.
- A refusal installs nothing and keeps the earlier output. Report its code and message; correct the source, never the generated page.
- If the source of `html-convert` or `xhtml` output is not yours, inspect the output as text or use an isolated browser profile without network access. Report which you did. Start a loopback listener for trusted pages (`preview`, `watch --http`, `docs-dev`, `inspect`) when a person is to look or a browser check needs it, and stop it when done; this is routine.
- A built page is not an approval. The owner approves what is published, in the conversation.

## Steps

1. **Ask the build.** `regen capabilities --select operations` (or `regen_capabilities` with that `select`). An operation this build lacks carries `available: false` and the feature it `requires`.
2. **Choose the shape** of what is asked: a starter project (`init`, then `run`), one document (`render`), a site in several languages (`site`), a diagram (`diagram`), a guide written in Markdown (`docs-dev` while writing, `documentation` to assemble). The inputs each needs: [references/builds.md](references/builds.md).
3. **Build** into a new directory. `regen init --kind site|report --output DIR` writes a complete project and refuses an existing one; `regen run --root DIR` builds it into the directory its `regen.project.json` names (`public`).
4. **Choose the capacity and mode** only where a build needs it: `--capacity bounded|large` (16 MiB of reports and 256 MiB of memory, or 64 MiB and 1 GiB) and `--mode full|dev|quick` on `run`, `preview`, `site`, `docs-dev` and `documentation`. `full` is the default and the only complete build.
5. **Read the result**: the installed entry point, and the report beside it (`regen-render.json`, `regen-site.json`, `regen-diagram.json`). With `--json` the full evaluation and installation observations print on standard output.
6. **Show a trusted page to a person.** `regen preview --root DIR` prints the loopback address of the built site or document and rebuilds on every save; a bad edit keeps the last good page. Enter stops it.
7. **Report** as [below](#report).

## Reading a refusal

- `usage` (exit 2): a missing, unknown or conflicting option; the message names it.
- `tera`, `render_resource` (exit 2): a template or a resource it names; `--source NAME=FILE` supplies a resource under its logical name.
- `original_format_validity` (exit 2): a data file that is not valid JSON; the provider line on standard error names its code (`json_syntax`, `duplicate_key`).
- `dependency_incomplete` (exit 4): a template prerequisite that was not declared.
- `limit_exceeded` (exit 5): the capacity; the message names the limit.
- `project_exists` (exit 2): `init` keeps an existing directory.
- Exit 8: the installation is old or uncertain; read `regen recover` in `docs/agents/installation.md` of the ReGen source before anything else.

## Report

- The command, the build (`regen --version`, features), and the directory with its entry point.
- Each refusal with its code, message and exit code; what was not built and why.
- Whether the build is complete (`full`) or tailored, and whether a person has looked at it.

Worked builds on the shipped examples: [examples/worked.md](examples/worked.md).

## Related skills

- `regen-convert`: converting and measuring the data a page is built from. https://github.com/CritX-AI/ReGen
- `regen-logo-studio`: the local logo Studio, a page assembled outside `regen`. https://github.com/CritX-AI/ReGen
