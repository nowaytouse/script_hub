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
function profile(text, mode, source) {
  const vars = {HubMode:mode, HubSource:source};
  return text.replace(/\{\{\{(\w+)\}\}\}/g, (_,name) => vars[name]).split('\n').map(line => {
    const m = line.match(/^#!REQUIREMENT "([^"]+)" (.+)$/);
    if (!m) return line;
    const enabled = m[1].split(' OR ').some(group => group.split(' AND ').every(test => {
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

test('Studio limits every explicit action to one enabled scope and never retries it as plain REJECT', () => {
  const dir = 'modules/surge/head_expanse/github/';
  const classic = fs.readFileSync(dir+fs.readdirSync(dir).find(name=>name.includes('PROMAX')),'utf8');
  for (const source of ['Raw','CDN']) {
    const assigned = new Set();
    const rules = profile(studio,'Rules',source).split('\n');
    for (const row of rules) {
      const m = row.match(/^AND,\(\((DOMAIN(?:-SUFFIX)?,[^,]+),extended-matching\).*?,\(SCRIPT,PROMAX Studio \w+\)\),REJECT-(?:NO-)?DROP$/);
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
      const matchers = [];
      for (const row of rows) {
        const m = row.match(/^((?:DOMAIN(?:-SUFFIX)?|RULE-SET),[^,]+),REJECT,(.+)$/);
        if (m && owner!=='drop') matchers.push('('+m[1]+','+m[2].replace(',pre-matching','')+')');
      }
      const expected = matchers.length ? groups.map(g=>
        'AND,('+union(g.terms.map(t=>'('+t+',extended-matching)'))+','+union(matchers)+'),'+g.action+',pre-matching') : [];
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
        const literal=row.match(/^AND,\((\(DOMAIN(?:-SUFFIX)?,[^,]+,extended-matching\)).*?,\(SCRIPT,PROMAX Studio (\w+)\)\),REJECT-(?:NO-)?DROP$/);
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
        assert.ok(rows.slice(first).every(row=>!row.startsWith('AND,') || row.endsWith(',REJECT') || refinement(row)));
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
    else index(line.slice(6));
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
      assert.deepEqual(addon.Rule,actual.Rule.filter(row=>row.startsWith('IP-CIDR')));
      for (const name of ['Script','MITM','URL Rewrite','Map Local','IP Rewrite','Body Rewrite']) {
        assert.deepEqual(addon[name],ref[name],mode+' extension '+name);
      }
    }
    assert.equal(output.match(/^PROMAX Studio = /gm).length,1);
    assert.equal(output.match(/^PROMAX Studio \w+ = type=rule/gm).length,11);
    assert.ok(actual.Rule.every(row => row.startsWith('AND,') || (mode!=='Rules' && row.startsWith('IP-CIDR'))));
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
  assert.ok(page.body.includes('全选') && !page.body.includes('PROMAX-ads.sgmodule'));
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
    const peer = line.match(/^AND,\(\((DOMAIN(?:-SUFFIX)?),([^,]+)/);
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

test('first connection works before any switches exist', async () => {
  const page = invoke('/').body;
  const elements = {dashboard:{hidden:true}, connection:{}, connect:{}, refresh:{},
    error:{}, apply:{}, presets:{append(){}}};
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
