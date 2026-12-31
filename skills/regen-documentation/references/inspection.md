# Open a preview’s source in VSCodium

Use this workflow for a trusted local site or live Markdown guide. An ordinary `regen preview` and a published page have no editor connection. Keep `.regen/`, reports, catalogs, pairing links and codes private. Do not copy them into the served directory, logs or chat.

## Install the two extensions

Use the matching ReGen 2.2 CLI and [extension packages](https://regen.critx.ai/guide/edit-from-browser/). In desktop VSCodium, install **ReGen Source Navigation** (`critx.regen`) from the VSIX in a trusted local workspace. In Firefox install the Mozilla-signed **ReGen Dev Inspector** XPI; in Chromium extract the ZIP and use **Load unpacked** on the directory with `manifest.json`. Allow access to `http://127.0.0.1`. Installing the extensions does not start a listener.

On Linux, if the ReGen checkout includes `serve.sh`, run `./serve.sh --open` from its root with the inspector in the default browser. In a trusted single-folder VSCodium window, have the user check the origin and paths and choose **Pair Once** or **Always Pair This Folder**. Later automatic launches use fresh single-use links. A reading-only address is not a pairing link. **ReGen: Forget Automatic Pairing** clears the saved choice and detaches. For other projects, use one of the manual preparations below.

## Prepare a static site

1. In a new work directory, run `regen init --kind site --output my-site`. Open `my-site` as the workspace and run the next commands there. `regen run --root . --evidence complete` must install `public/index.html` and `.regen/runs/public/regen-evidence.zip`.
2. Repeat the starter manifest's configuration and resource bindings. Write the catalog to a fresh private path and use it only on exit 0:

```sh
regen editor-session --root . --report-root public --report regen-site.json \
  --config site.json --source components.html=components.html \
  --source reader.js=reader.js \
  --json > editor-session.json
```

3. Expect `regen.editor-session/2`. For an existing site, repeat the actual build's `--config` and `--source NAME=FILE` overrides. Use the mount in `--report`, not in `--report-root`. Configuration mode cannot infer project resources or authorize component libraries. A changed input needs a new build and catalog.
4. Serve only the installed tree, for example `python3 -m http.server 8000 --bind 127.0.0.1 --directory public`. Use origin `http://127.0.0.1:8000`, catalog `editor-session.json` and its private `report.root` (here `.regen/runs/public/inspection`, not `public`).

## Prepare a live guide

1. From the project with `docs/guide-pages.json`, choose a new output outside the sources. Omit `--resource-root` and its value only when the project supplies the renderer resources itself.

```sh
regen docs-dev --source-root . --resource-root /path/to/regen-checkout \
  --output ../guide-preview --session guide --evidence complete
```

2. Keep the printed preview frame. Select the ready line's `editor_session` catalog, the session output `guide-preview` as report root, and the exact loopback origin. Never serve this directory yourself. A generation over budget may be readable without a catalog. Check diagnostics, reduce the build and try a fresh session. Do not reuse a previous catalog. Include the trusted resource folder in the workspace if you need to open templates there.

## Attach, inspect and disconnect

1. Run **ReGen: Attach Preview**. Select the catalog and private report root, then supply `http://127.0.0.1:PORT` (1024–65535, no path or trailing slash). Have the user check the paths and origin before attaching.
2. Use **ReGen: Open Paired Preview**. For a different browser, use **ReGen: Copy Pairing Link** and open the one-use link there within 90 seconds. Alternatively, paste the reusable code from **ReGen: Copy Pairing Code** only into the inspector popup, choose **Pair preview**, then reload. Clear the clipboard. If a code leaks, detach immediately.
3. Ctrl+click a paragraph for content or Alt+click for its template. With focus, use Ctrl+Enter or Alt+Enter. For several contributors, choose the intended source in the editor. In the site starter, the introductory description comes from `home.json`; its opening tag comes from `page.html`. A document-only binding opens at the start. Some generated elements have no source range.
4. Save in the editor. For static output, rebuild, replace the catalog at the same path and reload the page. The pairing stays active when the session, site, catalog format, report location, source roots and existing source paths stay the same. A live attachment follows successful generations with unchanged roots and site. For stale selections check exact saved bytes, line endings, origin and generation. A paired status alone does not establish that the right file opened.
5. Choose **Unlink** in the browser, run **ReGen: Detach Preview**, then stop the server with Ctrl+C for the static example or Enter for `docs-dev`.
