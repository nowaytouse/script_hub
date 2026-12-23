const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const script = new vm.Script(fs.readFileSync('modules/source/scripts/promax-studio.js', 'utf8'));
const origin = 'http://promax.studio.invalid';
const secret = 'test-only-synthetic-key';
const gate = new vm.Script(fs.readFileSync('modules/source/scripts/promax-gate.js', 'utf8'));
const types = 'apps ads pcdn privacy tracking security intel drop ports anti ultimate'.split(' ');
const studio = fs.readFileSync('modules/surge/studio/github/PROMAX-Studio.sgmodule','utf8');

// Evaluate the published switches independently of the Rust serializer.
function profile(text, mode, source) {
  const vars = {HubMode:mode, HubSource:source, StudioKey:secret};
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
  const dir = 'modules/surge/head_expanse/github/';
  const classic = fs.readFileSync(dir + fs.readdirSync(dir).find(n=>n.includes('PROMAX') && n.endsWith('.sgmodule')),'utf8');
  const sections = text => Object.fromEntries(text.split(/^\[/m).filter(Boolean).map(chunk => {
    const [name,...rows] = chunk.trim().split('\n');
    return [name.slice(0,-1),rows.filter(row=>!row.startsWith('PROMAX Studio '))];
  }));
  for (const source of ['Raw','CDN']) for (const mode of ['Rules','Lite','Full']) {
    const output = profile(studio,mode,source);
    const ref = sections(profile(classic,mode,source));
    const actual = sections(output);
    for (const name of ['Script','MITM','URL Rewrite','Map Local','IP Rewrite','Body Rewrite']) {
      assert.deepEqual(actual[name],mode==='Rules'?[]:ref[name],mode+' '+source+' '+name);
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
        .map(row => row.replace(/^AND,\(\(([^,]+,[^,]+)(.*?)\),\(SCRIPT,PROMAX Studio (\w+)\)\),(.+)$/, '$3:$1,$4$2'));
      assert.deepEqual(actual.sort(), expected, source + ' ' + mode);
    }
  }
});

function device(modules = [], fail = false) {
  const saved = new Map();
  const $persistentStore = {
    read:key => saved.get(key),
    write(data,key) { if (!fail) saved.set(key,data); return !fail; }
  };
  function invoke(path, patch, overrides = {}) {
    let response;
    const headers = {'X-Studio-Key':secret, Origin:origin, 'Content-Type':'application/json'};
    script.runInNewContext({
      $argument:secret + ':Rules', $persistentStore,
      $request:{url:origin + path, headers, method:patch ? 'POST':'GET', body:JSON.stringify(patch), ...overrides},
      $httpAPI(method, route, body, cb) {
        assert.equal(route, '/v1/modules');
        assert.equal(method, 'GET');
        cb({modules});
      },
      $done(out) { assert.equal(response, undefined); response = out.response; }
    });
    assert.ok(response);
    assert.ok(!response.body.includes(secret));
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
test('single module connects every switch and exposes the maximum preset', () => {
  const page = invoke('/');
  assert.match(page.headers['Content-Security-Policy'], /frame-ancestors 'none'/);
  new vm.Script(page.body.match(/<script>([\s\S]+)<\/script>/)[1]);
  assert.ok(page.body.includes('全选') && !page.body.includes('install-module'));
  const state = JSON.parse(invoke('/state').body);
  assert.deepEqual(Object.keys(state.current), types);
  const resources = new Set();
  for (const key of types) {
    assert.ok(studio.includes('(SCRIPT,PROMAX Studio ' + key + '))'));
    assert.ok(studio.includes('PROMAX Studio ' + key + ' = type=rule,'));
    assert.ok(studio.includes('promax-gate.js,argument=' + key + ','));
  }
  for (const [,path] of studio.matchAll(/RULE-SET,https:\/\/raw\.githubusercontent\.com\/nowaytouse\/script_hub\/master\/(rulesets\/[^,]+),/g)) {
    assert.ok(!resources.has(path) && fs.existsSync(path), path);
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

test('all switches survive re-read and are independent in the actual gate', () => {
  const {invoke,matches} = device();
  assert.ok(types.every(k=>!matches(k)));
  assert.equal(invoke('/apply',Object.fromEntries(types.map(k=>[k,true]))).status,200);
  assert.ok(types.every(matches));
  assert.equal(invoke('/apply',{pcdn:false}).status,200);
  assert.equal(JSON.parse(invoke('/state').body).current.pcdn,false);
  for (const k of types) assert.equal(matches(k),k!=='pcdn');
  assert.equal(invoke('/apply',{pcdn:false}).status,409);
  assert.equal(device([],true).invoke('/apply',{ads:true}).status,409);
});

test('bad writes and conflicting modules never enable a gate', () => {
  for (const patch of [{arbitrary:true},{ads:1},{},[]]) assert.equal(invoke('/apply',patch).status,400);
  for (const headers of [{},{Origin:'https://another.invalid','X-Studio-Key':secret,'Content-Type':'application/json'}]) {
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
  const elements = {dashboard:{hidden:true}, connection:{}, connect:{}, refresh:{}, key:{value:secret},
    error:{}, apply:{}, presets:{append(){}}};
  let fetched = false;
  vm.runInNewContext(page.match(/<script>([\s\S]+)<\/script>/)[1], {
    document:{getElementById:id => elements[id],createElement:()=>({})},
    AbortSignal, fetch: async path => {
      fetched = path === '/state';
      return {status:403,json:async()=>({error:'invalid'})};
    }
  });
  await elements.connect.onclick();
  assert.ok(fetched);
  assert.equal(elements.error.textContent,'invalid');
  assert.equal(elements.connect.disabled,false);
});
