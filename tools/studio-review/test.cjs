'use strict';
const assert = require('node:assert/strict');
const {test} = require('node:test');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const {createHash} = require('node:crypto');
const {snapshot, build, publish, inventory} = require('./build.cjs');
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
  'weibo-ads':['adstrategy.biz.weibo.com'],
  'red-creative':['ads-img-al.xhscdn.com','ads-img-bak.xhscdn.com'],
  'twitch-analytics':['analytics.m7g.twitch.tv'],
  'notion-analytics':['analytics.pgncs.notion.so'],
};

test('all exact switches, the frozen legacy projection and empty selection',()=>{
  const ids=Object.keys(expected);
  const physical=new Map();
  for(const group of state.groups)for(const row of group.rows){
    if(!physical.has(row.file))physical.set(row.file,fs.readFileSync(path.join(project,row.file),'utf8').split(/\r?\n/));
    assert.equal(physical.get(row.file)[row.compiled-1],'DOMAIN,'+row.host);
  }
  assert.deepEqual(state.groups.map(g=>g.id),ids);
  assert.deepEqual(Object.keys(formats),['surge','rs','mihomo','singbox']);
  for(let mask=0;mask<2**ids.length;mask++){
    const selected=ids.filter((_,i)=>mask & (1<<i));
    const hosts=selected.flatMap(id=>expected[id]);
    for(const format of Object.keys(formats)){
      if(format==='singbox' && mask>=64){
        assert.throws(()=>render(state,selected,format),/legacy/);
        continue;
      }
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
  const d=fs.mkdtempSync(path.join(fs.realpathSync(os.tmpdir()),'hub-review-'));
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
  reject('modules/source/placements.json',s=>s.replace('"GPL-3.0"','"unknown"'));
  reject('modules/source/placements.json',s=>s.replace('"evidence": "hub-cn"','"evidence": "cn-mirror"'));
  reject('modules/source/scripts/hub-placements.js',s=>s.replace('131072','262144'));
  reject('modules/surge/studio/github/PROMAX-Studio.sgmodule',s=>s.replaceAll('hostname = %APPEND% ','hostname = %APPEND% *.ems.com.cn, '));
  reject('modules/surge/studio/github/PROMAX-Studio.sgmodule',s=>s.replaceAll('hostname = %APPEND% ','hostname = %APPEND% -ump.ems.com.cn, '));
  reject('tools/studio-review/adapter.js',s=>s.replace('application','other'));
  reject(state.source,s=>s.replace('DOMAIN,ads.tiktok.com','DOMAIN-SUFFIX,tiktok.com'));
  reject('rulesets/Sources/Links/AdBlock_sources.list',s=>s.replace('Privacy_Reviewed.list|REJECT','Privacy_Reviewed.list|REJECT-DROP'));
  reject('rulesets/AdBlock/AdBlock_Privacy_01.list',s=>s.replace('DOMAIN,ads.tiktok.com','DOMAIN-SUFFIX,ads.tiktok.com'));
  reject('rulesets/AdBlock/AdBlock_Privacy_01.list',s=>s.split('\n').slice(0,10).join('\n'));
  reject('rulesets/AdBlock/AdBlock_Privacy_01.list',s=>s.replace(/^DOMAIN-SUFFIX,.+$/m,'DOMAIN-SUFFIX,TikTok.com.'));
  reject('rulesets/AdBlock/AdBlock_Privacy_02.list',s=>s.replace(/^DOMAIN-SUFFIX,.+$/m,'DOMAIN-SUFFIX,Notion.so.'));
  reject('rulesets/AdBlock/AdBlock_Privacy_02.list',s=>s.replace('# Shard: 2/2','# Shard: 1/2'));
  reject('rulesets/Studio/AdBlock_Advertising_01_Exceptions.list',s=>s.replace('DOMAIN,analytics.m7g.twitch.tv','DOMAIN,other.example'));
  reject('rulesets/Studio/AdBlock_Advertising_04_Exceptions.list',s=>s.replace('DOMAIN,ads-img-al.xhscdn.com','DOMAIN-SUFFIX,ads-img-al.xhscdn.com'));
  reject('rulesets/AdBlock/AdBlock_Privacy_other_extra.list',s=>s.replace(/^USER-AGENT,.+$/m,'DOMAIN,ads.tiktok.com'));
  for(const f of paths.filter(x=>x.endsWith('.sgmodule'))) {
    reject(f,s=>s.replace('argument=cn-home','argument=cn-page'));
    reject(f,s=>s.replace('Hub placement cn-page','Unapproved cn-page'));
    reject(f,s=>s.replace(/(.*Hub placement cn-account.*)/,'$1\n$1'));
    reject(f,s=>s.replace(/REJECT-DROP/g,'REJECT'));
    reject(f,s=>s.replace('[Rule]\n','[Rule]\n[Rule]\n'));
    if(f.includes('/head_expanse/')){
      reject(f,s=>s.replace('AdBlock_Privacy_01.list,REJECT,','AdBlock_Privacy_01.list,DIRECT,'));
      reject(f,s=>s.replace(/.*AdBlock_Privacy_01\.list,.*/,'$&\n$&'));
      if(f.includes('/surge/'))reject(f,s=>s.replace(/cdn\.jsdelivr\.net.*?AdBlock_Privacy_01\.list,REJECT,/,'cdn.example/AdBlock_Privacy_01.list,REJECT,'));
    } else {
      reject(f,s=>s.replaceAll('AdBlock_Advertising_01_Exceptions.list','AdBlock_Other_Exceptions.list'));
      reject(f,s=>s.replaceAll('DOMAIN-SUFFIX,httpdns.seabank.co.id,','DOMAIN-SUFFIX,seabank.co.id,'));
      reject(f,s=>s.replaceAll('DOMAIN,httpdns.calorietech.com,','DOMAIN-SUFFIX,httpdns.calorietech.com,'));
      reject(f,s=>s.replace('\nDOMAIN,httpdns.calorietech.com\n','\nDOMAIN-SUFFIX,httpdns.calorietech.com\n'));
      reject(f,s=>s.replace("^N[01]{1}1[01]{9}", "^N[01]{2}1[01]{8}"));
      reject(f,s=>s.replace('HubRules:N11111111111','HubRules:Web'));
      reject(f,s=>s.replace('[Script]\n','[Script]\nGate = type=rule,script-path=https://example.org/gate.js\n'));
      reject(f,s=>s.replace('DOMAIN,httpdns.calorietech.com,REJECT-DROP','DOMAIN,httpdns.calorietech.com,REJECT'));
      reject(f,s=>s.replace(/^.*HubRules.*MATCHES.*cdn[.]jsdelivr[.]net.*$/m,''));
    }
  }
  for(const f of paths.filter(name=>name.endsWith('_Exceptions.list')))
    reject(f,s=>s.replace(/^DOMAIN(?:-SUFFIX)?,[^\r\n]+/m,'DOMAIN,unreviewed.example'));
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


test('the native Surge projection preserves published switches, action order and both kinds of mask',()=>{
  const source=fs.readFileSync(path.join(project,'modules/surge/studio/github/PROMAX-Studio.sgmodule'),'utf8').replaceAll('\r\n','\n');
  assert.doesNotMatch(source,/promax-gate\.js|type=rule,|SCRIPT,PROMAX Studio/);
  const keys='apps ads pcdn privacy tracking security intel drop ports anti ultimate'.split(' ');
  const published=source.split('[Rule]\n')[1].split('\n[')[0].split('\n')
    .filter(line=>line.includes('HubRules') && !line.includes("=='CDN'"));
  const native=state.native;
  assert.equal(native.rules.length,published.length);
  assert.deepEqual(Object.fromEntries(native.groups.map(g=>[g.id,g.count])),{
    apps:23,ads:12,privacy:21,tracking:9,anti:11,security:47,intel:9,ultimate:26,pcdn:39,ports:78,drop:1,
  });
  // A mask is not a substitute for a blocking rule in the correct category.
  for(const [matcher,owner] of [
    ['DOMAIN,httpdns.calorietech.com','security'],
    ['DOMAIN-SUFFIX,httpdns-api.aliyuncs.com','security'],
    ['DOMAIN-SUFFIX,static.dns.qiyipic.iqiyi.com','ultimate'],
    ['DOMAIN-SUFFIX,f-log-extension.grammarly.io','ultimate'],
    ['DOMAIN-SUFFIX,femetrics.grammarly.io','ultimate'],
  ]) {
    const rule=matcher+',REJECT-DROP,extended-matching';
    assert.deepEqual(native.rules.filter(r=>r.rule===rule).map(r=>r.owner),[owner]);
    assert(render(state,[owner],'surge').split('\n').includes(rule));
    assert(!render(state,native.groups.filter(g=>g.id!==owner).map(g=>g.id),'surge').split('\n').includes(rule));
  }
  for(const [i,{owner,action,rule}] of native.rules.entries()){
    const bit=keys.indexOf(owner);
    const channel=rule.includes('https://') ? "'{{{HubSource}}}'!='CDN' AND " : '';
    const mask="^N[01]{"+bit+"}1[01]{"+(10-bit)+"}$";
    assert.equal(published[i], '#!REQUIREMENT "'+channel+"'{{{HubRules}}}' MATCHES '"+mask+"'"+'" '+rule);
    assert.equal(rule.split(',').find(x=>x.startsWith('REJECT')),action);
  }
  const all=render(state,native.groups.map(g=>g.id),'surge');
  assert(all.includes('AdBlock_Advertising_01_Exceptions.list'));
  assert.equal(all.slice(all.indexOf('[Ruleset ')).trim(),source.slice(source.indexOf('[Ruleset Script Hub Studio action ')).trim());
  const early=all.split('\n').filter(row=>row.includes('pre-matching'));
  assert.deepEqual(early.sort(),[
    'DEST-PORT,7680,REJECT,pre-matching',
    ...['dyp2p-*.douyucdn.cn','p2p-*.douyucdn.cn','p2pchunk-*.douyucdn.cn','p2plive-*.douyucdn.cn',
      '*-p2p.pull.yximgs.com','*-p2p-v2.pull.yximgs.com'].map(host=>
        'DOMAIN-WILDCARD,'+host+',REJECT-NO-DROP,extended-matching,pre-matching'),
  ].sort());
  assert.doesNotMatch(all,/SCRIPT,|DIRECT|FINAL|HubMode|jsdelivr|\[MITM\]|\[Script\]/i);
  assert.match(all,/DOMAIN,api.cupid.dns.iqiyi.com,REJECT-DROP,extended-matching/);
  assert.equal(new Set([...all.matchAll(/RULE-SET,(https:[^,]+)/g)].map(m=>m[1])).size,29);
});

test('all eleven native switches, unused action sets, fallback and format limits',()=>{
  const ids=state.native.groups.map(g=>g.id);
  for(let mask=0;mask<(1<<ids.length);mask++) {
    const keys=ids.filter((_,i)=>mask & (1<<i));
    const module=render(state,keys,'surge');
    if(!keys.length){assert.equal(module,'');continue;}
    const body=module.split('[Rule]\n')[1].split('\n\n')[0].trim();
    assert.deepEqual(body.split('\n'),state.native.rules.filter(r=>keys.includes(r.owner)).map(r=>r.rule));
    for(const set of state.native.sets)assert.equal(module.includes(set.body),body.includes('RULE-SET,'+set.name+','));
  }
  const creative='DOMAIN,ads.tiktok.com,REJECT';
  const withApp=render(state,['ports','tt-creative'],'surge');
  assert(withApp.includes(creative));
  assert(!render(state,['ports'],'surge').includes(creative));
  assert(!render(state,['tt-creative'],'surge').includes('DEST-PORT'));
  assert.equal(render(state,['privacy','tt-creative'],'surge'),render(state,['privacy'],'surge'));
  for(const target of ['rs','mihomo','singbox'])assert.throws(()=>render(state,['apps'],target),/require Surge/);
  assert.throws(()=>render(state,['ads','ads'],'surge'));
});

test('all placement selections export one scoped script per enabled placement, never a route or wildcard',()=>{
  const entries=state.placements;
  assert.equal(entries.length,15);
  for(let bits=0;bits<2**entries.length;bits++){
    const chosen=entries.filter((_,i)=>bits&(1<<i)),keys=chosen.map(e=>e.id);
    const text=render(state,keys,'surge');
    assert.equal(render(state,keys,'rs'),text);
    if(!bits){assert.equal(text,'');continue;}
    assert.deepEqual(text.split('\n').filter(l=>l.includes('script-path=')),chosen.map(e=>e.row));
    const hosts=[...new Set(chosen.filter(e=>e.id!=='ems-query').map(e=>e.host))];
    if(hosts.length)assert.equal(text.split('hostname = %APPEND% ')[1].trim(),hosts.join(', '));
    else assert.doesNotMatch(text,/\[MITM\]|hostname/i);
    assert.doesNotMatch(text,/\[Rule\]|DIRECT|REJECT|\*\.|\[Host\]|pre-matching|http-request|\.jsdelivr\./);
    assert.throws(()=>render(state,keys,'singbox'));
    assert.throws(()=>render(state,keys,'mihomo'));
    const plain=['ads','drop','x-creative'];
    const block=s=>s.slice(s.indexOf('[Rule]\n')).split('\n\n# Source:')[0].trim();
    const combined=render(state,[...plain,...keys],'surge');
    assert.equal(block(combined),block(render(state,plain,'surge')));
    assert.equal((combined.match(/^\[MITM\]$/gm)||[]).length,hosts.length?1:0);
  }
  assert.throws(()=>render(state,['cn-home','ads'],'rs'));
  assert.throws(()=>render(state,['cn-home','cn-home'],'surge'));
  for(const mutate of [x=>x.host='*.test',x=>x.host='secure.example.test',x=>x.proof.license='unknown',
    x=>x.proof.credit+='\n[Rule]',x=>x.row=x.row.replace('131072','-1'),x=>x.row=x.row.replace('cn-home,','cn-page,')]){
    const changed=structuredClone(state);
    mutate(changed.placements[0]);
    assert.throws(()=>render(changed,['cn-home'],'surge'));
  }
});

test('recipe templates replay the real adapter and cannot authorize, inject, or collide with live slots',()=>{
  const {template,candidate}=require('./placements.cjs');
  const apply=require('node:vm').runInNewContext(fs.readFileSync(path.join(__dirname,'adapter.js'),'utf8')+'\napplyPlacement');
  for(const item of state.placements) {
    const draft=template(item);
    const review=x=>candidate(JSON.stringify(x),state,apply);
    const result=review(draft);
    assert.equal(result.placements[0].query,item.query??'optional');
    const legacy={...draft};
    delete legacy.query;
    assert.equal(review(legacy).placements[0].query,'optional');
    assert.equal(result.placements[0].evidence,'pending');
    assert.deepEqual(result.origins,{});
    assert.throws(()=>render(state,[draft.id],'surge'));
    for(const patch of [{id:'privacy'},{id:item.id},{host:'ads.tiktok.com'},{host:'*.test'},{path:'/login/../v1'},
      {host:item.host,path:item.path},{host:item.host,path:item.exceptPaths[0]},{exceptPaths:[draft.path]},
      {script:'unknown'},{query:'*'},{query:null},{action:'exec'},{field:'constructor.prototype'},{evidence:'self'},{license:'GPL-3.0'},
      {fixture:[draft.fixture[0],{}]},{source:['unknown','.*']},{path:'/(a+)+$'},{host:'api.test\n[MITM]'}])
      assert.throws(()=>review({...draft,...patch}));
  }
  assert.throws(()=>candidate('{"id":',state,apply));
  assert.throws(()=>candidate(' '.repeat(16385),state,apply));
});

test('the inventory separates effective Raw code, mirrors and unknown rights without arguments',()=>{
  const {classic,rs,studio}=inventory(project);
  assert.deepEqual(studio.Rules.external,{urls:0,bindings:0});
  assert.equal(studio.Rules.mirrors.urls,0);
  assert.equal(studio.Lite.external.urls,0);
  assert(studio.Lite.mirrors.urls>0);
  assert.deepEqual(classic,rs);
  for(const product of [classic,...Object.values(studio)]) {
    assert.equal(product.urls,new Set(product.items.map(x=>x.url)).size);
    assert.equal(product.bindings,product.items.reduce((sum,x)=>sum+x.bindings,0));
    for(const item of product.items){
      assert.doesNotMatch(item.url,/[,#]|\?(?!v=[0-9a-f]{16}$)/);
      assert.equal(item.kind==='upstream',item.repo!=='nowaytouse/script_hub');
      assert(!('argument' in item));
      if(item.repo==='ddgksf2013/Scripts')assert.equal(item.repositoryClaim,null);
    }
  }
  for(const product of [studio.Full,classic]){
    assert(product.external.bindings>0);
    assert.equal(product.items.find(x=>x.url.includes('/hub-placements.js?'))?.bindings,state.placements.length);
  }
});

test('pending audit separates held and live conflicts, ignores stale partitions and checks totals', t => {
  const {audit} = require('./pending.cjs');
  const root = fs.mkdtempSync(path.join(os.tmpdir(),'studio-pending-'));
  t.after(() => fs.rmSync(root,{recursive:true,force:true}));
  function put(name,body) {
    const dest = path.join(root,name);
    fs.mkdirSync(path.dirname(dest),{recursive:true});
    fs.writeFileSync(dest,body);
  }
  const name = 'Other_AdBlock_AntiAD.list';
  const rules = (file,body) => put('rulesets/Studio/'+file,body);
  put('modules/surge/studio/github/PROMAX-Studio.sgmodule','# StudioSlice '+name+' Device,Pending\n');
  rules('live-sources.tsv','one\tDelivery\ntwo\tAnalytics\n');
  rules('live.tsv','# one '+'a'.repeat(64)+'\na.test\tDelivery\tone\nb.test\tConflict\tone,two\n');
  rules('review-conflicts.txt','c.test\n');
  rules('Purpose/live.json',JSON.stringify({[name]:{Pending:3,Conflict:1,Delivery:1}}));
  rules('Purpose/'+name,'DOMAIN,stale.test\n');
  rules('Purpose/P4Pending_'+name,'DOMAIN,a.test\nDOMAIN-SUFFIX,b.test\nDOMAIN,c.test\nDOMAIN,d.test\nURL-REGEX,abc\n');
  const rows=[];
  assert.deepEqual(audit(root,row=>rows.push(row)),{
    pending:4, classified:1, missingHashes:['two'],
    groups:{'Other/AntiAD':{unknown:1,nonLiteral:1,held:1,conflict:1}}
  });
  assert.deepEqual(rows.map(r=>r[3]),['conflict','held','unknown','nonLiteral']);
  assert.equal(rows[0][4],'one,two');
  const {lineage} = require('./pending.cjs');
  const file = 'AdBlock_AntiAD.list';
  const body = '# source\nDOMAIN,a.test\nDOMAIN-SUFFIX,b.test\nDOMAIN,c.test\nDOMAIN,d.test\nURL-REGEX,abc\n';
  const groups = [[['1'.repeat(64),'Advertising',false],['2'.repeat(64),'AntiAD',true]]];
  const shard = {sha256:createHash('sha256').update(body.slice(body.indexOf('DOMAIN,'))).digest('hex'),rows:[0,0,0,0,0]};
  put('target/studio-lineage-v1.json',JSON.stringify({groups,shards:{[file]:shard}}));
  put('rulesets/AdBlock/'+file,body);
  const joined=[];
  assert.deepEqual(audit(root,r=>joined.push(r),lineage(root)),audit(root));
  assert.deepEqual(joined.map(r=>r.slice(0,5)),rows);
  assert.deepEqual(JSON.parse(joined[0][5]),groups[0]);
  assert.throws(()=>lineage(root)(name)('DOMAIN,b.test'),/unmatched typed/);
  put('rulesets/AdBlock/'+file,body+'DOMAIN,added.test\n');
  assert.throws(()=>audit(root,undefined,lineage(root)),/stale lineage/);
  const threat = 'Threat_AdBlock_AntiAD.list';
  rules('live.tsv','a.test\tCnameTrack\tother_epcname\n');
  rules('Purpose/'+threat,'DOMAIN,a.test\n');
  rules('Purpose/live.json',JSON.stringify({[threat]:{Pending:1}}));
  assert.equal(audit(root).pending,1);
  rules('Purpose/live.json',JSON.stringify({[name]:{Pending:3,Conflict:1,Delivery:1}}));
  rules('Purpose/P4Pending_'+name,'DOMAIN,a.test\n');
  assert.throws(()=>audit(root),/AntiAD/);
});

test('rolling ledger accounts for every live residual exactly once',()=>{
  const {audit}=require('./pending.cjs');
  const result=audit(project);
  const totals=Object.values(require('../../rulesets/Studio/Purpose/live.json'));
  assert.equal(result.pending,totals.reduce((n,t)=>n+(t.Pending||0)+(t.Conflict||0),0));
  assert.equal(result.pending,Object.values(result.groups).flatMap(Object.values).reduce((a,b)=>a+b,0));
});
