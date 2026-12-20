const { test } = require('node:test');
const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { join } = require('node:path');
const { Script } = require('node:vm');

function run(script, url, body, status = 200) {
    let calls = 0, parses = 0, result;
    script.runInNewContext({
        $request: { url }, $response: { status, body },
        JSON: { parse(text) { parses++; return JSON.parse(text); }, stringify: JSON.stringify },
        $done(output) { calls++; result = output.body; }
    }, { timeout: 1000 });
    assert.equal(calls, 1);
    return [result, parses];
}

const cases = [
    ['raw_githubusercontent_com_153077_AlittleTea_T3.js', 'cappapi.alittle-tea.com/open?method=catering.set.ad&v=1', {ads: true}, undefined],
    ['t3-ads.js', 'passenger.t3go.cn/api/notoken/api/ad/getNegativescreen', {ads: true}, undefined],
    ['raw_githubusercontent_com_5d39f8_Guming.js', 'newton.gumingnc.com/newton-buyer/newton/buyer/ump/index', [{adId: 1}, {shop: true}], [{shop: true}]],
    ['raw_githubusercontent_com_d9bf0b_Chayanyuese.js', 'miniapp.sexytea2013.com/cms/slot/queryByCodes?codes=INDEX_TOP_BANNER',
        {INDEX_SLOT_01: {}, INDEX_TOP_BANNER: {contents: [{value: 'original', figure: 2, bubble: 3}]}},
        {INDEX_TOP_BANNER: {contents: [{value: 'original'}]}}],
    ['raw_githubusercontent_com_74ce7e_MStand.js', 'api.prod.dj.mstand.cn/scrm/mini/app/index/info',
        {nearbyShopInfo: [5], homeTopAdv: {}, homeNewsAdv: {jumpValue: true, title: 2}}, {nearbyShopInfo: [5], homeNewsAdv: {title: 2}}],
    ['raw_githubusercontent_com_91e207_LAWSON.js', 'lawsonapi.yorentown.com/area/sh-lawson/app/v1/home',
        {homeButtonList: [5], dysmorphismPictureList: [1]}, {homeButtonList: [5]}],
    ['xiaotucc-ads.js', 'mapi.xiaotucc.com/main_page/index/getActivity', {p3: 'promo', shop: 5}, {shop: 5}],
    ['huifu-ads.js', 'saas-ad.cloudpnr.com/huifuad-base-api/api/tactics/ad', [1, 2, 3, 4], [4]],
    ['huifu-ads.js', 'mcsp.cloudpnr.com/api/miniapp/popular/T_MINIAPP', {ad: 1}, undefined],
];
for (const [filename, path, data, expected] of cases) {
    test('Full: ' + path, () => {
        const script = new Script(readFileSync(join(__dirname, '../../modules/source/scripts', filename), 'utf8'));
        const url = 'https://' + path;
        const body = JSON.stringify({ok: true, data});
        const [result, parses] = run(script, url, body);
        assert.equal(parses, 1);
        assert.deepEqual(JSON.parse(result), expected === undefined ? {ok: true} : {ok: true, data: expected});
        for (const text of ['<html>', '{}', body.replace('true', '9007199254740993')]) {
            assert.deepEqual(run(script, url, text), [undefined, 0]);
        }
        assert.deepEqual(run(script, url, body, 403), [undefined, 0]);
        assert.deepEqual(run(script, url.replace('https://', 'https://other.test/'), body), [undefined, 0]);
        assert.equal(run(script, url, body.slice(0, -1))[0], undefined);
        if (filename === 't3-ads.js') {
            assert.deepEqual(run(script, url.replace('ad/getNegativescreen', 'leftmenu'), body), [undefined, 0]);
        }
    });
}
