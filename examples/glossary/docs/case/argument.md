# Argue that it is safe to use

The assurance case argues that a packet can be relied on. Each element of the argument is a goal, a strategy, a context or a solution, drawn in GSN.

> Under `docs/case/` the word element means an element of an argument; elsewhere in this guide it means a part of a JSON file. The glossary states both senses and the pages where each applies.

The top goal holds only where every AoU holds. See the [glossary](../glossary.md#assumption-of-use) for the assumptions of use.

Select an element to read its statement; its terms are marked as in the text.

```regen-diagram
{"format": "regen.diagram/1", "id": "handoff-case", "title": "Handoff case", "description": "Why a recipient can rely on a packet.", "root": "case", "views": [{"id": "case", "title": "A packet can be relied on", "description": "The top goal, its strategy and the evidence for it.", "size": "fit", "layout": {"kind": "assurance_case"}, "nodes": [{"id": "G1", "label": "The packet can be relied on", "focal": true, "data": {"kind": "goal", "statement": "A recipient can rely on the packet for its stated use where every AoU holds.", "status": "in_progress"}}, {"id": "A1", "label": "Own trust roots", "data": {"kind": "assumption", "statement": "AoU-1 holds: the recipient examines the packet with trust roots of their own."}}, {"id": "S1", "label": "Argue over the manifest", "data": {"kind": "strategy", "statement": "Argument over each file the manifest names."}}, {"id": "G2", "label": "Every file is present", "data": {"kind": "goal", "statement": "Every element of the packet is present and unchanged, as AoU-2 requires.", "status": "supported"}}, {"id": "Sn1", "label": "Examination record", "data": {"kind": "solution", "statement": "The record of the examination of the packet.", "status": "supported", "evidence": {"path": "records/examination.json", "sha256": "5d2c6b0e8f4a7c1d3e9b2a6f0c8d4e1b7a3f9c2e6d0b8a4f1c7e3d9b5a2f6c0e", "kind": "test"}}}], "edges": [{"id": "g1-a1", "from": "G1", "to": "A1", "relation": "in_context_of"}, {"id": "g1-s1", "from": "G1", "to": "S1", "relation": "supported_by"}, {"id": "s1-g2", "from": "S1", "to": "G2", "relation": "supported_by"}, {"id": "g2-sn1", "from": "G2", "to": "Sn1", "relation": "supported_by"}]}]}
```
