// Script Hub. This same function runs in the offline editor and the response hook.
// The arguments are compiled identifiers, never field paths supplied by a request.
function applyPlacement(plan, request, response) {
  const plain = x => x !== null && typeof x === 'object' && !Array.isArray(x);
  const own = (x,k) => Object.prototype.hasOwnProperty.call(x,k);
  try {
    if (!plan || response.status !== 200 || typeof request.url !== 'string' ||
        (request.method !== undefined && !['GET','POST'].includes(request.method)) ||
        request.url.length > 8192 || /[\s#\\]/.test(request.url) ||
        !new RegExp(plan.pattern).test(request.url)) return {};
    const body = response.body;
    if (typeof body !== 'string' || !body || body.length > 131072 ||
        !body.includes('"'+plan.field.split('.').pop()+'"')) return {};
    for (const [key,value] of Object.entries(response.headers || {})) {
      if (/^(content-range|content-md5|content-digest|digest|signature|signature-input|x-signature)$/i.test(key) ||
          (/^content-type$/i.test(key) && !/^application\/(?:[a-z0-9.-]+\+)?json(?:\s*;|$)/i.test(value))) return {};
    }
    // Count UTF-8 too. The module's max-size is the primary limit.
    if (body.length > 43690 && /[^\x00-\x7f]/.test(body)) {
      let bytes = body.length;
      for (let i = 0; i < body.length; i++) {
        const c = body.charCodeAt(i);
        if (c < 0x80) continue;
        if (c >= 0xd800 && c <= 0xdfff) {
          if (c > 0xdbff || ++i === body.length || (body.charCodeAt(i) & 0xfc00) !== 0xdc00) return {};
          bytes += 2; // A four-byte character already counted as two code units.
        } else bytes += c < 0x800 ? 1 : 2;
        if (bytes > 131072) return {};
      }
    }
    const signed = text => /"(?:signature|sign|x-signature|digest)"\s*:/i.test(text);
    const roundTrips = (text,value) => {
      const canonical = JSON.stringify(value);
      return canonical === text || canonical === text.replace(/"(?:[^"\\]|\\.)*"|[ \t\n\r]+/g, s => s[0] === '"' ? s : '');
    };
    const root = JSON.parse(body);
    if (!plain(root) || signed(body) ||
        ['error','errors'].some(k => own(root,k)) ||
        (own(root,'success') && root.success !== true) ||
        (own(root,'code') && ![0,200,'0','200'].includes(root.code)) ||
        (own(root,'ret') && !(Array.isArray(root.ret) && root.ret.length &&
          root.ret.every(x => typeof x === 'string' && /^SUCCESS(?:::|$)/.test(x))))) return {};

    const path = plan.field.split('.');
    const key = path.pop();
    let parent = root;
    for (const k of path) {
      if (!own(parent,k) || !plain(parent[k])) return {};
      parent = parent[k];
    }
    if (!own(parent,key)) return {};
    // Refuse duplicate keys, rounded numbers and ambiguous spellings. Strip only
    // whitespace outside JSON strings. Never reserialize a clean response.
    const original = parent[key];
    let next, affected = original;
    const dropped = [];
    const objects = list => Array.isArray(list) && list.every(plain);
    const without = (list, isAd) => list.filter(item => {
      if (!isAd(item)) return true;
      dropped.push(item);
      return false;
    });
    switch (plan.action) {
      case 'remove':
        if (!(plain(original) && Object.keys(original).length ||
              typeof original === 'string' && original.length)) return {};
        break;
      case 'cards':
      case 'search':
      case 'ranking':
      case 'deals': {
        if (!objects(original)) return {};
        if (plan.action === 'cards' && !original.every(x => typeof x.type === 'string')) return {};
        // Do not treat a layout position, a missing id or an ordinary banner as an ad.
        next = without(original, x => {
          if (plan.action === 'cards') return ['banner_area','promotion'].includes(x.type);
          if (plan.action === 'search')
            return x.article_tag === '广告' || (request.url.includes('?') && x.model_type === 'ads');
          if (plan.action === 'ranking') return x.model_type === 'ads';
          return (Number.isSafeInteger(x.ad_banner_id) && x.ad_banner_id > 0) ||
            (typeof x.ad_banner_id === 'string' && /^[1-9]\d*$/.test(x.ad_banner_id)) ||
            ['ad_campaign_id_','ad_campaign_name'].includes(x.ad);
        });
        if (!next.length || !dropped.length) return {};
        affected = dropped;
        break;
      }
      case 'postal': {
        // EMS embeds a second JSON document. Check it independently before
        // editing. A carousel can include parcel and service shortcuts.
        if (typeof original !== 'string' || !original.includes('广告') || signed(original)) return {};
        const modules = JSON.parse(original);
        if (!objects(modules) || !modules.every(x => typeof x.moduleName === 'string') ||
            !roundTrips(original,modules)) return {};
        const kept = without(modules, x => /^(?:开屏|弹窗|横幅)?广告$/.test(x.moduleName));
        if (!dropped.length || !kept.length) return {};
        affected = dropped;
        next = JSON.stringify(kept);
        break;
      }
      case 'marketing': {
        const promo = x => [30,50,90,100,320,770].includes(x.region_code);
        if (!objects(original)) return {};
        for (const region of original) {
          if (!Number.isSafeInteger(region.region_code)) return {};
          if (region.region_code !== 2 && !(promo(region) && own(region,'positions'))) continue;
          if (!objects(region.positions) || !region.positions.every(x => Number.isSafeInteger(x.component_code))) return {};
        }
        next = without(original, promo);
        for (const [i,region] of next.entries()) {
          if (region.region_code !== 2) continue;
          const positions = without(region.positions, x => [2,60,240,890,2503].includes(x.component_code));
          if (positions.length !== region.positions.length) next[i] = {...region,positions};
        }
        if (!dropped.length) return {};
        affected = dropped;
        break;
      }
      case 'launch': {
        if (!plain(original) || !plain(original.openAppAdvert)) return {};
        const ads = original.openAppAdvert.openAdvertOnline;
        if (!objects(ads) || !ads.length) return {};
        next = {...original,openAppAdvert:{...original.openAppAdvert,openAdvertOnline:[]}};
        if (own(original,'openAdKeepTime')) {
          if (!Number.isFinite(original.openAdKeepTime) || original.openAdKeepTime < 0) return {};
          next.openAdKeepTime = 0;
        }
        affected = ads;
        break;
      }
      case 'banners':
        if (!plain(original)) return {};
        next = {...original};
        for (const prop of ['bannerImages','moduleBannerImages']) {
          if (!own(original,prop)) continue;
          if (!objects(original[prop])) return {};
          if (!original[prop].length) continue;
          dropped.push(original[prop]);
          next[prop] = [];
        }
        if (!dropped.length) return {};
        affected = dropped;
        break;
      case 'blank':
        if (root.code !== '200' || typeof original !== 'string' || !original) return {};
        next = '';
        break;
      case 'timed':
        if (!Array.isArray(original) || !original.every(x => plain(x) &&
            Number.isFinite(x.onlineTime) && Number.isFinite(x.offlineTime) &&
            x.onlineTime < x.offlineTime)) return {};
        // fall through
      case 'empty':
        if (!Array.isArray(original) || !original.length) return {};
        next = [];
        break;
      default: return {};
    }
    if (!roundTrips(body,root)) return {};
    // A new schema may embed a business action inside what used to be an ad.
    // Limit this check to data that would actually be dropped.
    const businessKey = /^(?:login|auth|pay(?:ment)?|checkout|message|parcel|package|order|pickup|tracking[_-]?number|captcha|token|trial|offer[_-]?claim)(?:[_-]?(?:id|code|url|link|path))?$/i;
    const businessPath = /(?:^|[^a-z0-9])(?:login|sign[_-]?in|auth|oauth2?|pay(?:ment)?|checkout|messages?|orders?|pickup|captcha|trial(?:box)?|claim|account|usercenter)(?:$|[^a-z0-9])/i;
    function protectedAction(value) {
      if (!value || typeof value !== 'object') return false;
      for (const k of Object.keys(value)) {
        const v = value[k];
        if (businessKey.test(k)) return true;
        if (plan.action === 'postal' && typeof v === 'string') {
          if (/^\s*(?:[\[{]|%7b|%5b)/i.test(v)) return true;
          // An ad-labelled tile can also open a shipment or tracking screen.
          if (/(?:^|[^a-z0-9])(?:parcels?|packages?|waybills?|shipments?|tracking)(?:$|[^a-z0-9])|查件|寄件|取件|运单|包裹/i.test(decodeURIComponent(v))) return true;
        }
        if (typeof v === 'string' && /(?:action|type|route|path|url|link|href|target|scheme)$/i.test(k)) {
          if (businessPath.test(decodeURIComponent(v))) return true;
        } else if (protectedAction(v)) return true;
      }
      return false;
    }
    if (protectedAction(affected)) return {};
    if (plan.action === 'remove') delete parent[key];
    else parent[key] = next;
    return {body: JSON.stringify(root)};
  } catch {
    return {};
  }
}
