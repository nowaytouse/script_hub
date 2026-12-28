'use strict';

// The browser accepts literal data only. Never evaluate an imported matcher,
// download a script, or let an edited recipe authorize its own publication.
const fields = {
  cards:['data.result.dataList'], remove:['data.banner','data.data.banner'],
  empty:['data.feed_banner_cards','data.adList'], blank:['data.relayDisplayUrl'],
  timed:['data.welcomePage'], ranking:['data.rows'], search:['data.rows'], deals:['data.rows'],
  postal:['info.moduleJson'], marketing:['data'], launch:['result'], banners:['result'],
};
function planFor(item) {
  const {id,app,label,risk,host,path,http,mtop,query='optional',action,field,exceptPaths,fixture}=item;
  const literal = p => typeof p==='string' && p.length<=200 && /^\/[A-Za-z0-9._/-]+$/.test(p) &&
    p.slice(1).split('/').every(k=>k && k!=='.' && k!=='..');
  if(typeof id!=='string' || !/^[a-z][a-z0-9-]{0,39}$/.test(id) ||
      ![app,label,risk].every(s=>typeof s==='string' && s.trim() && s.length<=160 && !/[\x00-\x1f]/.test(s)) ||
      typeof host!=='string' || host.length>253 ||
      !/^(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z]{2,63}$/.test(host) ||
      !literal(path) || typeof mtop!=='boolean' || typeof http!=='boolean' ||
      !['required','forbidden','optional'].includes(query) ||
      typeof action!=='string' || !Object.hasOwn(fields,action) || !fields[action].includes(field) ||
      !Array.isArray(fixture) || fixture.length!==2 || !fixture.every(x=>x && typeof x==='object' && !Array.isArray(x)) ||
      !Array.isArray(exceptPaths) || !exceptPaths.length || exceptPaths.length>32 ||
      !exceptPaths.every(literal) || new Set(exceptPaths).size!==exceptPaths.length)
    throw Error('请核对标识、名称、完整主机、字面路径、动作、例外与一对合成样本。');
  const version=mtop?'(?:/(?:[0-9]+(?:\\.[0-9]+)?/?)?)?':'';
  const end=query==='required'?'\\?':query==='forbidden'?'$':'(?:\\?|$)';
  const pattern=(http?'^https?://':'^https://')+(host+path).replaceAll('.','\\.')+version+end;
  if(exceptPaths.some(p=>touches(pattern,host,p))) throw Error('改写会命中例外路径。');
  return {pattern,action,field};
}
function touches(pattern,host,path) {
  const re=new RegExp(pattern), url='https://'+host+path;
  return re.test(url)||re.test(url+'?');
}
// The EMS query hook already exists for visible responses only. Neither the
// editor nor a subsequent product refresh may opt it into TLS interception.
function addsMitm(item) {
  return item.host!=='ec.ems.com.cn';
}
function reviewedBinding(item,sha) {
  const {id,proof}=item;
  const ems=proof?.credit==='zirawell / R-Store' &&
    proof.evidence==='https://github.com/zirawell/R-Store/blob/6e73cf7267a0823f5378080ba99626bcdb910312/Res/Scripts/AntiAd/wechatApplet.js' &&
    proof.revision==='cc6efbe086d5a9fd1c78ca971912dadc62371dde';
  if(!/^[0-9a-f]{64}$/.test(sha) || proof?.license!=='GPL-3.0' ||
      ems!==(item.action==='postal') || (!ems && (
      !['Script Hub contributors','fmz200 / wool_scripts','树先生 / fmz200 / wool_scripts'].includes(proof.credit) ||
      !/^https:\/\/github\.com\/(nowaytouse\/script_hub|fmz200\/wool_scripts)\/blob\/[0-9a-f]{40}\/[a-z0-9_./-]+\.js$/i.test(proof.evidence) ||
      !/^[0-9a-f]{40}$/.test(proof.revision))))throw Error('Review required: source or attribution');
  return 'Hub placement '+id+' = type=http-response,pattern='+planFor(item).pattern+
    ',requires-body=true,max-size=131072,argument='+id+
    ',script-path=https://raw.githubusercontent.com/nowaytouse/script_hub/master/modules/source/scripts/hub-placements.js?v='+sha.slice(0,16);
}
function overlap(a,b) {
  if(a.id===b.id) return true;
  if(a.host!==b.host) return false;
  function covers(rule,other) {
    const {pattern}=planFor(rule);
    return [other.path,...other.exceptPaths].some(p=>touches(pattern,other.host,p));
  }
  return covers(a,b)||covers(b,a);
}
function replay(item,apply) {
  const plan=planFor(item),[input,expected]=item.fixture;
  const prefix='https://'+item.host, url=prefix+item.path+(item.query==='required'?'?test=1':'');
  const reply={status:200,body:JSON.stringify(input)};
  const unchanged=(address,body)=>Object.keys(apply(plan,{url:address},body)).length===0;
  const result=apply(plan,{url},reply);
  if(!result.body || result.body===reply.body || result.body!==JSON.stringify(expected) ||
      !unchanged(url,{...reply,body:result.body}) ||
      !unchanged(url,{...reply,status:401}) ||
      ![...item.exceptPaths,item.path+'Extra',item.path+'/login'].every(p=>unchanged(prefix+p,reply)&&unchanged(prefix+p+'?test=1',reply)))
    throw Error('样本输出不符，或重复处理、错误响应、邻近路径没有保持原样。');
  return plan;
}
function template(item) {
  return {id:'sample-'+item.action,app:'示例应用',label:item.label,risk:item.risk,
    host:'api.shop.test',path:'/v1/promo',http:false,mtop:false,query:item.query??'optional',action:item.action,field:item.field,
    exceptPaths:['/v1/login','/v1/checkout','/v1/messages','/v1/assets'],fixture:item.fixture};
}
function candidate(text,snapshot,apply) {
  if(typeof text!=='string' || text.length>16384) throw Error('草稿上限为 16,384 个字符。');
  let draft;
  try { draft=JSON.parse(text); } catch { throw Error('JSON 格式有误。'); }
  // Drafts saved before query constraints used an optional query.
  if(draft && typeof draft==='object' && !Object.hasOwn(draft,'query')) draft.query='optional';
  if(!draft || Object.keys(draft).sort().join()!==Object.keys(template({})).sort().join())
    throw Error('仅填写模板字段，不能加入脚本、策略或授权声明。');
  const plan=planFor(draft);
  if(snapshot.placements.some(x=>overlap(x,draft)) ||
      [...snapshot.native.groups,...snapshot.groups].some(g=>draft.id===g.id || g.rows?.some(r=>r.host===draft.host)))
    throw Error('与现有标识、端点、保护路径或拦截主机冲突。');
  replay(draft,apply);
  // Use the production schema, with an intentionally unresolved source and
  // evidence reference. Resolving both requires an independent review.
  return {schema:1,origins:{},placements:[{...draft,source:['pending',plan.pattern],evidence:'pending'}],retire:[]};
}
if(typeof module==='object') module.exports={planFor,addsMitm,reviewedBinding,overlap,replay,template,candidate};
