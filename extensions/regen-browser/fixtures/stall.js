// SPDX-License-Identifier: Apache-2.0
// Deliberately non-cooperating BROWSER-only failure fixture. Parent execution
// requires the ordinary native process-tree/time/CPU controls. Never Node eval.
for (;;) { /* Native cancellation/readiness deadline must end this browser. */ }
