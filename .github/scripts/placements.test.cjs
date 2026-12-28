'use strict';

const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const vm=require('node:vm');
const {createHash}=require('node:crypto');
const {placements}=require('../../modules/source/placements.json');
const {planFor,replay}=require('../../tools/studio-review/placements.cjs');
const file='modules/source/scripts/hub-placements.js';
const source=fs.readFileSync(file,'utf8').replaceAll('\r\n','\n');
const version=createHash('sha256').update(source).digest('hex').slice(0,16);
const script=new vm.Script(source);
const editor=vm.runInNewContext(fs.readFileSync('tools/studio-review/adapter.js','utf8')+'\napplyPlacement');
const base=entry=>'https://'+entry.host+entry.path;
const sample=entry=>base(entry)+(entry.query==='required'?'?from=synthetic':'');

function invoke(id,url,body,extra={},method='GET') {
  const calls=[];
  const context={$argument:id,$request:{url,method},$response:{status:200,body,...extra},$done:x=>calls.push(x)};
  script.runInNewContext(context,{timeout:500,contextCodeGeneration:{strings:false,wasm:false}});
  assert.equal(calls.length,1);
  assert.deepEqual(Object.keys(calls[0]),calls[0].body===undefined?[]:['body']);
  return calls[0].body;
}

test('EMS removes only reviewed ad modules and preserves the carousel, parcel actions and unknown data',()=>{
  const keep=[{moduleName:'轮播广告',image:'cover'},{moduleName:'查件',path:'/parcel'}, {moduleName:'广告设置'}];
  const pack=moduleJson=>JSON.stringify({info:{moduleJson,version:2},ok:true});
  const before=pack(JSON.stringify([...keep,{moduleName:'弹窗广告',id:7}]));
  const after=pack(JSON.stringify(keep));
  for(const [id,url] of [
    ['ems-ump','https://ump.ems.com.cn/new-generation-extend/redis/pageInfoByChannel'],
    ['ems-query','https://ec.ems.com.cn/ecr-qry-web/redis/pageInfoByChannel?channel=test'],
  ]) {
    assert.equal(invoke(id,url,before),after);
    assert.equal(invoke(id,url,after),undefined);
    for(const mixed of [{parcelId:1},{action:'pickup'},{payUrl:'/pay'},{nested:{messageId:'q'}},
      {data:'{"token":"opaque"}'},{digest:'x'},{route:'/sign%2Din'},{link:'/checkout'},{type:'login'},
      {url:'/parcel/detail'},{link:'ems://package/status'},{target:'/tracking/number'},
      {action:{path:'/waybill%2Fquery'}},{jumpUrl:'/寄件'},{jump:'ems://shipment/detail'}]) {
      const rows=[...keep,{moduleName:'广告',...mixed}];
      assert.equal(invoke(id,url,pack(JSON.stringify(rows))),undefined);
    }
    for(const value of [null,true,[],{},'[{','null','[{"moduleName":"广告"}]',
      '[null,{"moduleName":"广告"}]', '[{"id":7},{"moduleName":"广告"}]',
      '[{"moduleName":"查件","id":9007199254740993},{"moduleName":"广告"}]',
      '[{"moduleName":"查件"},{"moduleName":"查件","moduleName":"广告"}]',
      '[{"moduleName":"查件","signature":"x"},{"moduleName":"广告"}]'])
      assert.equal(invoke(id,url,pack(value)),undefined);
    assert.equal(invoke(id,url.replace('pageInfoByChannel','pageInfoByChannel/login'),before),undefined);
  }
});

test('SMZDM search has one bounded hook for both legacy predicates',()=>{
  const target='https://s-api.smzdm.com/sou/list_v10';
  const ad={model_type:'ads'}, tagged={article_tag:'广告'};
  const keep=[{article_tag:'公益广告科普'},{title:'广告'},{model_type:'ads_notice'},{id:3,orderId:8}];
  const body=rows=>JSON.stringify({data:{rows,cursor:8},ret:['SUCCESS']});
  for(const [url,expected] of [[target,[ad,...keep]],[target+'?page=2',keep]]) {
    assert.equal(invoke('smzdm-search',url,body([ad,tagged,...keep])),body(expected));
    assert.equal(invoke('smzdm-search',url,body(expected)),undefined);
    for(const risky of [{login:true},{payUrl:'/pay'},{action:{path:'/account'}},{messageId:8}])
      assert.equal(invoke('smzdm-search',url,body([{...tagged,...risky},...keep])),undefined);
  }
  for(const suffix of ['/detail','-backup','1?query','/login'])
    assert.equal(invoke('smzdm-search',target+suffix,body([tagged,...keep])),undefined);
});

test('the delivered runtime and the offline editor agree for every approved response and exception',()=>{
  assert.doesNotMatch(source,/\$(?:httpClient|httpAPI|persistentStore|notification|environment)|\b(?:eval|fetch|require)\s*\(|\b(?:console|WebSocket)\b/);
  for(const e of placements){
    const [before,after]=e.fixture.map(x=>JSON.stringify(x)),url=sample(e);
    replay(e,editor);
    const matches=new RegExp(planFor(e).pattern);
    for(const prefix of ['https://','http://'])for(const path of [e.path,...e.mtop?[e.path+'/',e.path+'/1.0/',e.path+'/2']:[]]){
      for(const suffix of ['', '?', '?from=synthetic']) {
        const target=prefix+e.host+path+suffix;
        const enabled=(prefix==='https://'||e.http) && (suffix ? e.query!=='forbidden' : e.query!=='required');
        assert.equal(matches.test(target),enabled,target);
        assert.equal(invoke(e.id,target,before,{},'POST'),enabled?after:undefined,target);
        assert.equal(invoke(e.id,target,after),undefined);
      }
    }
    for(const near of [base(e)+'x',base(e)+'/login',base(e)+'/0.1/pay',base(e)+'%2fpay',base(e)+'#fragment',
      url.replace(e.host,e.host+'.example.test'),url.replace(e.host,e.host+':443'),
      url.replace(e.host,'test@'+e.host),...[...e.exceptPaths,e.path+'/login',e.path+'Extra'].flatMap(p=>['','?a=1'].map(q=>'https://'+e.host+p+q))]){
      assert(!matches.test(near),near);
      assert.equal(invoke(e.id,near,before),undefined);
    }
    for(const id of [null,{},'__proto__','constructor',...placements.map(p=>p.id).filter(k=>k!==e.id)])
      assert.equal(invoke(id,url,before),undefined);
    for(const method of ['DELETE','OPTIONS','HEAD'])assert.equal(invoke(e.id,url,before,{},method),undefined);
    for(const extra of [{status:204},{status:401},{headers:{'Content-Type':'text/html'}},
      {headers:{'Signature-Input':'test'}},{headers:{'Content-Range':'bytes 0-4/9'}}])
      assert.equal(invoke(e.id,url,before,extra),undefined);
    for(const patch of [{success:false},{code:503},{errors:['login']},{ret:['FAIL_SYS']},
      {sign:'test'},{meta:{signature:'test'}}]){
      const changed=JSON.stringify({...e.fixture[0],...patch});
      assert.equal(invoke(e.id,url,changed),undefined);
    }
  }
});

test('new ad slots retain business operations, unfamiliar fields and incomplete layouts',()=>{
  function run(id,input,expected) {
    const entry=placements.find(p=>p.id===id);
    const result=invoke(id,sample(entry),JSON.stringify(input));
    assert.deepEqual(result && JSON.parse(result),expected,id);
  }
  const rows=(id,list,expected)=>run(id,{data:{rows:list}},expected&&{data:{rows:expected}});
  const post={id:3,orderId:7}, ad={model_type:'ads'}, campaign={ad_banner_id:'123'};
  rows('smzdm-ranking',[post,ad,campaign],[post,campaign]);
  rows('smzdm-deals',[post,ad,campaign],[post,ad]);
  rows('smzdm-ranking',[ad]);
  rows('smzdm-deals',[post,{ad_banner_id:null},{ad:'abs_position'},{ad_banner_id:0}]);
  rows('smzdm-deals',[post,{ad:'ad_campaign_id_'}],[post]);
  for(const [id,marker] of [['smzdm-ranking',ad],['smzdm-deals',campaign]]) {
    rows(id,[post,marker,null]);
    rows(id,[post,{...marker,action:{type:'login'}}]);
    rows(id,[post,{...marker,payment_url:'synthetic'}]);
    rows(id,[post,{...marker,checkout:true}]);
    rows(id,[post,{...marker,route:'/checkout'}]);
    rows(id,[post,{...marker,action:{type:'open',url:'/order/confirm'}}]);
    rows(id,[post,{...marker,deepLink:'test://jump?next=%2Flogin%2Fconfirm'}]);
  }
  const slot={component_code:60}, retained={component_code:8900,orderId:2};
  const region=(...positions)=>({region_code:2,positions});
  run('pupu-marketing',{data:[region(retained,slot)]},{data:[region(retained)]});
  run('pupu-marketing',{data:[region({...slot,messageId:1})]});
  run('pupu-marketing',{data:[region(slot),{region_code:30,payUrl:'synthetic'}]});
  run('pupu-marketing',{data:[region(slot),{region_code:'30'}]});
  run('pupu-marketing',{data:[region({component_code:'60'}),{region_code:30}]});
  run('pupu-marketing',{data:[{region_code:2},{region_code:30}]});
  run('pupu-marketing',{data:[{region_code:30,positions:'unrecognized'}]});
  run('pupu-marketing',{data:[region({...slot,route:'/client/order_settlement/detail'})]});
  const open={openAdvertOnline:[{img:'promo'}]};
  run('bevol-launch',{result:{openAppAdvert:open}},{result:{openAppAdvert:{openAdvertOnline:[]}}});
  run('bevol-launch',{result:{openAppAdvert:open,openAdKeepTime:'4'}});
  run('bevol-launch',{result:{openAppAdvert:{openAdvertOnline:[]},openAdKeepTime:6}});
  run('bevol-launch',{result:{openAppAdvert:{openAdvertOnline:[{login:true}]}}});
  run('bevol-shop',{result:{moduleBannerImages:[{}],orderId:2}},{result:{moduleBannerImages:[],orderId:2}});
  run('bevol-shop',{result:{bannerImages:[{}],moduleBannerImages:'unexpected'}});
  run('bevol-shop',{result:{bannerImages:[{}],moduleBannerImages:[{payUrl:'test'}]}});
  run('bevol-shop',{result:{bannerImages:[{}],moduleBannerImages:[null]}});
  run('bevol-shop',{result:{bannerImages:[{action:'trial',route:'/trialbox/shop/app/detail',trialId:2}]}});
  run('bevol-shop',{result:{bannerImages:[{offerClaim:true}]}});
  run('bevol-launch',{result:{openAppAdvert:{openAdvertOnline:[{url:'/usercenter/account/info'}]},openAdKeepTime:4}});
});

test('ambiguous JSON, embedded business actions and uncertain layouts are preserved',()=>{
  const [home,account]=placements;
  assert.equal(home.id,'cn-home');
  assert.equal(account.id,'cn-account');
  const body=JSON.stringify(account.fixture[0]),url=base(account);
  for(const s of [undefined,7,'{','[]','null','',body.replace('7','9007199254740993'),
    body.replace('7','7,"wallet":9'),body.replace('7','7.00'),body.replace('"promo"','"promo","orderId":5'),
    body.replace('"promo"','"promo","payUrl":"test"'),body.replace('"promo"','"promo","pickupCode":1')])
    assert.equal(invoke(account.id,url,s),undefined);
  for(const list of [[{type:'promotion'}],[{type:'package'},{type:'promotion',messageId:'test'}],
    [{type:'banner_area'},{}],[{type:'promotion_notice'},{type:'pickup'}]])
    assert.equal(invoke(home.id,base(home),JSON.stringify({data:{result:{dataList:list}}})),undefined);
  const timed=placements.find(e=>e.action==='timed');
  assert.equal(invoke(timed.id,base(timed),'{"data":{"welcomePage":[{"onlineTime":9,"offlineTime":1}]}}'),undefined);
  assert.equal(invoke(account.id,url,JSON.stringify(account.fixture[0],null,2)),JSON.stringify(account.fixture[1]));
});

test('size is a UTF-8 limit, and response and URL bounds cannot be bypassed',()=>{
  const item=placements[1],body=JSON.stringify(item.fixture[0]),url=base(item);
  const target=131072-Buffer.byteLength(body);
  for(const chunk of ['a','ñ','价','😀','y价🎉']) {
    const width=Buffer.byteLength(chunk);
    const exact=body.replace('promo',chunk.repeat(Math.floor(target/width))+'x'.repeat(target%width)+'promo');
    assert.equal(Buffer.byteLength(exact),131072);
    assert.equal(invoke(item.id,url,exact),JSON.stringify(item.fixture[1]));
    assert.equal(invoke(item.id,url,exact+' '),undefined);
  }
  for(const invalid of ['\ud800','\udc00','\ud800!'])
    assert.equal(invoke(item.id,url,body.replace('promo','x'.repeat(45000)+invalid)),undefined);
  assert.equal(invoke(item.id,url,' '.repeat(131072)+body),undefined);
  assert.equal(invoke(item.id,url+'?'+'x'.repeat(8192),body),undefined);
});

test('Full, standalone and RS products retain exactly one bounded binding per placement per channel',()=>{
  const classic=fs.readdirSync('modules/surge/head_expanse/github').find(f=>f.includes('PROMAX') && f.endsWith('.sgmodule'));
  const products=['modules/flclash-rs/head_expanse/github/'+classic];
  for(const dir of ['','github/']) {
    const root='modules/surge/studio/'+dir;
    products.push('modules/surge/head_expanse/'+dir+classic,root+'PROMAX-Studio.sgmodule',root+'PROMAX-Studio-Full.sgmodule');
    assert(!fs.readFileSync(root+'PROMAX-Studio-Lite.sgmodule','utf8').includes(file));
  }
  for(const f of products) {
    const contents=fs.readFileSync(f,'utf8').replaceAll('\r\n','\n');
    const rows=contents.split('[Script]\n')[1].split('\n[')[0].split('\n');
    const count=f.includes('flclash-rs')?1:2;
    assert.equal(rows.filter(r=>r.includes(file)).length,count*placements.length,f);
    assert(!rows.some(r=>r.includes('/wechatApplet.js')),f);
    const postal=rows.filter(r=>r.includes('pageInfoByChannel'));
    const lite=postal.filter(r=>r.includes('Lite EMS = '));
    const standalone=f.endsWith('Studio-Full.sgmodule');
    assert.equal(lite.length,standalone||count===1?0:count,f);
    for(const row of lite){
      assert(row.includes("'{{{HubMode}}}'=='Lite'") && row.endsWith('/raw_githubusercontent_com_677fdb_EMS.js'),f);
      assert(row.includes(String.raw`pattern=^https://ump\.ems\.com\.cn/new-generation-extend/redis/pageInfoByChannel(?:[/?]|$),requires-body=true,max-size=131072,`),f);
    }
    assert.equal(postal.length,2*count+lite.length,f);
    const search=rows.filter(row=>row.includes('/sou/list_v10')||row.includes('\\/sou\\/list_v10'));
    assert.equal(search.length,count,f);
    assert.ok(search.every(row=>row.includes('Hub placement smzdm-search = ') && row.includes(file)));
    assert(!rows.some(r=>/\/(?:cainiao_json|cainiao|github_com_aa7488_Cainiao_remove_ads)\.js/i.test(r) && !r.includes('/lite/')),f);
    for(const e of placements) {
      const marker='Hub placement '+e.id+' = type=http-response,pattern='+planFor(e).pattern+
        ',requires-body=true,max-size=131072,argument='+e.id+',script-path=';
      const matches=rows.filter(r=>r.includes(marker));
      assert.equal(matches.length,count,e.id+' '+f);
      assert(matches.every(r=>r.endsWith(file+'?v='+version) && !r.includes("'=='Lite'")));
      assert.equal(matches.filter(r=>r.includes('raw.githubusercontent.com/nowaytouse/script_hub/master/')).length,1);
      assert.equal(matches.filter(r=>r.includes('cdn.jsdelivr.net/gh/nowaytouse/script_hub@master/')).length,count-1);
    }
  }
});
