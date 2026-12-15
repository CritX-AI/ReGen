#!/usr/bin/env node
// SPDX-License-Identifier: Apache-2.0
import { mkdir, writeFile, readFile } from 'node:fs/promises';
import { resolve, dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { assembleBrand, readSelected, sha256 } from './brand-pack.mjs';
const here=dirname(fileURLToPath(import.meta.url)),root=resolve(here,'../..');
const args=process.argv.slice(2), options=new Map();
for(let i=0;i<args.length;i+=2){if(!['--brand-root','--model-bundle','--output'].includes(args[i])||!args[i+1]||options.has(args[i]))throw new Error('Usage: node examples/logo-studio/build.mjs [--brand-root DIR] --model-bundle PREPARED_LOGO_MODEL --output NEW_DIRECTORY');options.set(args[i],resolve(args[i+1]));}
if(!options.has('--model-bundle') || !options.has('--output'))throw new Error('Supply --model-bundle and --output');
const output=options.get('--output'),modelRoot=options.get('--model-bundle');
const identityBytes=await readSelected(modelRoot,'identity.json',1048576),identity=JSON.parse(identityBytes);
if(identity.model?.id!=='regen.logo.cut-aperture'||identity.abi!=='regen.model.linear-memory/1'||!identity.wasm_module)throw new Error('prepare-logo output with actual native/WASM artifacts is required');
await mkdir(output);await mkdir(join(output,'model'));
const files=[];
async function copy(sourceRoot,source,target,maximum=4*1048576){const bytes=await readSelected(sourceRoot,source,maximum);await mkdir(dirname(join(output,target)),{recursive:true});await writeFile(join(output,target),bytes,{flag:'wx'});const record={path:target,bytes:bytes.length,sha256:sha256(bytes)};files.push({...record,source});return record;}
const observations=[];let total=identityBytes.length;
for(const [field,name] of [['model','model.json'],['state_schema','state.schema.json'],['command_schema','command.schema.json'],['projection_schema','projection.schema.json'],['snapshot_schema','snapshot.schema.json'],['numeric_policy','numeric.json'],['wasm_module','model.wasm']]){
  const record=await copy(modelRoot,name,`model/${name}`,64*1048576-total);total+=record.bytes;
  if(record.sha256!==identity[field]?.sha256||('bytes' in identity[field]&&record.bytes!==identity[field].bytes))throw new Error(`Prepared observation mismatch: ${field}`);
  observations.push({field,...record});
}
const identityRef=await copy(modelRoot,'identity.json','model/identity.json',1048576),initialCall=await copy(modelRoot,'initial-call.bin','model/initial-call.bin',8388608),initialResult=await copy(modelRoot,'initial-result.bin','model/initial-result.bin',8388608);
await copy(modelRoot,'initial-state.json','model/initial-state.json',1048576);
for(const name of ['index.html','main.mjs','style.css'])await copy(here,`web/${name}`,name);
for(const [source,target] of [['crates/regen-state/browser/local-studio.mjs','local-studio.mjs'],['crates/regen-state/browser/bundle.mjs','bundle.mjs'],['crates/regen-state/browser/bundle.mjs','crates/regen-state/browser/bundle.mjs'],['crates/regen-state/browser/model-host.mjs','model-host.mjs'],['crates/regen-dev/browser/model-worker.mjs','crates/regen-dev/browser/model-worker.mjs'],['crates/regen-dev/browser/view-tailoring.mjs','view-tailoring.mjs']])await copy(root,source,target);
for (const [skill, references] of [
  ['regen-adapter-engineering', ['executable-adapters', 'handoff', 'implementation', 'measured-loop']],
  ['regen-transformation-verification', ['claim-and-oracle', 'consumers', 'coverage', 'sources', 'upstream', 'use-cases']],
  ['regen-logo-studio', ['model', 'reuse-and-svg']],
]) {
  const local = skill === 'regen-logo-studio';
  const members = ['SKILL.md', 'examples/commands.json', 'examples/calls.json', ...references.map(name => `references/${name}.md`)];
  if (skill === 'regen-adapter-engineering') members.push('examples/worked.md');
  for (const member of members) {
    const path = `skills/${skill}/${member}`;
    await copy(root, local ? `examples/logo-studio/${path}` : path, path);
  }
}
await copy(root,'LICENSE','LICENSE');
for(const name of ['space-grotesk-variable.woff2','exo-2-variable.woff2','space-grotesk-OFL.txt','exo-2-OFL.txt'])
  await copy(root,`crates/regen-render/src/fonts/${name}`,`fonts/${name}`);
const brand=await assembleBrand(options.get('--brand-root'),join(output,'brand'),root);
const manifest={format:'regen.logo-studio-package/1',model:{identity:identityRef,observations,initial_call:initialCall,initial_result:initialResult},files,brand,authority:'local authored study; native/WASM byte comparison, not release qualification or permission',source:'ReGen sources and selected artwork; no implicit build or fetch'};
await writeFile(join(output,'studio-manifest.json'),JSON.stringify(manifest,null,2)+'\n',{flag:'wx'});
console.log(JSON.stringify({output,manifest_sha256:sha256(await readFile(join(output,'studio-manifest.json'))),model_identity_sha256:identityRef.sha256,observed_bytes:total,status:'assembled_unsigned'},null,2));
