# Open a ReGen source in VSCodium

Use ReGen Dev Inspector to jump from a local preview to the file you edit. **Ctrl+click** selects the content; **Alt+click** selects the template. On a focused element, use the same modifier with **Enter** or **Space**. ReGen opens the saved original without writing to it.

Use ReGen 2.1.0, its matching browser inspector and **ReGen Source Navigation** (`critx.regen` 2.1.2). In desktop VSCodium, choose **Extensions: Install from VSIX…** and select the local VSIX. The extension requires the VS Code API `^1.101.0` and a trusted local workspace. It does not run in a remote or web editor. Installation starts no listener.

## Choose the source of an element

Select the exact element you want to inspect. A container can have its own template location even when it has no content mapping. An image inside a link does not inherit the link’s location.

One verified location opens directly. For several, **ReGen: Choose a source** lists the contributors in the editor. Filter by field or file, then choose a row with Enter or click. The file and line and column numbers distinguish separate occurrences. Repeated references to the same byte range appear once. Escape cancels the choice. A newer selection replaces the pending one. If the 10-second request expires, select the element again.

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
     --source presentation.js.html=presentation.js --source reader.js=reader.js \
     --json > editor-session.json
   ```

   For the existing site above, run:

   ```sh
   regen editor-session --root . --report-root public --report regen-site.json \
     --config sources/site.json --json > editor-session.json
   ```

   Use the catalog only if the command succeeded. Keep it out of version control. The `regen.editor-session/2` catalog names the private inspection directory in `report.root`. Select that directory in the editor, **not** `public`. For a mounted site, pass the mounted index path to `--report`. To map individual inputs manually, omit `--config` and supply `--source ARTIFACT_ID=FILE` bindings from the report.

4. Serve only the whole output directory on IPv4 loopback, for example with `python3 -m http.server 8000 --bind 127.0.0.1 --directory public`. Open `http://127.0.0.1:8000/index.html`. Keep `.regen`, the catalog and the reports private. Ordinary unmarked pages work with the paired inspector; no report needs to be served.

After a static rebuild, regenerate the catalog, attach again and choose **Open Paired Preview**. A changed catalog cannot redirect an existing static attachment.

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

On ReGen’s landing page, both modifiers open the original template tag. For the generated conversion diagram, Ctrl+click opens a picker of the measured inputs, report templates, producer, renderer and generated record. Alt+click selects `page.data.showcase` in `examples/documentation/landing.html`. Click **ReGen: Trace showcase sources** above it or run **ReGen: Trace Showcase Sources** (`regen.showcaseSources`) from that file to reopen the picker. It requires a current complete live preview with showcase source bindings. The choices identify contributors to the whole figure rather than an editable source for each individual line.

Use the report templates or original JSON to change the example, not the generated record. Rebuild the CLI after a Rust change. To refresh the measurement after changing its producer or inputs, run `regen documentation --record-showcase .` from the checkout and review the changed files. **Animations** in the guide’s **Reading options** controls playback for this tab.

If the normalized guide input identifies the original Markdown file but has no range for the element, ReGen opens that document at the start and reports the missing range. This also applies to older `/2` guide catalogs. A corrupt mapping or a mismatch between the page, normalized input and original file stops navigation. Rebuild and reload rather than adjusting offsets by hand.

## Attach, pair and disconnect

If copying fails or the attachment changes during a copy, discard the clipboard contents. Check the active attachment and clipboard permissions before copying a new code. A browser message that opening was not confirmed means you should check the editor before selecting again.

1. For the Linux checkout launcher, run `./serve.sh --open`. In a trusted single-folder window, check the paths and choose **Always Pair This Folder**. Later `--open` launches open the paired preview in the default browser automatically. **Pair Once** saves no preference. The editor remembers only the approved folder in local workspace state. Each launch creates a fresh session. **ReGen: Forget Automatic Pairing** (`regen.forgetAutomaticPairing`) clears this choice and detaches the running guide. **ReGen: Detach Preview** ends only the current session.
2. For a manual session, run **ReGen: Attach Preview** (`regen.attach`). Select the catalog, then the private report root. Enter the exact preview origin, such as `http://127.0.0.1:8000`, without a path or trailing slash. The port must be 1024–65535.
   Check the origin, catalog, report directory and workspace folders. Choose **Attach** to allow verified sources under those folders. Cancel keeps the previous attachment. Choose **Open Paired Preview** (`regen.openPaired`) to open a one-use link in the default browser.
3. To use another browser, choose **ReGen: Copy Pairing Link** (`regen.copyLink`) and open the link there. Each link works once for 90 seconds. Making a new link replaces the unused one, not an existing browser session.

   Alternatively, run **ReGen: Copy Pairing Code** (`regen.copyPairing`). Paste only into **Pairing code** in the ReGen Dev Inspector toolbar popup and choose **Pair preview**. The status shows the origin stored for this browser session and the input clears. Clear your clipboard. Keep the code out of pages, URLs, terminals and issues. It stays valid until the editor detaches or replaces the attachment.
4. Reload only if you pasted a code. Select content or a template. The browser sends the observed page identity, element path, tag and selection mode. Source names, choices and file contents stay in the editor. If a selection fails, check VSCodium for the reason. Register all contributing originals, save or revert unsaved edits, and rebuild and reload if the saved bytes differ from the report.
5. Run **ReGen: Detach Preview** (`regen.detach`) and choose **Unlink** in the popup. Detaching closes the listener; it does not overwrite your clipboard. Closing the workspace or changing its folders ends the attachment too.

A local tool can prefill `regen.attach` with `{catalog, reportRoot, origin}`. Both paths must be absolute. The same workspace checks and **Attach** dialog apply. The extension does not store pairing codes in settings, start preview servers or collect telemetry.

Use real local paths, not links, network shares or device paths. The saved UTF-8 bytes must match the report, including line endings. The editor must show the same text; VSCodium can display a mix of LF and CRLF as a single line-ending style. The shared reader accounts for the UTF-8 BOM, CRLF and non-BMP characters when converting the end-exclusive range. Files are limited to 8 MiB each, catalogs and report inputs to 32 MiB each, and a request to 16 KiB and 64 DOM steps. Split larger inputs or choose a shallower element.

A private guide catalog admits 1,024 pages and 100,000 Markdown ranges in total, within the 32 MiB and 1,000,000 JSON value limits. Each path uses at most 64 child indexes and 704 UTF-8 bytes; tags admit 256 UTF-8 bytes. The live status response must fit in 16 KiB and arrive within 3 seconds. Check the preview process if that read fails.
