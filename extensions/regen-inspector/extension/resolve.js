// SPDX-License-Identifier: Apache-2.0
(function(root,factory){const api=factory();if(typeof module==="object"&&module.exports)module.exports=api;else root.RegenResolve=api;})(globalThis,()=>{
  "use strict";
  const MODIFIERS=["ctrl","alt","shift","meta"];
  const DEFAULTS=Object.freeze({content:"ctrl",template:"alt"});
  function validateSettings(value){return !value||!MODIFIERS.includes(value.content)||!MODIFIERS.includes(value.template)||value.content===value.template?"Choose different source modifiers.":null;}
  function settingsFrom(value){return validateSettings(value)?{...DEFAULTS}:{content:value.content,template:value.template};}
  function modifierAction(event,settings){const held=MODIFIERS.filter(name=>event[name+"Key"]);return held.length!==1?null:held[0]===settings.content?"content":held[0]===settings.template?"template":null;}
  const HISTORY_BYTES=32*1024*1024;
  function path(node){
    const result=[];
    while(node&&node.parentNode){
      if(result.length>=64)throw Error("Native DOM path exceeds limit");
      const parent=node.parentNode;
      result.unshift(Array.prototype.indexOf.call(parent.childNodes,node));
      node=parent;
    }
    return result;
  }
  function target(page,node,mode,attachment="exact",markerChanged=false){
    try{
      const answer=page.select(Uint32Array.from(path(node)),node.localName,mode,attachment,markerChanged);
      return {...JSON.parse(answer),reason:null};
    }catch(error){return {ids:[],reason:error.message};}
  }
  async function bounded(response,limit=wasm_bindgen.byte_limit()){
    if(!response.ok||!response.body)throw Error("Source report unavailable");
    const reader=response.body.getReader(),chunks=[];
    let length=0;
    try{
      for(;;){
        const {done,value}=await reader.read();
        if(done)break;
        length+=value.length;
        if(length>limit)throw Error("Source bytes exceed limit");
        chunks.push(value);
      }
    }finally{await reader.cancel();}
    const bytes=new Uint8Array(length);
    let offset=0;
    for(const chunk of chunks){bytes.set(chunk,offset);offset+=chunk.length;}
    return bytes;
  }
  async function hash(bytes){return Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256",bytes)),b=>b.toString(16).padStart(2,"0")).join("");}
  function shape(document,positions){
    let units=0,remaining=HISTORY_BYTES;
    function field(value){
      remaining-=value.length;
      if(remaining<0)throw Error("Native DOM shape exceeds byte limit");
      return value;
    }
    function visit(node,depth){
      if(depth>64||++units>100000)throw Error("Native DOM shape exceeds limit");
      function children(){
        const result=[];
        for(const child of node.childNodes){
          if(positions&&child.nodeType===1)positions.set(child,result.length);
          result.push(visit(child,depth+1));
        }
        return result;
      }
      switch(node.nodeType){
        case 9:case 11:return ["document",children()];
        case 10:return ["doctype",field(node.name),field(node.publicId),field(node.systemId)];
        case 1:{
          const attributes=[];
          for(const a of node.attributes){
            remaining-=10;
            attributes.push([field(a.namespaceURI||""),field(a.localName),field(a.value)]);
          }
          return ["element",field(node.namespaceURI||""),field(node.localName),attributes,children(),
            node.localName==="template"&&node.namespaceURI==="http://www.w3.org/1999/xhtml"?visit(node.content,depth+1):null];
        }
        case 3:return ["text",field(node.data)];
        case 8:return ["comment",field(node.data)];
        case 7:return ["pi",field(node.target),field(node.data)];
        default:throw Error("Unknown native DOM node kind");
      }
    }
    return visit(document,0);
  }
  async function domHash(document,positions){
    const bytes=new TextEncoder().encode(JSON.stringify(shape(document,positions)));
    if(bytes.length>HISTORY_BYTES)throw Error("Native DOM shape exceeds byte limit");
    return hash(bytes);
  }
  async function marker(document,base=document.URL){
    const walker=document.createTreeWalker(document,128);
    let found=null,node,count=0;
    while((node=walker.nextNode())){
      if(++count>100000)throw Error("Source-generation markers exceed limit");
      if(!node.data.startsWith("regen-source-binding/1 "))continue;
      const value=node.data;
      if(value.length>8300)throw Error("Malformed or ambiguous loaded-generation marker");
      const api=globalThis.browser||globalThis.chrome;
      if(api)await wasm_bindgen({module_or_path:api.runtime.getURL("inspector_bg.wasm")});
      const relative=wasm_bindgen.marker(value,Boolean(found));
      found={report:new URL(relative,base),node,value};
    }
    if(found&&found.report.origin!==new URL(base).origin)throw Error("Source report escapes loaded origin");
    return found;
  }
  function sameHeader(left,right){
    if(left.nodeType!==1||right.nodeType!==1||left.namespaceURI!==right.namespaceURI||left.localName!==right.localName||left.attributes.length!==right.attributes.length)return false;
    for(let index=0;index<left.attributes.length;index++){
      const a=left.attributes[index],b=right.attributes[index];
      if(a.namespaceURI!==b.namespaceURI||a.localName!==b.localName||a.value!==b.value)return false;
    }
    return true;
  }
  function observe(document,Observer=MutationObserver,onChange){
    const dirty=new WeakSet(),replaced=new WeakSet(),changedParents=new WeakSet();
    const attributes=new WeakSet(),textChanges=new WeakSet(),structure=new WeakSet(),copies=new Map(),copyOwners=new WeakMap();
    let loading=document.readyState==="loading",isolated=null,editing=null,total=0,retained=0,overflow=false;
    function exhaust(){overflow=true;observer.disconnect();onChange?.();}
    function moved(node){let depth=0;for(let parent=node;parent;parent=parent.parentNode)if(depth++>64||replaced.has(parent))return true;return false;}
    function external(record){
      if(editing && editing.contains(record.target))return false;
      if(record.target===isolated)return false;if(record.type!=="childList")return true;
      for(const node of record.addedNodes)if(node!==isolated)return true;
      for(const node of record.removedNodes)if(node!==isolated)return true;
      return false;
    }
    function snapshot(copy,added){
      if(!added.length||added.length!==copy.owner.childNodes.length)return false;
      for(let index=0;index<added.length;index++)if(added[index]!==copy.owner.childNodes[index])return false;
      const nodes=[];let leaves=0;
      function visit(node,depth){
        if(depth>64||nodes.length>=1024)return false;
        nodes.push(node);
        if(node.nodeType===3){leaves++;return leaves<=256&&node.data===copy.text;}
        if(node.nodeType!==1||node.namespaceURI!=="http://www.w3.org/1999/xhtml"||node.localName!=="span"||!node.childNodes.length)return false;
        for(const child of node.childNodes)if(!visit(child,depth+1))return false;
        return true;
      }
      for(const root of added)if(!visit(root,0))return false;
      const cost=nodes.length*256;
      if(retained+cost>HISTORY_BYTES){exhaust();return false;}
      retained+=cost;copy.nodes=nodes;copy.roots=Array.from(added);copy.pending=false;
      copyOwners.set(copy.owner,copy.owner);
      for(const node of nodes)if(node.nodeType===1)copyOwners.set(node,copy.owner);
      return leaves>0;
    }
    function capture(record){
      const owner=record.target,existing=copies.get(owner);
      if(existing){
        if(existing.pending&&!record.removedNodes.length&&record.addedNodes.length){if(!snapshot(existing,record.addedNodes))existing.invalid=true;}
        else existing.invalid=true;
        return;
      }
      if(record.removedNodes.length!==1||record.previousSibling!==null||record.nextSibling!==null||owner.nodeType!==1||owner.namespaceURI!=="http://www.w3.org/1999/xhtml"||dirty.has(owner)||moved(owner))return;
      const original=record.removedNodes[0];
      if(original.nodeType!==3||!original.data.trim()||dirty.has(original)||original.data.length>HISTORY_BYTES/2||owner.attributes.length>256)return;
      let cost=original.data.length*2+512;
      for(const attribute of owner.attributes)cost+=(attribute.localName.length+attribute.value.length)*2+64;
      if(retained+cost>HISTORY_BYTES||copies.size>=100000){exhaust();return;}
      retained+=cost;
      const copy={owner,original,text:original.data,path:JSON.stringify(path(owner)),head:owner.cloneNode(false),nodes:[],roots:[],pending:!record.addedNodes.length,invalid:false};
      copies.set(owner,copy);
      if(!copy.pending&&!snapshot(copy,record.addedNodes))copy.invalid=true;
    }
    function records(batch){
      if(overflow)return;
      for(const record of batch){
        if(!external(record))continue;
        total+=1+(record.addedNodes?.length||0)+(record.removedNodes?.length||0);
        if(total>300000){exhaust();return;}
        if(record.type!=="childList"){
          dirty.add(record.target);
          (record.type==="attributes"?attributes:textChanges).add(record.target);
          continue;
        }
        capture(record);if(overflow)return;
        if(record.removedNodes.length)changedParents.add(record.target);
        if(!loading||record.removedNodes.length){dirty.add(record.target);structure.add(record.target);for(const node of record.removedNodes)replaced.add(node);}
        if(!loading||changedParents.has(record.target))for(const node of record.addedNodes)replaced.add(node);
      }
    }
    const observer=new Observer(batch=>{records(batch);onChange?.();});
    observer.observe(document,{subtree:true,childList:true,characterData:true,attributes:true});
    const flush=()=>records(observer.takeRecords());
    const ready=()=>{flush();loading=false;};
    document.addEventListener("DOMContentLoaded",ready,{once:true});
    return {
      // Keep observing the rest of the document while a cloned subtree is
      // editable. Drain both boundaries before changing the exclusion.
      pause(node){flush();editing=node;},
      resume(changed=false){
        flush();
        if(changed && editing){dirty.add(editing);structure.add(editing);}
        editing=null;
      },
      flush,isolate(node){isolated=node;},owner(node){flush();return overflow?null:copyOwners.get(node);},
      continuation(owner,original,clicked){
        flush();const copy=copies.get(owner);
        if(overflow||!copy||copy.invalid||copy.pending||moved(owner)||attributes.has(owner)||textChanges.has(copy.original)||copy.original.data!==copy.text||JSON.stringify(path(owner))!==copy.path||copy.path!==JSON.stringify(path(original))||!sameHeader(owner,copy.head)||!sameHeader(owner,original))return null;
        if(original.childNodes.length!==1||original.childNodes[0].nodeType!==3||original.childNodes[0].data!==copy.text||owner.childNodes.length!==copy.roots.length)return null;
        for(let index=0;index<copy.roots.length;index++)if(owner.childNodes[index]!==copy.roots[index])return null;
        let index=0,leaves=0;
        function check(node,depth){
          if(depth>64||copy.nodes[index++]!==node||textChanges.has(node)||structure.has(node))return false;
          if(node.nodeType===3){leaves++;return node.data===copy.text;}
          if(node.nodeType!==1||node.namespaceURI!=="http://www.w3.org/1999/xhtml"||node.localName!=="span"||!node.childNodes.length)return false;
          for(const child of node.childNodes)if(!check(child,depth+1))return false;
          return true;
        }
        for(const root of copy.roots)if(!check(root,0))return null;
        if(index!==copy.nodes.length||!leaves||(clicked!==owner&&!copy.nodes.includes(clicked)))return null;
        return {basis:"observed-copy",owner,occurrence:clicked};
      },
      tainted(node){
        flush();if(overflow||!node||moved(node))return true;
        if(dirty.has(node))return true;
        const walker=document.createTreeWalker(node,0xffffffff);
        let child,count=0;
        while((child=walker.nextNode()))if(++count>100000||dirty.has(child)||replaced.has(child))return true;
        return false;
      },
      disconnect(){observer.disconnect();document.removeEventListener("DOMContentLoaded",ready);copies.clear();},
    };
  }
  async function load(document,fetcher=fetch){
    const url=new URL(document.URL);
    if(!["http:","https:"].includes(url.protocol)||!["localhost","127.0.0.1","[::1]"].includes(url.hostname))return null;
    // Only the loaded page's native-generated public marker names its report.
    // No directory probing, discovery endpoints, hooks, or private locators.
    const loaded=await marker(document);
    if(!loaded)return null;
    const options={cache:"no-store",redirect:"error",credentials:"omit",mode:"same-origin",referrerPolicy:"no-referrer"};
    const pageBytes=await bounded(await fetcher(url.href,options));
    const decoder=new TextDecoder("utf-8",{fatal:true});
    const original=new DOMParser().parseFromString(decoder.decode(pageBytes),"text/html");
    const expected=await marker(original,url.href);
    const markerPath=JSON.stringify(path(loaded.node));
    const sameMarker=expected?.value===loaded.value&&JSON.stringify(path(expected.node))===markerPath;
    const bytes=await bounded(await fetcher(loaded.report.href,options));
    const site=wasm_bindgen.Site.read(bytes,pageBytes,url.pathname,loaded.report.pathname);
    let shard;
    const report=site.report(),pageReport={sha256:site.digest()};
    let dom;
    try{
      const location=new URL(site.shard(),loaded.report);
      if(location.origin!==url.origin)throw Error("Page report escapes loaded origin");
      shard=await bounded(await fetcher(location.href,options),site.size());
      dom=await domHash(original);
    }catch(error){site.free();throw error;}
    const page=site.bind(shard,dom,sameMarker);
    return {page,report,pageReport,original,marker:loaded.node,markerValue:loaded.value,markerPath,stale:page.stale()};
  }
  return {DEFAULTS,MODIFIERS,validateSettings,settingsFrom,modifierAction,path,target,load,bounded,hash,shape,domHash,marker,sameHeader,observe};
});
