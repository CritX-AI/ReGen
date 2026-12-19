# Curated use cases

Choose a group that exercises the selected reader, writer or consumer. Keep each group’s actual intermediate products.

## Exercise curated real use cases first

Read `examples/transformations/README.md`, `cases.json` and `run.py`. Use an already built, explicitly selected binary. From the source root, with `$REGEN` an absolute binary path and `$SCRATCH` an existing disposable parent outside `examples/`:

```sh
python3 examples/transformations/run.py --binary "$REGEN" \
  --work-dir "$SCRATCH" --group core --group formats
```

Select only applicable groups (all features below ship in the 2.1.1 default build): `core` covers JSON operations and actual collect → order → index → resolve chains; `formats` exercises YAML, TOML, and JSON Lines; `csv`, `xml`, and `html-convert` cover their respective formats; `sysml-json` exercises API element arrays; `requirements-projects` runs the four projects with `reqif`, `rst`, and `sysml`; `measure` and `candidate` run `regen measure`; `candidate-mcp` repeats one measurement through `regen mcp`; `site` exercises site composition; `graph` exercises `regen graph` using `--graph-input` from the public `graph_consumer` producer. Do not substitute expected files for intermediates. The runner creates a fresh child, retains logs/outputs, enforces a 30-second per-invocation deadline without retries, protects original/intermediate bytes and checks exact rejection exit/diagnostic with no installed output. Its bytes, structured-JSON, fragment and source-copy checks have different strengths; HTML fragments are not browser verification. Extend with a small independently worked example, not an exhaustive qualification campaign.
