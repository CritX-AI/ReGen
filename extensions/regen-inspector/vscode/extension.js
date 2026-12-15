// SPDX-License-Identifier: MIT
"use strict";
const vscode = require("vscode");
const { window, workspace, env } = vscode;
const process = require("node:process");
const { lstat, writeFile } = require("node:fs/promises");
const { constants, watchFile, unwatchFile } = require("node:fs");
const { dirname } = require("node:path");
const { Refusal, requireThat, localPath, digest, capture } = require("./local");
const { validOrigin, listen } = require("./bridge");
const { authorize } = require("./navigation");

const autoPair = "regen.automaticGuide.v1";
const showcaseExpression = /\{\{-?\s*page\.data\.showcase\s*\|\s*safe\s*-?\}\}/;

function localWorkspace() {
  const folders = workspace.workspaceFolders;
  requireThat(workspace.isTrusted && env.uiKind === vscode.UIKind.Desktop && !env.remoteName &&
    folders?.length && folders.every(folder => folder.uri.scheme === "file" && !folder.uri.authority),
  "Open a trusted local folder in desktop VSCodium, then run ReGen: Attach Preview.");
  return folders.map(folder => localPath(folder.uri.fsPath));
}

function markerPath(folder) {
  return `/tmp/regen-2.1-${process.getuid()}-${digest(folder)}.running`;
}

// The Linux launcher writes three bounded lines outside the checkout. Never
// take paths, commands or authority from a preview page or a workspace file.
async function runningGuide(folders) {
  requireThat(process.platform === "linux" && folders.length === 1,
    "Open one local Linux folder for the running guide, or run ReGen: Attach Preview.");
  const missing = "No current launcher for this folder. Start the guide with --open or run ReGen: Attach Preview.";
  const uid = process.getuid();
  const marker = markerPath(folders[0]);
  const bytes = await capture(marker, 128, missing);
  const match = /^(\/tmp\/regen-2\.1\.[a-zA-Z0-9]{8})\n([^\n]+)\n([1-9][0-9]{0,9})\n$/.exec(bytes.toString("utf8"));
  requireThat(match && validOrigin(match[2]) && Number(match[3]) <= 2147483647, missing);
  const [, work, origin, pid] = match;
  try {
    const file = await lstat(marker);
    const original = await lstat(`${work}/attach`);
    requireThat(file.uid === uid && !(file.mode & 0o077) &&
      original.dev === file.dev && original.ino === file.ino, missing);
    process.kill(Number(pid), 0);
  } catch {
    throw new Refusal(missing);
  }
  const reportRoot = `${work}/guide`;
  return { catalog: `${reportRoot}/editor-session.json`, reportRoot, origin };
}

async function choose(folder) {
  const selected = await window.showOpenDialog({
    title: folder ? "Choose the private ReGen report root" : "Choose the private ReGen editor catalog",
    canSelectFiles: !folder, canSelectFolders: folder, canSelectMany: false,
    openLabel: folder ? "Select Report Root" : "Select Catalog"
  });
  if (!selected) return;
  requireThat(selected[0].scheme === "file" && !selected[0].authority, "Choose a file or folder on this computer.");
  return selected[0].fsPath;
}

async function confirm(input, folders, running, remembered) {
  const originHelp = "Enter only http://127.0.0.1:PORT (1024–65535), without a trailing slash.";
  if (input === undefined) {
    const catalog = await choose(false);
    if (!catalog) return;
    const reportRoot = await choose(true);
    if (!reportRoot) return;
    const origin = await window.showInputBox({
      title: "ReGen preview origin", prompt: originHelp, placeHolder: "http://127.0.0.1:8000",
      validateInput: value => validOrigin(value) ? undefined : originHelp
    });
    if (!origin) return;
    input = { catalog, reportRoot, origin };
  }
  requireThat(input && Object.keys(input).length === 3 && validOrigin(input.origin), originHelp);
  const catalog = localPath(input.catalog), reportRoot = localPath(input.reportRoot), origin = input.origin;
  const options = { catalog, reportRoot, folders, origin, running };
  // Only a verified launcher can reuse approval. A command argument, even
  // one naming the same origin and catalog, always requires its own consent.
  if (running && remembered) return options;
  const always = "Always Pair This Folder";
  const actions = running ? [always, "Pair Once"] : ["Attach"];
  const answer = await window.showWarningMessage(running ? "Pair this ReGen guide?" : `Attach ReGen to ${origin}?`, {
    modal: true,
    detail: `Preview: ${origin}\nCatalog: ${catalog}\nReports: ${reportRoot}\n\nAllow the paired browser to open verified sources under:\n${folders.join("\n")}\n\nThis starts a local listener. ` + (running
      ? "Always Pair opens your default browser automatically on future --open launches in this folder. Run ReGen: Forget Automatic Pairing to stop."
      : "ReGen does not edit or save files.")
  }, ...actions);
  if (actions.includes(answer)) return { ...options, remember: answer === always };
}

function sameBuffer(doc, text) {
  const buffer = doc.getText();
  if (buffer === text) return true;
  // VSCodium chooses one EOL for a mixed LF/CRLF file. The raw disk digest
  // still has to match. Never normalize characters within a line.
  return text.includes("\r\n") && /(?<!\r)\n/.test(text) &&
    buffer === text.replace(/\r?\n/g, doc.eol === vscode.EndOfLine.CRLF ? "\r\n" : "\n");
}

async function pick(candidates, signal) {
  const labels = { text: "Text", attribute: "Attribute", content: "Content", template: "Template",
    document: "Markdown document", markdown: "Markdown" };
  const display = text => text.replaceAll("$(", "\\$(");
  const items = candidates.map(({ role, pointer, source, range }) => {
    const point = p => `${p.line + 1}:${p.character + 1}`;
    const at = range ? `  ${point(range.start)}–${point(range.end)}` : "  Document only";
    return { label: labels[role], description: pointer ? display(pointer) : undefined,
      detail: display(`${source.root}/${source.path}`) + at };
  });
  const cancellation = new vscode.CancellationTokenSource();
  const cancel = () => cancellation.cancel();
  signal.addEventListener("abort", cancel, { once: true });
  try {
    const selected = await window.showQuickPick(items, {
      title: "ReGen: Choose a source", placeHolder: "Filter by contributor, field or file",
      matchOnDescription: true, matchOnDetail: true,
    }, cancellation.token);
    return selected && candidates[items.indexOf(selected)];
  } finally {
    signal.removeEventListener("abort", cancel);
    cancellation.dispose();
  }
}

async function reveal(target, checkActive) {
  checkActive();
  const dirty = "The editor differs from the saved source. Save or revert your edits, rebuild and reload the preview.";
  const uri = vscode.Uri.file(target.file);
  requireThat(!workspace.textDocuments.some(doc => doc.isDirty && doc.uri.scheme === "file" &&
    doc.uri.fsPath === uri.fsPath), dirty);
  const doc = await workspace.openTextDocument(uri);
  await target.checkFresh();
  checkActive();
  requireThat(!doc.isClosed && !doc.isDirty && doc.uri.scheme === "file" &&
    localPath(doc.uri.fsPath) === target.file && sameBuffer(doc, target.text),
    dirty);
  const pos = point => new vscode.Position(point.line, point.character);
  const range = target.range;
  const selection = range ? new vscode.Selection(pos(range.start), pos(range.end)) : new vscode.Selection(0, 0, 0, 0);
  requireThat(doc.validateRange(selection).isEqual(selection), "The range no longer fits. Rebuild and reload the preview.");
  checkActive();
  await window.showTextDocument(doc, { selection, preview: false, preserveFocus: false });
  if (!range && !target.contributor) void window.showInformationMessage("ReGen opened the Markdown document. The report has no exact Markdown span.");
  return { doc, selection };
}

function activate(context) {
  let connection, starting, launched, lenses, attaching = false, revision = 0;
  function detach() {
    revision++;
    lenses?.dispose();
    lenses = undefined;
    connection?.close();
    connection = undefined;
    launched = undefined;
  }
  async function run(handler) {
    try {
      await handler();
    } catch (error) {
      void window.showErrorMessage(error instanceof Refusal ? error.message :
        "ReGen could not complete the command. Check the local extension and attach again.");
    }
  }
  function command(id, handler) {
    context.subscriptions.push(vscode.commands.registerCommand(id, input => run(() => handler(input))));
  }
  async function showSources(doc) {
    const current = connection;
    const check = () => requireThat(current?.showcase && connection === current && workspace.isTrusted &&
      doc && doc.uri.scheme === "file" && doc.uri.fsPath === current.landingFile && !doc.isDirty && !doc.isClosed,
    "Open the saved landing template in the attached live guide and try again.");
    check();
    const selected = await current.showcase(async entries => {
      const items = entries.map(([label, path, detail]) => ({label, description: path, detail}));
      const item = await window.showQuickPick(items, {
        title: "ReGen: Landing showcase sources", matchOnDescription: true, matchOnDetail: true,
        placeHolder: "Choose an input, template, producer or renderer. Remeasure after editing inputs.",
      });
      return item && entries[items.indexOf(item)];
    }, check);
    if (selected) await reveal(selected, check);
  }
  command("regen.showcaseSources", () => showSources(window.activeTextEditor?.document));

  async function attach(input, running) {
    requireThat(!attaching, "Finish or cancel the current ReGen attachment first.");
    attaching = true;
    const before = revision;
    try {
      const folders = localWorkspace();
      const proposal = running ? await runningGuide(folders) : input;
      if (before !== revision) return;
      if (running) {
        // Only a readiness signal crosses this FIFO. The link goes straight
        // to the browser; later launches have fresh report roots and links.
        try {
          await writeFile(`${dirname(proposal.reportRoot)}/starting`, "ready\n", {
            flag: constants.O_WRONLY | constants.O_NONBLOCK,
          });
        } catch (error) {
          if (error.code !== "ENXIO" && error.code !== "ENOENT") throw error;
        }
      }
      const folder = running && digest(folders[0]);
      const options = await confirm(proposal, folders, running, running && context.workspaceState.get(autoPair) === folder);
      if (!options || before !== revision) return;
      if (running) {
        const current = await runningGuide(folders);
        requireThat(current.reportRoot === options.reportRoot && current.origin === options.origin,
          "The running guide changed. Run ReGen: Attach Running Guide again.");
      }
      if (before !== revision) return;
      detach();
      const active = revision;
      function checkActive() {
        requireThat(active === revision && workspace.isTrusted, "The preview detached. Attach and pair again.");
      }
      async function start() {
        const locate = await authorize(require("./kernel/inspector.js"), options);
        checkActive();
        const notices = new Set();
        const bridge = await listen(options.origin, async (request, control) => {
          const check = () => { checkActive(); control.check(); };
          check();
          let dismissed = false;
          try {
            const choose = async candidates => {
              check();
              const chosen = await pick(candidates, control.signal);
              dismissed = !chosen;
              return chosen;
            };
            const target = await locate(request, choose, { signal: control.signal, check });
            const { doc, selection } = await reveal(target, check);
            if (target.landing && request.mode === "content" && showcaseExpression.test(doc.getText(selection))) {
              // The browser has opened its verified original. Let the editor
              // own the follow-on picker, independent of the request deadline.
              void run(() => showSources(doc));
            }
          } catch (error) {
            const message = error instanceof Refusal ? error.message :
              "ReGen could not reveal the source. Check the local file and workspace permissions.";
            if (!dismissed && !control.signal.aborted && active === revision && !notices.has(message)) {
              notices.add(message);
              const dismissed = () => notices.delete(message);
              void window.showErrorMessage(message).then(dismissed, dismissed);
            }
            throw error;
          }
        });
        return { ...bridge, landingFile: locate.landingFile, showcase: locate.showcase };
      }
      starting = start();
      const bridge = await starting;
      if (active !== revision) return bridge.close();
      connection = bridge;
      if (bridge.showcase) {
        lenses = vscode.languages.registerCodeLensProvider({scheme: "file", pattern: "**/examples/documentation/landing.html"}, {
          provideCodeLenses(doc) {
            if (doc.uri.fsPath !== bridge.landingFile || doc.isDirty) return [];
            const match = showcaseExpression.exec(doc.getText());
            if (!match) return [];
            const range = new vscode.Range(doc.positionAt(match.index), doc.positionAt(match.index + match[0].length));
            return [new vscode.CodeLens(range, {title: "ReGen: Trace showcase sources", command: "regen.showcaseSources"})];
          }
        });
      }
      if (running) {
        launched = options.catalog;
        if (options.remember) await context.workspaceState.update(autoPair, folder);
        checkActive();
        await openPaired(bridge);
      } else {
        const open = "Open Paired Preview", copy = "Copy Pairing Code";
        void window.showInformationMessage(`ReGen attached to ${options.origin}.`, open, copy).then(action => {
          if (action === open) return run(() => openPaired(bridge));
          if (action === copy) return run(() => copyPairing(bridge));
        });
      }
    } finally {
      starting = undefined;
      attaching = false;
    }
  }
  command("regen.attach", input => attach(input, false));
  command("regen.attachRunning", () => attach(undefined, true));

  async function activeBridge(expected) {
    localWorkspace();
    // A keyboard command can follow confirmation before the index has loaded.
    if (starting) await starting;
    requireThat(connection, "Run ReGen: Attach Preview first.");
    requireThat(!expected || expected === connection,
      "The preview changed. Run ReGen: Copy Pairing Code for the current attachment.");
    return connection;
  }
  async function openPaired(expected) {
    const bridge = await activeBridge(expected);
    requireThat(await env.openExternal(vscode.Uri.parse(bridge.link())),
      "Could not open the browser. Run ReGen: Copy Pairing Link and open it in your browser.");
  }
  async function copyPairing(expected, link = false) {
    const current = await activeBridge(expected);
    try { await env.clipboard.writeText(link ? current.link() : current.pairing); }
    catch { throw new Refusal("ReGen could not confirm the clipboard write. Check clipboard access before pairing."); }
    requireThat(current === connection, "The preview changed. Discard the copied code and copy one for the current attachment.");
    void window.showInformationMessage(link
      ? "Pairing link copied. Open it within 90 seconds in the browser with ReGen Dev Inspector."
      : "Code copied. Paste it in the ReGen Dev Inspector toolbar popup and choose Pair preview.");
  }
  command("regen.openPaired", () => openPaired());
  command("regen.copyLink", () => copyPairing(undefined, true));
  command("regen.copyPairing", () => copyPairing());
  command("regen.forgetAutomaticPairing", async () => {
    if (launched || attaching) detach();
    await context.workspaceState.update(autoPair, undefined);
    void window.showInformationMessage("Automatic pairing forgotten. The next --open launch will ask again.");
  });
  command("regen.detach", () => {
    detach();
    void window.showInformationMessage("ReGen detached. Choose Unlink in the browser inspector.");
  });
  // Remember the trusted folder, never a bridge token, port or catalog.
  // Each replacement marker starts an independently checked session.
  let stopWatching;
  async function discover() {
    if (process.platform !== "linux" || !workspace.isTrusted || env.remoteName ||
        env.uiKind !== vscode.UIKind.Desktop || workspace.workspaceFolders?.length !== 1) return;
    const folder = localWorkspace()[0], before = revision;
    const file = await lstat(`${folder}/serve.sh`).catch(() => undefined);
    if (!file?.isFile() || revision !== before) return;
    const marker = markerPath(folder);
    const changed = (now, old) => {
      if (old && now.ino === old.ino && now.dev === old.dev) return;
      if (launched) detach();
      if (now.isFile() && !attaching) void run(() => attach(undefined, true));
    };
    watchFile(marker, {persistent:false, interval:1000}, changed);
    stopWatching = () => unwatchFile(marker, changed);
    const current = await lstat(marker).catch(() => undefined);
    if (current && revision === before) changed(current);
  }
  function stop() {
    stopWatching?.();
    detach();
  }
  context.subscriptions.push(workspace.onDidChangeWorkspaceFolders(() => {
    stop();
    void run(discover);
  }), { dispose: stop });
  void run(discover);
}

module.exports = { activate };
