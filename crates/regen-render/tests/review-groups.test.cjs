// SPDX-License-Identifier: Apache-2.0
const {test} = require('node:test');
const assert = require('node:assert/strict');
const {reviewGroups,ledger,policyMatrix,cellMap,comparisons,pathBoard,ruleFlows} = require('../src/explorer/component.js');
test('a fragment belongs to the exact root and carries a decoded part',()=>{
  const {routePart}=require('../src/explorer/component.js');
  for(const [hash,part] of [['#my%20chain~explore',''],['#my%20chain~explore~input%2F3','input/3'],
    ['#my%20chain~explore~question%3Arules','question:rules'],['#other~explore',null],['#my%20chain~explorer',null],['#%xx',null]])
    assert.equal(routePart(hash,'my chain'),part);
});
test('a step address preserves colons in the ID and accepts a listed rule index',()=>{
  const {stepSelection}=require('../src/explorer/component.js'),step={id:'map:yaml',rules:[{}]};
  assert.deepEqual(stepSelection('step:map:yaml',[step]),{step});
  assert.deepEqual(stepSelection('step:map:yaml:0',[step]),{step,rule:0});
  assert.deepEqual(stepSelection('step:map:yaml:outcome:source:excluded',[step]),{step,outcome:'source:excluded'});
  assert.deepEqual(stepSelection('step:map:yaml:outcome::excluded',[step]),{step,outcome:':excluded'});
  assert.equal(stepSelection('step:map:yaml:1',[step]),null);
  assert.equal(stepSelection('step:map:yaml:constructor',[step]),null);
});
// The Render branch of the routing example: two title writes, one unread scalar.
const cells = [
  {id:'rebuilt/1',label:'root',kind:'object'},
  {id:'rebuilt/3',label:'title',address:'/title',kind:'string',within:'rebuilt/1'},
  {id:'rebuilt/9',label:'note',address:'/note',kind:'string',within:'rebuilt/1'}
];
const links = [{from:'rebuilt/3',to:'report/0',rule:0,state:'mapped',count:1},
  {from:'rebuilt/3',to:'report/1',rule:1,state:'mapped',count:1},
  {from:'rebuilt/9',state:'omitted',count:1,reason:'No template expression reads this value.'}];
const scene = {layers:[{id:'rebuilt',label:'Rebuilt',cells},{id:'report',label:'Report',cells:[0,1].map(n=>({id:`report/${n}`,kind:'html text',label:'title'}))}],measures:[],steps:[{
  from:['rebuilt'],to:'report',label:'Render',outcome:'failed',headline:{value:11,of:12,unit:'values'},links,
  rules:[0,1,2].map(n=>({label:'{{ title }}',count:n===2?0:1})),measures:[{id:'fidelity.value',value:11,of:11},{id:'exercise.rules'}]
}]};
const groups=(key,opts)=>reviewGroups(scene,key,opts);
test('trace follows both title writes, the selected container and a target back to its origin',()=>{
  for(const [selected,expected] of [['rebuilt/1',links],['rebuilt/3',links.slice(0,2)],['report/1',[links[1]]]])assert.deepEqual(groups('trace',{selected})[0].rows.map(r=>r.link),expected);
});
test('find searches names, addresses and identifiers in large files without returning a partial count',()=>{
  const large={steps:[],layers:[{label:'File',cells:Array.from({length:1030},(_,n)=>({id:`i/${n}`,address:`/part/${n}`,label:`Field ${n}`}))}]};
  for(const [term,n] of [['FIELD',1030],['/part/1029',1],['i/1029',1]])assert.equal(reviewGroups(large,'find',{term})[0].rows.length,n);
  assert.deepEqual(reviewGroups(large,'find',{term:'unlisted'}),[]);
});
test('the title path shares its source and fans into two report ranges; an ended member stays terminal',()=>{
  const {pathBoard}=require('../src/explorer/component.js');
  const b=pathBoard(scene,groups('trace',{selected:'rebuilt/1'})[0].rows,'rebuilt/1');
  assert.deepEqual(b.columns.map(c=>c.file.label),['Rebuilt','Report']);
  assert.deepEqual(b.edges.map(e=>[e.from,e.to,e.count]),[['rebuilt/3','report/0',1],['rebuilt/3','report/1',1],['rebuilt/9',undefined,1]]);
  assert.deepEqual(b.key,['mapped','omitted']);assert.equal(b.columns[0].clusters[1].title,'root');
});
test('the ledger compares carried source units, not the number of range writes',()=>{
  const {ledger}=require('../src/explorer/component.js');
  const step={...scene.steps[0],totals:{carried:1,ended:1},scope:{measured:2,universe:'values',outside:1,reason:'Names are not measured.'}};
  const [row]=ledger({...scene,steps:[step]});assert.ok(row.exact);assert.equal(row.note,'2 values measured: 1 carried, 1 left out; none unaccounted for.');assert.deepEqual(row.source.map(p=>[p.state,p.count]),[['mapped',1],['omitted',1],['outside',1]]);
  assert.equal(row.source[0].rows.length,2);assert.match(ledger({...scene,listing:{mode:'sampled'},steps:[step]})[0].note,/closure not established/);
  const [open]=ledger({...scene,steps:[{...step,scope:{...step.scope,measured:5}}]});assert.match(open.note,/3 not accounted for/);assert.equal(open.source.find(p=>p.state==='remainder').count,3);
  const [excess]=ledger({...scene,steps:[{...step,scope:{...step.scope,measured:1}}]});
  assert.match(excess.note,/1 more than measured/);assert.equal(excess.rest,-1);assert.equal(excess.exact,false);
});
test('measured ends agree with the matrix and keep other states and units separate',()=>{
  const step={...scene.steps[0],scope:{measured:10,universe:'values'},totals:{carried:3,ended:15},
    links:[{...links[2],count:2},...['unknown','failed','refused','consumed','not_written'].map(state=>({...links[2],state})),
      {...links[2],from:'units',outside_elements:true,state:'excluded',count:8}]};
  const model={...scene,layers:[{...scene.layers[0],cells:[...cells,{id:'units',kind:'syntax',label:'Punctuation'}]}],steps:[step]};
  const rows=ledger(model),matrix=policyMatrix(rows,cellMap(model)),main=matrix.find(r=>r.section==='Measured source'),other=matrix.find(r=>r.section==='Outside the measured source');
  assert.equal(rows[0].note,'10 values measured: 3 carried, 2 left out, 1 unknown, 1 failed, 1 refused, 1 consumed, 1 not written.');
  assert.equal(main.steps.get(step).count,rows[0].left);assert.equal(main.label,'Omitted');assert.equal(other.unit,'syntax');assert.equal(other.steps.get(step).count,8);
  step.outcome='refused';step.to=null;step.measures=[{id:'refusal.declared',form:'share',value:1,of:1}];assert.match(ledger(model)[0].note,/Refused as declared\. No target: .*1 refused/);
  delete step.scope;model.listing={mode:'sampled'};assert.match(ledger(model)[0].note,/no totals.*sampled.*7/);
});
test('metrics-only ribbons list counts without claiming measured source totals',()=>{
  const model={tracing:false,layers:[],steps:[{rules:[{label:'skip',count:5}],links:[{state:'excluded',count:5,rule:0}]}]};
  const rows=ledger(model);assert.match(rows[0].note,/no totals.*rule ribbons.*1/);assert.equal(ruleFlows(model)[0].fired[0].target[0].count,5);
});
test('a group ends the individual path; its trace can continue as a group',()=>{
  const f=(label,ids)=>({label,cells:ids.map(id=>({id,label:id,count:id==='G'?3:1}))});
  const st=(label,from,targets)=>({label,id:label,rules:[],links:targets.map(to=>({from,to,state:'mapped',count:1}))});
  const m={layers:[f('Source',['a']),f('Middle',['G']),f('Output',['c1','c2','c3'])],steps:[st('Collect','a',['G']),st('Write','G',['c1','c2','c3'])]};
  const board=id=>pathBoard(m,reviewGroups(m,'trace',{selected:id}).flatMap(g=>g.rows),id);
  assert.match(board('a').answer,/a reaches Middle.*follows these 3 only together/);assert.equal(board('a').edges.length,1);
  assert.match(board('G').answer,/G \(group of 3\) reaches Output/);
  const ended=pathBoard(scene,groups('trace',{selected:'rebuilt/9'})[0].rows,'rebuilt/9');assert.equal(ended.answer,'note ends at Render, omitted.');
});
test('rule flow counts endpoint kinds by linked units, not application count',()=>{
  const {ruleFlows}=require('../src/explorer/component.js');const st={...scene.steps[0],rules:[{label:'write',count:7},{label:'never',count:0}],
    links:[{...links[0],count:4},{...links[1],rule:0,count:2}]};
  const [{fired:[r],idle}]=ruleFlows({...scene,steps:[st]});assert.equal(r.rule.count,7);assert.deepEqual(r.source.map(g=>[g.label,g.count]),[['string',6]]);
  assert.deepEqual(r.target.map(g=>[g.label,g.count]),[['html text',6]]);assert.equal(idle[0].rule.label,'never');
  const source={...scene.layers[0],cells:[...cells,{id:'z',kind:'number'},{id:'y',kind:'key'}]};
  st.links.push(...['z','y'].map(from=>({...links[0],from})));
  const [,fold]=ruleFlows({...scene,layers:[source,scene.layers[1]],steps:[st]})[0].fired[0].source;
  assert.deepEqual([fold.label,fold.count,fold.state],['2 more kinds',2,undefined]);
});
test('comparison groups name only observed changes and positive unchanged findings',()=>{
  const {comparisons}=require('../src/explorer/component.js');const src={id:'i',kind:'number',text:'8080'},dst={id:'o',kind:'number',text:'8080'};
  const scene={layers:[{cells:[src,dst]}],steps:[{id:'f',links:[{from:'i',to:'o',state:'mapped',same:['class','value']},{from:'i',to:'o',state:'mapped'}]}]};
  let c=comparisons(scene);assert.equal(c.changed,0);assert.equal(c.pairs,2);assert.deepEqual(c.groups.map(g=>g.title),['Found unchanged in value, class','Not recorded as unchanged']);
  dst.text='\"8080\"';dst.kind='string';c=comparisons(scene);assert.equal(c.changed,1);assert.deepEqual(c.groups[0].fields,['text','kind']);assert.equal(c.groups[1].title,'Spelling differs; value found unchanged. Kind names differ; class found unchanged');
});
test('find includes recorded text, even when the address and label do not match',()=>{
  const c={id:'i/3',label:'title',address:'/title',text:'Release routing'};
  assert.deepEqual(reviewGroups({steps:[],layers:[{label:'JSON',cells:[c]}]},'find',{term:'release'})[0].rows,[{cell:c}]);
});
test('a policy bundles visible members of the same two containers and opens their individual links',()=>{
  const step={id:'render',rules:[{label:'write'}]},rows=links.slice(0,2).map((l,i)=>({step,link:{...l,from:cells[i+1].id,rule:0}}));
  const {pathBoard}=require('../src/explorer/component.js'),board=pathBoard(scene,rows,'');
  assert.equal(board.edges.length,1);assert.equal(board.edges[0].count,2);
  assert.equal(board.edges[0].from.title,'root');assert.deepEqual(board.edges[0].rows,rows);
  const detail=pathBoard(scene,board.edges[0].rows,'',false,[],true);
  assert.deepEqual(detail.edges.map(e=>[e.from,e.to]),[['rebuilt/3','report/0'],['rebuilt/9','report/1']]);
});
test('a busy step leaves its seventh route in the fold with all its linked units',()=>{
  const {pathBoard}=require('../src/explorer/component.js'),step={id:'render',rules:[]};
  const rows=Array.from({length:9},(_,rule)=>({step,link:{...links[0],rule,count:rule+1}}));
  const b=pathBoard(scene,rows,'',true);assert.deepEqual(b.edges.map(e=>e.count),[1,2,3,4,5,6]);assert.deepEqual(b.remaining.flatMap(e=>e.rows),rows.slice(6));
});
test('folding preserves order, second-tier inputs, an outputless step and portrait axis',()=>{
  const {foldLayout,flatFit}=require('../src/explorer/component.js');
  const layers=['source','output','report','template','refused'].map((id,i)=>({id,rank:[0,1,2,1,0][i],place:i<3?'chain':i===3?'support':'branch'})),s={layers};
  for(const [w,h] of [[390,700],[1400,400]]){
    const {slots,tier,phone}=foldLayout(s,w,h,'strip');assert(tier.has(layers[3]));assert(tier.has(layers[4]));const k=phone?'y':'x';assert(slots.get(layers[0])[k]<slots.get(layers[1])[k]);
    const t={a:layers[0],b:layers[1]},spread=foldLayout(s,w,h,'spread',null,t).slots;assert.equal(spread.get(t.a).r,0);assert.equal(spread.get(t.b).r,0);assert(spread.get(layers[2]).z<0);
    const refuse=foldLayout(s,w,h,'spread',null,{a:layers[4]}).slots;assert.equal(refuse.get(layers[4]).r,0);assert.equal(refuse.size,layers.length);
    assert.equal(foldLayout(s,w,h,'solo',layers[2]).slots.get(layers[2]).r,0);
  }
  const chain=Array.from({length:5},(_,rank)=>({rank,lane:0,place:'chain'}));
  const faces=[...foldLayout({layers:chain},390,406,'strip',null,null,null,78,true).slots.values()];
  for(const [i,f] of faces.slice(1).entries())assert(f.y-f.h/2-(faces[i].y+faces[i].h/2)>=44-1e-8);
  assert(flatFit(390,405));assert(!flatFit(1440,406));assert(flatFit(270,800));
});
test('member window, bundles and one-way walks keep the recorded boundaries',()=>{
  const {plateWindow,foldBundles,counterparts,travelAnchor}=require('../src/explorer/component.js');const items=Array.from({length:34},(_,i)=>({id:String(i),count:i===3?6:1})),cells=new Map(items.map(c=>[c.id,c]));
  assert.deepEqual(plateWindow(items,0,6,'33').shown,items.slice(-6));assert.equal(plateWindow(items,10,6,'12').start,10);
  const links=[['0','1'],['0','2'],['1','3'],['3','4'],['2',null]].map(([from,to])=>({from,to,state:to?'mapped':'omitted',at:1,count:1}));
  const map=k=>new Map(items.map(c=>[c.id,links.filter(l=>l[k]===c.id)]));const trace=counterparts(items[0],map('from'),map('to'),cells);
  assert.deepEqual([...trace.ids],['1','2','3']);assert(trace.edges.has(links[4]));assert(!trace.edges.has(links[3]));
  assert.deepEqual(foldBundles(links,id=>id==='1'||id==='2'?'branch':id).map(g=>g.count),[2,1,1,1]);assert.deepEqual(travelAnchor({x:8,y:12},{x:2,y:7}),{x:6,y:5});
});
test('source ends, outside units and writes stay separate even with the same outcome',()=>{
  const {endMarks,stepShare,linkArrival}=require('../src/explorer/component.js');
  const step={...scene.steps[0],scope:{measured:2,universe:'values'},totals:{carried:1,ended:6},
    links:[links[0],{...links[2],state:'excluded'},{...links[2],state:'excluded',outside_elements:true,count:5},
      {state:'normalized',to:'report/0',count:3}]};
  const model={...scene,steps:[step]},[row]=ledger(model),c=cellMap(model);
  const marks=endMarks(row,c,false);
  assert.deepEqual(marks.map(m=>[m.section,m.state,m.amount]),[['source','excluded','1 listed value'],['extra','excluded','5 listed units'],['begun','normalized','3 listed units']]);
  assert.match(marks[1].label,/string$/);assert.match(marks[2].label,/html text$/);
  assert.equal(row.left,1);assert.deepEqual(policyMatrix([row],c).map(r=>r.steps.get(step).count).sort(),[1,5]);
  assert.deepEqual(stepShare(step),step.headline);assert.deepEqual(stepShare({...step,headline:null}),{value:1,of:2,unit:'values'});
  const files=new Map(scene.layers.flatMap(f=>f.cells.map(k=>[k.id,f])));
  const link={...links[0],step,rule:step.rules[0],same:['value']};
  assert.equal(linkArrival(link,1,files),'Carried from Rebuilt, at Render, by {{ title }}, value unchanged');
  assert.equal(linkArrival(link,-1,files),'Carried on to Report, at Render, by {{ title }}, value unchanged');
});
test('all occupied ranks and lanes have disjoint file faces in both orientations',()=>{
  const {foldLayout}=require('../src/explorer/component.js');
  const layers=[[0,0],[1,0],[0,-1],[0,-2],[0,1],[0,2],[4,2]].map(([rank,lane])=>({rank,lane,place:lane<0?'support':lane?'branch':'chain'}));
  for(const [w,h] of [[390,700],[760,400]]){
    for(const pose of ['spread','solo']){
      const plate={w:w*.56,h:h*.55,nest:51,rim:15};
      const {slots,phone,D}=foldLayout({layers},w,h,pose,layers[0],{a:layers[0],b:layers[1]},plate);
      const occupied=new Map();
      for(const l of layers.filter(l=>l.lane)){
        const g=slots.get(l),theta=g.t*Math.PI/180,half=(phone?g.w:g.h)/2,center=phone?g.x:g.y;
        const edges=[-half,half].map(u=>{const z=g.z+(phone?-1:1)*u*Math.sin(theta);assert(z<=0);return Math.sign(l.lane)*(center+u*Math.cos(theta))/(1-z/D)}).sort((a,b)=>a-b);
        assert(edges[0]>(phone?plate.w:plate.h)/2);
        const key=[l.rank,Math.sign(l.lane)].join('/');assert(edges[0]>(occupied.get(key)||0));occupied.set(key,edges[1]);
      }
    }
    const faces=[...foldLayout({layers},w,h,'strip').slots.values()];
    for(const [i,a] of faces.entries()){
      assert(Math.abs(a.x)+a.w/2<=w/2&&Math.abs(a.y)+a.h/2<=h/2);
      for(const b of faces.slice(i+1))assert(Math.abs(a.x-b.x)>(a.w+b.w)/2||Math.abs(a.y-b.y)>(a.h+b.h)/2);
    }
  }
});
test('questions, trace action, element kinds and outcome marks have distinct glyphs',()=>{
  const {symbols,MARK,kindIcon,tabNames}=require('../src/explorer/component.js');
  const kinds='range:report range,expr:template,space:trivia,syntax:syntax,key:key,id:id,link:ref,date:date,bool:boolean,null:null,number:number,object:object,array:array,string:string,other:unknown'.split(',').map(s=>kindIcon(s.split(':')[1]));
  const ids=[...Object.values(tabNames).map(([,id])=>id),'trace-action','information','close','minus','plus','more','fit','unfold','record','erase','follow-forward','follow-back','up','measures','find','rule-names','listing','clear-tone','step-filter',...kinds,...Object.values(MARK),'held','values'];
  assert.equal(new Set(ids.map(id=>symbols[id]||id)).size,ids.length);
});
test('the pixel budget for a large member index keeps every outcome and unlinked entry',()=>{
  const {tickBuckets}=require('../src/explorer/component.js');
  const rows=Array.from({length:8192},(_,i)=>i%3===0?new Map():new Map([[i%3===1?'excluded':'mapped',2]]));
  const buckets=tickBuckets(rows,271,m=>m);
  assert.equal(buckets.length,135);assert.equal(buckets[0].start,0);assert.equal(buckets.at(-1).end,8192);
  for(const {start,end,tones,neutral} of buckets){
    const part=rows.slice(start,end);assert.equal(neutral,part.filter(m=>!m.size).length);
    for(const state of ['excluded','mapped'])assert.equal(tones.get(state),part.reduce((a,m)=>a+(m.get(state)||0),0));
  }
});
