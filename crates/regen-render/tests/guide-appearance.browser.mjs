// SPDX-License-Identifier: Apache-2.0
// Run against an assembled guide, with a fresh browser context for each device.
import assert from 'node:assert/strict';

export async function guideAppearance(browser, guide) {
  const url = new URL('guide/verify/index.html', guide).href;
  const sample = async () => {
    await document.querySelector('.brand-lockup img').decode();
    const root = document.documentElement;
    const css = selector => getComputedStyle(document.querySelector(selector));
    return {
      theme: root.dataset.theme, scheme: getComputedStyle(root).colorScheme,
      paper: css('html').backgroundColor, ink: css('html').color,
      logo: document.querySelector('.brand-lockup img').currentSrc.split('/').pop(),
      mark: css('.corporate-mark img').content,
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
      if (baseline) assert.deepEqual(dark, baseline); else baseline = dark;
      const panel = page.locator('[data-reading-options]');
      const select = panel.getByRole('combobox', {name:'Appearance'});
      await panel.locator('summary').first().click();
      assert.deepEqual(await select.locator('option').allTextContents(), ['Dark','Light']);
      await select.selectOption({label:'Light'});
      const light = await page.evaluate(sample);
      assert.equal(light.theme,'light'); assert.equal(light.scheme,'light');
      assert.match(light.mark,/r1-paper\.svg/); assert.match(light.logo,/-light\.svg$/);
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
