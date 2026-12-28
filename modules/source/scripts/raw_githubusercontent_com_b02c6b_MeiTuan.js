// Generated from https://raw.githubusercontent.com/ZenmoFeiShi/Qx/refs/heads/main/MeiTuanNoAd.js by Script Hub.
(function () {
    const tabs = ["首页", "神券", "我的"];
    function rewrite(body) {
        if (typeof body !== "string" || (!body.includes("\\u") &&
            !body.includes('"oneCentBuy"') && !/"data"\s*:\s*\[/.test(body))) return {};
        const page = JSON.parse(body);
        const data = page?.data;
        if (Array.isArray(data)) {
            let kept = 0;
            for (let i = 0; i < data.length; i++) {
                const item = data[i];
                if (!tabs.includes(item?.name)) continue;
                if (kept !== i) data[kept] = item;
                kept++;
            }
            if (kept === data.length) return {};
            data.length = kept;
        } else if (data?.oneCentBuy) {
            delete data.oneCentBuy;
        } else {
            return {};
        }
        return { body: JSON.stringify(page) };
    }
    let result = {};
    try { result = rewrite($response.body); } catch { /* Preserve malformed payloads. */ }
    $done(result);
})();
