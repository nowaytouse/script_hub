// Generated from https://raw.githubusercontent.com/fmz200/wool_scripts/main/Scripts/dianyinglieshou.js by Script Hub.
(function () {
    function rewrite() {
        if (!$request.url.includes("/api/v1/movie/index_recommend?")) return {};
        const body = $response.body;
        if (typeof body !== "string" || (!body.includes("advert_self") &&
            !body.includes('"type"') && !body.includes("\\u"))) return {};
        const page = JSON.parse(body);
        if (!Array.isArray(page?.data)) return {};
        let kept = 0, changed = false;
        for (const row of page.data) {
            if (row == null) return {};
            if (row.layout === "advert_self") continue;
            if (Array.isArray(row.list)) {
                let count = 0;
                for (const item of row.list) {
                    if (item == null) return {};
                    if (item.type === 3) continue;
                    if (row.list[count] !== item) row.list[count] = item;
                    count++;
                }
                if (count !== row.list.length) { row.list.length = count; changed = true; }
            }
            if (page.data[kept] !== row) page.data[kept] = row;
            kept++;
        }
        if (kept === page.data.length && !changed) return {};
        page.data.length = kept;
        return { body: JSON.stringify(page) };
    }
    let result = {};
    try { result = rewrite(); } catch { /* Leave malformed responses untouched. */ }
    $done(result);
})();
