// Script Hub · FlClash RS remote override. Generated; attach to a regular Hub YAML profile.
function main(config) {
  const routes = [
    ["🧭 Japan Sites","HubManualJapanSites",["🇯🇵 Japan","🇺🇸 United States","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Hong Kong","HubManualHongKong",["⛵ HK-MO-TW","🇺🇸 United States","🇯🇵 Japan","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Macao","HubManualMacao",["⛵ HK-MO-TW","🇺🇸 United States","🇯🇵 Japan","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Taiwan","HubManualTaiwan",["⛵ HK-MO-TW","🇺🇸 United States","🇯🇵 Japan","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 PC Game Delivery","HubManualPCGameDelivery",["DIRECT","🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Epic","HubManualEpic",["DIRECT","🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Epic Web","HubManualEpicWeb",["🇺🇸 United States","🧭 Epic","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Steam Delivery","HubManualSteamDelivery",["DIRECT","🧭 Steam","🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Console Delivery","HubManualConsoleDelivery",["DIRECT","🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Steam","HubManualSteam",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 PlayStation","HubManualPlayStation",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Nintendo","HubManualNintendo",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Apple","HubManualApple",["DIRECT","🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Microsoft","HubManualMicrosoft",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Amazon","HubManualAmazon",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 PayPal","HubManualPayPal",["DIRECT","🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Pinterest","HubManualPinterest",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Google","HubManualGoogle",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 YouTube","HubManualYouTube",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Bilibili","HubManualBilibili",["DIRECT","🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Netflix","HubManualNetflix",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Spotify","HubManualSpotify",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 OpenAI","HubManualOpenAI",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Anthropic","HubManualAnthropic",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Grok","HubManualGrok",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 X","HubManualX",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Perplexity","HubManualPerplexity",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Twitch","HubManualTwitch",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Disney","HubManualDisney",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Pixiv","HubManualPixiv",["🇯🇵 Japan","🇺🇸 United States","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Xbox","HubManualXbox",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Discord","HubManualDiscord",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Telegram","HubManualTelegram",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 WhatsApp","HubManualWhatsApp",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Proton","HubManualProton",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Reddit","HubManualReddit",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Misskey","HubManualMisskey",["🇯🇵 Japan","🇺🇸 United States","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Blizzard","HubManualBlizzard",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Riot","HubManualRiot",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 EA","HubManualEA",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Minecraft","HubManualMinecraft",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Ubisoft","HubManualUbisoft",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 GOG","HubManualGOG",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Wargaming","HubManualWargaming",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Hulu US","HubManualHuluUS",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 HBO Max","HubManualHBOMax",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 Prime Video","HubManualPrimeVideo",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]],
    ["🧭 GitHub","HubManualGitHub",["🇺🇸 United States","🇯🇵 Japan","⛵ HK-MO-TW","DIRECT","🇰🇷 South Korea","🇸🇬 Singapore","🇲🇾 Malaysia","🇮🇳 India","🇩🇪 Germany","🇫🇷 France","🇬🇧 United Kingdom","🇳🇱 Netherlands","🇱🇹 Lithuania"]]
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
  for (const [name, tag, choices] of routes) {
    const url = base + tag + ".list";
    const binding = "RULE-SET," + tag + "," + name;
    const source = providers[tag];
    if (source && (source.url !== url || source.behavior !== "classical" || source.format !== "text" || source.type !== "http"))
      throw Error("Conflicting rule provider: " + tag);
    if (existing.has(name) && (!source || !bound.has(binding) || existing.get(name).type !== "select"))
      throw Error("Conflicting policy group: " + name);
    if (!exits.has(choices[0])) throw Error("Missing default exit: " + choices[0]);
    generated.push({ ...existing.get(name), name, type: "select", proxies: choices.filter(exit => exits.has(exit)) });
    providers[tag] = source || { type: "http", behavior: "classical", format: "text", url, interval: 86400 };
    bindings.set(tag, binding);
  }

  const kept = rules.filter(rule => {
    const [kind, tag] = rule.split(",", 2);
    if (kind !== "RULE-SET" || !bindings.has(tag)) return true;
    if (bindings.get(tag) !== rule) throw Error("Conflicting route: " + tag);
    return false;
  });
  const before = tag => kept.findIndex(rule => {
    const [kind, target, policy] = rule.split(",", 3);
    return kind === "RULE-SET" && target === tag && policy === "DIRECT";
  });
  const at = before("Apple");
  if (!["Profile_Exceptions", "Microsoft_direct"].every(tag => before(tag) >= 0 && before(tag) < at) ||
      kept.slice(0, at).some(rule => /^(MATCH|FINAL),/.test(rule)))
    throw Error("Expected Hub sign-in exceptions before Apple");
  kept.splice(at, 0, ...bindings.values());
  return {
    ...config,
    "proxy-groups": groups.filter(group => !names.has(group.name)).concat(generated),
    "rule-providers": providers,
    rules: kept
  };
}
