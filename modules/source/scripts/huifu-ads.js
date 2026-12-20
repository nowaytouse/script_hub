// Generated from https://raw.githubusercontent.com/fmz200/wool_scripts/main/Scripts/huifutianxia_ads.js by Script Hub.
(() => {
    function clean({ body, status }, url) {
        if (status !== 200 || typeof body !== "string") return {};
        if (!/^https:\/\/(?:saas-ad\.cloudpnr\.com\/huifuad-base-api\/api\/tactics\/ad(?:\?|$)|mcsp\.cloudpnr\.com\/api\/miniapp\/popular\/T_MINIAPP$)/.test(url) || !/"data"/.test(body) || /\d{16}/.test(body)) return {};
        const obj = JSON.parse(body);
        const data = obj?.data;
        if (!data || typeof data !== "object") return {};
        if (url.startsWith("https://mcsp.")) {
            delete obj.data;
        } else {
            if (!Array.isArray(data) || data.length === 0) return {};
            data.splice(0, 3);
        }
        return { body: JSON.stringify(obj) };
    }
    let result = {};
    try { result = clean($response, $request.url); } catch { /* Preserve unknown responses. */ }
    $done(result);
})();
