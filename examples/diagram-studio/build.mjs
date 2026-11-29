#!/usr/bin/env node
// SPDX-License-Identifier: Apache-2.0
// Exact selected local assets and prepared native/WASM observations; never builds or discovers a backend.
import { mkdir, writeFile } from 'node:fs/promises';
import { resolve, dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { readSelected, sha256 } from '../logo-studio/brand-pack.mjs';
import { assert, canonical, decodeFrame, strictMetadata, strictPayload } from '../../crates/regen-state/browser/bundle.mjs';
const here=dirname(fileURLToPath(import.meta.url)),root=resolve(here,'../..');
const args=process.argv.slice(2),options=new Map();
for(let i=0;i<args.length;i+=2){
  if(!['--model-bundle','--output','--documentation-href'].includes(args[i])||!args[i+1]||options.has(args[i]))throw new Error('Usage: node examples/diagram-studio/build.mjs --model-bundle PREPARED_MODEL --output NEW_DIRECTORY [--documentation-href RELATIVE_GUIDE_PATH]');
  options.set(args[i],args[i]==='--documentation-href'?args[i+1]:resolve(args[i+1]));
}
assert(options.has('--model-bundle')&&options.has('--output'),'Explicit prepared model bundle and new output directory are required');
const output=options.get('--output'),modelRoot=options.get('--model-bundle'),documentationHref=options.get('--documentation-href');
assert(documentationHref===undefined||/^(?:\.\.\/)*(?:[A-Za-z0-9_-]+\/)+$/.test(documentationHref),'Documentation link must be a relative directory path without query, fragment or encoded components');
const identityBytes=await readSelected(modelRoot,'identity.json',1048576),identity=strictMetadata(identityBytes);
assert(identity.model?.id==='regen.diagram-palette-studio'&&identity.abi==='regen.model.linear-memory/1'&&identity.wasm_module,'prepare-diagram-palette output with actual native/WASM artifacts is required');
const preparationBytes=await readSelected(modelRoot,'PREPARATION.json',1048576),preparation=strictMetadata(preparationBytes);
assert(preparation.format==='regen.diagram-palette-model-preparation/1'&&preparation.capacity_profile==='regen.model-capacity.bounded/1'&&preparation.initial_evaluation==='completed','Unexpected palette preparation');
const callBytes=await readSelected(modelRoot,'initial-call.bin',8388608),resultBytes=await readSelected(modelRoot,'initial-result.bin',8388608);
const callFrame=decodeFrame(callBytes),call=callFrame.metadata,resultFrame=decodeFrame(resultBytes),result=resultFrame.metadata;
assert(canonical(call.model)===canonical(identity)&&call.operation==='project'&&call.command===null&&call.prior_snapshot===null,'Prepared initial call binding');
assert(result.disposition==='completed'&&result.projection!==null,'Prepared initial native projection missing');
const verify=(binding,bytes)=>assert(binding&&bytes&&Number.isSafeInteger(binding.bytes)&&binding.bytes>0&&/^[0-9a-f]{64}$/.test(binding.sha256)&&binding.bytes===bytes.length&&binding.sha256===sha256(bytes),'Prepared artifact byte binding');
verify(call.state.artifact,callFrame.artifacts.get(call.state.artifact.id));
verify(result.projection.artifact,resultFrame.artifacts.get(result.projection.artifact.id));
const projection=strictPayload(resultFrame.artifacts.get(result.projection.artifact.id),8388608);
assert(projection.format==='regen.diagram-studio-projection/1'&&projection.configuration.palette!==null&&projection.products.length===3,'Prepared palette projection contract');
assert(projection.configuration.palette.design.kind==='harmony'&&projection.configuration.palette.design.scheme==='triadic'
  &&!projection.controls.schemes.some(choice=>choice.id==='brand'),'Prepare the Studio model bundle with the Triadic palette');
assert(callFrame.artifacts.size===call.resources.resources.length+1,'Exact initial input closure required');
assert(preparation.resources.length===call.resources.resources.length&&preparation.products.length===3,'Complete retained preparation closure required');
for(const resource of call.resources.resources)verify(resource.artifact,callFrame.artifacts.get(resource.artifact.id));
assert(resultFrame.artifacts.size===1,'Only the exact native projection is emitted');
const productById=new Map(projection.products.map(product=>[product.id,product]));
for(const [id,media,body] of [['diagram-palette-config','application/json',projection.export_json],['diagram-palette-preview','text/html',projection.preview_html],['diagram-palette-viewport','image/svg+xml',projection.preview_svg]]){
  const product=productById.get(id);assert(product?.media_type===media,'Native palette product ID/media binding');verify(product,Buffer.from(body,'utf8'));
}
assert(preparation.gallery?.path==='GALLERY.json','Prepared native gallery required');
const galleryBytes=await readSelected(modelRoot,'GALLERY.json',1048576);verify(preparation.gallery,galleryBytes);
const gallery=strictMetadata(galleryBytes);
assert(gallery.format==='regen.diagram-studio-gallery/1'&&gallery.capacity_profile===preparation.capacity_profile&&canonical(gallery.model)===canonical(identity),'Gallery native model provenance');
assert(gallery.configuration?.path==='gallery-config.json','Exact gallery configuration path');
const galleryConfig=await readSelected(modelRoot,'gallery-config.json',1048576);verify(gallery.configuration,galleryConfig);
assert(galleryConfig.equals(Buffer.from(projection.export_json,'utf8'))&&canonical(strictMetadata(galleryConfig))===canonical(projection.configuration),'Gallery must use exact initial native Studio configuration');
assert(Array.isArray(gallery.samples)&&gallery.samples.length===15,'Complete finite native gallery required');
await mkdir(output);await mkdir(join(output,'model'));
const files=[];
const safe=path=>typeof path==='string'&&/^[A-Za-z0-9_./-]+$/.test(path)&&!path.startsWith('/')&&!path.split('/').some(part=>!part||part==='.'||part==='..');
async function emit(target,bytes,source){assert(safe(target)&&!files.some(file=>file.path===target),'Unique portable packaged path required');await mkdir(dirname(join(output,target)),{recursive:true});await writeFile(join(output,target),bytes,{flag:'wx'});const record={path:target,bytes:bytes.length,sha256:sha256(bytes)};files.push({...record,source});return record;}
async function copy(sourceRoot,source,target,maximum=4*1048576){assert(safe(source),'Exact portable source path required');return emit(target,await readSelected(sourceRoot,source,maximum),source);}
function diagramSources(bytes){
  const header=Buffer.from('regen.example.model-source-closure/1\n');let offset=header.length;
  assert(bytes.subarray(0,offset).equals(header),'Native source closure format');
  const take=count=>{assert(Number.isSafeInteger(count)&&count>=0&&offset+count<=bytes.length,'Native source closure bounds');const part=bytes.subarray(offset,offset+count);offset+=count;return part;};
  const count=take(4).readUInt32LE();assert(count<=4096,'Finite native source closure');
  const selected=new Map(),names=new Set(),utf8=new TextDecoder('utf-8',{fatal:true});
  for(let index=0;index<count;index++){
    const length=take(4).readUInt32LE();assert(length>0&&length<=1024,'Finite closure source name');
    const name=utf8.decode(take(length));assert(safe(name)&&!names.has(name),'Unique native source closure path');names.add(name);
    const size=take(8).readBigUInt64LE();assert(size<=BigInt(bytes.length),'Finite closure source body');
    const body=take(Number(size));
    if(/^examples\/diagrams\/(?:[a-z-]+\/)?[a-z-]+\.json$/.test(name))selected.set(name,{bytes:body.length,sha256:sha256(body)});
  }
  assert(offset===bytes.length&&selected.size===15,'Complete exact native diagram source closure');return selected;
}
const observations=[];let total=identityBytes.length,selectedSources;
for(const [field,name] of [['model','model.json'],['state_schema','state.schema.json'],['command_schema','command.schema.json'],['projection_schema','projection.schema.json'],['snapshot_schema','snapshot.schema.json'],['numeric_policy','numeric.json'],['source','source.bundle'],['toolchain','toolchain.txt'],['native_provider','native.bin'],['wasm_module','model.wasm'],['dependency_inventory','Cargo.lock']]){
  const bytes=await readSelected(modelRoot,name,64*1048576-total),record=await emit(`model/${name}`,bytes,name);total+=record.bytes;
  assert(record.sha256===identity[field]?.sha256&&(!('bytes' in identity[field])||record.bytes===identity[field].bytes),`Prepared observation mismatch: ${field}`);observations.push({field,...record});
  if(field==='source')selectedSources=diagramSources(bytes);
}
const identityRef=await emit('model/identity.json',identityBytes,'identity.json'),initialCall=await emit('model/initial-call.bin',callBytes,'initial-call.bin'),initialResult=await emit('model/initial-result.bin',resultBytes,'initial-result.bin');
for(const [name,expected] of [['initial-state.json',callFrame.artifacts.get(call.state.artifact.id)],['initial-projection.json',resultFrame.artifacts.get(result.projection.artifact.id)]]){
  const bytes=await readSelected(modelRoot,name,8388608);assert(bytes.equals(Buffer.from(expected)),`Retained native ${name} differs`);await emit(`model/${name}`,bytes,name);
}
await emit('model/PREPARATION.json',preparationBytes,'PREPARATION.json');
await emit('model/GALLERY.json',galleryBytes,'GALLERY.json');
await emit('model/gallery-config.json',galleryConfig,'gallery-config.json');
for(const name of ['common.schema.json','capacity-profile.json','resources.json'])await copy(modelRoot,name,`model/${name}`,1048576);
const seenResources=new Set();
for(const retained of preparation.resources){
  const resource=call.resources.resources.find(resource=>canonical(resource)===canonical(retained.resource));
  assert(resource&&!seenResources.has(resource.logical_id)&&safe(retained.path)&&/^resources\/[0-9]{3}\.bin$/.test(retained.path),'Exact retained resource selection');seenResources.add(resource.logical_id);
  const bytes=await readSelected(modelRoot,retained.path,8388608);verify(resource.artifact,bytes);await emit(`model/${retained.path}`,bytes,retained.path);
}
const seenProducts=new Set();
for(const retained of preparation.products){
  const product=productById.get(retained.artifact.id);assert(product&&canonical(product)===canonical(retained.artifact)&&!seenProducts.has(product.id)&&retained.path===`products/${product.id}.bin`,'Exact retained product selection');seenProducts.add(product.id);
  const bytes=await readSelected(modelRoot,retained.path,8388608);verify(product,bytes);await emit(`model/${retained.path}`,bytes,retained.path);
}
await emit('model/initial-preview.html',Buffer.from(projection.preview_html,'utf8'),'native initial preview product');
await emit('model/initial-viewport.svg',Buffer.from(projection.preview_svg,'utf8'),'native initial viewport image product');
await emit('model/initial-palette.json',Buffer.from(projection.export_json,'utf8'),'native initial configuration product');
const samples=[],cards=[],seenSamples=new Set(),seenSources=new Set();
const escape=value=>value.replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;').replaceAll('"','&quot;').replaceAll("'",'&#39;');
for(const sample of gallery.samples){
  assert(typeof sample.id==='string'&&/^[a-z][a-z0-9-]{0,63}$/.test(sample.id)&&!seenSamples.has(sample.id),'Unique finite native sample ID');seenSamples.add(sample.id);
  assert(typeof sample.source==='string'&&selectedSources.has(sample.source)&&!seenSources.has(sample.source),'Exact native sample source selection');seenSources.add(sample.source);
  const path=sample.source.replace('examples/diagrams/','examples/');
  assert(sample.artifact?.path===path&&sample.source.endsWith(`/${sample.id}.json`),'Exact retained sample path');
  const bytes=await readSelected(modelRoot,path,262144);verify(sample.artifact,bytes);verify(selectedSources.get(sample.source),bytes);
  const current=await readSelected(root,sample.source,262144);assert(current.equals(bytes),'Current example source differs from native gallery preparation');
  const book=strictPayload(bytes,262144),views=book.views;
  assert(book.format==='regen.diagram/1'&&typeof book.title==='string'&&book.title.length>0&&book.title.length<=256&&typeof book.description==='string'&&book.description.length<=4096,'Finite native sample metadata');
  assert(Array.isArray(views)&&views.length>=1&&views.length<=32&&new Set(views.map(view=>view.id)).size===views.length,'Finite native sample views');
  const rootView=views.find(view=>view.id===book.root);
  assert(rootView&&sample.root===book.root&&sample.kind===rootView.layout?.kind&&typeof sample.kind==='string'&&/^[a-z][a-z_]{0,63}$/.test(sample.kind)&&Number.isSafeInteger(sample.view_count)&&sample.view_count===views.length,'Native root layout and view-count binding');
  assert(typeof sample.type_label==='string'&&sample.type_label.length>0&&sample.type_label.length<=96&&sample.label===`${sample.type_label}: ${book.title}`&&sample.description===book.description,'Exact native card metadata');
  assert(sample.previews&&Object.keys(sample.previews).sort().join(',')==='dark,light','Both native preview appearances required');
  const previews={};
  for(const appearance of ['light','dark']){
    const preview=sample.previews[appearance],target=`previews/${sample.id}-${appearance}.svg`;
    assert(preview?.path===target&&preview.media_type==='image/svg+xml'&&canonical(preview.context)===canonical({format:'regen.diagram-view/1',view:book.root,selection:null,appearance}),'Native thumbnail product/context binding');
    const image=await readSelected(modelRoot,target,8388608);verify(preview,image);
    assert(image.subarray(0,256).toString('utf8').includes('<svg')&&image.length>256,'Actual native SVG thumbnail required');
    previews[appearance]=await emit(target,image,`GALLERY.json ${sample.id} ${appearance} native product`);
  }
  const record=await emit(path,bytes,sample.source);
  samples.push({id:sample.id,label:sample.label,description:sample.description,kind:sample.kind,view_count:sample.view_count,...record,previews});
  const id=escape(sample.id),type=escape(sample.type_label),label=escape(sample.label);
  cards.push(`<article class="diagram-card" data-sample-card="${id}"><picture><source media="all" srcset="${previews.dark.path}"><img src="${previews.light.path}" alt="${type} diagram preview" loading="lazy" width="640" height="400"></picture><h3>${label}</h3><p>${escape(sample.description)}</p><p>${sample.view_count} ${sample.view_count===1?'view':'views'}</p><button type="button" data-open-sample="${id}" disabled>Open ${label}</button><a href="${path}" download>Source JSON</a></article>`);
}
assert(seenSources.size===selectedSources.size,'Every native-selected example must have both thumbnail products');
const html=(await readSelected(here,'web/index.html',1048576)).toString('utf8');
assert(html.split('<!-- diagram-gallery -->').length===2,'Exactly one static diagram gallery marker required');
let assembled=html.replace('<!-- diagram-gallery -->',()=>cards.join('\n'));
assembled=assembled.replace('<!-- preview-description -->',()=>escape(samples.find(sample=>sample.id==='architecture').description));
if(documentationHref!==undefined)assembled=assembled.replace('<!-- documentation-link -->',`<a class="guide-link" href="${documentationHref}">Back to diagram guide</a>`);
await emit('index.html',Buffer.from(assembled),'web/index.html with exact native gallery cards');
for(const name of ['main.mjs','style.css'])await copy(here,`web/${name}`,name);
for(const [source,target] of [
  ['crates/regen-state/browser/local-studio.mjs','local-studio.mjs'],['crates/regen-state/browser/bundle.mjs','bundle.mjs'],
  ['crates/regen-state/browser/model-host.mjs','model-host.mjs'],['crates/regen-state/browser/bundle.mjs','crates/regen-state/browser/bundle.mjs'],
  ...['model-worker.mjs','preview.mjs'].map(name=>[`crates/regen-dev/browser/${name}`,`crates/regen-dev/browser/${name}`]),
  ['crates/regen-dev/browser/color-controls.mjs','color-controls.mjs'],
  ['crates/regen-render/src/viewport/component.css','regen-viewport.css'],
  ['crates/regen-render/src/viewport/component.js','regen-viewport.js'],
  ...['brand-tokens.css','type-set.css'].map(name=>[`examples/documentation/newbrand/${name}`,name]),
  ...['space-grotesk-variable.woff2','exo-2-variable.woff2','exo-2-italic-variable.woff2','space-grotesk-OFL.txt','exo-2-OFL.txt'].map(name=>[`crates/regen-render/src/fonts/${name}`,`fonts/${name}`]),
  ['examples/documentation/newbrand/r1.svg','brand-mark.svg'],['examples/documentation/newbrand/NOTICE.txt','NOTICE.txt'],['LICENSE','LICENSE.txt'],
])await copy(root,source,target);
const manifest={format:'regen.diagram-studio-package/1',model:{identity:identityRef,observations,initial_call:initialCall,initial_result:initialResult},samples,files,authority:'local page-memory diagram and palette authoring and explicit import/download; not native-store, execution or publication permission',source:'exact selected Rust/WASM observations, UI, transport and local licensed assets; no implicit build, discovery or fetch'};
await emit('studio-manifest.json',Buffer.from(JSON.stringify(manifest,null,2)+'\n'),'assembled package manifest');
const inventory={format:'regen.diagram-studio-inventory/1',entrypoints:{studio:'index.html'},files:Object.fromEntries(files.map(({path,bytes,sha256})=>[path,{bytes,sha256}]))};
await writeFile(join(output,'inventory.json'),JSON.stringify(inventory,null,2)+'\n',{flag:'wx'});
console.log(JSON.stringify({output,model_identity_sha256:identityRef.sha256,observed_bytes:total,status:'assembled_unsigned'},null,2));
