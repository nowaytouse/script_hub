// PROMAX: plain JSON only. Encrypted or unfamiliar NetEase responses pass through.
(() => {
  const route = /^https?:\/\/(?:ipv4|interface\d?)\.music\.163\.com\/api\/(batch|link\/position\/show\/resource|link\/page\/discovery\/resource\/show)(?:\?|$)/.exec($request.url);
  const body = $response.body;
  if (!route || ($response.status != null && Number($response.status) !== 200) ||
      typeof body !== "string" || body.length > 524288 || !/^\s*\{/.test(body)) return $done({});
  const encoded = Object.entries($response.headers || {}).some(([key, value]) =>
    key.toLowerCase() === "content-encoding" && String(value).toLowerCase() !== "identity");
  if (encoded) return $done({});
  try {
    const json = JSON.parse(body, (_, value) => {
      if (Number.isInteger(value) && !Number.isSafeInteger(value)) throw new Error("cannot round-trip integer");
      return value;
    });
    const object = v => v !== null && typeof v === "object" && !Array.isArray(v);
    const data = json.data;
    let changed = false;
    if (route[1] === "batch") {
      const ad = json["/api/ad/get"]?.data;
      if (object(ad) && object(ad.ads) && Object.keys(ad.ads).length) {
        ad.ads = {};
        changed = true;
      }
      const social = json["/api/social/event/bff/ad/resources"];
      if (object(social?.data) && Object.keys(social.data).length) {
        social.data = {};
        changed = true;
      }
    } else if (route[1] === "link/position/show/resource") {
      if (data?.crossPlatformResource?.positionCode === "MyPageBar") {
        data.crossPlatformResource = {};
        changed = true;
      }
    } else if (object(data)) {
      if (Array.isArray(data.blocks) && data.blocks.some(b => b?.bizCode === "PAGE_DISCOVERY_BANNER")) {
        data.blocks = data.blocks.filter(b => b?.bizCode !== "PAGE_DISCOVERY_BANNER");
        changed = true;
      }
      if (typeof data.blockCodeOrderList === "string") {
        const order = JSON.parse(data.blockCodeOrderList);
        if (Array.isArray(order) && order.every(entry => typeof entry === "string") && order.includes("PAGE_DISCOVERY_BANNER")) {
          data.blockCodeOrderList = JSON.stringify(order.filter(code => code !== "PAGE_DISCOVERY_BANNER"));
          changed = true;
        }
      }
    }
    return $done(changed ? { body: JSON.stringify(json) } : {});
  } catch {
    return $done({});
  }
})();
