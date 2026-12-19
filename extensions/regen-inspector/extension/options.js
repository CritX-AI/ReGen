// SPDX-License-Identifier: Apache-2.0
// Only modifier choices sync. Submit the code directly to the background.
(() => {
  "use strict";
  const resolve = globalThis.RegenResolve;
  const fields = ["content", "template"];
  const status = document.getElementById("status");
  const api = globalThis.browser || globalThis.chrome;
  const pairing = document.getElementById("pairing");
  const disconnect = document.getElementById("disconnect");

  const connect = document.getElementById("connect");
  async function update(op) {
    if (connect.disabled) return;
    connect.disabled = disconnect.disabled = true;
    const message = {op};
    if (op === "connect") message.code = pairing.value.length <= 1024 ? pairing.value : "";
    if (op !== "status") {
      pairing.value = "";
      status.textContent = op === "connect" ? "Saving pairing…" : "Unlinking…";
    }
    const result = await api.runtime.sendMessage(message).catch(() => null);
    connect.disabled = false;
    if (!result) {
      status.textContent = "Pairing state unknown. Reopen the inspector to check this session.";
      return;
    }
    const {origins} = result;
    disconnect.disabled = !origins.length;
    pairing.setAttribute("aria-invalid", String(Boolean(result.invalid)));
    const list = origins.length > 1 ? `${origins.length} origins (${origins.join(", ")})` : origins[0];
    const state = list ? `Paired with ${list} for this browser session. Reload open previews.` :
      "Not paired in this browser session.";
    status.textContent = result.full ? `Limit of 16 origins. Unlink before pairing another set. ${state}` :
      result.invalid ? `Invalid code. Copy a fresh code from VSCodium. ${state}` : state;
    if (result.invalid) pairing.focus();
  }
  connect.addEventListener("click", event => { if (event.isTrusted) update("connect"); });
  disconnect.addEventListener("click", event => { if (event.isTrusted) update("disconnect"); });
  pairing.addEventListener("keydown", event => {
    if (event.isTrusted && event.key === "Enter" && !event.repeat && !event.isComposing) update("connect");
  });
  window.addEventListener("pagehide", () => { pairing.value = ""; });
  update("status");

  function readValues() {
    return Object.fromEntries(fields.map((field) => [field, document.getElementById(field).value]));
  }

  function showStatus(message) {
    document.getElementById("saved").textContent = message;
  }

  for (const name of fields) {
    const select = document.getElementById(name);
    for (const modifier of resolve.MODIFIERS) {
      select.append(new Option(modifier[0].toUpperCase() + modifier.slice(1), modifier));
    }
  }

  let change = 0;
  function display(settings) {
    for (const name of fields) document.getElementById(name).value = settings[name];
  }
  display(resolve.DEFAULTS);
  api.storage.sync.get(fields).then(stored => {
    if (!change) display(resolve.settingsFrom(stored));
  }, () => {
    if (!change) showStatus("Warning: saved shortcuts unavailable. Showing defaults. Check extension storage before changing them.");
  });

  function save() {
    const request = ++change;
    const values = readValues();
    const error = resolve.validateSettings(values);
    if (error) {
      showStatus(error);
      return;
    }
    showStatus("Saving shortcuts…");
    api.storage.sync.set(values).then(() => {
      if (request === change) showStatus("Saved.");
    }, () => {
      if (request === change) showStatus("Could not save shortcuts. Check extension storage and reopen options to see the saved keys.");
    });
  }

  for (const name of fields) {
    document.getElementById(name).addEventListener("change", save);
  }
})();
