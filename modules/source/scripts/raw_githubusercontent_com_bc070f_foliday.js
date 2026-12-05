// Generated from https://raw.githubusercontent.com/zirawell/R-Store/main/Res/Scripts/AntiAd/foliday.js by Script Hub.
(function () {
    function rewrite() {
        if (!$request.url.includes("getPageComponents")) return {};
        const body = $response.body;
        const ad = "TCMP_home_followingadvertising";
        if (typeof body !== "string" || (!body.includes(ad) && !body.includes("\\u"))) return {};
        const page = JSON.parse(body);
        const components = page?.data?.pageComponents;
        if (!Array.isArray(components)) return {};
        let kept = 0;
        for (let i = 0; i < components.length; i++) {
            if (components[i]?.componentCode === ad) continue;
            if (i !== kept) components[kept] = components[i];
            kept++;
        }
        if (kept === components.length) return {};
        components.length = kept;
        return { body: JSON.stringify(page) };
    }
    let result = {};
    try { result = rewrite(); } catch { /* Leave malformed responses unchanged. */ }
    $done(result);
})();
