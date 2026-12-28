// Generated from https://raw.githubusercontent.com/fmz200/wool_scripts/main/Scripts/coco.js by Script Hub.
(function () {
    const fields = ["top_background_url","bottom_banner_list"];
    function rewrite(body) {
        // JSON permits Unicode escapes in property names.
        if (typeof body !== "string" ||
            ((!fields.some(key => body.includes('"' + key + '"')) || !body.includes('"data"')) && !body.includes("\\u"))) return {};
        const value = JSON.parse(body);
        const data = value && value.data;
        if (!data || typeof data !== "object" || Array.isArray(data)) return {};
        let changed = false;
        for (const key of fields) {
            if (Object.prototype.hasOwnProperty.call(data, key)) {
                delete data[key];
                changed = true;
            }
        }
        return changed ? { body: JSON.stringify(value) } : {};
    }
    let result = {};
    try {
        result = rewrite($response.body);
    } catch {
        // Leave malformed responses untouched.
    }
    $done(result);
})();
