<!-- SPDX-License-Identifier: Apache-2.0 -->
| ID | Assumption | How to check it |
| --- | --- | --- |
| RG-AoU-1 | The receiving application interprets the file as intended. | Import the result there and compare the values and behavior you need. |
| RG-AoU-2 | You trust the content you open or publish. | Review authored markup, link destinations, templates and copied assets for the intended audience. |
| RG-AoU-3 | You control the host and have exclusive use of the working roots during the build. | Keep other writers out of the sources, output and its parent until installation or [recovery](agents/installation.md#recover-actions) finishes. |
| RG-AoU-4 | You select the rules and code that run. | Check profiles, mappings, loss rules, templates and registered [providers](agents/adapters.md). Input data cannot authorize execution. |
| RG-AoU-5 | For [incremental evaluation](agents/operations.md#incremental-evaluation), the host declares everything a reusable compiled provider reads. | Include environment and toolchain dependencies. Disable reuse if the declaration is incomplete. |
| RG-AoU-6 | The fixtures represent the inputs covered by the claim. | Compare the tested formats, shapes and boundaries with your own. Test any gap before extending the claim. |
