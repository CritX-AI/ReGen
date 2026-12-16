// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';

export async function codeCopy(page, model) {
  const open = async url => {
    await page.goto(url.href);
    await page.evaluate(async () => {
      await document.fonts.ready;
      Object.defineProperty(navigator, 'clipboard', {configurable:true, value:{writeText: value => document.body.dataset.copied = value}});
    });
  };
  // Use the last glyph on the source line: on a phone it can be several rows below the first.
  const clickLine = (block, line) => block.evaluate((pre, line) => {
    const code = pre.querySelector('code'), lines = code.textContent.split('\n');
    let offset = lines.slice(0,line + 1).join('\n').length - 1;
    const walker = document.createTreeWalker(code, NodeFilter.SHOW_TEXT);
    for (let n = walker.nextNode(); n; n = walker.nextNode()) {
      if (offset >= n.length) { offset -= n.length; continue; }
      const r = document.createRange(); r.setStart(n,offset); r.setEnd(n,offset + 1);
      const box = r.getBoundingClientRect();
      pre.dispatchEvent(new MouseEvent('click', {bubbles:true,clientY:box.y + box.height/2}));
      return;
    }
    throw Error('No glyph on source line');
  },line);
  const geometry = block => block.evaluate(pre => {
    const r = pre.getBoundingClientRect(), b = pre.querySelector('button').getBoundingClientRect();
    return [b.x-r.x,b.y-r.y,b.width,b.height,r.height];
  });
  // The block's own position and size in the document: copying must not move or resize it, even with its button.
  const placement = block => block.evaluate(pre => {
    const r = pre.getBoundingClientRect();
    return [r.x+scrollX,r.y+scrollY,r.width,r.height];
  });
  const check = async (block, label, expected, box) => {
    const button = block.locator('button');
    assert.equal(await button.getAttribute('aria-label'),null);
    assert.equal(await button.evaluate(b => b.textContent),label);
    assert.deepEqual(await geometry(block),box);
    const before = await placement(block);
    await button.evaluate((b, label) => {
      window.copyFeedback = [];
      const observer = new MutationObserver(() => {
        const text = b.textContent;
        if (text !== 'Copied' && !(window.copyFeedback.length && text === label)) return;
        const r = b.closest('pre').getBoundingClientRect(), box = b.getBoundingClientRect();
        window.copyFeedback.push([text, [box.x-r.x,box.y-r.y,box.width,box.height,r.height], [r.x+scrollX,r.y+scrollY,r.width,r.height]]);
        if (text === label) observer.disconnect();
      });
      observer.observe(b,{childList:true,subtree:true,characterData:true});
    },label);
    await button.press('Enter');
    assert.equal(await page.evaluate(() => document.body.dataset.copied),expected);
    await page.waitForFunction(() => window.copyFeedback.length >= 2, null, {timeout:30000});
    assert.deepEqual(await page.evaluate(() => window.copyFeedback), [['Copied',box,before],[label,box,before]]);
  };
  await open(model);
  const commandBlock = async prefix => {
    const id = await page.evaluate(prefix => [...document.querySelectorAll('pre[data-code-tools]')]
      .find(pre => pre.querySelector('code').textContent.startsWith(prefix))?.id, prefix);
    assert.ok(id, `Missing copyable example starting with "${prefix}"`);
    return page.locator('#'+id);
  };
  const block = await commandBlock('regen measure --from rst-needs --to reqif');
  assert.equal(await block.locator('button').getAttribute('aria-keyshortcuts'),'ArrowUp ArrowDown Escape');
  const lines = await block.evaluate(pre => pre.querySelector('code').textContent.trimEnd().split('\n'));
  const count = lines.findIndex(line => !line.endsWith('\\')) + 1;
  assert.ok(count > 1 && count < lines.length);
  const command = lines.slice(0,count).join('\n'), whole = lines.join('\n'), box = await geometry(block);
  for (let i=0; i<count; i++) {
    await clickLine(block,i);
    assert.ok(await block.evaluate((pre,count) => {
      const code=pre.querySelector('code'), walker=document.createTreeWalker(code,NodeFilter.SHOW_TEXT);
      let offset=0; const end=code.textContent.split('\n').slice(0,count).join('\n').length;
      const top=pre.getBoundingClientRect().top+pre.clientTop+parseFloat(pre.style.getPropertyValue('--mark-top'));
      const bottom=top+parseFloat(pre.style.getPropertyValue('--mark-size'));
      for(let n=walker.nextNode();n;n=walker.nextNode()) {
        if(offset >= end) break;
        const r=document.createRange(); r.setStart(n,0); r.setEnd(n,Math.min(n.length,end-offset));
        if([...r.getClientRects()].some(b=>b.height && (b.top < top-1 || b.bottom > bottom+1)))return false;
        offset+=n.length;
      }
      return Number.isFinite(bottom);
    },count),'mark must cover every row of the command');
    await check(block,'Copy command',command,box);
    if (i === 0) await page.keyboard.press('Escape');
    else await clickLine(block,i);
    await check(block,'Copy',whole,box);
  }
  await clickLine(block,0);
  await clickLine(block,count-1);
  await check(block,'Copy command',command,box);
  await clickLine(block,count);
  await check(block,'Copy line',lines[count],box);
  // A native disclosure outside the block both opens and clears the command.
  const outside=page.locator('[data-reading-options] > summary');
  await outside.press('Enter');
  assert.ok(await outside.evaluate(s=>s.parentElement.open));
  await check(block,'Copy',whole,box);
  const heredoc = await commandBlock('cat > chain.json <<');
  const body=await heredoc.evaluate(pre=>pre.querySelector('code').textContent.split('\nEOF\n')[0]+'\nEOF');
  await clickLine(heredoc,2);
  await check(heredoc,'Copy command',body,await geometry(heredoc));
  await open(new URL('copy.html',model));
  for (const [id,line,label,expected] of [
    ['ps',1,'Copy command','Get-ChildItem `\n  -Path .'],
    ['batch',0,'Copy command','echo one ^\n  two'],
    ['batch',2,'Copy line','echo three^^'],
    ['plain',0,'Copy line','First line \\'],
    ['prompt',1,'Copy command','echo first \\\n  second'],
    ['prompt',4,'Copy line','echo last'],
  ]) {
    const pre=page.locator('#'+id), initial=await geometry(pre);
    await clickLine(pre,line);
    await check(pre,label,expected,initial);
  }
  const prompt=page.locator('#prompt');
  await page.keyboard.press('Escape');
  await check(prompt,'Copy','echo first \\\n  second\necho last',await geometry(prompt));
  await prompt.locator('button').press('ArrowDown');
  await check(prompt,'Copy command','echo first \\\n  second',await geometry(prompt));
}
