// Generated from https://raw.githubusercontent.com/fmz200/wool_scripts/main/Scripts/ems.js by Script Hub.
(function () {
    function mayContainAd(text) {
        // Either JSON layer can escape part of the marker as Unicode.
        return text.includes("广告") || text.includes("\\u");
    }
    function rewrite(body) {
        if (typeof body !== "string" || !mayContainAd(body)) return {};
        const page = JSON.parse(body);
        const encoded = page?.info?.moduleJson;
        if (typeof encoded !== "string" || !mayContainAd(encoded)) return {};
        const modules = JSON.parse(encoded);
        if (!Array.isArray(modules)) return {};
        let kept = 0;
        for (let i = 0; i < modules.length; i++) {
            const item = modules[i];
            const name = item?.moduleName;
            if (typeof name !== "string" && !Array.isArray(name)) return {};
            if (name.includes("广告")) continue;
            if (kept !== i) modules[kept] = item;
            kept++;
        }
        if (kept === modules.length) return {};
        modules.length = kept;
        page.info.moduleJson = JSON.stringify(modules);
        return { body: JSON.stringify(page) };
    }
    let result = {};
    try { result = rewrite($response.body); } catch { /* Preserve malformed payloads. */ }
    $done(result);
})();
