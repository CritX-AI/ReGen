<!-- SPDX-License-Identifier: Apache-2.0 -->
# Intermediate representations and transformations

A CSV export lists a requirement before its parent. To write a JSON array, ReGen can copy the parent’s ID as text. To check that the parent exists, it needs information from later rows.

Both conversions start with CSV and end with JSON. What changes is the intermediate representation (IR): the data a reader passes to the next operation.

## Compare two conversions of the same table

Save this as `readings.csv`:

```csv
Key,Body,Parent
TEMP.1,Read the sensor.,TEMP.2
TEMP.2,Keep sampling.,
```

Save the column roles as `mapping.json`. Here `existing` requires a row for each named parent.

```json
{
  "format": "regen.records-mapping/2",
  "sets": [{
    "records": "", "type": "req", "id": "Key", "text": "Body",
    "links": {
      "Parent": {"type": "parent", "direction": "outgoing", "endpoints": "existing"}
    }
  }]
}
```

Using the default build (which includes `csv` and `rst`) and two dedicated output directories, run both conversions; each successful command replaces its directory:

```sh
regen convert --from csv --to json --input readings.csv --output rows --evidence none
regen convert --from csv --to json --input readings.csv --output model --evidence none \
  --conversion csv-table-to-requirements --mapping mapping.json
```

In `rows/result.json`, the first object has `"Parent":"TEMP.2"`. In `model/result.json`, the link has the address `/links/parent/TEMP.1/TEMP.2`.

Remove the last row and repeat both commands. The array still carries the string. The [table mapper](../crates/regen-formats/src/requirements/convert/records/table.rs) refuses the missing endpoint with `records_identifier`; the previous model stays in place. Restore the row or correct the reference.

## Read the route before sizing the job

Run `regen capabilities --select conversions --select chains`. In `conversions[]`, match `mode`, `from` and `to` together. [`Route::select`](../crates/regen-formats/src/route.rs) selects the working model; `Route::plain` identifies how a direct file conversion runs without evidence.

| Mode | `representation.model` | `representation.plain` |
| --- | --- | --- |
| `csv-to-json-checked` | `records` | `record-stream` |
| `csv-table-to-requirements` | `requirements-view` | `buffered` |

The [CSV reader](../crates/regen-formats/src/csv/stream.rs) reuses buffers for the header, current record and an input chunk. Its peak depends on record width, not row count. The [file command](../crates/regen-cli/src/format_cli/plain.rs) streams the array into a private stage. Each JSON object repeats the column names as keys, so longer names increase output size and write time. A malformed last row prevents installation of the entire array.

The table mapper retains the rows, collects pending links and indexes the items by ID. Budget for those structures alongside the input and the output under construction. If you split the table into separate files, the mapper cannot resolve `TEMP.2` when it reads the first file alone.

A third path, `sql-sort`, lets the [dump codec](../crates/regen-formats/src/sql.rs) sort rows before writing. The file command can spill sorted runs to disk and merge them. For [SQL dumps](formats.md#sql-dumps), budget for the extra reads and writes and [size the scratch space](formats.md#allow-scratch-space-for-sorting) separately from the rows.

## Share a model when the operations agree

ReqIF, Sphinx-Needs and SysML readers share a Rust type, [`requirements::view::View`](../crates/regen-formats/src/requirements/view.rs). A [transformation](../crates/regen-formats/src/requirements/convert.rs) can rename a link type or map an item to a verification case using the same IDs and document outlines, regardless of the source syntax. `Spanned<T>` associates a value with its original byte range when known. A derived value need not have one.

A shared model still needs rules for each target. The view keeps format-specific data such as a ReqIF header, which a SysML writer cannot reproduce. [Choose whether to exclude it](requirements.md#choose-what-may-be-dropped) or keep the source and stop.

[Diagram exchange](diagrams.md#exchange-diagrams) needs a different model. Two transitions can have the same endpoints and different labels. A set of endpoint pairs would collapse them. A [`Book`](../crates/regen-render/src/diagram/model.rs) keeps the edges of each view in order, so a text writer can use them without computing drawing coordinates.

## Keep a direct path when it suffices

For JSON to TOML, [`json::Document`](../crates/regen-formats/src/json.rs) borrows number tokens from the input. [`toml::from_json_checked`](../crates/regen-formats/src/toml.rs) checks an integer against the signed 64-bit range and writes its digits directly. Routing `9007199254740993` through a binary64 value would round it. Dropping `null` would make `{"x":null}` indistinguishable from `{}`; the writer refuses it with `json_toml_null` at the value.

The presence of a tree and the lifetime of the buffers are separate decisions. JSON normalization writes from parser events without allocating a document tree. The file path is still `buffered`: the input and output buffers coexist.

The interface matters too. Calling [`convert_plain`](../crates/regen-formats/src/provider.rs) on CSV returns a complete byte vector even when the file command could stream the rows. Use `StreamingConversion` for a supported record route when embedding a reader and writer.

## Connect adapters through an encoded format

A [conversion chain](convert.md#convert-through-an-intermediate-format) passes actual encoded bytes between steps. JSON Lines through JSON to YAML uses an array. SysML through JSON to YAML uses a requirements view. Both produce valid YAML, but only the second carries the structure the SysML writer expects.

[`Chain::convert`](../crates/regen-formats/src/route/chain.rs) holds the current input while building the next output, then drops the old buffer and retains its length and digest. Each step costs another read and write of the representation in memory. All products count toward the output budget, even though ReGen installs only the last.

`--via auto` selects an advertised chain from `chains[]`; a refusal stops the chain. Use [a separate trace](convert.md#trace-a-chain) to inspect the steps.

## Measure the path you use

For the restored table, compare the [counts](metrics.md) with the two rows you expect:

```sh
regen measure --from csv --to json --input readings.csv --output measured --time 3
```

`regen-timing.json` times repeated evaluations, not the plain file command or its installation. Measurement accounts for elements even with `--evidence none`. For end-to-end time and peak resident memory, run the intended command with representative row widths, links and evidence settings. Compare the [file-backed measurements](agents/workload-size.md#file-backed-conversion-measurements) only with like workloads.

When [adding an adapter](adapters.md#choose-the-boundary), test two inputs that differ in one required observation. If the reader erases that difference, [revise the representation or restrict the profile](agents/adapters.md#choose-an-intermediate-representation) before optimizing the writer.
