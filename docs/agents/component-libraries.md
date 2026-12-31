<!-- SPDX-License-Identifier: Apache-2.0 -->
# Share templates, styles and interactive models

Share a navigation template or theme across sites by binding a component library to a project alias. Declare a directory under the project root, or leave a slot for a library you keep elsewhere:

```json
{
  "format": "regen.project/2", "kind": "site",
  "config": "site.json", "input": null, "template": null,
  "libraries": {"ui": null}, "resources": {}, "output": "out",
  "limits": {"max_resources": 8192}
}
```

From the directory that contains `notes`, run `regen run --root notes --library ui=../my-theme`. The `null` slot lets you choose an external directory for each build. The same options work with `regen preview`.

| Binding | Where ReGen looks |
| --- | --- |
| `--library ui=../my-theme` | Relative to the working directory. An explicit `--library` takes precedence over `--libraries-root themes`. |
| `--libraries-root themes` | In `themes/ui` for the external slot named `ui`. |
| `"ui":"themes/default"` in the project | Relative to `--root`. ReGen rejects absolute paths, `..` and links in tracked paths. |

## Generate inputs in project order

With ReGen 2.1.1, add `steps` to a `regen.project/2` site or guide and build with `regen run`. Each step reads project files or an earlier step’s output. ReGen holds the generated files in memory until the build ends. They cannot overwrite source files or occupy the installation directory. The project keeps the same behavior when you omit `steps`.

A `gsn` step reads an assurance set and maps each declared source key to the case file that supplies its bytes. It produces the same diagram JSON as the `diagram-data.json` product of `regen gsn`. A `diagram` step renders one view as SVG. Supply `view` for a book with several views. Steps use the `site` and `diagram` features and share the input budget. A project can declare up to 32 steps and each assurance set can bind up to 32 sources.

For example, these project fields generate a book from the [sample set](../../examples/diagrams/gsn/set.json), then render the sensor view.

```json
{
  "steps": [
    {
      "kind": "gsn",
      "input": "examples/diagrams/gsn/set.json",
      "sources": {
        "sensor/case.json": "examples/diagrams/gsn/sensor.json",
        "system/case.json": "examples/diagrams/gsn/system.json"
      },
      "output": "stage/book.json"
    },
    {
      "kind": "diagram", "input": "stage/book.json",
      "view": "sensor-v1", "output": "stage/sensor.svg"
    }
  ]
}
```

A guide can use `stage/book.json` as include data or link to `stage/sensor.svg` from Markdown using a path relative to the page source. In a site project, map a resource name to `stage/sensor.svg` and use that resource in the site’s assets.

## Select components

Put `library.json` at the library root. The [manifest schema](../../crates/regen-render/contracts/component-library.schema.json) lists the accepted fields. Use an SPDX license expression, a semantic version and portable paths relative to this directory.

```json
{
  "format":"regen.component-library/1", "id":"field", "version":"1.0.0",
  "license":"MIT", "notices":["NOTICE.txt"], "scss_load_paths":["styles"],
  "shell":{"page_template":"layout/page.html", "default_components":["theme"]},
  "components":{
    "theme":{"stylesheets":["styles/base.scss"]},
    "layout":{
      "requires":["theme"], "templates":{"page.html":"templates/page.html"},
      "scripts":[{"path":"menu.mjs","kind":"module"}],
      "assets":[{"source":"mark.svg","destination":"brand/mark.svg"}]
    }
  }
}
```

Use `ui/page.html` as a site page template, or import, extend or include a named export in Tera. In this example, choosing the `layout` component also selects `theme` through `requires`. ReGen follows static template references and sibling dependencies. A cycle or duplicate template name stops the build.

To select a component without referencing a template, add `"use_components":["ui/theme"]` to the site configuration or guide selection. A document project can import templates without installing web assets.

### Use a library shell and its assets

For a guide, set `"shell":"ui"` in the project. The shell replaces the built-in page and receives `page.data.body`, `page.data.source_url`, `navigation` and the usual site context. The project's `template` still renders the plain-text edition.

To group the contents, add `groups` to the guide selection. Each group has a unique `id`, a `label` and an ordered `pages` array of selected page IDs. A page can belong to one group. Custom shells read `shared.groups` and can use the optional `track` and `icon` fields. The built-in shell lists ungrouped pages after the groups.

The `regen-docs` page template renders a task map for page ID `map` when the shell sets `shared.enable_route_map` and supplies `groups`. The map is off by default. The map keeps group and page order. A page’s optional `description` appears below its link. A custom template can include `regen-docs/guide-map.html` in the same guide context.

Use the resolved URLs in the page head. ReGen orders dependencies first and lists a shared stylesheet or script once.

```html
{% for href in library_stylesheets %}<link rel="stylesheet" href="{{ href }}">{% endfor %}
{% for script in library_scripts %}
<script {% if script.kind == "module" %}type="module"{% else %}defer{% endif %} src="{{ script.src }}"></script>
{% endfor %}
```

`libraries.ui.assets["brand/mark.svg"]` names the installed asset. `libraries.ui.notices` lists URLs under `assets/libraries/ui/notices/`. Activating any component installs all notices. Records identify external files by `library:ui/path`, byte count and SHA-256, without the host directory.

### Compile Sass before addressing assets

The default CLI includes `scss`. In a smaller build, select `--features scss`. Use `.scss` or indented `.sass` entries in `stylesheets`, or map a site asset such as `theme.scss` to `assets/theme.css`. A leading underscore marks a partial. For example, `@use "ui/tokens" as colors;` finds `styles/_tokens.scss` in the active library above. Imports resolve against the authorized project and library directories, without network access.

ReGen compiles CSS before applying `minify.css` and computing the `asset_addresses: "content"` group digest. Use the context URLs rather than constructing a digest path. A guide selection can set `minify` and `asset_addresses` for its library group without changing the links to original Markdown downloads.

## Enhance a static component

Keep meaningful static content for readers without JavaScript. To let a model update that content in the browser, add a record like this to the component's `state_models` array:

```json
{
  "name":"channels", "wasm":"model.wasm", "model":"model.json",
  "numeric_policy":"numeric.json", "initial_state":"initial.json",
  "schemas":{"state":"state.json","command":"command.json",
             "projection":"projection.json","snapshot":"snapshot.json"},
  "capacity_profile":"regen.model-capacity.bounded/1"
}
```

Use `initial_snapshots` for an optional snapshot document. The other capacity is `regen.model-capacity.large/1`. Model and numeric policy files declare `id` and `version`; schemas declare `$id`. ReGen installs the descriptor, seven runtime files, initial documents and browser modules. The module script in `library_scripts` enhances each container independently:

```html
<section data-regen-state="{{ libraries.ui.models.channels }}">
  <output data-regen-text="/sum">3</output>
  <form data-regen-command="set">
    <label>Channel <input type="number" name="channel" value="0"></label>
    <label>Value <input type="number" name="value" value="2"></label>
    <button>Apply</button>
  </form>
  <button data-regen-reset>Reset</button><span role="status" data-regen-status></span>
</section>
```

`component.mjs` verifies lengths and digests before projection. The example reads `/sum` from the projection. `data-regen-text`, `data-regen-value` and `data-regen-attr-title` all take JSON pointers.

Commands default to `reduce`; use `data-regen-operation="snapshot"` or `"classify_change"` for the other operations. A domain rejection sets `aria-invalid` and leaves the last accepted projection intact. Reset restores the initial documents.

### Call the model directly

In a browser, use `ModelWorker.open(identity, observations, {workerURL, hostURL})` to isolate traps and timeouts in a dedicated worker. For direct execution, call `ModelHost.open(identity, observations)`.

Supply the parsed identity and a `Map` from `model`, `state_schema`, `command_schema`, `projection_schema`, `snapshot_schema`, `numeric_policy` and `wasm_module` to `{binding, bytes}`. Build provenance is optional for browser calls. The host checks any additional observations against the identity.

## Set rendering limits

`regen run` and `regen preview` start with `--capacity bounded` for sites and documents, `large` for guides. Project `limits` replace individual values. Repeat `--limit KEY=VALUE` to override those settings for one invocation. Supply positive integers in bytes or counts, without unit suffixes.

The project manifest has a 1 MiB bootstrap bound. For native byte limits, `units` and `depth`, the large column gives the maxima for provider calls under the common invocation contract. The three Markdown adapter limits can vary independently within the input and memory budgets.

| Key | Bounded | Large |
| --- | ---: | ---: |
| `memory_bytes` | 1073741824 | 17179869184 |
| `spool_bytes` | 2147483648 | 2147483648 |
| `output_bytes`, `stream_bytes`, `input_resource_bytes` | 1073741824 | 1073741824 |
| `control_bytes` | 1048576 | 1048576 |
| `report_bytes` | 16777216 | 268435456 |
| `markdown_bytes`, `attachment_bytes` | 1048576 | 16777216 |
| `normalized_bytes` | 2097152 | 33554432 |
| `max_pages` | 16384 | 262144 |
| `max_resources` | 4096 | 4096 |
| `units` | 1000000 | 8388608 |
| `depth` | 64 | 64 |

For example, `regen run --capacity bounded --limit markdown_bytes=8388608 --limit normalized_bytes=16777216` raises the source and normalized page bounds independently. It leaves the attachment limit unchanged. A source that fits its own limit must also fit the build's input and memory budgets.
