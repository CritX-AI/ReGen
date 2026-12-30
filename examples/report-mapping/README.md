# Report inputs

Use `count.sarif` to trace a cppcheck finding back to `count.c`. See [Map cppcheck findings](../../docs/report-mapping.md#map-cppcheck-findings) for the source binding.

In ReGen 2.2, `regen map --format` selects [built-in offline readers](../../docs/report-mapping.md#built-in-coverage-compiler-test-event-and-sbom-readers) for LCOV, Cobertura, LLVM-cov, GCC JSON, Open Test Reporting and CycloneDX 1.6.

To reproduce the captured report, use cppcheck 2.18.0 and the `count.c` from revision `312d21d10a705fff36a258002ee330d2d256284e`. Run the command in a fresh directory:

```sh
cppcheck --std=c11 --enable=style --quiet --output-format=sarif --output-file=count.sarif count.c
```

Compare the result with the captured file's SHA-256: `c62c76f338b2d90bdfdaddd817dbb686fb737e209bc88782169dc5d45fc7766d`.

The other inputs illustrate different source-location conventions:

- `junit.xml` is a worked example with pytest-style zero-based lines (`fb4ade3`), not the transcript of a pytest run.
- `clippy.jsonl` contains Clippy's `needless_bool` diagnostic for `latch` with example paths (Rust 1.100.0, `d342f54`).
