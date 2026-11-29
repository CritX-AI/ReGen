# Import a specification

Turn a Markdown table into requirements you can match by ID, with a statement and an acceptance condition for each one.

```regen-showcase
{"producer":"specification-import","layout":"stack"}
```

Open **Import** to read the fields under each ID and see which ones the writer left blank. Identifiers take the form `REQ-AREA-1`; `V1` and `V2` are strength levels declared by the specification, not grades the import assigns.

```sh
regen requirement-set --root examples/specification --input entries.md --format markdown > import.json
jq -r '.undeclared | to_entries[] | "\(.key): \(.value | join(", "))"' import.json
```

```text
REQ-SET-2: targets
REQ-SET-3: domain, targets
```

Fill the empty cells in the [specification](../examples/specification/entries.md) to declare scope. Separate target IDs with commas. To save the requirement set instead of the import report, use `--emit set`.

## Next

[Convert and check requirements](requirements.md): take a supplier’s export into a document and a model.

For native-format imports, inherited scope and source bindings, see [the import contract](agents/formats.md#importing-a-requirement-set).
