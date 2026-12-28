'use strict';
// Local-only projection, using a fixed set of paths and reviewed source rows.
const fs = require('node:fs');
const path = require('node:path');
const {createHash, randomBytes} = require('node:crypto');
const sha = text => createHash('sha256').update(text).digest('hex');
const reviewed = 'rulesets/Sources/Privacy_Reviewed.list';
const privacy = 'rulesets/AdBlock/AdBlock_Privacy';
const privacyRule = /AdBlock_Privacy(?:_\d+)?\.list/i;
const product = '🚫 Universal Ad-Blocking Rules Dependency Component PROMAX (Kali-style).sgmodule';
const groups = [
  ['x-creative','X / Twitter','广告','静态素材与广告接口', [9,10], '可能影响广告内容与活动页面。', [6,8]],
  ['x-auction','X / Twitter','广告','广告竞价', [29], '可能影响广告竞价请求。', [26]],
  ['tt-creative','TikTok','广告','广告投放', [13], '可能影响广告页面。', [6]],
  ['tt-analytics','TikTok','统计','区域统计', [12], '可能影响使用情况统计和问题定位。', [6]],
  ['reddit-events','Reddit','统计','事件上报', [11], '可能影响事件统计和故障定位。', [6]],
  ['amazon-creative','Amazon','广告','移动广告', [19,31], '可能影响移动广告内容。', [17,26]],
  ['weibo-ads','微博','广告','广告策略', [23], '可能影响广告位与推广活动。', [22], '01'],
  ['red-creative','小红书','广告','广告图片 · AL 和备用线路', [37,38], '只涵盖这两个素材域名。QC 线路由另一分类管理。', [36], '04'],
  ['twitch-analytics','Twitch','统计','使用情况统计', [43], '可能减少播放器的诊断信息。', [42], '01'],
  ['notion-analytics','Notion','统计','使用情况统计', [44], '可能减少问题定位信息。', [42], '01'],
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
function checkClassic(module, client, files) {
  const rules = ruleSection(module);
  const raw = 'https://raw.githubusercontent.com/nowaytouse/script_hub/master/';
  const cdn = 'https://cdn.jsdelivr.net/gh/nowaytouse/script_hub@master/';
  const expected = files.flatMap(name => {
    const bind = url => 'RULE-SET,' + url + name + ',REJECT,extended-matching,pre-matching,update-interval=86400,no-resolve';
    return client === 'surge' ? [
      '#!REQUIREMENT "\'{{{HubSource}}}\'!=\'CDN\'" ' + bind(raw),
      '#!REQUIREMENT "\'{{{HubSource}}}\'==\'CDN\'" ' + bind(cdn),
    ] : [bind(raw)];
  });
  const actual = rules.filter(r => privacyRule.test(r));
  requireReview(actual.join('\n') === expected.join('\n'), 'client binding');
  const special = rules.filter(r => /REJECT-(?:NO-)?DROP/i.test(r)).join('\n');
  requireReview(sha(special) === '19f391fca5c446e3a2e78d00538f4c66641a2f50a043383a552712060a3617a3',
    'DROP / NO-DROP policy changed');
}
const webGuard = "NOT ('{{{HubRules}}}' MATCHES '^N[01]{11}$')";
const snapshotKeys = 'apps ads pcdn privacy tracking security intel drop ports anti ultimate'.split(' ');
// The page never evaluates module JavaScript. Compile only the reviewed Rules
// branch and require the Raw and CDN rows to describe the very same actions.
function checkStudio(studio) {
  const full = '#!REQUIREMENT "\'{{{HubMode}}}\'==\'Full\' OR \'{{{HubMode}}}\'==\'Lite\'" ';
  const raw = '#!REQUIREMENT "\'{{{HubSource}}}\'!=\'CDN\'" ';
  const cdn = '#!REQUIREMENT "\'{{{HubSource}}}\'==\'CDN\'" ';
  const paired = ruleSection(studio).filter(row=>row && !row.startsWith(full));
  const rows = [], snapshots = [];
  for (let i=0; i<paired.length; i+=2) {
    const [web,native]=[paired[i],paired[i+1]];
    const channel=[raw,cdn].find(c=>web.startsWith(c.slice(0,-2)+' AND '));
    const start=channel ? channel.slice(0,-2)+' AND ' : '#!REQUIREMENT "';
    const head=start+webGuard+'" ';
    requireReview(web.startsWith(head) && native?.startsWith(start), 'unpaired Studio snapshot');
    rows.push((channel||'')+web.slice(head.length));
    snapshots.push(native.slice(start.length));
  }
  const start = studio.indexOf('\n[Ruleset Script Hub Studio action ');
  const inline = studio.slice(start).trim();
  // Pin the entire gated program, including both source variants, exclusions
  // and action sets. A future matcher or priority change requires review.
  requireReview(sha(rows.join('\n'))==='934541a4fc8838bb24dbdb8eb75298d2cb3bee4718a7241bd87f2ea0e55da600' &&
    sha(inline)==='04df752dca58a116fb0412ddd00ba672e2ea3e6c4c4ea7479e6ef26550dbbbe3',
    'Studio rule gates or action groups changed');
  const layers = {
    apps:'应用规则', ads:'广告', privacy:'隐私追踪', tracking:'CNAME 追踪', anti:'Anti-AD',
    security:'安全与 HTTPDNS', intel:'威胁情报', ultimate:'综合防护', pcdn:'PCDN',
    ports:'端口限制', drop:'Spamhaus 风险网段',
  };
  const rules = [];
  for (let i=0;i<rows.length;i++) {
    let row = rows[i];
    if(row.startsWith(raw)){
      row = row.slice(raw.length);
      requireReview(rows[++i]===cdn+row.replaceAll('https://raw.githubusercontent.com/nowaytouse/script_hub/master/',
        'https://cdn.jsdelivr.net/gh/nowaytouse/script_hub@master/'),'source pair mismatch');
    }
    const match = /^AND,\((.+),\(SCRIPT,PROMAX Studio ([a-z]+)\)\),(REJECT(?:-(?:NO-)?DROP)?)$/.exec(row);
    requireReview(match && Object.hasOwn(layers,match[2]),'unknown Studio gate');
    const [,terms,owner,action] = match;
    // Only remove the last gate. Parentheses inside OR and NOT must remain
    // grouped. A top-level matcher takes the policy before its options.
    let depth=0, multiple=false;
    for (const ch of terms) {
      if(ch==='(') depth++;
      if(ch===')') depth--;
      if(ch===',' && !depth) multiple=true;
      requireReview(depth>=0,'unbalanced matcher');
    }
    requireReview(!depth && terms.startsWith('(') && terms.endsWith(')') &&
        !/SCRIPT,|pre-matching/i.test(terms),'unsupported conditional');
    let rule;
    if(multiple) rule='AND,('+terms+'),'+action;
    else {
      const term=terms.slice(1,-1);
      if(term.startsWith('OR,')) rule=term+','+action;
      else {
        const [type,value,...options]=term.split(',');
        requireReview(['DOMAIN','DOMAIN-SUFFIX','DOMAIN-WILDCARD','DEST-PORT','IN-PORT','RULE-SET','URL-REGEX'].includes(type) &&
          value && !/[()]/.test(value),'unsupported native matcher');
        if ((owner==='ports' && type==='DEST-PORT' && action==='REJECT') ||
            (owner==='pcdn' && type==='DOMAIN-WILDCARD' && action==='REJECT-NO-DROP')) {
          options.push('pre-matching');
        }
        rule=[type,value,action,...options].join(',');
      }
    }
    // Compare both published alternatives to this independent projection.
    const bit=snapshotKeys.indexOf(owner);
    const predicate="'{{{HubRules}}}' MATCHES '^N[01]{"+bit+"}1[01]{"+(10-bit)+"}$'"+'" ';
    const pairedSource=rows[i].startsWith(cdn);
    requireReview(bit>=0 && snapshots[i-Number(pairedSource)]===predicate+rule &&
      (!pairedSource || snapshots[i]===predicate+rule.replaceAll('https://raw.githubusercontent.com/nowaytouse/script_hub/master/',
        'https://cdn.jsdelivr.net/gh/nowaytouse/script_hub@master/')), 'Studio snapshot action or switch changed');
    rules.push({owner,action,rule});
  }
  const sets=inline.split(/\n(?=\[Ruleset )/).map(body=>({
    name:body.slice(9,body.indexOf(']')),body:body.trimEnd(),
  }));
  const groups=Object.entries(layers).map(([id,label])=>{
    const selected=rules.filter(r=>r.owner===id);
    requireReview(selected.length,'empty Studio category');
    const actions=[...new Set(selected.map(r=>r.action))];
    return {id,label,count:selected.length,actions};
  });
  const masks=new Set(Array.from(rows.join('\n').matchAll(/rulesets\/Studio\/(AdBlock_\w+_Exceptions\.list),/g), m=>m[1]));
  return {masks,native:{rules,sets,groups}};
}
// The allowlist covers both behavioral evidence and the reviewed program.
// Never trust a candidate's own license string or evaluate a fetched script.
function placements(read,products,choices,layers) {
  const {planFor,overlap,reviewedBinding,addsMitm}=require('./placements.cjs');
  const asset='modules/source/scripts/hub-placements.js';
  const manifest=read('modules/source/placements.json'), program=read(asset);
  requireReview(sha(manifest)==='29a096dc82ffeb34e7d61ee927fc319bb91bcd5644a6043259145ce1eeed5c5c' &&
    sha(program)==='ccd88ec3ab555735787e764a096387b07629ed45313b7719dc38aadf9f1d76b7' &&
    program.includes('\n'+read('tools/studio-review/adapter.js')+'\n'),'placement rights, fixtures or runtime changed');
  const {schema,origins,placements:items}=JSON.parse(manifest);
  const plans=JSON.parse(program.match(/^const plans = (.*);$/m)[1]);
  const raw='https://raw.githubusercontent.com/nowaytouse/script_hub/master/';
  const cdn='https://cdn.jsdelivr.net/gh/nowaytouse/script_hub@master/';
  requireReview(schema===1 && items.length && items.length===Object.keys(plans).length,'placement catalog');
  const entries=items.map(({source,liteSource,evidence,...x},i)=>{
    const proof=origins[evidence], plan=planFor(x);
    requireReview(origins[source[0]] && (!liteSource || origins[liteSource[0]]?.license==='identifier-only'),'unknown binding source');
    requireReview(JSON.stringify(plan)===JSON.stringify(plans[x.id]) &&
      !items.slice(0,i).some(other=>overlap(x,other)) &&
      ![...choices,...layers].some(g=>x.id===g.id || g.rows?.some(r=>x.host===r.host)),'conflicting placement');
    const row=reviewedBinding({...x,proof},sha(program));
    return {...x,proof,row};
  });
  for(const [kind,product] of products){
    const mode=kind==='studio'?"=='Full'":"!='Lite'";
    const expected=entries.flatMap(({row})=>kind==='rs'?[row]:['!=','=='].map(op=>
      '#!REQUIREMENT "\'{{{HubSource}}}\''+op+'\'CDN\' AND \'{{{HubMode}}}\''+mode+'" '+
      (op==='!='?row:row.replace(raw,cdn))));
    const lines=product.split('\n'), actual=lines.filter(l=>l.includes('Hub placement ') || l.includes(asset));
    const script=product.split('[Script]\n')[1]?.split('\n[')[0];
    requireReview(actual.length===expected.length && expected.every(l=>actual.includes(l) && script?.includes(l)),
      'missing, widened or duplicated '+kind+' placement');
    const hosts=lines.filter(l=>l.includes('hostname = %APPEND% ') && (kind==='rs'||l.includes("'{{{HubMode}}}'"+mode)));
    requireReview(hosts.length===1,'ambiguous MITM scope');
    const matchers=hosts[0].split('%APPEND% ')[1].split(/,\s*/).map(h=>({
      on:!h.startsWith('-'), re:new RegExp('^'+h.replace(/^-/,'').replace(/[^\w*?.-]/g,'_')
        .replaceAll('.','\\.').replaceAll('*','.*').replaceAll('?','.')+'$','i'),
    }));
    requireReview(entries.every(e=>{
      const first=matchers.find(m=>m.re.test(e.host));
      return addsMitm(e)?first?.on:e.http && !first;
    }),'unexpected MITM scope');
  }
  return entries;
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
  const shards = catalog.shards.filter(r => r.category === 'Privacy' || privacyRule.test(r.file) || r.file === extra);
  // The separate Sogou process/user-agent shard is never a domain export.
  const companion = shards.pop();
  requireReview(shards.length && shards.length < 100 && companion?.file===extra && companion.category==='Privacy' &&
    companion.rule_count===5 && sha(read(extra))==='95883a49279c66a342d53d4f897ecc6043816c2ebd7c759eaa462b16418890c5',
    'unsupported Privacy companion shard');
  const exact = new Map(), suffixes = new Set();
  const files = shards.map((shard,i) => {
    const file = privacy + (shards.length === 1 ? '' : '_' + String(i+1).padStart(2,'0')) + '.list';
    requireReview(shard.file===file && shard.category==='Privacy' && shard.shard_index===i+1, 'inactive Privacy shard');
    const body = read(file);
    const rows = listed(body);
    const lines = body.split('\n');
    requireReview(shard.rule_count===rows.length && lines[2]==='# Category-Key: Privacy' &&
      lines[3]==='# Shard: '+(i+1)+'/'+shards.length, 'Privacy header mismatch');
    for(const [n,rule] of lines.entries()) {
      if(!rule || rule.startsWith('#')) continue;
      const [kind,name,...options] = rule.split(',');
      requireReview(['DOMAIN','DOMAIN-SUFFIX'].includes(kind) && name && !options.length, 'unexpected Privacy matcher');
      const key=name.toLowerCase().replace(/\.$/,'');
      if(kind==='DOMAIN-SUFFIX') {
        requireReview(!suffixes.has(key),'duplicate Privacy suffix');
        suffixes.add(key);
      } else {
        requireReview(!exact.has(key),'duplicate Privacy destination');
        exact.set(key,{rule,file,compiled:n+1});
      }
    }
    return file;
  });
  const expectedMasks = new Map();
  const choices = groups.map(([id,service,purpose,label,lines,risk,refs,mask]) => {
    const sources = refs.map(n => manual[n-1].slice(2));
    requireReview(sources.length && sources.every(u=>u.startsWith('https://')), 'missing attribution');
    const members = lines.map(line=>{
      const rule = manual[line-1];
      const host = rule.split(',')[1];
      const labels = host.split('.');
      requireReview(rule==='DOMAIN,'+host && exact.get(host)?.rule===rule &&
        !labels.some((_,i)=>suffixes.has(labels.slice(i).join('.'))), 'missing or widened exact host');
      const {file,compiled}=exact.get(host);
      if(mask) expectedMasks.set(host,'AdBlock_Advertising_'+mask+'_Exceptions.list');
      return {line,host,file,compiled};
    });
    return {id,service,purpose,label,risk,sources,legacy:!mask,owner:'privacy',scope:'exact-host',policy:'REJECT',rows:members};
  });
  // The compact export cannot reconstruct arbitrary intersections. A change
  // to the reviewed special-action set must never fall through to REJECT.
  const rs=read('modules/flclash-rs/head_expanse/github/'+product);
  const products=[['rs',rs]];
  checkClassic(rs,'rs',files);
  let native,masks;
  for(const prefix of ['github/','']) {
    const classic=read('modules/surge/head_expanse/'+prefix+product);
    const studio=read('modules/surge/studio/'+prefix+'PROMAX-Studio.sgmodule');
    checkClassic(classic,'surge',files);
    ({masks,native}=checkStudio(studio));
    products.push(['classic',classic],['studio',studio]);
  }
  const apps=placements(read,products,choices,native.groups);
  requireReview(masks.size===5,'exception inventory');
  const hosts=choices.flatMap(g=>g.rows.map(r=>r.host));
  for(const mask of masks){
    const body=read('rulesets/Studio/'+mask);
    for(const row of listed(body)){
      const [kind,name,...other]=row.split(',');
      requireReview(['DOMAIN','DOMAIN-SUFFIX'].includes(kind) && !other.length &&
        name && name.length <= 254 && name.replace(/\.$/,'').split('.').every(
          label => /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/i.test(label)), 'unknown exception');
      const key=name.toLowerCase().replace(/\.$/,'');
      // A reviewed, exact exclusion from Advertising keeps Privacy as owner.
      // A new overlap, a suffix, or a moved mask still stops the export.
      if(kind==='DOMAIN' && expectedMasks.get(key)===mask && name===key &&
          body.startsWith('# Studio: explicit owners outside ads\n')) expectedMasks.delete(key);
      else requireReview(!hosts.some(h=>h===key || (kind==='DOMAIN-SUFFIX' && h.endsWith('.'+key))), 'overlapping exception');
    }
  }
  requireReview(!expectedMasks.size,'missing ownership exclusion');
  return {groups:choices,native,placements:apps,source:reviewed,inputs,version:sha(JSON.stringify(inputs))};
}
// Inventory the *bindings* clients receive, independently of licensing and
// upstream health. Report only public GitHub identities, never arguments.
function inventory(root) {
  const claims=new Map([
    ['fmz200/wool_scripts','GPL-3.0'],['zirawell/R-Store','GPL-3.0'],
    ['app2smile/rules','MIT'],['Sliverkiss/QuantumultX','MIT'],
    ['Biliverse/ADBlock','Apache-2.0'],['VenenoSix24/Ivy-Script','AGPL-3.0'],
  ]);
  function scripts(text,mode) {
    const entries=new Map();
    for(const line of text.split('[Script]\n')[1].split('\n[')[0].split('\n')) {
      const url=line.match(/\bscript-path=([^,\s]+)/)?.[1];
      if(!url || line.startsWith('#') && !line.startsWith('#!REQUIREMENT '))continue;
      if(line.startsWith('#!REQUIREMENT ')) {
        const tests=line.split('"')[1].split(' AND ').map(check=>{
          if(check===webGuard && line.includes(' = type=rule,')) return true;
          const m=/^'\{\{\{(HubSource|HubMode)\}\}\}'(==|!=)'(CDN|Full|Lite|Rules)'$/.exec(check);
          requireReview(m,'unknown script guard');
          return ((m[1]==='HubSource'?'Raw':mode)===m[3])===(m[2]==='==');
        });
        if(!tests.every(Boolean))continue;
      }
      const m=/^https:\/\/(?:raw\.githubusercontent\.com|github\.com)\/([\w.-]+\/[\w.-]+)\/([\w.%/@+-]+)(?:\?v=[a-f0-9]{16})?$/.exec(url);
      requireReview(m,'unidentified script origin');
      const [,repo,name]=m, local=repo==='nowaytouse/script_hub';
      const kind=!local?'upstream':/\/(?:github_com|raw_githubusercontent_com|kelee_one)_/.test(name)?'mirror':'hub';
      const item=entries.get(url)||{url,repo,kind,repositoryClaim:claims.get(repo)||null,bindings:0};
      item.bindings++;
      entries.set(url,item);
    }
    const items=[...entries.values()], counts=list=>({
      urls:list.length,bindings:list.reduce((n,i)=>n+i.bindings,0),
    });
    return {...counts(items),external:counts(items.filter(i=>i.kind==='upstream')),
      mirrors:counts(items.filter(i=>i.kind==='mirror')),items};
  }
  const studio=file(root,'modules/surge/studio/github/PROMAX-Studio.sgmodule');
  const classic=file(root,'modules/surge/head_expanse/github/'+product);
  return {scope:'Published Raw bindings. Repository claims do not grant redistribution rights.',
    studio:Object.fromEntries(['Rules','Lite','Full'].map(m=>[m,scripts(studio,m)])),
    classic:scripts(classic,'Full'),rs:scripts(file(root,'modules/flclash-rs/head_expanse/github/'+product),'Full')};
}
function build(root) {
  const state = JSON.stringify(snapshot(root)).replaceAll('<','\\u003c');
  const program=['core.cjs','placements.cjs','adapter.js'].map(f=>file(__dirname,f)).join('\n');
  const script = program+'\nconst review = '+state+';\n'+file(__dirname,'view.js');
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
  if(process.argv.length===3 && process.argv[2]==='--inventory') {
    console.log(JSON.stringify(inventory(path.resolve(__dirname,'../..')),null,2));
  } else if (process.argv.length!==4 || process.argv[2]!=='--out') {
    console.error('Usage: node tools/studio-review/build.cjs --inventory | --out NEW.html');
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
module.exports={snapshot,build,publish,inventory};
