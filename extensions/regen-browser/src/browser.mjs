// SPDX-License-Identifier: Apache-2.0
import { spawn } from 'node:child_process';
import { mkdir, readdir, realpath, lstat, rm } from 'node:fs/promises';
import { join, isAbsolute } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { CDP } from './cdp.mjs';
import { Failure, need, closed, uint, text, fileIdentity, encode } from './data.mjs';
import { ORIGIN } from './config.mjs';

export const BROWSER_ARGUMENTS = Object.freeze([
  '--headless=new', '--remote-debugging-pipe', '--no-startup-window',
  '--disable-background-networking', '--disable-default-apps', '--disable-sync',
  '--disable-extensions', '--disable-breakpad', '--disable-crash-reporter',
  '--no-first-run', '--no-default-browser-check', '--no-proxy-server',
  '--host-resolver-rules=MAP * ~NOTFOUND', '--metrics-recording-only', '--mute-audio',
]);

export async function checkPolicy(policy, limits, signal = undefined) {
  closed(policy, ['format', 'browser', 'runtime', 'members', 'environment', 'work_root', 'native_policy', 'profile_spool_bytes']);
  need(policy.format === 'regen.browser-launch/1', 'launch_version');
  need(['linux-landlock-seccomp/2', 'macos-seatbelt/5', 'windows-job-trusted/1'].includes(policy.native_policy), 'native_policy');
  need(policy.native_policy === ({ linux: 'linux-landlock-seccomp/2', darwin: 'macos-seatbelt/5', win32: 'windows-job-trusted/1' })[process.platform], 'native_platform', 'unsupported');
  need(process.arch === (process.platform === 'darwin' ? 'arm64' : 'x64'), 'native_platform', 'unsupported');
  // These frozen profiles cannot authorize Chromium's fresh profile/cache writes;
  // macOS also denies fork. Never substitute a weaker or unregistered policy.
  need(process.platform === 'win32', 'native_writable_profile_unavailable', 'unsupported');
  for (const executable of [policy.browser, policy.runtime]) {
    closed(executable, ['path', 'bytes', 'sha256']);
    const observed = await fileIdentity(executable.path, limits.stream_bytes, signal);
    need(observed.bytes === executable.bytes && observed.sha256 === executable.sha256, 'environment_executable_mismatch', 'dependency_incomplete');
  }
  need(await realpath(process.execPath) === policy.runtime.path, 'runtime_path_mismatch', 'dependency_incomplete');
  need(Array.isArray(policy.members) && policy.members.length <= limits.resources, 'runtime_members');
  const names = new Set();
  for (const member of policy.members) {
    closed(member, ['id', 'path', 'kind', 'bytes', 'sha256']); text(member.id, 96);
    need(/^[A-Za-z0-9._-]+$/.test(member.id) && !names.has(member.id), 'runtime_member_id'); names.add(member.id);
    need(['runtime', 'asset', 'import', 'script'].includes(member.kind), 'runtime_member_kind');
    const observed = await fileIdentity(member.path, limits.stream_bytes, signal);
    need(observed.bytes === member.bytes && observed.sha256 === member.sha256, 'environment_member_mismatch', 'dependency_incomplete');
  }
  need(policy.environment && typeof policy.environment === 'object' && !Array.isArray(policy.environment), 'browser_environment');
  need(Object.keys(policy.environment).length <= 16, 'browser_environment_count');
  for (const [key, value] of Object.entries(policy.environment)) {
    need(['SystemRoot', 'WINDIR', 'LANG', 'LC_ALL', 'TZ', 'FONTCONFIG_FILE', 'FONTCONFIG_PATH'].includes(key), 'browser_environment_key'); text(value, 4096);
  }
  need(isAbsolute(policy.work_root) && await realpath(policy.work_root) === policy.work_root, 'canonical_work_root');
  const stat = await lstat(policy.work_root); need(stat.isDirectory() && !stat.isSymbolicLink() && (process.platform === 'win32' || (stat.uid === process.getuid() && (stat.mode & 0o077) === 0)), 'private_owned_work_root');
  need((await readdir(policy.work_root)).length === 0, 'work_root_not_empty');
  uint(policy.profile_spool_bytes, limits.spool_bytes, 1);
}

// Executed only in Chromium's inspector-created isolated world, never Node eval.
// No caller-supplied JavaScript expression is accepted by the adapter.
function sampleInBrowser(c) {
  return (async () => {
    function check(ok, code) { if (!ok) throw new Error(code); }
    const elements = [], walker = document.createTreeWalker(document, NodeFilter.SHOW_ELEMENT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      check(elements.length < 4096, 'dom_nodes'); elements.push(node);
    }
    // Shadow trees/pseudo-content require a separately selected font population;
    // do not classify their omitted glyphs as supplied-font proof.
    check([...elements].every(node => !node.shadowRoot), 'shadow_tree_unsupported');
    check([...elements].every(node => ['::before', '::after'].every(pseudo => ['none', 'normal', ''].includes(getComputedStyle(node, pseudo).content))), 'pseudo_content_unsupported');
    await document.fonts.ready;
    for (const image of document.images) {
      if (!image.complete) await new Promise((resolve, reject) => { image.addEventListener('load', resolve, { once: true }); image.addEventListener('error', reject, { once: true }); });
      check(image.naturalWidth > 0, 'image_unresolved');
    }
    const nodes = c.targets.map(t => {
      const found = document.querySelectorAll(t.selector); check(found.length === 1, 'target_cardinality'); return found[0];
    });
    const animations = document.getAnimations(); check(animations.length <= 32, 'animation_count');
    check(animations.length === c.animations.length, 'undeclared_animation');
    const samples = [];
    for (const declared of c.animations) {
      const node = nodes[c.targets.findIndex(t => t.id === declared.target)];
      const found = animations.filter(a => a.effect?.target === node && a.animationName === declared.name);
      check(found.length === 1, 'animation_binding'); const animation = found[0];
      animation.pause(); await animation.ready; animation.currentTime = c.sample_ms;
      samples.push({ target: declared.target, name: declared.name, current_time_ms: animation.currentTime, play_state: animation.playState });
    }
    const targets = c.targets.map((t, i) => {
      const node = nodes[i], computed = getComputedStyle(node), r = node.getBoundingClientRect();
      const properties = t.properties.map(property => { const value = computed.getPropertyValue(property); check(value.length <= 2048, 'style_value'); return { property, value }; });
      check([r.x, r.y, r.width, r.height].every(Number.isFinite), 'target_geometry');
      return { id: t.id, properties, bounds: { x: r.x, y: r.y, width: r.width, height: r.height } };
    });
    const intl = new Intl.DateTimeFormat().resolvedOptions();
    const observed_environment = {
      locale: intl.locale, timezone: intl.timeZone, navigator_language: navigator.language,
      color_scheme: matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light',
      reduced_motion: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'reduce' : 'no-preference',
      viewport: { width: innerWidth, height: innerHeight, device_scale: devicePixelRatio },
    };
    return { format: 'regen.browser-styles/1', sample_ms: c.sample_ms, animations: samples, targets, observed_environment };
  })();
}
function svgInBrowser(selection) {
  const all = document.querySelectorAll(selection.selector);
  if (all.length !== 1 || all[0].namespaceURI !== 'http://www.w3.org/2000/svg' || all[0].localName !== 'svg') throw new Error('svg_root_required');
  const original = all[0], descendants = [original], walker = document.createTreeWalker(original, NodeFilter.SHOW_ELEMENT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    if (descendants.length >= 1024) throw new Error('svg_node_bound'); descendants.push(node);
  }
  if (descendants.some(n => ['script', 'foreignObject', 'image', 'use', 'style', 'animate', 'animateTransform', 'animateMotion', 'set'].includes(n.localName))) throw new Error('svg_external_or_active_content');
  const clone = original.cloneNode(true), copies = [clone, ...clone.querySelectorAll('*')];
  for (let i = 0; i < descendants.length; i++) {
    for (const attribute of [...copies[i].attributes]) if (/^on/i.test(attribute.name) || /href$/i.test(attribute.name)) copies[i].removeAttribute(attribute.name);
    const style = getComputedStyle(descendants[i]);
    copies[i].removeAttribute('class'); copies[i].removeAttribute('style');
    for (const property of selection.properties) {
      const value = style.getPropertyValue(property);
      if (value.length > 2048 || /url\s*\(/i.test(value)) throw new Error('svg_unclosed_style_resource');
      copies[i].style.setProperty(property, value);
    }
    copies[i].style.setProperty('animation', 'none'); copies[i].style.setProperty('transition', 'none');
  }
  const source = new XMLSerializer().serializeToString(clone);
  if (source.length > selection.maximum_bytes) throw new Error('svg_output_bound');
  return source;
}
export async function observe(policy, config, resources, outputDeclarations, invocation, limits, abort) {
  if (abort.signal.aborted) throw abort.signal.reason;
  const outputReservation = outputDeclarations.reduce((sum, d) => sum + d.maximum_bytes, 0);
  need(Number.isSafeInteger(outputReservation) && outputReservation + policy.profile_spool_bytes <= limits.spool_bytes, 'profile_output_spool_reservation', 'limit_exceeded');
  await checkPolicy(policy, limits, abort.signal);
  if (abort.signal.aborted) throw abort.signal.reason;
  need(config.environment.runtime === process.version, 'runtime_version_mismatch', 'dependency_incomplete');
  const profile = join(policy.work_root, 'profile'); await mkdir(profile, { mode: 0o700 });
  const temp = join(profile, 'tmp'); await mkdir(temp, { mode: 0o700 });
  if (abort.signal.aborted) throw abort.signal.reason;
  const argv = [...BROWSER_ARGUMENTS, '--user-data-dir=' + profile, '--disk-cache-dir=' + join(profile, 'cache'), '--disk-cache-size=' + policy.profile_spool_bytes, '--media-cache-size=0', '--lang=' + config.environment.locale];
  const child = spawn(policy.browser.path, argv, {
    cwd: profile, shell: false, detached: false,
    env: { ...policy.environment, HOME: profile, USERPROFILE: profile, TMPDIR: temp, TMP: temp, TEMP: temp },
    stdio: ['ignore', 'ignore', 'pipe', 'pipe', 'pipe'], windowsHide: true,
  });
  let stderrBytes = 0, closedChild = false, session, documentRequests = 0, interceptions = 0, stopping = false;
  const used = new Set();
  const childClosed = new Promise(resolve => child.once('close', () => { closedChild = true; resolve(); }));
  child.stderr.on('data', bytes => { stderrBytes += bytes.length; if (stderrBytes > limits.stderr_bytes) abort.abort(new Failure('browser_stderr_bound', 'limit_exceeded')); });
  const stop = () => { if (!closedChild) child.kill('SIGKILL'); };
  abort.signal.addEventListener('abort', stop, { once: true });
  const cdp = new CDP(child, limits, abort.signal, event => {
    if (stopping) return;
    if (event.method === 'Fetch.requestPaused') {
      if (++interceptions > 16) { abort.abort(new Failure('resource_inflight', 'limit_exceeded')); return; }
      fulfill(event).catch(error => abort.abort(error)).finally(() => { interceptions--; });
    } else if (['Target.attachedToTarget', 'Page.javascriptDialogOpening', 'Network.webSocketCreated', 'Page.downloadWillBegin', 'Browser.downloadWillBegin'].includes(event.method)) {
      abort.abort(new Failure('browser_ambient_target_or_channel', 'dependency_incomplete'));
    } else if (event.method === 'Network.loadingFailed' || (event.method === 'Audits.issueAdded' && event.params.issue.code === 'ContentSecurityPolicyIssue')) {
      abort.abort(new Failure('undeclared_resource_request', 'dependency_incomplete'));
    } else if (event.method === 'Page.navigatedWithinDocument') {
      abort.abort(new Failure('undeclared_navigation', 'dependency_incomplete'));
    } else if (event.method === 'Page.frameNavigated') {
      const frame = event.params.frame;
      if (frame.parentId || (frame.url !== ORIGIN + config.entry && !(frame.url === 'about:blank' && documentRequests === 0))) abort.abort(new Failure('undeclared_navigation', 'dependency_incomplete'));
    }
  });
  cdp.onFailure = error => { if (!stopping) abort.abort(error); };
  async function fulfill(event) {
    const p = event.params; let resource;
    try {
      const url = new URL(p.request.url);
      if (url.origin === ORIGIN && !url.search && !url.hash && !url.username && !url.password) resource = resources.get(url.pathname);
    } catch { /* denied below */ }
    const allowed = resource && p.request.method === 'GET' && !p.request.postData && !p.request.hasPostData && !p.request.postDataEntries?.length && event.sessionId === session &&
      (p.resourceType !== 'Document' || (resource.path === config.entry && ++documentRequests === 1)) &&
      (p.resourceType !== 'Script' || (config.script_mode === 'declared_external_only' && resource.kind === 'script')) &&
      !['WebSocket', 'EventSource', 'Manifest'].includes(p.resourceType);
    if (!allowed) {
      await cdp.call('Fetch.failRequest', { requestId: p.requestId, errorReason: 'BlockedByClient' }, event.sessionId);
      throw new Failure('undeclared_resource_request', 'dependency_incomplete');
    }
    used.add(resource.path);
    const scripts = config.script_mode === 'deny' ? "'none'" : ORIGIN;
    const csp = `default-src ${ORIGIN}; script-src ${scripts}; style-src ${ORIGIN} 'unsafe-inline'; img-src ${ORIGIN}; font-src ${ORIGIN}; connect-src ${ORIGIN}; frame-src 'none'; worker-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'; sandbox allow-same-origin${config.script_mode === 'declared_external_only' ? ' allow-scripts' : ''}`;
    await cdp.call('Fetch.fulfillRequest', {
      requestId: p.requestId, responseCode: 200, responseHeaders: [
        { name: 'Content-Type', value: resource.media_type }, { name: 'Content-Length', value: String(resource.body.length) },
        { name: 'Content-Security-Policy', value: csp }, { name: 'Cache-Control', value: 'no-store' },
        { name: 'X-Content-Type-Options', value: 'nosniff' }, { name: 'Referrer-Policy', value: 'no-referrer' },
      ], body: resource.body.toString('base64'),
    }, session);
  }
  let readinessTimer;
  try {
    const actual = await cdp.call('Browser.getVersion');
    for (const key of ['product', 'revision', 'protocolVersion', 'jsVersion']) need(actual[key] === config.environment.browser[key], 'browser_version_mismatch', 'dependency_incomplete');
    const context = await cdp.call('Target.createBrowserContext', { disposeOnDetach: true });
    await cdp.call('Browser.setDownloadBehavior', { behavior: 'deny', eventsEnabled: true, browserContextId: context.browserContextId });
    const target = await cdp.call('Target.createTarget', { url: 'about:blank', browserContextId: context.browserContextId });
    session = (await cdp.call('Target.attachToTarget', { targetId: target.targetId, flatten: true })).sessionId;
    await cdp.call('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: true, flatten: true }, session);
    await cdp.call('Page.enable', {}, session); await cdp.call('Runtime.enable', {}, session);
    await cdp.call('Network.enable', { maxTotalBufferSize: 0, maxResourceBufferSize: 0 }, session);
    await cdp.call('Audits.enable', {}, session);
    await cdp.call('Network.setCacheDisabled', { cacheDisabled: true }, session);
    await cdp.call('Network.setBypassServiceWorker', { bypass: true }, session);
    await cdp.call('Fetch.enable', { patterns: [{ urlPattern: '*', requestStage: 'Request' }] }, session);
    await cdp.call('Emulation.setDeviceMetricsOverride', { width: config.viewport.width, height: config.viewport.height, deviceScaleFactor: config.viewport.device_scale, mobile: false }, session);
    await cdp.call('Emulation.setLocaleOverride', { locale: config.environment.locale }, session);
    await cdp.call('Emulation.setTimezoneOverride', { timezoneId: config.environment.timezone }, session);
    await cdp.call('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: config.environment.color_scheme }, { name: 'prefers-reduced-motion', value: config.environment.reduced_motion }] }, session);
    await cdp.call('Animation.enable', {}, session); await cdp.call('DOM.enable', {}, session); await cdp.call('CSS.enable', {}, session);
    await cdp.call('CSS.setLocalFontsEnabled', { enabled: config.font_policy !== 'supplied_only' }, session);
    readinessTimer = setTimeout(() => abort.abort(new Failure('sampling_timeout', 'timeout')), config.readiness.timeout_ms);
    const navigation = await cdp.call('Page.navigate', { url: ORIGIN + config.entry }, session);
    need(!navigation.errorText && navigation.frameId, 'entry_navigation', 'dependency_incomplete');
    // Wait for the new document's actual load, not about:blank's readyState.
    let state;
    do {
      state = await cdp.call('Runtime.evaluate', { expression: `location.href === ${JSON.stringify(ORIGIN + config.entry)} && document.readyState === 'complete'`, returnByValue: true }, session);
      if (!state.result?.value) await sleep(10, undefined, { signal: abort.signal });
    } while (!state.result?.value);
    const world = await cdp.call('Page.createIsolatedWorld', { frameId: navigation.frameId, worldName: 'regen-browser-observer', grantUniveralAccess: false }, session);
    async function evaluate(fn, argument) {
      const result = await cdp.call('Runtime.evaluate', { expression: `(${fn.toString()})(${JSON.stringify(argument)})`, contextId: world.executionContextId, awaitPromise: true, returnByValue: true, timeout: config.readiness.timeout_ms }, session);
      need(!result.exceptionDetails && result.result && Object.hasOwn(result.result, 'value'), 'sampling_incomplete', 'dependency_incomplete');
      return result.result.value;
    }
    const styles = await evaluate(sampleInBrowser, config);
    const observedEnvironment = styles.observed_environment;
    need(['locale', 'timezone', 'color_scheme', 'reduced_motion'].every(k => observedEnvironment[k] === config.environment[k]) &&
      observedEnvironment.navigator_language === config.environment.locale &&
      ['width', 'height', 'device_scale'].every(k => observedEnvironment.viewport[k] === config.viewport[k]),
    'observed_environment_mismatch', 'dependency_incomplete');
    clearTimeout(readinessTimer); readinessTimer = undefined;
    const dom = await cdp.call('DOM.getDocument', { depth: 0, pierce: false }, session);
    const fontObservations = [];
    for (const selected of config.targets) {
      const selectedNode = await cdp.call('DOM.querySelector', { nodeId: dom.root.nodeId, selector: selected.selector }, session);
      need(selectedNode.nodeId, 'font_target_missing', 'dependency_incomplete');
      const descendants = (await cdp.call('DOM.querySelectorAll', { nodeId: selectedNode.nodeId, selector: '*' }, session)).nodeIds;
      need(descendants.length <= 64, 'font_subtree_bound', 'unsupported');
      const merged = new Map();
      for (const nodeId of [selectedNode.nodeId, ...descendants]) {
        const described = await cdp.call('DOM.describeNode', { nodeId, depth: 0, pierce: false }, session);
        need(!described.node.shadowRoots?.length && !described.node.pseudoElements?.length, 'font_shadow_or_pseudo_unsupported', 'unsupported');
        const fonts = (await cdp.call('CSS.getPlatformFontsForNode', { nodeId }, session)).fonts;
        need(Array.isArray(fonts) && fonts.length <= 32, 'font_observation_bound', 'limit_exceeded');
        for (const font of fonts) {
          text(font.familyName, 256); text(font.postScriptName, 256); uint(font.glyphCount, 1000000); need(typeof font.isCustomFont === 'boolean', 'font_observation');
          const key = JSON.stringify([font.familyName, font.postScriptName, font.isCustomFont]);
          const prior = merged.get(key);
          if (prior) prior.glyphs = uint(prior.glyphs + font.glyphCount, 1000000);
          else merged.set(key, { family: font.familyName, postscript: font.postScriptName, custom: font.isCustomFont, glyphs: font.glyphCount });
          need(merged.size <= 32, 'font_union_bound', 'limit_exceeded');
        }
      }
      const observed = [...merged.values()];
      if (config.font_policy === 'supplied_only') need(observed.every(f => f.custom || f.glyphs === 0), 'unresolved_system_font_fallback', 'dependency_incomplete');
      fontObservations.push({ target: selected.id, fonts: observed });
    }
    const hasGlyphs = fontObservations.some(t => t.fonts.some(f => f.glyphs > 0));
    const suppliedFonts = [...resources.values()].filter(r => r.kind === 'font' && used.has(r.path));
    if (config.font_policy === 'supplied_only' && hasGlyphs) need(suppliedFonts.length > 0, 'unbound_custom_font', 'dependency_incomplete');
    const payloads = new Map();
    for (let i = 0; i < config.outputs.length; i++) {
      const output = config.outputs[i], declaration = outputDeclarations[i];
      if (output.type === 'styles') payloads.set(output.role, encode(styles));
      if (output.type === 'svg') {
        const selected = config.targets.find(t => t.id === output.target);
        const source = await evaluate(svgInBrowser, { selector: selected.selector, properties: selected.properties, maximum_bytes: Math.min(declaration.maximum_bytes, limits.output_bytes, Math.floor(limits.memory_bytes / 128)) });
        payloads.set(output.role, Buffer.from(source));
      }
      if (output.type === 'png') {
        const bounds = styles.targets.find(t => t.id === output.target).bounds;
        need(bounds.width > 0 && bounds.height > 0 && bounds.x >= 0 && bounds.y >= 0 && bounds.x + bounds.width <= config.viewport.width && bounds.y + bounds.height <= config.viewport.height, 'png_viewport_crop', 'unsupported');
        const maximum = Math.min(declaration.maximum_bytes, limits.output_bytes, limits.stream_bytes, limits.spool_bytes, Math.floor(limits.memory_bytes / 128));
        // Admit worst-case lossless pixels + PNG overhead before Chromium allocates
        // mandatory base64. This is deliberately conservative, never truncation.
        const rasterBound = Math.ceil(bounds.width * config.viewport.device_scale) * Math.ceil(bounds.height * config.viewport.device_scale) * 5 + 65536;
        need(rasterBound <= maximum && Math.ceil(rasterBound * 4 / 3) + 4096 <= cdp.maximum, 'png_preallocation_cap', 'limit_exceeded');
        const screenshot = await cdp.call('Page.captureScreenshot', { format: 'png', fromSurface: true, captureBeyondViewport: false, clip: { ...bounds, scale: 1 } }, session);
        need(typeof screenshot.data === 'string' && screenshot.data.length <= Math.ceil(maximum / 3) * 4 && /^[A-Za-z0-9+/]*={0,2}$/.test(screenshot.data), 'png_encoded_cap', 'limit_exceeded');
        const bytes = Buffer.from(screenshot.data, 'base64'); need(bytes.length <= maximum && bytes.subarray(0, 8).equals(Buffer.from([137, 80, 78, 71, 13, 10, 26, 10])), 'png_payload', 'provider_error');
        payloads.set(output.role, bytes);
      }
    }
    const report = {
      format: 'regen.browser-environment/1', determinism: 'environment_bound',
      implementation: invocation.operation.implementation,
      browser: Object.fromEntries(['product', 'revision', 'protocolVersion', 'jsVersion'].map(k => [k, actual[k]])),
      runtime: { product: 'node', version: process.version, platform: process.platform, architecture: process.arch, executable: { bytes: policy.runtime.bytes, sha256: policy.runtime.sha256 } },
      browser_executable: { bytes: policy.browser.bytes, sha256: policy.browser.sha256 },
      runtime_members: policy.members.map(m => ({ id: m.id, kind: m.kind, bytes: m.bytes, sha256: m.sha256 })),
      resources: config.resources.map(r => ({ ...r, requested: used.has(r.path) })),
      viewport: config.viewport, environment: { locale: config.environment.locale, timezone: config.environment.timezone, color_scheme: config.environment.color_scheme, reduced_motion: config.environment.reduced_motion },
      sample_ms: config.sample_ms, readiness: config.readiness, script_mode: config.script_mode,
      font_policy: config.font_policy, local_fonts_enabled: config.font_policy !== 'supplied_only',
      fonts: fontObservations, font_status: !hasGlyphs ? 'no_observed_glyphs' : config.font_policy === 'supplied_only' ? 'supplied_custom_only' : 'fallback_reported',
      native_policy: policy.native_policy, source_binding: 'generated_unknown_source_locations',
      limits: { raw_transport: limits, cdp_message_bytes: cdp.maximum, profile_spool_bytes: policy.profile_spool_bytes },
      limitations: [
        'Environment-bound observation; not pure, semantic verification, round-trip or coverage qualification.',
        'Loaded-image custody is not proven by opened-file hashes; protect registered bytes against concurrent replacement.',
        'Selected crop depends on layout and resources outside the crop.',
        'Fonts are actual selected-node observations; custom font to individual supplied-file attribution is unknown.',
        'Only declared CSS animations are paused and sought; JavaScript clocks, randomness and external machine scheduling are not deterministic.',
        'Sampling is not atomic across surfaces; declared scripts can mutate state between style, font, SVG and PNG reads.',
        'Animated images, SMIL, canvas/media clocks and GPU/compositor/driver rasterization are not independently pinned or qualified.',
        'SVG snapshot inlines only selected properties; it is not a standalone equivalent rendering or source provenance.',
        'CDP request denial is not an operating-system network/filesystem sandbox; Windows selected native profile is trusted.',
        'Profile cache size is advisory; total browser profile disk and aggregate descendant RSS are not metered by this extension.',
      ],
    };
    payloads.set(config.outputs.find(o => o.type === 'environment').role, encode(report));
    // No output stream starts until every selected observation fits its cap.
    let total = 0;
    for (let i = 0; i < config.outputs.length; i++) {
      const bytes = payloads.get(config.outputs[i].role); total += bytes.length;
      need(bytes.length <= Math.min(outputDeclarations[i].maximum_bytes, limits.stream_bytes, outputDeclarations[i].kind === 'report' ? Math.min(limits.report_bytes, Math.floor(limits.memory_bytes / 512)) : limits.output_bytes), 'selected_output_cap', 'limit_exceeded');
    }
    need(total <= Math.min(limits.output_bytes, limits.spool_bytes, Math.floor(limits.memory_bytes / 16)), 'aggregate_observation_cap', 'limit_exceeded');
    stopping = true;
    await cdp.call('Browser.close').catch(error => { if (child.exitCode !== 0) throw error; });
    await Promise.race([childClosed, sleep(Math.max(1, limits.kill_grace_ms)).then(() => { throw new Failure('browser_close_timeout', 'timeout'); })]);
    need(child.exitCode === 0, 'browser_nonzero_exit', 'provider_error');
    await rm(profile, { recursive: true, force: false });
    return payloads;
  } finally {
    clearTimeout(readinessTimer); stopping = true; abort.signal.removeEventListener('abort', stop);
    stop();
    // On failure the authoritative native host terminates the containing process
    // group/Job. Do not delete a profile while a descendant may still own it.
  }
}
