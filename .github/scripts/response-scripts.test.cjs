const { test } = require('node:test');
const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { join } = require('node:path');
const { Script } = require('node:vm');

const root = join(__dirname, '../..');
const template = readFileSync(join(root, 'crates/processor/src/pipeline/functional_update/delete_fields.js'), 'utf8').replaceAll('\r\n', '\n');
function read(name) {
    return readFileSync(join(root, 'modules/source/scripts', name), 'utf8').replaceAll('\r\n', '\n');
}

function run(script, body, operation = 'HomeTimeline') {
    let calls = 0, parses = 0, writes = 0, result;
    script.runInNewContext({
        $response: { status: 200, body },
        $request: { url: 'https://x.com/i/api/graphql/id/' + operation },
        JSON: {
            parse(text) { parses++; return JSON.parse(text); },
            stringify(value) { writes++; return JSON.stringify(value); }
        },
        $done(value) { calls++; result = value; }
    }, { timeout: 1000 });
    assert.equal(calls, 1);
    return { body: result.body, parses, writes };
}

for (const [file, reviewed] of [
    ['raw_githubusercontent_com_624a43_FamilyMart.js', ['topBanner']],
    ['raw_githubusercontent_com_17662b_CoCo.js', ['top_background_url', 'bottom_banner_list']],
    ['raw_githubusercontent_com_b80858_Qingju.js', ['bannerInfoConfig']]
]) {
    test(file, () => {
        const generated = read(file);
        assert.match(generated.split('\n', 1)[0], /^\/\/ Generated from https:\/\/raw\.githubusercontent\.com\/fmz200\/wool_scripts\/main\/Scripts\/(?:FamilyMart|coco|qingju)\.js by Script Hub\.$/);
        const list = generated.match(/const fields = (\[[^\n]+\]);/)[1];
        const fields = JSON.parse(list);
        assert.ok(fields.length && fields.every(field => reviewed.includes(field)));
        assert.equal(generated.slice(generated.indexOf('\n') + 1), template.replace('/*fields*/[]', list));
        const script = new Script(generated);
        assert.deepEqual(run(script, '{"data":{"id":9007199254740993}}'), { body: undefined, parses: 0, writes: 0 });
        const key = fields[0];
        const escaped = '\\u' + key.charCodeAt(0).toString(16).padStart(4, '0') + key.slice(1);
        for (const name of [key, escaped]) {
            const changed = run(script, '{"data":{"' + name + '":false,"keep":7}}');
            assert.deepEqual(changed, { body: '{"data":{"keep":7}}', parses: 1, writes: 1 });
        }
        for (const text of ['{"data":[],"label":"' + key + '"}', '{"data":{},"other":{"' + key + '":3}}', '{"' + key + '":']) {
            assert.deepEqual(run(script, text), { body: undefined, parses: 1, writes: 0 });
        }
    });
}

test('X skips clean timelines and filters only reviewed entries and detail items', () => {
    const script = new Script(read('x-web-ads-safe.js'));
    const entries = [{ entryId: 'first' }, { entryId: 'promoted-1' }, { entryId: 'last' }];
    function detail(rows) {
        return { data: { threaded_conversation_with_injections_v2: { instructions: [{ entries: rows }] } } };
    }
    function home(rows) {
        return { data: { home: { home_timeline_urt: { instructions: [{ entries: rows }] } } } };
    }
    assert.deepEqual(run(script, JSON.stringify(home([entries[0]]))), { body: undefined, parses: 0, writes: 0 });
    assert.deepEqual(run(script, JSON.stringify(home([{entryId:'first', text:'We promoted the event'}]))), { body: undefined, parses: 0, writes: 0 });
    for (const op of ['HomeTimeline', 'HomeLatestTimeline']) {
        const escaped = JSON.stringify(home(entries)).replace('promoted', '\\u0070romoted');
        assert.equal(run(script, escaped, op).body, JSON.stringify(home([entries[0], entries[2]])));
    }
    const paid = { item: { itemContent: { promotedMetadata: {} } } };
    const organic = { entryId: 'reply' };
    const group = items => ({ content: { items } });
    const rows = [...entries, group([paid, organic, paid]), group([paid]), group([])];
    assert.equal(run(script, JSON.stringify(detail(rows)), 'TweetDetail').body,
        JSON.stringify(detail([entries[0], entries[2], group([organic]), group([])])));
    assert.deepEqual(run(script, JSON.stringify(detail([...rows, null])), 'TweetDetail'),
        { body: undefined, parses: 1, writes: 0 });
});

function reviewedPair(name, published) {
    const dir = join(root, 'crates/processor/src/pipeline/functional_update');
    const original = readFileSync(join(dir, 'reviewed', name + '.js'), 'utf8');
    const runtime = readFileSync(join(dir, name + '.js'), 'utf8').replaceAll('\r\n', '\n');
    const actual = read(published);
    assert.equal(actual.slice(actual.indexOf('\n') + 1), runtime);
    return [new Script(original), new Script(actual)];
}

test('EMS preserves clean nested JSON and filters the same modules as upstream', () => {
    const [original, script] = reviewedPair('ems', 'raw_githubusercontent_com_677fdb_EMS.js');
    const outer = inner => JSON.stringify({ info: { moduleJson: inner }, keep: 7 });
    const clean = outer('[ { "moduleName": "寄件" } ]');
    assert.deepEqual(run(script, clean), { body: undefined, parses: 0, writes: 0 });
    assert.equal(run(original, clean).writes, 2);
    for (const name of ['"开屏广告"', '"开屏\\u5e7f告"', '["广告"]']) {
        const mixed = outer('[{"moduleName":"寄件"},{"moduleName":' + name + '},{"moduleName":"查件"}]');
        assert.deepEqual(run(script, mixed), run(original, mixed));
    }
    const plain = outer('[{"moduleName":"广告"}]');
    const escaped = plain.replace('广告', '\\u5e7f\\u544a');
    assert.deepEqual(run(script, escaped), run(original, escaped));
    for (const body of [outer('[{"moduleName":"寄件","label":"广告"}]'), outer('[{"moduleName":"广告"},null]'), outer('广告!'), '广告!']) {
        const result = run(script, body);
        assert.equal(result.body, undefined);
        assert.equal(result.writes, 0);
    }
});

test('Meituan retains upstream tab order, duplicates and truthy-field semantics', () => {
    const [original, script] = reviewedPair('meituan', 'raw_githubusercontent_com_b02c6b_MeiTuan.js');
    for (const data of [
        [null, {name:'我的'}, {name:'广告'}, {name:'首页'}, {name:'神券'}, {name:'我的'}],
        [{ name:'其他' }], { oneCentBuy: { offer: 3 }, keep: 5 },
    ]) {
        const input = JSON.stringify({data, keep: 12});
        assert.deepEqual(run(script, input), run(original, input));
    }
    for (const data of [[], [{name:'我的'}], {oneCentBuy: false}, {oneCentBuy: 0}]) {
        const input = JSON.stringify({data});
        assert.deepEqual(run(script, input), { body: undefined, parses: 1, writes: 0 });
        assert.equal(run(original, input).writes, 1);
    }
    assert.deepEqual(run(script, '{"id":9007199254740993}'), { body: undefined, parses: 0, writes: 0 });
    const escaped = '{"\\u0064ata":{"oneCentBuy":true}}';
    assert.deepEqual(run(script, escaped), run(original, escaped));
    assert.equal(run(script, '{"data":').body, undefined);
    for (const data of [{}, null, {title:'菜单', images:['cover.jpg']}]) {
        assert.deepEqual(run(script, JSON.stringify({data})), { body: undefined, parses: 0, writes: 0 });
    }
});

test('Foliday skips clean pages and preserves upstream filtering on changed pages', () => {
    const [original, script] = reviewedPair('foliday', 'raw_githubusercontent_com_bc070f_foliday.js');
    const op = 'getPageComponents';
    const ad = {componentCode:'TCMP_home_followingadvertising'};
    const pack = list => JSON.stringify({data:{pageComponents:list}, title:'首页'});
    const clean = pack([{componentCode:'banner', image:'cover.jpg'}, null]);
    assert.deepEqual(run(script, clean, op), {body:undefined, parses:0, writes:0});
    assert.equal(run(original, clean, op).writes, 1);
    const mixed = pack([ad, null, {componentCode:'store'}, ad]);
    for (const body of [mixed, mixed.replaceAll('TCMP', '\\u0054CMP'), pack([ad])]) {
        assert.deepEqual(run(script, body, op), run(original, body, op));
    }
    assert.deepEqual(run(script, mixed, 'other'), {body:undefined, parses:0, writes:0});
    assert.deepEqual(run(script, pack([{title:ad.componentCode}]), op), {body:undefined, parses:1, writes:0});
    assert.equal(run(script, mixed.slice(0,-1), op).body, undefined);
});
