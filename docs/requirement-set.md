# Import a specification

Import a Markdown table to find requirements with missing scope. Give each row an ID, a requirement and an acceptance condition. Keep the ID stable so you can compare the same requirement across revisions.

```regen-showcase
{"producer":"specification-import","layout":"stack"}
```

Open **Import** to read the fields under each ID. Identifiers take the form `REQ-AREA-1`. The specification declares the strength levels `V1` and `V2`; the import does not assign grades.

## Check the undeclared scope

From a ReGen checkout, import the [specification](../examples/specification/entries.md) and list the fields missing under each ID:

```sh
regen requirement-set --root examples/specification --input entries.md --format markdown > import.json
jq -r '.undeclared | to_entries[] | "\(.key): \(.value | join(", "))"' import.json
```

```text
REQ-SET-2: targets
REQ-SET-3: domain, targets
```

`REQ-SET-2` lacks targets. `REQ-SET-3` lacks both a domain and targets. Fill the empty cells in `entries.md`, separating target IDs with commas. Keep `import.json` and redirect the next import to a different file to compare revisions by ID.

To save the requirement set instead of the import report, use `--emit set`. See the [import contract](agents/formats.md#importing-a-requirement-set) for native formats, inherited scope and source bindings.
