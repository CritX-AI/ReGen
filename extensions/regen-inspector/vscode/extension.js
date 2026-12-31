// SPDX-License-Identifier: MIT
"use strict";
const vscode = require("vscode");
const { window, workspace, env } = vscode;
const process = require("node:process");
const { randomUUID } = require("node:crypto");
const { lstat, opendir, writeFile, realpath, rename, chmod, unlink } = require("node:fs/promises");
const { constants, realpathSync } = require("node:fs");
const { join } = require("node:path");
const { Refusal, requireThat, localPath, digest, capture } = require("./local");
const { validOrigin, listen, originLimit } = require("./bridge");
const { authorize, landingPaths } = require("./navigation");

const POSIX_PAIRING = process.platform === "linux" || process.platform === "darwin";
const launcherRoot = POSIX_PAIRING ? realpathSync("/tmp") : undefined;
const autoPair = "regen.automaticGuide.v1";
const showcaseExpression = /\{\{-?\s*page\.data\.showcase\s*\|\s*safe\s*-?\}\}/;

function isLocalFolder(folder) {
  return folder.uri.scheme === "file" && !folder.uri.authority;
}

function localWorkspace() {
  const folders = workspace.workspaceFolders;
  requireThat(workspace.isTrusted && env.uiKind === vscode.UIKind.Desktop && !env.remoteName &&
    folders?.length && folders.every(isLocalFolder),
  "Open a trusted local folder in desktop VSCodium, then run ReGen: Attach Preview.");
  return folders.map(folder => localPath(folder.uri.fsPath));
}

function markerPath(folder) {
  return join(launcherRoot, `regen-2.1-${process.getuid()}-${digest(folder)}.running`);
}

// The launcher writes three bounded lines outside the checkout. Never
// take paths, commands or authority from a preview page or a workspace file.
async function runningGuide(folder) {
  const missing = "No current launcher for this folder. Start the guide with --open or run ReGen: Attach Preview.";
  const uid = process.getuid();
  const marker = markerPath(folder);
  const bytes = await capture(marker, 128, missing);
  const match = /^([^\n]+)\/(regen-2\.1\.[a-zA-Z0-9]{8})\n([^\n]+)\n([1-9][0-9]{0,9})\n$/.exec(bytes.toString("utf8"));
  requireThat(match && (match[1] === "/tmp" || match[1] === launcherRoot) &&
    validOrigin(match[3]) && Number(match[4]) <= 2147483647, missing);
  // Only the system temporary directory may be an alias. Never follow a
  // link in the launcher directory, marker or catalog.
  const [, , name, origin, pid] = match;
  const work = join(launcherRoot, name);
  requireThat((await lstat(work)).isDirectory(), missing);
  const file = await lstat(marker);
  try {
    const original = await lstat(`${work}/attach`);
    requireThat(file.isFile() && file.uid === uid && !(file.mode & 0o077) &&
      original.dev === file.dev && original.ino === file.ino, missing);
    process.kill(Number(pid), 0);
  } catch {
    throw new Refusal(missing);
  }
  const reportRoot = `${work}/guide`;
  return { folder, catalog: `${reportRoot}/editor-session.json`, reportRoot, origin, work, dev: file.dev, ino: file.ino };
}

async function candidateFolders(folders) {
  const candidates = new Set(folders);
  for (const folder of folders) {
    let count = 0;
    try {
      for await (const entry of await opendir(folder)) {
        if (!entry.isDirectory() || entry.name.startsWith(".") || ["node_modules", "target"].includes(entry.name)) continue;
        candidates.add(join(folder, entry.name));
        if (++count === 64) break;
      }
    } catch { /* The folder itself and other workspace roots remain eligible. */ }
  }
  return candidates;
}

async function runningGuides(folders) {
  const guides = [], origins = new Set(), reports = new Set();
  if (!POSIX_PAIRING) return guides;
  for (const dir of await candidateFolders(folders)) {
    const guide = await runningGuide(dir).catch(() => undefined);
    if (!guide || origins.has(guide.origin) || reports.has(guide.reportRoot)) continue;
    guides.push(guide);
    origins.add(guide.origin);
    reports.add(guide.reportRoot);
    if (guides.length === originLimit) break;
  }
  return guides.sort((a, b) => a.origin.localeCompare(b.origin));
}

function fingerprint(guides) {
  return JSON.stringify(guides.map(({origin, reportRoot, dev, ino}) => [origin, reportRoot, dev, ino]));
}

async function signalLauncher({work}) {
  const file = `${work}/starting`;
  try {
    if ((await lstat(file)).isFIFO()) {
      await writeFile(file, "ready\n", {flag: constants.O_WRONLY | constants.O_NONBLOCK});
    }
  } catch (error) {
    if (error.code !== "ENXIO" && error.code !== "ENOENT") throw error;
  }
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

async function manualPreview(input) {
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
  return { catalog, reportRoot, origin };
}

async function confirm(previews, folders, running) {
  const always = folders.length === 1 ? "Always Pair This Folder" : "Always Pair This Workspace";
  const actions = running ? [always, "Pair Once"] : ["Attach"];
  const detail = previews.map(({origin, catalog, reportRoot}) =>
    `Preview: ${origin}\nCatalog: ${catalog}\nReports: ${reportRoot}`).join("\n\n");
  const answer = await window.showWarningMessage(running ? "Pair running ReGen guides?" : `Attach ReGen to ${previews[0].origin}?`, {
    modal: true,
    detail: `${detail}\n\nAllow the paired browser to open verified sources and save approved content edits under:\n${folders.join("\n")}\n\n` + (running
      ? "ReGen follows guides in this workspace and opens paired previews in your default browser. Always Pair remembers this choice for future sessions."
      : "ReGen uses a local listener. Approve & Save in the browser writes the verified selection to disk.")
  }, ...actions);
  if (actions.includes(answer)) return { remember: answer === always };
}

function sameBuffer(doc, text) {
  const buffer = doc.getText();
  if (buffer === text) return true;
  // VSCodium chooses one EOL for a mixed LF/CRLF file. The raw disk digest
  // still has to match. Never normalize characters within a line.
  return text.includes("\r\n") && /(?<!\r)\n/.test(text) &&
    buffer === text.replace(/\r?\n/g, doc.eol === vscode.EndOfLine.CRLF ? "\r\n" : "\n");
}

async function saveEdit(target, replacement, checkActive) {
  const {file, data, byteStart, byteEnd, range} = target;
  const dirty = "This file has unsaved edits in VSCodium. Save or revert in VSCodium first.";
  const failed = "VSCodium could not save the file.";
  function buffer() {
    const docs = workspace.textDocuments.filter(doc => doc.uri.scheme === "file" && localPath(doc.uri.fsPath) === file);
    requireThat(!docs.some(doc => doc.isDirty), dirty);
    return docs[0];
  }
  buffer();
  await target.checkFresh();
  checkActive();
  const updated = Buffer.concat([data.subarray(0, byteStart), Buffer.from(replacement), data.subarray(byteEnd)]);
  const sha256 = digest(updated);
  const doc = buffer();
  if (doc) {
    requireThat(!doc.isClosed && sameBuffer(doc, target.text), dirty);
    requireThat(doc.getText() === target.text,
      "VSCodium normalized this file’s line endings. Edit the file in VSCodium to review the changes.");
    const pos = point => new vscode.Position(point.line, point.character);
    const edit = new vscode.WorkspaceEdit();
    edit.replace(doc.uri, new vscode.Range(pos(range.start), pos(range.end)), replacement);
    requireThat(await workspace.applyEdit(edit), failed);
    const saved = await doc.save();
    requireThat(saved && !doc.isDirty, failed);
  } else {
    const stat = await lstat(file);
    requireThat(stat.isFile() && localPath(await realpath(file)) === file, failed);
    const temporary = file + "." + randomUUID() + ".tmp";
    try {
      await writeFile(temporary, updated, {flag:"wx", mode:stat.mode});
      await chmod(temporary, stat.mode);
      await target.checkFresh();
      checkActive();
      requireThat(!buffer(), "The file opened in VSCodium. Try saving again.");
      await rename(temporary, file);
    } finally {
      await unlink(temporary).catch(error => { if (error.code !== "ENOENT") throw error; });
    }
  }
  requireThat(digest(await capture(file, updated.length, failed, updated.length)) === sha256,
    "The saved bytes differ from the approved edit. Check the file in VSCodium.");
  return {saved:true, sha256, live:target.live, generation:target.generation};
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
  let attached = new Map(), observed, retryAt, scanning = false;
  const notices = new Set();
  function detach() {
    revision++;
    lenses?.dispose();
    lenses = undefined;
    connection?.close();
    connection = undefined;
    launched = false;
    retryAt = undefined;
    attached.clear();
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
  function landingGuide(doc) {
    return [...attached.values()].find(guide => guide.showcase && guide.landingFile === doc?.uri.fsPath);
  }
  async function showSources(doc, current = landingGuide(doc)) {
    const check = () => requireThat(current?.showcase && attached.get(current.origin) === current && workspace.isTrusted &&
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

  async function prepare(options) {
    const locate = await authorize(require("./kernel/inspector.js"), options);
    const guide = { ...options, landingFile: locate.landingFile, showcase: locate.showcase, locate: select,
      inspect: (request, control) => locate.inspect(request, active(control)),
      async edit(request, control) {
        const guard = active(control);
        return saveEdit(await locate.edit(request, guard), request.replacement, guard.check);
      } };
    return guide;

    function active(control) {
      const check = () => {
        control.check();
        requireThat(attached.get(options.origin) === guide && workspace.isTrusted,
          "The preview detached. Attach and pair again.");
      };
      check();
      return {signal:control.signal, check};
    }

    async function select(request, control) {
      const {check} = active(control);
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
          void run(() => showSources(doc, guide));
        }
      } catch (error) {
        const message = error instanceof Refusal ? error.message :
          "ReGen could not reveal the source. Check the local file and workspace permissions.";
        if (!dismissed && !control.signal.aborted && attached.get(options.origin) === guide && !notices.has(message)) {
          notices.add(message);
          const dismissed = () => notices.delete(message);
          void window.showErrorMessage(message).then(dismissed, dismissed);
        }
        throw error;
      }
    }
  }

  async function install(next, before) {
    if (before !== revision || !workspace.isTrusted) return;
    if (!next.size) {
      connection?.close();
      connection = undefined;
    } else if (connection) {
      connection.update(next);
    } else {
      const bridge = await listen(next);
      if (before !== revision || !workspace.isTrusted) return bridge.close();
      connection = bridge;
    }
    attached = next;
    lenses?.dispose();
    lenses = undefined;
    if (![...next.values()].some(guide => guide.showcase)) return;
    const selectors = landingPaths.map(path => ({ scheme: "file", pattern: `**/${path}` }));
    lenses = vscode.languages.registerCodeLensProvider(selectors, {
      provideCodeLenses(doc) {
        if (!landingGuide(doc) || doc.isDirty) return [];
        const match = showcaseExpression.exec(doc.getText());
        if (!match) return [];
        const range = new vscode.Range(doc.positionAt(match.index), doc.positionAt(match.index + match[0].length));
        return [new vscode.CodeLens(range, {title: "ReGen: Trace showcase sources", command: "regen.showcaseSources"})];
      }
    });
  }

  async function refresh(previews, folders, before, running, explicit) {
    // Keep manually attached previews and unchanged launchers. New previews
    // come first so the single-use link opens the one that just started.
    const next = new Map(), additions = [], failures = [];
    for (const [origin, guide] of attached) {
      if (!running || !guide.running) next.set(origin, guide);
    }
    for (const preview of previews) {
      if (before !== revision) return;
      const previous = attached.get(preview.origin);
      if (running && previous) {
        if (!previous.running) continue;
        if (previous.dev === preview.dev && previous.ino === preview.ino && previous.reportRoot === preview.reportRoot) {
          next.set(preview.origin, previous);
          continue;
        }
      }
      try {
        const guide = await prepare({...preview, folders, running});
        additions.push([preview.origin, guide]);
      } catch (error) {
        if (!running) throw error;
        failures.push(error);
      }
    }
    if (before !== revision) return;
    for (const [origin] of additions) next.delete(origin);
    const capacity = originLimit - next.size;
    if (additions.length > capacity) {
      const error = new Refusal("ReGen supports 16 previews. Stop unused previews or detach before adding more.");
      if (!running) throw error;
      // Preserve current previews, but still withdraw stopped launchers.
      additions.length = capacity;
      failures.push(error);
    }
    if (additions.length || attached.size !== next.size) await install(new Map([...additions, ...next]), before);
    if (before !== revision) return;
    if (running) {
      // A marker may precede its first complete build. Retry independently
      // without repeating the dialog or disturbing working previews.
      const firstFailure = failures.length && !retryAt;
      retryAt = failures.length ? Date.now() + 10000 : undefined;
      if (connection && (additions.length || explicit)) await openPaired(connection);
      if (firstFailure || (explicit && failures.length)) throw failures[0];
    } else {
      const bridge = connection, open = "Open Paired Preview", copy = "Copy Pairing Code";
      void window.showInformationMessage(`ReGen attached to ${previews[0].origin}.`, open, copy).then(action => {
        if (action === open) return run(() => openPaired(bridge));
        if (action === copy) return run(() => copyPairing(bridge));
      });
    }
  }

  async function attachRunning(folders, guides, before, automatic) {
    const state = fingerprint(guides);
    if (automatic && state === observed && !(retryAt && Date.now() >= retryAt)) return;
    if (state !== observed) retryAt = undefined;
    observed = state;
    if (!guides.length) {
      requireThat(automatic, "No running guide found. Start a guide with --open or run ReGen: Attach Preview.");
      if (!launched) return;
    } else {
      await Promise.all(guides.map(signalLauncher));
      if (before !== revision) return;
      const key = digest(folders.slice().sort().join("\0"));
      if (!launched && context.workspaceState.get(autoPair) !== key) {
        const answer = await confirm(guides, folders, true);
        if (!answer || before !== revision) return;
        if (answer.remember) await context.workspaceState.update(autoPair, key);
        if (before !== revision) return;
        // Recheck the launchers after the modal. The next poll picks up
        // changes under the same approved workspace.
        launched = true;
        if (fingerprint(await runningGuides(folders)) !== state || before !== revision) return;
      }
      launched = true;
    }
    starting = refresh(guides, folders, before, true, !automatic);
    await starting;
  }

  async function attach(input, running, automatic = false) {
    if (automatic && (attaching || scanning)) return;
    requireThat(!attaching, "Finish or cancel the current ReGen attachment first.");
    const before = revision, folders = localWorkspace();
    // An idle poll must not block a manual command.
    let guides;
    if (automatic) {
      scanning = true;
      try { guides = await runningGuides(folders); }
      finally { scanning = false; }
      if (attaching || before !== revision) return;
    }
    attaching = true;
    try {
      if (running) {
        guides ??= await runningGuides(folders);
        if (before === revision) await attachRunning(folders, guides, before, automatic);
      } else {
        const preview = await manualPreview(input);
        if (!preview || before !== revision) return;
        if (!await confirm([preview], folders, false) || before !== revision) return;
        starting = refresh([preview], folders, before, false, true);
        await starting;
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
    if (!expected && starting) await starting;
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
    const pairing = current.pairing;
    try { await env.clipboard.writeText(link ? current.link() : pairing); }
    catch { throw new Refusal("ReGen could not confirm the clipboard write. Check clipboard access before pairing."); }
    requireThat(current === connection && pairing === current.pairing, "The preview changed. Discard the copied code and copy one for the current attachment.");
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
  let timer;
  function discover() {
    const folders = workspace.workspaceFolders;
    if (!POSIX_PAIRING || !workspace.isTrusted || env.remoteName ||
        env.uiKind !== vscode.UIKind.Desktop || !folders?.length || !folders.every(isLocalFolder)) return;
    const poll = () => run(() => attach(undefined, true, true));
    timer = setInterval(poll, 1500);
    timer.unref?.();
    void poll();
  }
  function stop() {
    clearInterval(timer);
    observed = undefined;
    detach();
  }
  context.subscriptions.push(workspace.onDidChangeWorkspaceFolders(() => {
    stop();
    void run(discover);
  }), { dispose: stop });
  void run(discover);
}

module.exports = { activate, runningGuides, candidateFolders, markerPath };
