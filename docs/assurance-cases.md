<!-- SPDX-License-Identifier: Apache-2.0 -->
# Building assurance cases

An assurance case decomposes a technical claim into subgoals, assumptions, and cited evidence so a reviewer can inspect what holds and what remains open. In the worked bilingual-guide example below, verifying that readers can switch languages mid-task requires more than listing translations in the site configuration; it also requires following the language links and comparing the instructions across editions.

Use Goal Structuring Notation (GSN) to show which part of the claim each record supports and where a reviewer can challenge the reasoning. Start with `regen diagram` for an argument you draw yourself. Use [`regen gsn`](#follow-a-claim-into-another-case) when the argument spans separately maintained case files.

## Argue a case

From the root of a ReGen checkout, use the [default CLI](start.md) to render the [bilingual guide argument](../examples/diagrams/graph/assurance-case.json). Reserve a separate directory for each output; ReGen replaces it on the next successful build.

```sh
regen diagram --input examples/diagrams/graph/assurance-case.json --output guide-case
```

Open `guide-case/index.html` offline. A native `regen.diagram/1` with `layout.kind` set to `assurance_case` in every view opens in **Outline**. Expand `G1` and its strategy `S1`, or choose **Open all** in the first row.

Both route claims lead to the same solution, `Sn1`. The second reference links back to the first. Choose **Diagram** to see where the two arrows meet. One configuration supports both claims; citing it twice would not give two independent observations.

### State what would count as support

Write the goal as a statement a reviewer could dispute. Put the short name in `label` and the full claim in `data.statement`. Name the edition, operating conditions or population in a context. State an assumption explicitly when the argument relies on something you have not checked.

In the [original diagram](diagram-layouts.md#assurance-case), `G1` names the reader’s task. `S1` proposes checking routes and comparing instructions. Suppose every subgoal held. Would they establish `G1` together? If that inference needs an explanation, attach a justification to the strategy.

Read `supported_by` from the claim to its support, following the arrows downward even when siblings wrap. Use `in_context_of` to attach context, assumptions and justifications to the goal or strategy they qualify. A hollow diamond marks undeveloped work: `G4` still needs the comparison. Remove `undeveloped: true` when you add support, not when you schedule the review.

### Cite what you inspected

Open the [`pages` array](../examples/site/site.json) and pair entries by `translation_id` and `language`. Both `home` and `edit` occur once in `de` and once in `en`. These four entries support `G2` and `G3`. Compare translation IDs rather than slugs: the German editing page uses `bearbeiten`.

Give each solution a statement of the finding, the artifact’s relative path, its kind and the SHA-256 of the exact bytes you inspected. In a native diagram use 64 lowercase hexadecimal digits. If the file changes, revisit **both** claims before updating the citation.

For `G4`, compare the [German](../examples/site/de/edit.json) and [English](../examples/site/en/edit.json) instructions. The files to edit differ by language; the build command and warning about replacing output should agree. Record the revisions, comparison criteria, exceptions and reviewer’s result. A comparison of the editing pages alone still leaves the home pages open.

## Record a defeater

A defeater is a reason to doubt a claim or the inference behind it. Here the page pairs and instructions could all be correct while a language link takes the reader to the wrong page. Challenge the strategy `S1`: it omits the check that readers reach the corresponding page.

Save a copy of the original diagram as `review-case.json` at the checkout root. Append this goal to `views[0].nodes`:

```json
{
  "id": "G5", "label": "Wrong destination",
  "data": {
    "kind": "goal", "status": "unknown",
    "statement": "A language link could lead to the home page instead of the corresponding editing guide."
  }
}
```

Append the challenge to `views[0].edges`:

```json
{"id": "G5-S1", "from": "G5", "to": "S1", "relation": "challenges"}
```

Render the revised argument and [build the site](site.md#add-a-language) it describes:

```sh
regen diagram --input review-case.json --output reviewed-case
regen site --config examples/site/site.json --output bilingual-site
```

In `reviewed-case/index.html`, open **Case key** and choose **Open challenge**. Compare your result with [G5](#doc-diagram-1-view-case-node-G5) below. The flag marks the objection and the exclamation mark identifies its target. Select the same key entry again to clear the highlight.

```regen-diagram
{
  "format": "regen.diagram/1",
  "id": "small-case",
  "title": "A guide in two languages",
  "description": "Which claim still needs a review of the text? Which check is missing from the strategy?",
  "root": "case",
  "views": [{
    "id": "case",
    "title": "Translation coverage",
    "description": "Two claims share one record. The challenge concerns the argument that uses them.",
    "size": "fit",
    "layout": {"kind": "assurance_case"},
    "nodes": [
      {"id": "G1", "label": "Equivalent guides", "data": {"kind": "goal", "statement": "Readers can follow the same guide in either language.", "status": "in_progress"}},
      {"id": "C1", "label": "Two languages", "data": {"kind": "context", "statement": "The example site has German and English editions."}},
      {"id": "S1", "label": "Routes and text", "data": {"kind": "strategy", "statement": "Check the routes for each page and compare the instructions."}},
      {"id": "G2", "label": "Home pages", "data": {"kind": "goal", "statement": "Both languages declare a page with translation ID home.", "status": "supported"}},
      {"id": "G3", "label": "Editing guides", "data": {"kind": "goal", "statement": "Both languages declare a page with translation ID edit.", "status": "supported"}},
      {"id": "G4", "label": "Matching text", "data": {"kind": "goal", "statement": "Both editions give the same instructions.", "undeveloped": true, "status": "planned"}},
      {"id": "Sn1", "label": "Site configuration", "data": {"kind": "solution", "statement": "The pages array lists home and edit for both de and en.", "status": "supported",
        "evidence": {"path": "examples/site/site.json", "sha256": "03983d788e76ae3a1491114d822ae4ebd26187f1bc457e7af67a1433b5de3d2b", "kind": "configuration"}}},
      {"id": "G5", "label": "Wrong destination", "data": {"kind": "goal", "status": "unknown", "statement": "A language link could lead to the home page instead of the corresponding editing guide."}}
    ],
    "edges": [
      {"id": "G1-C1", "from": "G1", "to": "C1", "relation": "in_context_of"},
      {"id": "G1-S1", "from": "G1", "to": "S1", "relation": "supported_by"},
      {"id": "S1-G2", "from": "S1", "to": "G2", "relation": "supported_by"},
      {"id": "S1-G3", "from": "S1", "to": "G3", "relation": "supported_by"},
      {"id": "S1-G4", "from": "S1", "to": "G4", "relation": "supported_by"},
      {"id": "G2-Sn1", "from": "G2", "to": "Sn1", "relation": "supported_by"},
      {"id": "G3-Sn1", "from": "G3", "to": "Sn1", "relation": "supported_by"},
      {"id": "G5-S1", "from": "G5", "to": "S1", "relation": "challenges"}
    ],
    "notes": ["[examples/site/site.json](../assets/source/examples/site/site.json)"]
  }]
}
```

### Test the challenged inference

Open `bilingual-site/bearbeiten/index.html`. Switch to English and check for `en/edit/index.html`, then switch back. Repeat from the home pages. Record the starting page, expected destination and actual destination for each switch. Keep a failing link as counterevidence.

Add a goal for preserving the current page, cite the navigation results and revise the strategy to cover that check. Even if every link works, `G4` still needs the comparison of the instructions.

Challenge a disputed statement at its node, a single inference at its edge ID, or a joint inference at the strategy that combines the goals ([GSN Community Standard v3](https://scsc.uk/scsc-141c), sections 2:2 and 1:6.3.12). An open challenge does not by itself defeat its target. Record which objection prevailed and why. Use `defeated: true` on the element or relation the review rejected; a cross marks it in the drawing.

### Share a reviewable view

A native assurance view holds at most 12 elements and 16 relations, with six support levels and six elements per level including context. Give a module or away goal a [child view](diagrams.md#add-a-detail-view) for a larger branch. A diagram consisting entirely of assurance cases allows 256 views and a child depth of 32. [Other size limits](agents/diagrams.md#budgets) can bind first.

In a standalone diagram, [Sn1](#doc-diagram-1-view-case-node-Sn1) shows a citation without opening or bundling the file. In this guide, a [source-link note](agents/diagrams.md#assurance-case) links the retained copy and the guide build checks its digest. The note takes one of the view’s eight slots. [Printing](diagram-styling.md#print-or-export-a-view) gives the full outline; use a [figure export](diagrams.md#export-a-vector-image-or-bitmap) for the drawing.

## Follow a claim into another case

A [temperature log](../examples/diagrams/gsn/system.json) relies on a [sensor](../examples/diagrams/gsn/sensor.json). The log treats a premise as supported, but the sensor case marks it challenged. Follow the reference to see which inference the reviewer disputes.

Both cases call their first goal `G1`. The log’s away goal `AG1` names module `sensor` and goal `G1`. The [case set](../examples/diagrams/gsn/set.json) selects `system` as the root and binds both originals by byte length and SHA-256.

```sh
regen gsn --input examples/diagrams/gsn/set.json \
  --source system/case.json=examples/diagrams/gsn/system.json \
  --source sensor/case.json=examples/diagrams/gsn/sensor.json \
  --output temperature
```

Each `--source` pairs a logical key on the left with the file you choose on the right. ReGen checks the exact `critx.assurance-case/2` files against the `critx.assurance-set/1` descriptor.

- For `gsn_binding`, supply the original the set names. Even reformatting a case changes its bytes. For an intentional revision, review the change and bind the new original in a new set.
- For `dependency_incomplete`, supply the missing binding with the corresponding `--source`.

A [linked set](agents/diagrams.md#linked-case-input) can contain up to 32 cases, each reachable from the root without a cycle. Keep each JSON input within 1 MiB and the original cases together within 16 MiB. If the combined map exceeds its layout limits, split the argument into smaller connected sets.

### Locate the disputed sensor claim

Open `temperature/index.html` offline. The heavy line in **Map** joins `system:AG1` to `sensor:G1`. Follow it into the sensor case:

1. Choose the `sensor` heading in or above the map to isolate the case. With the keyboard, Tab to it and press Enter or Space. **Locate a case** selects without isolating. Search and **Case key** apply to the isolated case.
2. Find `sensor:G3` by ID or statement and press Enter. **Locate** centers it at reading size. Drag to pan and use the wheel or pinch to zoom. Tab to the selection, move with the arrows and press Enter to inspect.
3. Choose **Inspect** for the focused diagram. The dashed arrow from `sensor:G3` ends on `sensor:L1`, the inference from a calibration plan to measurement accuracy. Would opening the door before the next sample matter under the closed-cabinet condition in `system:C1`?
4. In **Outline**, expand `system:AG1` to read `sensor:G1`. In **Diagram**, open the away goal’s child view and choose **Up to system / G1** to return. Follow claim point `CP1` on `sensor:Sn1` to `sensor:G2`: the comparison with the reference instrument is marked `not_run`.
5. Return to **Map**. Follow child headings to drill down. **Up** restores the calling case, selection, position and zoom, even for a shared child. Browser Back restores your previous view. **Back to the opening view** clears the search and fits the entire map.

To share the objection directly, open `temperature/index.html#argument-map-node-sensor:G3`. Without JavaScript, the map links to records below the outline.

## Check the open work

Open `temperature/trace.json`. In each case’s `mapping`, match the case ID and local ID together. Follow `cross_references` from `system`’s `AG1` to `sensor:G1`. Use `gaps` to separate three review tasks:

| Entry | What to check |
| --- | --- |
| `resolve_challenge` | In the sensor’s `links`, `L2` points back to `/links/1` in the original. Examine the objection to the inference from a calibration plan to measurement accuracy |
| `check_target_support` | Decide whether `sensor:G1` establishes the premise that `system:AG1` relies on |
| `check_cited_bytes` | Inspect the original evidence. The diagram cites `sensor/plan.txt` because `plan.txt` resolves relative to the logical key `sensor/case.json` |

The command does not read the plan, run the comparison or infer a new status for the parent.

The [trace](agents/diagrams.md#case-trace) reports `evidence: "not_checked"` and `completeness: "not_assessed"`. Zero omitted elements means the drawing accounts for the supplied argument; a reviewer still checks the cited bytes, evaluates evidence adequacy, and resolves remaining defeaters ([evidence boundaries](agents/evidence.md)).

Keep the set and originals for revision. `temperature/diagram-data.json` contains the focused views, not the combined map. For a worked argument with a shared solution and digest-bound test sources, [read ReGen’s assurance case](qualification.md#read-the-assurance-case).
