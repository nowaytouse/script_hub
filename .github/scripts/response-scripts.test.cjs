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
