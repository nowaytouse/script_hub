'use strict';
// Local-only projection, using a fixed set of paths and reviewed source rows.
const fs = require('node:fs');
const path = require('node:path');
const {createHash, randomBytes} = require('node:crypto');
const sha = text => createHash('sha256').update(text).digest('hex');
const reviewed = 'rulesets/Sources/Privacy_Reviewed.list';
const privacy = 'rulesets/AdBlock/AdBlock_Privacy.list';
const product = '🚫 Universal Ad-Blocking Rules Dependency Component PROMAX (Kali-style).sgmodule';
const groups = [
  ['x-creative','X / Twitter','广告','静态素材与广告接口', [9,10], '可能影响广告内容与活动页面。', [6,8]],
  ['x-auction','X / Twitter','广告','广告竞价', [29], '可能影响广告竞价请求。', [26]],
  ['tt-creative','TikTok','广告','广告投放', [13], '可能影响广告页面。', [6]],
  ['tt-analytics','TikTok','统计','区域统计', [12], '可能影响使用情况统计和问题定位。', [6]],
  ['reddit-events','Reddit','统计','事件上报', [11], '可能影响事件统计和故障定位。', [6]],
  ['amazon-creative','Amazon','广告','移动广告', [19,31], '可能影响移动广告内容。', [17,26]],
];

function requireReview(ok, reason) {
  if (!ok) throw new Error('Review required: ' + reason);
}
function file(root, name) {
  const p = path.resolve(root,name);
  requireReview(p.startsWith(root+path.sep) && fs.realpathSync(p) === p, 'unexpected path');
  const s = fs.lstatSync(p);
  requireReview(s.isFile() && s.size > 0 && s.size <= 4*1024*1024, 'input type or size');
  return new TextDecoder('utf-8',{fatal:true}).decode(fs.readFileSync(p)).replaceAll('\r\n','\n');
}
function listed(body) {
  const lines = body.split('\n').filter(s => s && !s.startsWith('#'));
  const totals = [...body.matchAll(/^# Total Rules: (\d+)$/gm)];
  requireReview(totals.length === 1 && Number(totals[0][1]) === lines.length &&
    lines.length > 0 && new Set(lines).size === lines.length, 'incomplete or duplicated ruleset');
  return lines;
}
function ruleSection(module) {
  const parts = module.split('[Rule]\n');
  requireReview(parts.length === 2, 'ambiguous rule section');
  return parts[1].split('\n[')[0].split('\n');
}
function checkClassic(module, client) {
  const rules = ruleSection(module);
  const raw = 'https://raw.githubusercontent.com/nowaytouse/script_hub/master/';
  const cdn = 'https://cdn.jsdelivr.net/gh/nowaytouse/script_hub@master/';
  const bind = url => 'RULE-SET,' + url + privacy + ',REJECT,extended-matching,pre-matching,update-interval=86400,no-resolve';
  const expected = client === 'surge' ? [
    '#!REQUIREMENT "\'{{{HubSource}}}\'!=\'CDN\'" ' + bind(raw),
    '#!REQUIREMENT "\'{{{HubSource}}}\'==\'CDN\'" ' + bind(cdn),
  ] : [bind(raw)];
  const actual = rules.filter(r => /AdBlock_Privacy\.list/i.test(r));
  requireReview(actual.join('\n') === expected.join('\n'), 'client binding');
  const special = rules.filter(r => /REJECT-(?:NO-)?DROP/i.test(r)).join('\n');
  requireReview(sha(special) === '19f391fca5c446e3a2e78d00538f4c66641a2f50a043383a552712060a3617a3',
    'DROP / NO-DROP policy changed');
}
function checkStudio(studio) {
  const rules = ruleSection(studio);
  const decisions = [];
  let section = '';
  for (const row of studio.split('\n')) {
    if (row.startsWith('[')) section = row;
    if ((section === '[Rule]' && /AdBlock_Privacy\.list/i.test(row)) ||
        (section.startsWith('[Ruleset Script Hub Studio action ') && row.trim())) decisions.push(row);
  }
  requireReview(sha(decisions.join('\n')) === 'bd86141ccce86b7186f3c35c0e50190902ae52d6733ae38a717ce923ec79ef69',
    'Studio gates or action groups changed');
  const exclusions = rules.filter(r => /_Exceptions\.list/i.test(r)).join('\n');
  requireReview(sha(exclusions) === 'f7ef89ba824b5a2e2b09d612f152f542c04a51eace6921f2d55d476ce4da7981',
    'Studio exceptions or their bindings changed');
  return new Set(Array.from(exclusions.matchAll(/rulesets\/Studio\/(AdBlock_\w+_Exceptions\.list),/g), m => m[1]));
}
function snapshot(root) {
  const inputs = {};
  function read(name) {
    const body = file(root,name);
    inputs[name]=sha(body);
    return body;
  }
  const manual = read(reviewed).split('\n');
  requireReview(inputs[reviewed]==='107561279f438539c30d9f06729214857a87f42cb2ea2829bab1e5258e1b9136', 'manual destinations or attribution changed');
  requireReview(sha(read('rulesets/Sources/adblock_whitelist.list'))==='72e79b20e0d8871ebdd6d9e6a753645746e5fd9fb6116bdbd0aac350c30ab533','protection policy changed');
  const bundle = read('rulesets/Sources/Links/AdBlock_sources.list').split('\n');
  const active = bundle.filter(s => !s.startsWith('#') && s.includes('Privacy_Reviewed.list'));
  requireReview(active.length===1 && active[0]==='../Privacy_Reviewed.list|REJECT|auto|Privacy', 'manual policy changed');
  const catalog = JSON.parse(read('rulesets/AdBlock/catalog.json'));
  const extra = 'rulesets/AdBlock/AdBlock_Privacy_other_extra.list';
  const shard = catalog.shards.filter(r => r.file === privacy || r.file === extra || r.category === 'Privacy');
  // The separate Sogou process/user-agent shard is never a domain export.
  requireReview(shard.length===2 && shard[1].file===extra && shard[1].category==='Privacy' &&
    shard[1].rule_count===5 && sha(read(extra))==='95883a49279c66a342d53d4f897ecc6043816c2ebd7c759eaa462b16418890c5',
    'unsupported Privacy companion shard');
  const compiled = read(privacy);
  const rows = listed(compiled);
  const sourceLines = compiled.split('\n');
  requireReview(shard[0].file===privacy && shard[0].category==='Privacy' &&
    shard[0].shard_index===1 && shard[0].rule_count===rows.length, 'inactive Privacy shard');
  const exact = new Map();
  const suffixes = new Set();
  for (const r of rows) {
    const [kind,name,...options] = r.split(',');
    requireReview(['DOMAIN','DOMAIN-SUFFIX'].includes(kind) && name && !options.length, 'unexpected Privacy matcher');
    const key = name.toLowerCase().replace(/\.$/,'');
    if (kind==='DOMAIN-SUFFIX') suffixes.add(key);
    else {
      requireReview(!exact.has(key), 'duplicate Privacy destination');
      exact.set(key,r);
    }
  }
  const choices = groups.map(([id,service,purpose,label,lines,risk,refs]) => {
    const sources = refs.map(n => manual[n-1].slice(2));
    requireReview(sources.length && sources.every(u=>u.startsWith('https://')), 'missing attribution');
    const members = lines.map(line=>{
      const rule = manual[line-1];
      const host = rule.split(',')[1];
      const labels = host.split('.');
      requireReview(rule==='DOMAIN,'+host && exact.get(host)===rule &&
        !labels.some((_,i)=>suffixes.has(labels.slice(i).join('.'))), 'missing or widened exact host');
      return {line,host,compiled:sourceLines.indexOf(rule)+1};
    });
    return {id,service,purpose,label,risk,sources,owner:'privacy',scope:'exact-host',policy:'REJECT',rows:members};
  });
  // The compact export cannot reconstruct arbitrary intersections. A change
  // to the reviewed special-action set must never fall through to REJECT.
  checkClassic(read('modules/flclash-rs/head_expanse/github/'+product),'rs');
  for (const prefix of ['github/','']) {
    checkClassic(read('modules/surge/head_expanse/'+prefix+product),'surge');
  }
  const masks = checkStudio(read('modules/surge/studio/github/PROMAX-Studio.sgmodule'));
  checkStudio(read('modules/surge/studio/PROMAX-Studio.sgmodule'));
  requireReview(masks.size===5,'exception inventory');
  const hosts=choices.flatMap(g=>g.rows.map(r=>r.host));
  for(const mask of masks){
    for(const row of listed(read('rulesets/Studio/'+mask))){
      const [kind,name,...other]=row.split(',');
      requireReview(['DOMAIN','DOMAIN-SUFFIX'].includes(kind) && !other.length &&
        name && name.length <= 254 && name.replace(/\.$/,'').split('.').every(
          label => /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/i.test(label)), 'unknown exception');
      const key=name.toLowerCase().replace(/\.$/,'');
      requireReview(!hosts.some(h=>h===key || (kind==='DOMAIN-SUFFIX' && h.endsWith('.'+key))), 'overlapping exception');
    }
  }
  return {groups:choices,source:reviewed,inputs,version:sha(JSON.stringify(inputs))};
}
function build(root) {
  const state = JSON.stringify(snapshot(root)).replaceAll('<','\\u003c');
  const script = file(__dirname,'core.cjs')+'\nconst review = '+state+';\n'+file(__dirname,'view.js');
  requireReview(!/<\/script/i.test(script),'invalid page script');
  const digest = createHash('sha256').update(script).digest('base64');
  return file(__dirname,'view.html').replace('SCRIPT_HASH',digest).replace('/* CONTENT */',()=>script);
}
function publish(p, text) {
  const dest = path.resolve(p);
  const parent = path.dirname(dest);
  requireReview(path.extname(dest)==='.html' && fs.realpathSync(parent)===parent,'use a new .html file under a real directory');
  const temp=path.join(parent,'.studio-'+randomBytes(12).toString('hex'));
  const fd=fs.openSync(temp,'wx',0o600);
  try {
    fs.writeFileSync(fd,text);
    fs.fsyncSync(fd);
    fs.linkSync(temp,dest);
  } finally {
    fs.closeSync(fd);
    fs.unlinkSync(temp);
  }
}
if (require.main===module) {
  if (process.argv.length!==4 || process.argv[2]!=='--out') {
    console.error('Usage: node tools/studio-review/build.cjs --out NEW.html');
    process.exitCode=2;
  } else {
    try {
      const data=build(path.resolve(__dirname,'../..'));
      publish(process.argv[3], data);
      console.log('Built offline review · SHA-256 '+sha(data));
    } catch(e) {
      console.error(e.message.startsWith('Review required:') ? e.message :
        'Could not build a new review. Check the input tree, filename, space and permissions.');
      process.exitCode=1;
    }
  }
}
module.exports={snapshot,build,publish};
