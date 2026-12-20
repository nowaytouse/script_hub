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

function run(script, body, operation = 'HomeTimeline', headers = {}) {
    let calls = 0, parses = 0, writes = 0, result;
    script.runInNewContext({
        $response: { status: 200, body, headers },
        $request: { url: operation.startsWith('https://') ? operation : 'https://x.com/i/api/graphql/id/' + operation },
        JSON: {
            parse(text, reviver) { parses++; return JSON.parse(text, reviver); },
            stringify(value) { writes++; return JSON.stringify(value); }
        },
        $done(value) { calls++; result = value; }
    }, { timeout: 1000 });
    assert.equal(calls, 1);
    return { body: result.body, parses, writes };
}

test('Lite only removes Cainiao account banners, never package or login data', () => {
    const script = new Script(read('lite/cainiao.js'));
    const host = 'https://cn-acs.m.cainiao.com/gw/mtop.cainiao.app.';
    const mine = host + 'mine.main.cn/1.0/';
    const page = host + 'e2e.engine.page.fetch.cn?version=2';
    const data = { banner: { slot: 'promo' }, order: { id: 7 }, packageArea: ['parcel'], wallet: 9 };
    const { banner, ...kept } = data;
    assert.deepEqual(JSON.parse(run(script, JSON.stringify({data}), mine).body), {data: kept});
    assert.deepEqual(JSON.parse(run(script, JSON.stringify({data: {data, banner}}), page).body),
        { data: {data: kept, banner} });
    for (const url of [host+'login.cn', mine.replace('.cn/', '.cn.evil/'), mine.replace('cn-acs.', 'other.')]) {
        assert.equal(run(script, JSON.stringify({data}), url).parses, 0);
    }
    for (const body of ['{}', '<html>', '{"data":{"id":9007199254740993,"banner":1}}', JSON.stringify({data: kept})]) {
        const out = run(script, body, mine);
        assert.equal(out.parses, 0);
        assert.equal(out.body, undefined);
    }
    assert.equal(run(script, '{"banner":', mine).body, undefined);
});

test('Lite launch handlers keep unrelated fields and skip unexpected layouts', () => {
    const script = new Script(read('lite/startup.js'));
    const family = 'https://fmapp.chinafamilymart.com.cn/api/app/market/start/ad';
    const dmall = 'https://cmsapi.dmall.com/app/home/homepageStartUpPic';
    const payload = {code:'200', data:{relayDisplayUrl:'ad', welcomePage:[{onlineTime:1,offlineTime:9}], keep:1}};
    const body = JSON.stringify(payload);
    for (const [url, slot] of [[family,{relayDisplayUrl:''}], [dmall,{welcomePage:[]}]]) {
        const out = run(script, body, url+'?v=2');
        assert.deepEqual(JSON.parse(out.body), {code:'200',data:{...payload.data,...slot}});
        assert.equal(run(script, out.body, url).body, undefined);
        assert.equal(run(script, body, url+'Other').parses, 0);
        assert.equal(run(script, body, url+'/account').parses, 0);
        for (const invalid of ['{}', '<html>', body.replace('"keep":1','"keep":9007199254740993')]) {
            assert.equal(run(script, invalid, url).parses, 0);
        }
    }
    assert.equal(run(script, body.replace('200','401'), family).body, undefined);
    assert.equal(run(script, body.replace('onlineTime','unknown'), dmall).body, undefined);
});

test('Lite promotions skip login, order, ride and unrelated fields', () => {
    const script = new Script(read('lite/promotions.js'));
    for (const [url, wrap, ads] of [
        ['https://conf.diditaxi.com.cn/homepage/v1/other/fast?x=1',
            data => ({data:{order_cards:data,disorder_cards:{riding_code_card:3}}}), {marketing_card:1,super_banner_card:2}],
        ['https://res.xiaojukeji.com/resapi/activity/mget?x=1',
            data => ({data}), {mult_home_banner:[1]}],
        ['https://common.diditaxi.com.cn/common/v5/usercenter/layout',
            data => ({data:{instances:data}}), {center_marketing_card:1}],
        ['https://api.pinduoduo.com/api/alexa/homepage/hub?x=1',
            data => ({result:{dy_module:data,icon_set:[1]}}), {irregular_banner_dy:1}],
    ]) {
        const keep = {id:7, order:{name:'item'},center_member_card:true};
        const body = JSON.stringify(wrap({...keep,...ads}));
        const out = run(script, body, url);
        assert.deepEqual(JSON.parse(out.body), wrap(keep));
        assert.deepEqual(run(script,out.body,url), {body:undefined,parses:0,writes:0});
        assert.equal(run(script,JSON.stringify({other:ads}),url).writes, 0);
        assert.equal(run(script,body.replace('"id":7','"id":9007199254740993'),url).parses, 0);
        assert.equal(run(script,body.slice(0,-1),url).body, undefined);
        assert.equal(run(script,body,new URL('/login',url).href).parses, 0);
    }
});

test('PROMAX leaves clean response bytes alone and completes once on malformed input', async () => {
    const cases = [
        ['github_com_6a936c_Amap_remove_ads.js', 'm5.amap.com/ws/valueadded/alimama/splash_screen?',
            {data: {ad: [{set: {setting: {display_time: 7}}, creative: [{}]}]}},
            {data: {ad: [{set: {setting: {display_time: 0}}, creative: [{start_time: 3818332800, end_time: 3818419199}]}]}}],
        ['github_com_aa7488_Cainiao_remove_ads.js', 'cn-acs.m.cainiao.com/gw/mtop.cainiao.app.mine.main.cn',
            {data: {banner: 'ad', keep: true}}, {data: {keep: true}}],
        ['github_com_3c8396_body-rewrite.js', 'api.pinduoduo.com/search?',
            {expansion: 'ad', keep: true}, {keep: true}, [['json-del', ['expansion']]]],
        ['github_com_3c8396_body-rewrite.js', 'example.test/',
            {slots: [0, 1]}, {slots: [0]}, [['json-del', ['slots[1]']]]],
    ];
    for (const [name, host, input, expected, args] of cases) {
        const script = new Script(read(name));
        const clean = '{"id":9007199254740993, "data":{"payload":"' + 'x'.repeat(262144) + '"}}';
        for (const body of [clean, '', 'not JSON', JSON.stringify(input), JSON.stringify(expected)]) {
            const changed = body === JSON.stringify(input);
            let calls = 0, writes = 0, logs = 0, result;
            script.runInNewContext({
                $request: {url: 'https://' + host}, $response: {body, status: 200, headers: {}},
                $argument: encodeURIComponent(JSON.stringify(args)),
                $done(value) { calls++; result = value; },
                $notification: {post() {}}, console: {log() { logs++; }},
                JSON: {parse: JSON.parse, stringify(value) { writes++; return JSON.stringify(value); }}
            }, {timeout: 1000});
            await new Promise(resolve => setImmediate(resolve));
            assert.equal(calls, 1, name);
            assert.equal(writes, Number(changed), name + ' bytes=' + body.length);
            if (body !== 'not JSON') assert.equal(logs, 0, name);
            if (changed) assert.deepEqual(JSON.parse(result.body), expected);
            else assert.equal(result.body, undefined, name);
        }
    }
});

test('NetEase rewrites only identified JSON ad fields and never touches encrypted or account routes', () => {
    const script = new Script(read('netease-promax-ads.js'));
    const base = 'https://interface3.music.163.com/api/';
    const clean = {'/api/music-vip-membership/client/vip/info': {data: {vipLevel: 0}}, '/api/comments': {data: {followed: false}}};
    const batch = {...clean, '/api/ad/get': {data: {ads: {slot: 1}, code: 200}}, '/api/social/event/bff/ad/resources': {data: {ad: 'x'}}};
    assert.deepEqual(JSON.parse(run(script, JSON.stringify(batch), base + 'batch?x=1').body), {
        ...clean, '/api/ad/get': {data: {ads: {}, code: 200}}, '/api/social/event/bff/ad/resources': {data: {}}});
    const banner = 'PAGE_DISCOVERY_BANNER';
    const discovery = {data: {blocks: [{bizCode: banner}, {bizCode: 'PLAYLIST'}], blockCodeOrderList: JSON.stringify(['PLAYLIST',banner])}};
    assert.deepEqual(JSON.parse(run(script, JSON.stringify(discovery), base + 'link/page/discovery/resource/show').body),
        {data: {blocks: [{bizCode: 'PLAYLIST'}], blockCodeOrderList: '["PLAYLIST"]'}});
    assert.deepEqual(JSON.parse(run(script, '{"data":{"crossPlatformResource":{"positionCode":"MyPageBar"},"id":7}}', base+'link/position/show/resource').body),
        {data: {crossPlatformResource: {},id: 7}});
    for (const path of ['batch/other', 'user/follow/users/mixed/get', 'link/home/framework/tab', 'song/play/more/list/v2']) {
        assert.equal(run(script, JSON.stringify(batch), base + path).parses, 0);
    }
    for (const url of [base.replace('/api/', '/eapi/')+'batch', base.replace('163.com','163.com.example.test')+'batch']) {
        assert.equal(run(script, JSON.stringify(batch), url).parses, 0);
    }
    for (const body of [new Uint8Array([1,2,3]), 'not JSON', '{"bad"', JSON.stringify(clean),
        '{"id":9007199254740993,"/api/ad/get":{"data":{"ads":{"slot":1}}}}']) {
        assert.equal(run(script, body, base + 'batch').body, undefined);
    }
    assert.equal(run(script, JSON.stringify(batch), base+'batch', {'Content-Encoding':'gzip'}).parses, 0);
});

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
        assert.deepEqual(run(script, '{"other":{"' + key + '":3}}'), { body: undefined, parses: 0, writes: 0 });
        assert.deepEqual(run(script, '{"' + key + '":'), { body: undefined, parses: 0, writes: 0 });
        assert.deepEqual(run(script, '{"\\u0064ata":{"' + key + '":false,"keep":7}}'),
            { body: '{"data":{"keep":7}}', parses: 1, writes: 1 });
        for (const text of ['{"data":[],"label":"' + key + '"}', '{"data":{},"other":{"' + key + '":3}}']) {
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

test('Lawson only wakes the reviewed handler on its five effective endpoints', () => {
    const file = 'raw_githubusercontent_com_eac411_lawson.js';
    const [original, script] = reviewedPair('lawson', file);
    const base = 'https://lawsonapi.yorentown.com', app = '/area/sh-lawson/app/v1/';
    const cases = [
        ['/portal/app/globalLaunch/listAdvert?', { data:[1] }],
        [app+'home/getReservation/?', {data:{offer:1}}],
        [app+'home/getRecommendations/?', {data:'offer'}],
        [app+'home/getConfigInfo/?', {data:{dysmorphismPictureList:[1],keep:1}}],
        [app+'mina/systemSetting?', {data:[{type:'HOMETAB',openFlg:true},{type:'other'}]}],
    ];
    for (const [client, ext] of [['surge','sgmodule'],['shadowrocket','module']]) {
        for (const mirror of ['', 'github']) {
            const name = '🚫 Universal Ad-Blocking Rules Dependency Component PROMAX (Kali-style).'+ext;
            const entries = readFileSync(join(root,'modules',client,'head_expanse',mirror,name),'utf8')
                .split(/\r?\n/).filter(line => line.includes('script-path=') && line.endsWith('/'+file)
                    && !line.includes("'{{{HubMode}}}'=='Lite'"));
            const rules = client === 'surge'
                ? entries.filter(line => line.includes(mirror ? 'raw.githubusercontent.com/' : 'cdn.jsdelivr.net/gh/'))
                : entries;
            if (client === 'surge') {
                assert.equal(entries.length, 4);
                assert.ok(entries.every(line => line.includes("'{{{HubMode}}}'!='Lite'")));
            }
            assert.equal(rules.length, 2);
            const patterns = rules.map(line => new RegExp(line.match(/pattern=([^,]+)/)[1]));
            for (const [path] of cases) assert.equal(patterns.filter(rx => rx.test(base+path+'a=1')).length, 1);
            for (const path of ['orders','login','payment','home/account?next=/mina/systemSetting?', 'home/getConfigInfoExtra/?']) {
                assert.ok(patterns.every(rx => !rx.test(base+app+path)));
            }
        }
    }
    for (const [path, payload] of cases) {
        const body=JSON.stringify(payload), url=base+path+'a=1';
        assert.deepEqual(run(script,body,url),run(original,body,url));
    }
    const tabs=base+cases[4][0];
    assert.deepEqual(run(script,'{"data":[{"type":"other"}]}',tabs),{body:undefined,parses:0,writes:0});
    assert.deepEqual(run(script,'{"data":[{"type":"HOMETAB","openFlg":false,"typeValue":{}}]}',tabs),{body:undefined,parses:1,writes:0});
    const escaped='{"data":[{"type":"HOME\\u0054AB"}]}';
    assert.deepEqual(run(script,escaped,tabs),run(original,escaped,tabs));
    assert.equal(run(script,'{"data":',base+cases[0][0]).body,undefined);
});

test('movie recommendations retain media and filter only the upstream ad types', () => {
    const [original, script] = reviewedPair('dianyinglieshou','raw_githubusercontent_com_6fc47b_dianyinglieshou.js');
    const url='https://app-v1.ecoliving168.com/api/v1/movie/index_recommend?x=1';
    const clean='{"data":[{"list":[{"cover":"poster.jpg","id":9007199254740993}]}]}';
    assert.deepEqual(run(script,clean,url),{body:undefined,parses:0,writes:0});
    const typed='{"data":[{"list":[{"type":"3","cover":"poster.jpg"}]}]}';
    assert.deepEqual(run(script,typed,url),{body:undefined,parses:1,writes:0});
    const mixed='{"data":[{"layout":"advert_self"},{"list":[{"type":0.3e1},{"type":"3"},{"cover":"poster.jpg"}]}]}';
    for (const body of [mixed,mixed.replace("advert_self","advert_\\u0073elf")]) {
        assert.deepEqual(run(script,body,url),run(original,body,url));
    }
    assert.equal(run(script,'{"data":[{"layout":"advert_self"}, null]}',url).body,undefined);
});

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
