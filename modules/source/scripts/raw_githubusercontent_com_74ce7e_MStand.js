(() => {
    function clean({ body, status }, url) {
        if (status !== 200 || typeof body !== "string") return {};
        if (!/^https:\/\/api\.prod\.dj\.mstand\.cn\/scrm\/mini\/app\/index\/info(?:\?|$)/.test(url) || !/"home[A-Za-z]+Adv"/.test(body) || /\d{16}/.test(body)) return {};
        const obj = JSON.parse(body);
        const data = obj?.data;
        if (!data || typeof data !== "object") return {};
        let changed = false;
        for (const key of ["homeDineInAdv", "homePickupAdv", "homeEventThemesAdv", "homeRootAdv",
            "homeTopAdv", "homeDialogAdv", "homeBannerAdv", "homeCouponAdv", "homeCompanyAdv", "homeDeliveryAdv"]) {
            if (key in data) { delete data[key]; changed = true; }
        }
        const news = data.homeNewsAdv;
        if (news && typeof news === "object" && "jumpValue" in news) { delete news.jumpValue; changed = true; }
        if (!changed) return {};
        return { body: JSON.stringify(obj) };
    }
    let result = {};
    try { result = clean($response, $request.url); } catch { /* Preserve unknown responses. */ }
    $done(result);
})();
