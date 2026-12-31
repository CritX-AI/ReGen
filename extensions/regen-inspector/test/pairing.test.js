// SPDX-License-Identifier: MIT
// Run against the unpacked VSIX, with REGEN_VSIX_ROOT pointing at extension/.
const assert = require('node:assert/strict');
const { test } = require('node:test');
const { join } = require('node:path');
const { listen } = require(join(process.env.REGEN_VSIX_ROOT, 'bridge.js'));
const POSIX_PAIRING = process.platform === 'linux' || process.platform === 'darwin';
const origin = 'http://127.0.0.1:8522';

function redeem(url, extra = {}) {
  const headers = { 'Content-Type': 'application/json', Authorization: `ReGen-Link ${url.hash.slice(1)}`, ...extra };
  return fetch(url, { method: 'POST', headers, redirect: 'error' });
}

test('only one extension exchange can redeem an invitation; the landing page never contains a credential', async t => {
  const bridge = await listen(origin, () => assert.fail('an invitation must not select a source'));
  t.after(() => bridge.close());
  const url = new URL(bridge.link());
  const session = JSON.parse(bridge.pairing);
  assert.equal(url.origin, `http://127.0.0.1:${session.port}`);
  assert.equal(url.search, '');
  assert.match(url.hash, /^#[a-f0-9]{64}$/);
  assert.ok(!url.href.includes(session.token));
  const page = await fetch(url);
  assert.equal(page.status, 200);
  assert.equal(page.headers.get('referrer-policy'), 'no-referrer');
  assert.match(page.headers.get('content-security-policy'), /default-src 'none'/);
  const html = await page.text();
  assert.ok(!html.includes(url.hash.slice(1)) && !html.includes(session.token));
  for (const header of [{ Origin:origin }, { Cookie:'local=1' }, { Referer:origin }]) {
    const result = await redeem(url, header);
    assert.equal(result.status, 403);
    assert.equal(result.headers.get('access-control-allow-origin'), null);
  }
  assert.equal((await redeem(url, { Authorization:`Bearer ${session.token}` })).status, 401);
  const responses = await Promise.all([redeem(url), redeem(url)]);
  assert.deepEqual(responses.map(r => r.status).sort(), [200, 401]);
  const success = responses.find(r => r.ok);
  assert.equal(success.headers.get('cache-control'), 'no-store');
  assert.deepEqual(await success.json(), session);
  assert.equal((await redeem(url)).status, 401);
});

test('reissuing revokes the outstanding link, not the attachment; detaching closes both', async () => {
  const bridge = await listen(origin, () => assert.fail('unexpected selection'));
  let outstanding;
  try {
    const first = new URL(bridge.link());
    const second = new URL(bridge.link());
    assert.notEqual(first.hash, second.hash);
    assert.equal((await redeem(first)).status, 401);
    assert.equal(await (await redeem(second)).text(), bridge.pairing);
    outstanding = new URL(bridge.link());
  } finally { bridge.close(); }
  assert.throws(() => bridge.link(), /expired/);
  await assert.rejects(redeem(outstanding), /fetch failed/);
});

const vm = require('node:vm');
const { readFileSync } = require('node:fs');
const { webcrypto } = require('node:crypto');
const second = 'http://127.0.0.1:8523';
const token = 'a'.repeat(64);
const code = origins => JSON.stringify({format:'regen.pair/2', origins, port:8999, token});

function inspector() {
  const storage = {}, revoked = [];
  const options = 'chrome-extension://test/options.html';
  const tabs = [origin, second].map((url, id) => ({id, url:url + '/'}));
  let receive;
  const send = (message, tab) => new Promise(resolve => receive(message, {
    id:'test', frameId:0, url:tab?.url || options, tab
  }, value => resolve(structuredClone(value))));
  const browser = {
    runtime:{id:'test', getURL:() => options, onMessage:{addListener:fn => receive = fn}, sendMessage:send},
    storage:{session:{
      get:async () => structuredClone(storage),
      set:async value => Object.assign(storage, structuredClone(value)),
      remove:async key => delete storage[key]
    }, sync:{get:async () => ({})}},
    tabs:{query:async () => tabs, sendMessage:async (id, message) => revoked.push([id, message.revoke])}
  };
  const load = (name, globals = {}) => vm.runInNewContext(readFileSync(join(__dirname, '../extension', name), 'utf8'),
    {browser, RegenResolve:require('../extension/resolve'), crypto:webcrypto, URL, AbortSignal, AbortController,
      TextDecoder, TextEncoder, fetch, setTimeout, clearTimeout, ...globals});
  load('background.js');
  const fields = {};
  async function popup() {
    const element = () => ({addEventListener(key, fn) { this[key] = fn; }, append() {}, setAttribute() {}});
    load('options.js', {window:element(), Option:class {}, document:{getElementById:id => fields[id] ??= element()}});
    await new Promise(setImmediate);
    return fields;
  }
  return {send, tabs, storage, revoked, popup};
}

test('pairing preserves sibling tabs, lists origins and unlinks the entire session', async () => {
  const {send, tabs, storage, revoked, popup} = inspector();
  assert.deepEqual((await send({op:'connect', code:code([second, origin])})).origins, [origin, second]);
  const ids = await Promise.all(tabs.map(tab => send({op:'observe'}, tab)));
  assert.ok(ids[0] && ids[1] && ids[0] !== ids[1]);
  const fields = await popup();
  assert.ok(fields.status.textContent.includes(`2 origins (${origin}, ${second})`));
  assert.equal(fields.disconnect.disabled, false);
  const single = JSON.stringify({format:'regen.pair/1', origin, port:9000, token});
  await send({op:'connect', code:single});
  assert.deepEqual(revoked, [[0, ids[0]]]);
  assert.equal(await send({op:'observe'}, tabs[1]), ids[1]);
  const next = await send({op:'observe'}, tabs[0]);
  assert.notEqual(next, ids[0]);
  fields.disconnect.click({isTrusted:true});
  await new Promise(setImmediate);
  assert.equal(fields.disconnect.disabled, true);
  assert.deepEqual(revoked.slice(1), [[0, next], [1, ids[1]]]);
  assert.equal(storage.pairs, undefined);
  assert.deepEqual((await send({op:'status'})).origins, []);
});

test('reject malformed or over-capacity codes atomically and serialize concurrent additions', async () => {
  const {send} = inspector();
  const connect = code => send({op:'connect', code});
  const all = Array.from({length:16}, (_, i) => `http://127.0.0.1:${10000+i}`);
  for (const bad of [code([]), code([origin, origin]), code([...all, origin]), code(['http://127.0.0.1:8999']),
    code([origin, 'https://127.0.0.1:8000']), code([origin + '/']), code([[origin]]),
    code([origin]).replace('{', '{"port":9000,'), code([origin]) + ' '.repeat(1024)]) {
    assert.equal((await connect(bad)).invalid, true);
  }
  await Promise.all([connect(code(all.slice(0,8))), connect(code(all.slice(8)))]);
  assert.deepEqual((await send({op:'status'})).origins, all);
  assert.equal((await connect(code([origin]))).full, true);
  assert.deepEqual((await connect(code(all))).origins, all);
});

test('one link pairs two tabs and dispatches concurrent selections by verified frame origin', async t => {
  const {send, tabs} = inspector();
  const calls = [];
  let release;
  const waiting = new Promise(resolve => release = resolve);
  const guides = new Map([origin, second].map(key => [key, {async locate(data, control) {
    assert.equal(data.origin, key);
    calls.push(key);
    if (key === second) release();
    await waiting;
    control.check();
  }}]));
  const bridge = await listen(guides);
  t.after(() => bridge.close());
  const link = new URL(bridge.link());
  const page = await (await fetch(link)).text();
  assert.ok(page.includes(origin) && page.includes(second));
  assert.equal(await send({op:'redeem', nonce:link.hash.slice(1)}, {url:link.href}), origin);
  const session = JSON.parse(bridge.pairing);
  assert.equal(session.format, 'regen.pair/2');
  assert.deepEqual(session.origins, [origin, second]);
  const select = async tab => send({op:'select', id:await send({op:'observe'}, tab), pathname:'/',
    sha256:token, dom_sha256:token, bytes:20, path:[0], tag:'p', mode:'content', attachment:'exact'}, tab);
  assert.deepEqual(await Promise.all(tabs.map(select)), ['opened', 'opened']);
  assert.deepEqual(calls.sort(), [origin, second]);
  const stale = new URL(bridge.link());
  guides.delete(second);
  bridge.update(guides);
  assert.equal((await redeem(stale)).status, 401);
  assert.equal(JSON.parse(bridge.pairing).format, 'regen.pair/1');
  assert.equal(await select(tabs[1]), 'invalid');
  assert.equal(await select(tabs[0]), 'opened');
  const single = new URL(bridge.link());
  assert.equal(await send({op:'redeem', nonce:single.hash.slice(1)}, {url:single.href}), origin);
});

const fs = require('node:fs/promises');
const http = require('node:http');
const { once } = require('node:events');
const { randomBytes } = require('node:crypto');
const { createRequire } = require('node:module');
const root = process.env.REGEN_VSIX_ROOT;
const { digest } = require(join(root, 'local.js'));
const { authorize } = require(join(root, 'navigation.js'));

function trackCatalogs(t) {
  const kernel = require(join(root, 'kernel/inspector.js'));
  const catalogs = [];
  function read_catalog(bytes) {
    const catalog = kernel.read_catalog(bytes);
    t.mock.method(catalog, 'free');
    catalogs.push(catalog);
    return catalog;
  }
  return {kernel:{...kernel, read_catalog}, catalogs};
}

// Load the installed extension with just the desktop API and poll clock supplied by the test.
function desktop(t, folders) {
  const commands = {}, links = [], prompts = [], errors = [], state = new Map(), subscriptions = [];
  let tick, clipboard, ready;
  const opened = new Promise(resolve => ready = resolve);
  const vscode = {
    commands:{registerCommand(id, fn) { commands[id] = fn; }},
    Position:class {constructor(line,character) {Object.assign(this,{line,character});}},
    Range:class {constructor(start,end) {Object.assign(this,{start,end});}},
    WorkspaceEdit:class {replace(uri,range,text) {Object.assign(this,{uri,range,text});}},
    workspace:{textDocuments:[],isTrusted:true, workspaceFolders:folders.map(fsPath => ({uri:{scheme:'file', fsPath}})),
      onDidChangeWorkspaceFolders() {}},
    UIKind:{Desktop:1}, Uri:{parse:value => new URL(value)},
    window:{
      async showWarningMessage(title, {detail}, first) { prompts.push(detail); return first; },
      async showErrorMessage(message) { errors.push(message); ready(); },
      async showInformationMessage() {}
    },
    env:{uiKind:1, clipboard:{async writeText(value) { clipboard = value; }},
      async openExternal(url) { links.push(url); ready(); return true; }}
  };
  const entry = join(root, 'extension.js'), load = createRequire(entry), host = {};
  const init = vm.runInThisContext(`(function(module, require, setInterval, clearInterval) {
    ${readFileSync(entry, 'utf8')}
  })`);
  init(host, name => name === 'vscode' ? vscode : load(name),
    fn => { tick = fn; return {}; }, () => tick = undefined);
  const context = {subscriptions, workspaceState:{get:key => state.get(key), update:(key, value) => state.set(key, value)}};
  t.after(() => subscriptions.forEach(item => item?.dispose()));
  return {...host.exports, context, commands, links, prompts, errors, state, opened, poll:() => tick(),
    workspace:vscode.workspace, get polling() { return !!tick; },
    async session() { await commands['regen.copyPairing'](); return JSON.parse(clipboard); }};
}

test('mixed workspaces skip discovery quietly and refuse explicit attachment', {skip:!POSIX_PAIRING}, async t => {
  const host = desktop(t, [__dirname]);
  host.workspace.workspaceFolders.push({uri:{scheme:'virtual'}});
  host.activate(host.context);
  assert.deepEqual(host.errors, []);
  assert.equal(host.polling, false);
  for (const id of ['regen.attach', 'regen.attachRunning']) {
    await host.commands[id]();
    assert.match(host.errors.pop(), /trusted local folder/);
  }
});

async function workspace(t) {
  const tmpBase = await fs.realpath(require('node:os').tmpdir());
  const parent = await fs.mkdtemp(join(tmpBase, 'regen-workspace-'));
  t.after(() => fs.rm(parent, {recursive:true, force:true}));
  const folders = ['regen', 'foundation', 'cert'].map(name => join(parent, name));
  for (const folder of folders) await fs.mkdir(folder);
  return {parent, folders};
}

async function marker(t, host, folder, origin, alias = false) {
  const name = 'regen-2.1.' + randomBytes(4).toString('hex');
  const work = join(await fs.realpath('/tmp'), name);
  const recorded = alias ? join('/tmp', name) : work;
  await fs.mkdir(work);
  t.after(() => fs.rm(work, {recursive:true, force:true}));
  const path = host.markerPath(folder);
  await fs.writeFile(join(work, 'attach'), `${recorded}\n${origin}\n${process.pid}\n`, {mode:0o600});
  await fs.link(join(work, 'attach'), path);
  t.after(() => fs.rm(path, {force:true}));
  const reportRoot = join(work, 'guide');
  return {path, origin, reportRoot, catalog:join(reportRoot, 'editor-session.json')};
}

test('parent and multiple roots find the same unique live markers and skip excluded children', {skip:!POSIX_PAIRING}, async t => {
  const {parent, folders} = await workspace(t);
  const host = desktop(t, folders);
  const first = await marker(t, host, folders[0], second, true);
  await marker(t, host, folders[1], origin);
  await marker(t, host, folders[2], origin);
  for (const name of ['.hidden', 'node_modules', 'target']) await fs.mkdir(join(parent, name));
  await fs.symlink(folders[0], join(parent, 'link'));
  assert.deepEqual(await host.candidateFolders([parent]), new Set([parent, ...folders]));
  for (const roots of [[parent], folders, [parent, ...folders]]) {
    const guides = await host.runningGuides(roots);
    assert.deepEqual(guides.map(guide => guide.origin), [origin, second]);
    assert.equal(guides[1].catalog, first.catalog);
  }
  assert.equal(first.path, await fs.realpath(first.path));
  const original = join(first.reportRoot, '..', 'attach');
  await fs.unlink(first.path);
  await fs.symlink(original, first.path);
  assert.equal((await host.runningGuides(folders)).length, 1);
  await fs.unlink(first.path);
  await fs.link(original, first.path);
  await fs.chmod(first.path, 0o644);
  assert.equal((await host.runningGuides(folders)).length, 1);
  await fs.unlink(first.path);
  await fs.writeFile(first.path, `/tmp/regen-2.1.abcdefgh\n${second}\n${process.pid}\n`, {mode:0o600});
  assert.equal((await host.runningGuides(folders)).length, 1);
  for (let i=0; i<65; i++) await fs.mkdir(join(parent, 'project-' + i));
  assert.equal((await host.candidateFolders([parent])).size, 65);
});

async function liveGuide(t, host, folder, resource, session_id, serve) {
  const generation = session_id + '-1';
  function status(request, response) {
    assert.equal(request.url, '/__regen/status.json');
    response.end(JSON.stringify({format:'regen.service-status/1', session_id, generation, kind:'development',
      last_good:generation, attempt:1, latest_attempt:'installed', diagnostic:'complete_inventory',
      last_installed:{build_id:generation, entry:`/g/${generation}/`, inventory_sha256:token}}));
  }
  const server = http.createServer(serve ?? status);
  server.listen(0, '127.0.0.1');
  t.after(() => server.close());
  await once(server, 'listening');
  const preview = await marker(t, host, folder, 'http://127.0.0.1:' + server.address().port);
  const info = structuredClone(require('./markdown.json').catalog);
  Object.assign(info, {session_id, generation});
  info.source_roots[0].path = folder;
  if (resource !== folder) info.source_roots.push({id:'shared', path:resource});
  info.report = {root:preview.reportRoot, path:`generations/${generation}/guide/regen-site.json`, sha256:digest('{}')};
  await fs.mkdir(join(preview.reportRoot, 'generations', generation, 'guide'), {recursive:true});
  await fs.writeFile(join(preview.reportRoot, info.report.path), '{}');
  await fs.writeFile(preview.catalog, JSON.stringify(info));
  return preview;
}

test('custom live sessions require every resource root under some workspace folder', {skip:!POSIX_PAIRING}, async t => {
  const {parent, folders} = await workspace(t);
  const guide = await liveGuide(t, desktop(t, folders), folders[1], folders[0], 'foundation');
  const {kernel, catalogs} = trackCatalogs(t);
  const check = folders => authorize(kernel, {...guide, folders, running:true});
  await assert.rejects(check([folders[1]]), /resource roots/);
  assert.equal(catalogs[0].free.mock.callCount(), 1);
  assert.equal(typeof await check(folders), 'function');
  assert.equal(typeof await check([parent]), 'function');
});

test('a pending status read refuses a superseded catalog before calling WASM', {skip:!POSIX_PAIRING}, async t => {
  const {folders} = await workspace(t);
  const {kernel, catalogs} = trackCatalogs(t);
  const pending = Promise.withResolvers();
  let hold = true;
  const guide = await liveGuide(t, desktop(t, folders), folders[0], folders[0], 'guide', (_, response) => {
    if (!hold) return response.writeHead(503).end();
    response.write('{');
    pending.resolve(response);
  });
  const locate = await authorize(kernel, {...guide, folders});
  const status = t.mock.method(catalogs[0], 'check_status');
  const first = locate.inspect({});
  const response = await Promise.race([pending.promise, first]);
  hold = false;
  const next = JSON.parse(await fs.readFile(guide.catalog));
  next.generation = 'guide-2';
  next.report.path = 'generations/guide-2/guide/regen-site.json';
  await fs.mkdir(join(guide.reportRoot, 'generations/guide-2/guide'), {recursive:true});
  await fs.writeFile(join(guide.reportRoot, next.report.path), '{}');
  await fs.writeFile(guide.catalog, JSON.stringify(next));
  await assert.rejects(locate.inspect({}), /live guide is not current/);
  assert.equal(catalogs[0].free.mock.callCount(), 1);
  response.end('}');
  await assert.rejects(first, /catalog or its roots changed/);
  assert.equal(status.mock.callCount(), 0);
});

test('watcher pairs once, follows launches and stops, and retains manual attachments', {
  skip:!POSIX_PAIRING, timeout:10000
}, async t => {
  const {folders} = await workspace(t);
  const host = desktop(t, folders);
  const a = await liveGuide(t, host, folders[0], folders[0], 'regen');
  const b = await liveGuide(t, host, folders[1], folders[0], 'foundation');
  host.activate(host.context);
  await host.opened;
  assert.deepEqual(host.errors, []);
  const initial = await host.session();
  assert.deepEqual(initial.origins, [a.origin, b.origin].sort());
  assert.equal(host.prompts.length, 1);
  assert.ok(host.prompts[0].includes(a.catalog) && host.prompts[0].includes(b.catalog));
  assert.deepEqual([...host.state.values()], [digest(folders.slice().sort().join('\0'))]);
  await host.poll();
  assert.equal(host.links.length, 1);
  const c = await liveGuide(t, host, folders[2], folders[0], 'cert');
  await host.poll();
  assert.equal(host.links.length, 2);
  assert.equal(host.prompts.length, 1);
  const expanded = await (await redeem(host.links[1])).json();
  assert.equal(expanded.origins[0], c.origin);
  assert.equal(expanded.token, initial.token);
  assert.equal(expanded.port, initial.port);
  await host.commands['regen.attach']({origin, catalog:a.catalog, reportRoot:a.reportRoot});
  assert.equal((await host.session()).origins.length, 4);
  await fs.unlink(a.path);
  await host.poll();
  assert.deepEqual((await host.session()).origins.sort(), [origin, b.origin, c.origin].sort());
  await host.commands['regen.detach']();
  await host.poll();
  assert.equal(host.links.length, 2);
  await assert.rejects(redeem(host.links[1]), /fetch failed/);
  assert.deepEqual(host.errors, []);
});

async function markdownHost(t, text) {
  const {parent, folders:[folder]} = await workspace(t);
  const source = {id:'guide', root:'src', path:'guide.md', format:'commonmark', sha256:digest(text)};
  const catalog = join(parent, 'editor-session.json');
  await fs.writeFile(join(folder, source.path), text);
  await fs.writeFile(catalog, JSON.stringify({source_roots:[{id:'src', path:folder}], sources:[source],
    site_id:'guide', report:{root:parent, path:'regen-site.json', sha256:digest('{}')}}));
  for (const name of ['regen-site.json','page.json']) await fs.writeFile(join(parent, name), '{}');
  const page = {
    stale:() => false, free() {},
    locate:() => JSON.stringify([{artifact:source.id, bytes:text.length, sha256:source.sha256}]),
    edit_choices:() => JSON.stringify([{role:'markdown', byte_start:0, byte_end:text.length,
      range:{start:{line:0}, end:{line:0}}}])
  };
  const kernel = {
    byte_limit:() => 65536, read_catalog:data => ({proposals:() => data.toString()}),
    Site:{observed:() => ({id:() => 'guide', shard:() => 'page.json', digest:() => digest('{}'),
      size:() => 2, free() {}, bind_editor:() => page})}
  };
  return authorize(kernel, {catalog, reportRoot:parent, folders:[folder]});
}

test('read-only Markdown inspection withholds source and rejects edits', async t => {
  const locate = await markdownHost(t, 'See [text][ref].');
  for (const tag of ['p', 'section']) {
    const request = {mode:'content', path:[0], tag};
    const result = await locate.inspect(request);
    assert.deepEqual(result, {editable:false, file:'guide.md', line:1, pointer:null, readOnlyReason:result.readOnlyReason});
    assert.match(result.readOnlyReason, tag === 'p' ? /reference links/ : /text block/);
    await assert.rejects(locate.edit(request), {message:result.readOnlyReason});
  }
});

async function staticSite(t) {
  const {parent, folders} = await workspace(t);
  const {original} = require('./case.json');
  const file = join(folders[0], 'source.json'), catalog = join(parent, 'editor-session.json');
  await fs.mkdir(join(parent, 'regen-site-pages'));
  await fs.writeFile(file, original, {mode:0o640});

  function output(destination, data, profile) {
    const id = 'site-' + digest(destination);
    return {destination, artifact:{id, role:id, bytes:Buffer.byteLength(data), profile, sha256:digest(data),
      media_type:destination.endsWith('html') ? 'text/html' : 'application/json', display_name:null}};
  }
  async function build(generation) {
    const {body, report, source, profile} = structuredClone(require('./case.json'));
    const data = await fs.readFile(file);
    const html = `<a href="/">${JSON.parse(data).name}</a>`;
    const delta = data.length - source.bytes;
    source.bytes = data.length;
    source.sha256 = digest(data);
    body.spans[0][2] += delta;
    body.spans[1][1] += delta;
    body.spans[1][2] += delta;
    body.configuration = report.configuration = {...source, id:'configuration'};
    body.sources = [[source.id, source.sha256]];
    body.profiles = [source.profile];
    body.page.context_artifact = source;
    body.page.dom_sha256 = digest('dom:' + html);
    const shard = output('regen-site-pages/home-de.json', JSON.stringify(body), profile);
    report.payloads = [output('index.html', html, source.profile), shard];
    report.page_reports[0].report = shard;
    report.resources = [{logical_name:'source.json', kind:'data', artifact:source}];
    await fs.writeFile(join(parent, 'index.html'), html);
    await fs.writeFile(join(parent, shard.destination), JSON.stringify(body));
    await fs.writeFile(join(parent, 'regen-site.json'), JSON.stringify(report));
    await fs.writeFile(catalog + '.next', JSON.stringify({format:'regen.editor-session/2', session_id:'test', generation,
      live:false, site_id:'sample', source_roots:[{id:'src', path:folders[0]}],
      sources:[{id:'de', root:'src', path:'source.json', format:'json', sha256:source.sha256}],
      report:{root:parent, path:'regen-site.json', sha256:digest(JSON.stringify(report))}}));
    await fs.rename(catalog + '.next', catalog);
    return {op:'inspect', pathname:'/', sha256:digest(html), bytes:Buffer.byteLength(html),
      dom_sha256:body.page.dom_sha256, path:[0,0], tag:'a', mode:'content', attachment:'exact'};
  }
  return {parent, folders, file, catalog, original, build, inspect:await build('test-1')};
}

async function pairedSite(t) {
  const site = await staticSite(t);
  const host = desktop(t, [site.parent]);
  host.activate(host.context);
  await host.commands['regen.attach']({origin, catalog:site.catalog, reportRoot:site.parent});
  assert.deepEqual(host.errors, []);
  const session = await host.session();
  const {send, tabs:[tab]} = inspector();
  await send({op:'connect', code:JSON.stringify(session)});
  site.inspect.id = await send({op:'observe'}, tab);
  return {...site, host, session, send, tab};
}

test('paired edits bind the original JSON span, reject conflicts and save without reveal', async t => {
  const {parent, original, file, host, session, send, tab, inspect} = await pairedSite(t);
  const descriptor = await send(inspect, tab);
  assert.equal(descriptor?.editable, true, JSON.stringify(descriptor));
  assert.equal(descriptor.file, 'regen/source.json');
  assert.equal(descriptor.pointer, '/name');
  assert.equal(descriptor.sourceSlice, '"Tom"');
  assert.equal(JSON.stringify(descriptor).includes(parent), false);
  const replacement = JSON.stringify('𝄞 {a: [1]} "x":\n\\');
  const save = {...inspect, op:'save', artifact:'de', source_sha256:digest(original), byte_start:8, byte_end:13, replacement};
  assert.equal(await send({...save, id:'expired'}, tab), null);
  const {op, id, ...fields} = save;
  const raw = JSON.stringify({format:'regen.edit/1', origin, ...fields});
  for (const body of [raw.replace('{', '{"byte_start":8,'), raw.replace('{', '{"extra":0,')]) {
    const response = await fetch('http://127.0.0.1:' + session.port + '/edit', {method:'POST', body,
      headers:{'Content-Type':'application/json', Authorization:'Bearer ' + session.token}});
    assert.equal(response.status, 400);
  }
  for (const bad of [{byte_start:7}, {byte_end:14}, {source_sha256:token}, {artifact:'other'}, {replacement:'5'}]) {
    assert.equal((await send({...save, ...bad}, tab)).status, 409);
  }
  const doc = {uri:{scheme:'file', fsPath:file}, isDirty:true, getText:() => original};
  host.workspace.textDocuments.push(doc);
  assert.match((await send(save, tab)).reason, /unsaved/);
  host.workspace.textDocuments.pop();
  assert.equal(await fs.readFile(file, 'utf8'), original);
  const updated = original.replace('"Tom"', replacement);
  assert.equal((await send(save, tab)).sha256, digest(updated));
  assert.equal(await fs.readFile(file, 'utf8'), updated);
  assert.equal((await fs.stat(file)).mode & 0o777, 0o640);
  assert.equal((await send(save, tab)).status, 409);
  await fs.writeFile(file, original);
  doc.isDirty = false;
  host.workspace.textDocuments.push(doc);
  host.workspace.applyEdit = async edit => {
    assert.equal(edit.uri, doc.uri);
    assert.deepEqual([edit.range.start.character, edit.range.end.character], [8,13]);
    doc.save = async () => { await fs.writeFile(file, original.replace('"Tom"', edit.text)); return true; };
    return true;
  };
  assert.equal((await send(save, tab)).saved, true);
  assert.equal(await fs.readFile(file, 'utf8'), updated);
});

test('one static pairing traces and edits the rebuilt page with its new source range', async t => {
  const {build, file, host, send, tab, inspect} = await pairedSite(t);
  async function edit(page, generation, before, after) {
    const d = await send(page, tab);
    assert.equal(d.editable, true, JSON.stringify(d));
    assert.equal(d.generation, generation);
    assert.equal(d.live, false);
    assert.equal(d.pointer, '/name');
    assert.equal(d.sourceSlice, JSON.stringify(before));
    assert.equal(d.sourceSha256, digest(await fs.readFile(file)));
    const result = await send({...page, op:'save', artifact:d.artifact, source_sha256:d.sourceSha256,
      byte_start:d.byteStart, byte_end:d.byteEnd, replacement:JSON.stringify(after)}, tab);
    assert.equal(result.saved, true, JSON.stringify(result));
    assert.equal(result.generation, generation);
    assert.equal(result.live, false);
    assert.equal(await fs.readFile(file, 'utf8'), JSON.stringify({name:after, other:'Hi'}));
  }
  await edit(inspect, 'test-1', 'Tom', 'Grace');
  const rebuilt = await build('test-2');
  assert.notEqual(rebuilt.sha256, inspect.sha256);
  assert.equal(await send({op:'observe'}, tab), inspect.id);
  await edit({...rebuilt, id:inspect.id}, 'test-2', 'Grace', 'Ada');
  assert.equal(host.prompts.length, 1);
  assert.deepEqual(host.errors, []);
});

test('a source ID cannot move to another file after a build omits it', async t => {
  const {parent, folders, file, catalog, inspect} = await staticSite(t);
  const kernel = require(join(root, 'kernel/inspector.js'));
  const info = JSON.parse(await fs.readFile(catalog));
  const a = {...info.sources[0], id:'a'};
  info.sources[0].path = 'stable.json';
  await fs.copyFile(file, join(folders[0], 'stable.json'));
  await fs.copyFile(file, join(folders[0], 'other.json'));
  const write = (generation, ...extra) => fs.writeFile(catalog,
    JSON.stringify({...info, generation, sources:[...info.sources, ...extra]}));
  await write('gen-1', a);
  const locate = await authorize(kernel, {catalog, reportRoot:parent, folders});
  await write('gen-2');
  assert.equal((await locate.inspect(inspect)).generation, 'gen-2');
  await write('gen-3', {...a, path:'other.json'});
  await assert.rejects(locate.inspect(inspect), /catalog or its roots changed/);
  await write('gen-3', a);
  assert.equal((await locate.inspect(inspect)).generation, 'gen-3');
});

test('overlapping refreshes free the losing catalog and retain only the winning bindings', async t => {
  const {parent, folders, catalog, inspect} = await staticSite(t);
  const {kernel, catalogs} = trackCatalogs(t);
  const info = JSON.parse(await fs.readFile(catalog));
  const write = (generation, path) => fs.writeFile(catalog, JSON.stringify({...info, generation,
    sources:[...info.sources, {...info.sources[0], id:'new', path}]}));
  const locate = await authorize(kernel, {catalog, reportRoot:parent, folders});

  // Hold the first candidate at its index read until the second commits.
  const blocked = Promise.withResolvers(), resume = Promise.withResolvers();
  const open = fs.open;
  const pause = t.mock.method(fs, 'open', async (file, ...args) => {
    if (file === join(parent, info.report.path)) {
      pause.mock.restore();
      blocked.resolve();
      await resume.promise;
    }
    return open(file, ...args);
  });
  await write('gen-2', 'loser.json');
  const first = locate.inspect(inspect);
  await Promise.race([blocked.promise, first]);
  try {
    await write('gen-3', 'winner.json');
    assert.equal((await locate.inspect(inspect)).generation, 'gen-3');
  } finally {
    resume.resolve();
  }
  await assert.rejects(first, /catalog or its roots changed/);
  assert.deepEqual(catalogs.map(c => c.free.mock.callCount()), [1, 1, 0]);
  assert.equal((await locate.inspect(inspect)).generation, 'gen-3');
  await write('gen-4', 'loser.json');
  await assert.rejects(locate.inspect(inspect), /catalog or its roots changed/);
});

test('static refresh rejects changed authority and keeps the previous catalog through a partial rebuild', async t => {
  const {parent, folders, catalog, inspect} = await staticSite(t);
  const kernel = require(join(root, 'kernel/inspector.js'));
  const info = JSON.parse(await fs.readFile(catalog));
  info.source_roots.push({id:'other', path:folders[1]}, {id:'outside', path:folders[2]});
  const write = data => fs.writeFile(catalog, JSON.stringify(data));
  await write(info);
  const locate = await authorize(kernel, {catalog, reportRoot:parent, folders:folders.slice(0,2)});
  const target = await locate(inspect, choices => choices[0]);
  for (const [field, mutate] of Object.entries({
    live: c => c.live = true,
    'live catalog': c => {
      c.live = true;
      c.report.path = 'generations/test-1/guide/regen-site.json';
    },
    format: c => c.format = 'regen.editor-session/3',
    session_id: c => c.session_id = 'other',
    site_id: c => c.site_id = 'other',
    'report.root': c => c.report.root = folders[0],
    'report.path': c => c.report.path = 'other/regen-site.json',
    source_roots: c => c.source_roots.pop(),
    'source_roots.path': c => c.source_roots[0].path = parent,
    'source.root': c => c.sources[0].root = 'other',
    'source.path': c => c.sources[0].path = 'other.json',
    empty: c => c.sources = [],
    unapproved: c => Object.assign(c.sources[0], {id:'other', root:'outside'})
  })) {
    const next = structuredClone(info);
    mutate(next);
    await write(next);
    await assert.rejects(locate.inspect(inspect), /catalog or its roots changed/, field);
  }
  const next = {...info, generation:'test-2'};
  await write({...next, report:{...info.report, sha256:digest('pending')}});
  await assert.rejects(locate.inspect(inspect), /preview differs from the report/);
  await write(info);
  await target.checkFresh();
  assert.equal((await locate.inspect(inspect)).sourceSlice, '"Tom"');

  await write(next);
  let checks = 0;
  await assert.rejects(locate.inspect(inspect, {check() {
    if (++checks === 2) throw Error('cancelled');
  }}), /cancelled/);
  await write(info);
  await target.checkFresh();
});

const {elementHierarchy, canEditDescriptor, prepareEditBindings, serializeEditedElement} = require('../extension/wysiwyg');
function node(localName, ...children) {
  const childNodes = children.map(child => typeof child === 'string'
    ? {nodeType:3, data:child, textContent:child} : child);
  const el = {nodeType:1, localName, childNodes, firstChild:childNodes[0],
    classList:{contains:name => el.attrs?.class?.split(/\s+/).includes(name)},
    matches(selector) {
      return selector.split(/, */).some(name => name === localName ||
        (name === 'a.regen-term-ref' && localName === 'a' && this.attrs?.class === 'regen-term-ref'));
    },
    closest(selector) { return this.matches(selector) ? this : this.parentElement?.closest(selector); },
    querySelectorAll(selector) {
      return childNodes.flatMap(child => child.nodeType === 1 ?
        [...(child.matches(selector) ? [child] : []), ...child.querySelectorAll(selector)] : []);
    },
    querySelector(selector) { return this.querySelectorAll(selector)[0]; },
    hasAttribute(key) { return this.getAttribute(key) !== null; },
    getAttribute(key) { return this.attrs?.[key] ?? null; },
    get textContent() { return childNodes.map(child => child.textContent).join(''); }};
  for (const child of childNodes) child.parentElement = el;
  return el;
}
const markdown = sourceSlice => ({role:'markdown', editable:true, sourceSlice});
const serialize = (el, slice) => serializeEditedElement(el, markdown(slice));
function bind(el, slice) {
  const descriptor = markdown(slice);
  assert.equal(canEditDescriptor(descriptor, el), true);
  const bindings = prepareEditBindings(el, descriptor);
  return () => serializeEditedElement(el, descriptor, bindings);
}

test('breadcrumbs start at the nearest content root and retain full ancestor references', () => {
  const target = node('p'), section = node('section', target);
  section.id = 'usage';
  node('main', node('article', node('div', node('div', node('div', section)))));
  const chain = elementHierarchy(target);
  assert.deepEqual(chain.map(s => s.label), ['article','…','section#usage','p']);
  assert.equal(chain[2].element, section);
  assert.equal(elementHierarchy(target, null, true).length, 6);
  assert.equal(canEditDescriptor(markdown('- text'), node('li', target)), false);
  assert.equal(canEditDescriptor(markdown('- text'), node('li', 'text')), true);
});

test('headings, continuations, tight lists and table cells keep their Markdown boundaries', () => {
  for (let n = 1; n <= 6; n++) {
    const prefix = '#'.repeat(n) + '  ';
    assert.equal(serialize(node('h'+n, 'new'), prefix+'old ##\r\n'), prefix+'new ##\r\n');
  }
  for (const underline of ['===','---']) {
    assert.equal(serialize(node(underline === '===' ? 'h1' : 'h2', 'new'), 'old\n'+underline), 'new\n'+underline);
  }
  const lines = node('p', 'one', node('br'), 'two');
  assert.equal(serialize(lines, 'x\r\n> y\r\n'), 'one  \r\n> two\r\n');
  assert.equal(serialize(lines, 'x\n    y'), 'one  \n    two');
  assert.equal(serialize(node('li','new'), '  12)  old\n\n'), '  12)  new\n\n');
  for (const tag of ['td','th']) {
    assert.equal(serialize(node(tag, 'x|y ', node('code','a|b')), '  old\t'), '  x\\|y `a\\|b`\t');
    assert.equal(serialize(node(tag, 'x'), 'old'), ' x ');
    assert.equal(bind(node(tag), ' ')(), ' ');
    assert.equal(serialize(node(tag), ' old \r\n'), ' \r\n');
    assert.equal(serialize(node(tag, 'new'), ' '), ' new ');
  }
});

test('direct inline edits inherit single-line and pipe rules without adding cell padding', () => {
  for (const tag of ['td','th','h2']) {
    const pipe = tag === 'h2' ? '|' : '\\|';
    const strong = node('strong', 'a|b\nc', node('br'), 'd');
    const code = node('code', 'a|b\nc');
    const link = Object.assign(node('a','a',node('br'),'b'), {attrs:{href:'guide/'}});
    node(tag, node('em', strong, code, link));
    assert.equal(serialize(strong, '**old**'), '**a'+pipe+'b c d**');
    assert.equal(serialize(code, '`old`'), '`a'+pipe+'b c`');
    assert.equal(bind(link, '[old](guide.md)')(), '[a b](guide.md)');
  }
  assert.equal(serialize(node('td',node('code','x\\|y\\\\|z')), 'old'), ' `x\\|y\\\\\\|z` ');
});

test('inline formatting preserves relative addresses, delimiters and whitespace', () => {
  const link = Object.assign(node('a','label'), {attrs:{href:'../info'}, href:'https://example.org/info'});
  const image = Object.assign(node('img'), {attrs:{alt:'logo', src:'logo.png'}});
  assert.equal(serialize(node('p', node('b',' bold '), node('i','word'), '\u00a0', node('s','gone'), link, image), 'x'),
    ' **bold** *word* ~~gone~~[label](../info)![logo](logo.png)');
  assert.equal(serialize(node('p','*_`[]<'), 'x'), '\\*\\_\\`\\[\\]\\<');
  assert.equal(serialize(node('em',' italic '), '_a_'), ' _italic_ ');
  assert.equal(serialize(node('strong',' strong '), '__a__'), ' __strong__ ');
  assert.equal(serialize(node('del','gone'), '~~old~~'), '~~gone~~');
  assert.equal(bind(link, '[old](../info "Title")')(), '[label](../info "Title")');
  assert.equal(serialize(link, '[old](other "Title")'), '[label](../info)');
  const auto = Object.assign(node('a','https://example.org'), {attrs:{href:'https://example.org'}});
  assert.equal(bind(auto, '<https://example.org>')(), '<https://example.org>');
  for (const bad of ['<!-- include -->','[use][ref]', '[ref]: url']) assert.throws(() => serialize(node('p','x'), bad));
  assert.throws(() => serialize(node('p',node('font','text')), 'text'), /Unsupported/);
  assert.throws(() => serialize(node('p',node('script','text')), 'text'), /Unsupported/);
});

test('source destinations follow their original nodes through text edits and URL changes', () => {
  const link = Object.assign(node('a','label'), {attrs:{href:'../assumptions/index.html#id'}});
  const image = Object.assign(node('img'), {attrs:{alt:'logo', src:'../assets/logo.png'}});
  const file = Object.assign(node('a','file'), {attrs:{href:'../assets/file.pdf'}});
  const dest = '(assumptions.md#id "a ) title")';
  const picture = "![logo](img/a(b).png 'logo')";
  assert.equal(bind(image, picture)(), picture);
  const direct = bind(link, '[label]' + dest);
  const p = node('p', node('code','[fake](url)'), ' ', node('strong',link), image, file);
  const prefix = '`[fake](url)` ';
  const save = bind(p, prefix + '**[label]'+dest+'**'+picture+'[file](<a file.pdf>)');
  link.firstChild.data = 'new';
  assert.equal(direct(), '[new]' + dest);
  assert.equal(save(), prefix + '**[new]'+dest+'**'+picture+'[file](<a file.pdf>)');
  assert.equal(link.attrs.href, '../assumptions/index.html#id');
  link.attrs.href = 'new.md';
  assert.equal(direct(), '[new](new.md)');
  const added = Object.assign(node('a','added'), {attrs:{href:'added.md'}});
  p.childNodes.splice(3, 1, added);
  assert.equal(save(), prefix + '**[new](new.md)**[added](added.md)[file](<a file.pdf>)');
});

test('email and URL autolinks retain their spelling until relabeled', () => {
  for (const raw of ['jt@critx.ai', 'https://example.org/a']) {
    const href = raw.includes('@') ? 'mailto:' + raw : raw;
    const link = Object.assign(node('a',raw), {attrs:{href}});
    const save = bind(node('p', link), '<'+raw+'>');
    assert.equal(save(), '<'+raw+'>');
    link.firstChild.textContent = link.firstChild.data = 'contact';
    assert.equal(save(), '[contact]('+href+')');
  }
});

test('automatic glossary spans preserve the opening paragraph of the guidelines', () => {
  const term = word => Object.assign(node('span', word), {attrs:{class:'regen-term', 'data-term':word}});
  const claim = term('claim');
  const lead = 'Use these guidelines to match verification effort to each change and back every release ';
  const p = node('p', lead, claim, ' with current ', term('evidence'), '.');
  const source = lead + 'claim with current evidence.';
  const save = bind(p, source);
  assert.equal(save(), source);
  claim.firstChild.data = 'statement';
  assert.equal(save(), lead + 'statement with current evidence.');
  assert.equal(canEditDescriptor(markdown('claim'), claim), false);
  assert.equal(bind(node('p', node('span','plain')), 'plain')(), 'plain');
  claim.attrs['data-regen-missing'] = 'attachment';
  assert.equal(canEditDescriptor(markdown(source), p), false);
});

test('inspection and serialization ignore directive and link syntax only inside code', async t => {
  const inline = '[a-z0-9][a-z0-9-]{0,31}';
  const comment = '<!--source note-->';
  const array = '[["A","B"]]';
  const block = '[IO.File]::WriteAllText()\n' + [inline, comment, array, '[fake](url)'].join(' ');
  for (const [el, text] of [
    [node('p', node('code',inline), ' ', node('code',comment), ' ', node('code',array)),
      '`' + inline + '` `' + comment + '` `' + array + '`'],
    [node('code','`' + comment), '`` `' + comment + ' ``'],
    [node('pre',node('code',block+'\n')), '```powershell\n' + block + '\n```'],
    [node('pre',block), '~~~\n' + block + '\n~~~~']
  ]) {
    const host = await markdownHost(t, text);
    const d = await host.inspect({mode:'content', path:[0], tag:el.localName});
    assert.equal(d.editable, true, text);
    assert.equal(bind(el, d.sourceSlice)(), text);
  }
  for (const text of ['\\`<!--real-->`', '``unmatched` [use][ref]', '`ok`\n[ref]: real', '~~~\nx\n~~~\n<!--real-->']) {
    const host = await markdownHost(t, text);
    assert.equal((await host.inspect({mode:'content', path:[0], tag:'p'})).editable, false, text);
    assert.equal(canEditDescriptor(markdown(text), node('p', 'text')), false, text);
  }
});

test('glossary references keep their authored syntax and validate the term and label', async t => {
  const ref = (term, label) => Object.assign(node('a', label),
    {attrs:{href:'glossary/index.html#'+term, class:'regen-term-ref', 'data-term':term}});
  const word = ref('claim','claim'), label = ref('claim','statement'), link = ref('crate','crates');
  const p = node('p', word, ', ', label, ', ', link);
  const text = '[[claim]], [[claim|statement]], [crates](glossary.md#crate)';
  const host = await markdownHost(t, text);
  const d = await host.inspect({mode:'content', path:[0], tag:'p'});
  assert.equal(d.editable, true);
  const save = bind(p, d.sourceSlice);
  assert.equal(save(), text);
  word.firstChild.data = 'assertion';
  label.firstChild.data = 'claim';
  link.firstChild.data = 'crate';
  assert.equal(save(), '[[claim|assertion]], [[claim|claim]], [crate](glossary.md#crate)');
  word.firstChild.data = 'bad|label';
  assert.throws(save, /glossary link syntax/);
  word.firstChild.data = 'claim';
  word.attrs.href = 'other.md';
  assert.equal(save(), '[claim](other.md), [[claim|claim]], [crate](glossary.md#crate)');
  word.attrs['data-term'] = 'other';
  assert.equal(canEditDescriptor(markdown(text), p), false);
});

test('glossary labels reject opening brackets and formatted children', () => {
  const ref = Object.assign(node('a','claim'),
    {attrs:{href:'glossary/index.html#claim', class:'regen-term-ref', 'data-term':'claim'}});
  const save = bind(node('p', ref), '[[claim]]');
  ref.firstChild.data = 'bad[label';
  assert.throws(save, /glossary link syntax/);
  ref.childNodes[0] = node('strong','claim');
  assert.throws(save, /glossary link syntax/);
});

test('masked code cannot close a glossary reference before an authored link', () => {
  const link = Object.assign(node('a','link'), {attrs:{href:'a.html'}});
  const p = node('p','[[note ',node('code',']]'),' ',link);
  const save = bind(p, '[[note `]]` [link](a.md)');
  assert.ok(save().endsWith('[link](a.md)'));
});

test('ambiguous automatic and authored ID labels are read-only', () => {
  const auto = Object.assign(node('a','G1'), {attrs:{href:'#ID-G1'}});
  const authored = Object.assign(node('a','G1'), {attrs:{href:'other.html#ID-G1'}});
  const p = node('p','See ',auto,' and ',authored,'.');
  assert.equal(canEditDescriptor(markdown('See G1 and [G1](other.md#ID-G1).'), p), false);
});

test('automatic ID and glossary links with the same label are read-only', () => {
  const auto = Object.assign(node('a','G1'), {attrs:{href:'#ID-G1'}});
  const glossary = Object.assign(node('a','G1'),
    {attrs:{href:'glossary/index.html#g1', class:'regen-term-ref', 'data-term':'g1'}});
  const authored = Object.assign(node('a','G2'), {attrs:{href:'other.html#ID-G2'}});
  const p = node('p','See ',auto,', ',glossary,', and ',authored,'.');
  const text = 'See G1, [G1](glossary.md#g1), and [G2](other.md#ID-G2).';
  assert.equal(canEditDescriptor(markdown(text), p), false);
});

test('automatic ID links leave plain text and code intact until explicitly relinked', () => {
  const rule = Object.assign(node('a','CX-DOC-CLAIMS'), {attrs:{href:'../docs/index.html#ID-CX-DOC-CLAIMS'}});
  const goal = Object.assign(node('a',node('code','G1')), {attrs:{href:'#ID-G1'}});
  const authored = Object.assign(node('a',node('code','G2')), {attrs:{href:'goals.html#ID-G2'}});
  const text = '(CX-DOC-CLAIMS) [`G2`](goals.md#ID-G2) `G1`';
  const save = bind(node('p','(',rule,') ',authored,' ',goal), text);
  assert.equal(save(), text);
  rule.attrs.href = 'rule.md';
  goal.attrs.href = 'goal.md';
  assert.equal(save(), '([CX-DOC-CLAIMS](rule.md)) [`G2`](goals.md#ID-G2) [`G1`](goal.md)');
});

test('unmatched link mappings are read-only', () => {
  const link = Object.assign(node('a','term'), {attrs:{href:'generated'}});
  assert.equal(canEditDescriptor(markdown('[[term]]'), node('p','term')), false);
  assert.equal(canEditDescriptor(markdown('[term](a)'), node('p','term')), false);
  assert.equal(canEditDescriptor(markdown('![term](a)'), node('p',link)), false);
  assert.equal(canEditDescriptor(markdown('``[term](a)``'), node('p',link)), false);
  assert.equal(canEditDescriptor(markdown('[term](a'), link), false);
  const ticks = '```[fake](a)``` [term](b)';
  assert.equal(bind(node('p',node('code','[fake](a)'), ' ', link), ticks)(), '`[fake](a)` [term](b)');
  const mixed = '~~~md\n[fake](a)\n~~~~\n[term](b)';
  assert.equal(bind(node('p',link), mixed)(), '[term](b)');
  link.attrs.class = 'regen-term-ref';
  for (const el of [link, node('p',link)]) assert.equal(bind(el, '[term](a)')(), '[term](a)');
  assert.equal(canEditDescriptor(markdown('~~~\n[term](a)\n~~~'), node('pre','[term](a)')), true);
});

test('code spans, highlighted fences and scalar strings use plain text', () => {
  assert.equal(serialize(node('code','`x`'), '`old`'), '`` `x` ``');
  assert.equal(serialize(node('code','  '), '`old`'), '`    `');
  const code = node('code', Object.assign(node('span', 'let'), {attrs:{class:'tk-kw'}, children:[]}), ' x;\n');
  const pre = node('pre', code);
  const source = '  ~~~rust\r\n  old\r\n  ~~~~\r\n';
  for (const el of [pre,code]) assert.equal(serialize(el, source), '  ~~~rust\r\n  let x;\r\n  ~~~~\r\n');
  assert.equal(serialize(node('pre','new'), '```js\nold\n```'), '```js\nnew\n```');
  assert.throws(() => serialize(node('pre','~~~'), source), /fence/);
  for (const sourceFormat of ['json','jsonl','yaml','toml']) {
    const d = {sourceFormat, role:'text', valueKind:'string', sourceSlice:'"old"', editable:true};
    assert.equal(serializeEditedElement(node('p','x\u00a0"y"'), d), JSON.stringify('x "y"'));
    assert.equal(canEditDescriptor(d, node('p','different')), false);
    assert.equal(canEditDescriptor(d, node('p','old')), true);
  }
});

// Run the content script's event handlers with a paired, single-block preview.
async function preview(tag, slice, parent, {adopted = false, paired = true, readOnlyReason,
  location = new URL(origin + '/'), saveResult, fetchStatus, globals} = {}) {
  const events = {}, shadow = [], inserted = [];
  const root = {append:(...kids) => shadow.push(...kids), prepend:item => shadow.unshift(item)};
  if (adopted === true) root.adoptedStyleSheets = [];
  else if (adopted) Object.defineProperty(root, 'adoptedStyleSheets', {
    get() {
      if (adopted === 'get') throw Error('Xray access denied');
      return [];
    },
    set() { throw Error('Xray assignment denied'); }
  });
  const rect = {left:20, top:150, bottom:200, width:240, height:50};
  const noop = () => {};
  function part(localName) {
    const el = node(localName);
    Object.defineProperty(el, 'textContent', {value:'', writable:true});
    return Object.assign(el, {dataset:{}, style:{}, classList:{toggle:noop},
      setAttribute:noop, addEventListener(type, fn) { this[type] = fn; },
      prepend:noop, append(...kids) { this.childNodes.push(...kids); },
      replaceChildren() { this.childNodes.length = 0; }, attachShadow:() => root,
      getBoundingClientRect:() => ({width:160, height:60})});
  }
  function block() {
    const el = node(tag, 'text');
    Object.defineProperty(el, 'firstChild', {get:() => el.childNodes[0]});
    return Object.assign(el, {isConnected:true, isEqualNode:() => true, cloneNode:block,
      attributes:[], focus:noop, style:{setProperty:noop}, getBoundingClientRect:() => rect,
      contains:child => child === el || child === el.firstChild,
      replaceChildren(fragment) { el.childNodes.splice(0, el.childNodes.length, ...fragment.childNodes); },
      append(child) { child.parentElement.childNodes.shift(); el.childNodes.push(child); child.parentElement = el; }});
  }
  const target = block();
  if (parent) node(parent, target);
  const selection = {rangeCount:1, getRangeAt() { return this.range; },
    removeAllRanges:noop, addRange(range) { this.range = range; }};
  const window = {location};
  window.parent = window.top = window;
  const document = {defaultView:window, URL:location.href, readyState:'loading', contentType:'text/html',
    childNodes:[target], documentElement:node('html'), createElement:part, createElementNS:(_, tag) => part(tag),
    createDocumentFragment:() => ({childNodes:[], append(child) { this.childNodes.push(child.parentElement.childNodes.shift()); }}),
    createRange:() => ({
      setStart(node, offset) { this.commonAncestorContainer = node; this.offset = offset; },
      selectNodeContents(node) { this.commonAncestorContainer = node; },
      collapse(start) { this.start = start; }, cloneRange() { return this; },
      deleteContents:noop, insertNode:child => inserted.push(child.localName), setStartAfter:noop
    }),
    addEventListener(type, fn) { this.readyState = 'interactive'; fn(); }};
  document.documentElement.append = noop;
  const browser = {runtime:{onMessage:{addListener:noop}, async sendMessage({op}) {
    if (op === 'observe') return paired ? 'paired' : null;
    if (op === 'save') return saveResult;
    return {ok:true, file:'guide.md', ...(readOnlyReason ? {editable:false, readOnlyReason} : markdown(slice))};
  }},
    storage:{sync:{get:async () => ({})}, onChanged:{addListener:noop}}};
  const resolve = {...require('../extension/resolve'), path:() => [0],
    load:async () => ({marker:{isConnected:true}, markerPath:'[0]', page:{paths:() => '[]'}}),
    target:() => ({source:'guide.md', start:0, end:4}),
    domHash:async (_, positions) => { positions?.set(target, 0); return token; }, hash:async () => token,
    observe:() => ({isolate:noop, owner:noop, tainted:() => false, pause:noop, resume:noop})};
  await vm.runInNewContext(readFileSync(join(__dirname, '../extension/content.js'), 'utf8'), {
    CSSStyleSheet:class { replaceSync(text) { this.text = text; } },
    RegenWysiwyg:require('../extension/wysiwyg'), RegenResolve:resolve, document, window, location, browser,
    DOMParser:class { parseFromString() { return document; } }, MutationObserver:class {
      constructor(fn) { this.fn = fn; }
      observe() { events.theme = this.fn; }
      disconnect() { delete events.theme; }
    },
    ResizeObserver:class { observe() {} disconnect() {} }, URL, TextDecoder, TextEncoder, AbortSignal, clearTimeout,
    fetch:async url => url === location.href.split('#', 1)[0]
      ? new Response('text', {headers:{'Content-Type':'text/html'}}) : fetchStatus(url),
    getSelection:() => selection,
    addEventListener:(type, fn) => events[type] = fn, innerWidth:800, innerHeight:600, ...globals
  });
  const fire = (type, options = {}) => events[type]({type, target, isTrusted:true, composedPath:() => [target],
    preventDefault:noop, stopImmediatePropagation:noop, ...options});
  return {fire, target, document, selection, inserted, rect, shadow, root};
}

async function savedPreview(responses, {path = '/news/public-release/?view=all#details', live = false, text = 'edit'} = {}) {
  const location = new URL(path, origin);
  const storage = new Map(), requests = [], cancelled = [], navigations = [], scrolls = [];
  location.reload = () => navigations.push({reload:location.href});
  location.replace = url => navigations.push({replace:url});
  let now = 0;
  const load = () => preview('p', 'text', null, {
    location, saveResult:{ok:true, saved:true, live, generation:'test-1'},
    fetchStatus(url) {
      requests.push(url);
      const data = responses.shift() ?? 404;
      if (typeof data === 'number') return {status:data, body:{cancel:async () => cancelled.push(data)}};
      return Response.json(data);
    },
    globals:{
      performance:{now:() => now}, setTimeout(done, ms) { now += ms; queueMicrotask(done); },
      sessionStorage:{getItem:key => storage.get(key), setItem:(key, value) => storage.set(key, value),
        removeItem:key => storage.delete(key)},
      scrollX:37, scrollY:812, requestAnimationFrame:fn => fn(), scrollTo:(x, y) => scrolls.push([x, y])
    }
  });
  const {fire, target, shadow:[,,bar]} = await load();
  await fire('dblclick', {ctrlKey:true});
  target.firstChild.data = text;
  bar.querySelectorAll('button').find(button => button.textContent === 'Approve & Save').click({isTrusted:true});
  await new Promise(setImmediate);
  assert.equal(bar.childNodes.at(-1).textContent, 'Saved to disk');
  return {load, requests, cancelled, navigations, storage, scrolls, elapsed:now};
}

const installed = build_id => ({latest_attempt:'installed', last_installed:{build_id}});
test('a watched static save reloads even with a fragment and restores scroll once', async () => {
  const building = Array(24).fill({...installed('test-2'), latest_attempt:'building'});
  const page = await savedPreview([503, ...building,
    installed('test-1'), installed('../other'), installed('test-2')]);
  assert.deepEqual(page.requests, Array(building.length + 4).fill(origin + '/__regen/status.json'));
  assert.deepEqual(page.cancelled, [503]);
  assert.deepEqual(page.navigations, [{reload:origin + '/news/public-release/?view=all#details'}]);
  assert.deepEqual(JSON.parse(page.storage.get('regen.inspector.scroll')), {path:'/news/public-release/', x:37, y:812});
  assert.deepEqual(page.scrolls, []);
  await page.load();
  assert.deepEqual(page.scrolls, [[37, 812]]);
  assert.equal(page.storage.size, 0);
});

test('a watched save stops after 12 seconds if the installed build never advances', async () => {
  const page = await savedPreview(Array(40).fill(installed('test-1')));
  assert.equal(page.elapsed, 12000);
  assert.equal(page.requests.length, Math.floor(12000 / 350));
  assert.deepEqual(page.navigations, []);
  assert.equal(page.storage.size, 0);
});

test('a static 404 ends polling and an unchanged save skips the status request', async () => {
  const plain = await savedPreview([404, installed('test-2')]);
  assert.deepEqual(plain.requests, [origin + '/__regen/status.json']);
  assert.deepEqual(plain.cancelled, [404]);
  assert.deepEqual(plain.navigations, []);
  assert.equal(plain.storage.size, 0);
  const unchanged = await savedPreview([installed('test-2')], {text:'text'});
  assert.deepEqual(unchanged.requests, []);
  assert.deepEqual(unchanged.navigations, []);
});

test('a live save rewrites only the current generation prefix', async () => {
  const page = await savedPreview([404, installed('test-2')], {live:true, path:'/g/test-1/guide/?lang=en#part'});
  assert.deepEqual(page.cancelled, [404]);
  assert.deepEqual(page.navigations, [{replace:origin + '/g/test-2/guide/?lang=en#part'}]);
  assert.deepEqual(JSON.parse(page.storage.get('regen.inspector.scroll')), {path:'/g/test-2/guide/', x:37, y:812});
  const other = await savedPreview([installed('test-2')], {live:true});
  assert.deepEqual(other.requests, []);
  assert.deepEqual(other.navigations, []);
});

test('floating bar stays within the viewport for tall and scrolled blocks', async () => {
  const {fire, rect, shadow:[,,bar]} = await preview('p', 'text');
  await fire('dblclick', {ctrlKey:true});
  for (const [top, bottom, expected] of [[150,200,86], [2,80,84], [-500,1200,532], [-200,-100,8], [800,900,532]]) {
    Object.assign(rect, {top, bottom});
    fire('scroll');
    assert.equal(bar.style.top, expected+'px');
  }
});

test('both overlays follow page theme changes and defer to forced colors', async () => {
  const {fire, document, shadow:[style,box,bar]} = await preview('p', 'text');
  document.documentElement.attrs = {'data-theme':'light'};
  await fire('dblclick', {ctrlKey:true});
  assert.equal(bar.dataset.theme, 'light');
  for (const value of ['dark','light','auto',null]) {
    document.documentElement.attrs['data-theme'] = value;
    fire('theme');
    for (const item of [box,bar]) assert.equal(item.dataset.theme, ['light','dark'].includes(value) ? value : undefined);
  }
  assert.match(style.textContent, /prefers-color-scheme:dark.*data-theme="light".*--base:#f5f7fa.*data-theme="dark".*--base:#181c23.*forced-colors:active.*--action:Highlight/s);
});

test('Enter inserts a break only in multiline rich Markdown', async () => {
  for (const [tag, slice, parent] of [['p','text'], ['li','- text'], ['h1','# text'], ['td','text'],
    ['em','*text*','th'], ['strong','**text**','h6'], ['code','`text`','td']]) {
    const {fire, target, inserted} = await preview(tag, slice, parent);
    await fire('dblclick', {ctrlKey:true});
    assert.equal(target.contentEditable, 'true', tag);
    fire('keydown', {key:'Enter'});
    assert.deepEqual(inserted, ['p','li'].includes(tag) ? ['br'] : [], tag);
  }
});

test('the overlay adopts a stylesheet where available without inserting inline styles', async () => {
  const {root, shadow} = await preview('p', 'text', null, {adopted:true});
  assert.deepEqual(shadow.map(item => item.localName), ['div','div']);
  assert.match(root.adoptedStyleSheets[0].text, /forced-colors:active/);
});

test('Xray stylesheet failures preserve overlay styles and event listeners', async () => {
  for (const adopted of ['get', 'set']) {
    const {fire, shadow:[style,,bar]} = await preview('p', 'text', null, {adopted});
    assert.equal(style.localName, 'style');
    assert.match(style.textContent, /forced-colors:active/);
    await fire('click', {ctrlKey:true});
    assert.ok(bar.childNodes.length);
  }
});

test('double-click on an unpaired selection explains how to pair', async () => {
  const {fire, shadow:[,,bar]} = await preview('p', 'text', null, {paired:false});
  await fire('click', {ctrlKey:true});
  await fire('dblclick');
  assert.equal(bar.childNodes.at(-1).textContent, 'Pair with VSCodium to edit and save.');
});

test('double-click on a read-only selection keeps the bar and displays the reason', async () => {
  for (const readOnlyReason of [undefined, 'Open reference links in VSCodium.']) {
    const {fire, shadow:[,,bar]} = await preview('p', '[text][ref]', null, {readOnlyReason});
    await fire('click', {ctrlKey:true});
    await new Promise(setImmediate);
    const status = bar.childNodes.at(-1);
    await fire('dblclick');
    assert.equal(bar.childNodes.at(-1), status);
    assert.equal(status.textContent, readOnlyReason || 'This element cannot be edited inline — choose Open in VSCodium.');
  }
});

test('double-click places the caret in the editable copy and falls back at its end', async () => {
  for (const mode of ['position','range','outside']) {
    const {fire, document, target, selection} = await preview('p', 'text');
    const original = target.firstChild;
    if (mode === 'range') {
      await fire('click', {ctrlKey:true});
      await new Promise(setImmediate);
      let prevented = 0;
      for (const detail of [1,2]) {
        fire('mousedown', {detail, preventDefault:() => prevented++});
        assert.equal(prevented, detail - 1);
      }
      document.caretRangeFromPoint = (x,y) => {
        assert.deepEqual([x,y], [27,160]);
        const range = document.createRange();
        range.setStart(target.firstChild, 2);
        return range;
      };
    } else document.caretPositionFromPoint = (x,y) => {
      assert.deepEqual([x,y], [27,160]);
      return {offsetNode:mode === 'outside' ? original : target.firstChild, offset:2};
    };
    await fire('dblclick', {ctrlKey:mode !== 'range', clientX:27, clientY:160});
    assert.notEqual(original, target.firstChild);
    assert.equal(selection.range.commonAncestorContainer, mode === 'outside' ? target : target.firstChild);
    if (mode === 'outside') assert.equal(selection.range.start, false);
    else assert.equal(selection.range.offset, 2);
  }
});

test('discard drains only edit mutations and leaves original nodes selectable', () => {
  let records = [];
  class Observer {
    observe() {}
    disconnect() {}
    takeRecords() { return records.splice(0); }
  }
  const doc = {addEventListener(){}, createTreeWalker:() => ({nextNode:() => null})};
  const history = require('../extension/resolve').observe(doc, Observer);
  const target = {contains:child => child === target}, sibling = {}, unrelated = {};
  history.pause(target);
  records.push({target, type:'attributes'}, {target, type:'childList', addedNodes:{length:300001}},
    {target:unrelated, type:'characterData'});
  history.resume(false);
  assert.equal(history.tainted(target), false);
  assert.equal(history.tainted(sibling), false);
  assert.equal(history.tainted(unrelated), true);
  history.pause(target);
  history.resume(true);
  assert.equal(history.tainted(target), true);
});
