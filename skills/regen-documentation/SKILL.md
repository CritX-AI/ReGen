---
name: regen-documentation
description: Builds and checks ReGen sites, reports and Markdown guides, previews edits and pairs the browser inspector with VSCodium for source navigation. Use for "build this site", "render a report", "preview the guide", "open this paragraph in the editor", "why did the build fail".
license: Apache-2.0
---

# ReGen documentation

Use `regen run` for a project. Use `regen preview` to edit a site or report and `regen docs-dev` for a live Markdown guide. For drawing or exchanging a diagram, use `regen-diagrams`.

## Interfaces

| Operation | Command | Tool |
| --- | --- | --- |
| Capabilities | `regen capabilities` | `regen_capabilities` |
| Init | `regen init --kind site --output DIR` | None: local files |
| Build a project | `regen run --root DIR` | None: local files |
| Render | `regen render --input DATA.json --template PAGE.html --output DIR` | None: local files |
| Site | `regen site --config SITE.json --output DIR` | None: local files |
| Prepare a private catalog | `regen editor-session --root DIR --report-root public --report regen-site.json --config site.json --json` | None: local files |
| Inspect a fixed guide | `regen inspect --root DIR --inventory FILE --layout regen-guide --session ID` | None: local service |
| Draw a graph | `regen graph --input FILE --output DIR` | None: local files |
| Watch | `regen watch --input DATA.json --template PAGE.html --output DIR` | None: local files |
| Preview | `regen preview --root DIR` | None: local service |
| Develop a Markdown guide | `regen docs-dev --source-root DIR --output NEW_DIR --session ID` | None: local service |
| Documentation | `regen documentation SOURCE_ROOT PREPARED_INPUT_ROOT NEW_ASSEMBLY_STAGE` | None: local files |

Use the tool when the session offers it and either the server has a root or the bytes are small enough to supply exactly: at most 8 KiB of text a model retypes. Otherwise run the command by the path the workspace selects. Both return the same record. A file that will be bound as evidence is written by a command, never retyped by a model. Expect the command when the output exceeds 64 KiB or the record exceeds `max_result_bytes`.

## Fail closed

Use trusted templates and explicit resources. Choose a dedicated output disjoint from the inputs. A missing feature (exit 3) needs a build with that feature. Report the first failing path, limit or link; distinguish a failed build from uncertain installation. A bad save can leave the last good preview visible. Stop any listener you started.

## Build and inspect

1. Check the [build inputs](references/builds.md). For a new site or report use `regen init --kind site --output my-site` or `regen init --kind report --output my-report`. For a Markdown guide, copy the [guide example](examples/worked.md) instead: `init` has no guide starter.
2. Run `regen run --root DIR`. Check the installed `index.html`, links, downloads and narrow layouts. For a guide, check `agents/all.txt` too. A guide's plain-text template has its own content; it is not an automatic copy of the HTML pages.
3. For an external theme, declare `libraries` in `regen.project/2` and bind it with `--library ui=PATH`. A guide can select `"shell":"ui"`. Compile Sass with `scss` before compaction and content addressing. Use `files` for exact copies. Set project `limits` or override one with `--limit KEY=VALUE`.
4. For a guide, edit the Markdown named by `docs/guide-pages.json`. Use `regen-include` for a declared fragment, `regen-diagram` for native JSON, `regen-mermaid` or `regen-plantuml` for portable text. Preview with `docs-dev` and a fresh output outside the sources.

## Open a source from the browser

Follow [source navigation](references/inspection.md) for a trusted local project. Install ReGen Source Navigation in VSCodium and ReGen Dev Inspector in Firefox or Chromium. A static site needs `--evidence complete` and `editor-session` with the original build bindings. A live guide needs `docs-dev --evidence complete` and a current `editor_session`. Ordinary `preview` does not pair. Have the user authorize the exact paths and origin. Ctrl+click selects content; Alt+click selects the template.

## Report

Give the entry path, generation and observed checks. Report incomplete links and missing source mappings. Serve only the public output or use the service's own URL. Keep `.regen/`, inspection catalogs and pairing credentials private.

## Related skills

- `regen-convert`: converting and measuring the data a page is built from. https://github.com/CritX-AI/ReGen
- `regen-diagrams`: diagrams, GSN, Mermaid and PlantUML, figure export and Diagram Studio. https://github.com/CritX-AI/ReGen
