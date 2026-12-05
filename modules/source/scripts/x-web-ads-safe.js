// SPDX-License-Identifier: GPL-3.0-only
// Endpoint and response schema reference: fmz200/wool_scripts (GPL-3.0), Scripts/X/X_ads.js.
// https://github.com/fmz200/wool_scripts/blob/main/Scripts/X/X_ads.js

(function () {
    function object(value) {
        return value !== null && typeof value === "object" && !Array.isArray(value);
    }

    function promoted(entry, content) {
        return (typeof entry.entryId === "string" && /^promoted(?:-|$)/.test(entry.entryId)) ||
            object(content && content.promotedMetadata);
    }

    function rewrite() {
        const operation = /^https:\/\/x\.com\/i\/api\/graphql\/[A-Za-z0-9_-]+\/(HomeTimeline|HomeLatestTimeline|TweetDetail)(?:\?|$)/.exec($request.url);
        const status = $response.status ?? $response.statusCode;
        if (!operation || !Number.isInteger(status) || status < 200 || status >= 300) return {};
        const body = $response.body;
        if (typeof body !== "string" || body.length > 1048576) return {};
        // Both supported ad markers contain "promoted". Escaped JSON keys and IDs
        // still take the full parser path.
        if (!body.includes("\\u") && (!body.includes("promoted") ||
            !/"(?:entryId"\s*:\s*"promoted(?:-|")|promotedMetadata"\s*:)/.test(body))) return {};
        const data = JSON.parse(body);
        if (!object(data) || data.errors?.length) return {};
        const detail = operation[1] === "TweetDetail";
        const instructions = detail
            ? data?.data?.threaded_conversation_with_injections_v2?.instructions
            : data?.data?.home?.home_timeline_urt?.instructions;
        if (!Array.isArray(instructions)) return {};

        let changed = false;
        for (const instruction of instructions) {
            if (!object(instruction)) return {};
            const entries = instruction.entries;
            if (entries === undefined) continue;
            if (!Array.isArray(entries)) return {};

            let kept = 0;
            for (const entry of entries) {
                if (!object(entry)) return {};
                if (promoted(entry, entry.content?.itemContent)) continue;
                if (detail && entry.content?.items !== undefined) {
                    const items = entry.content.items;
                    if (!Array.isArray(items)) return {};
                    let keptItems = 0;
                    for (const item of items) {
                        if (!object(item)) return {};
                        if (promoted(item, item.item?.itemContent ?? item.itemContent)) continue;
                        if (items[keptItems] !== item) items[keptItems] = item;
                        keptItems++;
                    }
                    if (keptItems !== items.length) {
                        if (!keptItems) continue;
                        items.length = keptItems;
                        changed = true;
                    }
                }
                if (entries[kept] !== entry) entries[kept] = entry;
                kept++;
            }
            if (kept !== entries.length) {
                entries.length = kept;
                changed = true;
            }
        }
        return changed ? { body: JSON.stringify(data) } : {};
    }

    let result = {};
    try {
        result = rewrite();
    } catch {
        // Leave malformed responses, including HTML challenges, unchanged.
    }
    $done(result);
})();
