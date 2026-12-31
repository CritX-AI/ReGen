<!-- SPDX-License-Identifier: Apache-2.0 -->
# Styling diagrams

To show blocked work across several columns of a board, color the cards by **state**. To show who owns the work, color them by **assignment**. Keep labels or symbols legible in grayscale.

## Set the appearance and colors

Choose an [appearance](#choose-an-appearance) for light or dark surfaces and a palette for what the colors mean. Start with **type** to [distinguish inputs, work and stored results](#read-the-colors), or [highlight blocked work](#highlight-blocked-work) with a rule that overrides the automatic colors.

### Read the colors

Match each symbol to the key below the drawing. Open **Text and settings** in the bottom bar, expand **Color key: type** and scroll through the entries to see which rule colored each box.

```regen-diagram
{
  "format": "regen.diagram/1",
  "id": "order-check",
  "interactive": true,
  "title": "Order checks",
  "description": "The symbols distinguish component roles even in a monochrome copy.",
  "root": "check",
  "views": [{
    "id": "check",
    "title": "Check an order",
    "description": "Apply the current rules and keep the result.",
    "size": "fit",
    "layout": {"kind":"architecture","direction":"down"},
    "nodes": [
      {"id":"rules","label":"Rule table","data":{"kind":"component","role":"input"}},
      {"id":"check","label":"Check order","description":"Compare the order with each rule in the supplied table."},
      {"id":"log","label":"Decision log","data":{"kind":"component","role":"store"}}
    ],
    "edges": [
      {"id":"read","from":"rules","to":"check"},
      {"id":"record","from":"check","to":"log"}
    ],
    "notes": ["The log records rejected orders as well as accepted ones."]
  }]
}
```

In `architecture`, `data_flow`, `high_level`, `tree` and `dependency_graph` views, set a component’s role in `data`, for example `{"kind":"component","role":"input"}`. When coloring by `type`, ReGen shows the short key if several roles appear and their colors stay consistent across boxes and selections.

| Role | Meaning | Guide color and outline |
| --- | --- | --- |
| Input (`input`) | A document or rule you supply | Oxide orange, solid |
| Work (`backend`, the default) | A processing step | Cobalt blue, solid |
| Stored (`store`) | A result you keep | Ice cyan, rounded |
| Outside (`external`) | A participant outside the system | Steel slate, dashed |
| Interface (`boundary`) | A point of contact, marked with a shield | Signal amber, dashed |
| Optional (`optional`) | A part you can omit, marked with four open corners | Gunmetal blue, dashed |

### Choose an appearance

Standalone HTML follows the system’s light or dark setting by default and uses the Triadic palette unless you supply one. To fix the appearance for a presentation, save this as `dark.json` beside the [order diagram](diagrams.md#write-a-diagram):

```json
{"format":"regen.diagram-config/1","theme":"critx-ai-2026","appearance":"dark","view":null}
```

```sh
regen diagram --input orders.json --config dark.json --output orders-dark
```

Open `orders-dark/index.html`. Change `appearance` to `light` for a light background or `system` to follow the reader’s settings. Keep `theme` at `critx-ai-2026`. A `palette` in `--config` replaces the diagram’s palette for that render.

To open a particular view, replace `null` with its ID. Otherwise HTML opens at `root`. Use `--view` only when you omit `--config`.

This guide uses its own palette unless the diagram supplies one. Compare light and dark under **Reading options**, **Appearance**.

## Highlight blocked work

With [ReGen installed](start.md), save the [Kanban example](../examples/diagrams/structured/kanban.json) as `kanban.json`. Save this configuration beside it as `review.json`. It assigns two base colors by state and reserves a third for blocked cards in any column.

```json
{
  "format": "regen.diagram-config/1",
  "theme": "critx-ai-2026",
  "appearance": "system",
  "view": null,
  "palette": {
    "format": "regen.diagram-palette/1",
    "id": "review",
    "title": "Review queue",
    "design": {
      "kind": "literal",
      "colors": ["#386FA4", "#23745C"]
    },
    "by": "state",
    "tint": 14,
    "swatches": [],
    "rules": [{
      "id": "blocked",
      "label": "Blocked work",
      "target": "node",
      "when": {"op":"eq", "field":"state", "value":"blocked"},
      "paint": {"kind":"color", "color":"#AB452B"}
    }],
    "manual": []
  }
}
```

Run this in the working directory. Use a dedicated output directory; ReGen replaces it on the next render.

```sh
regen diagram --input kanban.json --config review.json --output board
```

Open `board/index.html` offline. Under **Text and settings**, expand **Color key: state**. *Resolve policy fixture* uses the **Blocked work** rule. *Wait for translations* uses its `waiting` state even though both cards are in **Implementing**. Several states can share a color; read the state label for the exact value.

### Decide which rule wins

1. `by` assigns a color to each node and edge. For `state`, ReGen uses a card’s state, a state machine’s band, an assurance element’s status or the change derived from an architecture comparison. Elsewhere you can supply `metadata.state`. If it contradicts a typed state, correct the source; ReGen refuses the diagram.
2. The first matching entry in `rules` wins over the automatic color. Put narrower rules first.
3. A `manual` override for the element ID wins over rules. A view-specific override beats one for all views. Within the same scope, `node` or `edge` beats `both`. Check `palette.compiler.unmatched_manual` in `board/regen-diagram.json` for targets that no longer exist.

## Color by structure or selection

To show structure, set `by` to `cluster` for groups, `layer` for stages or `relation` for connections. Explicit cluster and layer metadata take priority over groups and stages. Without either, ReGen uses connected components and graph ranks. See the [mapping example](../examples/diagrams/palette-mappings.json) for rules and overrides.

Set `by` to `selection` to highlight one element or `vicinity` to color by distance along connections in either direction. For an arrow, distance starts at both ends. Click, tap or press Enter to select. Escape closes an open menu before clearing the selection. Neither action edits the source.

## Reuse a palette

To reuse `review.json` with another diagram, set `view` to `null` and pass the file to `--config`. Each diagram then opens at its own root.

For this guide’s colors, replace the `palette` object in your configuration with the contents of [diagram-palette.json](../examples/documentation/diagram-palette.json).

To use the guide’s diagram controls and surfaces on your site, [bind the reader library](agents/component-libraries.md#select-components) as `regen-docs` and add `"use_components": ["regen-docs/diagram-cobalt-oxide"]` to the site configuration. Load the library stylesheets after `regen-viewport.css` and `regen-diagram.css`, then set `data-diagram-style="cobalt-oxide"` on `<html>` or a container around the diagrams. The diagram component and `regen-docs/reader` both require `regen-docs/terminess`, which supplies Terminess Nerd Font Mono.

## Print or export a view

[SVG and PNG](diagrams.md#export-a-vector-image-or-bitmap) have a transparent background by default. Choose `appearance` to match the surface behind the image: `light` or `system` for a light page, `dark` for a dark slide. Boxes and label masks keep their fills.

To keep the same contrast on any page, save this as `paper.json` and export with `--config`:

```json
{"format":"regen.diagram-config/1","theme":"critx-ai-2026","appearance":"dark","background":"paper"}
```

```sh
regen diagram --input kanban.json --config paper.json --to svg --output dark-board
```

This gives the drawing an opaque dark background. Omit `background` or set it to `transparent` to let the page show through again.

Browser printing uses light colors and includes every drawing and its records. If every view is an [assurance case](assurance-cases.md#argue-a-case), it prints the full outline instead. Use the view’s `notes` array for up to eight short explanations, like the note below **Check an order**. Keep essential distinctions on the drawing itself for a paper.

```sh
regen diagram --input kanban.json --config review.json --to tikz --output paper-board
```

[TikZ and CeTZ](diagrams.md#use-a-figure-in-a-paper) use the light palette and widest arrangement. A configured `view` exports just that view; `null` exports each view separately. For [source exchange](diagrams.md#exchange-diagrams), omit `--config`. Keep the native JSON and any separate configuration to reproduce the styling.
