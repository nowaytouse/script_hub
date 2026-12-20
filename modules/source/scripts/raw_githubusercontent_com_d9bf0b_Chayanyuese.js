// Generated from https://raw.githubusercontent.com/fmz200/wool_scripts/main/Scripts/cyys.js by Script Hub.
(() => {
    function clean({ body, status }, url) {
        if (status !== 200 || typeof body !== "string") return {};
        if (!/^https:\/\/miniapp\.sexytea2013\.com\/cms\/slot\/queryByCodes\?codes=INDEX_TOP_BANNER(?:[&,]|%2[Cc]|$)/.test(url) || !/"INDEX_(?:SLOT_0[12]|TOP_BANNER)"/.test(body) || /\d{16}/.test(body)) return {};
        const obj = JSON.parse(body);
        const data = obj?.data;
        if (!data || typeof data !== "object") return {};
        if (Array.isArray(data)) return {};
        let changed = "INDEX_SLOT_01" in data || "INDEX_SLOT_02" in data;
        delete data.INDEX_SLOT_01;
        delete data.INDEX_SLOT_02;
        for (const slot of data.INDEX_TOP_BANNER?.contents ?? []) {
            if (!slot || typeof slot !== "object" || !("bubble" in slot || "figure" in slot)) continue;
            delete slot.bubble;
            delete slot.figure;
            changed = true;
        }
        if (!changed) return {};
        return { body: JSON.stringify(obj) };
    }
    let result = {};
    try { result = clean($response, $request.url); } catch { /* Preserve unknown responses. */ }
    $done(result);
})();
