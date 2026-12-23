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
const presets=[
 ['省电','apps ads security intel drop','保留广告与安全防护，减少订阅数量。不代表实测续航提升。'],
 ['均衡','apps ads privacy tracking security intel drop','日常使用。广告、隐私和安全分别控制，默认不限制视频分发。'],
 ['隐私','apps ads pcdn privacy tracking security intel drop','额外限制部分视频 PCDN，减少第三方分发连接。'],
 ['安全优先','security intel drop','只加载基础安全、威胁情报和风险网段，适合排查误拦。']
];

const keys = groups.flatMap(group => group[1].map(option => option[0]));
const origin = 'http://promax.studio.invalid';

function reply(status, data) {
  const html = typeof data === 'string';
  $done({response: {status, headers: {
    'Content-Type': (html ? 'text/html' : 'application/json') + '; charset=utf-8',
    'Content-Security-Policy': "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'",
    'X-Frame-Options': 'DENY', 'X-Content-Type-Options': 'nosniff',
    'Cache-Control': 'no-store', 'Referrer-Policy': 'no-referrer'
  }, body: html ? data : JSON.stringify(data)}});
}

function read(callback) {
  $httpAPI('GET', '/v1/modules', null, result => {
    if (!result || !Array.isArray(result.modules)) {
      return reply(503, {error:'无法读取模块。请使用 Surge iOS 6 或 Mac 6.11 及以上版本。'});
    }
    const current = {};
    for (const key of keys) {
      const name = 'PROMAX-' + key;
      const matches = result.modules.filter(m => m.name === name);
      const m = matches[0];
      current[key] = !m ? null : matches.length !== 1 || m['load-error'] ||
        !m.header || m.header.name !== name || m.header.category !== 'PROMAX Studio' ||
        typeof m.enabled !== 'boolean' ? 'error' : m.enabled;
    }
    const conflict = result.modules.some(m => m.enabled &&
      /Universal Ad-Blocking Rules.*PROMAX|PROMAX Studio \(Local\)/i.test(m.name + ' ' + (m.header || {}).name));
    callback({current, conflict});
  });
}

function serve() {
  const {method, url, headers, body} = $request;
  if (method === 'GET' && url === origin + '/') return reply(200, page());
  const header = name => headers[Object.keys(headers).find(h => h.toLowerCase() === name)];
  if (typeof $argument !== 'string' || !/^[a-zA-Z0-9_-]{16,64}$/.test($argument)) {
    return reply(403, {error:'请先在控制台模块参数中设置 StudioKey：16 至 64 位字母、数字、下划线或短横线。'});
  }
  if (header('x-studio-key') !== $argument || (header('origin') && header('origin') !== origin)) {
    return reply(403, {error:'控制码不正确或请求来源无效。'});
  }
  if (method === 'GET' && url === origin + '/state') return read(state => reply(200, state));
  if (method !== 'POST' || url !== origin + '/apply' || header('origin') !== origin ||
      header('content-type') !== 'application/json' || typeof body !== 'string' || body.length > 4096) {
    return reply(400, {error:'请求无效。'});
  }
  let patch;
  try { patch = JSON.parse(body); } catch (_) { return reply(400, {error:'数据无效。'}); }
  if (!patch || Array.isArray(patch) || typeof patch !== 'object' || !Object.keys(patch).length ||
      !Object.keys(patch).every(k => keys.includes(k) && typeof patch[k] === 'boolean')) {
    return reply(400, {error:'仅支持 Studio 分类开关。'});
  }
  read(state => {
    const updates = {};
    for (const [key, value] of Object.entries(patch)) {
      if (state.current[key] !== !value || (state.conflict && value)) {
        return reply(409, { ...state, error:'模块状态有变化或存在冲突，已重新读取。'});
      }
      updates['PROMAX-' + key] = value;
    }
    $httpAPI('POST', '/v1/modules', updates, () => read(after => {
      const ok = Object.keys(patch).every(k => after.current[k] === patch[k]);
      reply(ok ? 200 : 409, ok ? after : {...after, error:'部分开关未生效。已显示实际状态，请检查 Surge 模块。'});
    }));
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
.presets{display:grid;grid-template-columns:repeat(4,1fr);background:var(--panel);padding:5px;border-radius:14px;gap:4px}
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
#notices p{border-left:3px solid #fcd34d;padding:1px 0 1px 10px;margin:14px 0;color:#fef3c7}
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
#key{display:block;width:100%;margin:10px 0;padding:12px;color:var(--ink);background:var(--bg);border:1px solid var(--line);border-radius:10px;font-size:16px}#feedback{overflow-wrap:anywhere}a{color:var(--accent)}.install{padding:8px;font-size:14px}.row:has(input:disabled){cursor:default}.row input:disabled{opacity:.45}#apply{width:100%}#notices{color:#ffce91}#options:empty{border-bottom:1px solid var(--line)}#connection{max-width:440px;margin:7vh auto;padding:26px;background:var(--panel);border-radius:20px}#connection button{width:100%} [hidden]{display:none!important}
</style>
<main>
<header><div class="brand"><svg aria-hidden="true" viewBox="0 0 32 32" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round"><path d="M4 5L16 2L28 5V14Q28 24 16 30Q4 24 4 14Z"/><path d="M10 11V19M22 11V19M10 15H22"/></svg>PROMAX Studio</div><small>Script Hub　/　Surge 本地规则版</small><a class="mobile" href="#output">查看变更 ↓</a></header>
<div id="connection"><h1>连接 Surge</h1><p>首次使用，请在 PROMAX-Studio 的模块参数里设置独立的 StudioKey，使用 16 至 64 位字母、数字、下划线或短横线。不要使用 API 密钥。</p>
<label for="key">控制码</label><input id="key" type="password" maxlength="64" autocomplete="off" spellcheck="false">
<button class="main" id="connect">读取本机模块</button><p role="status" id="error"></p></div>
<div id="dashboard" hidden>
<div class="bar"><h1>拦截策略</h1><button id="refresh">重新读取</button></div>
<p>选择预设或逐项调整，点击应用后生效。首次安装分类会跳转到 Surge，安装后可能立即启用，返回后请重新读取。</p>
<div id="notices" role="alert"></div>
<div class="layout"><section>
<div class="presets" id="presets" role="group" aria-label="选择预设"></div><p id="hint"></p>
<div id="options"></div></section>
<aside id="output"><div class="bar"><h2>本机模块</h2><span id="status"></span></div>
<p id="stats"></p><div id="changes"></div><button id="apply" class="main">应用变更</button>
<p id="feedback" role="status"></p>
<p>只控制已安装的 Studio 分类。无需 HTTPS 解密，不修改 DNS 或默认出口。模块启用不代表远程清单已成功下载。</p>
<a class="mobile" href="#dashboard">回到分类 ↑</a></aside></div></div></main>
<script>(${dashboard.toString()})(${JSON.stringify(groups)},${JSON.stringify(presets)})</script></html>`;
}

function dashboard(groups, presets) {
  const $ = id => document.getElementById(id);
  const options = groups.flatMap(g => g[1]);
  let current = {}, conflict = false, busy = false, connected = false;
  const installed = id => typeof current[id] === 'boolean';
  const changes = () => options.filter(([id]) => installed(id) && $(id).checked !== current[id]);

  function update() {
    $('connect').disabled = busy;
    if ($('dashboard').hidden) return;
    const diff = changes();
    const count = options.filter(([id]) => installed(id)).length;
    $('status').textContent = count + ' / ' + options.length + ' 已安装';
    $('stats').textContent = options.filter(([id]) => current[id] === true).length + ' 项已开启 · ' + diff.length + ' 项待应用';
    $('changes').textContent = diff.map(([id,name]) => ($(id).checked ? '开启 ' : '关闭 ') + name).join('、');
    $('apply').disabled = busy || !connected || !diff.length;
    $('refresh').disabled = busy;
    $('refresh').textContent = diff.length ? '撤销并重读' : '重新读取';
    for (const [id] of options) {
      $(id).disabled = busy || !connected || !installed(id) || (conflict && !current[id]);
    }
    for (const button of $('presets').children) button.disabled = busy || !connected || conflict || !count;
  }

  function render(data) {
    current = data.current;
    conflict = data.conflict;
    connected = true;
    $('connection').hidden = true;
    $('dashboard').hidden = false;
    $('notices').textContent = conflict ? '原版 PROMAX 或离线版仍在运行。请先将其关闭再重新读取，目前仅允许关闭分类。' : '';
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
        if (!installed(id)) {
          input.hidden = true;
          const link = document.createElement('a');
          link.className = 'install';
          link.textContent = current[id] === null ? '订阅地址' : '异常 · 检查订阅';
          link.href = 'https://raw.githubusercontent.com/nowaytouse/script_hub/master/modules/surge/studio/github/PROMAX-' + id + '.sgmodule';
          link.setAttribute('aria-label', name + ' ' + link.textContent);
          if (current[id] === null) {
            const install = document.createElement('a');
            install.className = 'install';
            install.textContent = '在 Surge 安装';
            install.setAttribute('aria-label', '安装' + name);
            install.href = 'surge:///install-module?url=' + encodeURIComponent(link.href);
            field.append(install);
          }
          field.append(link);
        }
      }
      $('options').append(field);
    }
    select(-1);
  }

  function select(index) {
    $('feedback').textContent = '';
    Array.from($('presets').children).forEach((b,i) => b.setAttribute('aria-pressed', String(i === index)));
    $('hint').textContent = index < 0 ? '预设仅调整已安装的分类，不会自动安装缺失项。' : presets[index][2];
    if (index < 0) return;
    const wanted = presets[index][1].split(' ');
    const missing = [];
    for (const [id, name] of options) {
      if (installed(id)) $(id).checked = wanted.includes(id);
      else if (wanted.includes(id)) missing.push(name);
    }
    if (missing.length) $('hint').textContent += ' 已跳过：' + missing.join('、');
    update();
  }

  async function request(apply) {
    if (busy) return;
    const headers = {'X-Studio-Key': $('key').value};
    const init = {headers, cache:'no-store', redirect:'error', signal:AbortSignal.timeout(12000)};
    if (apply) {
      init.method = 'POST';
      init.body = JSON.stringify(Object.fromEntries(changes().map(([id]) => [id, $(id).checked])));
      headers['Content-Type'] = 'application/json';
    }
    busy = true;
    update();
    const info = $('dashboard').hidden ? $('error') : $('feedback');
    info.textContent = apply ? '正在应用并核对…' : '正在读取…';
    try {
      const response = await fetch(apply ? '/apply' : '/state', init);
      const data = await response.json();
      if (data.current) render(data);
      else connected = false;
      if (response.status === 403) {
        $('dashboard').hidden = true;
        $('connection').hidden = false;
      }
      ($('dashboard').hidden ? $('error') : $('feedback')).textContent =
        data.error || (apply ? '已应用，Surge 回读一致。' : '已读取 Surge 当前状态。');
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
  $('key').onkeydown = e => { if (e.key === 'Enter') request(false); };
  $('apply').onclick = () => request(true);
}
