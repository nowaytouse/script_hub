// Surge http-request script. Never forward arbitrary browser input to the HTTP API.
const groups=[
 ['内容与流量',[
 ['apps','应用广告','应用内的广告域名，不修改应用响应。'],
 ['ads','通用广告','广告联盟与常见投放域名。'],
 ['pcdn','PCDN 与分发','含视频分发、部分游戏更新与 STUN，播放或联机异常时可关闭。']]],
 ['隐私与追踪',[
 ['privacy','隐私保护','统计、遥测及常见跟踪清单。'],
 ['tracking','隐蔽追踪','CNAME 伪装和邮件追踪域名。']]],
 ['安全与防火墙',[
 ['security','基础安全','恶意域名、劫持与部分 HTTPDNS。'],
 ['intel','威胁情报','仿冒登录、恶意软件及 HaGeZi TIF。'],
 ['drop','高风险 IP','Spamhaus DROP 网段，仅匹配 IP，不触发解析。'],
 ['ports','端口防火墙','按端口拒绝连接，可能影响游戏与局域网服务。']]],
 ['混合清单',[
 ['anti','Anti-AD','混合清单，已分离识别出的视频 PCDN。'],
 ['ultimate','HaGeZi Ultimate','混合广告、追踪和安全规则，误拦风险较高。']]]
];
const keys = groups.flatMap(group => group[1].map(option => option[0]));
const presets = ['全部','自定义'];
const templateURL = 'https://raw.githubusercontent.com/nowaytouse/script_hub/master/modules/surge/studio/github/PROMAX-Studio.sgmodule';

function reply(status, data) {
  const html = typeof data === 'string';
  $done({response: {status, headers: {
    'Content-Type': (html ? 'text/html' : 'application/json') + '; charset=utf-8',
    'Content-Security-Policy': "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self' " + templateURL + "; frame-ancestors 'none'; base-uri 'none'; form-action 'none'",
    'X-Frame-Options': 'DENY', 'X-Content-Type-Options': 'nosniff',
    'Cache-Control': 'no-store', 'Referrer-Policy': 'no-referrer'
  }, body: html ? data : JSON.stringify(data)}});
}

const storageKey = 'hub.promax.studio.v1';
// Older subscriptions pass the mode alone. The fixed N order is the v1
// key order above, independent of Raw/CDN and of the optional Full layer.
const argument = typeof $argument === 'string' ? $argument : '';
const [mode,selection='Web',source='Raw',instance,...extra] = argument.split(':');
const local = instance === 'Local';
const moduleName = local ? 'PROMAX-Studio-Local' : 'PROMAX-Studio';
const snapshot = /^N[01]{11}$/.test(selection);
const invalidRules = (!snapshot && (selection !== 'Web' || local)) ||
  !['Raw','CDN'].includes(source) || (instance!==undefined && !local) || extra.length!==0;
const extensions = ['Lite','Full'];
const addonName = name => 'PROMAX-Studio-' + name;

// Only authenticated local control-plane operations are noted. Never log
// URLs, request bodies, headers, subscription contents or per-flow matches.
function record(message) {
  try { if (typeof $surge !== 'undefined') $surge.logbook('PROMAX Studio ' + message); } catch (_) {}
}

function switches() {
  if (snapshot) return Object.fromEntries(keys.map((key,i) => [key, selection[i+1] === '1']));
  const saved = $persistentStore.read(storageKey);
  let values;
  try { values = typeof saved === 'string' && saved.length <= 4096 ? JSON.parse(saved) : {}; } catch (_) { values = {}; }
  const current = {};
  for (const key of keys) current[key] = !!values && Object.prototype.hasOwnProperty.call(values, key) && values[key] === true;
  return current;
}

function read(callback) {
  $httpAPI('GET', '/v1/modules', null, result => {
    if (!result || !Array.isArray(result.modules)) {
      record('state unavailable: module API failed');
      return reply(503, {error:'无法读取 Surge 模块，请检查本机服务。'});
    }
    const controllers = result.modules.filter(m => m.enabled && [m.name,m.header?.name].some(name=>
      ['PROMAX-Studio','PROMAX-Studio-Local'].includes(name)));
    const self = controllers.find(m => m.name===moduleName && m.header?.name===moduleName);
    const conflict = controllers.length>1 || (controllers.length===1 && !self) ||
      result.modules.some(m => m.enabled &&
      [m.name, m.header?.name].some(name =>
        /Universal Ad-Blocking Rules.*PROMAX|PROMAX Studio \(Local\)/i.test(name) ||
        ['Hub • Studio Rules','Hub • Reviewed hosts','Hub • App filters'].includes(name) ||
        keys.some(k => name === 'PROMAX-' + k)));
    const available = [], enabled = [];
    for (const name of extensions) {
      const candidates = result.modules.filter(m=>m.name===addonName(name));
      const addon = candidates[0];
      if (candidates.length>1 || (addon && !['『 🔝 Head Expanse › 首端扩域 』','PROMAX Studio'].includes(addon.header?.category))) {
        return reply(409,{error:'扩展重复或来源无法确认，请检查 Surge 模块列表。'});
      }
      if (addon?.enabled) enabled.push(name);
      if (addon && !addon['load-error']) available.push(name);
    }
    const version = /^\d{4}\.\d{1,2}\.\d{1,2}\.\d{1,6}$/.test(self?.header?.version) ? self.header.version : undefined;
    const digest = self?.header?.['hub-payload'];
    const binding = !self?.['load-error'] && typeof digest==='string' && /^[a-f0-9]{64}$/.test(digest) &&
      argument.split(':').length>=3 ? digest : null;
    let current;
    try { current = switches(); } catch (_) {
      record('state unavailable: persistence read failed');
      return reply(503,{error:'无法读取本地开关，请重试。'});
    }
    callback({current, mode, version, conflict, available, snapshot, local, source:invalidRules ? null : source, binding,
      invalidRules, active:enabled.join('+') || 'Rules'});
  });
}

function serve() {
  const {method, url, headers, body} = $request;
  const origin = url.startsWith('https:') ? 'https://promax.studio.invalid' : 'http://promax.studio.invalid';
  if (!url.startsWith(origin + '/')) return reply(400, {error:'无效地址。'});
  if (method === 'GET' && url === origin + '/') return reply(200, page());
  const header = name => headers[Object.keys(headers).find(h => h.toLowerCase() === name)];
  if (!['Rules','Full','Lite'].includes(mode)) {
    return reply(403, {error:'请先更新 PROMAX-Studio 模块，请核对当前处理模式。'});
  }
  if (header('x-studio-request') !== '1' || (header('origin') && header('origin') !== origin) ||
      (header('sec-fetch-site') && header('sec-fetch-site') !== 'same-origin')) {
    return reply(403, {error:'请直接从本机打开 Studio。'});
  }
  if (typeof $httpAPI !== 'function') {
    return reply(503, {error:'当前 Surge 未提供脚本控制接口，未更改设置。无需在网页输入 HTTP API 密码。'});
  }
  // Surge prefixes the numeric request ID with the engine start time on macOS.
  const id = String($request.id).match(/^(?:\d+-)?(\d+)$/)?.[1];
  $httpAPI('GET', '/v1/requests/active', null, result => {
    const matches = Array.isArray(result?.requests) && id &&
      result.requests.filter(r => String(r.id) === id && r.URL === url);
    if (!matches || matches.length !== 1 || matches[0].local !== true) {
      return reply(403, {error:'Surge 未确认本机连接。请在本机重新打开控制台并重试。'});
    }
    handle(method, url, origin, header, body);
  });
}

// Only on an explicit local request. Surge returns all definitions. Never
// access paths, keys, policy groups, error details, or individual traffic.
function inspectRulesets() {
  const unavailable = () => reply(503,{error:'无法核实 Studio 规则集，请在 Surge 主应用中检查外部资源。'});
  try {
    $httpAPI('GET','/v1/external_resources',null,result=>{
      const entries = result?.defines;
      if (!Array.isArray(entries) || entries.length > 8192) return unavailable();
      const counts = {total:0, ready:0, missing:0, unknown:0, updating:0, errors:0};
      for (const row of entries) {
        if (row?.fromModule!==moduleName || row.type!=='ruleset' || row.local!==false) continue;
        ++counts.total;
        if (row.ready === true) ++counts.ready;
        else if (row.ready === false) ++counts.missing;
        else ++counts.unknown;
        if (row.updating === true) ++counts.updating;
        if (Object.prototype.hasOwnProperty.call(row,'error')) ++counts.errors;
      }
      return counts.total ? reply(200,counts) : unavailable();
    });
  } catch (_) { unavailable(); }
}

function handle(method, url, origin, header, body) {
  if (method === 'GET' && url === origin + '/resources') return inspectRulesets();
  if (method === 'GET' && url === origin + '/state') return read(state => reply(200, state));
  if (method !== 'POST' || ![origin + '/apply',origin + '/mode'].includes(url) || header('origin') !== origin ||
      header('content-type') !== 'application/json' || typeof body !== 'string' || body.length > 4096) {
    return reply(400, {error:'请求无效。'});
  }
  let patch;
  try { patch = JSON.parse(body); } catch (_) { return reply(400, {error:'数据无效。'}); }
  if (url === origin + '/mode') {
    if (local || invalidRules) return reply(409, {error:'请生成新的本机模块。'});
    if (!patch || Object.keys(patch).length !== 2 || typeof patch.from !== 'string' ||
        !['Rules','Full'].includes(patch.to)) return reply(400, {error:'无效模式。'});
    return read(state => {
      const {from,to} = patch;
      if (from !== state.active || from === to || (to !== 'Rules' &&
          (state.conflict || mode !== 'Rules' || !state.available.includes(to) || from.includes('+')))) {
        record('mode not applied: extension or state conflict');
        return reply(409,{...state,error:'扩展未就绪或状态已变化，请重新检查。'});
      }
      const changes = {};
      for (const name of extensions) {
        if (from.split('+').includes(name) !== (name===to)) changes[addonName(name)] = name===to;
      }
      $httpAPI('POST','/v1/modules',changes,()=>read(after=>{
        const ok = after.active===to && (to==='Rules' || (after.available.includes(to)));
        record(ok ? 'mode verified: ' + from + ' -> ' + to : 'mode not applied: verification failed');
        reply(ok ? 200 : 409,{...after,error:ok ? '' : '未确认切换，请重新读取。'});
      }));
    });
  }
  // An old dashboard tab must never report that it changed static rules.
  if (snapshot || invalidRules) {
    return reply(409, {error:'请生成本机模块并在 Surge 启用后重新读取。'});
  }
  if (!patch || Array.isArray(patch) || typeof patch !== 'object' || !Object.keys(patch).length ||
      !Object.keys(patch).every(k => keys.includes(k) && typeof patch[k] === 'boolean')) {
    return reply(400, {error:'仅支持 Studio 分类开关。'});
  }
  read(state => {
    for (const [key, value] of Object.entries(patch)) {
      if (state.current[key] === value || (state.conflict && value)) {
        record('categories not applied: stale or conflicting state');
        return reply(409, { ...state, error:'状态有变化或存在冲突，已重新读取。'});
      }
    }
    const next = {...state.current, ...patch};
    // A category edit must never change the installed native layer.
    if (state.conflict || state.active.includes('+') || (mode !== 'Rules' && state.active !== 'Rules')) {
      record('categories not applied: module conflict');
      return reply(409,{...state,error:'请先停用重复模块，再应用分类。'});
    }
    let written = false, current = state.current;
    try {
      written = $persistentStore.write(JSON.stringify(next), storageKey);
      current = switches();
    } catch (_) {}
    const ok = written && keys.every(k => current[k] === next[k]);
    record(ok ? 'categories saved: ' + keys.filter(k => Object.prototype.hasOwnProperty.call(patch,k)).map(k => k + '=' + (current[k] ? 'on' : 'off')).join(', ') : 'categories not applied: persistence verification failed');
    reply(ok ? 200 : 409, {...state, current, message:ok ? '分类已保存，处理模式不变。' : '', error:ok ? '' : '未能保存所有开关，请重新读取。'});
  });
}

serve();

function page() {
  return `<!doctype html>
<html lang="zh-CN"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>PROMAX Studio · Surge 本地控制台</title>
<style>
:root{color-scheme:dark;--bg:#16161d;--panel:#22222c;--soft:#30303e;--line:#3b3b48;--ink:#faf9ff;--muted:#bebccb;--accent:#c4b5fd;font:16px/1.55 -apple-system,BlinkMacSystemFont,"PingFang SC",sans-serif}
*{box-sizing:border-box}body{margin:0;color:var(--ink);background:var(--bg);font-variant-numeric:tabular-nums}
main{width:min(1040px,93%);margin:auto;padding-bottom:36px}
header,.bar,label.row,.brand{display:flex;align-items:center;justify-content:space-between;gap:12px}
header{padding:22px 0;border-bottom:1px solid var(--line);margin-bottom:30px}
.brand{font-size:18px;font-weight:650}.brand svg{width:32px;height:32px;color:var(--accent)}
small,p,.small,footer{font-size:14px;color:var(--muted);text-wrap:pretty}p,h1,h2{margin:0}h1{font-size:30px}h2{font-size:19px}h1,h2{text-wrap:balance}
button,select,textarea{font:inherit;color:inherit;background:var(--soft);border:1px solid transparent;border-radius:10px;padding:9px 14px;min-height:44px;cursor:pointer}
button:hover:not(:disabled),select:hover{border-color:var(--accent)}button:disabled{opacity:.55;cursor:default}
:focus-visible{outline:3px solid var(--accent);outline-offset:3px}
.layout{display:grid;grid-template-columns:1.55fr 1fr;gap:32px;align-items:start;margin-top:24px}
fieldset{border:0;padding:0;margin:0;min-width:0}
.presets{display:grid;grid-template-columns:repeat(2,1fr);background:var(--panel);padding:5px;border-radius:14px;gap:4px}
.presets button{background:transparent;font-weight:600;padding:10px 3px}
.presets [aria-pressed=true],.main{background:var(--accent);color:#251842;font-weight:650}
#hint{padding:10px 2px 0;min-height:54px}
.caption{font-size:14px;font-weight:600;color:var(--accent);margin:20px 0 4px}
label.row{cursor:pointer;min-height:76px;border-bottom:1px solid var(--line);padding:11px 2px}
.row span{flex:1}.row small{display:block}.row b{font-weight:550}.row i{font-size:13px;color:var(--muted);font-style:normal}
input[type=checkbox]{appearance:none;flex:none;width:44px;height:26px;background:#585866;border-radius:20px;margin:0;cursor:pointer}
input[type=checkbox]::before{content:'';display:block;border-radius:50%;width:20px;height:20px;margin:3px;background:white}
input:checked{background:var(--accent)}input:checked::before{transform:translateX(18px);background:#251842}
@media(prefers-reduced-motion:no-preference){input::before{transition:transform .14s ease-out}}
aside{position:sticky;top:20px;padding:24px;background:var(--panel);border-radius:18px}

#status{color:var(--accent);font-size:14px}#stats{font-size:16px;font-weight:600;margin:6px 0}
#notices:not(:empty){border-left:3px solid #fcd34d;padding:1px 0 1px 10px;margin:14px 0;color:#fef3c7}
#install,#modes{display:flex;gap:12px;flex-wrap:wrap}#install a{color:var(--accent);padding:10px 0}
#modeHelp{display:block;margin:8px 0}
.source{margin:20px 0 14px}.source select{font-size:15px}
.actions{display:flex;gap:8px;margin:18px 0 12px}.actions button{flex:1}
summary{cursor:pointer;font-size:15px;color:var(--accent);padding:11px 0}
textarea{width:100%;height:200px;resize:vertical;font:12px/1.6 ui-monospace,monospace;cursor:text;overflow-wrap:anywhere}
footer{border-top:1px solid var(--line);margin-top:30px;padding-top:18px}
#download:not([hidden]){display:block;color:var(--accent);padding:10px 0}#outputMode{width:100%;margin:8px 0}#snapshot{margin:14px 0}#snapshot small{display:block;margin:6px 0}
#feedback{font-size:14px;color:var(--accent)}.mobile{display:none}
@media(max-width:780px){.layout{grid-template-columns:1fr;gap:22px}aside{position:static;padding:18px}main{width:91%}header{margin-bottom:18px;padding:14px 0}.brand{font-size:16px}.mobile{display:block;color:var(--accent);font-size:14px}header small{display:none}h1{font-size:25px}.row i{display:none}.presets{position:sticky;top:4px;z-index:1}#hint{min-height:auto}}
@media(forced-colors:active){input[type=checkbox]{appearance:auto}input::before{display:none!important}button[aria-pressed=true]{outline:2px solid Highlight}}
section,aside{min-width:0}
@media(max-width:420px){.presets button,.mobile{font-size:14px}.actions button{padding-inline:5px}#status{font-size:13px}.bar{gap:6px;flex-wrap:wrap}}

</style>
<main>
<header><div class="brand"><svg aria-hidden="true" viewBox="0 0 32 32" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round"><path d="M4 5L16 2L28 5V14Q28 24 16 30Q4 24 4 14Z"/><path d="M10 11V19M22 11V19M10 15H22"/></svg>PROMAX Studio</div><small>Script Hub　/　Surge 本地控制台</small><a class="mobile" href="#output">查看变更 ↓</a></header>
<div id="connection"><h1>连接 Surge</h1><p role="status" id="error"></p>
<button class="main" id="connect">重试连接</button></div>
<div id="dashboard" hidden>
<div class="bar"><h1>拦截策略 <small id="version"></small></h1><button id="refresh">重新读取</button></div>
<p id="instructions">实际拦截还取决于资源、索引和规则顺序。</p>
<div id="notices" role="alert"></div>
<fieldset><legend class="caption">处理模式 · <span id="native"></span></legend>
<div id="modes" role="group" aria-label="切换处理模式"></div>
<small id="modeHelp"></small>
<small>Rules 只用分类规则；Full 另加脚本、复写、MITM 和 IP Rewrite。分类与处理模式独立。关闭分类不会停用 Full 的独立处理。</small></fieldset>
<div class="layout"><section>
<div class="presets" id="presets" role="group" aria-label="分类"></div><p id="hint"></p>
<div id="options"></div></section>
<aside id="output"><div class="bar"><h2>本机模块</h2><span id="status"></span></div>
<p id="stats"></p><div id="changes"></div><p id="impact" role="status"></p><section id="snapshot">
<label for="outputMode">导出的处理模式</label>
<select id="outputMode"></select>
<small id="prepareHelp"></small>
<button id="prepare" class="main">生成原生模块</button>
<a id="download" download="PROMAX-Studio-Local.sgmodule" hidden>保存本机模块</a>
</section>
<details id="legacy"><summary>保留兼容开关</summary>
<small>只更新旧网页开关，分类仍会执行脚本。在 iOS 出现内存警告时请使用原生模块。</small>
<button id="apply">仅保存兼容开关</button></details>
<p id="feedback" role="status"></p>
<details><summary>规则集可用性</summary>
<small>点击时，Surge 在本机提供资源元数据。这里只统计 Studio 的远程规则集，不查看地址或下载资源。内容可用不代表已建立索引或实际命中。</small>
<button id="inspect">检查规则集</button><p role="status" id="resources"></p></details>
<a class="mobile" href="#dashboard">回到分类 ↑</a></aside></div></div></main>
<script>(${dashboard.toString()})(${JSON.stringify(groups)},${JSON.stringify(presets)},${JSON.stringify(templateURL)},${compileNative.toString()})</script></html>`;
}

// Only the browser reads the public template, once on demand. Neither the
// profile nor module text is requested from the Surge API. No user-supplied
// host, URL, policy, argument or response header becomes executable content.
async function compileNative(bytes, binding, mode, source, selected) {
  if (!/^[a-f0-9]{64}$/.test(binding) || !['Full','Rules','Lite'].includes(mode) ||
      !['Raw','CDN'].includes(source) || selected.length !== 11 ||
      !selected.every(v=>typeof v === 'boolean')) throw Error();
  const text = new TextDecoder('utf-8',{fatal:true}).decode(bytes).replace(/\r\n/g,'\n');
  const section = '\n[General]\n';
  const start = text.indexOf(section);
  if (start < 0 || start > 8192) throw Error();
  const payload = text.slice(start+section.length).trimEnd();
  const digest = await crypto.subtle.digest('SHA-256',new TextEncoder().encode(payload));
  const actual = Array.from(new Uint8Array(digest), b=>b.toString(16).padStart(2,'0')).join('');
  if (actual !== binding) throw Error();

  const selection = 'N'+selected.map(Number).join('');
  const value = {HubMode:mode, HubSource:source, HubRules:selection};
  const resolve = s => s.replace(/\{\{\{(\w+)\}\}\}/g,(_,k)=>{
    if (!Object.hasOwn(value,k)) throw Error();
    return value[k];
  });
  // Accept only predicates produced by surge_options::render. No eval or
  // dynamic regular expressions, including when the generator changes.
  function accepts(term) {
    if (term === "NOT ('{{{HubRules}}}' MATCHES '^N[01]{11}$')") return false;
    const bit = term.match(/^'\{\{\{HubRules\}\}\}' MATCHES '\^N\[01\]\{(\d+)\}1\[01\]\{(\d+)\}\$'$/);
    if (bit && Number(bit[1])+Number(bit[2])===10) return selected[Number(bit[1])];
    const m = term.match(/^'\{\{\{(HubSource|HubMode)\}\}\}'(==|!=)'(CDN|Full|Rules|Lite)'$/);
    if (!m) throw Error();
    return (value[m[1]]===m[3]) === (m[2]==='==');
  }
  const lines=['#!name=PROMAX-Studio-Local','#!category=PROMAX Studio',
    '#!desc=本机原生分类 · '+mode+' · '+selected.filter(Boolean).length+'/11 · 请停用线上主模块与扩展。',
    '#!homepage=https://promax.studio.invalid/','#!requirement=CORE_VERSION>=6011000',
    '#!hub-payload='+binding, '# Notices: rulesets/Sources/licenses/README.md', '', '[General]'];
  let control = 0;
  for (let row of payload.split('\n')) {
    if (row.startsWith('#!')) {
      const m = row.match(/^#!REQUIREMENT "([^"]+)" (.+)$/);
      if (!m) throw Error();
      const choices = m[1].split(' OR ').map(group => group.split(' AND ').map(accepts).every(Boolean));
      if (!choices.some(Boolean)) continue;
      row = m[2].replace(/^""(.*)""$/, '"$1"');
    }
    row = resolve(row);
    if (row.startsWith('PROMAX Studio = type=http-request,')) {
      const target = ',argument='+mode+':'+selection+':'+source+',';
      if (!row.includes(target)) throw Error();
      row = row.replace(target,target.slice(0,-1)+':Local,');
      control++;
    }
    if (/\{\{\{|SCRIPT,PROMAX Studio |promax-gate\.js|^PROMAX Studio \w+ = type=rule|^\s*(?:http-api|external-controller)/i.test(row)) throw Error();
    lines.push(row);
  }
  if (control !== 1) throw Error();
  return lines.join('\n')+'\n';
}

function dashboard(groups, presets, templateURL, compileNative) {
  const $ = id => document.getElementById(id);
  const options = groups.flatMap(g => g[1]);
  let current = {}, conflict = false, busy = false, connected = false;
  let native = false, fixedRules = false;
  const changes = () => options.filter(([id]) => $(id).checked !== current[id]);

  function update() {
    $('connect').disabled = busy;
    if ($('dashboard').hidden) return;
    const diff = changes();
    $('status').textContent = '共 ' + options.length + ' 类';
    $('stats').textContent = options.filter(([id]) => current[id] === true).length + ' 个开关已打开 · ' + diff.length + ' 项待应用';
    $('changes').textContent = diff.map(([id,name]) => ($(id).checked ? '开启 ' : '关闭 ') + name).join('、');
    $('impact').textContent = $('outputMode').value==='Full' && !native
      ? '将启用 Full 的额外脚本与解密范围。请先核对证书及例外。' :
      $('outputMode').value!=='Rules' && !options.some(([id])=>$(id).checked)
        ? '关闭所有分类仍保留独立的内容处理。' : '';
    $('legacy').hidden = fixedRules;
    $('apply').disabled = fixedRules || busy || !connected || !diff.length || conflict;
    const ready = !busy && connected && !conflict;
    $('prepare').disabled = !ready || !baseline?.binding || baseline.invalidRules;
    $('outputMode').disabled = !ready;
    $('refresh').disabled = busy;
    $('inspect').disabled = busy || !connected;
    $('refresh').textContent = diff.length ? '撤销并重读' : '重新读取';
    for (const [id] of options) {
      $(id).disabled = busy || !connected || (conflict && !current[id]);
    }
    for (const button of $('presets').children) button.disabled = busy || !connected || conflict;
    for (const button of $('modes').children) button.disabled = busy || !connected || !!diff.length || button.getAttribute('aria-pressed')==='true';
  }

  function render(data) {
    current = data.current;
    $('version').textContent = data.local ? '本机版' : data.version || '';
    const {mode,active} = data;
    baseline = data;
    fixedRules = data.snapshot || data.invalidRules;
    $('instructions').textContent = data.invalidRules ? '旧选项无法识别。请更新订阅并核对原设置，当前不允许写入。' :
      data.local ? '当前使用本机原生模块。更改后须替换本机文件并重新载入。' :
      fixedRules ? '当前使用原生分类。可按当前选择生成独立本机模块。' :
      '当前使用兼容开关。生成本机模块并启用后，分类命中不再执行开关脚本。';
    const fixed = mode !== 'Rules';
    const stacked = active.includes('+') || ((fixed || data.local) && active!=='Rules');
    conflict = data.conflict || stacked;
    native = fixed || active!=='Rules';
    $('native').textContent = stacked ? '重复启用' : fixed ? mode : active;
    $('modeHelp').textContent = stacked ? '请先停用重复扩展。' :
      data.available.length && !fixed && !data.local ? '可切换已安装的扩展。' : '';
    const outputMode = $('outputMode');
    outputMode.replaceChildren();
    const effective= fixed ? mode : active;
    for(const name of ['Rules','Full','Lite']) {
      if (name==='Lite' && effective!=='Lite') continue;
      const option=document.createElement('option');
      option.value=name;
      option.textContent = name==='Full'?'Full · 含内容处理':name==='Rules'?'Rules · 仅分类':'Lite · 保留旧版';
      outputMode.append(option);
    }
    outputMode.value=effective;
    outputMode.onchange=()=>{discardFile();update();};
    $('prepareHelp').textContent = data.binding ?
      '仅从 GitHub 读取公开模板，在浏览器中校验并生成单个文件。选择不会发送给 GitHub。' :
      '缺少可核验的模板版本，请更新原订阅后重新读取。';
    $('modes').replaceChildren();
    for (const name of ['Rules','Full']) {
      if (data.local || (fixed && !stacked) || (!stacked && !active.includes('Lite') && !data.available.includes('Full'))) break;
      if (name==='Full' && (conflict || fixed || !data.available.includes(name))) continue;
      const button=document.createElement('button');
      button.textContent=stacked ? '停用重复扩展' : name;
      button.setAttribute('aria-pressed',String(name===active));
      button.onclick=()=>request('mode',{from:active,to:name});
      $('modes').append(button);
    }
    connected = true;
    $('connection').hidden = true;
    $('dashboard').hidden = false;
    $('notices').textContent = data.conflict ? '检测到冲突或重复模块。请先关闭冲突模块，再重新读取。' :
      active!=='Rules' && active.split('+').some(name=>!data.available.includes(name)) ? '扩展加载异常。请切回 Rules 并更新扩展。' : '';
    $('options').replaceChildren();
    for (const [title, rows] of groups) {
      const field = document.createElement('fieldset');
      field.innerHTML = '<legend class="caption">' + title + '</legend>';
      for (const [id, name, desc] of rows) {
        const row = document.createElement('label');
        row.className = 'row';
        row.innerHTML = '<span><b>' + name + '</b><small>' + desc + '</small></span><input type="checkbox" role="switch" id="' + id + '">';
        const input = row.querySelector('input');
        input.checked = current[id] === true;
        input.onchange = () => {
          custom = options.map(([id])=>$(id).checked);
          discardFile();
          $('feedback').textContent = '';
          update();
        };
        field.append(row);
      }
      $('options').append(field);
    }
    custom = options.map(([id])=>current[id]);
    customMode = false;
    select(custom.every(Boolean) ? 0 : 1);
  }

  let baseline, custom, fileURL, customMode = true;
  function discardFile() {
    if (fileURL) URL.revokeObjectURL(fileURL);
    fileURL = null;
    $('download').removeAttribute('href');
    $('download').hidden = true;
  }

  function select(index) {
    discardFile();
    $('feedback').textContent = '';
    if (index===0 && customMode) custom = options.map(([k])=>$(k).checked);
    customMode = index===1;
    $('options').hidden = !customMode;
    options.forEach(([id],i)=>$(id).checked = !customMode || custom[i]);
    Array.from($('presets').children).forEach((b,i)=>b.setAttribute('aria-pressed',String(i===index)));
    $('hint').textContent = customMode ? '单独选择要开启的分类。关闭一项不影响其他独立规则。' :
      '包含 PCDN、端口及混合清单，可能影响视频、联机或局域网。不会切换处理模式。';
    update();
  }

  // The module API cannot edit arguments. Do not rewrite a profile section,
  // upload choices, or claim activation when only a local file was prepared.
  async function prepare() {
    if (busy || !connected || conflict || !baseline?.binding || baseline.invalidRules) return;
    discardFile();
    const chosen = options.map(([id])=>$(id).checked);
    const target = $('outputMode').value;
    const info = $('feedback');
    busy = true;
    update();
    info.textContent = '正在核对公开模板与本机状态…';
    try {
      if (!globalThis.crypto?.subtle) {
        info.textContent = '此浏览器无法校验文件。请在信任 Surge 证书的本机 HTTPS 控制台操作，勿跳过证书警告。';
        return;
      }
      const response = await fetch(templateURL,{credentials:'omit',referrerPolicy:'no-referrer',
        cache:'no-store',redirect:'error',signal:AbortSignal.timeout(12000)});
      if (response.status!==200 || !response.body) throw Error();
      const reader=response.body.getReader(), chunks=[];
      let total=0;
      for (;;) {
        const {done,value}=await reader.read();
        if (done) break;
        total+=value.byteLength;
        if(total>3145728) { await reader.cancel(); throw Error(); }
        chunks.push(value);
      }
      const file = await compileNative(await new Blob(chunks).arrayBuffer(), baseline.binding,
        target, baseline.source, chosen);
      const state = await fetch('/state',{headers:{'X-Studio-Request':'1'},cache:'no-store',redirect:'error',signal:AbortSignal.timeout(12000)});
      if (state.status!==200 || JSON.stringify(await state.json())!==JSON.stringify(baseline)) {
        connected=false;
        info.textContent='本机状态已变化或无法确认。请重新读取，未修改任何设置。';
        return;
      }
      fileURL = URL.createObjectURL(new Blob([file], {type:'application/octet-stream'}));
      const link = $('download');
      link.href = fileURL;
      link.hidden = false;
      info.textContent = '已生成，尚未启用。保存到 Surge 配置目录，停用旧主模块和扩展，启用本机模块后重新读取。保留旧模块可回退。';
    } catch {
      discardFile();
      info.textContent = '未能下载或核对对应版本。请更新原订阅并重新读取。原设置未变。';
    } finally {
      busy = false;
      update();
    }
  }

  async function request(action, modeChange) {
    const apply = action === 'apply', inspect = action === 'resources';
    if (busy) return;
    if (!inspect) discardFile();
    const headers = {'X-Studio-Request':'1'};
    const init = {headers, cache:'no-store', redirect:'error', signal:AbortSignal.timeout(12000)};
    if (apply || modeChange) {
      init.method = 'POST';
      init.body = JSON.stringify(modeChange || Object.fromEntries(changes().map(([id]) => [id, $(id).checked])));
      headers['Content-Type'] = 'application/json';
    }
    busy = true;
    update();
    if (!$('dashboard').hidden) $('resources').textContent = '';
    const info = inspect ? $('resources') : $('dashboard').hidden ? $('error') : $('feedback');
    info.textContent = apply || modeChange ? '正在应用并核对…' : '正在读取…';
    try {
      const response = await fetch('/'+action, init);
      const data = await response.json();
      if (inspect && response.status !== 403) {
        if (response.status !== 200) throw Error();
        const {ready,missing,unknown,updating,errors,total} = data;
        if (![ready,missing,unknown,updating,errors,total].every(n=>Number.isInteger(n) && n>=0 && n<=total)
          || !total || ready+missing+unknown!==total) throw Error();
        info.textContent = '本次报告 '+total+' 项 · 有内容 '+ready+' · 缺失 '+missing+' · 未知 '+unknown+
          ' · 更新中 '+updating+' · 更新或解析出错 '+errors+
          (missing || unknown || errors ? '。请打开 Surge 主应用，检查外部资源并完成索引。' : '');
        return;
      }
      if (data.current) render(data);
      else connected = false;
      if (response.status === 403) {
        $('dashboard').hidden = true;
        $('connection').hidden = false;
      }
      ($('dashboard').hidden ? $('error') : $('feedback')).textContent =
        data.error || data.message || (modeChange ? '当前模式：'+data.active : '已读取 Surge 当前状态。');
    } catch {
      if (inspect) {
        info.textContent = '无法核实 Studio 规则集，请在 Surge 主应用中检查外部资源。';
        return;
      }
      connected = false;
      info.textContent = '未能确认结果。请检查 Surge 后重新读取。';
    } finally {
      busy = false;
      update();
    }
  }
  presets.forEach((name, i) => {
    const button = document.createElement('button');
    button.textContent = name;
    button.onclick = () => select(i);
    $('presets').append(button);
  });
  $('connect').onclick = $('refresh').onclick = () => request('state');
  $('inspect').onclick = () => request('resources');

  $('prepare').onclick = prepare;
  $('apply').onclick = () => request('apply');
  request('state');
}
