// SPDX-License-Identifier: Apache-2.0
import {readFileSync} from 'node:fs';
import assert from 'node:assert/strict';

// Measure the guide itself: several pages use a narrower figure column than the landing page.
export async function guideBars(page, guide, record = () => {}) {
  const pages = JSON.parse(readFileSync(new URL('../../../docs/agents/index/agent-index.json', import.meta.url))).pages;
  const selectors = '.rgv-tools,.rgd-location,.rgd-role-key,.rge-scene-bar,.rgx-bar,.rgx-strip,.rgx-overview-answer,.rgx-crumbs,.rgx-location,.rgx-footer,.rgx-steps-bar,.rgx-key,.rgs-over-bar,.rgs-crumbs ol,.rgs-sheet-bar,.rgs-level-bar,.rgs-legend,.rgs-result,.rgs-switch,.page-tools,.feature-tools,.code-tools';
  const failures = [];
  for (const route of ['index.html', ...pages.map(p => p.route)]) {
    await page.goto(new URL(route, guide).href);
    await page.evaluate(() => document.fonts.ready);
    for (const [width,height] of [[1280,720],[1440,900],[1920,1080],[390,844]]) {
      await page.setViewportSize({width,height});
      const bars = await page.evaluate(async selectors => {
        const rows = [], settle = () => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
        const visible = n => n.clientWidth && n.checkVisibility({visibilityProperty:true});
        const measure = (root, state) => {
          for (const n of root.querySelectorAll(selectors)) {
            if (!visible(n)) continue;
            const box = n.getBoundingClientRect(), style = getComputedStyle(n);
            const bands = [];
            if (style.display.includes('flex') && style.flexDirection.startsWith('row')) {
              for (const child of n.children) {
                const css = getComputedStyle(child);
                if (!visible(child) || ['absolute','fixed'].includes(css.position)) continue;
                const {top,bottom} = child.getBoundingClientRect();
                if (!bands.some(b => b[0] < bottom && b[1] > top)) bands.push([top,bottom]);
              }
            }
            const claim = n.querySelector(':scope > .rgs-result-title');
            const lines = claim ? Math.round(claim.getBoundingClientRect().height / parseFloat(getComputedStyle(claim).lineHeight)) : bands.length;
            rows.push({state, bar:n.className, figure:n.closest('[id]')?.id, box:n.clientWidth, content:n.scrollWidth, boxHeight:box.height, lines});
          }
        };
        // Some pages put a figure in an article disclosure. Leave figure settings closed.
        for (const n of document.querySelectorAll('.rgd-book,.regen-showcase,.rge-exploration')) {
          for (let d=n.closest('details'); d; d=d.parentElement.closest('details')) d.open=true;
        }
        await settle(); measure(document,'column');
        const details = root => {
          for (const button of root.querySelectorAll('button.rgs-result')) {
            if (!visible(button)) continue;
            button.click(); const dialog=root.querySelector('.rgs-over[open],.rgs-sheet[open]');
            if (dialog) { measure(dialog,'step'); dialog.querySelector('.rgs-over-close,.rgs-close').click(); }
          }
        };
        details(document);
        const expand = async control => {
          control.click();
          const full = document.querySelector('[data-rg-full]');
          if (!full) throw new Error('Full-screen control did not open its frame');
          while (full.dataset.rgFull === 'pending') await settle();
          await settle(); measure(full,'full');
          full.querySelector('.rg-full-control').click();
          while (full.hasAttribute('data-rg-full')) await settle();
          await settle();
        };
        for (const b of [...document.querySelectorAll('.rg-full-control')].filter(visible)) await expand(b);
        for (const b of [...document.querySelectorAll('[data-rgx-entry]')].filter(visible)) {
          b.click(); await settle(); const f=b.closest('[data-regen-showcase]').querySelector('.rgx-frame');
          measure(f,'coverage'); const full=f.querySelector('.rg-full-control'); if (full && visible(full)) await expand(full);
          f.querySelector('[data-rgx-close]')?.click();
        }
        return rows;
      },selectors);
      for (const b of bars) {
        const row = {route,width,height,...b}; record(row);
        // The footer contains two independent bars: step filters and the outcome key.
        if (width >= 1280 && (b.content > b.box || (b.lines > 1 && b.bar !== 'rgx-footer'))) failures.push(row);
      }
    }
  }
  assert.deepEqual(failures, [], 'Desktop figure and tool bars fit one line');
}
