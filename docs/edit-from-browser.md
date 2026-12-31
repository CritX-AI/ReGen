<!-- SPDX-License-Identifier: Apache-2.0 -->
# Edit from the browser

**Ctrl+click** a paragraph in a paired local preview to see its source file, line and element hierarchy. Double-click inside the box to edit the paragraph in place. Choose **Approve & Save** to write the change or **Discard** to restore the page. **Alt+click** opens the template directly in VSCodium.

Install both extensions, then choose how to start:

- For the ReGen checkout, [launch the paired preview](#launch-the-regen-checkout) with `./serve.sh --open`.
- For a [static site](#prepare-a-static-site) or a [live guide](#prepare-a-live-guide) that rebuilds on save, prepare the output and [attach the editor manually](#attach-and-pair).

Both site and guide inspection need complete evidence and a private catalog. Ordinary `regen preview` and published pages have no editor attachment.

## Install the extensions

Use the default ReGen 2.2 CLI. Use a [ReGen release](https://github.com/CritX-AI/ReGen/releases) that includes the packages below. Compare the SHA-256 of each download with its entry in that release’s `SHA256SUMS` before installing.

1. In desktop VSCodium, run **Extensions: Install from VSIX…** and select `critx.regen-2.2.0.vsix`. **ReGen Source Navigation** (`critx.regen`) stays installed in that profile. It needs VS Code API `^1.101.0` and a trusted local workspace. Installation starts no listener.
2. Install **ReGen Dev Inspector**:
   - **Chromium** (120 to below 160): extract `regen-dev-inspector-chromium-2.2.0.zip` to a directory you will keep. At `chrome://extensions`, enable **Developer mode**, choose **Load unpacked** and select the directory containing `manifest.json`. Leave it there for subsequent starts.
   - **Firefox** (128 to below 163): open `about:addons`. From the gear menu, choose **Install Add-on From File…** and select the Mozilla-signed `regen-dev-inspector-firefox-2.2.0.xpi` without extracting it. Confirm the installation. The inspector stays installed after a restart. For a temporary test of an unsigned build, use **Load Temporary Add-on** at `about:debugging#/runtime/this-firefox` instead.
3. Allow access to `http://127.0.0.1` and pin the inspector to the browser toolbar. Its popup and extension options share the same controls.

## Launch the ReGen checkout

Open one or more project folders in a trusted desktop VSCodium workspace, or open their common parent. Include any checkout that provides shared templates through `--resource-root`. ReGen Source Navigation 2.2.0 checks each workspace folder and up to 64 immediate child directories for launcher markers. It skips hidden children, symbolic links, `node_modules` and `target`. Add a deeper project directly to the workspace.

Use the browser with ReGen Dev Inspector 2.2.0 as your default. If your checkout includes the launcher, run the following command from that checkout.

```sh
./serve.sh --open
```

The default preview port is 8522. Use `./serve.sh --open 8523` for a second project on a different port. You can start the guides before or after opening the workspace.

Check the origins and private catalogs in the pairing dialog. **Pair Once** follows running guides for this session. Choose **Always Pair This Workspace** or **Always Pair This Folder** to remember the same set of folders across sessions. VSCodium saves the workspace choice locally and issues a single-use link for the browser.

One link pairs up to 16 previews and opens the first one. Open the other preview addresses in separate tabs. If a guide starts or restarts, ReGen refreshes the attachments and opens the new preview. Existing tabs for other guides stay paired.

**ReGen: Attach Running Guide** rescans immediately. **ReGen: Forget Automatic Pairing** clears the saved choice and ends the automatic session. **ReGen: Detach Preview** closes all current attachments and keeps the saved choice.

If no browser opens, check that the VSIX is enabled in the trusted workspace. The terminal’s reading address alone does not pair the inspector. Use **ReGen: Open Paired Preview** from an attached editor or **ReGen: Copy Pairing Link** for another browser.

## Prepare a static site

Use only [trusted sources and templates](assumptions.md#ID-RG-AoU-2). Open the project root in VSCodium. For a new project, run `regen init --kind site --output my-site` and open `my-site`. From that root, follow the steps for your site, then [serve only the output](#serve-only-the-output).

### New site

1. Run `regen run --root . --evidence complete`. Check for `public/index.html` and the private `.regen/runs/public/regen-evidence.zip`.
2. Create the catalog beside `public/`. Repeat the `config` and `resources` from `regen.project.json`:

```sh
regen editor-session --root . --report-root public --report regen-site.json \
  --config site.json --source components.html=components.html \
  --source reader.js=reader.js \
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

Both copies support line selection and copying. Select a line for **Copy line** or a continued shell command for **Copy command**. Press Escape to return to **Copy** for the whole block. On narrow screens, wide reference tables switch to labeled rows.

**Animations** starts on. Change it in the guide’s **Reading options**. The setting applies to the landing page and stays with the tab across page changes and rebuilds. Reduced motion, forced colors and printing keep the presentation still. You can select the logo or title without pausing playback.

## Attach and pair

For manual attachment, run **ReGen: Attach Preview** (`regen.attach`) in the Command Palette. Select the catalog, then the private report root. Use real local paths, not links or network shares.

| Preview | Catalog | Report root to select in VSCodium |
| --- | --- | --- |
| Static | `editor-session.json` | The catalog’s `report.root`, here `.regen/runs/public/inspection`, **not** `public` |
| Live | The ready line’s `editor_session` | The session output directory, here `guide-preview` |

Enter the origin `http://127.0.0.1:PORT` (1024–65535) without a path or trailing slash. Use manual attachment for a static site or a `regen docs-dev` process without a launcher marker.

1. For a manual attachment, check the origin, catalog, report directory and workspace folders. Choose **Attach** for each preview. They share one loopback listener. Attaching the same origin updates only its catalog and report root. Cancel keeps all current attachments.
2. Choose **Open Paired Preview** in the notification, or run **ReGen: Open Paired Preview** (`regen.openPaired`). To use another browser, run **ReGen: Copy Pairing Link** (`regen.copyLink`) and open that link there.
3. The link works once for 90 seconds. A new link invalidates the previous unused link. Keep it private. To pair a second browser, request another link. Already paired browsers stay connected.

Clear the clipboard after copying a link or code. For inspection, the browser sends page and element identifiers to VSCodium. The extension receives a relative source path and, for an exact editable mapping, the selected source text. **Approve & Save** sends the replacement and the original source digest and byte range. Absolute workspace paths stay in VSCodium.

### Pair with a code instead of a link

If you prefer the toolbar popup, run **ReGen: Copy Pairing Code** (`regen.copyPairing`). Paste the code into **Pairing code**, choose **Pair preview**, then reload the preview. The box clears. The status lists all origins saved for this browser session. It does not test the connections.

One code pairs every attached origin. The listener credential stays valid until the editor closes the listener. Keep it out of pages, URLs, terminals, logs, project files and issues. If it leaks, detach immediately and pair again with a new attachment.

## Select, edit and save

| Action | Mouse | With the element focused |
| --- | --- | --- |
| Inspect content | Ctrl+click | Ctrl+Enter or Ctrl+Space |
| Open the template in VSCodium | Alt+click | Alt+Enter or Alt+Space |

Use one modifier at a time. If the desktop intercepts a shortcut, change **Content** or **Template** in the popup.

### Select the source

The box follows the selected element as you scroll or resize the window without moving the page content. Its heading shows the relative file path, line number and element hierarchy. For a structured value, the path also includes its field pointer. Click an ancestor in the heading to move the selection up. Press Escape or choose **Close** to clear it.

Choose **Open in VSCodium** to reveal the source or choose among contributors. ReGen matches the element by position and structure. For a link with separate label and destination fields, **ReGen: Choose a source** offers **Text** and **Attribute**. Press Enter to open one or Escape to cancel.

### Edit in the preview

Double-click inside the box or choose **Edit**. You can also hold the content modifier and double-click the element directly. For a list or table, double-click the paragraph, tight list item or cell you want to change. Links inside the selection stay on the page. Paste inserts plain text.

For Markdown, select text and use the toolbar for bold (**Ctrl+B**), italic (**Ctrl+I**), inline code (**Ctrl+E**), strikethrough or a link (**Ctrl+K**). For a link, enter the address and choose **Apply**, or choose **Remove** to keep just the label. Use **Cmd** instead of **Ctrl** for editing shortcuts on macOS.

Code and string values use plain text. ReGen can edit JSON and JSONL strings and single-line double-quoted YAML and TOML strings that use JSON string syntax. Open templates, reference links, directives and selections over 64 KiB in VSCodium. When the report identifies only a document, **Open in VSCodium** opens it at the start.

### Save or discard

Choose **Approve & Save** (**Ctrl+S** or **Ctrl+Enter**) to replace the verified source range. VSCodium checks the saved file against the build and refuses conflicting unsaved edits. A failed save keeps the browser edit open. **Discard** or Escape restores the original content without reloading.

A live guide refreshes after a successful rebuild in the same session with unchanged site, report root and source roots. For a static site, regenerate the private catalog at the same path after each rebuild. You can keep editing with the same pairing if the session, site, catalog format, report location and source roots stay the same. Existing source IDs must still identify the same files.

After you save a change on a watched static site, the inspector checks `/__regen/status.json` for up to 12 seconds. When the server reports that it has installed a new build, the inspector reloads the same URL and restores your scroll position. If the server has no status endpoint, reload the page after the rebuild.

In the site starter, for example, the introductory paragraph comes from `description` in `home.json`. Its opening `<p>` tag comes from `page.html`.

## Edit the landing showcase

The landing template supplies the page title, walkthrough link and example cards. Alt+click or select **Open in VSCodium** after Ctrl+click to open the corresponding tag in `libraries/regen-docs/templates/landing.html`.

To find the source of the deployment and guide showcase, Ctrl+click a box or label in the drawing. The reader creates or moves result buttons and panels after the page loads, so use the drawing for this step. Choose **Open in VSCodium** to select `page.data.showcase` and choose a source. Alt+click selects the same expression without opening the picker. In VSCodium, click **ReGen: Trace showcase sources** above the expression or run **ReGen: Trace Showcase Sources** there.

- **Deployment requirements** opens the Sphinx-Needs directives in `regulated.rst`. **Design and readback** shows how ReGen derives the CERT checks and compares both HTML guides.
- **Workload projections** opens the code for Kubernetes and Podman Quadlet. **Local workload**, **SQLite dump** and **Service guide** open the three local inputs.
- To change the example’s title or stages, follow **Title and stages** to the Rust producer. For box layout, styling or interaction, choose the corresponding renderer source. These are entry points in your checkout, not a byte map from each drawn glyph. Rebuild the CLI after changing compiled code.
- **Measured record** opens the generated model for inspection. After changing a measured input or the producer, run `regen documentation --record-showcase .` from the checkout using the matching executable. This rewrites the model and captures. Review the changes before committing. A normal preview rebuild checks the input digests and keeps the last good page until they match.

## Recover a selection

| Symptom | What to do |
| --- | --- |
| Pairing link failed | Check that the inspector can run on `127.0.0.1`. In the attached editor, run **ReGen: Open Paired Preview** to issue a fresh link. |
| No editor opens | Check VSCodium’s diagnostic, extension access and the exact preview port. A paired status alone is not a connection. For a manual preview, attach and pair again after a restart or change of origin or roots. |
| Missing catalog | Check `--evidence complete` and the build result. A live generation can serve pages without inspection when its records exceed capacity. Reduce the build or [check the applicable limit](agents/workload-size.md). Never reuse an earlier catalog for new pages. |
| Stale page or source | Save or revert unsaved edits. Check UTF-8 bytes and line endings, rebuild and reload the current page. Repair a broken guide edit before using the last good frame. For static output, check that the catalog matches the latest build. |
| No source for this element | Check the mapping for the selected mode. A container does not inherit its children’s sources. A text copy cannot supply a missing template. Generated wrappers and processed assets may have no source location. |
| Input too large | Split files above 8 MiB per editor source or 32 MiB per catalog or report input. Paired HTML and serialized DOM are each limited to 32 MiB. Select a shallower element for paths over 64 steps. |

## Disconnect

1. Choose **Unlink** in the popup to clear all paired origins in this browser session. Only shortcut preferences sync.
2. Run **ReGen: Detach Preview** (`regen.detach`) to detach all previews and close the listener. Closing the workspace or changing its folders also ends the attachment. Detaching does not clear the clipboard.
3. Stop the static server with Ctrl+C or press Enter in the `docs-dev` terminal.
