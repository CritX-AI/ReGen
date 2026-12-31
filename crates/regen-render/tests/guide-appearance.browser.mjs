// SPDX-License-Identifier: Apache-2.0
// Run against an assembled guide, with a fresh browser context for each device.
import assert from 'node:assert/strict';

export async function guideAppearance(browser, guide) {
  const url = new URL('guide/diagrams/index.html', guide).href;
  const sample = async () => {
    const marks = [...document.querySelectorAll('.corporate-mark img')].filter(n => n.getClientRects().length);
    if (marks.length !== 1) throw Error(`Expected a single visible CritX mark, got ${marks.length}`);
    const still = document.querySelector('.brand-lockup img');
    const art = getComputedStyle(still.parentElement).backgroundImage;
    const logo = getComputedStyle(still).opacity === '0' ? new Image() : still;
    if (logo !== still) logo.src = /^url\("(.+)"\)$/.exec(art)[1];
    await Promise.all([logo.decode(), marks[0].decode()]);
    const root = document.documentElement;
    const css = selector => getComputedStyle(document.querySelector(selector));
    return {
      theme: root.dataset.theme, scheme: getComputedStyle(root).colorScheme,
      paper: css('html').backgroundColor, ink: css('html').color,
      logo: logo.currentSrc.split('/').pop(),
      mark: marks[0].currentSrc.split('/').pop(),
      icon: document.querySelector('link[rel="icon"][type="image/svg+xml"]').href.split('/').pop(),
      diagram: css('.rgd-book').getPropertyValue('--rgd-paper').trim(),
      code: [css('pre').backgroundColor, css('pre code').color],
    };
  };
  let baseline;
  for (const colorScheme of ['light', 'dark']) {
    const page = await browser.newPage({colorScheme, reducedMotion:'reduce'});
    try {
      await page.goto(url);
      const dark = await page.evaluate(sample);
      assert.equal(dark.theme, 'dark'); assert.equal(dark.scheme, 'dark');
      assert.equal(dark.paper, 'rgb(24, 28, 35)');
      assert.equal(dark.mark,'r1.svg'); assert.equal(dark.icon,'r1-tile.svg');
      if (baseline) assert.deepEqual(dark, baseline); else baseline = dark;
      const panel = page.locator('[data-reading-options]');
      const select = panel.getByRole('combobox', {name:'Appearance'});
      await panel.locator('summary').first().click();
      assert.deepEqual(await select.locator('option').allTextContents(), ['Dark','Light']);
      await select.selectOption({label:'Light'});
      const light = await page.evaluate(sample);
      assert.equal(light.theme,'light'); assert.equal(light.scheme,'light');
      assert.equal(light.mark,'r1-paper.svg'); assert.equal(light.icon,dark.icon);
      assert.match(light.logo,/-light\.svg$/);
      await page.reload(); assert.deepEqual(await page.evaluate(sample), light);
      await panel.locator('summary').first().click();
      await select.selectOption({label:'Dark'}); assert.deepEqual(await page.evaluate(sample), dark);
      await select.selectOption({label:'Light'});
      await panel.getByRole('button',{name:'Reset reading options'}).click();
      assert.deepEqual(await page.evaluate(sample), dark);
      await page.evaluate(() => sessionStorage.setItem('critx.documentation.reading.v1',
        JSON.stringify({theme:'system', spacing:'relaxed', motion:false, focus:true})));
      await page.reload(); assert.deepEqual(await page.evaluate(sample), dark);
      assert.equal(await page.locator('html').getAttribute('data-reading-spacing'),'relaxed');
    } finally { await page.close(); }
  }
  const cold = await browser.newPage({colorScheme:'light', javaScriptEnabled:false});
  try {
    await cold.goto(url);
    // With script blocked the browser cannot repair a light first paint.
    const noScript = await cold.evaluate(sample);
    assert.equal(noScript.paper, baseline.paper); assert.equal(noScript.scheme,'dark');
    assert.equal(noScript.theme,'dark'); assert.doesNotMatch(noScript.logo,/-light\.svg$/);
  } finally { await cold.close(); }
}

export async function guideSearch(browser, guide) {
  const page = await browser.newPage({viewport:{width:1440,height:860}, reducedMotion:'reduce'});
  try {
    for (const width of [1440, 390]) {
      await page.setViewportSize({width, height:860});
      await page.goto(new URL('guide/changelog/index.html', guide).href);
      if (width === 390) await page.locator('.page-contents summary').click();
      const entries = await page.locator('.page-contents a').evaluateAll(links => links.map(link => {
        const heading = document.getElementById(link.hash.slice(1));
        const range = document.createRange();
        range.selectNodeContents(link);
        return [heading.tagName, range.getBoundingClientRect().left];
      }));
      const versions = entries.filter(([tag]) => tag === 'H2');
      assert.ok(versions.length > 1 && entries.some(([tag]) => tag === 'H3'));
      for (const [tag, left] of entries) {
        assert.notEqual(tag, 'H1');
        if (tag === 'H2') assert.equal(left, versions[0][1]);
        else assert.ok(left > versions[0][1]);
      }
    }
    await page.setViewportSize({width:1440,height:860});
    await page.goto(new URL('guide/index.html', guide).href);
    const summary = page.locator('.guide-agents > summary');
    await page.evaluate(() => document.fonts.ready);
    const height = await summary.evaluate(node => node.getBoundingClientRect().height);
    await summary.click();
    assert.equal(await summary.evaluate(node => node.getBoundingClientRect().height), height);
    await summary.click();

    await page.keyboard.press('/');
    const search = page.getByRole('searchbox', {name:'Search the guide'});
    assert(await search.evaluate(n => document.activeElement === n));
    await search.fill('json_toml_null');
    const result = page.locator('#search-results a[href*="decisions/index.html"]');
    await result.first().click();
    const highlighted = async () => {
      await page.waitForFunction(() => CSS.highlights.get('guide-match')?.size);
      return page.evaluate(() => {
        const [range] = CSS.highlights.get('guide-match');
        const rect = range.getBoundingClientRect();
        return [range.toString(), rect.top > 0 && rect.bottom < innerHeight, !!range.startContainer.parentElement.closest('pre')];
      });
    };
    assert.deepEqual(await highlighted(), ['json_toml_null', true, true]);
    await page.reload();
    assert.deepEqual(await highlighted(), ['json_toml_null', true, true]);
    await search.fill('Rendering steps');
    await page.locator('#search-results a[href*="diagrams/index.html"]').first().click();
    assert.deepEqual(await highlighted(), ['Rendering steps', true, false]);
    assert.equal(await page.locator('.rgd-view-picker[open]').count(), 0);
    await page.setViewportSize({width:390,height:844});
    await search.fill('no-such-guide-entry-<img>');
    await page.getByText(/^No matches\./).waitFor();
    await search.fill('Get-FileHash');
    await page.locator('#search-results mark').first().waitFor();
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    await search.press('ArrowDown');
    assert(await page.locator('#search-results a').first().evaluate(n => document.activeElement === n));
    await page.keyboard.press('Escape');
    assert.equal(await search.inputValue(), '');
    assert(!await page.locator('#search-results').isVisible());
  } finally { await page.close(); }
}

// Also runs on a complete, source-bound manual: capture the parser's nodes
// before deferred presentation and reject even temporary mutations to them.
export async function guideMotion(browser, guide) {
  const page = await browser.newPage({viewport:{width:1440,height:900}, reducedMotion:'no-preference'});
  try {
    await page.addInitScript(() => {
      document.addEventListener('readystatechange', () => {
        if (document.readyState !== 'interactive') return;
        const changed = window.changedTargets = [];
        const observer = new MutationObserver(records => changed.push(...records.map(r => r.target.nodeName)));
        for (const node of document.querySelectorAll('.lead-plate, .brand-link, [data-lead-title], .explore-entry, .page-contents a, [data-header-sheet] > summary, .motion-choice')) {
          observer.observe(node, {attributes:true, characterData:true, childList:true, subtree:true});
        }
      });
    });
    const check = page.getByRole('checkbox', {name:'Animations', exact:true});
    const logo = page.locator('.brand-lockup picture');
    const playing = () => page.waitForFunction(() => {
      const picture = document.querySelector('.brand-lockup picture');
      return getComputedStyle(picture).backgroundImage.includes('regen-v3-rendezvous.svg') &&
        getComputedStyle(picture.querySelector('img')).opacity === '0';
    });
    const still = async () => {
      assert.deepEqual(await logo.evaluate(n => [getComputedStyle(n).backgroundImage,
        getComputedStyle(n.querySelector('img')).opacity]), ['none', '1']);
    };
    const plate = () => page.locator('.lead-plate').evaluate(n => getComputedStyle(n, '::before').animationPlayState);
    const heading = page.locator('[data-lead-title]');
    const stream = page.locator('.transform-field path').first();
    const field = page.locator('.transform-field img');
    const home = new URL('index.html', guide).href;
    const reading = new URL('guide/verify/index.html', guide).href;
    await page.goto(home);
    assert.equal(await check.count(), 0);
    await field.evaluate(image => image.decode());
    await playing();
    assert.equal(await plate(), 'running');
    await page.waitForFunction(() => parseFloat(getComputedStyle(document.querySelector('[data-lead-title]')).getPropertyValue('--seam-at')) < 90);
    const geometry = () => heading.evaluate(h => {
      const line = h.firstElementChild, next = h.nextElementSibling;
      return [h, line, next].flatMap(element => {
        const {x, y, width, height} = element.getBoundingClientRect();
        return [x, y, width, height];
      });
    });
    const running = await geometry();
    const start = await heading.evaluate(h => h.getAnimations().find(a => a.animationName === 'lead-seam-pass').startTime);
    await page.waitForFunction(() => getComputedStyle(document.querySelector('[data-lead-title] > span')).maskImage === 'none');
    assert.deepEqual(await geometry(), running, 'finishing the pass must not move the reading line or the next paragraph');
    await page.waitForFunction(() => document.querySelector('[data-lead-title]').getAnimations().some(a => a.animationName === 'lead-seam-pass' && a.startTime !== null));
    const repeat = await heading.evaluate(h => h.getAnimations().find(a => a.animationName === 'lead-seam-pass').startTime);
    assert.ok(repeat - start >= 6000 && repeat - start <= 8000, 'repeat the visible pass in 6–8 seconds');
    assert.deepEqual(await geometry(), running, 'the alternate font must stay out of layout');
    // Moving across the title must leave the automatic pass and header art alone.
    const begin = await stream.evaluate(n => n.getAnimations()[0].startTime);
    const phase = await stream.evaluate(n => getComputedStyle(n).strokeDashoffset);
    const lineBox = await heading.boundingBox();
    for (const fraction of [.2, .8, .35]) {
      const x = lineBox.x + lineBox.width * fraction;
      await page.mouse.move(x, lineBox.y + lineBox.height / 2, {steps: 6});
      assert.ok(await heading.evaluate(h => h.getAnimations().every(a =>
        a.animationName === 'lead-seam-pass' && a.playState === 'running')));
      assert.deepEqual(await geometry(), running);
      assert.equal(await stream.evaluate(n => n.getAnimations()[0].startTime), begin);
      assert.equal(await plate(), 'running');
    }
    assert.notEqual(await stream.evaluate(n => getComputedStyle(n).strokeDashoffset), phase);
    assert.deepEqual(await geometry(), running);
    await page.mouse.move(lineBox.x, lineBox.y + lineBox.height + 16);
    await page.waitForFunction(() => getComputedStyle(document.querySelector('[data-lead-title] > span')).maskImage === 'none');
    const offset = await stream.evaluate(n => getComputedStyle(n).strokeDashoffset);
    await page.waitForFunction(old => getComputedStyle(document.querySelector('.transform-field path')).strokeDashoffset !== old, offset);
    assert.deepEqual(await page.evaluate(() => window.changedTargets), []);
    await page.goto(reading);
    await page.locator('[data-reading-options] > summary').click();
    assert.ok(await check.isChecked());
    await check.press('Space');
    await still();
    await page.goto(home);
    await still();
    assert.equal(await plate(), 'paused');
    assert.equal(await stream.evaluate(n => getComputedStyle(n).animationPlayState), 'paused');
    assert.equal(await heading.evaluate(n => getComputedStyle(n.firstElementChild).maskImage), 'none');
    assert.deepEqual(await page.evaluate(() => window.changedTargets), []);
    await page.goto(reading);
    await page.locator('[data-reading-options] > summary').click();
    assert.equal(await check.isChecked(), false);
    await still();
    await check.check();
    await playing();
    await page.emulateMedia({reducedMotion:'reduce'});
    await page.waitForFunction(() => getComputedStyle(document.querySelector('.brand-lockup img')).opacity === '1');
    await still();
    assert.deepEqual(await page.evaluate(() => window.changedTargets), []);
    await page.goto(home);
    await still();
    assert.equal(await stream.evaluate(n => getComputedStyle(n).animationName), 'none');
    await page.emulateMedia({reducedMotion:'no-preference'});
    await playing();
    await page.locator('.explore-entry').first().hover({position:{x:12,y:12}});
    await page.waitForFunction(() => parseFloat(getComputedStyle(document.querySelector('.explore-entry')).getPropertyValue('--light-x')) < 25);
    await still();
    assert.equal(await plate(), 'paused');
    assert.equal(await stream.evaluate(n => getComputedStyle(n).animationPlayState), 'paused');
    const cards = page.locator('.explore-entry');
    const grid = () => cards.evaluateAll(entries => entries.map(a => {
      const {top, bottom, left, right} = a.getBoundingClientRect();
      return {chapter: a.pathname.split('/').at(-2), top, bottom, left, right};
    }));
    const desktop = await grid();
    assert.deepEqual(desktop.map(card => card.chapter), [
      'start', 'verify', 'trace', 'diagrams', 'assurance-cases', 'edit-from-browser', 'deployment', 'model', 'site', 'deployment-audit',
    ]);
    const [cases, editor, deployment, model, site, audit] = desktop.slice(4);
    assert.ok(editor.top >= cases.bottom && deployment.top === editor.top && editor.right <= deployment.left);
    assert.ok(model.top >= Math.max(editor.bottom, deployment.bottom));
    assert.ok(site.top >= model.bottom && site.top === audit.top && site.right <= audit.left);
    await page.setViewportSize({width:390,height:844});
    const mobile = await grid();
    for (const [i, card] of mobile.entries()) {
      assert.equal(card.chapter, desktop[i].chapter);
      assert.equal(card.left, mobile[0].left);
      if (i) assert.ok(card.top >= mobile[i-1].bottom);
    }
    assert.deepEqual(await page.evaluate(() => window.changedTargets), []);
  } finally { await page.close(); }
}
