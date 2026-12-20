// Script Hub Lite: only the banner fields reviewed in the upstream rewrite arguments.
(() => {
    function clean() {
        const { status, body } = $response;
        if (status !== 200 || typeof body !== "string") return {};
        const [path, query] = $request.url.split("?", 2);
        let keys, slot;
        switch (path) {
            case "https://conf.diditaxi.com.cn/homepage/v1/other/fast":
                if (query === undefined) return {};
                keys = ["marketing_card", "super_banner_card"];
                slot = page => page?.data?.order_cards;
                break;
            case "https://res.xiaojukeji.com/resapi/activity/mget":
                if (query === undefined) return {};
                keys = ["mult_home_banner"];
                slot = page => page?.data;
                break;
            case "https://common.diditaxi.com.cn/common/v5/usercenter/layout":
                if (query !== undefined) return {};
                keys = ["center_marketing_card"];
                slot = page => page?.data?.instances;
                break;
            case "https://api.pinduoduo.com/api/alexa/homepage/hub":
                if (query === undefined) return {};
                keys = ["irregular_banner_dy"];
                slot = page => page?.result?.dy_module;
                break;
            default: return {};
        }
        if (!keys.some(k => body.includes('"' + k + '"')) || /[0-9]{16}/.test(body)) return {};
        const page = JSON.parse(body);
        const data = slot(page);
        if (!data || typeof data !== "object" || Array.isArray(data)) return {};
        if (!keys.some(k => Object.prototype.hasOwnProperty.call(data, k))) return {};
        for (const key of keys) delete data[key];
        return {body: JSON.stringify(page)};
    }
    let result = {};
    try { result = clean(); } catch { /* Preserve unexpected responses. */ }
    $done(result);
})();
