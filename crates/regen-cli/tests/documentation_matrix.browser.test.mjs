// SPDX-License-Identifier: Apache-2.0
// Run with an installed documentation build, Chromium and Playwright. No downloads.
import test from 'node:test';
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {copyFileSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';

const {REGEN_BIN, CHROMIUM, PLAYWRIGHT_MODULE} = process.env;
const skip = !(REGEN_BIN && CHROMIUM && PLAYWRIGHT_MODULE) && 'Set REGEN_BIN, CHROMIUM and PLAYWRIGHT_MODULE';

test('each advertised workload command exports the independent target fixture', {skip:!REGEN_BIN && 'Set REGEN_BIN'}, t => {
  const run = args => JSON.parse(execFileSync(REGEN_BIN, args, {encoding:'utf8'}));
  const {selected:{features}} = run(['capabilities','--select','features','--json']);
  if (!features.includes('workload')) return t.skip('Build REGEN_BIN with --features workload');

  const matrix = JSON.parse(readFileSync(new URL('../../../docs/data/format-matrix.json', import.meta.url), 'utf8'));
  const root = mkdtempSync(join(tmpdir(), 'regen-matrix-workload-'));
  t.after(() => rmSync(root, {recursive:true, force:true}));
  mkdirSync(join(root, 'examples/deployment'), {recursive:true});
  const fixtures = new Map([
    ['compose', ['compose.yaml','candidate.compose.yaml']],
    ['k8s', ['k8s.yaml','candidate.k8s.yaml']],
    ['pod', ['pod.json','candidate.pod.json']],
    ['nixos', ['nixos.json','candidate.nixos.json']],
    ['quadlet', ['container.review','candidate.container.review']],
    ['ansible', ['ansible.yaml','candidate.ansible.yaml']],
    ['terraform', ['tf','candidate.tf']],
    ['puppet', ['pp','candidate.pp']],
    ['chef', ['rb','candidate.rb']],
    ['salt', ['sls','candidate.sls']]
  ].map(([format, [extension, candidate]]) => {
    const input = `examples/deployment/source.${extension}`;
    const fixture = new URL(`../../../${input}`, import.meta.url);
    copyFileSync(fixture, join(root, input));
    return [format, {input, candidate, fixture}];
  }));
  const legacy = new Set(['pod','nixos','quadlet']);
  const projection = {
    workload_id:'reviewer',
    image:'registry.example.invalid/critx/reviewer@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef',
    args:['inspect','--mode=offline','--limit=2'],
    env:{PUBLIC_LEVEL:'info', PUBLIC_REGION:'eu-test'}
  };
  for (const [from, source] of fixtures) {
    for (const [to, target] of fixtures) {
      if (from === to) continue;
      const route = `${from} to ${to}`;
      assert.equal(matrix.cells[from][matrix.columns.items.indexOf(to)], 'D', route);
      const hint = matrix.hints[from]?.[to]?.match(/`(regen workload [^`]+)`/);
      const args = hint
        ? hint[1].split(/\s+/).slice(1)
        : ['workload','--from',from,'--to',to,'--input',source.input,'--public-data','--ack-projection-only','--json'];
      const output = `${from}-to-${to}`;
      const report = run([...args,'--root',root,'--output',output]);
      assert.equal(report.source.format, from, route);
      assert.equal(report.candidate.format, to, route);
      assert.equal(report.decision, 'projection-only-review', route);
      assert.equal(report.applied, false, route);
      const paths = [target.candidate, 'receipt.json'];
      if (to === 'nixos') {
        paths.push('candidate.nix');
        assert.equal(report.supplement.evaluated, false, route);
      }
      const dir = join(root, output);
      assert.deepEqual(readdirSync(dir).sort(), paths.sort(), route);
      if (legacy.has(from) && legacy.has(to)) {
        assert.equal(report.checks.exact_reverse_bytes, true, route);
        assert.deepEqual(report.projection, projection, route);
        assert.deepEqual(readFileSync(join(dir, target.candidate)), readFileSync(target.fixture), route);
      } else {
        assert.equal(report.format, 'critx.workload-review/2', route);
        // Every source fixture except the Deployment selects no restart.
        assert.equal(report.checks.readback_equal, to !== 'k8s', route);
      }
    }
  }
});

async function guide(t, matrices) {
  const root = mkdtempSync(join(tmpdir(), 'regen-matrix-'));
  t.after(() => rmSync(root, {recursive:true, force:true}));
  const fences = matrices.map(matrix => `\`\`\`regen-matrix\n${JSON.stringify(matrix)}\n\`\`\`\n`);
  writeFileSync(join(root,'README.md'), `# Guide\n\n${fences.join('\n')}`);
  writeFileSync(join(root,'regen.project.json'), JSON.stringify({format:'regen.project/1', kind:'guide',
    config:'pages.json', input:null, resources:{}, template:'agents.txt', output:'out'}));
  writeFileSync(join(root,'pages.json'), JSON.stringify({format:'regen.guide-selection/1', title:'Guide',
    pages:[{source:'README.md', title:'Guide', slug:'', id:'guide'}], supplementary_roots:[], excluded_components:[]}));
  writeFileSync(join(root,'agents.txt'), 'Guide\n');
  execFileSync(REGEN_BIN, ['run','--root',root]);

  const {chromium} = await import(PLAYWRIGHT_MODULE);
  const browser = await chromium.launch({executablePath:CHROMIUM, ignoreDefaultArgs:['--hide-scrollbars']});
  t.after(() => browser.close());
  const url = pathToFileURL(join(root,'out/index.html')).href;
  return {browser, url};
}

const desktop = {offline:true, viewport:{width:960,height:540}, reducedMotion:'reduce'};
const phone = {...desktop, viewport:{width:390,height:844}};

test('plain RST exposes both markup paths and keeps the five requirements profiles together', {skip}, async t => {
  const matrix = JSON.parse(readFileSync(new URL('../../../docs/data/format-matrix.json', import.meta.url), 'utf8'));
  const {browser, url} = await guide(t, [matrix]);
  const page = await browser.newPage({...desktop, hasTouch:true});
  await page.goto(url);
  const rows = page.locator('.rgm-scroll tr').filter({has:page.locator('td')});
  assert.equal(await page.locator('.rgm-mobile').count(), 0);
  assert.equal(await rows.count(),38);
  assert.deepEqual(matrix.columns.groups.at(-1), ['CritX Foundation',9]);
  assert.deepEqual(matrix.columns.items.slice(29), ['inventory','packet','plan','policy','test-discovery','assurance-case','examination','record','add-bundle']);
  const names = matrix.columns.items;
  assert.equal(names.indexOf('rst'),8);
  for (const [from,to,pattern] of [
    ['commonmark','csv',/--via html/],['html','html',/Normalize/],
    ['rst','asciidoc',/Direct/],['html','rst',/Direct/],['rst','xml',/--via html,xhtml/],
    ['xml','rst',/--via xhtml,html/],['yaml','rst',/--via json/],['needs-json','reqif',/specification_id/]
  ]) {
    const cell=rows.nth(names.indexOf(from)).locator('td').nth(names.indexOf(to));
    await cell.tap();
    const text=await page.locator('.rgm-tip').innerText();
    assert.match(text,pattern);
    assert.match(text,from==='needs-json' ? /Requirements/ : /Markup/);
    await page.keyboard.press('Escape');
  }
});

test('symbols preserve the status and its conditions across reading modes', {skip}, async t => {
  const legend = [['D','Direct'],['C','Chain'],['N','Normalize'],['W','Workload review'],['-','Absent']];
  const items = ['A','B','C','D','E','F','G'];
  const {browser, url} = await guide(t, [{
    title:'Transfer', rows:{label:'Source', code:true, items:['F'], groups:[['Local',1]], hints:{F:'Enable source'}},
    columns:{label:'Target', items, groups:[['East',2],['West',5]], hints:{B:'Enable target',F:'Enable source'}},
    legend, symbols:{D:'right',C:'right-filled',N:'align-middle',W:'box-arrow','-':'dash'},
    cells:{F:'DDCCWN-'}, hints:{F:{B:'Matching `keys` only',D:'Enable intermediate',E:'Use `regen workload`',G:'Closed'}}
  }]);
  const page = await browser.newPage({...desktop, hasTouch:true});
  await page.goto(url);
  const cells = page.locator('.rgm-scroll td'), key = page.locator('.rgm-key b');
  const tip = page.locator('.rgm-tip');
  assert.ok(!await page.locator('.regen-matrix dl').isVisible());
  assert.equal(await page.locator('.regen-matrix summary').count(), 0);
  const paint = elements => elements.map(el => {
    const style = getComputedStyle(el, '::before');
    return [style.maskImage, style.backgroundColor];
  });
  const palettes = [];
  for (const colorScheme of ['light','dark']) {
    await page.emulateMedia({colorScheme});
    const marks = await key.evaluateAll(paint);
    const [direct,chain,normalize,workload,absent] = marks;
    assert.deepEqual(await cells.evaluateAll(paint), [direct,direct,chain,chain,workload,normalize,absent]);
    const [blue,orange,neutral,,dash] = marks.map(([,ink]) => ink);
    const rgb = color => color.match(/\d+/g).map(Number);
    assert.ok(rgb(blue)[2] > rgb(blue)[0] && rgb(orange)[0] > rgb(orange)[2]);
    assert.notEqual(dash, blue);
    assert.notEqual(dash, orange);
    if (colorScheme === 'dark') assert.equal(neutral, 'rgb(255, 255, 255)');
    else assert.ok(rgb(neutral).every(channel => channel < 128));
    palettes.push([blue,orange]);
  }
  assert.notDeepEqual(palettes[0], palettes[1]);
  await page.emulateMedia({forcedColors:'active'});
  const marks = await key.evaluateAll(paint);
  assert.equal(new Set(marks.map(([,ink]) => ink)).size, 1);
  assert.deepEqual(await cells.evaluateAll(paint), [0,0,1,1,3,2,4].map(i => marks[i]));
  // Compare decoded silhouettes, not color or the names assigned by the author.
  const shapes = await page.evaluate(async masks => {
    const canvas = document.createElement('canvas');
    const ctx = canvas.getContext('2d');
    return Promise.all(masks.map(async mask => {
      const image = new Image();
      image.src = mask.match(/^url\("([^"]+)"\)$/)[1];
      await image.decode();
      ctx.clearRect(0,0,52,44);
      ctx.drawImage(image,0,0,52,44);
      return Array.from(ctx.getImageData(0,0,52,44).data.filter((_,i) => i % 4 === 3));
    }));
  }, marks.map(([mask]) => mask));
  assert.ok(shapes.every(shape => shape.some(Boolean)));
  assert.equal(new Set(shapes.map(shape => shape.join(','))).size, 5);
  await cells.first().hover();
  assert.match(await tip.innerText(), /Direct\s+Enable source/);
  await cells.first().tap();
  await page.keyboard.press('ArrowRight');
  const selected = page.getByRole('cell', {name:'Local F East B Direct', exact:true});
  assert.ok(await selected.evaluate(cell => cell === document.activeElement));
  assert.match(await tip.innerText(), /Direct\s+Enable source\s+Enable target\s+Matching keys only/);
  assert.deepEqual(await tip.locator('code').allTextContents(), ['F', 'keys']);
  assert.ok(await tip.locator('code').evaluateAll(nodes => nodes.every(node=>/mono/i.test(getComputedStyle(node).fontFamily))));
  const session = await page.context().newCDPSession(page);
  const {nodes} = await session.send('Accessibility.getFullAXTree');
  const entry = nodes.find(node => node.role.value === 'cell' && node.name.value === 'Local F East B Direct');
  assert.equal(entry.description.value, 'Enable source Enable target Matching keys only');
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('ArrowRight');
  assert.match(await tip.innerText(), /Chain\s+Enable source\s+Enable intermediate/);
  await page.keyboard.press('End');
  assert.match(await tip.innerText(), /Target: G \(West\)\s+Absent\s+Closed/);
  assert.doesNotMatch(await tip.innerText(), /Enable source/);
  await page.keyboard.press('ArrowLeft');
  assert.match(await tip.innerText(), /Normalize\s+Enable source$/);
  assert.deepEqual(await tip.locator('[data-rgm]').evaluateAll(paint), [marks[2]]);
  await page.keyboard.press('ArrowLeft');
  const workload = page.getByRole('cell', {name:'Local F West E Workload review', exact:true});
  assert.ok(await workload.evaluate(cell => cell === document.activeElement));
  assert.match(await tip.innerText(), /Workload review\s+Enable source\s+Use regen workload/);
  assert.deepEqual(await tip.locator('[data-rgm]').evaluateAll(paint), [marks[3]]);
  await page.keyboard.press('Escape');
  // Navigation scrolled the row underneath the mouse. Let the browser deliver the
  // resulting pointer boundary events before checking dismissal.
  await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
  assert.ok(!await tip.isVisible());

  const plain = await browser.newPage({...phone, javaScriptEnabled:false});
  await plain.goto(url);
  const rows = plain.locator('.regen-matrix dl'), notes = plain.locator('.rgm-notes li');
  await plain.emulateMedia({media:'print'});
  assert.ok(!await plain.locator('.rgm-scroll').isVisible());
  assert.ok(await rows.isVisible());
  assert.match(await rows.innerText(), /Direct: East: A \[1\], B \[1, 2, 3\]/);
  assert.match(await rows.innerText(), /Chain: West: C \[1\], D \[1, 4\]/);
  assert.match(await rows.innerText(), /Normalize: West: F \[1\]/);
  assert.match(await rows.innerText(), /Workload review: West: E \[1, 5\]/);
  assert.match(await rows.innerText(), /Absent: West: G \[6\]/);
  assert.deepEqual(await notes.allTextContents(),
    ['Enable source','Enable target','Matching keys only','Enable intermediate','Use regen workload','Closed']);
  await plain.emulateMedia({media:'screen'});
  assert.ok(await plain.locator('.rgm-scroll').isVisible());
  assert.ok(await rows.isVisible());
  await plain.evaluate(() => { for (const sheet of document.styleSheets) sheet.disabled = true; });
  assert.deepEqual(await plain.locator('.rgm-scroll td').allInnerTexts(),
    ['Direct','Direct','Chain','Chain','Workload review','Normalize','Absent']);
});

test('matrix details survive selection and recover after scrolling without ARIA reflection', {skip}, async t => {
  const items = Array.from({length:19}, (_, i) => `Item ${i}`);
  const {browser, url} = await guide(t, [{
    title:'Support', rows:{label:'From', items, hints:{'Item 0':'A'.repeat(160)}},
    columns:{label:'To', items, hints:{'Item 0':'B'.repeat(160)}},
    cells:Object.fromEntries(items.map(item => [item, 'Y'.repeat(items.length)])),
    legend:[['Y','Included']], hints:{'Item 0':{'Item 0':'C'.repeat(240)}}
  }, {
    title:'Next', rows:{label:'Edition',items:['Brief']}, columns:{label:'Section',items:['Summary']},
    cells:{Brief:'Y'}, legend:[['Y','Included']]
  }]);
  // Keep the long note scrollable while staying above the table's 28rem height cutoff.
  const page = await browser.newPage({...desktop, viewport:{width:960,height:455}});
  await page.addInitScript(() => {
    delete Element.prototype.ariaLabelledByElements;
    delete Element.prototype.ariaDescribedByElements;
  });
  await page.goto(url);
  const frame = page.locator('.rgm-scroll').first(), first = frame.locator('td').first();
  const tip = page.locator('.rgm-tip').first(), next = page.locator('.rgm-scroll td').last();
  const press = key => page.keyboard.press(key);
  await next.focus();
  await press('Shift+Tab');
  assert.ok(await first.evaluate(cell => cell === document.activeElement));
  await press('ArrowRight');
  assert.match(await tip.innerText(), /To: Item 1/);
  await press('ArrowLeft');
  await press('Escape');
  await page.locator('.rgm-key').first().hover();
  await page.mouse.move(1,1);
  assert.ok(!await tip.isVisible());
  for (const key of ['Enter','Space']) {
    await frame.evaluate(f => f.scrollTo(f.scrollWidth, f.scrollHeight));
    await tip.waitFor({state:'hidden'});
    await press(key);
    await tip.waitFor({state:'visible'});
    assert.ok((await tip.innerText()).includes('C'.repeat(240)));
    assert.ok(await first.evaluate(cell => {
      const r = cell.getBoundingClientRect(), corner = cell.closest('table').rows[0].cells[0].getBoundingClientRect();
      return r.left >= corner.right - 1 && r.top >= corner.bottom - 1 && cell === document.activeElement;
    }));
  }
  assert.ok(await tip.evaluate(el => el.scrollHeight > el.clientHeight && el.getBoundingClientRect().right <= document.documentElement.clientWidth - 8));
  await press('Tab');
  assert.ok(await next.evaluate(el => el === document.activeElement));
  assert.ok(!await tip.isVisible());
  await press('Escape');
  await first.click();
  await tip.getByText('Included').dblclick({position:{x:12,y:8}});
  assert.equal(await page.evaluate(() => getSelection().toString().trim()), 'Included');
  assert.ok(await tip.isVisible());
  await press('Escape');
  assert.ok(!await tip.isVisible());
});

test('group headers preserve coordinates, notes and keyboard movement across spans', {skip}, async t => {
  const items = Array.from({length:12}, (_, i) => `Item ${i}`);
  items[11] = 'LongUnbrokenItemIdentifier';
  const title = 'Long column group title that wraps across several lines';
  const a = [['First',2],['Second',10]], b = [['One',1],['Two',2],[title,9]];
  const cases = [[a,a],[a,b],[a,undefined],[undefined,b]];
  const {browser, url} = await guide(t, cases.map(([rows, columns]) => ({
    title:'Support', rows:{label:'From', items, groups:rows}, columns:{label:'To', items, groups:columns},
    cells:Object.fromEntries(items.map(item => [item, 'Y'.repeat(items.length)])),
    legend:[['Y','Included']], hints:{'Item 2':{'Item 1':'Special case'}}
  })));
  const page = await browser.newPage({...desktop, hasTouch:true});
  await page.goto(url);
  for (const [i, [rows, columns]] of cases.entries()) {
    const matrix = page.locator('.regen-matrix').nth(i);
    const first = matrix.locator('td').first();
    assert.ok(await matrix.locator('thead').evaluate(head => {
      const [rowTitle, columnTitle] = head.rows[0].cells;
      const rowKey = head.closest('table').querySelector('[scope="row"]');
      const key = rowKey.getBoundingClientRect(), left = rowTitle.getBoundingClientRect();
      const top = columnTitle.getBoundingClientRect();
      const labelStart = el => el.getBoundingClientRect().left + parseFloat(getComputedStyle(el).paddingLeft);
      return rowTitle.textContent === 'From' && columnTitle.textContent === 'To'
        && Math.abs(labelStart(rowTitle) - labelStart(rowKey)) < 1
        && Math.abs(left.bottom - key.top) < 1 && Math.abs(top.left - key.right) < 1
        && Math.abs(top.right - head.getBoundingClientRect().right) < 1
        && top.bottom <= head.querySelector('[scope="col"]').getBoundingClientRect().top + 1;
    }), `titles align with their own axes in matrix ${i}`);
    await first.tap();
    assert.match(await matrix.locator('.rgm-tip').innerText(), /From: Item 0/);
    const press = key => page.keyboard.press(key);
    for (const key of ['ArrowRight','ArrowDown','ArrowDown']) await press(key);
    const name = [rows && 'Second','Item 2',columns === a ? 'First' : columns && 'Two','Item 1','Included']
      .filter(Boolean).join(' ');
    const selected = matrix.getByRole('cell', {name, exact:true});
    assert.ok(await selected.evaluate(cell => cell === document.activeElement));
    assert.match(await matrix.locator('.rgm-tip').innerText(), /Special case/);
    for (const key of ['ArrowUp','ArrowLeft','End','Control+End']) await press(key);
    assert.ok(await matrix.locator('td').last().evaluate(cell => {
      const corner = cell.closest('table').rows[0].cells[0].getBoundingClientRect();
      const bounds = cell.getBoundingClientRect();
      return cell === document.activeElement && bounds.top >= corner.bottom - 1 && bounds.left >= corner.right - 1;
    }));
    assert.ok(await matrix.locator('thead tr:first-child span').evaluate(label => {
      const frame = label.closest('.rgm-scroll'), box = label.getBoundingClientRect();
      return box.left >= frame.querySelector('[scope="row"]').getBoundingClientRect().right
        && box.right <= frame.getBoundingClientRect().left + frame.clientWidth + 1;
    }), `column title stays visible after scrolling matrix ${i}`);
    if (columns) {
      assert.ok(await matrix.locator('[scope="colgroup"] span').last().evaluate(label => {
        const frame = label.closest('.rgm-scroll'), box = label.getBoundingClientRect();
        const corner = frame.querySelector('thead th').getBoundingClientRect();
        const key = frame.querySelector('[scope="row"]').getBoundingClientRect();
        return frame.scrollLeft > 0 && Math.abs(key.right - corner.right) < 1
          && box.left > corner.right && box.right <= frame.getBoundingClientRect().left + frame.clientWidth + 1;
      }), `last group label clears the sticky keys in matrix ${i}`);
    }
    for (const key of ['Home','Control+Home']) await press(key);
    assert.ok(await first.evaluate(cell => cell === document.activeElement));
  }
  const staticPage = await browser.newPage({...phone, javaScriptEnabled:false});
  await staticPage.goto(url);
  const matrix = staticPage.locator('.regen-matrix').nth(1);
  assert.deepEqual(await matrix.locator('[scope="rowgroup"]').allTextContents(), ['First','Second']);
  assert.deepEqual(await matrix.locator('[scope="colgroup"]').allTextContents(), ['One','Two',title]);
  const band = matrix.locator('[scope="rowgroup"]').first();
  const background = el => getComputedStyle(el).backgroundColor;
  const plane = await band.evaluate(background);
  for (const key of await matrix.locator('tbody').first().locator('[scope="row"]').all()) {
    await key.hover();
    assert.equal(await key.evaluate(el => getComputedStyle(el).fontWeight), '500');
    assert.notEqual(await key.evaluate(background), plane);
    assert.equal(await band.evaluate(background), plane);
  }
  assert.ok(await matrix.locator('[scope="rowgroup"]').evaluateAll(headers =>
    headers.every(h => getComputedStyle(h).borderBlockEndWidth === '0px')));
  assert.ok(await matrix.locator('dl').isVisible());
  assert.match(await matrix.locator('dl').innerText(), /Second: Item 2\s+Included: One: Item 0; Two: Item 1 \[1\]/);
  assert.equal(await matrix.locator('.rgm-notes').innerText(), 'Special case');
});

test('phone explorer filters both directions and discloses the original numbered notes', {skip}, async t => {
  const items = ['json','csv','html'];
  const {browser, url} = await guide(t, [{
    title:'Routes', rows:{label:'Source', code:true, items, groups:[['Data',2],['Markup',1]]},
    columns:{label:'Target', code:true, items, groups:[['General',1],['Other',2]], hints:{csv:'Enable CSV'}},
    legend:[['D','Direct'],['C','Chain'],['N','Normalize'],['-','Absent']],
    symbols:{D:'right',C:'right-filled',N:'align-middle','-':'dash'},
    cells:{json:'ND-',csv:'C-D',html:'-CN'},
    hints:{csv:{json:'Use the header'},html:{csv:'Use `--via json` for <table>'}}
  }]);
  const page = await browser.newPage({...phone, hasTouch:true});
  await page.goto(url);
  const explorer = page.getByRole('group', {name:'Format route explorer'});
  const status = explorer.getByRole('status');
  const results = explorer.locator('.rgm-item');
  const frame = page.locator('.rgm-scroll');
  const button = name => explorer.getByRole('button', {name});
  await explorer.waitFor();
  assert.ok(!await frame.isVisible());
  assert.ok(!await page.locator('.rgm-tip').isVisible());
  assert.equal(await button('Available 2').getAttribute('aria-pressed'), 'true');
  assert.equal(await status.innerText(), '2 targets from json');
  await page.locator('.rgm-notes code').evaluate(code => {
    code.id = 'original-code';
    code.dataset.source = 'original';
  });
  await explorer.getByLabel('Source format', {exact:true}).selectOption('csv');
  assert.equal(await status.innerText(), '2 targets from csv');
  assert.deepEqual(await results.locator('code').allTextContents(), ['json','html']);
  assert.deepEqual(await explorer.getByRole('heading').allTextContents(), ['General','Other']);
  await button('Direct 1').tap();
  assert.equal(await status.innerText(), '1 target from csv');
  assert.equal(await results.locator('code').innerText(), 'html');
  await button(/Switch to target format/).tap();
  assert.equal(await explorer.getByLabel('Target format', {exact:true}).inputValue(), 'csv');
  assert.equal(await status.innerText(), '1 source to csv');
  assert.equal(await results.locator('code').innerText(), 'json');
  await button('All 3').tap();
  assert.equal(await results.count(), 3);
  assert.ok(await button('csv Absent').isVisible());
  await button('Chain 1').tap();
  assert.equal(await button('Chain 1').getAttribute('aria-pressed'), 'true');
  assert.equal(await explorer.getByRole('heading').innerText(), 'Markup');
  const item = button('html Chain');
  const detail = page.locator('#' + await item.getAttribute('aria-controls'));
  assert.ok(!await detail.isVisible());
  await item.tap();
  assert.equal(await item.getAttribute('aria-expanded'), 'true');
  assert.match(await detail.innerText(), /html to csv, Chain/);
  assert.deepEqual(await detail.locator('li').evaluateAll(notes => notes.map(n => [n.value, n.textContent])),
    [[1,'Enable CSV'],[3,'Use --via json for <table>']]);
  assert.equal(await detail.locator('li code').innerText(), '--via json');
  assert.equal(await detail.locator('li [id], li [data-source], li table').count(), 0);
  await item.tap();
  assert.ok(!await detail.isVisible());
  await button('Show full matrix table').tap();
  assert.ok(await frame.isVisible());
  await button('Hide full matrix table').tap();
  assert.ok(!await frame.isVisible());

  await page.emulateMedia({media:'print'});
  assert.ok(!await explorer.isVisible());
  assert.ok(await page.locator('.rgm-text').isVisible());
  await page.emulateMedia({media:'screen'});
  await page.setViewportSize(desktop.viewport);
  assert.ok(!await explorer.isVisible());
  assert.ok(await frame.isVisible());
  await page.setViewportSize(phone.viewport);
  assert.equal(await page.locator('.rgm-mobile').count(), 1);
  assert.equal(await status.innerText(), '1 source to csv');
});

test('phone explorer keeps symbolic report contents and omitted entries on their authored axes', {skip}, async t => {
  const {browser, url} = await guide(t, [{
    title:'Report contents', rows:{label:'Edition', items:['Brief']},
    columns:{label:'Content', items:['Summary','Source files']},
    legend:[['Y','Included'],['-','Omitted']], symbols:{Y:'right','-':'dash'},
    cells:{Brief:'Y-'}, hints:{Brief:{'Source files':'The brief links to the archive.'}}
  }]);
  const page = await browser.newPage(phone);
  await page.goto(url);
  const explorer = page.locator('.rgm-mobile');
  assert.equal(await explorer.getAttribute('aria-label'), 'Edition by Content');
  assert.equal(await explorer.getByLabel('Edition', {exact:true}).inputValue(), 'Brief');
  assert.equal(await explorer.getByRole('group', {name:'Route kind'}).count(), 0);
  assert.equal(await explorer.getByRole('status').innerText(), '2 entries for Brief');
  const included = explorer.getByRole('button', {name:'Summary Included'});
  assert.equal(await included.locator('b[data-rgm="right"]').textContent(), '');
  const omitted = explorer.getByRole('button', {name:'Source files Omitted'});
  assert.ok(await omitted.isVisible());
  const detail = page.locator('#' + await omitted.getAttribute('aria-controls'));
  assert.equal(await detail.locator('li').textContent(), 'The brief links to the archive.');
  await omitted.click();
  assert.match(await detail.innerText(), /Brief, Source files, Omitted/);
  assert.ok(await detail.locator('li').isVisible());
  assert.equal(await explorer.locator('code').count(), 0);
  await explorer.getByRole('button', {name:/Swap axis/}).click();
  assert.equal(await explorer.getByLabel('Content', {exact:true}).inputValue(), 'Summary');
  assert.ok(await explorer.getByRole('button', {name:'Brief Included'}).isVisible());
});

test('narrowing a text matrix respects existing explorers and keeps its own axis labels', {skip}, async t => {
  const matrix = {
    title:'Support', rows:{label:'Edition',items:['Brief']}, columns:{label:'Section',items:['Summary']},
    cells:{Brief:'Y'}, legend:[['Y','Included']]
  };
  const {browser, url} = await guide(t, [matrix, matrix, matrix]);
  const page = await browser.newPage(desktop);
  await page.goto(url);
  const matrices = page.locator('.regen-matrix');
  await matrices.evaluateAll(figures => {
    for (const [i, name] of ['wr-rgm-mobile','rgm-mobile'].entries()) {
      const existing = document.createElement('div');
      existing.className = name;
      figures[i].prepend(existing);
    }
  });
  const cell = matrices.last().locator('td');
  await cell.focus();
  const tip = matrices.last().locator('.rgm-tip:popover-open');
  await tip.waitFor();
  await page.setViewportSize(phone.viewport);
  const explorer = matrices.last().getByRole('group', {name:'Edition by Section'});
  await explorer.waitFor();
  assert.equal(await tip.count(), 0);
  assert.equal(await cell.getAttribute('data-detail'), null);
  assert.equal(await matrices.locator('.wr-rgm-mobile, .rgm-mobile').count(), 3);
  assert.equal(await explorer.getByRole('group', {name:'Route kind'}).count(), 0);
  assert.equal(await explorer.getByLabel('Edition', {exact:true}).inputValue(), 'Brief');
  assert.equal(await explorer.getByRole('status').innerText(), '1 entry for Brief');
  assert.ok(await explorer.getByRole('button', {name:'Summary Included'}).isVisible());
  await explorer.getByRole('button', {name:/Swap axis/}).click();
  assert.equal(await explorer.getByLabel('Section', {exact:true}).inputValue(), 'Summary');
});
