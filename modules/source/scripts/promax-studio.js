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
const presets=[
 ['省电','apps ads security intel drop','保留广告与安全拦截。若要减少脚本处理，请搭配 Rules。'],
 ['均衡','apps ads privacy tracking security intel drop','日常使用。广告、隐私和安全分别控制，默认不限制视频分发。'],
 ['隐私','apps ads pcdn privacy tracking security intel drop','额外限制部分视频 PCDN，减少第三方分发连接。'],
 ['安全优先','security intel drop','只开启基础安全、威胁情报和风险网段，适合排查误拦。'],
 ['全选',keys.join(' '),'勾选全部 11 类，包括端口、PCDN 和混合清单。应用后生效，不切换模式。可能影响游戏、视频与局域网。']
];


function reply(status, data) {
  const html = typeof data === 'string';
  $done({response: {status, headers: {
    'Content-Type': (html ? 'text/html' : 'application/json') + '; charset=utf-8',
    'Content-Security-Policy': "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'",
    'X-Frame-Options': 'DENY', 'X-Content-Type-Options': 'nosniff',
    'Cache-Control': 'no-store', 'Referrer-Policy': 'no-referrer'
  }, body: html ? data : JSON.stringify(data)}});
}

const storageKey = 'hub.promax.studio.v1';
const mode = typeof $argument === 'string' ? $argument : '';
const extensions = ['Lite','Full'];
const addonName = name => 'PROMAX-Studio-' + name;

// Only authenticated local control-plane operations are noted. Never log
// URLs, request bodies, headers, subscription contents or per-flow matches.
function record(message) {
  try { if (typeof $surge !== 'undefined') $surge.logbook('PROMAX Studio ' + message); } catch (_) {}
}

function switches() {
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
    const conflict = result.modules.some(m => m.enabled &&
      [m.name, m.header?.name].some(name =>
        /Universal Ad-Blocking Rules.*PROMAX|PROMAX Studio \(Local\)/i.test(name) ||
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
    const version = result.modules.find(m => m.name === 'PROMAX-Studio')?.header?.version;
    let current;
    try { current = switches(); } catch (_) {
      record('state unavailable: persistence read failed');
      return reply(503,{error:'无法读取本地开关，请重试。'});
    }
    callback({current, mode, version, conflict, available, active:enabled.join('+') || 'Rules'});
  });
}

function serve() {
  const {method, url, headers, body} = $request;
  const origin = url.startsWith('https:') ? 'https://promax.studio.invalid' : 'http://promax.studio.invalid';
  if (!url.startsWith(origin + '/')) return reply(400, {error:'无效地址。'});
  if (method === 'GET' && url === origin + '/') return reply(200, page());
  const header = name => headers[Object.keys(headers).find(h => h.toLowerCase() === name)];
  if (!['Rules','Full','Lite'].includes(mode)) {
    return reply(403, {error:'请先更新 PROMAX-Studio 模块，HubMode 请填 Rules 或 Full。'});
  }
  if (header('x-studio-request') !== '1' || (header('origin') && header('origin') !== origin) ||
      (header('sec-fetch-site') && header('sec-fetch-site') !== 'same-origin')) {
    return reply(403, {error:'请直接从本机打开 Studio。'});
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

function handle(method, url, origin, header, body) {
  if (method === 'GET' && url === origin + '/state') return read(state => reply(200, state));
  if (method !== 'POST' || ![origin + '/apply',origin + '/mode'].includes(url) || header('origin') !== origin ||
      header('content-type') !== 'application/json' || typeof body !== 'string' || body.length > 4096) {
    return reply(400, {error:'请求无效。'});
  }
  let patch;
  try { patch = JSON.parse(body); } catch (_) { return reply(400, {error:'数据无效。'}); }
  if (url === origin + '/mode') {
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
.presets{display:grid;grid-template-columns:repeat(5,1fr);background:var(--panel);padding:5px;border-radius:14px;gap:4px}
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
<p>选择预设或逐项调整，点击应用后生效。无需安装单独的分类模块。</p>
<div id="notices" role="alert"></div>
<fieldset><legend class="caption">处理模式 · <span id="native"></span></legend>
<div id="modes" role="group" aria-label="切换处理模式"></div>
<small id="modeHelp"></small><div id="install"></div>
<small>Rules 只用分类规则；Full 另加脚本、复写、MITM 和 IP Rewrite。全选只勾选分类，不切换模式。关闭分类不会停用 Full 的独立处理。</small></fieldset>
<div class="layout"><section>
<div class="presets" id="presets" role="group" aria-label="选择预设"></div><p id="hint"></p>
<div id="options"></div></section>
<aside id="output"><div class="bar"><h2>本机模块</h2><span id="status"></span></div>
<p id="stats"></p><div id="changes"></div><p id="impact" role="status"></p><button id="apply" class="main">应用变更</button>
<p id="feedback" role="status"></p>
<a class="mobile" href="#dashboard">回到分类 ↑</a></aside></div></div></main>
<script>(${dashboard.toString()})(${JSON.stringify(groups)},${JSON.stringify(presets)})</script></html>`;
}

function dashboard(groups, presets) {
  const $ = id => document.getElementById(id);
  const options = groups.flatMap(g => g[1]);
  let current = {}, conflict = false, busy = false, connected = false;
  let native = false;
  const changes = () => options.filter(([id]) => $(id).checked !== current[id]);

  function update() {
    $('connect').disabled = busy;
    if ($('dashboard').hidden) return;
    const diff = changes();
    $('status').textContent = '共 ' + options.length + ' 类';
    $('stats').textContent = options.filter(([id]) => current[id] === true).length + ' 项已开启 · ' + diff.length + ' 项待应用';
    $('changes').textContent = diff.map(([id,name]) => ($(id).checked ? '开启 ' : '关闭 ') + name).join('、');
    $('impact').textContent = native && diff.length && !options.some(([id])=>$(id).checked)
      ? '仅关闭分类规则。要停止原生处理，请切换至 Rules。' : '';
    $('apply').disabled = busy || !connected || !diff.length || conflict;
    $('refresh').disabled = busy;
    $('refresh').textContent = diff.length ? '撤销并重读' : '重新读取';
    for (const [id] of options) {
      $(id).disabled = busy || !connected || (conflict && !current[id]);
    }
    for (const button of $('presets').children) button.disabled = busy || !connected || conflict;
    for (const button of $('modes').children) button.disabled = busy || !connected || !!diff.length || button.getAttribute('aria-pressed')==='true';
  }

  function render(data) {
    current = data.current;
    $('version').textContent = data.version || '';
    const {mode,active} = data;
    const fixed = mode !== 'Rules';
    const stacked = active.includes('+') || (fixed && active!=='Rules');
    conflict = data.conflict || stacked;
    native = fixed || active!=='Rules';
    $('native').textContent = stacked ? '重复启用' : fixed ? mode+'（内置）' : active;
    $('modeHelp').textContent = stacked ? '请先停用重复扩展。' :
      fixed ? '单模块：分类在此调整。要改用 Rules，在 Surge 的主模块参数中设置 HubMode = Rules。' :
      data.available.includes('Full') ? '模式立即切换，不改变分类。请先应用或撤销待保存的修改。' :
      '单模块：在 Surge 将 HubMode 改为 Full。若需网页切换，保留 Rules，安装一次 Full 扩展后重新读取。';
    $('modes').replaceChildren();
    $('install').replaceChildren();
    for (const name of ['Rules','Full']) {
      if (fixed && !stacked) break;
      if (name==='Full' && (conflict || fixed)) continue;
      if (name==='Full' && !data.available.includes(name)) {
        const link=document.createElement('a');
        link.href='surge:///install-module?url='+encodeURIComponent('https://raw.githubusercontent.com/nowaytouse/script_hub/master/modules/surge/studio/github/PROMAX-Studio-Full.sgmodule');
        link.textContent='安装 Full 扩展（可选）';
        $('install').append(link);
        continue;
      }
      const button=document.createElement('button');
      button.textContent=stacked ? '停用重复扩展' : name;
      button.setAttribute('aria-pressed',String(name===active));
      button.onclick=()=>request(false,{from:active,to:name});
      $('modes').append(button);
    }
    connected = true;
    $('connection').hidden = true;
    $('dashboard').hidden = false;
    $('notices').textContent = data.conflict ? '原版 PROMAX、旧版分类或离线版仍在运行。请先关闭冲突模块，再重新读取。' :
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
        input.onchange = () => { select(-1); update(); };
        field.append(row);
      }
      $('options').append(field);
    }
    select(-1);
  }

  function select(index) {
    $('feedback').textContent = '';
    if (index < 0) {
      index = presets.findIndex(([,keys]) => {
        const wanted = keys.split(' ');
        return options.every(([id]) => $(id).checked === wanted.includes(id));
      });
    }
    Array.from($('presets').children).forEach((b,i) => b.setAttribute('aria-pressed', String(i === index)));
    $('hint').textContent = index < 0 ? '预设只改变分类规则。可单独调整任意一项。' : presets[index][2];
    if (index < 0) return;
    const wanted = presets[index][1].split(' ');
    for (const [id] of options) $(id).checked = wanted.includes(id);
    update();
  }

  async function request(apply, modeChange) {
    if (busy) return;
    const headers = {'X-Studio-Request':'1'};
    const init = {headers, cache:'no-store', redirect:'error', signal:AbortSignal.timeout(12000)};
    if (apply || modeChange) {
      init.method = 'POST';
      init.body = JSON.stringify(modeChange || Object.fromEntries(changes().map(([id]) => [id, $(id).checked])));
      headers['Content-Type'] = 'application/json';
    }
    busy = true;
    update();
    const info = $('dashboard').hidden ? $('error') : $('feedback');
    info.textContent = apply || modeChange ? '正在应用并核对…' : '正在读取…';
    try {
      const response = await fetch(modeChange ? '/mode' : apply ? '/apply' : '/state', init);
      const data = await response.json();
      if (data.current) render(data);
      else connected = false;
      if (response.status === 403) {
        $('dashboard').hidden = true;
        $('connection').hidden = false;
      }
      ($('dashboard').hidden ? $('error') : $('feedback')).textContent =
        data.error || data.message || (modeChange ? '当前模式：'+data.active : '已读取 Surge 当前状态。');
    } catch {
      connected = false;
      info.textContent = '未能确认结果。请检查 Surge 后重新读取。';
    } finally {
      busy = false;
      update();
    }
  }
  presets.forEach(([name], i) => {
    const button = document.createElement('button');
    button.textContent = name;
    button.onclick = () => select(i);
    $('presets').append(button);
  });
  $('connect').onclick = $('refresh').onclick = () => request(false);

  $('apply').onclick = () => request(true);
  request(false);
}
