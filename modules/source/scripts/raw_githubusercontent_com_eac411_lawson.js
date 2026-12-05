// Generated from https://raw.githubusercontent.com/fmz200/wool_scripts/main/Scripts/lawson.js by Script Hub.
(function () {
    function rewrite() {
        const path = $request.url.split("?", 1)[0];
        const clear = path.endsWith("/globalLaunch/listAdvert") ||
            path.endsWith("/home/getReservation/") || path.endsWith("/home/getRecommendations/");
        const banner = path.endsWith("/home/getConfigInfo/");
        const tabs = path.endsWith("/mina/systemSetting");
        if (!(clear || banner || tabs) || !$request.url.includes("?")) return {};
        const body = $response.body;
        const marker = clear ? '"data"' : banner ? '"dysmorphismPictureList"' : '"HOMETAB"';
        if (typeof body !== "string" || (!body.includes(marker) && !body.includes("\\u"))) return {};
        const page = JSON.parse(body);
        const data = page?.data;
        if (!data) return {};
        if (clear) {
            if (typeof data === "object" && !Array.isArray(data) && Object.keys(data).length === 0) return {};
            page.data = {};
        } else if (banner) {
            const list = data.dysmorphismPictureList;
            if (!list || (Array.isArray(list) && list.length === 0)) return {};
            data.dysmorphismPictureList = [];
        } else {
            if (!Array.isArray(data)) return {};
            let changed = false;
            for (const item of data) {
                if (item == null) return {};
                if (item.type !== "HOMETAB") continue;
                const value = item.typeValue;
                if (item.openFlg === false && value && typeof value === "object" &&
                    !Array.isArray(value) && Object.keys(value).length === 0) continue;
                item.openFlg = false;
                item.typeValue = {};
                changed = true;
            }
            if (!changed) return {};
        }
        return { body: JSON.stringify(page) };
    }
    let result = {};
    try { result = rewrite(); } catch { /* Leave malformed responses untouched. */ }
    $done(result);
})();
