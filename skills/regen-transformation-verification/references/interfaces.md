# Additional commands and tools

| Operation | Command | Tool |
| --- | --- | --- |
| Convert | `regen convert --from FORMAT --to FORMAT --input FILE --output DIR` | `regen_convert` |
| Roundtrip | `regen roundtrip --from json --via toml --input FILE --output DIR` | None: local files |
| Verify-inventory | `regen verify-inventory --root DIR --inventory FILE --source ID=FILE` | None: local files |
| Evidence | `regen evidence unpack DIR/regen-evidence.zip --output DIR` | None: local files |
| Executable-assure | `regen executable-assure --root DIR --plan FILE --request ID --registration ADAPTER=FILE --adapter-descriptor ADAPTER=FILE --source ID=FILE` | None: local files |
| Watch | `regen watch --input DATA.json --template PAGE.html --output DIR --http 127.0.0.1:3000` | None: local service |
| Run the curated use cases | `python3 examples/transformations/run.py --binary REGEN --work-dir DIR --group core` | None: local files |
| Fetch the pinned upstream suites | `python3 scripts/materialize_upstream.py` | None: requires network access |
| Run the pinned upstream suites | `python3 scripts/native_ci.py conformance --target TARGET --output DIR` | None: local files |

## Inspect delivered products

1. For direct conversion, distinguish the product from `regen-summary.json` and `regen-evidence.zip`. For `convert --via` use `--evidence none`; compare each layer digest and ordered mode from `--json`. A separate `trace --steps` examines a separate run. For a supplied candidate, `measure` compares addresses without executing it.
2. For a set, pin `population.manifest_sha256` with `--expect-population` after freezing the inputs and references. Check expected outcomes separately: a set can contain refusals or held cases even on exit 0; missing cases, measurement failures, or violated `expect` predicates still install the records and exit 4 (`isError: true` in MCP).
3. For `roundtrip`, name the relation. To check a TOML-derived JSON projection, use `--from toml --via json --relation toml-values` and compare the installed `forward.json` to your expected projection. The relation checks exact TOML types, number spellings and order, not source bytes or adapter invertibility. With `--preformat native`, the reconstruction is checked against **formatted** input; compare against the original separately if that is the claim.
