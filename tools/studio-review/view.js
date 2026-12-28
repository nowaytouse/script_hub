'use strict';
const $=id=>document.getElementById(id);
function element(tag,text,cls) {
  const node=document.createElement(tag);
  node.textContent=text;
  if(cls) node.className=cls;
  return node;
}
const selected=new Set(), names=new Map(), services=new Map(), categories=new Map();
const layers=review.native.groups;
let filter='全部', previous=null;
const visible=g=>filter==='全部'||g.purpose===filter;

function change(groups,on) {
  previous={keys:[...selected],format:$('format').value};
  for(const {id} of groups) {
    if(on) selected.add(id);
    else selected.delete(id);
  }
  $('status').textContent='';
  refresh();
}
function control(text,onChange) {
  const label=element('label',''),box=document.createElement('input');
  box.type='checkbox';
  box.onchange=()=>onChange(box.checked);
  label.append(box,text);
  return [box,label];
}
const appBoxes=new Map(), placements=review.placements;
const sampleText=()=>JSON.stringify(template(placements[$('sample').selectedIndex]),null,2);
for(const app of new Set(placements.map(e=>e.app))) {
  const entries=placements.filter(e=>e.app===app);
  const group=element('section','','service'), header=element('div','','line');
  const [all,label]=control(app,on=>change(entries,on));
  header.append(label,element('small',entries.length+' 项'));
  group.append(header);
  for(const e of entries) {
    const item=element('div','','item');
    const [box,toggle]=control(e.label,on=>change([e],on));
    box.value=e.id;
    const note=document.createElement('details');
    note.append(element('summary',e.host+' · 范围与来源'),element('p',e.risk),element('code',e.path),
      element('p',e.query==='required'?'仅匹配带 ? 的请求':e.query==='forbidden'?'仅匹配不带 ? 的请求':'可带查询参数'),
      element('p','例外路径'),...e.exceptPaths.map(p=>element('code',p)),
      element('p',e.proof.credit+' · '+e.proof.license),element('code',e.proof.evidence));
    item.append(toggle,note);
    if(entries.length===1) {
      // Single placements use one switch; keep their scope visible.
      all.value=e.id;
      toggle.replaceWith(element('span',e.label));
    }
    group.append(item);
    names.set(e.id,{box:entries.length===1?all:box,item});
  }
  appBoxes.set(app,{all,entries});
  $('appList').append(group);
}
function invalidate() {
  $('saveDraft').disabled=true;
  $('replay').textContent='';
}
function restore() {
  $('editor').value=sampleText();
  invalidate();
}
for(const e of placements)$('sample').add(new Option(e.app+' · '+e.label+' · '+e.field,e.id));
$('sample').onchange=restore;
$('restore').onclick=restore;
$('editor').oninput=invalidate;
restore();
function checkDraft() {
  invalidate();
  try {
    const spec=candidate($('editor').value,review,applyPlacement);
    const item=spec.placements[0];
    $('replay').textContent=['合成回放通过 · 来源与权利待审',item.source[1],item.action+' · '+item.field,
      '− '+JSON.stringify(item.fixture[0]),'+ '+JSON.stringify(item.fixture[1]),
      '原样通过 '+item.exceptPaths.join(' · ')].join('\n');
    $('saveDraft').disabled=false;
    return spec;
  } catch(error) {
    $('replay').textContent='无法生成 · '+error.message;
  }
}
$('verify').onclick=checkDraft;
$('saveDraft').onclick=()=>{
  if($('saveDraft').disabled)return;
  const spec=checkDraft();
  if(spec)download(JSON.stringify(spec,null,2)+'\n','hub-candidate-'+spec.placements[0].id+'.json');
};

for(const g of layers) {
  const [box,label]=control(g.label,on=>change([g],on));
  box.value=g.id;
  label.append(element('small',g.count+' 条 · '+g.actions.join(' / ')));
  categories.set(g.id,box);
  $('categories').append(label);
}
for(const title of ['全部',...new Set(review.groups.map(g=>g.purpose))]) {
  const button=element('button',title);
  button.onclick=()=>{filter=title;refresh();};
  $('filters').append(button);
}
for(const g of review.groups) {
  if(!services.has(g.service)) {
    const panel=element('section','','card service'),header=element('div','','line');
    const groups=review.groups.filter(x=>x.service===g.service);
    const [box,label]=control(g.service,on=>change(groups.filter(visible),on));
    header.append(label,element('span','Privacy · 精确域名','meta'));
    panel.append(header);
    $('services').append(panel);
    services.set(g.service,{panel,box,groups});
  }
  const item=element('div','','item');
  const [box,label]=control(g.label,on=>change([g],on));
  box.value=g.id;
  const hosts=element('div','','hosts');
  for(const r of g.rows)hosts.append(element('code',r.host));
  const note=document.createElement('details');
  note.append(element('summary','来源与影响'),element('p',g.risk),
    element('p','项目人工审阅 · 当前动作 '+g.policy+' · 全应用精确主机'));
  for(const row of g.rows)note.append(element('code',row.host+' · '+review.source+' L'+row.line+' → '+row.file.split('/').pop()+' L'+row.compiled));
  note.append(element('p','清单中的来源链接随上游更新。输入版本以本页底部的 SHA-256 为准。'));
  for(const url of g.sources) note.append(element('code',url));
  item.append(element('span',g.purpose,'badge'),label,hosts,note);
  services.get(g.service).panel.append(item);
  names.set(g.id,{box,item});
}
$('version').textContent=review.version.slice(0,10);
for(const [name,hash] of Object.entries(review.inputs))
  $('hashes').append(element('code',name+' · '+hash));
for(const [key,[label]] of Object.entries(formats)) $('format').add(new Option(label,key));

function refresh() {
  const target=$('format').value;
  const chosen=layers.filter(g=>selected.has(g.id));
  const whole=selected.has('privacy');
  $('layers').hidden=target!=='surge';
  for(const [id,box] of categories)box.checked=selected.has(id);
  const hooks=placements.filter(e=>selected.has(e.id));
  for(const option of $('format').options)option.disabled=(chosen.length>0 && option.value!=='surge') ||
    (hooks.length>0 && !['surge','rs'].includes(option.value));
  $('apps').hidden=!['surge','rs'].includes(target);
  $('appHelp').textContent=target==='rs'?'RS 导出使用兼容语法。需在目标版本验证脚本参数、响应与 MITM。':
    'HTTPS 需要受信任的 MITM。脚本只改写指定接口。';
  for(const {all,entries} of appBoxes.values()) {
    const count=entries.filter(e=>selected.has(e.id)).length;
    all.checked=count===entries.length;
    all.indeterminate=count>0 && count<entries.length;
    if(entries.length>1)for(const e of entries)names.get(e.id).box.checked=selected.has(e.id);
  }
  const intercepted=[...new Set(hooks.filter(addsMitm).map(e=>e.host))];
  const alreadyVisible=[...new Set(hooks.filter(e=>!addsMitm(e)).map(e=>e.host))];
  $('authority').textContent=hooks.length?[
    '仅用于设备所有者授权的流量。导入后从 Hub 下载脚本。',
    intercepted.length?'解密范围包含这些主机的全部 HTTPS 请求，包括登录等其他路径。'+intercepted.join(' · '):'',
    alreadyVisible.length?'以下主机不新增解密，仅处理 HTTP 或已授权解密的 HTTPS。'+alreadyVisible.join(' · '):'',
  ].join(''):'';
  $('scopeNote').textContent=whole?'整类隐私追踪已包含下列功能。关闭该分类即恢复逐项选择。':
    '13 个完整主机名。筛选只改变当前可见项。';
  $('choose').disabled=whole;
  $('choose').hidden=whole;
  const shown=review.groups.filter(visible);
  for(const b of $('filters').children)b.setAttribute('aria-pressed',String(b.textContent===filter));
  for(const {panel,box,groups} of services.values()){
    const active=groups.filter(visible),n=active.filter(g=>selected.has(g.id)).length;
    panel.hidden=!active.length;
    box.disabled=whole;
    box.checked=whole||n>0&&n===active.length;
    box.indeterminate=!whole&&n>0&&n<active.length;
  }
  for(const g of review.groups){
    const {box,item}=names.get(g.id);
    box.disabled=whole;
    box.checked=whole||selected.has(g.id);
    item.hidden=!visible(g);
  }
  $('choose').textContent=shown.every(g=>selected.has(g.id))?'取消可见项':'选择可见项';
  const picked=review.groups.filter(g=>selected.has(g.id));
  const hidden=picked.filter(g=>!visible(g)).length;
  const counts=[];
  if(chosen.length)counts.push(chosen.length+' 类 · '+chosen.reduce((n,g)=>n+g.count,0)+' 条原生规则');
  if(hooks.length)counts.push(hooks.length+' 项应用内过滤');
  if(!whole && (picked.length||!hooks.length&&!chosen.length))counts.push(picked.length+' 项功能 · '+picked.flatMap(g=>g.rows).length+' 个主机'+(hidden?' · 含筛选外 '+hidden+' 项':''));
  $('count').textContent=counts.join(' + ');
  $('jump').textContent='查看草稿与导出 · '+$('count').textContent;
  $('undo').disabled=previous===null;
  $('clear').disabled=!selected.size;
  $('limits').textContent=chosen.length?'已选 Studio 分类，仅支持 Surge。先取消分类再切换格式。规则集使用 GitHub Raw，在线内容可更新。':{
    surge:'独立连接层模块。模块可能优先于原配置，请先检查与手动策略的冲突。',
    rs:'独立连接层模块，采用 Surge 兼容语法。请在 RS 上先检查优先级与实际动作。',
    mihomo:'仅 rules 片段。合入现有规则时保留原顺序，不要覆盖配置。',
    singbox:'仅保留原有 6 项功能。新选项不支持导出至此格式。',
  }[target];
  if(hooks.length)$('limits').textContent='仅导出一个模块，避免叠加现有 PROMAX。取消全部应用内过滤后才能选择纯规则格式。'+
    (chosen.length?'整类规则仅支持 Surge，规则集使用 GitHub Raw。':'')+
    (target==='rs'?'请在目标 RS 版本核对脚本与解密范围。':'');
  $('compare').hidden=true;
  $('delta').textContent='';
  $('download').disabled=true;
  try {
    const text=render(review,[...selected],target);
    $('preview').textContent=text||'未添加规则。未命中的请求继续原有分流。';
    $('download').disabled=!text;
    if(previous) {
      const before=render(review,previous.keys,previous.format);
      const rows=s=>new Set(s.split('\n').filter(Boolean));
      const prev=rows(before),now=rows(text);
      const delta=[...[...prev].filter(r=>!now.has(r)).map(r=>'− '+r),
        ...[...now].filter(r=>!prev.has(r)).map(r=>'+ '+r)];
      $('delta').textContent=delta.join('\n')||'本次选择未改变导出内容。';
      $('compare').hidden=false;
    }
  } catch {
    $('download').disabled=true;
    $('preview').textContent='无法安全表示当前动作，已暂停导出。';
  }
}
$('format').onchange=()=>{$('status').textContent='';refresh();};
$('choose').onclick=()=>{
  const subset=review.groups.filter(visible);
  change(subset,subset.some(g=>!selected.has(g.id)));
};
$('clear').onclick=()=>change([...review.groups,...layers,...placements],false);
$('undo').onclick=()=>{
  if(previous===null)return;
  selected.clear();
  $('format').value=previous.format;
  for(const id of previous.keys) selected.add(id);
  previous=null;
  $('status').textContent='';
  refresh();
};
$('download').onclick=()=>{
  if($('download').disabled)return;
  const format=$('format').value, text=render(review,[...selected],format);
  if(!text || text!==$('preview').textContent)return;
  download(text,'hub-reviewed-'+format+'.'+formats[format][1]);
  $('status').textContent='已请求下载。设备配置保持原样。';
};
function download(text,filename) {
  const a=document.createElement('a');
  a.href=URL.createObjectURL(new Blob([text],{type:'text/plain;charset=utf-8'}));
  a.download=filename;
  a.click();
  setTimeout(()=>URL.revokeObjectURL(a.href),5000);
}
const counter=counters();
$('demo').onclick=()=>{
  counter.clear();
  for(const [outcome,matched,retry,sent,received] of [
    ['refused',true,false,0,0],['refused',true,true,0,0],
    ['failure',false,null,0,0],['connected',false,true,0,0],
    ['connected',false,false,12,48],
  ]) counter.add({outcome,matched,retry,sent,received});
  const t=counter.read();
  $('stats').textContent='合成回放 · 尝试 '+t.attempts+' 次，命中 '+t.matched+' 次，明确重试 '+t.retries+
    ' 次，重试状态未知 '+t.unknownRetry+' 次。拒绝 '+t.refused+'，失败 '+t.failures+'，连接成功 '+t.connected+
    '，有载荷 '+t.transfers+'。发出 '+t.sent+' B，收到 '+t.received+' B。';
  $('erase').disabled=false;
};
$('erase').onclick=()=>{counter.clear();$('erase').disabled=true;$('stats').textContent='暂无观测数据';};
refresh();
