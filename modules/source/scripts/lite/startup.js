// Script Hub Lite: preserve the launch response outside the identified ad slot.
(() => {
    function clean() {
        const { status, body } = $response;
        if (status !== 200 || typeof body !== "string") return {};
        const url = $request.url;
        const family = /^https?:\/\/fmapp\.chinafamilymart\.com\.cn\/api\/app\/market\/start\/ad(?:\?|$)/.test(url);
        if (!family && !/^https?:\/\/cmsapi\.dmall\.com\/app\/home\/homepageStartUpPic(?:\?|$)/.test(url)) return {};
        if (!body.includes(family ? '"relayDisplayUrl"' : '"welcomePage"') || /[0-9]{16}/.test(body)) return {};
        const page = JSON.parse(body);
        const data = page?.data;
        if (family) {
            if (page?.code !== "200" || typeof data?.relayDisplayUrl !== "string" || !data.relayDisplayUrl) return {};
            data.relayDisplayUrl = "";
        } else {
            const list = data?.welcomePage;
            if (!Array.isArray(list) || !list.length || !list.every(item =>
                Number.isFinite(item?.onlineTime) && Number.isFinite(item?.offlineTime))) return {};
            data.welcomePage = [];
        }
        return {body: JSON.stringify(page)};
    }
    let result = {};
    try { result = clean(); } catch { /* Preserve unexpected responses. */ }
    $done(result);
})();
