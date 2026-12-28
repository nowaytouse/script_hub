(() => {
    function clean({ body, status }, url) {
        if (status !== 200 || typeof body !== "string") return {};
        if (!/^https:\/\/lawsonapi\.yorentown\.com\/area\/sh-lawson\/app\/v1\/home(?:[/?]|$)/.test(url) || !/"dysmorphismPictureList"/.test(body) || /\d{16}/.test(body)) return {};
        const obj = JSON.parse(body);
        const data = obj?.data;
        if (!data || typeof data !== "object") return {};
        if (!("dysmorphismPictureList" in data)) return {};
        delete data.dysmorphismPictureList;
        return { body: JSON.stringify(obj) };
    }
    let result = {};
    try { result = clean($response, $request.url); } catch { /* Preserve unknown responses. */ }
    $done(result);
})();
