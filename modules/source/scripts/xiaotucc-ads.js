// Generated from https://raw.githubusercontent.com/fmz200/wool_scripts/main/Scripts/xiaotucc.js by Script Hub.
(() => {
    function clean({ body, status }, url) {
        if (status !== 200 || typeof body !== "string") return {};
        if (!/^https?:\/\/mapi\.xiaotucc\.com\/main_page\/index\/getActivity(?:\?|$)/.test(url) || !/"p3"/.test(body) || /\d{16}/.test(body)) return {};
        const obj = JSON.parse(body);
        const data = obj?.data;
        if (!data || typeof data !== "object") return {};
        if (!("p3" in data)) return {};
        delete data.p3;
        return { body: JSON.stringify(obj) };
    }
    let result = {};
    try { result = clean($response, $request.url); } catch { /* Preserve unknown responses. */ }
    $done(result);
})();
