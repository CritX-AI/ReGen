<!-- SPDX-License-Identifier: Apache-2.0 -->
# Run record examples

Compare `s.zip` (complete record) with `s-summary.json` (summary) to see what
each retention option keeps for the same inputs and outputs. Both use the 2.1
container for one frozen ReGen 2.0.0 JSON-to-TOML conversion. Neither is a 2.1
run; do not cite either as one.

From the ReGen source checkout, run `python3 -B scripts/run_fixture.py` to
regenerate both files from the six frozen payloads in
`scripts/fixtures/s-native.zip`, without running a conversion. Add `--check` to
compare both complete files instead of writing them.

To reproduce the pinned DEFLATE bytes, use Python linked to zlib-ng 2.3.3 in
zlib compatibility mode. Another encoder can produce different compressed
bytes for identical members.
