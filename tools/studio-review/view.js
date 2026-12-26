'use strict';
const $=id=>document.getElementById(id);
function element(tag,text,cls) {
  const node=document.createElement(tag);
  node.textContent=text;
  if(cls) node.className=cls;
  return node;
}
const selected=new Set(), names=new Map(), services=new Map();
let filter='全部', previous=null;
const visible=g=>filter==='全部'||g.purpose===filter;

function change(groups,on) {
  previous=[...selected];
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
  for(const row of g.rows)note.append(element('code',row.host+' · '+review.source+' L'+row.line+' → AdBlock_Privacy.list L'+row.compiled));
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
  const shown=review.groups.filter(visible);
  for(const b of $('filters').children)b.setAttribute('aria-pressed',String(b.textContent===filter));
  for(const {panel,box,groups} of services.values()){
    const active=groups.filter(visible),n=active.filter(g=>selected.has(g.id)).length;
    panel.hidden=!active.length;
    box.checked=n>0&&n===active.length;
    box.indeterminate=n>0&&n<active.length;
  }
  for(const g of review.groups){
    const {box,item}=names.get(g.id);
    box.checked=selected.has(g.id);
    item.hidden=!visible(g);
  }
  $('choose').textContent=shown.every(g=>selected.has(g.id))?'取消可见项':'选择可见项';
  const picked=review.groups.filter(g=>selected.has(g.id));
  const hidden=picked.filter(g=>!visible(g)).length;
  $('count').textContent=selected.size+' 项功能 · '+picked.flatMap(g=>g.rows).length+' 个主机'+(hidden?' · 含筛选外 '+hidden+' 项':'');
  $('jump').textContent='查看本地草稿 · '+$('count').textContent;
  $('undo').disabled=previous===null;
  $('clear').disabled=!selected.size;
  const target=$('format').value;
  $('limits').textContent={
    surge:'独立连接层模块。模块可能优先于原配置，请先检查与手动策略的冲突。',
    rs:'独立连接层模块，采用 Surge 兼容语法。请在 RS 上先检查优先级与实际动作。',
    mihomo:'仅 rules 片段。合入现有规则时保留原顺序，不要覆盖配置。',
    singbox:'仅 route.rules 片段，使用原生默认拒绝。失败反馈和频率限制随内核而异。',
  }[target];
  $('download').disabled=true;
  try {
    const text=render(review,[...selected],target);
    $('preview').textContent=text||'未添加规则。未命中的请求继续原有分流。';
    $('download').disabled=!text;
  } catch {
    $('preview').textContent='无法安全表示当前动作，已暂停导出。';
  }
}
$('format').onchange=()=>{$('status').textContent='';refresh();};
$('choose').onclick=()=>{
  const subset=review.groups.filter(visible);
  change(subset,subset.some(g=>!selected.has(g.id)));
};
$('clear').onclick=()=>change(review.groups,false);
$('undo').onclick=()=>{
  if(previous===null)return;
  selected.clear();
  for(const id of previous) selected.add(id);
  previous=null;
  $('status').textContent='';
  refresh();
};
$('download').onclick=()=>{
  const format=$('format').value, text=render(review,[...selected],format);
  if(!text || text!==$('preview').textContent)return;
  const a=document.createElement('a');
  a.href=URL.createObjectURL(new Blob([text],{type:'text/plain;charset=utf-8'}));
  a.download='hub-reviewed-'+format+'.'+formats[format][1];
  a.click();
  setTimeout(()=>URL.revokeObjectURL(a.href),5000);
  $('status').textContent='已请求下载。设备配置保持原样。';
};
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
