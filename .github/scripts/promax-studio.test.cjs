const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const script = new vm.Script(fs.readFileSync('modules/source/scripts/promax-studio.js', 'utf8'));
const origin = 'http://promax.studio.invalid';
const types = 'apps ads pcdn privacy tracking security intel drop ports anti ultimate'.split(' ');
const studio = fs.readFileSync('modules/surge/studio/github/PROMAX-Studio.sgmodule','utf8');

// Evaluate the published switches independently of the Rust serializer.
function profile(text, mode, source, HubRules='Setup') {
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

// Test-only ownership annotation. Peel native AND predicates without losing
// negative operands. A leaf stores its verdict before its matcher flags.
function scopeView(text,mode,source) {
  const tagged=text.replace(/^#!REQUIREMENT "([^"]* MATCHES '\^N\[01\]\{(\d+)\}1\[01\]\{(\d+)\}\$')" (.+)$/gm,
    (_,condition,left,right,row)=>{
      assert.equal(+left + +right,10);
      const owner=types[+left];
      const match=row.replace(/,pre-matching$/,'').match(/^(.+?),(REJECT(?:-NO-DROP|-DROP)?)(,.*)?$/);
      assert.ok(match,row.slice(0,120));
      const [,term,action,flags='']=match;
      const scope=term.startsWith('AND,(')?term.slice(5,-1):'('+term+flags+')';
      return '#!REQUIREMENT "'+condition+'" AND,('+scope+',(OWNER,'+owner+')),'+action;
    });
  const view=profile(tagged,mode,source,'N11111111111');
  assert.ok(view.includes('(OWNER,'));
  return view;
}

function selectedRules(text,mode,source,owner) {
  return profile(text,mode,source,'N'+types.map(k=>Number(k===owner)).join(''))
    .split('\n[Rule]\n')[1].split('\n[')[0].split('\n');
}

function baseRules(text) {
  return text.split('\n').flatMap(row => {
    if (!row.startsWith('AND,((')) return [row];
    if (!row.includes('(OWNER,') || refinement(row)) return [];
    const m = row.match(/^AND,\((.+),(\(OWNER,\w+\))\),REJECT$/);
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
      assert.deepEqual(early(profile(read('Studio'),'Rules',channel).split('\n')),[]);
    }
  }
});

test('native ports preserve the early decision without promoting unrelated categories', () => {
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
      const owned=scopeView(studio,mode,source).split('\n').filter(l=>l.startsWith('AND,((DOMAIN-WILDCARD,'));
      assert.deepEqual(owned.sort(),names.map(name=>'AND,((DOMAIN-WILDCARD,'+name+',extended-matching),(OWNER,pcdn)),REJECT-NO-DROP').sort());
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
  for (const line of baseRules(scopeView(studio,'Rules','Raw'))) {
    const path=line.match(/^AND,\(\(RULE-SET,https:.*?\/master\/(rulesets\/[^,]+)/)?.[1];
    if (!path || !/OWNER,(ads|anti|ultimate)\)/.test(line)) continue;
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
    const rules = scopeView(studio,'Rules',source).split('\n');
    for (const row of rules) {
      const m = row.match(/^AND,\(\((DOMAIN(?:-SUFFIX|-WILDCARD)?,[^,]+),extended-matching\).*?,\(OWNER,\w+\)\),REJECT-(?:NO-)?DROP$/);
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
      const view=scopeView(studio,mode,source), rows=view.split('\n');
      const expectedSets=[];
      if (assigned.size) expectedSets.push('[Ruleset Script Hub Studio action 00]',...Array.from(assigned).sort());
      groups.forEach((g,i)=>expectedSets.push('[Ruleset Script Hub Studio action '+String(i+1).padStart(2,'0')+']',...g.terms));
      // Derive union contents from the original Classic tiers, not from the
      // generated masks. Mixed exact/suffix/wildcard/keyword rows stay typed.
      const flattened = end => Array.from(new Set(groups.slice(0,end).flatMap(g=>g.terms))).sort();
      const compact = (end,id) => id<=99 && flattened(end).length<=4096;
      const merged = groups.length>1 && compact(groups.length,groups.length+1);
      if(merged) expectedSets.push('[Ruleset Script Hub Studio action '+String(groups.length+1).padStart(2,'0')+']',...flattened(groups.length));
      groups.forEach((_,i)=>{
        const id=groups.length+i+1;
        if(i>=2 && compact(i,id)) expectedSets.push('[Ruleset Script Hub Studio action '+String(id).padStart(2,'0')+']',...flattened(i));
      });
      assert.deepEqual(rows.slice(rows.indexOf(expectedSets[0])),expectedSets);
      const scopes=new Map(), expected=[], direct=new Map();
      for (const row of baseRules(view)) {
        const literal=row.match(/^AND,\((\(DOMAIN(?:-SUFFIX|-WILDCARD)?,[^,]+,extended-matching\)).*?,\(OWNER,(\w+)\)\),REJECT-(?:NO-)?DROP$/);
        if(literal) {
          if (!direct.has(literal[2])) direct.set(literal[2],[]);
          direct.get(literal[2]).push(literal[1]);
        }
        const m = row.match(/^AND,\((\((?:DOMAIN(?:-SUFFIX)?|RULE-SET),.+\)),\(OWNER,(\w+)\)\),REJECT$/);
        if (!m || m[2]==='drop') continue;
        if (!scopes.has(m[2])) scopes.set(m[2],[]);
        scopes.get(m[2]).push(m[1].includes(',(NOT,')?'(AND,('+m[1]+'))':m[1]);
      }
      assert.ok(scopes.has('pcdn') && scopes.has('ads') && !scopes.has('ports'));
      let earlier=assigned.size ? skip(0) : '';
      groups.forEach((g,i)=>{
        const id=groups.length+i+1;
        const prior=i>=2 && compact(i,id)?(assigned.size?skip(0):'')+skip(id):earlier;
        for(const [owner,scope] of scopes) {
          expected.push('AND,('+stage(i+1)+prior+','+union(scope)+',(OWNER,'+owner+')),'+g.action);
        }
        earlier+=skip(i+1);
      });
      for(const [owner,scope] of scopes) {
        const local=direct.has(owner)?',(NOT,('+union(direct.get(owner))+'))':'';
        const none='(NOT,('+(merged?stage(groups.length+1):union(groups.map((_,i)=>stage(i+1))))+'))';
        const fallback=assigned.size?'(OR,('+stage(0)+','+none+'))':none;
        expected.push('AND,('+union(scope)+local+(groups.length?','+fallback:'')+',(OWNER,'+owner+')),REJECT');
      }
      assert.deepEqual(rows.filter(r=>r.startsWith('AND,') && r.includes('Script Hub Studio action ')),expected);
      if (expected.length) {
        const first = rows.indexOf(expected[0]);
        assert.ok(rows.slice(0,first).every(row=>!row.startsWith('AND,') || !row.endsWith(',REJECT')));
        assert.ok(rows.slice(first).every(row=>!row.startsWith('AND,') || row.endsWith(',REJECT') || refinement(row) ||
          row==='AND,((DOMAIN,femetrics.qagr.io),(OWNER,privacy)),REJECT-DROP' || row.startsWith('AND,((URL-REGEX,')));
      }
    }
  }
});

test('Privacy can cover the reviewed metrics host without changing other authority decisions', () => {
  const host='femetrics.qagr.io';
  const decision='AND,((DOMAIN,'+host+'),(OWNER,privacy)),REJECT-DROP';
  for(const prefix of ['','github/']){
    const dir='modules/surge/head_expanse/'+prefix;
    const classic=fs.readFileSync(dir+fs.readdirSync(dir).find(name=>name.includes('PROMAX')),'utf8');
    const read=name=>fs.readFileSync('modules/surge/studio/'+prefix+'PROMAX-'+name+'.sgmodule','utf8');
    for(const channel of ['Raw','CDN']) for(const mode of ['Rules','Lite','Full']){
      const rows=scopeView(read('Studio'),mode,channel).split('\n');
      assert.ok(profile(classic,mode,channel).split('\n').includes('DOMAIN-SUFFIX,'+host+',REJECT-DROP,extended-matching,pre-matching'));
      const index=rows.indexOf(decision);
      assert.ok(index>rows.findLastIndex(row=>row.startsWith('AND,') && row.endsWith(',REJECT')));
      assert.ok(index<rows.findIndex(row=>row.startsWith('AND,((URL-REGEX,')));
      assert.deepEqual(rows.filter(r=>r.startsWith('AND,') && r.includes(host)),[decision]);
      assert.ok(profile(read('privacy'),mode,channel).split('\n').includes('DOMAIN,'+host+',REJECT-DROP,pre-matching'));
      const assigned=rows.slice(rows.indexOf('[Ruleset Script Hub Studio action 00]'),rows.indexOf('[Ruleset Script Hub Studio action 01]'));
      assert.ok(assigned.length>1 && !assigned.some(r=>r.includes(host)));
      const rule=(primary,owner)=>selectedRules(read('Studio'),mode,channel,owner)
        .includes('DOMAIN,'+primary+',REJECT-DROP') ? 'REJECT-DROP' : 'NEXT';
      for(const k of types) assert.equal(rule(host,k),k==='privacy'?'REJECT-DROP':'NEXT');
      for(const near of ['qagr.io','api.qagr.io','child.'+host,host+'.example']) assert.equal(rule(near,'privacy'),'NEXT');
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
      const rows = scopeView(get('Studio'),mode,channel).split('\n');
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
      for (const [owner,target,normal] of probes) {
        const [entry,...more]=old.filter(r=>r.startsWith('URL-REGEX,') && new RegExp(r.split(',')[1]).test(target));
        assert.equal(more.length,0);
        assert.ok(entry?.endsWith(',REJECT-DROP'),target);
        const regex = entry.split(',')[1];
        const gated='AND,((URL-REGEX,'+regex+'),(OWNER,'+owner+')),REJECT-DROP';
        assert.ok(rules.includes(gated));
        assert.ok(profile(get(owner),mode,channel).split('\n').includes(entry));
        assert.ok(!rows.some(row=>row.replaceAll('\\/','/')===regex.replaceAll('\\/','/')+' _ reject'));
        const active = selectedRules(get('Studio'),mode,channel,owner);
        assert.ok(active.includes(entry));
        const other = profile(get('Studio'),mode,channel,'N'+types.map(k=>Number(k!==owner)).join(''));
        assert.ok(!other.split('\n').includes(entry));
        const action=url=>active.some(r=>r.startsWith('URL-REGEX,') && new RegExp(r.split(',')[1]).test(url));
        assert.ok(action(target));
        assert.ok(!action(normal));
        assert.ok(!action(target.replace(new URL(target).host,'near.example')));
      }
    }
  }
});

for (const target of ['brokerage', 'account list']) {
  test('Full avoids shadowing gated '+target+' endpoints with static mocks', () => {
    const folder='modules/surge/studio/';
    for (const copy of ['', 'github/']) for(const channel of ['Raw','CDN']) {
      const main=fs.readFileSync(folder+copy+'PROMAX-Studio.sgmodule','utf8');
      const addon=fs.readFileSync(folder+copy+'PROMAX-Studio-Full.sgmodule','utf8');
      for (const data of [profile(addon,'Full',channel),
          ...['Web','N00000000000','N11111111111'].map(code=>profile(main,'Full',channel,code))]) {
        const rows=data.split('[Map Local]\n')[1].split('\n[')[0].split('\n')
          .filter(line=>/eastmoney|10010/.test(line)).map(line=>new RegExp(line.split(' ')[0].replace(/^"|"$/g,'')));
        const mapped=url=>rows.some(re=>re.test(url));
        if (target==='brokerage') {
          const hosts=data.match(/^hostname = %APPEND% (.+)$/m)[1].split(/,\s*/);
          assert.ok(!hosts.includes('emdcad*.eastmoney.com'));
          assert.ok(!hosts.includes('emdcadvertise.eastmoney.com'));
          assert.ok(hosts.includes('emdcadvise.eastmoney.com'));
          assert.ok(mapped('https://emdcadvise.eastmoney.com/infoAdviseService/banner'));
          for (const label of ['emdcadvertise','emdcadtest','login']) {
            assert.ok(!mapped('https://'+label+'.eastmoney.com/infoService/v1'));
          }
        } else {
          for(const kind of ['activity','customer']) {
            const path='https://m.client.10010.com/mobileService/'+kind+'/';
            assert.ok(!mapped(path+'accountListData.htm'));
            assert.ok(mapped(path+'get_client_adv'));
            assert.ok(mapped(path+'get_startadv'));
          }
        }
      }
    }
  });
}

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
  for (const line of baseRules(scopeView(studio,'Rules','Raw'))) {
    if (!line.startsWith('AND,((')) continue;
    const path=line.match(/^AND,\(\(RULE-SET,.*?\/master\/(rulesets\/[^,]+)/)?.[1];
    if (path) fs.readFileSync(path,'utf8').split('\n').forEach(index);
    else index(line.slice(6).split('),(OWNER,')[0]);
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
    const output = profile(studio,mode,source,'N11111111111');
    const ref = sections(profile(classic,mode,source));
    for (const name of ['Script','URL Rewrite','Map Local','Body Rewrite']) {
      ref[name]=ref[name].filter(nativeOnly);
    }
    ref.MITM = ref.MITM.map(row=>'hostname = %APPEND% '+row.split('%APPEND% ')[1].split(', ')
      .filter(h=>h!=='emdcad*.eastmoney.com' && !gated(h)).join(', '));
    ref['Map Local'] = ref['Map Local'].filter(row=>!row.startsWith(String.raw`^https?:\/\/[a-z]+\.eastmoney\.com\/infoService\/ `))
      .map(row=>row.startsWith(String.raw`^https?:\/\/m\.client\.10010\.com\/mobileService\/`)
        ? row.replace('(accountListData|','(') : row);
    ref['URL Rewrite'] = ref['URL Rewrite'].filter(row=>!urls.has(row.replaceAll('\\/','/')));
    ref['IP Rewrite'] = ref['IP Rewrite'].filter(outsideDrop);
    const actual = sections(output);
    assert.doesNotMatch(output,/device-box\\?\.onethingpcs/);
    assert.ok(actual.Rule.includes('DEST-PORT,7680,REJECT,pre-matching'));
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
    assert.doesNotMatch(output,/type=rule,|SCRIPT,PROMAX Studio |promax-gate/);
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
      const view = scopeView(studio,mode,source);
      const actual = baseRules(view).filter(row => row.startsWith('AND,'))
        .map(row=>row.replace(/,\(NOT,\(\((?:RULE-SET|DOMAIN(?:-SUFFIX)?),[^()]+\)\)\)/g,''))
        .map(row => row.replace(/^AND,\(\(([^,]+,[^,]+)(.*?)\),\(OWNER,(\w+)\)\),(.+)$/, '$3:$1,$4$2'));
      assert.deepEqual(actual.sort(), expected, source + ' ' + mode);
    }
  }
});

function device(modules = [], fail = false, fixed = 'Rules') {
  const saved = new Map();
  const logs = [];
  let failRead = false, writes = 0;
  const $persistentStore = {
    read(key) { if (failRead) throw new Error("storage busy"); return saved.get(key); },
    write() { ++writes; return false; }
  };
  function invoke(path, patch, overrides = {}) {
    failRead = !!overrides.failRead;
    let response;
    const headers = {'X-Studio-Request':'1', Origin:origin, 'Content-Type':'application/json'};
    script.runInNewContext({
      $argument:overrides.wire ?? 'Native1:'+fixed, $persistentStore,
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
    assert.equal(writes,0);
    assert.ok(response);
    return response;
  }
  return {invoke,logs,setRaw: value=>saved.set('hub.promax.studio.v1',value),stored:()=>saved.get('hub.promax.studio.v1')};
}

const {invoke} = device();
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
    const {HubMode,HubSource,HubRules}={...defaults(text),...overrides};
    const rows=profile(text,HubMode,HubSource,HubRules).split('\n');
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
    assert.equal(defaults(fresh).HubRules,'N11111111111');
    for (const HubSource of ['Raw','CDN']) {
      exercise(old,{HubSource,HubMode:'Lite'},false);
      exercise(old,{HubSource,HubMode:'Full'},true);
      exercise(fresh,{HubSource,HubMode:'Full'},true);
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
  assert.ok(state.setup && !Object.values(state.current).some(Boolean));
  assert.ok(!page.body.includes('type="password"') && !studio.includes('StudioKey'));
  assert.match(studio,/^#!category=『 🔝 Head Expanse › 首端扩域 』$/m);
  const bytes = fs.readFileSync('modules/source/scripts/promax-studio.js');
  const hash = require('node:crypto').createHash('sha256').update(bytes).digest('hex');
  const asset = 'modules/source/scripts/promax-studio-'+hash+'.js';
  assert.deepEqual(fs.readFileSync(asset),bytes);
  for (const mirror of ['','github/']) {
    const text = fs.readFileSync('modules/surge/studio/'+mirror+'PROMAX-Studio.sgmodule','utf8');
    const hooks = text.split('\n').filter(row=>row.includes('PROMAX Studio = type=http-request,'));
    assert.equal(hooks.length,2);
    for (const hook of hooks) {
      assert.ok(hook.includes('/'+asset+','));
      assert.ok(hook.includes('argument=Native1:{{{HubMode}}}:{{{HubRules}}}:{{{HubSource}}},'));
    }
  }
  const resources = new Set();
  assert.doesNotMatch(studio,/type=rule,|SCRIPT,PROMAX Studio |promax-gate/);
  for (const [,path] of baseRules(scopeView(studio,'Rules','Raw')).join('\n').matchAll(/RULE-SET,https:\/\/raw\.githubusercontent\.com\/nowaytouse\/script_hub\/master\/(rulesets\/[^,]+),/g)) {
    assert.ok(!resources.has(path) && fs.existsSync(path), path);
    if (path.endsWith('_Exceptions.list')) continue;
    resources.add(path);
  }
  assert.ok(resources.size > 20);
  const peers = new Set(baseRules(scopeView(studio,'Rules','Raw')).flatMap(row=>
    row.match(/^AND,\(\(DOMAIN(?:-SUFFIX)?,([^,]+),.+\(OWNER,pcdn\)/)?.[1] || []));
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
  for (const line of baseRules(scopeView(studio,'Rules','Raw'))) {
    const owner = line.match(/OWNER,(\w+)/)?.[1];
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

test('the console and its API stay on the same origin over HTTPS', () => {
  const secure = 'https://promax.studio.invalid';
  assert.equal(invoke('/',null,{url:secure+'/'}).status,200);
  const headers = {'X-Studio-Request':'1', Origin:origin, 'Content-Type':'application/json'};
  assert.equal(invoke('/apply',{ads:true},{url:secure+'/apply',headers}).status,403);
  headers.Origin=secure;
  assert.equal(invoke('/apply',{ads:true},{url:secure+'/apply',headers}).status,409);
});

test('bad writes and conflicting modules never modify saved rules', () => {
  for (const connection of [{local:false},{local:undefined},{id:457},{URL:origin+'/other'}]) {
    const d = device();
    assert.equal(d.invoke('/apply',{ads:true},{connection}).status,403);
    assert.equal(JSON.parse(d.invoke('/state').body).current.ads,false);
  }
  for (const patch of [{arbitrary:true},{ads:1},{},[]]) assert.equal(invoke('/apply',patch).status,409);
  for (const headers of [{},{Origin:'https://another.invalid','X-Studio-Request':'1','Content-Type':'application/json'}]) {
    assert.equal(invoke('/apply',{ads:true},{headers}).status,403);
  }
  for (const name of ['🚫 Universal Ad-Blocking Rules (PROMAX)','PROMAX-ads']) {
    const d = device([{name, enabled:true}]);
    assert.equal(d.invoke('/apply',{ads:true}).status,409);
    assert.equal(JSON.parse(d.invoke('/state').body).current.ads,false);
  }
});

test('an enabled standalone export prevents stacking but a disabled export does not',()=>{
  for(const name of ['Hub • App filters','Hub • Reviewed hosts','Hub • Studio Rules']){
    for(const metadata of [{name},{name:'local-file',header:{name}}]){
      const d=device([{...metadata,enabled:true}]);
      assert.equal(d.invoke('/apply',{ads:true}).status,409);
      assert.equal(JSON.parse(d.invoke('/state').body).current.ads,false);
      assert.equal(JSON.parse(d.invoke('/state').body).conflict,true);
      assert.equal(JSON.parse(device([{...metadata,enabled:false}]).invoke('/state').body).conflict,false);
    }
  }
});

test('first connection works before any switches exist', async () => {
  const page = invoke('/').body;
  const elements = {dashboard:{hidden:true}, connection:{}, connect:{}, refresh:{},
    error:{}, prepare:{}, download:{removeAttribute(){}}, inspect:{}, presets:{append(){}}};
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


test('only native predicates control category rows on both channels',()=>{
  const {native}=require('../../tools/studio-review/build.cjs').snapshot(process.cwd());
  assert.equal(native.rules.length,276);
  for(const mod of [studio,fs.readFileSync('modules/surge/studio/PROMAX-Studio.sgmodule','utf8')]) {
    assert.match(mod,/^#!arguments=HubSource:Raw,HubMode:Rules,HubRules:N11111111111$/m);
    const guide=mod.match(/^#!arguments-desc=(.+)$/m)[1].split("\\n");
    assert.ok(guide.length<=8 && guide.every(line=>[...line].length<=52));
    assert.doesNotMatch(mod,/PROMAX Studio \w+ = type=rule|SCRIPT,PROMAX Studio |promax-gate\.js|NOT \('\{\{\{HubRules/);
    for(const source of ['Raw','CDN']) for(const mode of ['Rules','Lite','Full']) {
      const rules=code=>profile(mod,mode,source,code).split('\n[Rule]\n')[1].split(/^\[/m)[0].split('\n').filter(Boolean);
      const setup=profile(mod,mode,source);
      assert.ok(setup.includes('argument=Native1:'+mode+':Setup:'+source+','));
      const off=rules('N00000000000');
      assert.ok(off.every(r=>mode!=='Rules' && /^(IP-CIDR6?|IP-ASN|GEOIP),/.test(r)));
      for(const code of ['Setup','Web','N1101111100','N11011111000x','N11011111x00','n11011111000','Off']) {
        assert.deepEqual(rules(code),off);
      }
      const owners=new Map();
      for(const key of types) for(const row of selectedRules(mod,mode,source,key)) {
        if(!row || off.includes(row)) continue;
        assert.ok(!owners.has(row),key);
        owners.set(row,key);
      }
      const all=rules('N11111111111');
      const defaultSelection=mod.match(/^#!arguments=.*HubRules:(N[01]{11})$/m)[1];
      assert.deepEqual(rules(defaultSelection),all);
      assert.equal(all.length,owners.size+off.length);
      const expected=native.rules.map(({rule,owner})=>{
        const row=source==='CDN'?rule.replaceAll('https://raw.githubusercontent.com/nowaytouse/script_hub/master/',
          'https://cdn.jsdelivr.net/gh/nowaytouse/script_hub@master/'):rule;
        assert.equal(owners.get(row),owner);
        return row;
      });
      assert.ok(all.filter(row=>owners.has(row)).join('\n')===expected.join('\n'));
      for(const bits of ['11011111000','00000001100','10101010101','01010101010']) {
        const expected=all.filter(row=>off.includes(row)||bits[types.indexOf(owners.get(row))]==='1');
        assert.ok(rules('N'+bits).join('\n')===expected.join('\n'));
      }
    }
  }
});

test('all 2048 switch selections agree in native predicates and panel readback',()=>{
  const masks=new Map();
  for(const row of studio.split('\n[Rule]\n')[1].split('\n[')[0].split('\n')){
    if (!row.includes('HubRules')) continue;
    const match=row.match(/MATCHES '(\^N\[01\]\{(\d+)\}1\[01\]\{(\d+)\}\$)'"/);
    assert.ok(match,row.slice(0,120));
    assert.equal(+match[2]+ +match[3],10);
    if (masks.has(types[+match[2]])) assert.equal(masks.get(types[+match[2]]).source,match[1]);
    masks.set(types[+match[2]],new RegExp(match[1]));
  }
  assert.equal(masks.size,types.length);
  for(let i=0;i<2048;i++) {
    const bits=i.toString(2).padStart(types.length,'0'), code='N'+bits;
    const current=Object.fromEntries(types.map((k,j)=>[k,bits[j]==='1']));
    const d=device([],false,'Rules:'+code);
    const state=JSON.parse(d.invoke('/state',null,{failRead:true,forbidModules:true}).body);
    assert.deepEqual(state.current,current);
    for(const key of types) assert.equal(masks.get(key).test(code),current[key]);
  }
});

test('mixed releases refuse stale online controls without assuming gates are off',()=>{
  const d=device();
  for (const wire of ['Rules:Web:Raw','Rules:Setup:CDN','Rules','Native0:Rules:Setup:Raw']) {
    for (const [url,body] of [['/state',null],['/apply',{ads:true}],['/mode',{from:'Rules',to:'Full'}]]) {
      const response=d.invoke(url,body,{wire,forbidModules:true,failRead:true});
      assert.equal(response.status,409);
      assert.match(JSON.parse(response.body).error,/可能仍在运行.*Raw/);
    }
  }
  const previous=d.invoke('/state',null,{wire:'Rules:N01000000000:Raw:Local',failRead:true});
  assert.equal(JSON.parse(previous.body).current.ads,true);
  // The previous controller accepts only Rules, Full or Lite as the first field.
  // Even a cached controller cannot interpret the new prefix as a writable mode.
  for (const mode of ['Rules','Full','Lite']) for (const channel of ['Raw','CDN']) {
    const hook=profile(studio,mode,channel,'Web').split('\n').find(s=>s.startsWith('PROMAX Studio = type=http-request'));
    assert.equal(hook.match(/,argument=([^,:]+)/)[1],'Native1');
  }
});

test('migration is read only and native snapshots bypass storage',()=>{
  for (const arg of ['Rules:Setup:Raw','Rules:Web:Raw','Rules','Rules:N11011111000','Full:N0000000000Z']) {
    const d=device([],false,arg);
    const saved='{"pcdn":true}';
    d.setRaw(saved);
    const reply=d.invoke('/state');
    assert.equal(reply.status,arg.endsWith('Z')?409:200);
    const state=JSON.parse(reply.body);
    if(arg.endsWith('Z')) assert.ok(state.invalidRules && !state.current);
    else if(arg.endsWith('11000')) assert.ok(state.snapshot && !state.current.pcdn && state.current.ads);
    else assert.ok(state.setup && state.current.pcdn && state.migration===!arg.includes('Setup'));
    assert.equal(d.invoke('/apply',{ads:true}).status,409);
    assert.equal(d.stored(),saved);
  }
  const d=device([],false,'Rules:Web:Raw');
  for(const value of ['{','x'.repeat(4100),'{"ads":1}','{"ads":true,"ads":false}','{"invalid":true}','[]','null']) {
    d.setRaw(value);
    assert.equal(d.invoke('/state').status,409);
    assert.equal(d.stored(),value);
  }
  assert.equal(d.invoke('/state',null,{failRead:true}).status,503);
  assert.equal(d.logs.at(-1),'PROMAX Studio state unavailable: persistence read failed');
});

test('only verified local mode changes produce safe log entries',()=>{
  const d=device([addon('Full')],false,'Rules:N11011111000:Raw');
  assert.equal(d.invoke('/state').status,200);
  assert.equal(d.logs.length,0);
  assert.equal(d.invoke('/mode',{from:'Rules',to:'Full'}).status,200);
  assert.equal(d.logs.at(-1),'PROMAX Studio mode verified: Rules -> Full');
  const n=d.logs.length;
  assert.equal(d.invoke('/mode',{from:'Full',to:'Rules'},{connection:{local:false}}).status,403);
  assert.equal(d.logs.length,n);
  assert.equal(d.invoke('/mode',{from:'Full',to:'Rules'},{failLogbook:true}).status,200);
});

test('Bilibili PC promotion clicks belong only to Apps and never block the host', () => {
  const shard='AdBlock_Local_other_extra.list';
  const entries=fs.readFileSync('rulesets/AdBlock/'+shard,'utf8').split('\n')
    .filter(row=>row.startsWith('URL-REGEX,') && row.includes('fees/pc/'));
  assert.equal(entries.length,1);
  const pattern=entries[0].slice('URL-REGEX,'.length);
  const matches=url=>new RegExp(pattern).test(url);
  const host='cm.bilibili.com', base='https://'+host+'/cm/api/', url=base+'fees/pc/sync/v2';
  for (const suffix of ['', '?msg=', '?msg=synthetic&test=1']) assert.ok(matches(url+suffix));
  for (const other of [url+'0?msg=', url+'/status', url+'extra', url.replace('cm.', 'cmx'),
      url.replace(host, host+'.example.test'), url.replace('https:', 'http:'),
      base+'fees/wise?msg=', base+'conversion/mobile/v2', base+'fees/pc/status',
      'https://api.bilibili.com/x/player/playurl?test=1', 'https://www.bilibili.com/video/BVtest']) {
    assert.ok(!matches(other),other);
  }
  const dir='modules/surge/head_expanse/github/';
  const file=fs.readdirSync(dir).find(name=>name.includes('PROMAX'));
  const classic=fs.readFileSync(dir+file,'utf8');
  const mitm=text=>text.match(/^hostname = %APPEND% (.+)$/m)[1].split(/,\s*/).includes(host);
  for (const text of [fs.readFileSync('modules/flclash-rs/head_expanse/github/'+file,'utf8'),
      ...['Raw','CDN'].map(channel=>profile(classic,'Full',channel))]) {
    assert.ok(mitm(text));
    assert.equal(text.split('\n').filter(row=>row.includes('fees/pc/')).length,1);
    assert.ok(text.includes('\n'+entries[0]+',REJECT\n'));
    assert.ok(!text.includes('BiliBili.ADBlock.privacy.request'));
  }
  for(const channel of ['Raw','CDN']) {
    for(const scope of ['Web','N10000000000','N01111111111']) {
      const text=profile(studio,'Full',channel,scope);
      assert.ok(!text.includes('fees/pc/'), 'no unconditional Full fallback');
      assert.equal(text.includes(shard),scope==='N10000000000');
      if (scope==='N10000000000') assert.ok(mitm(text));
    }
    assert.ok(!mitm(profile(studio,'Rules',channel)));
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
    assert.equal(section('Rule').includes('URL-REGEX,^https?://api\\.rr\\.tv/ad/,REJECT'),!text.includes('PROMAX Studio = '));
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
  assert.equal(d.invoke('/apply',{privacy:true},inspect).status,409);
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
  assert.equal(JSON.parse(d.invoke('/state').body).current.privacy,false);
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
      $argument:'Native1:Rules:Web:Raw',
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
  assert.doesNotMatch(page.body,/id="apply"|\/apply\b/);
  assert.doesNotMatch(page.body,/clipboard|X-Key|\/v1\/profiles|Authorization/i);
  assert.ok(page.headers['Content-Security-Policy'].includes("connect-src 'self' https://raw.githubusercontent.com/nowaytouse/script_hub/master/modules/surge/studio/github/PROMAX-Studio.sgmodule;"));
  const header={name:'PROMAX-Studio','hub-payload':studio.match(/^#!hub-payload=([0-9a-f]{64})$/m)[1]};
  const installed = {name:header.name,enabled:true,header};
  const localHeader={...header,name:'PROMAX-Studio-Local'};
  const local={name:localHeader.name,enabled:true,header:localHeader};
  for(const [module,arg] of [[installed,'Rules:Setup:Raw'],[installed,'Rules:Web:Raw'],[local,'Full:N00000000000:CDN:Local']]) {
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

const catalogV3 = require('../../rulesets/Studio/Purpose/catalog.json');
const parentsV3 = catalogV3.options.flatMap(row=>row[3]);
const inheritV3 = flags => flags.concat(parentsV3.map(i=>flags[i]));

test('purpose catalog matches the shipped UI and disjoint typed selectors',()=>{
  assert.ok(invoke('/').body.includes(JSON.stringify(catalogV3.options)));
  const seen=new Map(), suffixes=new Set();
  for (const [,,desc,,file] of catalogV3.options) {
    const rules = fs.readFileSync('rulesets/Studio/Purpose/'+file+'.list','utf8')
      .split('\n').filter(s=>s && !s.startsWith('#'));
    assert.equal(rules.length,new Set(rules).size);
    assert.ok(desc.startsWith(rules.length.toLocaleString('en-US')+' '));
    for(const rule of rules) {
      assert.match(rule,/^(DOMAIN(-SUFFIX)?|URL-REGEX),/);
      assert.doesNotMatch(rule,/,(?:DIRECT|REJECT|SCRIPT)/);
      if(rule.startsWith('URL-')) {assert.equal(file,'HTTPDNS');continue;}
      const name=rule.split(',')[1];
      assert.ok(!seen.has(name) || seen.get(name)===file);
      seen.set(name,file);
      if(rule.startsWith('DOMAIN-SUFFIX,')) suffixes.add(name);
    }
  }
  for(const [name,file] of seen) {
    let parent=name;
    while(parent.includes('.')) {
      parent=parent.slice(parent.indexOf('.')+1);
      if(suffixes.has(parent)) assert.equal(seen.get(parent),file);
    }
  }
  assert.equal(seen.get('httpdns-api.aliyuncs.com'),'HTTPDNS');
  assert.equal(seen.get('ads-api.twitter.com'),'Delivery');
  assert.equal(seen.get('2matomo.hirschtec.eu'),'Measurement');
  assert.ok(!seen.has('api.iqiyi.com') && !seen.has('example.invalid'));
});

test('P3 native export preserves N when inherited and restricts only opted-in parent scopes',async()=>{
  const source = invoke('/').body.match(/<script>([\s\S]+)<\/script>/)[1];
  const compile = vm.runInNewContext('('+source.slice(source.lastIndexOf('async function compileNative')),
    {crypto:require('node:crypto').webcrypto,TextEncoder,TextDecoder});
  const sha=studio.match(/^#!hub-payload=([a-f0-9]{64})$/m)[1];
  const run=(mode,channel,bits)=>compile(Buffer.from(studio),sha,mode,channel,bits,catalogV3.options);
  const rules = output=>output.split('\n[Rule]\n')[1].split('\n[')[0].split('\n').filter(Boolean);
  const off=types.map(()=>false), all=types.map(()=>true);
  for (const channel of ['CDN','Raw']) for (const mode of ['Rules','Full','Lite']) {
    for(const bits of [all,off,types.map((_,i)=>i%2===1)]) {
      const status=inheritV3(bits);
      const actual=await run(mode,channel,status);
      const expected=await run(mode,channel,bits);
      assert.ok(actual.split('[General]')[1].replace('P3'+status.map(Number).join(''),'N'+bits.map(Number).join(''))
        ===expected.split('[General]')[1]);
      const data=JSON.parse(device([],false,mode+':P3'+status.map(Number).join('')+':'+channel+':Local').invoke('/state').body);
      assert.ok(data.snapshot && !data.invalidRules);
      assert.deepEqual(data.detail,status.slice(11));
      assert.deepEqual(types.map(k=>data.current[k]),bits);
    }
  }
  const inheritedAnti = inheritV3(types.map(t=>t==='anti'));
  const partial = await run('Rules','Raw',inheritedAnti);
  assert.match(partial.match(/^#!desc=(.+)$/m)[1],/已选 1\/20 类 · 另有 5 类部分开启/);
  for(const channel of ['Raw','CDN']) for (const [,,,owners,file] of catalogV3.options) {
    for(const enabled of [true,false]) {
      const bits=inheritV3(enabled?off:all);
      parentsV3.forEach((_,i)=>{if(catalogV3.options.flatMap(row=>row[3].map(()=>row[4]))[i]===file) bits[11+i]=enabled;});
      const actual=await run('Rules',channel,bits);
      assert.doesNotMatch(actual,/promax-gate\.js|SCRIPT,PROMAX Studio|#!REQUIREMENT/);
      const description = actual.match(/^#!desc=(.+)$/m)[1];
      assert.ok(description.includes(enabled ? '已选 1/20 类' : '已选 19/20 类'));
      assert.doesNotMatch(description,/选择位|部分开启/);
      const restricted=rules(actual).filter(l=>l.includes('/Purpose/'));
      if(file==='GamePeer'||file==='Stun') {
        assert.equal(rules(actual).some(r=>r.startsWith('DOMAIN-SUFFIX,p2pupdate.gamedl.qq.com,')),file==='GamePeer'?enabled:!enabled);
        assert.equal(rules(actual).some(r=>r.startsWith('DOMAIN,stun.douyucdn.cn,')),file==='Stun'?enabled:!enabled);
        assert.equal(rules(actual).some(r=>r.startsWith('DOMAIN-WILDCARD,')),!enabled);
        continue;
      }
      assert.ok(restricted.length>0,file);
      for(const l of restricted) {
        assert.equal(l.includes('/Purpose/'+file+'_'),enabled);
        assert.ok(!l.includes('(NOT,((RULE-SET,'+(channel==='Raw'?'https://raw.githubusercontent.com/nowaytouse/script_hub/master/':'https://cdn.jsdelivr.net/gh/nowaytouse/script_hub@master/')+'rulesets/Studio/Purpose/'));
        assert.match(l,/^AND,\(.+\),REJECT(-DROP|-NO-DROP)?$/);
        assert.equal(l.split('(').length,l.split(')').length);
      }
      if(enabled) {
        assert.equal(rules(actual).some(r=>r.startsWith('DOMAIN-SUFFIX,beacon.qq.com,')),file==='Analytics');
        for(const row of restricted)
          for(const [,key] of row.matchAll(/\/Purpose\/(\w+?)_AdBlock_/g)) assert.equal(key,file);
        assert.equal(actual.includes('AdBlock_Security_other_extra.list'),file==='HTTPDNS');
        // A historical exact selector must never capture a broader live suffix.
        const exact='DOMAIN,httpdns-api.aliyuncs.com,REJECT-DROP';
        assert.equal(actual.includes(exact),file==='HTTPDNS' && studio.includes(exact));
        assert.ok(!actual.includes('DOMAIN-SUFFIX,httpdns-api.aliyuncs.com,REJECT-DROP'));
        assert.equal(actual.includes('AdBlock_Security.list'),owners.includes(5));
        assert.equal(actual.includes('AdBlock_AntiAD.list'),owners.includes(9));
        assert.equal(actual.includes('AdBlock_ThreatIntel_Ultimate_01_Exceptions.list'),owners.includes(10));
        assert.equal(actual.includes('HTTPDNS_AdBlock_Advertising_other_extra.list'),file==='HTTPDNS');
      }
    }
  }
  for(const arg of ['Full:P3'+'0'.repeat(38)+':CDN:Local','Rules:P3'+'0'.repeat(39)+':Raw','Rules:P2'+'1'.repeat(21)+':Raw','Rules:P2'+'1'.repeat(20)+':Raw:Local'])
    assert.ok(JSON.parse(device([],false,arg).invoke('/state').body).invalidRules);
});

test('P2 snapshots preserve the ten original detail bits and never write Web state',()=>{
  for(const detail of ['1111111111','0000000000','1010101110']){
    const prefix='01001100101';
    const d=device([],false,'Rules:P2'+prefix+detail+':Raw:Local');
    const data=JSON.parse(d.invoke('/state').body);
    assert.ok(data.snapshot && !data.invalidRules);
    assert.deepEqual(data.detail,detail.split('').map(v=>v==='1'));
    assert.equal(types.map(k=>Number(data.current[k])).join(''),prefix);
    assert.equal(d.invoke('/apply',{ads:false}).status,409);
  }
});

test('legacy partial selections survive All / Custom and cannot be flattened by Web save',async()=>{
  const elements={};
  function element(){
    return {children:[],hidden:false,append(el){this.children.push(el);},
      replaceChildren(){this.children=[];},setAttribute(k,v){this[k]=v;},getAttribute(k){return this[k];},
      removeAttribute(){}, querySelector(){return elements[this.innerHTML.match(/id="(\w+)"/)[1]]=element();}};
  }
  const get=id=>elements[id]??=element();
  get('dashboard').hidden=true;
  const d=device();
  d.setRaw('{"anti":true}');
  const data=JSON.parse(d.invoke('/state').body);
  vm.runInNewContext(invoke('/').body.match(/<script>([\s\S]+)<\/script>/)[1],{
    document:{getElementById:get,createElement:element},AbortSignal,
    fetch:async()=>({status:200,json:async()=>data})
  });
  await new Promise(resolve=>setImmediate(resolve));
  assert.ok(get('delivery').indeterminate && get('measurement').indeterminate);
  assert.match(get('stats').textContent,/已选 1 类 · 另有 15 类部分开启/);
  get('presets').children[0].onclick();
  assert.ok(get('delivery').checked && get('httpdns').checked);
  assert.equal(get('stats').textContent,'已选 33 类 · 32 项待应用');
  get('presets').children[1].onclick();
  assert.ok(get('delivery').indeterminate && !get('httpdns').checked);
  get('delivery').checked=true;
  get('delivery').onchange();
  assert.ok(!get('delivery').indeterminate);
  assert.equal(d.stored(),'{"anti":true}');
});

test('every split provider is a stable, lossless partition of the legacy Studio provider',()=>{
  const rows = path=>fs.readFileSync(path,'utf8').split('\n').filter(x=>x && !x.startsWith('#'));
  const selections = new Map();
  for(const [,,,,key] of catalogV3.options) {
    for(const row of rows('rulesets/Studio/Purpose/'+key+'.list')) {
      assert.ok(!selections.has(row));
      selections.set(row,key);
    }
  }
  let splits=0;
  for (const [,name,labels] of studio.matchAll(/^# StudioPart (\w+\.list) ([A-Za-z,]+)$/gm)) {
    const url=studio.match(new RegExp('/master/(rulesets/(?:Studio|AdBlock)/'+name.replace('.','\\.')+'),'));
    assert.ok(url,name);
    const original=rows(url[1]);
    const buckets=new Map();
    for(const row of original) {
      const owner=name.includes('Ultimate')?10:name.includes('AntiAD')?9:
        name.includes('Advertising')?1:name.includes('Privacy')?3:5;
      const candidate=selections.get(row);
      const key=catalogV3.options.some(o=>o[4]===candidate&&o[3].includes(owner))?candidate:'Other';
      if(!buckets.has(key)) buckets.set(key,[]);
      buckets.get(key).push(row);
    }
    assert.equal([...buckets.keys()].sort().join(','),labels,name);
    if(buckets.size===1) continue;
    splits++;
    for(const [key,expected] of buckets) {
      const part=rows('rulesets/Studio/Purpose/'+key+'_'+name);
      assert.equal(part.length,expected.length);
      assert.ok(part.every((r,i)=>r===expected[i]),name+' '+key);
    }
  }
  assert.ok(splits>0);
});

test('specific verdicts only follow their live owner in split exports',async()=>{
  const source = invoke('/').body.match(/<script>([\s\S]+)<\/script>/)[1];
  const compile = vm.runInNewContext('('+source.slice(source.lastIndexOf('async function compileNative')),
    {crypto:require('node:crypto').webcrypto,TextEncoder,TextDecoder});
  const sha=studio.match(/^#!hub-payload=([a-f0-9]{64})$/m)[1];
  const children=catalogV3.options.flatMap(row=>row[3].map(()=>row[4]));
  const bits=types.map(()=>true).concat(children.map(key=>!['Measurement','Device','HTTPDNS','GamePeer'].includes(key)));
  const run=async flags=>(await compile(Buffer.from(studio),sha,'Rules','Raw',flags,catalogV3.options))
    .split('\n[Rule]\n')[1].split('\n[')[0];
  const first=await run(bits), second=await run(bits.map(b=>!b));
  for(const matcher of ['DOMAIN-SUFFIX,in.applicationinsights.azure.com,REJECT-DROP',
    'DOMAIN,stat.youpin.mi.com,REJECT-DROP','DOMAIN-SUFFIX,httpdns.browser.miui.com,REJECT-DROP',
    'DOMAIN-SUFFIX,p2pupgrade.gamedl.qq.com,REJECT-NO-DROP','DOMAIN,dns.iqiyi.com,REJECT-DROP']){
    assert.ok(!first.includes(matcher),matcher);
    assert.ok(second.includes(matcher),matcher);
  }
  assert.ok(first.includes('DOMAIN,stun1.douyucdn.cn,REJECT-NO-DROP'));
  assert.ok(!second.includes('DOMAIN,stun1.douyucdn.cn,REJECT-NO-DROP'));
  assert.ok(first.includes('DOMAIN-WILDCARD,p2p-*.douyucdn.cn,REJECT-NO-DROP'));
  assert.ok(!second.includes('DOMAIN-WILDCARD,p2p-*.douyucdn.cn,REJECT-NO-DROP'));
});

const review=require('../../rulesets/Studio/Purpose/review.json');
test('P4 evidence partitions each P3 provider in order without new hosts or overlapping switches',()=>{
  const dir='rulesets/Studio/Purpose/';
  const rows=name=>fs.readFileSync(dir+name,'utf8').trimEnd().split('\n').filter(x=>x&&!x.startsWith('#'));
  const records=new Map();
  for(const line of rows('review.tsv')) {
    const [owner,parent,id,row,source]=line.split('\t');
    assert.ok(source && !records.has(row));
    records.set(row,{owner,parent,id});
  }
  const totals=new Map(), names=new Map(), suffixes=new Set();
  const ownerKey=name=>name.includes('Ultimate')?'ultimate':name.includes('AntiAD')?'anti':
    name.includes('Advertising')?'ads':name.includes('Privacy')?'privacy':'security';
  const manifest=new Map(Array.from(studio.matchAll(/^# StudioSlice (\w+\.list) ([A-Za-z,]+)$/gm),m=>[m[1],m[2]]));
  for(const name of fs.readdirSync(dir).filter(n=>!n.startsWith('P4')&&!n.startsWith('P5')&&n.includes('_AdBlock_'))) {
    const buckets=new Map();
    for(const row of rows(name)) {
      const prior=records.get(row);
      const item=prior?.owner===ownerKey(name)&&prior.parent===name.split('_')[0]?prior:null;
      const id=item?.id||'Pending';
      if(item) {
        assert.equal(item.owner,ownerKey(name));
        assert.equal(item.parent,name.split('_')[0]);
        totals.set(id,(totals.get(id)||0)+1);
        records.delete(row);
      }
      if(!buckets.has(id)) buckets.set(id,[]);
      buckets.get(id).push(row);
      if(!/^DOMAIN(-SUFFIX)?,/.test(row)) continue;
      const host=row.split(',')[1],key=item?.id||name.split('_')[0];
      if(names.has(host)) assert.equal(names.get(host),key);
      names.set(host,key);
      if(row.startsWith('DOMAIN-SUFFIX,')) suffixes.add(host);
    }
    if(!buckets.size || (buckets.size===1 && buckets.has('Pending'))) continue;
    assert.equal(manifest.get(name),[...buckets.keys()].sort().join(','),name);
    manifest.delete(name);
    if(buckets.size>1) for(const [id,expected] of buckets)
      assert.deepEqual(rows('P4'+id+'_'+name),expected);
  }
  for(const [host,key] of names) {
    let parent=host;
    while(parent.includes('.')) {
      parent=parent.slice(parent.indexOf('.')+1);
      if(suffixes.has(parent)) assert.equal(names.get(parent),key);
    }
  }
  assert.equal(names.get('enrichgw.10010.com'),'Number');
  assert.equal(names.get('id6.me'),'Number');
  assert.equal(manifest.size,0);
  // Historical rows may disappear or move to an ineligible owner.
  for(const {id} of records.values()) totals.set(id,(totals.get(id)||0)+1);
  for(const [id,,n] of review.layout) assert.equal(totals.get(id),n);
});

test('P4 inherits partial P3 bits, exports native controls and preserves prior policies',async()=>{
  const source=invoke('/').body.match(/<script>([\s\S]+)<\/script>/)[1];
  const compile=vm.runInNewContext('('+source.slice(source.lastIndexOf('async function compileNative')),
    {crypto:require('node:crypto').webcrypto,TextEncoder,TextDecoder});
  const sha=studio.match(/^#!hub-payload=([a-f0-9]{64})$/m)[1];
  const run=(flags,channel='Raw',mode='Rules')=>compile(Buffer.from(studio),sha,mode,channel,flags,catalogV3.options,review.layout);
  const refs=review.layout.flatMap(([id,parents])=>parents.map(parent=>[id,parent]));
  const upgrade=old=>old.concat(refs.map(([,i])=>old[i]));
  const rules=text=>text.split('\n[Rule]\n')[1].split('\n[')[0];
  for(const channel of ['Raw','CDN']) for(const mode of ['Rules','Full','Lite']) {
    for(const old of [Array(39).fill(true),Array(39).fill(false),Array.from({length:39},(_,i)=>i%3!==0)]) {
      const flags=upgrade(old);
      const output=await run(flags,channel,mode);
      assert.ok(rules(output)===rules(await run(old,channel,mode)));
      const state=JSON.parse(device([],false,mode+':P4'+flags.map(Number).join('')+':'+channel+':Local').invoke('/state').body);
      assert.ok(state.snapshot&&!state.invalidRules);
      assert.deepEqual(state.detail,flags.slice(11));
    }
  }
  for(const [id] of review.layout) for(const on of [false,true]) {
    const flags=Array(39).fill(!on).concat(refs.map(([key])=>key===id?on:!on));
    const output=await run(flags);
    assert.doesNotMatch(output,/promax-gate|SCRIPT,PROMAX Studio|# StudioSlice/);
    const used=[...rules(output).matchAll(/\/Purpose\/P4([A-Za-z]+)_/g)].map(m=>m[1]);
    assert.ok(used.length>0,id);
    assert.ok(used.every(k=>(k===id)===on),id);
  }
  for(const arg of ['Rules:P4'+'1'.repeat(77)+':Raw:Local','Rules:P4'+'1'.repeat(78)+':Raw'])
    assert.ok(JSON.parse(device([],false,arg).invoke('/state').body).invalidRules);
});

const liveOrder=['CnameAd','CnameTrack','Micro','Click','Phish','Mining','Push','Device','Delivery','Analytics'];
const liveOwners=[1,3,5,9,10,21,22,23,24,25];
test('P5 reads only live P4 residuals, preserves matcher order, conflicts and counts',()=>{
  const dir='rulesets/Studio/Purpose/', read=name=>fs.readFileSync(dir+name,'utf8').trimEnd().split('\n').filter(x=>x&&!x.startsWith('#'));
  const index=new Map(read('../live.tsv').map(line=>{
    const [host,id,feeds]=line.split('\t');
    return [host,{id,ordinary:feeds.split(',').some(feed=>feed.startsWith('other_'))}];
  }));
  const counts=require('../../rulesets/Studio/Purpose/live.json');
  const revisions=new Set(fs.readFileSync(dir+'../live.tsv','utf8').split(/\r?\n/).filter(l=>l.startsWith('# ')));
  const purposes=new Map(read('../live-sources.tsv').map(l=>l.split('\t').slice(0,2)));
  const typed=new Map();
  for(const line of read('typed-review.tsv')){
    const [base,row,feed,,,digest]=line.split('\t');
    assert.match(row,/^DOMAIN-WILDCARD,[a-z0-9.*-]+$/);
    assert.ok(row.includes('*') && base.startsWith('Other_AdBlock_Advertising_'));
    if(revisions.has('# '+feed+' '+digest)) typed.set(base+'\t'+row,purposes.get(feed));
  }
  const emitted=new Map(Array.from(studio.matchAll(/^# StudioLive (\w+\.list) ([A-Za-z,]+)$/gm),m=>[m[1],m[2]]));
  const p4=new Set(Array.from(studio.matchAll(/^# StudioSlice (\w+\.list) /gm),m=>m[1]));
  const check=new Map();
  for(const [name,expected] of Object.entries(counts)){
    const pending=read((p4.has(name)?'P4Pending_':'')+name);
    const tally={},buckets=new Map();
    for(const row of pending){
      const host=row.match(/^DOMAIN(?:-SUFFIX)?,([^,]+)$/)?.[1];
      const entry=index.get(host);
      let id=entry && (!entry.ordinary || /^Other_AdBlock_(Advertising|Privacy)_/.test(name)) ? entry.id : 'Pending';
      if(!host) id=typed.get(name+'\t'+row)||'Pending';
      tally[id]=(tally[id]||0)+1;
      if(id==='Conflict') id='Pending';
      if(id!=='Pending') assert.ok(liveOrder.includes(id));
      if(!buckets.has(id)) buckets.set(id,[]);
      buckets.get(id).push(row);
      if(host) check.set(host,id);
    }
    assert.deepEqual(tally,expected,name);
    if(buckets.size===1&&buckets.has('Pending')) continue;
    assert.equal(emitted.get(name),[...buckets.keys()].sort().join(','),name);
    emitted.delete(name);
    if(buckets.size>1) for(const [key,rows] of buckets) assert.deepEqual(read('P5'+key+'_'+name),rows);
  }
  assert.equal(emitted.size,0);
  for(const host of read('../review-conflicts.txt')) if(check.has(host)) assert.equal(check.get(host),'Pending');
});

test('P5 old choices are lossless and each live purpose is independently switchable',async()=>{
  const source=invoke('/').body.match(/<script>([\s\S]+)<\/script>/)[1];
  const compile=vm.runInNewContext('('+source.slice(source.lastIndexOf('async function compileNative')),
    {crypto:require('node:crypto').webcrypto,TextEncoder,TextDecoder});
  const sha=studio.match(/^#!hub-payload=([a-f0-9]{64})$/m)[1];
  const run=(flags,channel='Raw',mode='Rules')=>compile(Buffer.from(studio),sha,mode,channel,flags,catalogV3.options,review.layout,liveOrder.map(id=>[id]));
  const upgrade=old=>old.concat(liveOrder.flatMap(()=>liveOwners.map(i=>old[i])));
  const rules=text=>text.split('\n[Rule]\n')[1].split('\n[')[0];
  for(const channel of ['Raw','CDN']) for(const mode of ['Rules','Full','Lite']) {
    for(const old of [Array(78).fill(true),Array(78).fill(false),Array.from({length:78},(_,i)=>i%3!==0)]) {
      const flags=upgrade(old);
      const output=await run(flags,channel,mode);
      assert.ok(rules(output)===rules(await run(old,channel,mode)));
      const state=JSON.parse(device([],false,mode+':P5'+flags.map(Number).join('')+':'+channel+':Local').invoke('/state').body);
      assert.ok(state.snapshot&&!state.invalidRules);
      assert.deepEqual(state.detail,flags.slice(11));
    }
  }
  for(const key of liveOrder) for(const on of [false,true]){
    const flags=Array(78).fill(!on).concat(liveOrder.flatMap(id=>liveOwners.map(()=>key===id?on:!on)));
    const output=await run(flags);
    assert.doesNotMatch(output,/promax-gate|SCRIPT,PROMAX Studio|# StudioLive/);
    const used=[...rules(output).matchAll(/\/Purpose\/P5([A-Za-z]+)_/g)].map(m=>m[1]);
    assert.ok(used.every(k=>(k===key)===on),key);
    // A live source can have no current matches. Whole partitions use the
    // original URL. Only a partially selected partition emits child URLs.
    const expected=[];
    for(const [base,counts] of Object.entries(require('../../rulesets/Studio/Purpose/live.json'))){
      const ids=[...new Set(Object.keys(counts).map(id=>id==='Conflict'?'Pending':id))];
      const subset=ids.filter(id=>(id===key)===on);
      if(subset.length!==ids.length) for(const id of subset) expected.push('P5'+id+'_'+base);
    }
    const paths=[...rules(output).matchAll(/\/Purpose\/(P5\w+\.list)/g)].map(m=>m[1]);
    assert.deepEqual([...new Set(paths)].sort(),expected.sort(),key);
    assert.doesNotMatch(rules(output),/NOT,\(\(RULE-SET,[^,]+\/P5/);
  }
  for(const arg of ['Rules:P5'+'1'.repeat(177)+':Raw:Local','Rules:P5'+'1'.repeat(178)+':Raw'])
    assert.ok(JSON.parse(device([],false,arg).invoke('/state').body).invalidRules);
});
