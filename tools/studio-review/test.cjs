'use strict';
const assert = require('node:assert/strict');
const {test} = require('node:test');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const {createHash} = require('node:crypto');
const {snapshot, build, publish} = require('./build.cjs');
const {formats, render, counters} = require('./core.cjs');
const project = path.resolve(__dirname,'../..');
const state = snapshot(project);
const expected = {
  'x-creative':['static.ads-twitter.com','ads-api.twitter.com'],
  'x-auction':['ads-bidder-api.twitter.com'],
  'tt-creative':['ads.tiktok.com'],
  'tt-analytics':['analytics-sg.tiktok.com'],
  'reddit-events':['events.redditmedia.com'],
  'amazon-creative':['mads-eu.amazon.com','mads.amazon.com'],
};

test('all six independent switches, four formats and empty selection',()=>{
  const ids=Object.keys(expected);
  const physical=fs.readFileSync(path.join(project,'rulesets/AdBlock/AdBlock_Privacy.list'),'utf8').split(/\r?\n/);
  for(const group of state.groups)for(const row of group.rows)assert.equal(physical[row.compiled-1],'DOMAIN,'+row.host);
  assert.deepEqual(state.groups.map(g=>g.id),ids);
  assert.deepEqual(Object.keys(formats),['surge','rs','mihomo','singbox']);
  for(let mask=0;mask<64;mask++){
    const selected=ids.filter((_,i)=>mask & (1<<i));
    const hosts=selected.flatMap(id=>expected[id]);
    for(const format of Object.keys(formats)){
      const text=render(state,selected,format);
      assert.equal(render(state,[...selected].reverse(),format),text);
      if(!mask){assert.equal(text,'');continue;}
      const rules=hosts.map(h=>'DOMAIN,'+h+',REJECT');
      if(format==='singbox'){
        assert.deepEqual(JSON.parse(text),{route:{rules:[{domain:hosts,action:'reject',method:'default'}]}});
      } else if(format==='mihomo'){
        assert.deepEqual(text.trim().split('\n'),['rules:',...rules.map(s=>'  - '+s)]);
      } else {
        assert.deepEqual(text.trim().split('\n').slice(2),['[Rule]',...rules]);
      }
      assert.doesNotMatch(text,/DOMAIN-SUFFIX|CNAME|FINAL|DIRECT|SCRIPT|PROCESS-NAME|:\/\/|pre-matching|extended-matching/);
    }
  }
});

test('unknown, duplicated or unsafe choices never silently change action',()=>{
  for(const [key,val] of [['policy','REJECT-DROP'],['policy','REJECT-NO-DROP'],
    ['policy','DIRECT'],['scope','app'],['owner','apps'],['rows',[{host:'example.test\nFINAL,DIRECT'}]],
    ['rows',[{host:['ok.example.test']}]],['rows',[{host:'*.example.test'}]],['rows',[{host:'a.test'},{host:'a.test'}]]]){
    const broken=structuredClone(state);
    broken.groups[0][key]=val;
    assert.throws(()=>render(broken,['x-creative'],'surge'));
  }
  for(const keys of [['all'],['__proto__'],['x-creative','x-creative']])assert.throws(()=>render(state,keys,'rs'));
  assert.throws(()=>render(state,['tt-analytics'],'constructor'));
  assert.throws(()=>render(state,['tt-analytics'],['surge']));
});

function temp(t){
  const d=fs.mkdtempSync(path.join(os.tmpdir(),'hub-review-'));
  t.after(()=>fs.rmSync(d,{recursive:true,force:true}));
  return d;
}
test('ownership, policy, widened destinations, missing data and exceptions stop the build',t=>{
  const d=temp(t);
  const paths=Object.keys(state.inputs);
  for(const f of paths){
    fs.mkdirSync(path.dirname(path.join(d,f)),{recursive:true});
    fs.copyFileSync(path.join(project,f),path.join(d,f));
  }
  assert.deepEqual(snapshot(d),state);
  function reject(name,change){
    const original=fs.readFileSync(path.join(d,name),'utf8');
    const body=change(original);
    assert.notEqual(body,original);
    fs.writeFileSync(path.join(d,name),body);
    assert.throws(()=>build(d),/Review required/);
    fs.writeFileSync(path.join(d,name),original);
  }
  reject(state.source,s=>s.replace('DOMAIN,ads.tiktok.com','DOMAIN-SUFFIX,tiktok.com'));
  reject('rulesets/Sources/Links/AdBlock_sources.list',s=>s.replace('Privacy_Reviewed.list|REJECT','Privacy_Reviewed.list|REJECT-DROP'));
  reject('rulesets/AdBlock/AdBlock_Privacy.list',s=>s.replace('DOMAIN,ads.tiktok.com','DOMAIN-SUFFIX,ads.tiktok.com'));
  reject('rulesets/AdBlock/AdBlock_Privacy.list',s=>s.split('\n').slice(0,10).join('\n'));
  reject('rulesets/AdBlock/AdBlock_Privacy.list',s=>s.replace(/^DOMAIN-SUFFIX,.+$/m,'DOMAIN-SUFFIX,TikTok.com.'));
  reject('rulesets/AdBlock/AdBlock_Privacy_other_extra.list',s=>s.replace(/^USER-AGENT,.+$/m,'DOMAIN,ads.tiktok.com'));
  for(const f of paths.filter(x=>x.endsWith('.sgmodule'))) {
    reject(f,s=>s.replace(/REJECT-DROP/g,'REJECT'));
    reject(f,s=>s.replace('[Rule]\n','[Rule]\n[Rule]\n'));
    if(f.includes('/head_expanse/')){
      reject(f,s=>s.replace('AdBlock_Privacy.list,REJECT,','AdBlock_Privacy.list,DIRECT,'));
      reject(f,s=>s.replace(/.*AdBlock_Privacy\.list,.*/,'$&\n$&'));
      if(f.includes('/surge/'))reject(f,s=>s.replace(/cdn\.jsdelivr\.net.*?AdBlock_Privacy\.list,REJECT,/,'cdn.example/AdBlock_Privacy.list,REJECT,'));
    } else {
      reject(f,s=>s.replaceAll('AdBlock_Advertising_01_Exceptions.list','AdBlock_Other_Exceptions.list'));
    }
  }
  const mask=paths.find(s=>s.endsWith('_Exceptions.list'));
  for(const newRule of ['DOMAIN,ads.tiktok.com','DOMAIN-SUFFIX,TIKTOK.COM.','DOMAIN-KEYWORD,tiktok',
    'DOMAIN-SUFFIX, tiktok.com','DOMAIN,TIKTOK..COM','DOMAIN-SUFFIX,tiktok.com,no-resolve']){
    reject(mask,s=>s.replace(/^DOMAIN(?:-SUFFIX)?,[^\r\n]+/m,newRule));
  }
  reject(mask,s=>s.replace(/^(DOMAIN(?:-SUFFIX)?,[^\r\n]+)\nDOMAIN(?:-SUFFIX)?,[^\r\n]+/m,'$1\n$1'));
  reject(mask,s=>s.replace(/^# Total Rules: \d+$/m,'$&\n$&'));
  reject('rulesets/AdBlock/catalog.json',s=>{
    const catalog=JSON.parse(s);
    catalog.shards.push({file:'other.list',category:'Privacy'});
    return JSON.stringify(catalog);
  });
  const f=path.join(d,state.source);
  fs.renameSync(f,f+'.old');
  fs.symlinkSync(f+'.old',f);
  assert.throws(()=>snapshot(d),/unexpected path/);
});

test('single local page, hash-bound script and exclusive publication',t=>{
  const d=temp(t),dest=path.join(d,'Review page.html');
  const page=build(project),scripts=[...page.matchAll(/<script>([^]*?)<\/script>/g)];
  assert.equal(scripts.length,1);
  assert(page.includes("script-src 'sha256-"+createHash('sha256').update(scripts[0][1]).digest('base64')+"'"));
  assert.doesNotMatch(page,/<script\s|https?:\/\/promax\.studio|localStorage|sessionStorage|XMLHttpRequest|fetch\(|WebSocket|sendBeacon/);
  assert(page.includes("default-src 'none'"));
  publish(dest,page);
  assert.throws(()=>publish(dest,'changed'));
  assert.equal(fs.readFileSync(dest,'utf8'),page);
  assert.deepEqual(fs.readdirSync(d),['Review page.html']);
});

test('measure outcomes separately and reject sensitive or inconsistent inputs',()=>{
  const meter=counters(),empty=meter.read();
  const ok={matched:true,outcome:'refused',retry:false,sent:0,received:0};
  meter.add(ok);
  meter.add({...ok,retry:true});
  meter.add({...ok,matched:false,outcome:'failure',retry:null});
  meter.add({...ok,outcome:'connected',matched:false,sent:22,received:13});
  meter.add({...ok,outcome:'connected',matched:false});
  const before=meter.read();
  assert.deepEqual(before,{attempts:5,matched:2,retries:1,unknownRetry:1,refused:2,failures:1,connected:2,transfers:1,sent:22,received:13});
  for(const extra of [{host:'test.invalid'},{url:''},{cookie:''},{time:2},{sent:1},{received:-1},{matched:false},{retry:undefined},{outcome:'connected',sent:Number.MAX_SAFE_INTEGER}]){
    assert.throws(()=>meter.add({...ok,...extra}));
    assert.deepEqual(meter.read(),before);
  }
  const hidden=Object.defineProperty({...ok},'url',{value:'sensitive'});
  let called=false;
  for(const unsafe of [hidden,{...ok,[Symbol('host')]:false},{...ok,get sent(){called=true;return 0;}}]){
    assert.throws(()=>meter.add(unsafe));
    assert.deepEqual(meter.read(),before);
  }
  assert(!called);
  meter.clear();assert.deepEqual(meter.read(),empty);
});
