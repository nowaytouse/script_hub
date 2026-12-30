// Surge http-request script. Never forward arbitrary browser input to the HTTP API.
const groups=[
 ['内容与流量',[
 ['apps','应用广告','应用内的广告域名，不修改应用响应。'],
 ['ads','通用广告','广告联盟与常见投放域名。'],
 ['pcdn','视频与 PCDN','分发和视频 P2P 服务。游戏更新与指定联机探测单列。']]],
 ['隐私与追踪',[
 ['privacy','统计与遥测','常规跟踪与遥测。已识别的投放条目单列。'],
 ['tracking','隐蔽追踪','CNAME 伪装和邮件追踪域名。']]],
 ['安全与防火墙',[
 ['security','劫持与仿冒','恶意跳转、仿冒下载与其他安全条目。'],
 ['intel','威胁情报','仿冒登录、恶意软件及 HaGeZi TIF。'],
 ['drop','高风险 IP','Spamhaus DROP 网段，仅匹配 IP，不触发解析。'],
 ['ports','端口防火墙','按端口拒绝连接，可能影响游戏与局域网服务。']]],
 ['旧版组合',[
 ['anti','Anti-AD','剩余广告与跟踪等条目。可能影响页面组件。'],
 ['ultimate','Ultimate','剩余广告、跟踪与安全条目。可能影响登录和嵌入内容。']]]
];
const keys = groups.flatMap(group => group[1].map(option => option[0]));
// P3 appends new purpose bits to P2 and retains separate inherited bits for each original source.
const slices = [["Delivery", [1, 3, 21], 11483], ["Measurement", [3], 65943], ["Analytics", [1, 3, 10, 22], 374], ["Device", [1, 3, 9, 10], 754], ["Popup", [1, 21, 22, 23, 25], 2511], ["Scam", [21, 22, 25], 47, "仿冒与诈骗", "假商店、订阅陷阱和虚假服务，可能包含误报。"], ["Short", [1, 3, 10, 21, 25], 1627, "短链接", "可能影响消息和分享链接跳转。"], ["Betting", [1, 9, 10, 21, 25], 305, "博彩站点", "涉及博彩服务和相关页面。"], ["Dynamic", [1, 5, 10, 21, 25], 272, "动态域名服务", "可能影响自建服务和远程访问。"], ["Encrypted", [1, 10], 23, "加密解析服务", "可能影响应用自选解析，不修改 DNS 配置。"], ["Number", [3, 9], 8, "运营商号码认证", "关闭可减少对本机号码一键登录的影响。"]];
const purposes = [
  ["delivery", "投放与推送补充", "7,663 条 · 隐私与补充清单中的广告、横幅、组件和推送。", [9, 10, 3], "Delivery"],
  ["measurement", "统计与诊断补充", "19,881 条 · 通用广告与补充清单中的测量、位置和诊断。可能影响故障上报。", [9, 10, 1], "Measurement"],
  ["httpdns", "应用内 HTTPDNS", "99 条 · 已核对的解析端点和路径。通用路径与共享父域仍可能匹配，不改系统 DNS。", [5, 9, 10, 1], "HTTPDNS"],
  ["threat", "威胁情报交集", "153,255 条 · 广告等清单中也被安全源收录的条目。含诈骗、恶意软件、垃圾信息和部分弹窗。", [1, 3, 5, 9, 10], "Threat"],
  ["popup", "弹窗广告", "58,544 条 · 弹出窗口与跳转广告。与威胁情报重叠的部分由情报交集控制。", [1, 3, 5, 10], "Popup"],
  ["device", "设备与应用追踪", "1,441 条 · 厂商设备和应用内置追踪服务。可能影响个性化推荐。", [1, 3, 9, 10], "Device"],
  ["analytics", "网站统计服务", "9,894 条 · AdGuard 核对的第一方和第三方跟踪服务器。", [1, 3, 10], "Analytics"],
  ["gamepeer", "游戏更新分发", "2 条 · 腾讯游戏的两个 P2P 更新域，可能影响补丁下载。", [2], "GamePeer"],
  ["stun", "视频联机探测", "5 条 · 斗鱼与芒果 TV 的指定 STUN 域，可能影响连麦。", [2], "Stun"]
];
// P5 reserves all five residual and five threat owners per purpose. A
// feed can gain or lose matches without changing a saved selection's meaning.
const rolling=[
 ['CnameAd','别名广告','CNAME 别名指向广告服务。'],
 ['CnameTrack','别名追踪','其他组合中的 CNAME 跟踪端点。'],
 ['Micro','营销微站','CNAME 微站，可能影响活动页面。'],
 ['Click','点击跳转','CNAME 点击归因，可能影响链接跳转。'],
 ['Phish','钓鱼情报','在活动钓鱼库中命中的域名。其他安全组合仍独立生效。'],
 ['Mining','浏览器挖矿','NoCoin 收录的网页挖矿端点。'],
 ['Push','Windows 推送','微软 WNS 通知域，开启可能使通知延迟。'],
 ['Device'],['Delivery'],['Analytics']
];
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
const supplied = typeof $argument === 'string' ? $argument : '';
const nativeProtocol = supplied.startsWith('Native1:');
const argument = nativeProtocol ? supplied.slice(8) : supplied;
const [mode,selection='Web',source='Raw',instance,...extra] = argument.split(':');
const local = instance === 'Local';
const moduleName = local ? 'PROMAX-Studio-Local' : 'PROMAX-Studio';
const v2 = local && /^P2[01]{21}$/.test(selection);
const v3 = local && /^P3[01]{39}$/.test(selection);
const v4 = local && /^P4[01]{78}$/.test(selection);
const v5 = local && /^P5[01]{178}$/.test(selection);
const snapshot = v5 || v4 || v3 || v2 || /^N[01]{11}$/.test(selection);
const setup = !local && (selection==='Setup' || selection==='Web');
const invalidRules = (!snapshot && !setup) ||
  !['Raw','CDN'].includes(source) || (instance!==undefined && !local) || extra.length!==0;
const extensions = ['Lite','Full'];
const addonName = name => 'PROMAX-Studio-' + name;

// Only authenticated local control-plane operations are noted. Never log
// URLs, request bodies, headers, subscription contents or per-flow matches.
function record(message) {
  try { if (typeof $surge !== 'undefined') $surge.logbook('PROMAX Studio ' + message); } catch (_) {}
}

function switches() {
  if (snapshot) return Object.fromEntries(keys.map((key,i) => [key, selection[i+(v2 || v3 || v4 || v5 ? 2 : 1)] === '1']));
  const saved = $persistentStore.read(storageKey);
  let values = {};
  if (saved != null) {
    if (typeof saved !== 'string' || saved.length > 4096) return null;
    try { values = JSON.parse(saved); } catch (_) { return null; }
    if (!values || typeof values !== 'object' || Array.isArray(values) ||
        Object.keys(values).length !== (saved.match(/:/g)||[]).length ||
        !Object.entries(values).every(([key,value])=>keys.includes(key) && typeof value==='boolean')) return null;
  }
  return Object.fromEntries(keys.map(key=>[key, Object.hasOwn(values,key) && values[key]]));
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
    if (invalidRules) return reply(409,{invalidRules:true,error:'无法识别分类参数。请保留旧模块并更新订阅，未更改设置。'});
    try { current = switches(); } catch (_) {
      record('state unavailable: persistence read failed');
      return reply(503,{error:'无法读取本地开关，请重试。'});
    }
    if (!current) return reply(409,{invalidRules:true,error:'无法识别旧版开关记录。请保留原模块并核对记录，未更改设置。'});
    callback({current, setup, migration:selection==='Web', ...(v2 || v3 || v4 || v5 ? {detail:selection.slice(13).split('').map(v=>v==='1')} : {}), mode, version, conflict, available, snapshot, local, source:invalidRules ? null : source, binding,
      invalidRules, active:enabled.join('+') || 'Rules'});
  });
}

function serve() {
  const {method, url, headers, body} = $request;
  const origin = url.startsWith('https:') ? 'https://promax.studio.invalid' : 'http://promax.studio.invalid';
  if (!url.startsWith(origin + '/')) return reply(400, {error:'无效地址。'});
  if (method === 'GET' && url === origin + '/') return reply(200, page());
  const header = name => headers[Object.keys(headers).find(h => h.toLowerCase() === name)];
  // Old Web modules can still invoke category scripts even with a new console.
  // A parameter-free local export is already native and can be re-exported.
  if (!nativeProtocol && !(local && snapshot && !invalidRules)) {
    return reply(409,{invalidRules:true,error:'模块与控制台版本不匹配，旧分类脚本可能仍在运行。请停用旧副本，从 GitHub Raw 更新主模块和脚本后重新打开。'});
  }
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
  // Stale tabs may still submit category writes.
  return reply(409,{error:'网页只读导入旧选择。请生成并在 Surge 中启用本机模块。'});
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
input:indeterminate{background:#91641e}input:indeterminate::before{transform:translateX(9px)}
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
<details id="upgrade" hidden><summary>更新本机模板并保留选择</summary>
<small>先备份本机模块。单独更新官方 PROMAX-Studio 订阅并保持停用，核对来源后从新订阅头复制 #!hub-payload= 后的 64 位摘要。仅在确认升级时填入，再点击生成。无法确认时请勿替换旧文件。</small>
<label for="reviewDigest">已核对的新模板摘要</label>
<input id="reviewDigest" autocomplete="off" autocapitalize="none" spellcheck="false" maxlength="64"></details>
<button id="prepare" class="main">生成原生模块</button>
<a id="download" download="PROMAX-Studio-Local.sgmodule" hidden>保存本机模块</a>
</section>
<p id="feedback" role="status"></p>
<details><summary>规则集可用性</summary>
<small>点击时，Surge 在本机提供资源元数据。这里只统计 Studio 的远程规则集，不查看地址或下载资源。内容可用不代表已建立索引或实际命中。</small>
<button id="inspect">检查规则集</button><p role="status" id="resources"></p></details>
<a class="mobile" href="#dashboard">回到分类 ↑</a></aside></div></div></main>
<script>(${dashboard.toString()})(${JSON.stringify(groups)},${JSON.stringify(purposes)},${JSON.stringify(slices)},${JSON.stringify(rolling)},${JSON.stringify(presets)},${JSON.stringify(templateURL)},${compileNative.toString()})</script></html>`;
}

// Only the browser reads the public template, once on demand. Neither the
// profile nor module text is requested from the Surge API. No user-supplied
// host, URL, policy, argument or response header becomes executable content.
async function compileNative(bytes, binding, mode, source, selected, layout, slices=[], rolling=[]) {
  if (!/^[a-f0-9]{64}$/.test(binding) || !['Full','Rules','Lite'].includes(mode) ||
      !['Raw','CDN'].includes(source) || ![11,39,78,178].includes(selected.length) ||
      !selected.every(v=>typeof v === 'boolean')) throw Error();
  const text = new TextDecoder('utf-8',{fatal:true}).decode(bytes).replace(/\r\n/g,'\n');
  const section = '\n[General]\n';
  const start = text.indexOf(section);
  if (start < 0 || start > 8192) throw Error();
  const payload = text.slice(start+section.length).trimEnd();
  const digest = await crypto.subtle.digest('SHA-256',new TextEncoder().encode(payload));
  const actual = Array.from(new Uint8Array(digest), b=>b.toString(16).padStart(2,'0')).join('');
  if (actual !== binding) throw Error();

  const v5=selected.length===178, v4 = selected.length>=78, refined = selected.length>11;
  const live=new Map(), liveBits=new Map(), divisions=new Map(), extras=new Map();
  const selection = (v5 ? 'P5' : v4 ? 'P4' : refined ? 'P3' : 'N')+selected.map(Number).join('');
  const value = {HubMode:mode, HubSource:source, HubRules:selection};
  const resolve = s => s.replace(/\{\{\{(\w+)\}\}\}/g,(_,k)=>{
    if (!Object.hasOwn(value,k)) throw Error();
    return value[k];
  });
  // Accept only predicates produced by surge_options::render. No eval or
  // dynamic regular expressions, including when the generator changes.
  // Partition only positive operands. Keep the original NOT guards, inline
  // action sets, phases and ordering. Never negate a whole SNI/Host decision.
  const children = {}, parts = new Map(), leaves = new Map();
  const owners = {1:'ads',2:'pcdn',3:'privacy',5:'security',9:'anti',10:'ultimate'};
  let owner, enabled = selected.slice(0,11).filter(Boolean).length, partial = 0;
  if (refined) {
    let next = 11;
    for (const [,,,parents,file] of layout) {
      if (!['Delivery','Measurement','HTTPDNS','Threat','Popup','Device','Analytics','GamePeer','Stun'].includes(file)) throw Error();
      const sources = selected.slice(next,next+parents.length);
      if (sources.every(Boolean)) enabled++;
      else if (sources.some(Boolean)) partial++;
      for (const parent of parents) (children[parent] ||= {})[file] = next++;
    }
    if (v4) {
      const byId = new Map();
      let offset=11;
      for(const [,,,parents,id] of layout) byId.set(id, parents.map(()=>selected[offset++]));
      for(const [id,parents] of slices) for(const bit of parents) {
        const root=bit>=21 ? layout[3][3][bit-21] : bit;
        if(!owners[root]) throw Error();
        extras.set(bit+' '+id,next);
        (children[root] ||= {})['P4'+next]=next;
        if(!byId.has(id)) byId.set(id,[]);
        byId.get(id).push(selected[next++]);
      }
      if(v5) for(const [id] of rolling) {
        if(!byId.has(id)) byId.set(id,[]);
        for(const bit of [...layout[3][3],21,22,23,24,25]) {
          const root=bit>=21 ? layout[3][3][bit-21] : bit;
          liveBits.set(bit+' '+id,next);
          (children[root] ||= {})['P5'+next]=next;
          byId.get(id).push(selected[next++]);
        }
      }
      enabled=selected.slice(0,11).filter(Boolean).length;
      partial=0;
      for(const values of byId.values()) {
        if(values.every(Boolean)) enabled++;
        else if(values.some(Boolean)) partial++;
      }
    }
    if (next!==selected.length) throw Error();
    for (const line of payload.split('\n')) {
      if(v5 && line.startsWith('# StudioLive ')) {
        const [, ,name,ids]=line.split(' ');
        if(live.has(name)) throw Error();
        live.set(name,ids.split(','));
      } else if (v4 && line.startsWith('# StudioSlice ')) {
        const [, ,name,ids]=line.split(' ');
        if(divisions.has(name)) throw Error();
        divisions.set(name,ids.split(','));
      } else if (line.startsWith('# StudioPart ')) {
        const [, ,name,labels]=line.split(' ');
        if (parts.has(name)) throw Error();
        parts.set(name,labels.split(','));
      } else if (line.startsWith('# StudioLeaf ')) {
        const [, ,id,term,label]=line.split(' ');
        leaves.set(id+' '+term,label);
      }
    }
    if (!parts.size || (v4 && !divisions.size) || (v5 && !live.size)) throw Error();
  }
  function includes(label) {
    const i = label==='Other' ? owner : children[owner][label];
    if (!Number.isInteger(i)) throw Error();
    return selected[i];
  }
  function operands(text) {
    const terms=[];
    let depth=0, start=0;
    for (let i=0;i<text.length;i++) {
      if (text[i]==='(') depth++;
      if (text[i]===')' && --depth===0) {
        if(text[start]!=='(' || (i+1<text.length && text[i+1]!==',')) throw Error();
        terms.push(text.slice(start+1,i));
        start=i+2;
      }
    }
    if (depth || start!==text.length+1 || !terms.length) throw Error();
    return terms;
  }
  function project(term) {
    if (term.startsWith('NOT,(') || term.startsWith('RULE-SET,Script Hub Studio action ')) return term;
    const logical = term.match(/^(AND|OR),\((.+)\)$/);
    if (logical) {
      const items = operands(logical[2]).map(project);
      if (logical[1]==='AND' && items.includes(null)) return null;
      const keep = items.filter(x=>x!==null);
      if (!keep.length) return null;
      if (keep.length===1) return keep[0];
      return logical[1]+',(('+keep.join('),(')+'))';
    }
    const provider = term.match(/\/rulesets\/(?:Studio|AdBlock)\/(AdBlock_\w+\.list),/);
    if (provider) {
      const labels = parts.get(provider[1]);
      if (!labels) throw Error();
      let complete=true;
      const keep=[];
      for(const label of labels) {
        const name=label+'_'+provider[1], layer=live.get(name);
        const ids=divisions.get(name) || (layer && ['Pending']);
        if(!ids) {
          if(includes(label)) keep.push(name);
          else complete=false;
          continue;
        }
        const parent=label==='Other' ? owner : children[owner][label];
        let full=true;
        const chosen=[];
        for(const id of ids) {
          const bit=id==='Pending' ? parent : extras.get(parent+' '+id);
          if(!Number.isInteger(bit)) throw Error();
          if(id==='Pending' && layer) {
            const subset=layer.filter(key=>{
              const i=key==='Pending' ? parent : liveBits.get(parent+' '+key);
              if(!Number.isInteger(i)) throw Error();
              return selected[i];
            });
            if(subset.length!==layer.length) {
              full=false;
              for(const key of subset) chosen.push('P5'+key+'_'+name);
              continue;
            }
          } else if(!selected[bit]) {
            full=false;
            continue;
          }
          chosen.push('P4'+id+'_'+name);
        }
        if(full) keep.push(name);
        else {
          complete=false;
          keep.push(...chosen);
        }
      }
      if (complete) return term;
      if (!keep.length) return null;
      const rows = keep.map(k=>term.replace(provider[0],'/rulesets/Studio/Purpose/'+k+','));
      return rows.length===1 ? rows[0] : 'OR,(('+rows.join('),(')+'))';
    }
    const leaf=term.match(/^(DOMAIN(?:-SUFFIX|-WILDCARD)?,[^,]+)/);
    if (!leaf) throw Error();
    return includes(leaves.get(owners[owner]+' '+leaf[1]) || 'Other') ? term : null;
  }
  function refine(row) {
    if (!Object.values(children[owner]||{}).some(i=>selected[i]!==selected[owner])) return row;
    if (row.startsWith('URL-REGEX,')) return selected[owner] ? row : '';
    const logical = row.match(/^((?:AND|OR),\(.+\)),(REJECT(?:-NO-DROP|-DROP)?)$/);
    if (!logical) return project(row) || '';
    const result = project(logical[1]);
    if (!result) return '';
    if (!/^(AND|OR),/.test(result)) throw Error();
    return result+','+logical[2];
  }

  function accepts(term) {
    const bit = term.match(/^'\{\{\{HubRules\}\}\}' MATCHES '\^N\[01\]\{(\d+)\}1\[01\]\{(\d+)\}\$'$/);
    if (bit && Number(bit[1])+Number(bit[2])===10) {
      owner = Number(bit[1]);
      return selected[owner] || Object.values(children[owner] || {}).some(i=>selected[i]);
    }
    const m = term.match(/^'\{\{\{(HubSource|HubMode)\}\}\}'(==|!=)'(CDN|Full|Rules|Lite)'$/);
    if (!m) throw Error();
    return (value[m[1]]===m[3]) === (m[2]==='==');
  }
  const lines=['#!name=PROMAX-Studio-Local','#!category=PROMAX Studio',
    '#!desc=本机原生分类 · '+mode+' · 已选 '+enabled+'/'+(v5 ? 33 : v4 ? 26 : refined ? 11+layout.length : 11)+' 类'+
      (partial ? ' · 另有 '+partial+' 类部分开启' : '')+' · 请停用线上主模块与扩展。',
    '#!homepage=https://promax.studio.invalid/','#!requirement=CORE_VERSION>=6011000',
    '#!hub-payload='+binding, '# Notices: rulesets/Sources/licenses/README.md', '', '[General]'];
  let control = 0;
  for (let row of payload.split('\n')) {
    if (row.startsWith('# StudioLive ') || row.startsWith('# StudioSlice ') || row.startsWith('# StudioPart ') || row.startsWith('# StudioLeaf ')) continue;
    if (row.startsWith('#!')) {
      const m = row.match(/^#!REQUIREMENT "([^"]+)" (.+)$/);
      if (!m) throw Error();
      owner = undefined;
      const choices = m[1].split(' OR ').map(group => group.split(' AND ').map(accepts).every(Boolean));
      if (!choices.some(Boolean)) continue;
      row = m[2].replace(/^""(.*)""$/, '"$1"');
      if (owner !== undefined) row = refine(row);
      if (!row) continue;
    }
    row = resolve(row);
    if (row.startsWith('PROMAX Studio = type=http-request,')) {
      const target = ',argument=Native1:'+mode+':'+selection+':'+source+',';
      if (!row.includes(target) || !/\/promax-studio-[a-f0-9]{64}\.js,/.test(row)) throw Error();
      row = row.replace(target,target.slice(0,-1)+':Local,');
      control++;
    }
    if (/\{\{\{|SCRIPT,PROMAX Studio |promax-gate\.js|^PROMAX Studio \w+ = type=rule|^\s*(?:http-api|external-controller)/i.test(row)) throw Error();
    lines.push(row);
  }
  if (control !== 1) throw Error();
  return lines.join('\n')+'\n';
}

function dashboard(groups, purposes, slices, rolling, presets, templateURL, compileNative) {
  const $ = id => document.getElementById(id);
  const legacyKeys = groups.flatMap(g=>g[1].map(item=>item[0]));
  // Snapshot positions stay fixed even when controls move or merge.
  const legacy=groups.flatMap(g=>g[1]);
  const controls=new Map(), positions={}, parents=[];
  function register(id, sources) {
    for(const bit of sources) (positions[id] ||= []).push(parents.push(bit)-1);
  }
  for(const row of purposes) {
    controls.set(row[4],row.slice());
    register(row[0],row[3]);
  }
  for(const [id,sources,n,title,help] of slices) {
    if(!controls.has(id)) controls.set(id,[id.toLowerCase(),title,'0 条 · '+help,sources,id]);
    const row=controls.get(id);
    row[2]=row[2].replace(/^[0-9,]+/,x=>(Number(x.replace(/,/g,''))+n).toLocaleString('en-US'));
    register(row[0],sources);
  }
  const take=(...names)=>names.map(k=>controls.get(k));
  const [apps,ads,pcdn,privacy,tracking,security,intel,drop,ports,anti,ultimate]=legacy;
  for(const [key,title,help] of [
    ['Delivery','广告投放与推送','广告网络、横幅、组件和推送。'],
    ['Measurement','统计与诊断','含定位与公网 IP 测量，可能影响故障上报。'],
    ['Analytics','网站统计服务','EasyPrivacy 与 AdGuard 收录的跟踪服务器。'],
    ['Popup','弹窗广告','弹出窗口与跳转广告。部分也被安全源收录。']
  ]) {
    const row=controls.get(key);
    row[1]=title;
    row[2]=row[2].split(' · ')[0]+' · '+help;
  }
  const liveParents=[...purposes[3][3],21,22,23,24,25];
  for(const [id,title,help] of rolling) {
    if(!controls.has(id)) controls.set(id,[id.toLowerCase(),title,help,liveParents,id]);
    const row=controls.get(id);
    row[2]='动态 · '+row[2].replace(/^[0-9,]+ 条 · /,'');
    if(id==='Device') row[2]+=' 含 TikTok 扩展指纹识别清单。';
    register(row[0],liveParents);
  }
  const threat=controls.get('Threat');
  threat[1]='旧情报交集';
  threat[2]='多源安全清单交集，仍含不同用途。';
  ads[1]='旧广告组合'; privacy[1]='旧隐私组合'; security[1]='旧安全组合';
  groups=[
    ['广告与统计',[apps,...take('Delivery','Popup','Analytics','Measurement','Device'),tracking]],
    ['别名与归因',take('CnameAd','CnameTrack','Micro','Click')],
    ['登录与连接',take('Push','Number','Short','Dynamic','Encrypted','HTTPDNS')],
    ['安全与博彩',take('Phish','Scam','Mining','Betting')],
    ['分发与防火墙',[pcdn,...take('GamePeer','Stun'),drop,ports]],
    ['兼容覆盖',[ads,privacy,security,intel,anti,ultimate,threat]]
  ];
  function inherited(values, saved=[]) {
    const bits=legacyKeys.map(k=>values[k]);
    parents.forEach((parent,i)=>bits.push(saved[i] ?? bits[parent]));
    return bits.slice(11);
  }
  let initial, detail;
  const bits = () => legacyKeys.map(id=>$(id).checked).concat(detail);
  function paint() {
    for(const [id,indexes] of Object.entries(positions)) {
      $(id).checked=indexes.every(i=>detail[i]);
      $(id).indeterminate=!$(id).checked && indexes.some(i=>detail[i]);
    }
  }
  const options = groups.flatMap(g => g[1]);
  let current = {}, conflict = false, busy = false, connected = false;
  let native = false;
  const changes = () => {
    return options.filter(([id,,,parents])=>{
      if (!parents) return $(id).checked !== current[id];
      return positions[id].some(i=>detail[i]!==initial[i]);
    });
  };

  function update() {
    $('connect').disabled = busy;
    if ($('dashboard').hidden) return;
    const diff = changes();
    $('legacyCount').textContent=groups.at(-1)[1].filter(([id])=>$(id).checked || $(id).indeterminate).length;
    $('status').textContent = '共 ' + options.length + ' 类';
    const partial = options.filter(([id]) => $(id).indeterminate).length;
    $('stats').textContent = '已选 '+options.filter(([id]) => $(id).checked).length+' 类'+
      (partial ? ' · 另有 '+partial+' 类部分开启' : '')+' · '+diff.length+' 项待应用';
    $('changes').textContent = diff.map(([id,name]) => ($(id).checked ? '开启 ' : '关闭 ') + name).join('、');
    $('impact').textContent = $('outputMode').value==='Full' && !native
      ? '将启用 Full 的额外脚本与解密范围。请先核对证书及例外。' :
      $('outputMode').value!=='Rules' && !bits().some(Boolean)
        ? '关闭所有分类仍保留独立的内容处理。' : '';
    $('reviewDigest').disabled = busy || !connected || conflict;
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
    current = {...data.current};
    initial = inherited(current,data.detail);
    detail = initial.slice();
    for(const [id,indexes] of Object.entries(positions)) current[id]=indexes.some(i=>initial[i]);
    $('version').textContent = data.local ? '本机版' : data.version || '';
    const {mode,active} = data;
    baseline = data;
    $('upgrade').hidden = !data.local;
    $('reviewDigest').value = '';
    $('reviewDigest').oninput = ()=>{discardFile();update();};
    $('instructions').textContent = data.setup ?
      (data.migration ? '当前模块只读导入 Web 选择。请核对并停用其他旧副本。' : '当前为设置页。') +
      '此控制器未启用任何分类。选择仅供预览，生成并在 Surge 启用本机模块后才生效。' :
      data.local ? '本机快照。请备份原文件，更改后替换并重新载入。' :
      '已读取原生快照。可按当前选择生成独立本机模块。';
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
      for (const [id, name, desc, parents] of rows) {
        const row = document.createElement('label');
        row.className = 'row';
        row.innerHTML = '<span><b>' + name + '</b><small>' + desc + '</small></span><input type="checkbox" role="switch" id="' + id + '">';
        const input = row.querySelector('input');
        if (parents) input.removeAttribute('role');
        input.checked = current[id] === true;
        input.onchange = () => {
          if (parents) {
            for(const i of positions[id]) detail[i]=input.checked;
            paint();
          }
          custom = bits();
          discardFile();
          $('feedback').textContent = '';
          update();
        };
        field.append(row);
      }
      if(title==='兼容覆盖') {
        const box=document.createElement('details');
        box.innerHTML='<summary>兼容覆盖 · 含用途待核规则（已开启或部分开启 <span id="legacyCount"></span> 项）</summary><small>全部包含这些旧规则。关闭可只用明确分类，但会减少原有保护。已拆出的条目由上方开关独立控制。</small>';
        box.append(field);
        $('options').append(box);
      } else $('options').append(field);
    }
    custom = legacyKeys.map(id=>current[id]).concat(detail);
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
    if (index===0 && customMode) custom = bits();
    customMode = index===1;
    $('options').hidden = !customMode;
    legacyKeys.forEach((id,i)=>$(id).checked = !customMode || custom[i]);
    detail = custom.slice(legacyKeys.length).map(v=>!customMode || v);
    paint();
    Array.from($('presets').children).forEach((b,i)=>b.setAttribute('aria-pressed',String(i===index)));
    $('hint').textContent = customMode ? '中间位置表示只选了部分来源。点击可统一开启，再点关闭。细分选择请导出本机模块。' :
      '包含 PCDN、端口及兼容覆盖，可能影响视频、联机或局域网。不会切换处理模式。';
    update();
  }

  // The module API cannot edit arguments. Do not rewrite a profile section,
  // upload choices, or claim activation when only a local file was prepared.
  async function prepare() {
    if (busy || !connected || conflict || !baseline?.binding || baseline.invalidRules) return;
    discardFile();
    const chosen = bits();
    const target = $('outputMode').value;
    const reviewed = baseline.local ? $('reviewDigest').value.trim() : '';
    if (reviewed && !/^[0-9a-f]{64}$/.test(reviewed)) {
      $('feedback').textContent='摘要格式不符。请核对新订阅头，原文件未变。';
      return;
    }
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
      const file = await compileNative(await new Blob(chunks).arrayBuffer(), reviewed || baseline.binding,
        target, baseline.source, chosen, purposes, slices, rolling);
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
      info.textContent = baseline.local ?
        '无法获取或核对模板。若版本已变化，请展开「更新本机模板并保留选择」，核对新摘要后再生成。原文件未变。' :
        '未能下载或核对对应版本。请更新原订阅并重新读取。原设置未变。';
    } finally {
      busy = false;
      update();
    }
  }

  async function request(action, modeChange) {
    const inspect = action === 'resources';
    if (busy) return;
    if (!inspect) discardFile();
    const headers = {'X-Studio-Request':'1'};
    const init = {headers, cache:'no-store', redirect:'error', signal:AbortSignal.timeout(12000)};
    if (modeChange) {
      init.method = 'POST';
      init.body = JSON.stringify(modeChange);
      headers['Content-Type'] = 'application/json';
    }
    busy = true;
    update();
    if (!$('dashboard').hidden) $('resources').textContent = '';
    const info = inspect ? $('resources') : $('dashboard').hidden ? $('error') : $('feedback');
    info.textContent = modeChange ? '正在应用并核对…' : '正在读取…';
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
      if (response.status === 403 || data.invalidRules) {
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
  request('state');
}
