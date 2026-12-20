// Generated from https://raw.githubusercontent.com/fmz200/wool_scripts/main/Scripts/alittle-tea.js by Script Hub.
(() => {
    function clean({ body, status }, url) {
        if (status !== 200 || typeof body !== "string") return {};
        if (!/^https:\/\/cappapi\.alittle-tea\.com\/open\?method=catering\.set\.ad(?:&|$)/.test(url) || !/"data"/.test(body) || /\d{16}/.test(body)) return {};
        const obj = JSON.parse(body);
        const data = obj?.data;
        if (!data || typeof data !== "object") return {};
        delete obj.data;
        return { body: JSON.stringify(obj) };
    }
    let result = {};
    try { result = clean($response, $request.url); } catch { /* Preserve unknown responses. */ }
    $done(result);
})();
