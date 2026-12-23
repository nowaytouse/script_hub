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

test('both channels keep the console independent of native Full and Lite sections', () => {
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
    // Only security-owned, plain HTTP rejects may be omitted from native processing.
    const security = new Set(fs.readFileSync('rulesets/AdBlock/AdBlock_Security_other_extra.list','utf8')
      .split('\n').filter(x => x.startsWith('URL-REGEX,^http:')).map(x => x.slice(10)+' _ reject'));
    ref['URL Rewrite'] = ref['URL Rewrite'].filter(row=>!security.has(row));
    ref['IP Rewrite'] = ref['IP Rewrite'].filter(outsideDrop);
    const actual = sections(output);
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
      return profile(layer,'Rules',source).split('\n').slice(1)
        .map(row => key + ':' + row.replace(',pre-matching',''));
    }).sort();
    for (const mode of ['Rules','Lite','Full']) {
      const actual = profile(studio,mode,source).split('\n').filter(row => row.startsWith('AND,'))
        .map(row=>row.replace(/,\(NOT,\(\(RULE-SET,[^()]+\)\)\)/,''))
        .map(row => row.replace(/^AND,\(\(([^,]+,[^,]+)(.*?)\),\(SCRIPT,PROMAX Studio (\w+)\)\),(.+)$/, '$3:$1,$4$2'));
      assert.deepEqual(actual.sort(), expected, source + ' ' + mode);
    }
  }
});

function device(modules = [], fail = false, fixed = 'Rules') {
  const saved = new Map();
  const $persistentStore = {
    read:key => saved.get(key),
    write(data,key) { if (!fail) saved.set(key,data); return !fail; }
  };
  function invoke(path, patch, overrides = {}) {
    let response;
    const headers = {'X-Studio-Request':'1', Origin:origin, 'Content-Type':'application/json'};
    script.runInNewContext({
      $argument:fixed, $persistentStore,
      $request:{id:'123-456',url:origin + path, headers, method:patch ? 'POST':'GET', body:JSON.stringify(patch), ...overrides},
      $httpAPI(method, route, body, cb) {
        if (route === '/v1/requests/active') {
          assert.equal(method,'GET');
          return cb({requests:[{id:456,URL:overrides.url || origin + path,local:true,...overrides.connection}]});
        }
        assert.equal(route, '/v1/modules');
        if (method === 'POST') {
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
  return {invoke,matches};
}

const {invoke} = device();
const allOn = Object.fromEntries(types.map(k=>[k,true]));
const addon = (name, enabled=false) => ({name:'PROMAX-Studio-'+name,enabled,header:{category:'PROMAX Studio'}});
test('deselecting any category stops managed native layers before committing and never re-enables them', () => {
  for (const mode of ['Lite','Full']) {
    const modules=[addon(mode)], d=device(modules);
    const enable=()=>d.invoke('/mode',{from:'Rules',to:mode});
    assert.equal(enable().status,409);
    assert.equal(d.invoke('/apply',allOn).status,200);
    for (const key of types) {
      assert.equal(enable().status,200);
      const result=d.invoke('/apply',{[key]:false});
      assert.equal(result.status,200);
      assert.equal(JSON.parse(result.body).active,'Rules');
      assert.equal(modules[0].enabled,false);
      for (const k of types) assert.equal(d.matches(k),k!==key);
      assert.equal(d.invoke('/apply',{[key]:true}).status,200);
      assert.equal(modules[0].enabled,false);
    }
  }
});
test('failed module shutdown cannot be reported as a successful category change', () => {
  const modules=[addon('Full',true)];
  const d=device(modules);
  assert.equal(d.invoke('/apply',allOn).status,200);
  assert.equal(d.invoke('/apply',{ads:false},{failModules:true}).status,409);
  assert.equal(d.matches('ads'),true);
  assert.equal(modules[0].enabled,true);
});
test('fixed native processing persists and partial edits need explicit acknowledgment', () => {
  for (const fixed of ['Full','Lite']) {
    const d=device([],false,fixed);
    assert.equal(d.invoke('/apply',allOn).status,200);
    assert.equal(d.invoke('/apply',{apps:false}).status,409);
    assert.equal(d.matches('apps'),true);
    const result=d.invoke('/apply',{apps:false},{headers:{'X-Studio-Request':'1',Origin:origin,'Content-Type':'application/json','X-Studio-Rule-Only':fixed}});
    assert.equal(result.status,200);
    assert.equal(JSON.parse(result.body).mode,fixed);
    assert.equal(d.matches('apps'),false);
  }
});
test('mode changes only switch the two native extensions, never a fixed profile', () => {
  const modules=['Lite','Full'].map(m=>({name:'PROMAX-Studio-'+m,enabled:false,header:{category:m==='Full'?'『 🔝 Head Expanse › 首端扩域 』':'PROMAX Studio'}}));
  const d=device(modules);
  assert.equal(d.invoke('/apply',allOn).status,200);
  const change=(from,to)=>d.invoke('/mode',{from,to});
  assert.equal(change('Rules','Lite').status,200);
  assert.equal(change('Rules','Full').status,409);
  assert.equal(change('Lite','Full').status,200);
  assert.deepEqual(modules.map(m=>m.enabled),[false,true]);
  assert.equal(change('Full','Rules').status,200);
  assert.equal(change('Rules','other').status,400);
  assert.equal(device().invoke('/mode',{from:'Rules',to:'Full'}).status,409);
  assert.equal(d.invoke('/mode',{from:'Rules',to:'Full'},{failModules:true}).status,409);
  assert.equal(device(modules,false,'Full').invoke('/mode',{from:'Rules',to:'Lite'}).status,409);
  modules.forEach(m=>m.enabled=true);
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
  for (const [,path] of studio.matchAll(/RULE-SET,https:\/\/raw\.githubusercontent\.com\/nowaytouse\/script_hub\/master\/(rulesets\/[^,]+),/g)) {
    assert.ok(!resources.has(path) && fs.existsSync(path), path);
    if (path.endsWith('_Exceptions.list')) continue;
    resources.add(path);
  }
  assert.ok(resources.size > 20);
  const peers = new Set(Array.from(studio.matchAll(/AND,\(\(DOMAIN(?:-SUFFIX)?,([^,]+),extended-matching\),\(SCRIPT,PROMAX Studio pcdn\)/g),m=>m[1]));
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
  const hosts = new Map(), broad = [], masks = new Map();
  const rows = file => fs.readFileSync(file,'utf8').split('\n').filter(s=>s && !s.startsWith('#'));
  function add(key,kind,host) {
    if (hosts.has(host)) assert.fail('duplicate host: '+host);
    hosts.set(host, key+(kind==='DOMAIN-SUFFIX'?'*':''));
  }
  for (const line of profile(studio,'Rules','Raw').split('\n')) {
    const owner = line.match(/SCRIPT,PROMAX Studio (\w+)/)?.[1];
    if (!owner) continue;
    const peer = line.match(/^AND,\(\((DOMAIN(?:-SUFFIX)?),([^,]+)/);
    if (peer) add(owner,peer[1],peer[2]);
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
