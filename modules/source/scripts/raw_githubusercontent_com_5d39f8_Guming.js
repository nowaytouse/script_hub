// Generated from https://raw.githubusercontent.com/fmz200/wool_scripts/main/Scripts/ming.js by Script Hub.
(() => {
    function clean({ body, status }, url) {
        if (status !== 200 || typeof body !== "string") return {};
        if (!/^https:\/\/newton\.gumingnc\.com\/newton-buyer\/newton\/buyer\/(?:ump|touch|external\/front)(?:[/?]|$)/.test(url) || !/"(?:adId|advertId|advertisementId)"/.test(body) || /\d{16}/.test(body)) return {};
        const obj = JSON.parse(body);
        const data = obj?.data;
        if (!data || typeof data !== "object") return {};
        if (!Array.isArray(data)) return {};
        const kept = data.filter(item => !item?.adId && !item?.advertId && !item?.advertisementId);
        if (kept.length === data.length) return {};
        obj.data = kept;
        return { body: JSON.stringify(obj) };
    }
    let result = {};
    try { result = clean($response, $request.url); } catch { /* Preserve unknown responses. */ }
    $done(result);
})();
