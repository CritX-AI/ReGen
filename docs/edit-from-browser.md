<!-- SPDX-License-Identifier: Apache-2.0 -->
# Edit from the browser

**Ctrl+click** a paragraph in a local preview to open its content in VSCodium. **Alt+click** the same paragraph to open the template that rendered it. Edit and save in the editor; selecting an element never writes a file.

Install both extensions, then choose how to start:

- For the ReGen checkout on Linux, [launch the paired preview](#launch-the-regen-checkout-on-linux) with `./serve.sh --open`.
- For a [static site](#prepare-a-static-site) or a [live guide](#prepare-a-live-guide) that rebuilds on save, prepare the output and [attach the editor manually](#attach-and-pair).

Both site and guide inspection need complete evidence and a private catalog. Ordinary `regen preview` and published pages have no editor attachment.

## Install the extensions

Use the default ReGen 2.1.0 CLI. Download the VSCodium VSIX, the package for your browser and `SHA256SUMS` from the [ReGen 2.1.0 release](https://github.com/CritX-AI/ReGen/releases/tag/v2.1.0). Compare each download’s SHA-256 with its entry before installing.

1. In desktop VSCodium, run **Extensions: Install from VSIX…** and select `critx.regen-2.1.2.vsix`. **ReGen Source Navigation** (`critx.regen`) stays installed in that profile. It needs VS Code API `^1.101.0` and a trusted local workspace. Installation starts no listener.
2. Install **ReGen Dev Inspector**:
   - **Chromium** (120 to below 160): extract `regen-dev-inspector-chromium-2.1.0.zip` to a directory you will keep. At `chrome://extensions`, enable **Developer mode**, choose **Load unpacked** and select the directory containing `manifest.json`. Leave it there for subsequent starts.
   - **Firefox** (128 to below 163): open `about:addons`. From the gear menu, choose **Install Add-on From File…** and select the Mozilla-signed `regen-dev-inspector-firefox-2.1.0.xpi` without extracting it. Confirm the installation. The inspector stays installed after a restart. For a temporary test of an unsigned build, use **Load Temporary Add-on** at `about:debugging#/runtime/this-firefox` instead.
3. Allow access to `http://127.0.0.1` and pin the inspector to the browser toolbar. Its popup and extension options share the same controls.

## Launch the ReGen checkout on Linux

If your checkout includes `serve.sh`, install **ReGen Source Navigation 2.1.2** and **ReGen Dev Inspector 2.1.0** once. Reload VSCodium after updating the VSIX. Use the browser with the inspector as your default. From the checkout, run:

```sh
./serve.sh --open
```

The first time, open the checkout as one trusted folder in VSCodium. Verify the origin and paths, then choose **Always Pair This Folder**. On later launches, `./serve.sh --open` opens the paired preview directly. VSCodium remembers the folder in this workspace, not a pairing code. Each launch uses a new, single-use link. The default preview port is 8522. Use `./serve.sh --open 8523` to change it.

**Pair Once** applies only to the current session. Run **ReGen: Forget Automatic Pairing** to revoke the saved choice and disconnect the running guide. **Detach Preview** stops the current attachment without changing the saved choice.

If no browser opens, check that the VSIX is enabled in the trusted single-folder window. The terminal prints a reading-only address if VSCodium does not respond. That address does not pair the inspector. Use **ReGen: Open Paired Preview** from an attached editor to reopen the paired tab. For another browser, choose **ReGen: Copy Pairing Link**. Run `./serve.sh` without `--open` for manual attachment.

## Prepare a static site

Use only [trusted sources and templates](assumptions.md#ID-RG-AoU-2). Open the project root in VSCodium. For a new project, run `regen init --kind site --output my-site` and open `my-site`. From that root, follow the steps for your site, then [serve only the output](#serve-only-the-output).

### New site

1. Run `regen run --root . --evidence complete`. Check for `public/index.html` and the private `.regen/runs/public/regen-evidence.zip`.
2. Create the catalog beside `public/`. Repeat the `config` and `resources` from `regen.project.json`:

```sh
regen editor-session --root . --report-root public --report regen-site.json \
  --config site.json --source components.html=components.html \
  --source presentation.js.html=presentation.js --source reader.js=reader.js \
  --json > editor-session.json
```

### Existing site

1. Build with your configuration. For a checkout with `sources/site.json`, run `regen site --root . --config sources/site.json --output public --evidence complete`. Choose a dedicated output; the build replaces it.
2. Use that same configuration and repeat any `--source NAME=FILE` overrides. Names resolve beside the configuration and override files relative to `--root`. For a mount such as `manual`, use `--report manual/regen-site.json` and keep `--report-root public`.

```sh
regen editor-session --root . --report-root public --report regen-site.json \
  --config sources/site.json --json > editor-session.json
```

For individual inputs instead, omit `--config` and supply `--source ARTIFACT_ID=FILE` for each original. See the [private catalog contract](agents/cli.md#private-editor-catalog).

### Serve only the output

Use `editor-session.json` only if the command succeeded. It contains local paths. Keep it and `.regen/` out of version control and outside the web root with the private reports and sources.

Serve the whole `public/` directory on IPv4 loopback. For example, with Python 3:

```sh
python3 -m http.server 8000 --bind 127.0.0.1 --directory public
```

Leave the server running. [Attach and pair](#attach-and-pair) with origin `http://127.0.0.1:8000`. Open `http://127.0.0.1:8000/index.html` after pairing, or `/manual/index.html` on that origin for the mounted example.

## Prepare a live guide

Open a project with `docs/guide-pages.json` in VSCodium, or [create a two-page guide](documentation.md#document-your-own-project). From its root, choose a **new output directory outside the sources**. Supply the matching ReGen checkout; omit `--resource-root` and its value when editing that checkout itself.

```sh
regen docs-dev --source-root . --output ../guide-preview --session guide \
  --evidence complete --resource-root /path/to/regen-checkout
```

Open the ready line’s `url` and keep the preview frame. Never serve `guide-preview/` yourself. If `editor_session` is missing or null, check the [build diagnostic](#recover-a-selection). To open templates from a separate checkout, add that trusted folder to the workspace before you [attach and pair](#attach-and-pair).

### Compare the inspection and reading copies

The inspection copy leaves code blocks and table cells intact to preserve element paths. Wide tables scroll. Use the reading copy for copy buttons and the responsive row layout.

**Animations** starts on. Change it in the guide’s **Reading options**. The setting applies to the landing page and stays with the tab across page changes and rebuilds. Reduced motion, forced colors and printing keep the presentation still. You can select the logo or title without pausing playback.

## Attach and pair

For manual attachment, run **ReGen: Attach Preview** (`regen.attach`) in the Command Palette. Select the catalog, then the private report root. Use real local paths, not links or network shares.

| Preview | Catalog | Report root to select in VSCodium |
| --- | --- | --- |
| Static | `editor-session.json` | The catalog’s `report.root`, here `.regen/runs/public/inspection`, **not** `public` |
| Live | The ready line’s `editor_session` | The session output directory, here `guide-preview` |

Enter the origin `http://127.0.0.1:PORT` (1024–65535) without a path or trailing slash. Only the Linux `./serve.sh --open` launcher provides automatic discovery for **Attach Running Guide**. With `regen docs-dev` or a multi-folder workspace, select the paths and origin manually.

1. For a manual attachment, check the origin, catalog, report directory and workspace folders. Choose **Attach** to start a separate loopback listener for verified sources in those folders. Cancel keeps the previous attachment.
2. Choose **Open Paired Preview** in the notification, or run **ReGen: Open Paired Preview** (`regen.openPaired`). To use another browser, run **ReGen: Copy Pairing Link** (`regen.copyLink`) and open that link there.
3. The link works once for 90 seconds. A new link invalidates the previous unused link. Keep it private. To pair a second browser, request another link. Already paired browsers stay connected.

Clear the clipboard after copying a link or code. The browser sends page and element identifiers to the editor, not page text, URL queries or fragments.

### Pair with a code instead of a link

If you prefer the toolbar popup, run **ReGen: Copy Pairing Code** (`regen.copyPairing`). Paste the code into **Pairing code**, choose **Pair preview**, then reload the preview. The box clears. The status shows the origin saved for this browser session; it does not test the connection.

Unlike the single-use link, the manual code works until the editor detaches or replaces the attachment. Keep it out of pages, URLs, terminals, logs, project files and issues. If it leaks, detach immediately and pair again with a new attachment.

## Select, edit and save

| Open | Mouse | With the element focused |
| --- | --- | --- |
| Content | Ctrl+click | Ctrl+Enter or Ctrl+Space |
| Template | Alt+click | Alt+Enter or Alt+Space |

Use one modifier at a time. If the desktop intercepts a shortcut, change **Content** or **Template** in the popup. Ordinary clicks still follow links.

ReGen matches the selected element’s position and structure, not its text. For a link with separate label and destination fields, **ReGen: Choose a source** offers **Text** and **Attribute**. Press Enter to open one or Escape to cancel.

- In a live guide, select a link or emphasized phrase to edit its Markdown. If only the document is known, the editor opens it at the start. The attachment follows successful builds in the same session with unchanged site, report root and source roots.
- In the site starter, select the introductory paragraph. Its content comes from `description` in `home.json`; its opening `<p>` tag comes from `page.html`. Change the description, save, rebuild and regenerate the catalog. Attach again and choose **Open Paired Preview**.

## Edit the landing showcase

The landing template owns its title, links and example cards. Both modifiers open the corresponding tag in `examples/documentation/landing.html`. For the generated **JSON to TOML, back to JSON, then a report** figure, Ctrl+click a box or label in the drawing to select `page.data.showcase` and choose a source. Alt+click selects the same expression without opening the picker. In VSCodium, click **ReGen: Trace showcase sources** above the expression or run **ReGen: Trace Showcase Sources** there. Use the drawing rather than a result button or an open panel: the reader creates or moves those controls after loading the page.

- To change the input or report, edit `deployment.json`, `report.html` or `summary.html`. The picker also lists the rendering policy and the input for the null refusal.
- To change the example’s title or stages, follow **Title and stages** to the Rust producer. For box layout, styling or interaction, choose the corresponding renderer source. These are entry points in your checkout, not a byte map from each drawn glyph. Rebuild the CLI after changing compiled code.
- **Measured record** opens the generated model for inspection. After changing a measured input or the producer, run `regen documentation --record-showcase .` from the checkout using the matching executable. This rewrites the model and captures. Review the changes before committing. A normal preview rebuild checks the input digests and keeps the last good page until they match.

## Recover a selection

| Symptom | What to do |
| --- | --- |
| Pairing link failed | Check that the inspector can run on `127.0.0.1`. In the attached editor, run **ReGen: Open Paired Preview** to issue a fresh link. |
| No editor opens | Check VSCodium’s diagnostic, extension access and the exact preview port. A paired status alone is not a connection. After a restart or change of origin or roots, attach and pair again. |
| Missing catalog | Check `--evidence complete` and the build result. A live generation can serve pages without inspection when its records exceed capacity. Reduce the build or [check the applicable limit](workload-size.md). Never reuse an earlier catalog for new pages. |
| Stale page or source | Save or revert unsaved edits. Check UTF-8 bytes and line endings, rebuild and reload the current page. Repair a broken guide edit before using the last good frame. For static output, renew the catalog and pairing too. |
| No source for this element | Check the mapping for the selected mode. A container does not inherit its children’s sources. A text copy cannot supply a missing template. Generated wrappers and processed assets may have no source location. |
| Input too large | Split files above 8 MiB per editor source or 32 MiB per catalog or report input. Paired HTML and serialized DOM are each limited to 32 MiB. Select a shallower element for paths over 64 steps. |

## Disconnect

1. Choose **Unlink** in the popup to forget this browser’s pairing. Only shortcut preferences sync.
2. Run **ReGen: Detach Preview** (`regen.detach`) to close the listener. Closing the workspace or changing its folders also ends the attachment. Detaching does not clear the clipboard.
3. Stop the static server with Ctrl+C or press Enter in the `docs-dev` terminal.
