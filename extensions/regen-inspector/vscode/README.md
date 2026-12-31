# Open a ReGen source in VSCodium

**Ctrl+click** content in a paired preview to see the relative file path, line and element hierarchy. The selection box follows the element without changing page layout. Choose **Open in VSCodium** to reveal the source. **Alt+click** opens the template directly for editing in VSCodium. On a focused element, use the same modifier with **Enter** or **Space**.

Double-click inside the box or choose **Edit** to change the rendered text in place. Select Markdown text to apply bold (**Ctrl+B**), italic (**Ctrl+I**), inline code (**Ctrl+E**), strikethrough or a link (**Ctrl+K**). Code and supported string fields use plain text. **Approve & Save** (**Ctrl+S** or **Ctrl+Enter**) writes the verified range without switching to the editor. **Discard** or Escape restores the original content. Use **Cmd** for editing shortcuts on macOS.

Use ReGen 2.2 with **ReGen Dev Inspector 2.2.0** and **ReGen Source Navigation 2.2.0**. In desktop VSCodium, choose **Extensions: Install from VSIX…** and select `critx.regen-2.2.0.vsix`. The extension requires the VS Code API `^1.101.0` and a trusted local workspace. It does not run in a remote or web editor. Installation starts no listener.

## Pair multiple running guides

Open one or more project folders in one trusted desktop VSCodium workspace, or open their common parent. Include the checkout that supplies any shared `--resource-root`. ReGen checks each workspace folder and up to 64 immediate child directories for launcher markers every 1.5 seconds. It skips hidden children, symbolic links, `node_modules` and `target`. Add a deeper project directly to the workspace.

When the launcher starts a guide with `./serve.sh --open`, check the listed origins and catalogs. Choose **Pair Once** for this session or **Always Pair This Workspace** (**Always Pair This Folder** for one folder) to reuse the choice for the same set of folders. ReGen also finds guides that were running when you opened the workspace.

One link pairs up to 16 origins and opens the first preview in your default browser. Open the others at their preview addresses. ReGen follows new and restarted guides while the session is active. **ReGen: Forget Automatic Pairing** clears the saved choice and ends the automatic session. **ReGen: Detach Preview** closes all attachments and keeps the saved choice.

## Choose the source of an element

Select the exact element you want to inspect. A container can have its own template location even when it has no content mapping. An image inside a link does not inherit the link’s location.

**Open in VSCodium** opens a single verified location directly. For several, **ReGen: Choose a source** lists the contributors in the editor. Filter by field or file, then choose a row with Enter or click. The file and line and column numbers distinguish separate occurrences. Repeated references to the same byte range appear once. Escape cancels the choice. A newer selection in the same preview replaces the pending one. If the 10-second request expires, select the element again.

For example, a link can take its label from `/data/label` and its destination from `/data/url`. Choose **Text** for the label or **Attribute** for the destination. When the report does not distinguish a single direct text occurrence, the picker uses **Content**. An observed copy of exact text can select only the original direct text, never an attribute or a template for the copy.

## Prepare a static site

1. For a new site, run `regen init --kind site --output my-site` and enter `my-site`. For an existing site, start in its project root. Open that root in VSCodium.
2. Build the site with its complete record. For the starter, run `regen run --root . --evidence complete`. For an existing site with its configuration in `sources/site.json`, run:

   ```sh
   regen site --root . --config sources/site.json --output public --evidence complete
   ```

3. Save the private catalog **outside** `public`. Repeat the build's `--source` overrides or the `resources` entries from `regen.project.json`. For the starter, run:

   ```sh
   regen editor-session --root . --report-root public --report regen-site.json \
     --config site.json --source components.html=components.html \
     --source reader.js=reader.js \
     --json > editor-session.json
   ```

   For the existing site above, run:

   ```sh
   regen editor-session --root . --report-root public --report regen-site.json \
     --config sources/site.json --json > editor-session.json
   ```

   Use the catalog only if the command succeeded. Keep it out of version control. The `regen.editor-session/2` catalog names the private inspection directory in `report.root`. Select that directory in the editor, **not** `public`. For a mounted site, pass the mounted index path to `--report`. To map individual inputs manually, omit `--config` and supply `--source ARTIFACT_ID=FILE` bindings from the report.

4. Serve only the whole output directory on IPv4 loopback, for example with `python3 -m http.server 8000 --bind 127.0.0.1 --directory public`. Open `http://127.0.0.1:8000/index.html`. Keep `.regen`, the catalog and the reports private. Ordinary unmarked pages work with the paired inspector; no report needs to be served.

After each static rebuild, replace the private catalog at the same path. The attachment follows the new build when the session, site, catalog format, report location and source roots stay the same. Each existing source ID must still refer to the same file.

After **Approve & Save** changes a source, the inspector checks `/__regen/status.json` for up to 12 seconds. When the server reports that it has installed a new build, the inspector reloads the same URL and restores the scroll position. If the server returns 404, as with Python’s static server, reload the page after the rebuild. The pairing stays active.

## Prepare a live guide

1. Open a project containing `docs/guide-pages.json`. For a new guide, create `README.md` and put this selection in `docs/guide-pages.json`:

   ```json
   {"format":"regen.guide-selection/1","pages":[{"source":"README.md","title":"Home","slug":"","id":"home"}],"supplementary_roots":[],"excluded_components":[".git","target"]}
   ```

2. Choose a **new** output directory outside the sources. From a ReGen checkout, run:

   ```sh
   regen docs-dev --source-root . --output ../guide-preview --session guide --evidence complete
   ```

   For another project, add `--resource-root /path/to/regen-checkout` for the matching renderer. To open its template too, add that checkout to the trusted workspace before attaching.

3. Open the `url` from the ready line. Use its `editor_session` file as the catalog and the output directory as the report root. If no catalog is available, check the build diagnostic and the complete-evidence option. Never serve the output directory yourself.

After a successful save, inspect the latest guide frame. The attachment follows later generations of this session with the same catalog format, site, report root and source roots. ReGen checks the build status at `/__regen/status.json` on the attached origin. A failed or pending build, an old frame or a missing catalog cannot select a source. Restarting on another origin or changing roots requires a new attachment. Press Enter in the preview terminal to stop `docs-dev`.

A live `regen.editor-session/3` catalog can identify the Markdown construct that produced the selected element. For example, select a paragraph to reveal the paragraph, or select a link inside it to reveal that occurrence of the Markdown link. Alt selects the template interpolation that inserted the fragment.

On ReGen’s landing page, Ctrl+click identifies the template and Alt+click opens the original tag. For the deployment review, Ctrl+click followed by **Open in VSCodium** opens a picker of the deployment requirements, report template, producer, renderer and measured record. Alt+click selects `page.data.showcase` in `libraries/regen-docs/templates/landing.html`. Click **ReGen: Trace showcase sources** above it or run **ReGen: Trace Showcase Sources** (`regen.showcaseSources`) from that file to reopen the picker. It requires a current complete live preview with showcase source bindings. The choices identify contributors to the whole figure rather than an editable source for each individual line.

Edit the Markdown requirements or templates to change the example, not the generated record. Rebuild the CLI after a Rust change. To refresh the measurement after changing its producer or inputs, run `regen documentation --record-showcase .` from the checkout and review the changed files. **Animations** in the guide’s **Reading options** controls playback for this tab.

If the normalized guide input identifies the original Markdown file but has no range for the element, ReGen opens that document at the start and reports the missing range. This also applies to older `/2` guide catalogs. A corrupt mapping or a mismatch between the page, normalized input and original file stops navigation. Rebuild and reload rather than adjusting offsets by hand.

## Attach, pair and disconnect

If copying fails or the attachment changes during a copy, discard the clipboard contents. Check the active attachment and clipboard permissions before copying a new code. A browser message that opening was not confirmed means you should check the editor before selecting again.

1. For a guide with a launcher marker, use [automatic pairing](#pair-multiple-running-guides). Run **ReGen: Attach Running Guide** to rescan immediately.
2. For a manual session, run **ReGen: Attach Preview** (`regen.attach`). Select the catalog, then the private report root. Enter the exact preview origin, such as `http://127.0.0.1:8000`, without a path or trailing slash. The port must be 1024–65535.
   Check the origin, catalog, report directory and workspace folders. Choose **Attach** to allow verified sources under those folders. Repeat for each manual preview. Reattaching the same origin replaces its catalog and keeps other origins connected. Cancel keeps all current attachments. Choose **Open Paired Preview** (`regen.openPaired`) to open a one-use link in the default browser.
3. To use another browser, choose **ReGen: Copy Pairing Link** (`regen.copyLink`) and open the link there. Each link works once for 90 seconds. Making a new link replaces the unused one, not an existing browser session.

   Alternatively, run **ReGen: Copy Pairing Code** (`regen.copyPairing`). Paste only into **Pairing code** in the ReGen Dev Inspector toolbar popup and choose **Pair preview**. The input clears and the status lists all paired origins for this browser session. Clear your clipboard. Keep the code out of pages, URLs, terminals and issues. It contains the listener credential, which stays valid until the listener closes.
4. Reload previews that were open before you paired them. Select content or a template. The browser sends the observed page identity, element path, tag and selection mode. Inspection returns a relative source label and the mapped source slice for inline editing. Absolute workspace paths stay in the editor. Saving sends the replacement, source identifier, digest and byte offsets. If a selection fails, check VSCodium for the reason. Register all contributing originals, save or revert unsaved edits, and rebuild and reload if the saved bytes differ from the report.
5. Run **ReGen: Detach Preview** (`regen.detach`) and choose **Unlink** in the popup to clear all paired origins. Detaching closes the listener; it does not overwrite your clipboard. Closing the workspace or changing its folders ends the attachment too.

A local tool can prefill `regen.attach` with `{catalog, reportRoot, origin}`. Both paths must be absolute. The same workspace checks and **Attach** dialog apply. The extension does not store pairing codes in settings, start preview servers or collect telemetry.

Use real local paths, not links, network shares or device paths. The saved UTF-8 bytes must match the report, including line endings. The editor must show the same text; VSCodium can display a mix of LF and CRLF as a single line-ending style. The shared reader accounts for the UTF-8 BOM, CRLF and non-BMP characters when converting the end-exclusive range. Files are limited to 8 MiB each, catalogs and report inputs to 32 MiB each, and DOM paths to 64 steps. Inspection and navigation requests are limited to 16 KiB. Inline editing accepts a source range up to 64 KiB and a replacement up to 128 KiB in a request up to 256 KiB. Split larger inputs or choose a shallower element.

A pairing code admits up to 16 distinct origins within 1,024 ASCII characters. A single preview uses `regen.pair/1`, which also works with inspector 2.1.0. Multiple previews use `regen.pair/2` and require inspector 2.1.3 or later.

A private guide catalog admits 1,024 pages and 100,000 Markdown ranges in total, within the 32 MiB and 1,000,000 JSON value limits. Each path uses at most 64 child indexes and 704 UTF-8 bytes; tags admit 256 UTF-8 bytes. The live status response must fit in 16 KiB and arrive within 3 seconds. Check the preview process if that read fails.
