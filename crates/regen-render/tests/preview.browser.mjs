// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import {execFileSync, spawn} from 'node:child_process';
import {once} from 'node:events';
import {cpSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {createInterface} from 'node:readline';

function files(root) {
  return readdirSync(root, {recursive:true, withFileTypes:true}).filter(p => p.isFile())
    .map(p => join(p.parentPath, p.name).slice(root.length + 1)).sort();
}

export async function preview(page, binary, screenshot, diagnostic) {
  const cwd = mkdtempSync(join(tmpdir(), 'regen-preview-'));
  const end = performance.now() + 240000;
  const remaining = () => Math.max(1, Math.ceil(end - performance.now()));
  const signal = AbortSignal.timeout(remaining());
  async function wait(condition, operation) {
    let timer;
    try {
      return await Promise.race([operation, new Promise((_, reject) => {
        timer = setTimeout(() => reject(Error(`Preview deadline: ${condition}`)), remaining());
      })]);
    } catch (cause) {
      throw Error(`Waiting for ${condition}: ${cause.message}`, {cause});
    } finally { clearTimeout(timer); }
  }
  const run = (...args) => execFileSync(binary, args, {cwd, timeout:remaining()});
  const source = join(cwd,'preview/home.json'), expected = join(cwd,'site/public'), current = join(cwd,'preview/public/current');
  async function shown(state, heading) {
    return wait(`visible "${state}" and heading "${heading}"`, (async () => {
      await page.waitForFunction(([state, heading]) => {
        const status = document.querySelector('[role=status]');
        // The status role is implicitly polite unless the shell overrides it.
        if (!status || (status.getAttribute('aria-live') ?? 'polite') !== 'polite') throw Error('Expected a polite preview status');
        const frame = document.querySelector('iframe:not([inert])');
        const title = frame?.contentDocument?.querySelector('h1');
        const visible = {opacityProperty:true,visibilityProperty:true};
        if (!title?.checkVisibility(visible) || !frame.checkVisibility(visible) || !status.checkVisibility(visible)) return false;
        const rect = status.getBoundingClientRect();
        return rect.width > 0 && rect.height > 0 && rect.top >= 0 && rect.bottom <= innerHeight &&
          new RegExp(state,'i').test(status.innerText) && title.textContent === heading;
      }, [state, heading], {timeout:remaining()});
      return page.evaluate(() => document.querySelector('iframe:not([inert])').src);
    })());
  }
  async function compare(entry) {
    const names = files(expected);
    assert.deepEqual(files(current), names);
    for (const name of names) {
      const bytes = readFileSync(join(expected,name));
      assert.deepEqual(readFileSync(join(current,name)), bytes, name);
      if (name.endsWith('.html')) {
        const response = await wait(`HTTP response for ${name}`, fetch(new URL(name,entry), {redirect:'error', signal}));
        assert.equal(response.status, 200);
        assert.deepEqual(Buffer.from(await wait(`HTTP body for ${name}`, response.arrayBuffer())), bytes, name);
      }
    }
  }
  try {
    run('init','--kind','site','--output','site');
    cpSync(join(cwd,'site'), join(cwd,'preview'), {recursive:true});
    run('run','--root','site');
    const original = readFileSync(source), changed = JSON.parse(original);
    const heading = changed.data.heading;
    changed.data.heading = 'Changed in the preview';
    let previous;
    for (const restart of [false,true]) {
      const child = spawn(binary, ['preview','--root','preview','--json'], {cwd, stdio:['pipe','pipe','inherit']});
      const closed = once(child,'close');
      const lines = createInterface({input:child.stdout})[Symbol.asyncIterator]();
      let first;
      try {
        const {value} = await wait('watch_started', lines.next());
        const start = JSON.parse(value);
        assert.equal(start.event,'watch_started');
        assert.match(start.http,/^127\.0\.0\.1:[1-9]\d*$/);
        diagnostic(`Preview ${restart ? 'restart' : 'start'}: ${start.http}`);
        if (previous) assert.notEqual(start.launch_id, previous.launch_id);
        previous = start;
        await wait('preview navigation', page.goto(`http://${start.http}/`, {timeout:remaining()}));
        const initial = await shown('current build', heading);
        await compare(initial);
        for (const name of ['home.json','regen.project.json']) {
          assert.equal((await wait(`private route ${name}`, fetch(new URL('/'+name,initial), {redirect:'error', signal}))).status,404);
        }
        if (!restart) {
          const save = bytes => {writeFileSync(source,bytes); writeFileSync(join(cwd,'site/home.json'),bytes); run('run','--root','site')};
          save(JSON.stringify(changed));
          const good = await shown('current build', changed.data.heading);
          assert.notEqual(good, initial);
          await compare(good);
          writeFileSync(source,'{broken');
          assert.equal(await shown('failed.*last successful build', changed.data.heading), good);
          if (screenshot) await wait('stale preview screenshot', page.screenshot({path:screenshot,timeout:remaining()}));
          await wait('watch_status with latest_attempt failed', (async () => {
            for (;;) {
              const {value,done} = await lines.next();
              assert.ok(!done, 'stdout ended before the failed attempt');
              const event = JSON.parse(value);
              if (event.event === 'watch_status' && event.status.latest_attempt === 'failed') return;
            }
          })());
          await compare(good);
          save(original);
          await compare(await shown('current build', heading));
        }
      } catch (error) {
        first = error;
        throw error;
      } finally {
        const stop = performance.now();
        child.stdin.end('\n');
        const kill = setTimeout(() => child.kill('SIGKILL'), remaining());
        try {
          const drained = (async () => { for await (const line of lines) JSON.parse(line); })();
          const [exit] = await Promise.all([closed, drained]);
          assert.deepEqual(exit,[0,null], 'Enter stops preview before the case deadline');
        } catch (error) {
          if (!first) throw error;
          first.cause = error;
        } finally {
          clearTimeout(kill);
          diagnostic(`Preview stop after Enter: ${Math.round(performance.now()-stop)} ms`);
        }
      }
    }
  } finally { rmSync(cwd, {force:true,recursive:true}); }
}
