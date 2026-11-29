<!-- SPDX-License-Identifier: Apache-2.0 -->
# Glossary example

A three-page guide with a `regen.glossary/1` glossary: a home page, a page under `docs/case/` where one word has another sense, and the glossary page generated from [`docs/glossary.json`](docs/glossary.json) after its authored introduction. It shows recognised terms with plurals and abbreviations, assumptions of use numbered as exact identifiers (`AoU-1`), a protected phrase, page contexts, explicit references and an explicit-only entry.

Preview it, with term help selectable under **Reading options**:

```sh
regen docs-dev --source-root examples/glossary --output /tmp/glossary-preview --session glossary
```

`docs/guide-pages.json` names the glossary and its page; `regen documentation` takes the same as `--glossary docs/glossary.json --glossary-page p03-glossary`. The format, the matching rules and the component: [Glossaries and term help](../../docs/agents/glossary.md).
