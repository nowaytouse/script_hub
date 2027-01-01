// Script Hub · FlClash RS remote override. Generated; attach to a regular Hub YAML profile.
function main(config) {
  const routes = [
    ["🧭 Epic","HubManualEpic",["DIRECT","🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Epic Web","HubManualEpicWeb",["🇺🇸 United States","🧭 Epic","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Steam Delivery","HubManualSteamDelivery",["DIRECT","🧭 Steam","🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Steam","HubManualSteam",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Apple","HubManualApple",["DIRECT","🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Microsoft","HubManualMicrosoft",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 GitHub","HubManualGitHub",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Bilibili","HubManualBilibili",["DIRECT","⛵ HK-MO-TW"]]
  ];
  const base = "https://raw.githubusercontent.com/nowaytouse/script_hub/master/rulesets/Manual/";
  const groups = config["proxy-groups"];
  const providers = { ...config["rule-providers"] };
  const rules = config.rules;
  if (!Array.isArray(groups) || !Array.isArray(rules)) throw Error("Expected a Hub YAML profile");

  const names = new Set(routes.map(([name]) => name));
  const existing = new Map(groups.map(group => [group.name, group]));
  const bound = new Set(rules);
  if (groups.length !== existing.size || (config.proxies || []).some(proxy => names.has(proxy.name)))
    throw Error("Duplicate group or node name in Hub profile");
  const exits = new Set([...existing.keys(), ...names, "DIRECT"]);
  const bindings = new Map();
  const generated = [];
  // An older local export may still carry removed selectors. Only retire a
  // complete Hub-owned triple, never a lookalike group or another provider.
  const retired = new Set();
  for (const group of groups) {
    if (group.type !== "select" || !group.name.startsWith("🧭 ") || names.has(group.name)) continue;
    const tag = "HubManual" + group.name.slice(3).replace(/ /g, "");
    const source = providers[tag];
    if (!source || source.url !== base + tag + ".list" || source.type !== "http" ||
        source.behavior !== "classical" || source.format !== "text") continue;
    const binding = "RULE-SET," + tag + "," + group.name;
    if (!bound.has(binding)) continue;
    retired.add(group.name);
    bindings.set(tag, binding);
    delete providers[tag];
  }
  for (const [name, tag, choices] of routes) {
    const url = base + tag + ".list";
    const binding = "RULE-SET," + tag + "," + name;
    const source = providers[tag];
    if (source && (source.url !== url || source.behavior !== "classical" || source.format !== "text" || source.type !== "http"))
      throw Error("Conflicting rule provider: " + tag);
    if (existing.has(name) && (!source || !bound.has(binding) || existing.get(name).type !== "select"))
      throw Error("Conflicting policy group: " + name);
    if (!exits.has(choices[0])) throw Error("Missing default exit: " + choices[0]);
    if (name === "🧭 Bilibili" && !exits.has(choices[1]))
      throw Error("Missing Bilibili exit: " + choices[1]);
    generated.push({ ...existing.get(name), name, type: "select", proxies: choices.filter(exit => exits.has(exit)) });
    providers[tag] = source || { type: "http", behavior: "classical", format: "text", url, interval: 86400 };
    bindings.set(tag, binding);
  }

  const retained = groups.filter(group => !names.has(group.name) && !retired.has(group.name));
  if (retained.some(group => (group.proxies || []).some(exit => retired.has(exit))))
    throw Error("Local group still references a retired Hub selector");
  // Mihomo trims comma-separated fields and folds the rule type only.
  // Keep original text and require an exact binding before retiring any rule.
  const fields = rule => {
    const [kind, tag, policy] = rule.split(",", 3);
    return [kind.trim().toUpperCase(), tag && tag.trim(), policy && policy.trim()];
  };
  const kept = rules.filter(rule => {
    const [kind, tag] = fields(rule);
    if (kind !== "RULE-SET" || !bindings.has(tag)) {
      if (rule.split(",").some(part => retired.has(part.trim())))
        throw Error("Local rule still references a retired Hub selector");
      return true;
    }
    if (bindings.get(tag) !== rule) throw Error("Conflicting route: " + tag);
    return false;
  });
  const anchors = new Map();
  for (const [index, rule] of kept.entries()) {
    const [kind, tag, policy] = fields(rule);
    if (kind === "MATCH" || kind === "FINAL") break;
    if (kind !== "RULE-SET" || !["Profile_Exceptions", "Microsoft_direct", "Apple"].includes(tag)) continue;
    if (policy !== "DIRECT") throw Error("Conflicting Hub routing anchor: " + tag);
    anchors.set(tag, index);
    if (tag === "Apple") break;
  }
  const at = anchors.get("Apple");
  if (at === undefined || !anchors.has("Profile_Exceptions") || !anchors.has("Microsoft_direct"))
    throw Error("Expected Hub sign-in exceptions before Apple");
  kept.splice(at, 0, ...routes.map(([, tag]) => bindings.get(tag)));
  return {
    ...config,
    "proxy-groups": retained.concat(generated),
    "rule-providers": providers,
    rules: kept
  };
}
