const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const script = new vm.Script(fs.readFileSync('modules/source/scripts/promax-studio.js', 'utf8'));
const origin = 'http://promax.studio.invalid';
const gate = new vm.Script(fs.readFileSync('modules/source/scripts/promax-gate.js', 'utf8'));
const types = 'apps ads pcdn privacy tracking security intel drop ports anti ultimate'.split(' ');
const studio = fs.readFileSync('modules/surge/studio/github/PROMAX-Studio.sgmodule','utf8');

// Evaluate the published switches independently of the Rust serializer.
function profile(text, mode, source, HubRules='Web') {
  const vars = {HubMode:mode, HubSource:source, HubRules};
  return text.replace(/\{\{\{(\w+)\}\}\}/g, (_,name) => vars[name]).split('\n').map(line => {
    const m = line.match(/^#!REQUIREMENT "([^"]+)" (.+)$/);
    if (!m) return line;
    const enabled = m[1].split(' OR ').some(group => group.split(' AND ').every(test => {
      const mask=test.match(/^(NOT \()?'([^']*)' MATCHES '([^']+)'\)?$/);
      if(mask) return new RegExp(mask[3]).test(mask[2])!==!!mask[1];
      const [,a,op,b] = test.match(/^'([^']+)'(==|!=)'([^']+)'$/);
      return (a === b) === (op === '==');
    }));
    return enabled ? m[2].replace(/^""(.*)""$/, '"$1"') : '';
  }).filter(line=>line && !line.startsWith('#')).join('\n');
}

const stage = id => '(RULE-SET,Script Hub Studio action '+String(id).padStart(2,'0')+',extended-matching,no-resolve)';
const skip = id => ',(NOT,('+stage(id)+'))';
const union = list => list.length===1 ? list[0] : '(OR,('+list.join(',')+'))';
const refinement = row => row.startsWith('AND,((RULE-SET,Script Hub Studio action ');

function operands(body) {
  const result = [];
  let depth=0, from=0;
  for (let i=0; i<body.length; ++i) {
    if (body[i]==='(') ++depth;
    if (body[i]===')') --depth;
    assert.ok(depth>=0 && depth<=10);
    if (!depth && body[i]===',') {result.push(body.slice(from,i)); from=i+1;}
  }
  assert.equal(depth,0);
  result.push(body.slice(from));
  return result;
}

// Recover individual owner predicates for the existing one-owner, peer and
// extension checks. Check the full ordered exclusions independently below.
function baseRules(text) {
  return text.split('\n').flatMap(row => {
    if (!row.startsWith('AND,((')) return [row];
    if (!row.includes('(SCRIPT,PROMAX Studio ') || refinement(row)) return [];
    const m = row.match(/^AND,\((.+),(\(SCRIPT,PROMAX Studio \w+\))\),REJECT$/);
    if (!m || !m[1].includes('Script Hub Studio action ')) return [row];
    const [scope] = operands(m[1]);
    const entries = scope.startsWith('(OR,(') ? operands(scope.slice(5,-2)) : [scope];
    return entries.map(x=>'AND,('+(x.startsWith('(AND,(')?x.slice(6,-2):x)+','+m[2]+'),REJECT');
  });
}

// Classify the actual published rows independently of the Rust projection.
// This also covers shards whose Studio subset differs from the classic one.
const eligibility = new Map();
function phase(url) {
  const file = new URL(url).pathname.match(/\/(rulesets\/(?:AdBlock|Studio)\/[\w-]+\.list)$/)?.[1];
  assert.ok(file, 'unexpected ruleset URL');
  if (!eligibility.has(file)) {
    const rows = fs.readFileSync(file,'utf8').split(/\r?\n/).filter(s=>s && !s.startsWith('#'));
    assert.ok(rows.length);
    const allowed = /^(?:DOMAIN(?:-SUFFIX|-WILDCARD|-KEYWORD)?|IP-CIDR6?|IP-ASN|GEOIP|DEST-PORT|SRC-PORT),/;
    eligibility.set(file,{
      pre: rows.every(row=>allowed.test(row)),
      ports: rows.filter(row=>/^(?:DEST|SRC)-PORT,/.test(row)),
    });
  }
  return eligibility.get(file);
}

test('classic pre-matching follows every shard member and preserves independent port decisions', () => {
  for (const prefix of ['','github/']) {
    const dir = 'modules/surge/head_expanse/'+prefix;
    const text = fs.readFileSync(dir+fs.readdirSync(dir).find(name=>name.includes('PROMAX')),'utf8');
    for (const source of ['Raw','CDN']) for (const mode of ['Full','Lite','Rules']) {
      const rows = profile(text,mode,source).split('\n');
      let early=0, late=0;
      for (const row of rows) {
        const m = row.match(/^RULE-SET,(https:[^,]+\/rulesets\/AdBlock\/[^,]+),REJECT,(.+)$/);
        if (!m) continue;
        const {pre,ports}=phase(m[1]);
        assert.equal(m[2].split(',').includes('pre-matching'),pre,m[1]);
        if (pre) early++;
        else {
          late++;
          for (const port of ports) {
            assert.deepEqual(rows.filter(line=>line.startsWith(port+',')),[port+',REJECT,pre-matching']);
          }
        }
      }
      assert.ok(early && late, source+' '+mode);
    }
  }
});

test('Studio carries every native ASN and country decision and preserves the standalone SYN phase', () => {
  for (const prefix of ['','github/']) {
    const head = 'modules/surge/head_expanse/'+prefix;
    const dir = 'modules/surge/studio/'+prefix;
    const read = name => fs.readFileSync(dir+'PROMAX-'+name+'.sgmodule','utf8');
    const input = fs.readFileSync(head+fs.readdirSync(head).find(p=>p.includes('PROMAX')),'utf8');
    const policy = /^(?:IP-ASN|GEOIP),/;
    for (const channel of ['Raw','CDN']) {
      const base = profile(input,'Full',channel).split('\n');
      const expected = [];
      let verdict;
      for (const line of base) {
        if (line.startsWith('[')) {
          verdict = line.startsWith('[Ruleset ') && base.find(x=>x.startsWith('RULE-SET,'+line.slice(9,-1)+','));
        } else if (policy.test(line)) {
          if (verdict) {
            const [, , action, resolve, phase] = verdict.split(',');
            assert.equal(resolve,'no-resolve');
            assert.equal(phase,'pre-matching');
            assert.match(line,/,no-resolve$/);
            expected.push(line.replace(',no-resolve',','+action+',no-resolve,pre-matching'));
          } else expected.push(line);
        }
      }
      assert.ok(expected.some(row=>row.startsWith('IP-ASN,')));
      const extract = (name,mode)=>profile(read(name),mode,channel).split('\n').filter(row=>policy.test(row));
      for (const mode of ['Full','Lite']) {
        assert.deepEqual(extract('Studio',mode),expected);
        assert.deepEqual(extract('Studio-'+mode,mode),expected);
      }
      for (const mode of ['Rules','Unknown']) assert.deepEqual(extract('Studio',mode),[]);
      const early=rows=>rows.filter(line=>/^(DEST|SRC)-PORT,.*,pre-matching$/.test(line)).sort();
      const ports=early(base);
      assert.ok(ports.includes('DEST-PORT,7680,REJECT,pre-matching'));
      assert.deepEqual(early(profile(read('ports'),'Rules',channel).split('\n')),ports);
      assert.ok(profile(read('Studio'),'Rules',channel).split('\n').filter(s=>s.includes('(SCRIPT,')).every(s=>!s.includes('pre-matching')));
    }
  }
});

test('native ports preserve the early decision without promoting unrelated gates', () => {
  for (const source of ['Raw','CDN']) {
    for (const mode of ['Rules','Lite','Full']) {
      const select = bits => profile(studio,mode,source,'N'+bits).split('\n');
      const ports = rows => rows.filter(row=>row.startsWith('DEST-PORT,') && row.endsWith(',pre-matching'));
      const early = ['DEST-PORT,7680,REJECT,pre-matching'];
      assert.deepEqual(ports(select('11111111111')),early);
      assert.deepEqual(ports(select('00000000100')),early);
      assert.deepEqual(ports(select('11111111011')),[]);
      assert.deepEqual(ports(select('00000000000')),[]);
      assert(ports(profile(studio,mode,source).split('\n')).length===0);
    }
  }
});

test('only reviewed peer families inherit Classic NO-DROP when PCDN is selected', () => {
  const dir='modules/surge/head_expanse/github/';
  const classic=fs.readFileSync(dir+fs.readdirSync(dir).find(s=>s.includes('PROMAX')),'utf8');
  const names=['p2pchunk-','p2plive-','dyp2p-','p2p-'].map(prefix=>prefix+'*.douyucdn.cn');
  const tails=['-p2p.pull.yximgs.com','-p2p-v2.pull.yximgs.com'];
  names.push(...tails.map(tail=>'*'+tail));
  const patterns=rows=>rows.filter(l=>l.startsWith('DOMAIN-WILDCARD,')).sort();
  const expected=names.map(name=>'DOMAIN-WILDCARD,'+name+',REJECT-NO-DROP,extended-matching,pre-matching').sort();
  for(const source of ['Raw','CDN']) {
    const published=profile(classic,'Full',source).split('\n');
    assert.ok(expected.every(s=>published.includes(s.replace('DOMAIN-WILDCARD,*-','DOMAIN-KEYWORD,-'))));
    const standalone=fs.readFileSync('modules/surge/studio/github/PROMAX-pcdn.sgmodule','utf8');
    assert.deepEqual(patterns(profile(standalone,'Rules',source).split('\n')),expected);
    for(const mode of ['Rules','Lite','Full']) {
      const from = bits=>patterns(profile(studio,mode,source,'N'+bits).split('\n[Rule]\n')[1].split('\n[')[0].split('\n'));
      assert.deepEqual(from('00100000000'),expected);
      assert.deepEqual(from('11111111111'),expected);
      assert.deepEqual(from('11011111111'),[]);
      const gates=profile(studio,mode,source).split('\n').filter(l=>l.startsWith('AND,((DOMAIN-WILDCARD,'));
      assert.deepEqual(gates.sort(),names.map(name=>'AND,((DOMAIN-WILDCARD,'+name+',extended-matching),(SCRIPT,PROMAX Studio pcdn)),REJECT-NO-DROP').sort());
    }
  }
});

test('Kuaishou pull rules stop at the authority and shared providers cannot vote again', () => {
  const rows=profile(studio,'Full','Raw','N11111111111').split('\n[Rule]\n')[1].split('\n[')[0].split('\n');
  const globs=rows.filter(row=>row.startsWith('DOMAIN-WILDCARD,') && row.includes('.pull.yximgs.com,'))
    .map(row=>new RegExp('^'+row.split(',')[1].replaceAll('.','\\.').replaceAll('*','.*')+'$'));
  assert.equal(globs.length,2);
  const match=host=>globs.some(re=>re.test(host));
  for(const h of ['edge-p2p.pull.yximgs.com','a.edge-p2p-v2.pull.yximgs.com']) assert.ok(match(h));
  for(const h of ['pull.yximgs.com','cdn.pull.yximgs.com','edge-p2p.download.yximgs.com',
    'edge-p2p.pull.yximgs.com.example','p2pupdate.gamedl.qq.com','stun2.douyucdn.cn']) assert.ok(!match(h));
  // A negated extended-matching peer name can also mask an unrelated
  // blocked SNI. Split these providers during compilation, never at runtime.
  for (const line of baseRules(profile(studio,'Rules','Raw'))) {
    const path=line.match(/^AND,\(\(RULE-SET,https:.*?\/master\/(rulesets\/[^,]+)/)?.[1];
    if (!path || !/Studio (ads|anti|ultimate)\)/.test(line)) continue;
    assert.ok(!line.includes('pull.yximgs.com'),path);
    for (const row of fs.readFileSync(path,'utf8').split('\n')) {
      if (!row.includes('.pull.yximgs.com')) continue;
      const [kind,host]=row.split(',');
      if (kind==='DOMAIN' || kind==='DOMAIN-SUFFIX') assert.ok(!match(host),row);
    }
  }
});

test('Studio limits every explicit action to one enabled scope and never retries it as plain REJECT', () => {
  const dir = 'modules/surge/head_expanse/github/';
  const classic = fs.readFileSync(dir+fs.readdirSync(dir).find(name=>name.includes('PROMAX')),'utf8');
  for (const source of ['Raw','CDN']) {
    const assigned = new Set();
    const rules = profile(studio,'Rules',source).split('\n');
    for (const row of rules) {
      const m = row.match(/^AND,\(\((DOMAIN(?:-SUFFIX|-WILDCARD)?,[^,]+),extended-matching\).*?,\(SCRIPT,PROMAX Studio \w+\)\),REJECT-(?:NO-)?DROP$/);
      if (m) assigned.add(m[1]);
    }
    const groups = [];
    for (const row of profile(classic,'Full',source).split('\n')) {
      const m = row.match(/^(DOMAIN(?:-SUFFIX|-WILDCARD|-KEYWORD)?,[^,]+),(REJECT-(?:NO-)?DROP),extended-matching,pre-matching$/);
      if (!m || assigned.has(m[1])) continue;
      if (groups.at(-1)?.action!==m[2]) groups.push({action:m[2],terms:[]});
      groups.at(-1).terms.push(m[1]);
    }
    for (const owner of types) {
      const layer = fs.readFileSync('modules/surge/studio/github/PROMAX-'+owner+'.sgmodule','utf8');
      const rows = profile(layer,'Rules',source).split('\n');
      const early = [], late = [];
      for (const row of rows) {
        const m = row.match(/^((?:DOMAIN(?:-SUFFIX)?|RULE-SET),[^,]+),REJECT,(.+)$/);
        if (!m || owner==='drop') continue;
        const external=m[1].startsWith('RULE-SET,');
        const pre=!external || phase(m[1].slice('RULE-SET,'.length)).pre;
        if (external) assert.equal(m[2].split(',').includes('pre-matching'),pre,m[1]);
        (pre?early:late).push('('+m[1]+','+m[2].replace(',pre-matching','')+')');
      }
      const scopes=[[early,',pre-matching'],[late,'']].filter(([terms])=>terms.length);
      const expected = groups.flatMap(g=>scopes.map(([terms,flag])=>
        'AND,('+union(g.terms.map(t=>'('+t+',extended-matching)'))+','+union(terms)+'),'+g.action+flag));
      assert.deepEqual(rows.filter(r=>r.startsWith('AND,')),expected,owner+' '+source);
      if (expected.length) {
        const fallback=rows.findIndex(row=>/^(?:DOMAIN(?:-SUFFIX)?|RULE-SET),[^,]+,REJECT,/.test(row));
        assert.ok(rows.indexOf(expected.at(-1))<fallback);
      }
    }
    for (const mode of ['Rules','Lite','Full']) {
      const view=profile(studio,mode,source), rows=view.split('\n');
      const expectedSets=[];
      if (assigned.size) expectedSets.push('[Ruleset Script Hub Studio action 00]',...Array.from(assigned).sort());
      groups.forEach((g,i)=>expectedSets.push('[Ruleset Script Hub Studio action '+String(i+1).padStart(2,'0')+']',...g.terms));
      assert.deepEqual(rows.slice(rows.indexOf(expectedSets[0])),expectedSets);
      const scopes=new Map(), expected=[], direct=new Map();
      for (const row of baseRules(view)) {
        const literal=row.match(/^AND,\((\(DOMAIN(?:-SUFFIX|-WILDCARD)?,[^,]+,extended-matching\)).*?,\(SCRIPT,PROMAX Studio (\w+)\)\),REJECT-(?:NO-)?DROP$/);
        if(literal) {
          if (!direct.has(literal[2])) direct.set(literal[2],[]);
          direct.get(literal[2]).push(literal[1]);
        }
        const m = row.match(/^AND,\((\((?:DOMAIN(?:-SUFFIX)?|RULE-SET),.+\)),\(SCRIPT,PROMAX Studio (\w+)\)\),REJECT$/);
        if (!m || m[2]==='drop') continue;
        if (!scopes.has(m[2])) scopes.set(m[2],[]);
        scopes.get(m[2]).push(m[1].includes(',(NOT,')?'(AND,('+m[1]+'))':m[1]);
      }
      assert.ok(scopes.has('pcdn') && scopes.has('ads') && !scopes.has('ports'));
      let earlier=assigned.size ? skip(0) : '';
      groups.forEach((g,i)=>{
        for(const [owner,scope] of scopes) {
          expected.push('AND,('+stage(i+1)+earlier+','+union(scope)+',(SCRIPT,PROMAX Studio '+owner+')),'+g.action);
        }
        earlier+=skip(i+1);
      });
      for(const [owner,scope] of scopes) {
        const local=direct.has(owner)?',(NOT,('+union(direct.get(owner))+'))':'';
        const none='(NOT,('+union(groups.map((_,i)=>stage(i+1)))+'))';
        const fallback=assigned.size?'(OR,('+stage(0)+','+none+'))':none;
        expected.push('AND,('+union(scope)+local+(groups.length?','+fallback:'')+',(SCRIPT,PROMAX Studio '+owner+')),REJECT');
      }
      assert.deepEqual(rows.filter(r=>r.startsWith('AND,') && r.includes('Script Hub Studio action ')),expected);
      if (expected.length) {
        const first = rows.indexOf(expected[0]);
        assert.ok(rows.slice(0,first).every(row=>!row.startsWith('AND,') || !row.endsWith(',REJECT')));
        assert.ok(rows.slice(first).every(row=>!row.startsWith('AND,') || row.endsWith(',REJECT') || refinement(row) ||
          row==='AND,((DOMAIN,femetrics.qagr.io),(SCRIPT,PROMAX Studio privacy)),REJECT-DROP' || row.startsWith('AND,((URL-REGEX,')));
      }
    }
  }
});

test('Privacy can cover the reviewed metrics host without changing other authority decisions', () => {
  const host='femetrics.qagr.io';
  const decision='AND,((DOMAIN,'+host+'),(SCRIPT,PROMAX Studio privacy)),REJECT-DROP';
  for(const prefix of ['','github/']){
    const dir='modules/surge/head_expanse/'+prefix;
    const classic=fs.readFileSync(dir+fs.readdirSync(dir).find(name=>name.includes('PROMAX')),'utf8');
    const read=name=>fs.readFileSync('modules/surge/studio/'+prefix+'PROMAX-'+name+'.sgmodule','utf8');
    for(const channel of ['Raw','CDN']) for(const mode of ['Rules','Lite','Full']){
      const rows=profile(read('Studio'),mode,channel).split('\n');
      assert.ok(profile(classic,mode,channel).split('\n').includes('DOMAIN-SUFFIX,'+host+',REJECT-DROP,extended-matching,pre-matching'));
      const index=rows.indexOf(decision);
      assert.ok(index>rows.findLastIndex(row=>row.startsWith('AND,') && row.endsWith(',REJECT')));
      assert.ok(index<rows.findIndex(row=>row.startsWith('AND,((URL-REGEX,')));
      assert.deepEqual(rows.filter(r=>r.startsWith('AND,') && r.includes(host)),[decision]);
      assert.ok(profile(read('privacy'),mode,channel).split('\n').includes('DOMAIN,'+host+',REJECT-DROP,pre-matching'));
      const assigned=rows.slice(rows.indexOf('[Ruleset Script Hub Studio action 00]'),rows.indexOf('[Ruleset Script Hub Studio action 01]'));
      assert.ok(assigned.length>1 && !assigned.some(r=>r.includes(host)));
      const d=device();
      const [,,target,,owner,action]=rows[index].split(',');
      const rule=primary=>
        primary===target.slice(0,-1) && d.matches(owner.slice('PROMAX Studio '.length,-2)) ? action : 'NEXT';
      assert.equal(rule(host),'NEXT');
      assert.equal(d.invoke('/apply',{ultimate:true}).status,200);
      assert.equal(rule(host),'NEXT');
      assert.equal(d.invoke('/apply',{privacy:true}).status,200);
      assert.equal(rule(host),'REJECT-DROP');
      for(const near of ['qagr.io','api.qagr.io','child.'+host,host+'.example']) assert.equal(rule(near),'NEXT');
    }
  }
});

test('reviewed URL decisions keep Classic order, switch ownership and neighbouring traffic', () => {
  const probes = [
    ['apps','https://sch.line.me/api/v1/ads','https://sch.line.me/api/v1/ads-help'],
    ['apps','https://w.line.me/adp/api/ad/v1/banner','https://w.line.me/adp/api/chat/v1/list'],
    ['apps','https://scdn.line-apps.com/lan/document/pageEvent/line/ios/one',
      'https://scdn.line-apps.com/lan/document/login/line/ios/one'],
    ['privacy','http://api-cloudim.api.weibo.com/v1/log/send','http://api-cloudim.api.weibo.com/v1/login/send'],
  ];
  for (const prefix of ['','github/']) {
    const dir = 'modules/surge/head_expanse/'+prefix;
    const classic = fs.readFileSync(dir+fs.readdirSync(dir).find(name=>name.includes('PROMAX')),'utf8');
    const get = name=>fs.readFileSync('modules/surge/studio/'+prefix+'PROMAX-'+name+'.sgmodule','utf8');
    for (const channel of ['Raw','CDN']) for (const mode of ['Rules','Lite','Full']) {
      const old = profile(classic,mode,channel).split('\n');
      const rows = profile(get('Studio'),mode,channel).split('\n');
      const rules = rows.filter(r=>r.startsWith('AND,((URL-REGEX,'));
      assert.equal(rules.length,probes.length);
      // If the destination ASN is already known, the earlier native REJECT
      // must still win over a matching Weibo log URL with a DROP action.
      const classicAsn=old.indexOf('IP-ASN,1012,no-resolve');
      assert.ok(classicAsn>0);
      const set=old.slice(0,classicAsn).findLast(r=>r.startsWith('[Ruleset ')).slice(9,-1);
      const oldRule=old.indexOf('RULE-SET,'+set+',REJECT,no-resolve,pre-matching');
      assert.ok(oldRule>=0 && oldRule<old.findIndex(r=>r.startsWith('URL-REGEX,') && r.includes('cloudim')));
      const ip=rows.indexOf('IP-ASN,1012,REJECT,no-resolve,pre-matching');
      if (mode==='Rules') assert.equal(ip,-1);
      else assert.ok(ip>=0 && ip<rows.indexOf(rules[0]));
      assert.ok(rows.indexOf(rules.at(-1))<rows.indexOf('[URL Rewrite]'));
      assert.ok(rows.indexOf(rules[0])>rows.findLastIndex(r=>r.startsWith('AND,') && r.endsWith(',REJECT')));
      const switches=device();
      for (const [owner,target,normal] of probes) {
        const [entry,...more]=old.filter(r=>r.startsWith('URL-REGEX,') && new RegExp(r.split(',')[1]).test(target));
        assert.equal(more.length,0);
        assert.ok(entry?.endsWith(',REJECT-DROP'),target);
        const regex = entry.split(',')[1];
        const gated='AND,((URL-REGEX,'+regex+'),(SCRIPT,PROMAX Studio '+owner+')),REJECT-DROP';
        assert.ok(rules.includes(gated));
        assert.ok(profile(get(owner),mode,channel).split('\n').includes(entry));
        assert.ok(!rows.some(row=>row.replaceAll('\\/','/')===regex.replaceAll('\\/','/')+' _ reject'));
        const action=url=>{
          for(const rule of rules) {
            const [,,pattern,,tag,policy]=rule.split(',');
            if(new RegExp(pattern.slice(0,-1)).test(url) && switches.matches(tag.slice('PROMAX Studio '.length,-2))) return policy;
          }
          return 'NEXT';
        };
        assert.equal(action(target),'NEXT');
        assert.equal(switches.invoke('/apply',{[owner]:true}).status,200);
        assert.equal(action(target),'REJECT-DROP');
        assert.equal(action(normal),'NEXT');
        assert.equal(action(target.replace(new URL(target).host,'near.example')),'NEXT');
        assert.equal(switches.invoke('/apply',{[owner]:false}).status,200);
        assert.equal(action(target),'NEXT');
      }
    }
  }
});

test('both channels keep the console independent of native Full and Lite sections', () => {
  const exact = new Set(), suffixes = new Set(), broad = [], urls = new Set();
  function index(row) {
    const [kind,host] = row.split(',');
    if (kind==='URL-REGEX') urls.add(row.slice(10).replace(/,extended-matching$/,'').replaceAll('\\/','/')+' _ reject');
    if (kind==='DOMAIN') exact.add(host);
    if (kind==='DOMAIN-SUFFIX') suffixes.add(host);
    if (kind==='DOMAIN-KEYWORD' || kind==='DOMAIN-WILDCARD') {
      const literal=host.replace(/[.+^$(){}|[\]\\]/g,'\\$&');
      broad.push(kind==='DOMAIN-KEYWORD'?literal:'^'+literal.replaceAll('*','.*').replaceAll('?','.')+'$');
    }
  }
  for (const line of baseRules(profile(studio,'Rules','Raw'))) {
    if (!line.startsWith('AND,((')) continue;
    const path=line.match(/^AND,\(\(RULE-SET,.*?\/master\/(rulesets\/[^,]+)/)?.[1];
    if (path) fs.readFileSync(path,'utf8').split('\n').forEach(index);
    else index(line.slice(6).split('),(SCRIPT,PROMAX Studio ')[0]);
  }
  const keywords = new RegExp(broad.join('|'),'i');
  function gated(host) {
    if (!host || host.startsWith('-')) return false;
    host=host.split(':')[0].toLowerCase();
    if (exact.has(host) || (!/[*?]/.test(host) && keywords.test(host))) return true;
    return host.split('.').some((_,i,a)=>suffixes.has(a.slice(i).join('.')));
  }
  function nativeOnly(line) {
    const request=line.includes(' = type=') ? line.split('pattern=')[1]?.split(',')[0].replace(/"$/,'') : line.replace(/^http-\S+ /,'').split(' ')[0];
    const host=request?.replace(/"$/,'').replaceAll('\\/','/').replaceAll('\\.','.').match(/^"?\^?http(?:s\??)?:\/\/([\w.-]+\.[a-z]+)(?=[:/$]|$)/i)?.[1];
    return !gated(host);
  }
  const drop = new (require('node:net').BlockList)();
  const family = host => host.includes(':') ? 'ipv6' : 'ipv4';
  for (const [,host,bits] of fs.readFileSync('rulesets/ThreatIntel/Spamhaus_DROP_ip.list','utf8')
    .matchAll(/^IP-CIDR6?,([^/]+)\/(\d+),/gm)) drop.addSubnet(host,Number(bits),family(host));
  function outsideDrop(row) {
    const host=row.replace(/^IP-CIDR6?,/,'').split(/[ /,]/)[0];
    return !drop.check(host,family(host));
  }
  const dir = 'modules/surge/head_expanse/github/';
  const classic = fs.readFileSync(dir + fs.readdirSync(dir).find(n=>n.includes('PROMAX') && n.endsWith('.sgmodule')),'utf8');
  const sections = text => Object.fromEntries(text.split(/^\[/m).filter(Boolean).map(chunk => {
    const [name,...rows] = chunk.trim().split('\n');
    return [name.slice(0,-1),rows.filter(row=>!row.startsWith('PROMAX Studio '))];
  }));
  for (const source of ['Raw','CDN']) for (const mode of ['Rules','Lite','Full']) {
    const output = profile(studio,mode,source);
    const ref = sections(profile(classic,mode,source));
    for (const name of ['Script','URL Rewrite','Map Local','Body Rewrite']) {
      ref[name]=ref[name].filter(nativeOnly);
    }
    ref.MITM = ref.MITM.map(row=>'hostname = %APPEND% '+row.split('%APPEND% ')[1].split(', ').filter(h=>!gated(h)).join(', '));
    ref['URL Rewrite'] = ref['URL Rewrite'].filter(row=>!urls.has(row.replaceAll('\\/','/')));
    ref['IP Rewrite'] = ref['IP Rewrite'].filter(outsideDrop);
    const actual = sections(output);
    assert.doesNotMatch(output,/device-box\\?\.onethingpcs/);
    assert.ok(actual.Rule.includes('AND,((DEST-PORT,7680),(SCRIPT,PROMAX Studio ports)),REJECT'));
    assert.ok(actual.Rule.filter(row=>row.startsWith('IP-CIDR')).every(outsideDrop));
    assert.deepEqual(actual.MITM, mode==='Rules' ? ['hostname = %APPEND% promax.studio.invalid'] :
      ref.MITM.map(row=>row+', promax.studio.invalid'));
    assert.ok(output.includes('pattern=^https?://promax\\.studio\\.invalid/'));
    for (const name of ['Script','URL Rewrite','Map Local','IP Rewrite','Body Rewrite']) {
      assert.deepEqual(actual[name],mode==='Rules'?[]:ref[name],mode+' '+source+' '+name);
    }
    if (mode!=='Rules') {
      const addon = sections(profile(fs.readFileSync('modules/surge/studio/github/PROMAX-Studio-'+mode+'.sgmodule','utf8'),mode,source));
      assert.deepEqual(addon.Rule,actual.Rule.filter(row=>/^(?:IP-CIDR6?|IP-ASN|GEOIP),/.test(row)));
      for (const name of ['Script','MITM','URL Rewrite','Map Local','IP Rewrite','Body Rewrite']) {
        assert.deepEqual(addon[name],ref[name],mode+' extension '+name);
      }
    }
    assert.equal(output.match(/^PROMAX Studio = /gm).length,1);
    assert.equal(output.match(/^PROMAX Studio \w+ = type=rule/gm).length,11);
    assert.ok(actual.Rule.every(row => row.startsWith('AND,') || (mode!=='Rules' && /^(?:IP-CIDR6?|IP-ASN|GEOIP),/.test(row))));
    if (process.env.STUDIO_CHECK_SURGE === '1') {
      const path = require('node:path');
      const temp = fs.mkdtempSync(path.join(require('node:os').tmpdir(),'studio-native-'));
      const file = path.join(temp,'studio.conf');
      try {
        fs.writeFileSync(file,output.replaceAll('%APPEND% ','').replace('[URL Rewrite]','FINAL,DIRECT\n[URL Rewrite]'));
        require('node:child_process').execFileSync('surge-cli',['--check',file]);
      } finally {
        fs.unlinkSync(file);
        fs.rmdirSync(temp);
      }
    }
  }
});

test('each original layer maps exactly once to its own switch and rejection action', () => {
  for (const source of ['Raw','CDN']) {
    const expected = types.flatMap(key => {
      const layer = fs.readFileSync('modules/surge/studio/github/PROMAX-' + key + '.sgmodule','utf8');
      return baseRules(profile(layer,'Rules',source)).slice(1)
        .map(row => key + ':' + row.replace(',pre-matching',''));
    }).sort();
    for (const mode of ['Rules','Lite','Full']) {
      const view = profile(studio,mode,source);
      const actual = baseRules(view).filter(row => row.startsWith('AND,'))
        .map(row=>row.replace(/,\(NOT,\(\((?:RULE-SET|DOMAIN(?:-SUFFIX)?),[^()]+\)\)\)/g,''))
        .map(row => row.replace(/^AND,\(\(([^,]+,[^,]+)(.*?)\),\(SCRIPT,PROMAX Studio (\w+)\)\),(.+)$/, '$3:$1,$4$2'));
      assert.deepEqual(actual.sort(), expected, source + ' ' + mode);
    }
  }
});

function device(modules = [], fail = false, fixed = 'Rules') {
  const saved = new Map();
  const logs = [];
  let failRead = false;
  const $persistentStore = {
    read(key) { if (failRead) throw new Error("storage busy"); return saved.get(key); },
    write(data,key) { if (!fail) saved.set(key,data); return !fail; }
  };
  function invoke(path, patch, overrides = {}) {
    failRead = !!overrides.failRead;
    let response;
    const headers = {'X-Studio-Request':'1', Origin:origin, 'Content-Type':'application/json'};
    script.runInNewContext({
      $argument:fixed, $persistentStore,
      $surge:{logbook(message){ if (overrides.failLogbook) throw new Error("unavailable"); logs.push(message); }},
      $request:{id:'123-456',url:origin + path, headers, method:patch ? 'POST':'GET', body:JSON.stringify(patch), ...overrides},
      $httpAPI(method, route, body, cb) {
        if (route === '/v1/requests/active') {
          assert.equal(method,'GET');
          return cb({requests:[{id:456,URL:overrides.url || origin + path,local:true,...overrides.connection}]});
        }
        if (route === '/v1/external_resources') {
          assert.equal(method,'GET');
          assert.equal(body,null);
          return cb(overrides.resourceList());
        }
        assert.equal(route, '/v1/modules');
        if (method === 'POST') {
          assert.ok(!overrides.forbidModules);
          for (const [name,enabled] of Object.entries(body)) {
            assert.match(name,/^PROMAX-Studio-(Lite|Full)$/);
            if (!fail && !overrides.failModules) modules.find(m=>m.name===name).enabled=enabled;
          }
        } else assert.equal(method,'GET');
        cb({modules});
      },
      $done(out) { assert.equal(response, undefined); response = out.response; }
    });
    assert.ok(response);
    return response;
  }
  function matches(key) {
    let result;
    gate.runInNewContext({$argument:key, $persistentStore, $done:r => { result = r.matched; }});
    return result;
  }
  return {invoke,matches,logs,setRaw: value=>saved.set('hub.promax.studio.v1',value)};
}

const {invoke} = device();
const allOn = Object.fromEntries(types.map(k=>[k,true]));
const addon = (name, enabled=false) => ({name:'PROMAX-Studio-'+name,enabled,header:{category:'PROMAX Studio'}});
test('updating a Classic subscription and installing Studio keep their own effective defaults', () => {
  const entry=require('../../modules/source/placements.json').placements.find(p=>p.id==='smzdm-ranking');
  const [before,after]=entry.fixture.map(v=>JSON.stringify(v));
  const url='https://'+entry.host+entry.path+'?page=1';
  const code=fs.readFileSync('modules/source/scripts/hub-placements.js','utf8').replaceAll('\r\n','\n');
  const revision=require('node:crypto').createHash('sha256').update(code).digest('hex').slice(0,16);
  const runtime=new vm.Script(code);
  const defaults=text=>Object.fromEntries(text.match(/^#!arguments=(.+)$/m)[1].split(',').map(x=>x.split(':')));
  function exercise(text, overrides, expected) {
    const {HubMode,HubSource}={...defaults(text),...overrides};
    const rows=profile(text,HubMode,HubSource).split('\n');
    const selected=rows.filter(row=>row.startsWith('Hub placement '+entry.id+' = '));
    assert.equal(selected.length,Number(expected));
    if (!expected) return;
    const [,pattern,id,script]=selected[0].match(/type=http-response,pattern=([^,]+),requires-body=true,max-size=131072,argument=([^,]+),script-path=(.+)$/);
    assert.equal(id,entry.id);
    assert.ok(script.endsWith('/modules/source/scripts/hub-placements.js?v='+revision));
    assert.equal(new URL(script).hostname,HubSource==='CDN'?'cdn.jsdelivr.net':'raw.githubusercontent.com');
    const hosts=rows.find(r=>r.startsWith('hostname = %APPEND% ')).split('%APPEND% ')[1].split(/,\s*/);
    assert.equal(hosts.find(h=>new RegExp('^'+h.replace(/^-/,'').replaceAll('.','\\.').replaceAll('*','.*')+'$','i').test(entry.host))?.startsWith('-'),false);
    assert.equal(new RegExp(pattern).test(url),true);
    assert.equal(new RegExp(pattern).test(url.replace(entry.path,'/login')),false);
    for (const body of [before,after]) {
      const calls=[];
      runtime.runInNewContext({$argument:id,$request:{url,method:'GET'},$response:{status:200,body},
        $done:r=>calls.push(r)},{timeout:500,contextCodeGeneration:{strings:false,wasm:false}});
      assert.equal(calls.length,1);
      assert.equal(calls[0].body,body===before?after:undefined);
    }
  }
  for (const prefix of ['','github/']) {
    const dir='modules/surge/head_expanse/'+prefix;
    const old=fs.readFileSync(dir+'🚫 Universal Ad-Blocking Rules Dependency Component PROMAX (Kali-style).sgmodule','utf8');
    const fresh=fs.readFileSync('modules/surge/studio/'+prefix+'PROMAX-Studio.sgmodule','utf8');
    assert.equal(defaults(old).HubSource,'Raw');
    assert.equal(defaults(fresh).HubSource,'Raw');
    assert.equal(defaults(old).HubMode,'Full');
    assert.equal(defaults(fresh).HubMode,'Rules');
    exercise(old,{},true);
    exercise(fresh,{},false);
    const d=device([],false,defaults(fresh).HubMode);
    assert.equal(d.invoke('/apply',allOn).status,200);
    assert.ok(types.every(d.matches));
    exercise(fresh,{},false);
    for (const HubSource of ['Raw','CDN']) {
      exercise(old,{HubSource,HubMode:'Lite'},false);
      exercise(old,{HubSource,HubMode:'Full'},true);
      exercise(fresh,{HubSource,HubMode:'Full'},true);
    }
  }
});

test('Full and every gate are independent, including when only some categories are saved', () => {
  for (const embedded of [false,true]) {
    const modules=embedded ? [] : [addon('Full')];
    const d=device(modules,false,embedded?'Full':'Rules');
    assert.equal(d.invoke('/apply',{apps:true}).status,200);
    if (!embedded) assert.equal(d.invoke('/mode',{from:'Rules',to:'Full'}).status,200);
    assert.equal(d.matches('pcdn'),false);
    const {apps,...rest}=allOn;
    assert.equal(d.invoke('/apply',rest).status,200);
    for (const key of types) {
      const result=d.invoke('/apply',{[key]:false},{forbidModules:true});
      assert.equal(result.status,200);
      const state=JSON.parse(result.body);
      assert.equal(embedded?state.mode:state.active,'Full');
      for (const k of types) assert.equal(d.matches(k),k!==key);
      assert.equal(d.invoke('/apply',{[key]:true},{forbidModules:true}).status,200);
    }
    if (!embedded) {
      assert.equal(d.invoke('/mode',{from:'Full',to:'Rules'}).status,200);
      assert.ok(types.every(d.matches));
    }
  }
});
test('failed and stale switches are not reported as successful, old Lite can only be stopped', () => {
  const modules=[addon('Lite'),addon('Full')];
  const d=device(modules);
  const change=(from,to)=>d.invoke('/mode',{from,to});
  assert.equal(change('Rules','Lite').status,400);
  assert.equal(change('Full','Rules').status,409);
  assert.equal(change('Rules','other').status,400);
  assert.equal(device().invoke('/mode',{from:'Rules',to:'Full'}).status,409);
  assert.equal(d.invoke('/mode',{from:'Rules',to:'Full'},{failModules:true}).status,409);
  assert.equal(device(modules,false,'Full').invoke('/mode',{from:'Rules',to:'Full'}).status,409);
  modules[0].enabled=true;
  assert.equal(change('Lite','Full').status,200);
  assert.deepEqual(modules.map(m=>m.enabled),[false,true]);
  modules[0].enabled=true;
  assert.equal(d.invoke('/apply',{ads:true}).status,409);
  assert.equal(change('Lite+Full','Rules').status,200);
  assert.deepEqual(modules.map(m=>m.enabled),[false,false]);
});
test('single module connects every switch and exposes the maximum preset', () => {
  const page = invoke('/');
  assert.match(page.headers['Content-Security-Policy'], /frame-ancestors 'none'/);
  new vm.Script(page.body.match(/<script>([\s\S]+)<\/script>/)[1]);
  assert.ok(page.body.includes('["全部","自定义"]') && !page.body.includes('PROMAX-ads.sgmodule'));
  const state = JSON.parse(invoke('/state').body);
  assert.deepEqual(Object.keys(state.current), types);
  assert.ok(!page.body.includes('type="password"') && !studio.includes('StudioKey'));
  assert.match(studio,/^#!category=『 🔝 Head Expanse › 首端扩域 』$/m);
  const asset = name => {
    const file = name+'.js';
    const hash = require('node:crypto').createHash('sha256')
      .update(fs.readFileSync('modules/source/scripts/'+file)).digest('hex').slice(0,16);
    return file+'?v='+hash;
  };
  assert.ok(studio.includes(asset('promax-studio')+','));
  const resources = new Set();
  for (const key of types) {
    assert.ok(studio.includes('(SCRIPT,PROMAX Studio ' + key + '))'));
    assert.ok(studio.includes('PROMAX Studio ' + key + ' = type=rule,'));
    assert.ok(studio.includes(asset('promax-gate')+',argument=' + key + ','));
  }
  for (const [,path] of baseRules(profile(studio,'Rules','Raw')).join('\n').matchAll(/RULE-SET,https:\/\/raw\.githubusercontent\.com\/nowaytouse\/script_hub\/master\/(rulesets\/[^,]+),/g)) {
    assert.ok(!resources.has(path) && fs.existsSync(path), path);
    if (path.endsWith('_Exceptions.list')) continue;
    resources.add(path);
  }
  assert.ok(resources.size > 20);
  const peers = new Set(baseRules(profile(studio,'Rules','Raw')).flatMap(row=>
    row.match(/^AND,\(\(DOMAIN(?:-SUFFIX)?,([^,]+),.+\(SCRIPT,PROMAX Studio pcdn\)/)?.[1] || []));
  assert.ok(peers.has('pcdn.yximgs.com'));
  const suffixes = new Set();
  for (const peer of peers) {
    const parts = peer.split('.');
    while (parts.length > 1) {
      suffixes.add(parts.join('.'));
      parts.shift();
    }
  }
  for (const path of resources) {
    for (const row of fs.readFileSync(path,'utf8').split('\n')) {
      if (!row.startsWith('DOMAIN')) continue;
      const [kind, host] = row.split(',');
      if ((kind === 'DOMAIN' && peers.has(host)) || (kind === 'DOMAIN-SUFFIX' && suffixes.has(host))) {
        assert.fail('PCDN is still active via ' + path + ': ' + host);
      }
    }
  }
});

test('explicit Studio hosts have one owner even with all other switches enabled', () => {
  const hosts = new Map(), broad = [], masks = new Map(), actions = [];
  const rows = file => fs.readFileSync(file,'utf8').split('\n').filter(s=>s && !s.startsWith('#'));
  function add(key,kind,host) {
    if (hosts.has(host)) assert.fail('duplicate host: '+host);
    hosts.set(host, key+(kind==='DOMAIN-SUFFIX'?'*':''));
  }
  for (const line of baseRules(profile(studio,'Rules','Raw'))) {
    const owner = line.match(/SCRIPT,PROMAX Studio (\w+)/)?.[1];
    if (!owner) continue;
    const peer = line.match(/^AND,\(\((DOMAIN(?:-SUFFIX)?),([^,)]+)/);
    if (peer && /,REJECT-(NO-)?DROP$/.test(line)) {
      actions.push([owner,peer[1],peer[2],line]);
    } else if (peer) add(owner,peer[1],peer[2]);
    const paths = Array.from(line.matchAll(/\/master\/(rulesets\/[^,]+)/g),m=>m[1]);
    if (!paths.length) continue;
    const patterns = [];
    for (const row of rows(paths[0])) {
      const [kind,host] = row.split(',');
      if (kind==='DOMAIN' || kind==='DOMAIN-SUFFIX') add(owner,kind,host);
      if (kind==='DOMAIN-KEYWORD' || kind==='DOMAIN-WILDCARD') {
        const lit=host.replace(/[.+^$(){}|[\]\\]/g,'\\$&');
        patterns.push(kind==='DOMAIN-KEYWORD'?lit:'^'+lit.replaceAll('*','.*').replaceAll('?','.')+'$');
      }
    }
    if (paths[1]) assert.ok(line.includes('(NOT,((RULE-SET,') && paths[1].endsWith('_Exceptions.list'));
    const except = new Set(paths[1]?rows(paths[1]):[]);
    if (paths[1]) {
      const parents = new Set(rows(paths[0]).filter(r=>r.startsWith('DOMAIN-SUFFIX,')).map(r=>r.split(',')[1]));
      for (const row of except) {
        if (!row.startsWith('DOMAIN,')) continue;
        const host = row.slice(7);
        for(let i=host.indexOf('.');i>=0;i=host.indexOf('.',i+1)) {
          const parent = host.slice(i+1);
          if (parents.has(parent)) masks.set(host,{parent,owner,except});
        }
      }
    }
    if (patterns.length) broad.push({owner,re:new RegExp(patterns.join('|'),'i'),except});
    else if (except.size) assert.ok(Array.from(except).every(r=>masks.get(r.slice(7))?.except===except));
  }
  // A more specific action may refine a provider only within the same switch.
  // Security also owns exact endpoints carved out of other categories.
  const seen = new Set();
  // Register a moved parent before checking refinements of its children.
  actions.sort((a,b)=>a[2].length-b[2].length);
  for (const [owner,kind,host,line] of actions) {
    const key = owner+','+kind+','+host;
    assert.ok(!seen.has(key),key);
    seen.add(key);
    const parents=host.split('.').map((_,i,a)=>a.slice(i).join('.'));
    const parent=parents.find(p=>hosts.get(p)===owner+'*');
    if (parent) {
      for (const [child,mask] of masks) {
        if (mask.parent!==parent || (child!==host && !child.endsWith('.'+host))) continue;
        assert.equal(kind,'DOMAIN-SUFFIX');
        assert.ok(line.includes('(NOT,((DOMAIN,'+child+',extended-matching)))'),line);
      }
    } else if (hosts.get(host)===owner) {
      assert.equal(kind,'DOMAIN');
    } else {
      add(owner,kind,host);
    }
  }
  assert.ok(hosts.size>100000 && broad.length);
  // The reference feed is not a mandate to block new or withdrawn endpoints.
  for (const row of rows('rulesets/AdBlock/HTTPDNS_Hijack.list')) {
    const host = row.split(',')[1];
    const labels = host.split('.');
    const tag = hosts.get(host) || labels.slice(1).map((_,i)=>hosts.get(labels.slice(i+1).join('.'))).find(t=>t?.endsWith('*'));
    if (tag) assert.match(tag,/^(security|intel)\*?$/,host);
  }
  for (const host of ['safebrowsing.g.applimg.com','api.iqiyi.com','mapi.m.jd.com']) {
    assert.ok(!hosts.has(host),host);
  }
  for (const [host,tag] of hosts) {
    for(let i=host.indexOf('.');i>=0;i=host.indexOf('.',i+1)) {
      const parent = host.slice(i+1);
      if (!hosts.get(parent)?.endsWith('*')) continue;
      const mask=masks.get(host);
      assert.ok(mask?.parent===parent && tag==='security' && mask.owner+'*'===hosts.get(parent),'unguarded suffix: '+host);
      mask.except.delete('DOMAIN,'+host);
    }
    for (const {owner,re,except} of broad) {
      if (tag!==owner && tag!==owner+'*' && (re.test(host) || tag==='pcdn*')) {
        assert.ok(except.delete((tag.endsWith('*')?'DOMAIN-SUFFIX,':'DOMAIN,')+host),owner+' shadows '+host);
      }
    }
  }
  for (const {except} of broad) assert.equal(except.size,0);
  for (const {except} of masks.values()) assert.equal(except.size,0);
});

test('all switches survive re-read and are independent in the actual gate', () => {
  const {invoke,matches} = device();
  assert.ok(types.every(k=>!matches(k)));
  assert.equal(invoke('/apply',Object.fromEntries(types.map(k=>[k,true]))).status,200);
  assert.ok(types.every(matches));
  for (const key of types) {
    assert.equal(invoke('/apply',{[key]:false}).status,200);
    for (const k of types) assert.equal(matches(k),k!==key);
    assert.equal(invoke('/apply',{[key]:true}).status,200);
  }
  assert.equal(invoke('/apply',{pcdn:false}).status,200);
  assert.equal(JSON.parse(invoke('/state').body).current.pcdn,false);
  for (const k of types) assert.equal(matches(k),k!=='pcdn');
  assert.equal(invoke('/apply',{pcdn:false}).status,409);
  assert.equal(device([],true).invoke('/apply',{ads:true}).status,409);
});

test('the console and its API stay on the same origin over HTTPS', () => {
  const secure = 'https://promax.studio.invalid';
  assert.equal(invoke('/',null,{url:secure+'/'}).status,200);
  const headers = {'X-Studio-Request':'1', Origin:origin, 'Content-Type':'application/json'};
  assert.equal(invoke('/apply',{ads:true},{url:secure+'/apply',headers}).status,403);
  headers.Origin=secure;
  assert.equal(invoke('/apply',{ads:true},{url:secure+'/apply',headers}).status,200);
});

test('bad writes and conflicting modules never enable a gate', () => {
  for (const connection of [{local:false},{local:undefined},{id:457},{URL:origin+'/other'}]) {
    const d = device();
    assert.equal(d.invoke('/apply',{ads:true},{connection}).status,403);
    assert.equal(d.matches('ads'),false);
  }
  for (const patch of [{arbitrary:true},{ads:1},{},[]]) assert.equal(invoke('/apply',patch).status,400);
  for (const headers of [{},{Origin:'https://another.invalid','X-Studio-Request':'1','Content-Type':'application/json'}]) {
    assert.equal(invoke('/apply',{ads:true},{headers}).status,403);
  }
  for (const name of ['🚫 Universal Ad-Blocking Rules (PROMAX)','PROMAX-ads']) {
    const d = device([{name, enabled:true}]);
    assert.equal(d.invoke('/apply',{ads:true}).status,409);
    assert.equal(d.matches('ads'),false);
  }
});

test('an enabled standalone export prevents stacking but a disabled export does not',()=>{
  for(const name of ['Hub • App filters','Hub • Reviewed hosts','Hub • Studio Rules']){
    for(const metadata of [{name},{name:'local-file',header:{name}}]){
      const d=device([{...metadata,enabled:true}]);
      assert.equal(d.invoke('/apply',{ads:true}).status,409);
      assert.equal(d.matches('ads'),false);
      assert.equal(device([{...metadata,enabled:false}]).invoke('/apply',{ads:true}).status,200);
    }
  }
});

test('first connection works before any switches exist', async () => {
  const page = invoke('/').body;
  const elements = {dashboard:{hidden:true}, connection:{}, connect:{}, refresh:{},
    error:{}, apply:{}, prepare:{}, download:{removeAttribute(){}}, inspect:{}, presets:{append(){}}};
  let fetched = false;
  vm.runInNewContext(page.match(/<script>([\s\S]+)<\/script>/)[1], {
    document:{getElementById:id => elements[id],createElement:()=>({})},
    AbortSignal, fetch: async path => {
      fetched = path === '/state';
      return {status:403,json:async()=>({error:'invalid'})};
    }
  });
  await new Promise(resolve=>setImmediate(resolve));
  assert.ok(fetched);
  assert.equal(elements.error.textContent,'invalid');
  assert.equal(elements.connect.disabled,false);
});


test('native snapshots select only the named gates at their original positions', () => {
  const {snapshot}=require('../../tools/studio-review/build.cjs');
  const {native}=snapshot(process.cwd());
  const other=fs.readFileSync('modules/surge/studio/PROMAX-Studio.sgmodule','utf8');
  // The offline editor derives each matcher from the Web branch independently.
  for(const mod of [studio,other]) {
    assert.match(mod,/^#!arguments=HubSource:Raw,HubMode:Rules,HubRules:Web$/m);
    for(const mode of ['Rules','Lite','Full']) for(const source of ['Raw','CDN']){
      const web=profile(mod,mode,source).split('\n');
      const script=web.find(r=>r.startsWith('PROMAX Studio = '));
      assert.ok(script.includes('argument='+mode+':Web:'+source+','));
      const flags=['N11111111111','N00000000000','N11011111000','N00000001100'];
      for(let i=0;i<types.length;i++) flags.push('N'+'0'.repeat(i)+'1'+'0'.repeat(10-i));
      for(const code of flags) {
        let pos=0;
        const expected=web.flatMap(row=>{
          if(row===script) return [row.replace('argument='+mode+':Web:','argument='+mode+':'+code+':')];
          if(/^PROMAX Studio \w+ = type=rule,/.test(row)) return [];
          if(!row.includes('(SCRIPT,PROMAX Studio ')) return [row];
          const {owner,rule}=native.rules[pos++];
          assert.ok(row.includes('(SCRIPT,PROMAX Studio '+owner+'))'));
          if(code[types.indexOf(owner)+1]!=='1') return [];
          return [source==='CDN'?rule.replaceAll('https://raw.githubusercontent.com/nowaytouse/script_hub/master/',
            'https://cdn.jsdelivr.net/gh/nowaytouse/script_hub@master/'):rule];
        });
        assert.equal(pos,275);
        const actual=profile(mod,mode,source,code);
        assert.doesNotMatch(actual,/PROMAX Studio \w+ = type=rule|SCRIPT,PROMAX Studio |promax-gate\.js/);
        assert.ok(actual===expected.join('\n'),[source,mode,code].join(' '));
      }
    }
  }
  for(const code of ['N1101111100','N11011111000x','N11011111x00','n11011111000','Off']){
    assert.ok(profile(studio,'Rules','Raw',code).replace('argument=Rules:'+code+':Raw,','argument=Rules:Web:Raw,')===
      profile(studio,'Rules','Raw'));
  }
});

test('all 2048 switch selections agree in Web, native predicates and panel readback',()=>{
  const routes=studio.split('[Rule]\n')[1].split('\n[')[0].split('\n')
    .filter(s=>s && !s.includes('HubMode') && !s.includes("=='CDN'"));
  const masks=new Map();
  for(let i=0; i<routes.length; i+=2){
    const owner=routes[i].match(/\(SCRIPT,PROMAX Studio (\w+)\)/)[1];
    const pattern=routes[i+1].match(/MATCHES '([^']+)'"/)[1];
    if(masks.has(owner)) assert.equal(masks.get(owner).source,pattern);
    masks.set(owner,new RegExp(pattern));
  }
  assert.equal(masks.size,types.length);
  let raw,answer;
  const context=vm.createContext({$persistentStore:{read:()=>raw},$done:r=>{answer=r.matched;}});
  for(let i=0;i<2048;i++) {
    const bits=i.toString(2).padStart(types.length,'0'), code='N'+bits;
    const current=Object.fromEntries(types.map((k,j)=>[k,bits[j]==='1']));
    raw=JSON.stringify(current);
    const d=device([],false,'Rules:'+code);
    const state=JSON.parse(d.invoke('/state',null,{failRead:true,forbidModules:true}).body);
    assert.deepEqual(state.current,current);
    for(const id of types) {
      answer=undefined;
      context.$argument=id;
      gate.runInContext(context);
      assert.equal(answer,current[id]);
      assert.equal(masks.get(id).test(code),answer);
    }
  }
});

test('a reused script context reads fresh state without leaking bindings or caching decisions',()=>{
  let reads=0,done=0,last,value;
  const ctx=vm.createContext({$argument:'ads',$persistentStore:{read(){reads++;return value;}},
    $done(r){done++;last=r.matched;}});
  for(const s of ['{"ads":true}','{"ads":false}','{"ads":true,"ads":false}','{"nested":{"ads":true}}','',null,'{"ads":true}']){
    value=s;
    gate.runInContext(ctx);
    assert.equal(done,reads);
    assert.equal(last,s==='{"ads":true}');
  }
  assert.equal(reads,7);
  assert.deepEqual(Object.keys(ctx).sort(),['$argument','$done','$persistentStore']);
});

test('a native snapshot reports effective switches, leaves Web state intact and refuses stale writes',()=>{
  const d=device([addon('Full')],false,'Rules:N11011111000');
  d.setRaw('{"pcdn":true}');
  const state=JSON.parse(d.invoke('/state',null,{failRead:true}).body);
  assert.equal(state.mode,'Rules');
  assert.equal(state.snapshot,true);
  assert.ok(!('hubRules' in state));
  assert.deepEqual(Object.keys(state.current).filter(k=>state.current[k]),
    ['apps','ads','privacy','tracking','security','intel','drop']);
  assert.equal(d.invoke('/apply',{ads:false},{forbidModules:true}).status,409);
  assert.equal(d.matches('pcdn'),true);
  assert.equal(d.matches('ads'),false);
  assert.equal(d.invoke('/mode',{from:'Rules',to:'Full'}).status,200);
  const old=device([],false,'Rules'), web=device([],false,'Rules:Web');
  for (const ui of [old,web]) {
    assert.equal(ui.invoke('/apply',{ads:true}).status,200);
    assert.equal(ui.matches('ads'),true);
    assert.equal(JSON.parse(ui.invoke('/state').body).snapshot,false);
  }
  const bad=device([],false,'Full:N0000000000Z');
  bad.setRaw('{"pcdn":true}');
  const data=JSON.parse(bad.invoke('/state').body);
  assert.equal(data.snapshot,false);
  assert.equal(data.current.pcdn,true);
  assert.equal(data.invalidRules,true);
  assert.equal(bad.invoke('/apply',{ads:true}).status,409);
});

test('rule gates select the light JSC engine for both distribution channels', () => {
  for (const source of ['Raw','CDN']) for (const mode of ['Rules','Lite','Full']) {
    const lines=profile(studio,mode,source).split('\n').filter(line=>/^PROMAX Studio \w+ = type=rule,/.test(line));
    assert.equal(lines.length,types.length);
    for (const line of lines) assert.match(line,/,engine=jsc(?:,|$)/);
  }
});

test('rule gate fails open exactly once even if persistent storage throws', () => {
  for (const [read,expected] of [[()=>{throw new Error('busy');},false],[()=>null,false],[()=>'{',false],[()=>'{"ads":false}',false],[()=>'{"ads":"true"}',false],[()=>'{"ads":true}',true],[()=>'{"ads":true,"padding":"'+'x'.repeat(4096)+'"}',false]]) {
    let count=0, matched;
    assert.doesNotThrow(()=>gate.runInNewContext({$argument:'ads',$persistentStore:{read},$done:r=>{count++;matched=r.matched;}}));
    assert.equal(count,1);
    assert.equal(matched,expected);
  }
});

test('only verified local settings changes and failures produce safe Logbook entries', () => {
  const d=device([addon('Full')]);
  assert.equal(d.invoke('/state').status,200);
  assert.equal(d.logs.length,0);
  assert.equal(d.invoke('/apply',{ads:true}).status,200);
  assert.deepEqual(d.logs,['PROMAX Studio categories saved: ads=on']);
  assert.equal(d.invoke('/apply',{ads:true}).status,409);
  assert.equal(d.logs.at(-1),'PROMAX Studio categories not applied: stale or conflicting state');
  assert.equal(d.invoke('/mode',{from:'Rules',to:'Full'}).status,200);
  assert.equal(d.logs.at(-1),'PROMAX Studio mode verified: Rules -> Full');
  const n=d.logs.length;
  assert.equal(d.invoke('/apply',{ads:false},{connection:{local:false}}).status,403);
  assert.equal(d.logs.length,n);
  assert.equal(d.invoke('/apply',{ads:false},{failLogbook:true}).status,200);
  assert.equal(d.matches('ads'),false);
  const bad=device([],true);
  assert.equal(bad.invoke('/apply',{ads:true}).status,409);
  assert.equal(bad.logs.at(-1),'PROMAX Studio categories not applied: persistence verification failed');
});

test('an inaccessible store is reported without pretending the settings were saved', () => {
  const d=device();
  const result=d.invoke('/apply',{ads:true},{failRead:true});
  assert.equal(result.status,503);
  assert.equal(d.logs.at(-1),'PROMAX Studio state unavailable: persistence read failed');
  const bad=device([],true);
  const failure=bad.invoke('/apply',{ads:true});
  assert.equal(failure.status,409);
  assert.equal(JSON.parse(failure.body).message,'');
});

test('the console and gate agree on corrupt or oversized switch storage', () => {
  const d=device();
  for (const value of ['{',null,'{"ads":true,"padding":"'+'x'.repeat(4096)+'"}', '{"ads":true}']) {
    d.setRaw(value);
    const response=d.invoke('/state');
    assert.equal(response.status,200);
    assert.equal(JSON.parse(response.body).current.ads,d.matches('ads'));
  }
});

test('published Full keeps native Cainiao actions and excludes adjacent business requests',()=>{
  const dir='modules/surge/head_expanse/github/';
  const file=fs.readdirSync(dir).find(n=>n.includes('PROMAX') && n.endsWith('.sgmodule'));
  const profiles=[fs.readFileSync('modules/flclash-rs/head_expanse/github/'+file,'utf8'),
    ...[studio,fs.readFileSync(dir+file,'utf8')].flatMap(text=>['Raw','CDN'].map(ch=>profile(text,'Full',ch)))];
  const {placements}=require('../../modules/source/placements.json');
  // Skip disjoint literal authorities before interpreting a client regex in Node.
  // Other services may use PCRE-only groups in their path.
  const hosts=new Set(['guide-acs.m.taobao.com',...placements.map(row=>row.host)]);
  function relevant(pattern) {
    const name=pattern.replaceAll('\\/','/').match(/^"?\^https?\??:\/\/((?:[\w-]+\\\.)+[\w-]+)\//)?.[1];
    return !name || hosts.has(name.replaceAll('\\.','.'));
  }
  for(const text of profiles){
    const section=name=>text.split('['+name+']\n')[1].split('\n[')[0].split('\n').filter(Boolean);
    const hooks=section('Script').flatMap(line=>{
      const m=line.match(/\bpattern=(.*?)(?:,\s*[a-zA-Z-]+=|$)/);
      return m&&relevant(m[1])?[{line,re:new RegExp(m[1].replace(/^"|"$/g,''))}]:[];
    });
    const match=url=>hooks.filter(h=>h.re.test(url)).map(h=>h.line.split(' = ')[0]);
    for(const item of placements) {
      const url='https://'+item.host+item.path+(item.mtop?'/1.0/':'');
      for(const q of ['','?','?test=1']){
        const enabled=q ? item.query!=='forbidden' : item.query!=='required';
        assert.deepEqual(match(url+q),enabled?['Hub placement '+item.id]:[],url+q);
      }
      for(const suffix of ['Extra','/login?test=1'])
        assert.deepEqual(match('https://'+item.host+item.path+suffix),[],item.id+suffix);
    }
    const gateway='https://cn-acs.m.cainiao.com/gw/mtop.';
    for(const p of ['nbfriend.message.conversation.list.cn/1.0/','cainiao.nbpresentation.pickup.empty.page.get.cn/1.0/',
      'cainiao.app.mine.main.cnX'])assert.deepEqual(match(gateway+p),[]);
    const native=(name,url)=>section(name).filter(row=>row.includes('cainiao') && new RegExp(row.split(' ')[0].replace(/^"|"$/g,'')).test(url));
    for(const p of ['nbpresentation.homepage.merge.get.cn','guoguo.nbnetflow.ads.show.cn','adkeyword.get.cn'])
      assert(native('Map Local',gateway+'cainiao.'+p+'/1.0/').some(row=>row.includes(' data=')));
    assert(native('URL Rewrite','https://guide-acs.m.taobao.com/gw/mtop.cainiao.guoguo.nbnetflow.ads.mshow/1.0/')
      .some(row=>row.endsWith(' reject')));
    // RR already encounters a native rejection in Classic and RS.
    assert.equal(section('Rule').includes('URL-REGEX,^https?://api\\.rr\\.tv/ad/,REJECT'),!text.includes('PROMAX Studio ads = '));
  }
});

test('resource inspection stays local, opt-in and separate from saved switches',()=>{
  let calls=0;
  const entry={fromModule:'PROMAX-Studio',type:'ruleset',local:false};
  const unreadable=()=>{throw Error('private field');};
  const unrelated=Object.defineProperty({fromModule:'other'},'type',{get:unreadable});
  const stale={...entry,ready:true,updating:true};
  for(const key of ['path','key','error'])Object.defineProperty(stale,key,{get:unreadable});
  const resourceList=()=>{
    ++calls;
    return {defines:[unrelated,stale,{...entry,ready:false},{...entry,ready:true},{...entry},
      {...entry,type:'policy-group'},{...entry,fromModule:'PROMAX-Studio-X'},
      {...entry,fromModule:null},{...entry,local:true}]};
  };
  const d=device(), inspect={resourceList};
  assert.equal(d.invoke('/state',null,inspect).status,200);
  assert.equal(d.invoke('/apply',{privacy:true},inspect).status,200);
  assert.equal(d.invoke('/resources',null,{...inspect,connection:{local:false}}).status,403);
  assert.equal(d.invoke('/resources',null,{...inspect,headers:{}}).status,403);
  assert.equal(d.invoke('/resources',{},inspect).status,400);
  assert.equal(calls,0);
  const before=d.logs.length,reply=d.invoke('/resources',null,inspect);
  assert.equal(calls,1);
  assert.equal(reply.status,200);
  assert.deepEqual(JSON.parse(reply.body),{total:4,ready:2,missing:1,unknown:1,updating:1,errors:1});
  for(const answer of [null,{error:'synthetic'},{defines:[]},{defines:[unrelated]},{defines:Array(9000).fill(entry)}]){
    const unavailable=d.invoke('/resources',null,{resourceList:()=>answer});
    assert.equal(unavailable.status,503);
    assert.doesNotMatch(unavailable.body,/synthetic|private field/);
  }
  assert.equal(d.logs.length,before);
  assert.equal(d.matches('privacy'),true);
  assert.doesNotMatch(d.invoke('/').body,/应用后生效|模式立即切换/);
});

test('the local controller accepts the exact resources route in both sources and every mode',()=>{
  for(const source of ['Raw','CDN'])for(const mode of ['Rules','Lite','Full']){
    const line=profile(studio,mode,source).split('\n').find(r=>r.startsWith('PROMAX Studio = '));
    const pattern=new RegExp(line.match(/pattern=([^,]+),/)[1]);
    for(const proto of ['http:','https:']){
      const root=proto+'//promax.studio.invalid/';
      for(const path of ['','resources','state','mode','apply'])assert(pattern.test(root+path),path);
      for(const path of ['resources/path','resources?foo','resource','state/'])assert(!pattern.test(root+path),path);
      assert(!pattern.test(root.replace('.invalid/','.invalid.test/')+'resources'));
    }
  }
});

test('public Surge configurations and modules do not enable a control listener', () => {
  // Limit the scan to tracked distribution files. Never read user exports
  // or include a matching line (which may contain a password) in CI output.
  const paths = require('node:child_process').execFileSync('git', [
    'ls-files', '-z', '--', '*.conf', '*.dconf', '*.sgmodule'
  ], {encoding:'utf8'}).split('\0').filter(Boolean);
  assert.ok(paths.includes('modules/surge/studio/github/PROMAX-Studio.sgmodule'));
  for (const path of paths) {
    assert.ok(fs.lstatSync(path).isFile(), 'Expected a regular file: '+path);
    const unsafe = /^\s*(?:http-api|external-controller-access)\s*=/im.test(fs.readFileSync(path,'utf8'));
    assert.ok(!unsafe, 'Remove public control credentials from '+path);
  }
});

test('an absent scripting bridge cannot authorize changes or prompt for a control key', () => {
  for (const path of ['state','apply','mode','resources']) {
    const replies=[];
    script.runInNewContext({
      $argument:'Rules:Web:Raw',
      $request:{url:origin+'/'+path,id:'123',method:path==='state'?'GET':'POST',
        headers:{'X-Studio-Request':'1',Origin:origin}},
      $done:out=>replies.push(out.response)
    });
    assert.equal(replies.length,1);
    assert.equal(replies[0].status,503);
    assert.match(JSON.parse(replies[0].body).error,/未更改设置/);
  }
});

test('two choices only, no password on the page, and no profile writes or module argument API', () => {
  const page = invoke('/');
  const html=page.body.split('<script>')[0];
  assert.doesNotMatch(html,/Hub(?:Mode|Source|Rules)|N[01]{11}|分类码|password|省电|均衡|安全优先/);
  assert.match(page.body,/\["全部","自定义"\]/);
  assert.doesNotMatch(page.body,/clipboard|X-Key|\/v1\/profiles|Authorization/i);
  assert.ok(page.headers['Content-Security-Policy'].includes("connect-src 'self' https://raw.githubusercontent.com/nowaytouse/script_hub/master/modules/surge/studio/github/PROMAX-Studio.sgmodule;"));
  const header={name:'PROMAX-Studio','hub-payload':studio.match(/^#!hub-payload=([0-9a-f]{64})$/m)[1]};
  const installed = {name:header.name,enabled:true,header};
  const localHeader={...header,name:'PROMAX-Studio-Local'};
  const local={name:localHeader.name,enabled:true,header:localHeader};
  for(const [module,arg] of [[installed,'Rules:Web:Raw'],[local,'Full:N00000000000:CDN:Local']]) {
    const state=JSON.parse(device([module],false,arg).invoke('/state').body);
    assert.equal(state.binding,header['hub-payload']);
    assert.equal(state.local,module===local);
    assert.equal(state.conflict,false);
    assert.ok(!JSON.stringify(state).includes('N00000000000'));
    assert.ok(JSON.parse(device([installed,local],false,arg).invoke('/state').body).conflict);
  }
  for(const arg of ['Rules','Rules:Web','Rules:N11011111000']) {
    assert.equal(JSON.parse(device([installed],false,arg).invoke('/state').body).binding,null);
  }
  const stale=device([local,addon('Full')],false,'Rules:N11011111000:Raw:Local');
  assert.equal(stale.invoke('/mode',{from:'Rules',to:'Full'},{forbidModules:true}).status,409);
  assert.equal(stale.invoke('/apply',{ads:false}).status,409);
});

test('a local export exactly matches the active native rules across both channels without arguments or gate scripts',async()=>{
  const page = invoke('/').body;
  const context = {crypto:require('node:crypto').webcrypto,TextEncoder,TextDecoder};
  const sourceCode = page.match(/<script>([\s\S]+)<\/script>/)[1];
  const compile = vm.runInNewContext('('+sourceCode.slice(sourceCode.lastIndexOf('async function compileNative')),context);
  const binding = studio.match(/^#!hub-payload=([0-9a-f]{64})$/m)[1];
  const selected=types.map(()=>true);
  for (const path of ['','github/']) {
    const file=fs.readFileSync('modules/surge/studio/'+path+'PROMAX-Studio.sgmodule');
    assert.ok(file.toString().includes('#!hub-payload='+binding+'\n'));
    for(const mode of ['Full','Rules','Lite']) for(const source of ['Raw','CDN']) {
      const flags=[selected, types.map(()=>false), types.map((_,i)=>i%2===0), ...types.map(id=>types.map(k=>k===id))];
      for (const status of flags) {
        const output = await compile(file,binding,mode,source,status);
        assert.ok(output.startsWith('#!name=PROMAX-Studio-Local\n'));
        assert.ok(!/#!arguments|#!REQUIREMENT |\{\{\{|promax-gate\.js|SCRIPT,PROMAX Studio |type=rule,/.test(output));
        const actual=output.split('\n').filter(s=>s && !s.startsWith('#')).join('\n');
        const expected = profile(studio,mode,source,'N'+status.map(Number).join(''))
          .replace(/(PROMAX Studio = type=http-request,.*?argument=[^,]+),/,'$1:Local,');
        assert.ok(actual===expected,[mode,source,status].join('/'));
      }
    }
  }
  for (const [data,sha,mode,source,flags] of [
    [studio.replace('REJECT-DROP','REJECT'),binding,'Full','Raw',selected],
    [studio,'0'.repeat(64),'Full','Raw',selected],
    [studio,binding,'Full\n[Rule]','Raw',selected],
    [studio,binding,'Full','bad',selected],
    [studio,binding,'Rules','Raw',selected.slice(1)],
    [studio,binding,'Rules','Raw',[1,...selected.slice(1)]],
  ]) await assert.rejects(compile(Buffer.from(data),sha,mode,source,flags));
});
