// SPDX-License-Identifier: Apache-2.0
// Byte-bound browser orchestration only. Every validation, edit, projection and snapshot executes Rust.
import { assert, canonical, decodeFrame, decodeResult, digest, packCall, strictMetadata, bytesView } from './bundle.mjs';
const encoder = new TextEncoder(), decoder = new TextDecoder('utf-8', { fatal: true });
const encode = value => encoder.encode(JSON.stringify(value));
const same = (a,b) => canonical(a) === canonical(b);
const opcodes = {validate:1,reduce:2,project:3,snapshot:4,classify_change:5};
async function responseBytes(response,maximum,expected=null){
  const raw=response.headers.get('content-length'),length=Number(raw);
  assert(response.ok&&raw!==null&&Number.isSafeInteger(length)&&length>=0&&length<=maximum&&(expected===null||length===expected),'Packaged response byte bound');
  const reader=response.body.getReader(),bytes=new Uint8Array(length);let offset=0;
  try{while(true){const {done,value}=await reader.read();if(done)break;assert(value.length<=bytes.length-offset,'Packaged response overrun');bytes.set(value,offset);offset+=value.length;}}finally{await reader.cancel().catch(()=>{});}
  assert(offset===length,'Packaged response truncated');return bytes;
}
async function readBound(base, reference, maximum = 64 * 1048576) {
  assert(reference && typeof reference.path === 'string' && /^[A-Za-z0-9_./-]+$/.test(reference.path) && !reference.path.startsWith('/') && !reference.path.split('/').some(p => !p || p === '..' || p === '.'), 'Invalid packaged resource path');
  assert(Number.isSafeInteger(reference.bytes) && reference.bytes >= 0 && reference.bytes <= maximum && /^[a-f0-9]{64}$/.test(reference.sha256), 'Invalid packaged resource binding');
  const url = new URL(reference.path, base); assert(url.origin === location.origin, 'Model resources must be same-origin');
  const response = await fetch(url, {credentials:'omit',redirect:'error',cache:'no-store',signal:AbortSignal.timeout(10000)});
  const bytes=await responseBytes(response,maximum,reference.bytes);
  assert(await digest(bytes)===reference.sha256, `Packaged resource identity mismatch: ${reference.path}`);return bytes;
}
export class LocalStudioModel {
  #worker; #identity; #template; #resources; #declarations; #stateBytes; #snapshotBytes=null; #projection;
  #initial; #busy=false; #closed=false; #manifest; #contextResources=null; #contextBytes=null;
  get state(){return JSON.parse(decoder.decode(this.#stateBytes));}
  get projection(){return structuredClone(this.#projection);}
  get snapshots(){return this.#snapshotBytes ? JSON.parse(decoder.decode(this.#snapshotBytes)) : {revision:0,snapshots:[]};}
  get identity(){return structuredClone(this.#identity);}
  get manifest(){return structuredClone(this.#manifest);}
  static async open(locator,{packageFormat,modelId}){
    assert(typeof packageFormat==='string'&&packageFormat.length>0&&typeof modelId==='string'&&modelId.length>0,'Explicit package format and model ID are required');
    const url=new URL(locator,location.href);assert(url.origin===location.origin,'Studio package must be same-origin');
    const response=await fetch(url,{credentials:'omit',redirect:'error',cache:'no-store',signal:AbortSignal.timeout(10000)});
    assert(response.ok,'Build the Studio package before opening its application');
    const manifestBytes=await responseBytes(response,1048576);assert(manifestBytes.length>0,'Studio manifest byte bound');
    const manifest=strictMetadata(manifestBytes);assert(manifest.format===packageFormat,'Unexpected Studio package format');
    const selected=manifest.model, identityBytes=await readBound(url,selected.identity,1048576), identity=strictMetadata(identityBytes), observations=new Map();
    assert(identity.model?.id===modelId,'Unexpected Studio model ID');
    let total=identityBytes.length;
    for(const item of selected.observations){assert(!observations.has(item.field),'Duplicate model observation');const bytes=await readBound(url,item,64*1048576-total);total+=bytes.length;observations.set(item.field,{binding:identity[item.field],bytes});}
    const callBytes=await readBound(url,selected.initial_call,8388608), nativeBytes=await readBound(url,selected.initial_result,8388608), frame=decodeFrame(callBytes), template=frame.metadata;
    assert(same(template.model,identity)&&template.operation==='project'&&template.command===null&&template.prior_snapshot===null,'Initial native call binding');
    const identityArtifact={id:'studio-model-identity',role:'model-identity',media_type:'application/json',profile:template.resources.resources.find(r=>r.logical_id==='common-schema').artifact.profile,bytes:identityBytes.length,sha256:selected.identity.sha256,display_name:null};
    const workerURL=new URL('crates/regen-dev/browser/model-worker.mjs',url);
    const {ModelWorker}=await import(workerURL.href);
    const worker=await ModelWorker.openObserved(identityBytes,identityArtifact,observations,{workerURL,hostURL:new URL('./model-host.mjs',import.meta.url)});
    const model=new LocalStudioModel();model.#worker=worker;model.#identity=identity;model.#template=template;model.#resources=frame.artifacts;model.#manifest=manifest;
    model.#declarations=template.resources.resources.filter(r=>r.artifact.role==='output-declaration').map(r=>strictMetadata(frame.artifacts.get(r.artifact.id)));
    model.#stateBytes=frame.artifacts.get(template.state.artifact.id).slice();model.#initial=model.#stateBytes.slice();
    try {
      const result=await worker.call(3,callBytes);
      assert(result.status===0 && result.bytes.length===nativeBytes.length && result.bytes.every((v,i)=>v===nativeBytes[i]),'Initial native/WASM projection differs');
      const decoded=await decodeResult(result.bytes,model.#declarations);
      assert(decoded.metadata.disposition==='completed'&&decoded.metadata.projection!==null,'Initial projection rejected');
      model.#projection=JSON.parse(decoder.decode(decoded.artifacts.get(decoded.metadata.projection.artifact.id)));
      return model;
    }catch(error){worker.close();throw error;}
  }
  async #document(id,schema,bytes){return {artifact:{id,role:'model-input',media_type:'application/json',profile:schema,bytes:bytes.length,sha256:await digest(bytes),display_name:null},schema};}
  async #call(operation,stateBytes,snapshotBytes,commandBytes=null,resources=this.#contextResources||this.#template.resources,contextBytes=this.#contextBytes){
    const call={...this.#template,operation,resources,state:await this.#document('studio-state',this.#identity.state_schema,stateBytes),command:commandBytes?await this.#document('studio-command',this.#identity.command_schema,commandBytes):null,prior_snapshot:snapshotBytes?await this.#document('studio-snapshots',this.#identity.snapshot_schema,snapshotBytes):null};
    const originals=new Map([[call.state.artifact.id,stateBytes]]);
    if(call.command)originals.set(call.command.artifact.id,commandBytes);
    if(call.prior_snapshot)originals.set(call.prior_snapshot.artifact.id,snapshotBytes);
    const artifacts=[...originals].map(([id,bytes])=>({id,bytes}));
    for(const resource of call.resources.resources)artifacts.push({id:resource.artifact.id,bytes:resource.logical_id==='diagram-view-context'?contextBytes:this.#resources.get(resource.artifact.id)});
    const result=await this.#worker.call(opcodes[operation],packCall(encode(call),artifacts));
    assert(result.status===0,`Rust model rejected the invocation (status ${result.status}); current study preserved`);
    const decoded=await decodeResult(result.bytes,this.#declarations), metadata=decoded.metadata;
    assert(metadata.disposition==='completed',metadata.diagnostics.map(d=>`${d.code}: ${d.message}`).join('\n')||'Model operation rejected');
    const resolve=document=>{if(document===null)return null;const emitted=decoded.artifacts.get(document.artifact.id);if(emitted)return emitted;
      const original=[call.state,call.command,call.prior_snapshot].find(d=>d&&same(d,document));assert(original,'Unknown original model result binding');return originals.get(document.artifact.id);};
    return {state:resolve(metadata.state),snapshot:resolve(metadata.snapshot),projection:resolve(metadata.projection),metadata};
  }
  async #transaction(operation,command,requestedContext=undefined){
    assert(!this.#busy&&!this.#closed,'Studio model is busy or closed');this.#busy=true;
    try{
      const context=requestedContext===undefined
        ?{resources:this.#contextResources||this.#template.resources,bytes:this.#contextBytes}
        :await this.#previewResources(requestedContext);
      const {resources,bytes:contextBytes}=context;
      const reduced=await this.#call(operation,this.#stateBytes,this.#snapshotBytes,encode(command),resources,contextBytes);
      const projected=await this.#call('project',reduced.state,reduced.snapshot,null,resources,contextBytes);
      // Commit this local presentation only after the complete Rust projection succeeds.
      this.#stateBytes=reduced.state;this.#snapshotBytes=reduced.snapshot;this.#projection=JSON.parse(decoder.decode(projected.projection));
      if(requestedContext!==undefined){this.#contextResources=resources;this.#contextBytes=contextBytes;}
      return {state:this.state,projection:this.projection,snapshots:this.snapshots,changed:reduced.metadata.semantic_changed,invalidated:reduced.metadata.invalidated_snapshots};
    }finally{this.#busy=false;}
  }
  apply(command){return this.#transaction('reduce',command);}
  replaceBook(book_json,context=null){
    assert(this.#identity.model.id==='regen.diagram-palette-studio','This model does not advertise diagram authoring');
    return this.#transaction('reduce',{kind:'replace_book',book_json},book_json===this.state.book_json?undefined:context);
  }
  capture(id,context){return this.#transaction('snapshot',{kind:'capture',id,context});}
  select(id){return this.#transaction('snapshot',{kind:'select',id});}
  async importState(bytes){
    bytesView(bytes,1048576);assert(!this.#busy&&!this.#closed,'Studio model is busy or closed');const original=bytes.slice();this.#busy=true;
    try{await this.#call('validate',original,null,null,this.#template.resources,null);const projected=await this.#call('project',original,null,null,this.#template.resources,null);this.#stateBytes=original;this.#snapshotBytes=null;this.#projection=JSON.parse(decoder.decode(projected.projection));this.#contextResources=null;this.#contextBytes=null;return {state:this.state,projection:this.projection,snapshots:this.snapshots};}finally{this.#busy=false;}
  }
  reset(){return this.importState(this.#initial);}
  exportState(){assert(!this.#closed,'Studio model closed');return this.#stateBytes.slice();}
  async #previewResources(context){
    const resources=structuredClone(this.#template.resources);
    const schema=resources.resources.find(r=>r.logical_id==='diagram-view-context-schema');
    assert(schema?.kind==='schema'&&schema.base===null&&schema.artifact.profile.id==='urn:regen:diagram:view-context:1'&&schema.artifact.profile.sha256===schema.artifact.sha256,'Exact preview context schema required');
    resources.resources=resources.resources.filter(r=>r.logical_id!=='diagram-view-context');
    const bytes=context===null?null:encode(context);
    if(bytes!==null){
      bytesView(bytes,4096);
      const document=await this.#document('studio-view-context',schema.artifact.profile,bytes);
      resources.resources.push({logical_id:'diagram-view-context',artifact:document.artifact,kind:'data',base:null});
    }
    resources.closure_sha256=await digest(encoder.encode('regen.resources/1\n'+canonical({format:resources.format,resolution:resources.resolution,resources:resources.resources})+'\n'));
    return {resources,bytes};
  }
  async projectContext(context){
    assert(!this.#busy&&!this.#closed,'Studio model is busy or closed');
    assert(this.#identity.model.id==='regen.diagram-palette-studio','This model does not advertise preview context');
    this.#busy=true;
    try{
      const {resources,bytes}=await this.#previewResources(context);
      const projected=await this.#call('project',this.#stateBytes,this.#snapshotBytes,null,resources,bytes);
      assert(projected.metadata.semantic_changed===false&&projected.state.length===this.#stateBytes.length&&projected.state.every((v,i)=>v===this.#stateBytes[i]),'Preview context changed authored state');
      const projection=JSON.parse(decoder.decode(projected.projection));
      this.#projection=projection;this.#contextResources=resources;this.#contextBytes=bytes;
      return this.projection;
    }finally{this.#busy=false;}
  }
  close(){this.#closed=true;this.#worker.close();}
}
