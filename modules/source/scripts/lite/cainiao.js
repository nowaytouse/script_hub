// Script Hub Lite: only the promotional banner in the two Cainiao account layouts.
(() => {
    function clean() {
        const { status, body } = $response;
        if (status !== 200 || typeof body !== "string" || !body.includes('"banner"')) return {};
        const page = /^https:\/\/cn-acs\.m\.cainiao\.com\/gw\/mtop\.cainiao\.app\.(mine\.main|e2e\.engine\.page\.fetch)\.cn(?:[/?]|$)/.exec($request.url);
        // Avoid rounding long numeric identifiers on a JSON round trip.
        if (!page || /[0-9]{16}/.test(body)) return {};
        const json = JSON.parse(body);
        const data = page[1] === "mine.main" ? json?.data : json?.data?.data;
        if (!data?.banner || Array.isArray(data)) return {};
        delete data.banner;
        return { body: JSON.stringify(json) };
    }
    let result = {};
    try { result = clean(); } catch { /* Forward unexpected responses unchanged. */ }
    $done(result);
})();
