# Hand over a packet

A packet is how one team hands its results to another: one manifest names every file by length and digest, and the recipient examines the whole before relying on any part. Packets travel as they are; nothing in them is rewritten on the way.

## Before you rely on it

Each packet comes with its assumptions of use. Check every AoU against your own setup:

- AoU-1: examine with trust roots you obtained yourself.
- AoU-2: every file the manifest names is present and unchanged.

An AoU that does not hold is a reason to stop. The [[critic|critic]] who reviewed the mission never saw your setup, and the [critic's verdict](term:critic) covers the contract, not your use of it.

## What the manifest names

| File | What it is |
| --- | --- |
| `packet.json` | The manifest: every element of the handoff by length and digest |
| `case.json` | The assurance case, in GSN |

The roots of a packet are where an examination starts. A JSON element is reviewed on its own; see [the argument](case/argument.md) for the other sense of element.

```sh
regen documentation --glossary docs/glossary.json --glossary-page p03-glossary ...
```
