const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const script = new vm.Script(fs.readFileSync('modules/source/scripts/promax-studio.js', 'utf8'));
const origin = 'http://promax.studio.invalid';
const secret = 'test-only-synthetic-key';
const installed = name => ({name, enabled:false, header:{name,category:'PROMAX Studio'}});
function invoke(path, patch, overrides = {}, modules = [installed('PROMAX-ads')], fail = false) {
  const writes = [];
  let response;
  const headers = {'X-Studio-Key':secret, Origin:origin, 'Content-Type':'application/json'};
  script.runInNewContext({
    $argument:secret,
    $request:{url:origin + path, headers, method:patch ? 'POST':'GET', body:JSON.stringify(patch), ...overrides},
    $httpAPI(method, route, body, cb) {
      assert.equal(route, '/v1/modules');
      if (method === 'GET') return cb({modules});
      assert.equal(method,'POST');
      writes.push(JSON.parse(JSON.stringify(body)));
      if (!fail) for (const m of modules) if (Object.hasOwn(body,m.name)) m.enabled = body[m.name];
      cb({});
    },
    $done(out) { assert.equal(response, undefined); response = out.response; }
  });
  assert.ok(response);
  assert.ok(!response.body.includes(secret));
  return {...response, writes};
}

test('local page and every control correspond to real published modules', () => {
  const page = invoke('/');
  assert.match(page.headers['Content-Security-Policy'], /frame-ancestors 'none'/);
  new vm.Script(page.body.match(/<script>([\s\S]+)<\/script>/)[1]);
  const state = JSON.parse(invoke('/state', null, {}, [installed('private-name')]).body);
  assert.equal(Object.keys(state.current).length, 11);
  assert.ok(!JSON.stringify(state).includes('private-name'));
  const resources = new Set();
  for (const key of Object.keys(state.current)) {
    assert.ok(page.body.includes('"' + key + '"'));
    const text = fs.readFileSync('modules/surge/studio/github/PROMAX-' + key + '.sgmodule','utf8');
    assert.ok(text.startsWith('#!name=PROMAX-' + key + '\n'));
    assert.ok(text.includes('[Rule]'));
    for (const [,path] of text.matchAll(/raw\.githubusercontent\.com\/nowaytouse\/script_hub\/master\/(rulesets\/[^,]+),/g)) {
      assert.ok(!resources.has(path) && fs.existsSync(path), path);
      resources.add(path);
    }
  }
  assert.ok(resources.size > 20);
  const peers = new Set(fs.readFileSync('modules/surge/studio/github/PROMAX-pcdn.sgmodule','utf8')
    .split('\n').filter(s => s.startsWith('DOMAIN')).map(s => s.split(',')[1]));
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

test('writes only installed Studio switches and verifies readback', () => {
  const result = invoke('/apply',{ads:true});
  assert.deepEqual(result.writes,[{'PROMAX-ads':true}]);
  assert.equal(JSON.parse(result.body).current.ads,true);
  assert.equal(invoke('/apply',{ads:true},{},undefined,true).status,409);
  for (const patch of [{ads:false},{pcdn:true},{ads:1},{arbitrary:true},{}]) {
    assert.deepEqual(invoke('/apply',patch).writes,[]);
  }
  for (const headers of [{},{Origin:'https://another.invalid','X-Studio-Key':secret,'Content-Type':'application/json'}]) {
    assert.equal(invoke('/apply',{ads:true},{headers}).status,403);
  }
  const classic = {name:'🚫 Universal Ad-Blocking Rules (PROMAX)',enabled:true};
  const ads = installed('PROMAX-ads');
  assert.equal(invoke('/apply',{ads:true},{},[classic,ads]).status,409);
  ads.enabled=true;
  assert.equal(invoke('/apply',{ads:false},{},[classic,ads]).status,200);
  assert.equal(classic.enabled,true);
  assert.equal(invoke('/apply',{ads:true},{},[ads,ads]).status,409);
  assert.equal(invoke('/apply',{ads:true},{},[{...ads,'load-error':'fail'}]).status,409);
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
