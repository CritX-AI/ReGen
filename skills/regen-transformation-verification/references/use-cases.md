# Curated use cases

Choose a group that exercises the selected reader, writer or consumer. Keep each group’s actual intermediate products.

## Exercise curated real use cases first

Read `examples/transformations/README.md`, `cases.json` and `run.py`. Use an already built, explicitly selected binary. From the source root, with `$REGEN` an absolute binary path and `$SCRATCH` an existing disposable parent outside `examples/`:

```sh
python3 examples/transformations/run.py --binary "$REGEN" \
  --work-dir "$SCRATCH" --group core --group formats
```

Select only applicable groups: default/core covers JSON operations and actual collect → order → index → resolve chains; `formats` needs YAML, TOML and JSON Lines; `csv`, `xml` and `html-convert` need the same-named features; `sysml-json` needs the `sysml-json` feature; `requirements-projects` runs the four projects with `reqif,rst,sysml`; `measure` and `candidate` run `regen measure`; `candidate-mcp` repeats one measurement through `regen mcp` (feature `mcp`, in the default build); `site` needs site composition; `graph` needs the non-default `graph` feature and the documented `--graph-input` from the public `graph_consumer` producer. Do not substitute expected files for intermediates. The runner creates a fresh child, retains logs/outputs, enforces a 30-second per-invocation deadline without retries, protects original/intermediate bytes and checks exact rejection exit/diagnostic with no installed output. Its bytes, structured-JSON, fragment and source-copy checks have different strengths; HTML fragments are not browser verification. Extend with a small independently worked example, not an exhaustive qualification campaign.
