// SPDX-License-Identifier: Apache-2.0
// Local WebDriver transport for the retained Playwright-shaped viewport scenario.
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { tmpdir } from "node:os";
import net from "node:net";
const R = tmpdir(), delay = (n) => new Promise((r) => setTimeout(r, n));
// A startup request that gets no answer fails after this long, so a stalled launch still reaches the cleanup.
const STARTUP_MS = 60000;
const within = (what, ms, promise) => {
  let timer;
  return Promise.race([promise, new Promise((_, reject) => {
    timer = setTimeout(() => reject(Error(`geckodriver did not ${what} within ${ms / 1000} s`)), ms);
  })]).finally(() => clearTimeout(timer));
};
// Every driver leads its own process group (driver and browser). This process owns the outer deadline: when it
// exits, or a signal such as the deadline's SIGTERM ends it, it kills every group still alive and removes its profile.
const groups = new Map();
const reap = () => {
  for (const [pid, profile] of groups) {
    try { process.kill(-pid, "SIGKILL"); } catch {}
    try { rmSync(profile, { recursive: true, force: true }); } catch {}
  }
  groups.clear();
};
let watching = false;
const watch = () => {
  if (watching) return;
  watching = true;
  process.on("exit", reap);
  for (const signal of ["SIGTERM", "SIGINT", "SIGHUP"]) {
    process.once(signal, () => {
      reap();
      // Without another listener, end the process as the signal would have.
      if (!process.listenerCount(signal)) process.kill(process.pid, signal);
    });
  }
};
// A port the system has just given out, for a driver that cannot choose its own.
const free = async () => {
  const listener = net.createServer();
  await new Promise((r) => listener.listen(0, "127.0.0.1", r));
  const port = listener.address().port;
  await new Promise((r) => listener.close(r));
  return port;
};
export const firefox = {
  async launch({ executablePath, reducedMotion = true, classicScrollbars = false, startupMs = STARTUP_MS }) {
    watch();
    // The driver first binds ephemeral ports of its own choosing and reports the WebDriver port on its output,
    // so the driver this helper talks to is its own child. A driver that rejects port 0 and exits before it
    // listens is started once more with two ports obtained from the system, and must report the port it was given.
    const profile = mkdtempSync(join(R, "gecko-full-"));
    let proc, exited, wanted = 0;
    const start = (port, bidiPort) => {
      wanted = port;
      proc = spawn(process.env.GECKODRIVER || "geckodriver", ["--port", String(port), "--websocket-port", String(bidiPort), "--allow-system-access", "--profile-root", profile], {
        stdio: ["ignore", "pipe", "pipe"], detached: true,
      });
      if (proc.pid) groups.set(proc.pid, profile);
      // The driver is gone once it exits or could not start at all.
      exited = new Promise((r) => { proc.once("exit", r); proc.once("error", r); });
    };
    let session = "", ws, id = 0, tabs, ending = null;
    const wait = new Map();
    const api = async (method, path, body) => {
      const r = await fetch(`http://127.0.0.1:${port}${session}${path}`, {
        method,
        headers: { "Content-Type": "application/json" },
        body: body === undefined ? undefined : JSON.stringify(body),
      });
      const v = (await r.json()).value;
      if (!r.ok) throw Error([v?.error, v?.message || r.status].filter(Boolean).join(": "));
      return v;
    };
    // One bounded cleanup for every path (a failed spawn, a stalled port report, a stalled or failed session start,
    // a normal close): the session ends within 10 s or is abandoned; the driver's process group (driver and
    // browser) is terminated, killed if it lingers, and confirmed gone before the profile is removed.
    const alive = () => { if (!proc?.pid) return false; try { process.kill(-proc.pid, 0); return true; } catch (e) { return e.code === "EPERM"; } };
    const group = (signal) => { if (proc?.pid) try { process.kill(-proc.pid, signal); } catch {} };
    const stop = async () => {
      group("SIGTERM");
      if (await Promise.race([exited.then(() => true), delay(5000).then(() => false)]) === false) group("SIGKILL");
      for (let i = 0; i < 50 && alive(); i++) { if (i === 25) group("SIGKILL"); await delay(100); }
      if (alive()) throw Error(`geckodriver's process group ${proc.pid} outlived its shutdown; its profile ${profile} is kept`);
      groups.delete(proc.pid);
    };
    const cleanup = () => ending ??= (async () => {
      try {
        ws?.close();
        if (session) await Promise.race([api("DELETE", "").catch(() => {}), delay(10000)]);
      } finally {
        await stop();
        rmSync(profile, { recursive: true, force: true });
      }
    })();
    const listening = () => new Promise((resolve, reject) => {
      let seen = "";
      const timer = setTimeout(() => reject(Error("geckodriver did not report its port within 10 s")), 10000);
      const read = (chunk) => {
        process.stderr.write(chunk); seen += chunk;
        const m = /Listening on 127\.0\.0\.1:(\d+)/.exec(seen);
        if (!m) return;
        clearTimeout(timer);
        const reported = Number(m[1]);
        if (wanted && reported !== wanted) reject(Error(`geckodriver reported port ${reported}, not the port ${wanted} it was given`));
        else resolve(reported);
      };
      proc.stdout.on("data", read); proc.stderr.on("data", read);
      proc.once("error", (e) => { clearTimeout(timer); reject(Error(`geckodriver could not start: ${e.message}`)); });
      proc.once("exit", (code) => { clearTimeout(timer); reject(Object.assign(Error(`geckodriver exited (${code}) before it listened`), { early: true })); });
    });
    let port;
    try {
      start(0, 0);
      try {
        port = await listening();
      } catch (e) {
        if (!e.early) throw e;
        await stop();
        process.stderr.write(`geckodriver refused ports it chooses itself (${e.message}); starting it on two ports from the system\n`);
        start(await free(), await free());
        port = await listening();
      }
    } catch (e) {
      await cleanup().catch((c) => { e.cause = c; });
      throw e;
    }
    const close = cleanup;
    const bidi = (method, params) =>
      new Promise((r, j) => {
        wait.set(++id, (m) => m.type === "success" ? r(m.result) : j(Error(m.message)));
        ws.send(JSON.stringify({ id, method, params }));
      });
    try {
      await within("answer its status", startupMs, (async () => {
        for (let i = 0; i < 50; i++) {
          try {
            await api("GET", "/status");
            break;
          } catch {
            await delay(100);
          }
        }
      })());
      const v = await within("start a session", startupMs, api("POST", "/session", {
        capabilities: {
          alwaysMatch: {
            browserName: "firefox",
            webSocketUrl: true,
            "moz:firefoxOptions": {
              binary: executablePath,
              args: ["-headless"],
              prefs: {
                // These local pages need one content process, not a spare pool on the headless runner.
                "dom.ipc.processPrelaunch.enabled": false,
                "dom.ipc.processCount": 1,
                "fission.autostart": false,
                "media.utility-process.enabled": false,
                "layout.css.stylo-threads": 1,
                "layers.acceleration.disabled": true,
                "ui.prefersReducedMotion": Number(reducedMotion),
                ...(classicScrollbars && {"ui.useOverlayScrollbars": 0}),
                "general.smoothScroll": false,
                "apz.fling_min_velocity_threshold": "10000",
                "dom.w3c_touch_events.enabled": 1,
                "dom.maxtouchpoints.testing.value": 5,
                "apz.allow_zooming": true,
                "apz.gtk.touchpad_pinch.enabled": true,
                "network.captive-portal-service.enabled": false,
                "network.proxy.type": 1,
                "network.proxy.http": "127.0.0.1",
                "network.proxy.http_port": 1,
                "network.proxy.ssl": "127.0.0.1",
                "network.proxy.ssl_port": 1,
                "network.connectivity-service.enabled": false,
                "app.update.auto": false,
              },
            },
          },
        },
      }));
      session = "/session/" + v.sessionId;
      ws = new WebSocket(v.capabilities.webSocketUrl);
      await within("open its BiDi socket", startupMs, new Promise((r, j) => {
        ws.onopen = r;
        ws.onerror = j;
      }));
      ws.onmessage = (e) => {
        const m = JSON.parse(e.data);
        if (wait.has(m.id)) {
          wait.get(m.id)(m);
          wait.delete(m.id);
        }
      };
      await within("answer the BiDi subscription", startupMs, bidi("session.subscribe", { events: ["log.entryAdded"] }));
      tabs = [await within("name its window", startupMs, api("GET", "/window"))];
    } catch (e) {
      await close().catch((c) => { e.cause = c; });
      throw e;
    }
    const listeners = new Map();
    ws.addEventListener("message", (e) => {
      const m = JSON.parse(e.data);
      if (m.method === "log.entryAdded" && m.params.type === "javascript") {
        listeners.get(m.params.source.context)?.(Error(m.params.text));
      }
    });
    let active = tabs[0];
    const act = (...actions) => api("POST", "/actions", { actions });
    const keycode = {
      Backspace: "\uE003",
      Control: "\uE009",
      Alt: "\uE00A",
      Shift: "\uE008",
      Enter: "\uE007",
      Tab: "\uE004",
      Escape: "\uE00C",
      ArrowLeft: "\uE012",
      ArrowUp: "\uE013",
      ArrowDown: "\uE015",
      ArrowRight: "\uE014",
      PageUp: "\uE00E",
      PageDown: "\uE00F",
      End: "\uE010",
      Home: "\uE011",
    };
    const key = (type, k) => ({ type, value: keycode[k] || k });
    const keys = (...a) => act({ type: "key", id: "keys", actions: a });
    const press = async k => {
      const a = k.split("+").filter(Boolean);
      if (!a.length) a.push("+");
      await keys(...a.map(k => key("keyDown", k)), ...a.reverse().map(k => key("keyUp", k)));
    };
    return {
      close,
      loseSession: () => api("DELETE", ""),
      async newPage({ viewport: { width, height } }) {
        const { handle } = await api("POST", "/window/new", { type: "tab" });
        tabs.push(handle);
        await api("POST", "/window", { handle });
        active = handle;
        const activate = async () => {
          if (active !== handle) {
            await api("POST", "/window", { handle });
            active = handle;
          }
        };
        const setViewportSize = viewport => bidi("browsingContext.setViewport", { context: handle, viewport });
        await setViewportSize({ width, height });
        let url = "";
        const evaluate = async (body, ...args) => {
          await activate();
          let value = await api("POST", "/execute/async", {
            script:
              `const done=arguments[arguments.length-1];Promise.resolve().then(()=>{${body}}).then(x=>done({x},null),e=>done({error:String(e)}));`,
            args,
          });
          if (value.error) throw Error(value.error);
          return value.x;
        };
        const call = (fn, arg) =>
          typeof fn === "string"
            ? evaluate(fn.replace(/\n\(async\(\)=>/, "\nreturn (async()=>"))
            : evaluate(`return (${fn})(arguments[0])`, arg ?? null);
        const {locator, mouse} = pageControls({evaluate, act, press});
        const nativeTouch = async (type, v, last) => {
          const offset = await call(() => [mozInnerScreenX, mozInnerScreenY, devicePixelRatio]);
          await api("POST", "/moz/context", { context: "chrome" });
          try {
            for (const pt of (v.touchPoints.length ? v.touchPoints : last)) {
              const data = {
                x: Math.round((offset[0] + pt.x) * offset[2]),
                y: Math.round((offset[1] + pt.y) * offset[2]),
                id: pt.id + 1,
                type,
              };
              const res = await api("POST", "/execute/async", {
                script:
                  `const p=arguments[0],cb=arguments[1],u=window.windowUtils;try{u.sendNativeTouchPoint(p.id,p.type==='touchEnd'?u.TOUCH_REMOVE:u.TOUCH_CONTACT,p.x,p.y,p.type==='touchEnd'?0:1,0,()=>cb('ok'))}catch(e){cb(String(e))}`,
                args: [data],
              });
              if (res !== "ok") throw Error(res);
            }
          } finally {
            await api("POST", "/moz/context", { context: "content" });
          }
        };
        const touchSession = () => {
          let last = [];
          return {
            detach: async () => {},
            send: async (_, v) => {
              if (v.type === "touchStart") {
                await call(() =>
                  new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => requestAnimationFrame(r))))
                );
              }
              await nativeTouch(v.type, v, last);
              if (v.type !== "touchEnd") await delay(35);
              last = v.touchPoints;
              if (v.type === "touchEnd") {
                await call(() =>
                  new Promise((resolve) => {
                    let prev = scrollY, same = 0;
                    function frame() {
                      same = prev === scrollY ? same + 1 : 0;
                      prev = scrollY;
                      if (same >= 8) resolve();
                      else requestAnimationFrame(frame);
                    }
                    requestAnimationFrame(frame);
                  })
                );
              }
            },
          };
        };
        return {
          setViewportSize,
          async chainAccessibility(expected=[]){
            await activate();await api('POST','/moz/context',{context:'chrome'});
            try{return await api('POST','/execute/async',{args:[expected],script:`
              const [expected,done]=arguments,svc=Cc['@mozilla.org/accessibilityService;1'].getService(Ci.nsIAccessibilityService);
              const walk=(a,inside,result)=>{if(!a)return;inside ||= svc.getStringRole(a.role)==='application' && a.name==='Chain overview';if(inside)result.push([svc.getStringRole(a.role),a.name]);for(let c=a.firstChild;c;c=c.nextSibling)walk(c,inside,result)};
              const start=Date.now();function sample(){const result=[];walk(svc.getAccessibleFor(gBrowser.selectedBrowser),false,result);if(result.length>1&&expected.every(name=>result.some(n=>n[1]===name))||Date.now()-start>2000)done(result);else setTimeout(sample,50)}sample();`})}
            finally{await api('POST','/moz/context',{context:'content'})}
          },
          screenshot: async ({ path }) => writeFileSync(path, Buffer.from(await api("GET", "/screenshot"), "base64")),
          locator,
          evaluate: call,
          mouse,
          keyboard: { press, down: (k) => keys(key("keyDown", k)), up: (k) => keys(key("keyUp", k)) },
          context: () => ({ newCDPSession: touchSession }),
          waitForFunction: async (fn, arg, { timeout = 3500 } = {}) => {
            for (let end = Date.now() + timeout; Date.now() < end;) {
              if (await call(fn, arg)) return;
              await delay(40);
            }
            throw Error("predicate timed out: " + fn);
          },
          waitForSelector: async (s) => {
            if (!await locator(s).count()) throw Error("missing " + s);
          },
          goto: async (u) => {
            url = u;
            await api("POST", "/url", { url: u });
          },
          url: () => url,
          reload: () => api("POST", "/refresh", {}),
          setContent: (s) => evaluate("document.open();document.write(arguments[0]);document.close()", s),
          on: (type, fn) => {
            if (type !== "pageerror") throw Error(type);
            listeners.set(handle, fn);
          },
          setDefaultTimeout: (n) => api("POST", "/timeouts", { script: n }),
          close: async () => {
            await activate();
            await api("DELETE", "/window");
            tabs.pop();
            active = tabs.at(-1);
            await api("POST", "/window", { handle: active });
          },
        };
      },
    };
  },
};

// The locator and mouse share the last pointer position within a page.
export function pageControls({evaluate, act, press}) {
  let x = 0, y = 0;
  const ptr = (actions, id = "mouse", type = "mouse") => ({
    id,
    type: "pointer",
    parameters: { pointerType: type },
    actions,
  });
  // Resolve the chain in the page on each call. Only first/nth narrow the
  // search to one root before the next descendant selector runs.
  const isVisible = n => {
    const {width, height} = n.getBoundingClientRect();
    return width > 0 && height > 0 && n.checkVisibility({visibilityProperty: true});
  };
  const intersectionRatio = n => new Promise(resolve => {
    const observer = new IntersectionObserver(([entry]) => {
      observer.disconnect();
      resolve(entry.intersectionRatio);
    });
    observer.observe(n);
  });
  const matches = steps => {
    let nodes = [document];
    for (const {selector, index, visible, hasText} of steps) {
      if (selector !== undefined) {
        nodes = [...new Set(nodes.flatMap(n => [...n.querySelectorAll(selector)]))];
      }
      if (index !== undefined) {
        const node = nodes.at(index);
        nodes = node ? [node] : [];
      }
      if (visible !== undefined) nodes = nodes.filter(n => isVisible(n) === visible);
      if (hasText !== undefined) {
        const normalize = s => s.trim().replace(/\s+/g, " ").toLowerCase();
        const text = normalize(hasText);
        nodes = nodes.filter(n => normalize(n.textContent).includes(text));
      }
    }
    return nodes;
  };
  const loc = steps => {
    const next = step => loc([...steps, step]);
    const query = `const isVisible=${isVisible}, intersectionRatio=${intersectionRatio};
      const nodes=(${matches})(${JSON.stringify(steps)});`;
    const run = (fn, arg) => evaluate(`${query}return (${fn})(nodes[0],arguments[0])`, arg ?? null);
    const point = () =>
      run(async (n) => {
        const link = n.closest("a,button,summary");
        const hit = (x, y) => {
          const h = document.elementFromPoint(x, y);
          return h && (n.contains(h) || (link && link.contains(h)));
        };
        let r = n.getBoundingClientRect();
        // A scrollable panel can clip the entire target inside the window.
        const x = Math.floor((r.left + r.right) / 2), y = Math.floor((r.top + r.bottom) / 2);
        if (hit(x, y)) return {x, y};
        if (await intersectionRatio(n) === 0) {
          n.scrollIntoView({ block: "center", inline: "center", behavior: "instant" });
          r = n.getBoundingClientRect();
        }
        const l = Math.max(0, r.left),
          t = Math.max(0, r.top),
          right = Math.min(innerWidth, r.right),
          bottom = Math.min(innerHeight, r.bottom);
        const cx = Math.floor((l + right) / 2), cy = Math.floor((t + bottom) / 2);
        if (hit(cx, cy)) return { x: cx, y: cy };
        for (let y = Math.ceil(t); y < bottom; y += 3) {
          for (let x = Math.ceil(l); x < right; x += 3) if (hit(x, y)) return { x, y };
        }
        throw Error(
          "No painted hit target: " +
            JSON.stringify([
              n.outerHTML.slice(0, 200),
              r.toJSON(),
              document.elementFromPoint(cx, cy)?.outerHTML.slice(0, 200),
              n.parentElement.getBoundingClientRect().toJSON(),
              n.closest("dialog")?.open,
            ]),
        );
      });
    const focus = () => run((n) => n.focus({ preventScroll: true }));
    const hover = async () => {
      const p = await point();
      await mouse.move(p.x, p.y);
    };
    return {
      locator: selector => next({selector}),
      first: () => next({index: 0}),
      nth: index => next({index}),
      filter: ({visible, hasText}) => next({visible, hasText}),
      // The explorer's tooltips have explicit roles.
      getByRole: role => next({selector: `[role=${JSON.stringify(role)}]`, visible: true}),
      evaluate: async (fn, arg) => {
        const value = await run(fn, arg);
        return Array.isArray(value) ? value.map((x) => x === null ? Infinity : x) : value;
      },
      boundingBox: () => run((n) => n ? n.getBoundingClientRect().toJSON() : null),
      count: () => evaluate(`${query}return nodes.length`),
      isVisible: () => run(n => !!n && isVisible(n)),
      waitFor: async () => {
        if (!await run((n) => !!n)) throw Error("missing " + JSON.stringify(steps));
      },
      scrollIntoViewIfNeeded: () =>
        run(async (n) => {
          const ratio = await intersectionRatio(n);
          const r = n.getBoundingClientRect(),
            hit = document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2);
          if (ratio < .999 || !n.contains(hit)) {
            n.scrollIntoView({ block: "center", inline: "center", behavior: "instant" });
          }
        }),
      textContent: () => run((n) => n.textContent),
      innerText: () => run(n => n.innerText),
      fill: value => run((n, value) => {
        n.focus();
        n.value = value;
        n.dispatchEvent(new Event("input", {bubbles: true}));
      }, value),
      getAttribute: (k) => run((n, k) => n.getAttribute(k), k),
      focus,
      hover,
      click: async (opts) => {
        const {x, y} = await point();
        await mouse.click(x, y, opts);
      },
      dblclick: async () => {
        const {x, y} = await point();
        await mouse.dblclick(x, y);
      },
      press: async (k) => {
        await focus();
        await press(k);
      },
      selectOption: ({ index }) =>
        run((n, i) => {
          n.selectedIndex = i;
          n.dispatchEvent(new Event("change", { bubbles: true }));
        }, index),
    };
  };
  const mouse = {
    move: async (a, b) => {
      x = Math.round(a);
      y = Math.round(b);
      await act(ptr([{ type: "pointerMove", x, y, duration: 0 }]));
    },
    down: ({button} = {}) => act(ptr([{ type: "pointerDown", button: button === "middle" ? 1 : 0 }])),
    up: ({button} = {}) => act(ptr([{ type: "pointerUp", button: button === "middle" ? 1 : 0 }])),
    click: async (a, b, opts) => {
      await mouse.move(a, b);
      await mouse.down(opts);
      await mouse.up(opts);
    },
    // A double click in one action sequence, so that the browser counts it as one.
    dblclick: async (a, b) => {
      x = Math.round(a);
      y = Math.round(b);
      await act(ptr([{ type: "pointerMove", x, y, duration: 0 }, { type: "pointerDown", button: 0 }, { type: "pointerUp", button: 0 },
        { type: "pointerDown", button: 0 }, { type: "pointerUp", button: 0 }]));
    },
    // One wheel call is one delta. Interpolation can turn the tail of a fit-to-zoom
    // step into unmodified panning and then page scrolling as the drawing grows.
    wheel: (dx, dy) =>
      act({
        id: "wheel",
        type: "wheel",
        actions: [{ type: "scroll", x, y, deltaX: dx, deltaY: dy, duration: 0 }],
      }),
  };
  return {locator: selector => loc([{selector}]), mouse};
}
