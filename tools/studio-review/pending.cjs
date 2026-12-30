'use strict';
// Read the shipped projection, never a user's profile or a fresh upstream.
// Historical P4 holds are a subset of "Pending" in live.json.
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');

// Only join surviving exact typed rows from the same physical owner/shard.
// Never infer a purpose from contributor membership, even if unanimous.
function lineage(root) {
  const {createHash} = require('node:crypto');
  const data = JSON.parse(fs.readFileSync(path.join(root,'target/studio-lineage-v1.json'),'utf8'));
  for(const group of data.groups) {
    assert.ok(group.length && group.every(([source,category,conditional]) =>
      /^[0-9a-f]{64}$/.test(source) && /^\w+$/.test(category) && typeof conditional === 'boolean'), 'bad contributor group');
  }
  return name => {
    const file = name.replace(/^(Other|Threat)_/,'');
    const shard = data.shards[file];
    assert.ok(shard, 'missing lineage '+file);
    const body = fs.readFileSync(path.join(root,'rulesets/AdBlock',file),'utf8');
    const rows = body.split(/\r?\n/).filter(s => s && !s.startsWith('#'));
    const hash = createHash('sha256').update(rows.length ? rows.join('\n')+'\n' : '').digest('hex');
    assert.equal(hash,shard.sha256,'stale lineage '+file);
    assert.equal(rows.length,shard.rows.length,file);
    const lookup = new Map();
    for(const [i,row] of rows.entries()) {
      const index = shard.rows[i];
      assert.ok(Number.isInteger(index) && data.groups[index] && !lookup.has(row), file);
      lookup.set(row,data.groups[index]);
    }
    return row => {
      assert.ok(lookup.has(row),'unmatched typed rule in '+file);
      return lookup.get(row);
    };
  };
}

function audit(root, emit = () => {}, origins) {
  const read = name => fs.readFileSync(path.join(root, 'rulesets/Studio', name), 'utf8');
  const lines = name => read(name).split(/\r?\n/).filter(s => s && !s.startsWith('#'));
  const manifest = fs.readFileSync(path.join(root,'modules/surge/studio/github/PROMAX-Studio.sgmodule'),'utf8');
  const slices = new Set(Array.from(manifest.matchAll(/^# StudioSlice (\w+\.list) /gm), m => m[1]));
  const counts = JSON.parse(read('Purpose/live.json'));
  const held = new Set(lines('review-conflicts.txt'));
  const index = new Map();
  const hashes = new Set();
  for (const row of read('live.tsv').split(/\r?\n/)) {
    const hash = row.match(/^# (\w+) [a-f0-9]{64}$/);
    if(hash) hashes.add(hash[1]);
    if(!row || row.startsWith('#')) continue;
    const [host,id,feeds] = row.split('\t');
    assert.ok(feeds && !index.has(host) && !held.has(host), 'invalid live evidence' + (origins ? '\tcontributors' : ''));
    index.set(host, {id,feeds});
  }
  const missingHashes = lines('live-sources.tsv').map(l => l.split('\t')[0]).filter(id => !hashes.has(id));
  const typed = new Map();
  if(fs.existsSync(path.join(root,'rulesets/Studio/Purpose/typed-review.tsv'))) {
    const live = new Set(read('live.tsv').split(/\r?\n/).filter(row=>row.startsWith('# ')));
    const tags = new Map(lines('live-sources.tsv').map(row=>row.split('\t').slice(0,2)));
    for(const row of lines('Purpose/typed-review.tsv')) {
      const [base,matcher,feed,,,hash] = row.split('\t');
      assert.match(matcher,/^DOMAIN-WILDCARD,[a-z0-9.*-]+$/);
      assert.ok(tags.has(feed));
      if(live.has('# '+feed+' '+hash)) typed.set(base+'\t'+matcher,tags.get(feed));
    }
  }
  const groups = {};
  let classified = 0, pending = 0;
  for(const name of Object.keys(counts).sort()) {
    const m = name.match(/^(Other|Threat)_AdBlock_(Advertising|Privacy|Security|AntiAD|ThreatIntel_Ultimate)(?:_\d+|_other_extra)?\.list$/);
    assert.ok(m, name);
    const group = m[1]+'/'+m[2];
    const tally = groups[group] ||= {unknown:0, nonLiteral:0, held:0, conflict:0};
    const provider = (slices.has(name) ? 'P4Pending_' : '') + name;
    const actual = {};
    const lookup = origins?.(name);
    for(const row of lines('Purpose/'+provider)) {
      const contributors = lookup?.(row);
      const host = row.match(/^DOMAIN(?:-SUFFIX)?,([^,]+)$/)?.[1];
      const match = index.get(host);
      const entry = !['Other/Advertising','Other/Privacy'].includes(group) && match?.feeds.split(',').some(id => id.startsWith('other_')) ? undefined : match;
      const id = entry?.id || typed.get(name+'\t'+row) || 'Pending';
      actual[id] = (actual[id] || 0) + 1;
      if(id !== 'Pending' && id !== 'Conflict') { classified++; continue; }
      const reason = !host ? 'nonLiteral' : held.has(host) ? 'held' : entry ? 'conflict' : 'unknown';
      tally[reason]++;
      pending++;
      const fields = [group,provider,row,reason,entry?.feeds || ''];
      if(contributors) fields.push(JSON.stringify(contributors));
      emit(fields);
    }
    assert.deepEqual(actual, counts[name], name);
  }
  return {classified,pending,missingHashes,groups};
}

if(require.main === module) {
  const args = process.argv.slice(2);
  if(args.length > 1 || (args.length && !['--ledger','--lineage'].includes(args[0]))) throw Error('Usage: node pending.cjs [--ledger|--lineage]');
  const root = path.resolve(__dirname,'../..');
  const origins = args[0] === '--lineage' ? lineage(root) : undefined;
  const result = audit(root,undefined,origins);
  if(args.length) {
    console.log('owner\tprovider\tmatcher\treason\tevidence' + (origins ? '\tcontributors' : ''));
    audit(root, fields => console.log(fields.join('\t')),origins);
  } else console.log(JSON.stringify(result,null,2));
}
module.exports = {audit,lineage};
