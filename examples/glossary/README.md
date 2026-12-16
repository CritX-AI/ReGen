<!-- SPDX-License-Identifier: Apache-2.0 -->
# Glossary example

Compare the definition of a term under `docs/case/` with its definition elsewhere in this three-page guide. Start the preview and enable term help under **Reading options**:

```sh
regen docs-dev --source-root examples/glossary --resource-root . --output /tmp/glossary-preview --session glossary
```

Compare automatic matches with explicit references and an explicit-only entry. The guide uses the `regen.glossary/1` file [`docs/glossary.json`](docs/glossary.json) to match plurals, abbreviations, protected phrases and exact identifiers such as `AoU-1`.

`docs/guide-pages.json` names the glossary and its page. For `regen documentation`, pass `--glossary docs/glossary.json --glossary-page p03-glossary`. See [Glossaries and term help](../../docs/agents/glossary.md) for the format, matching rules and component.
