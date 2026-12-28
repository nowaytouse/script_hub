'use strict';

// Only whole, manually reviewed source rows can be exported. Neither a form
// field nor an imported address can create a rule. The Studio owner and a
// service's purpose are separate axes. An empty choice has no output.
const formats = Object.freeze({
  surge: ['Surge', 'sgmodule'],
  rs: ['FlClash RS', 'sgmodule'],
  mihomo: ['Mihomo', 'yaml'],
  singbox: ['sing-box', 'json'],
});
function render(snapshot, keys, format) {
  if (typeof format !== 'string' || !Object.hasOwn(formats, format) || !Array.isArray(keys))
    throw Error('Unknown target or selection');
  const ids = new Set(keys);
  const apps=(snapshot.placements??[]).filter(g=>ids.has(g.id));
  if(apps.length) {
    if(!['surge','rs'].includes(format)) throw Error('An HTTP response hook needs a compatible module');
    if(ids.size!==keys.length) throw Error('Duplicate selection');
    const ordinary=keys.filter(id=>!apps.some(g=>g.id===id));
    const base=render(snapshot,ordinary,format);
    const {reviewedBinding:binding,addsMitm:allow}=typeof module==='object'?
      require('./placements.cjs'):{reviewedBinding,addsMitm};
    const hosts=[...new Set(apps.filter(allow).map(g=>g.host))];
    const header='#!name=Hub • App filters\n#!desc=Only visible responses are filtered. Use a single module.';
    const digest=snapshot.inputs['modules/source/scripts/hub-placements.js'];
    if(apps.some(g=>g.row!==binding(g,digest)))throw Error('Unreviewed script source');
    const credits=[...new Set(apps.map(g=>'# '+g.proof.credit+' · '+g.proof.license+' · '+g.proof.evidence))];
    return [base ? base.trimEnd().replace(/^#!name=.*\n/,'#!name=Hub • App filters\n')
      .replace(/^#!desc=.*/m,header.split('\n')[1]):header,
      '# Source: https://github.com/nowaytouse/script_hub/blob/master/modules/source/placements.json\n'+credits.join('\n'),
      '[Script]\n'+apps.map(g=>g.row).join('\n'),
      ...(hosts.length?['[MITM]\nhostname = %APPEND% '+hosts.join(', ')]:[])].join('\n\n')+'\n';
  }
  const selected = snapshot.groups.filter(g => ids.has(g.id));
  const layers = snapshot.native.groups.filter(g => ids.has(g.id));
  if (ids.size !== keys.length || selected.length + layers.length !== ids.size)
    throw Error('Unknown or duplicate selection');
  const hosts = new Set();
  for (const group of selected) {
    if (format==='singbox' && !group.legacy) throw Error('Unavailable in the frozen legacy set');
    if (group.owner !== 'privacy' || group.scope !== 'exact-host' ||
        group.policy !== 'REJECT' || !group.rows.length)
      throw Error('A changed policy, owner or scope needs a separate review');
    for (const row of group.rows) {
      if (typeof row.host !== 'string' || !/^(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z]{2,63}$/.test(row.host) ||
          row.host.length > 253 || hosts.has(row.host))
        throw Error('Invalid host or overlapping decisions');
      hosts.add(row.host);
    }
  }
  const rules = [...hosts].map(h => 'DOMAIN,' + h + ',REJECT');
  if(layers.length) {
    if(format!=='surge') throw Error('Native category actions require Surge');
    const native=snapshot.native.rules.filter(r=>ids.has(r.owner)).map(r=>r.rule);
    if(!ids.has('privacy')) native.push(...rules);
    const body=native.join('\n');
    const sets=snapshot.native.sets.filter(s=>body.includes('RULE-SET,'+s.name+',')).map(s=>s.body);
    return [
      '#!name=Hub • Studio Rules\n#!requirement=CORE_VERSION>=6011000\n#!desc=Static selection with online rule sets. Use one module.\n# Notices: https://github.com/nowaytouse/script_hub/blob/master/rulesets/Sources/licenses/README.md',
      '[Rule]\n'+body,...sets,
    ].join('\n\n')+'\n';
  }
  if (!hosts.size) return '';
  if (format === 'mihomo') return 'rules:\n' + rules.map(s => '  - ' + s).join('\n') + '\n';
  if (format === 'singbox') {
    return JSON.stringify({route:{rules:[{domain:[...hosts], action:'reject', method:'default'}]}}, null, 2) + '\n';
  }
  return '#!name=Hub • Reviewed hosts\n#!desc=Exact hosts only. Does not change other rules.\n[Rule]\n' +
    rules.join('\n') + '\n';
}

// An app may supply already classified counters. No host, time, request or
// connection identifier is needed. Unknown retries must not become zero.
function counters() {
  const zero = () => ({attempts:0, matched:0, retries:0, unknownRetry:0, refused:0,
    failures:0, connected:0, transfers:0, sent:0, received:0});
  let total = zero();
  function add(row) {
    const fields = ['matched','outcome','received','retry','sent'];
    if (!row || Object.getPrototypeOf(row) !== Object.prototype ||
        Reflect.ownKeys(row).length !== fields.length ||
        !fields.every(k => Object.hasOwn(Object.getOwnPropertyDescriptor(row,k) || {},'value')))
      throw Error('Expected a minimal observation');
    const {matched,outcome,received,retry,sent} = row;
    if (typeof matched !== 'boolean' || ![true,false,null].includes(retry) ||
        !['refused','failure','connected'].includes(outcome) ||
        ![sent,received].every(n => Number.isSafeInteger(n) && n >= 0) ||
        (outcome !== 'connected' && (sent || received)) ||
        (outcome === 'refused' && !matched))
      throw Error('Inconsistent observation');
    const next = {...total};
    next.attempts++;
    if (matched) next.matched++;
    if (retry === null) next.unknownRetry++;
    if (retry === true) next.retries++;
    if (outcome === 'refused') next.refused++;
    if (outcome === 'failure') next.failures++;
    if (outcome === 'connected') next.connected++;
    if (sent || received) next.transfers++;
    next.sent += sent;
    next.received += received;
    if (!Object.values(next).every(Number.isSafeInteger)) throw Error('Counter range exceeded');
    total = next;
  }
  return {add, read:() => ({...total}), clear:() => { total = zero(); }};
}
if (typeof module === 'object') module.exports = {formats, render, counters};
