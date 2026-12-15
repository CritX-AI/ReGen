// SPDX-License-Identifier: Apache-2.0
// Exercise the installed modules, including the dedicated worker, in a fresh browser profile.
import { createServer } from 'node:http';
import { once } from 'node:events';
import { spawn } from 'node:child_process';
import { join } from 'node:path';
import { readFile, readdir } from 'node:fs/promises';
import assert from 'node:assert/strict';
const root = process.argv[2];
const model = 'kit/models/counter';
const files = await readdir(join(root, model));
assert.equal(files.length, 9);
assert(!files.some(name => ['source.bundle', 'native.bin', 'Cargo.lock', 'toolchain.txt'].includes(name)));
const page = `<!doctype html><title>Channel sum</title>
<main><span data-regen-text="/sum" data-regen-attr-title="/title">Static</span>
<input data-regen-value="/difference"><output data-regen-status></output>
<form data-regen-command="set"><input name="channel" type="number" value="0"><input name="value" type="number" value="6"></form>
<button data-regen-reset>Reset</button></main>
<script type="module">
try {
  const {enhance} = await import('./regen-state/browser/component.mjs');
  const main=document.querySelector('main'), form=document.querySelector('form'), status=document.querySelector('output');
  main.dataset.regenState='${model}/descriptor.json';
  const client=await enhance(main);
  function expect(sum,diff) {
    if (main.querySelector('span').textContent!==sum || main.querySelector('input').value!==diff || main.querySelector('span').title!=='Study') throw Error(main.outerHTML);
  }
  function act(fn) {return new Promise(resolve=>{const observer=new MutationObserver(()=>{observer.disconnect();resolve()});observer.observe(status,{childList:true});fn();});}
  expect('3','1'); await act(()=>form.requestSubmit()); expect('7','5');
  form.elements.value.value='1000000001'; await act(()=>form.requestSubmit()); expect('7','5');
  if(form.getAttribute('aria-invalid')!=='true')throw Error('Missing invalid state: '+main.outerHTML);
  await act(()=>main.querySelector('button').click()); expect('3','1'); client.close();
  for(const name of ['state','snapshots']) {
    main.dataset.regenState='${model}/bad-'+name+'.json';
    let rejected=false;
    try { (await enhance(main)).close(); } catch(error) { rejected=error.message.includes('digest mismatch'); }
    if(!rejected)throw Error('Accepted changed '+name);
  }
  await fetch('/result',{method:'POST',body:'passed'});
} catch(error){await fetch('/result',{method:'POST',body:String(error)+' '+error.stack});}
</script>`;
const {promise,resolve,reject}=Promise.withResolvers();
const server=createServer(async (req,res)=>{
  const path=req.url.slice(1);
  if(req.method==='POST' && path==='result'){
    let body=''; for await(const chunk of req)body+=chunk;
    res.end();resolve(body);return;
  }
  if(!path){res.setHeader('content-type','text/html');res.end(page);return;}
  if(!/^[a-z0-9_./-]+$/i.test(path)||path.includes('..')){res.writeHead(404).end();return;}
  try {
    if(path.startsWith(model+'/bad-')) {
      const descriptor=JSON.parse(await readFile(join(root,model,'descriptor.json')));
      descriptor.artifacts[path.endsWith('snapshots.json')?'initial_snapshots':'initial_state']={...descriptor.artifacts.initial_state,sha256:'0'.repeat(64)};
      res.end(JSON.stringify(descriptor));return;
    }
    const bytes=await readFile(join(root,path));
    res.setHeader('content-type',path.endsWith('.mjs')?'text/javascript':'application/octet-stream');res.end(bytes);
  }catch{res.writeHead(404).end();}
});
server.listen(0,'127.0.0.1');await once(server,'listening');
const child=spawn('chromium',['--headless','--disable-background-networking','--disable-sync','--no-first-run','--disable-gpu',`--user-data-dir=${process.argv[3]}`,`http://127.0.0.1:${server.address().port}/`],{stdio:'ignore'});
child.on('error',reject);child.on('exit',code=>reject(Error(`Browser exit ${code}`)));
const timeout=setTimeout(()=>reject(Error('Browser did not report a projection')),15000);
try {assert.equal(await promise,'passed');}
finally {clearTimeout(timeout);server.closeAllConnections();server.close();if(child.exitCode===null && child.pid){child.kill();await once(child,'exit');}}
