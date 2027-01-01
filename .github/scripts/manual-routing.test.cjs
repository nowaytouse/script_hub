const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");

const read = path => fs.readFileSync("rulesets/" + path, "utf8");
const surge = read("Surge/ManualRouting.dconf");
const script = new vm.Script(read("FlClash/ManualRouting.js") + "\nJSON.stringify(main(JSON.parse(input)))");
const apply = a => JSON.parse(script.runInNewContext({ input: JSON.stringify(a) }, {
  timeout: 1500, contextCodeGeneration: { strings: false, wasm: false },
}));
const exits = ["🇺🇸 United States", "🇯🇵 Japan", "⛵ HK-MO-TW", "🇰🇷 South Korea"];
function profile() {
  return {
    "proxy-groups": exits.map(name => ({ name, type: "select", proxies: ["fixture"] })),
    proxies: [{ name: "fixture", type: "http", server: "example.invalid", port: 443 }],
    "proxy-providers": { mine: { url: "https://example.invalid/sub" } },
    dns: { enable: true },
    rules: ["DOMAIN,blocked.invalid,REJECT", "RULE-SET,Profile_Exceptions,DIRECT",
      "RULE-SET,Microsoft_direct,DIRECT,no-resolve", "RULE-SET,Apple,DIRECT", "MATCH,REJECT"],
  };
}

test("B mirrors Surge choices and domains; applying twice keeps A private and stable", () => {
  const a = profile();
  const b = apply(a);
  assert.deepEqual(apply(b), b);
  for (const key of ["proxies", "proxy-providers", "dns"]) assert.deepEqual(b[key], a[key]);
  assert.deepEqual(b.rules.slice(0, 3), a.rules.slice(0, 3));
  assert.deepEqual(b.rules.slice(-2), a.rules.slice(-2));
  const manual = b["proxy-groups"].slice(exits.length);
  const labels = new Set(["DIRECT", ...b["proxy-groups"].map(g => g.name)]);
  const rows = [...surge.matchAll(/^(🧭 .+?) = select, (.+?), category=/gm)];
  assert.equal(manual.length, rows.length);
  assert.equal(b.rules.length, a.rules.length + rows.length);
  assert.equal(Object.keys(b["rule-providers"]).length, rows.length);
  for (const [i, [, name, options]] of rows.entries()) {
    const tag = "HubManual" + name.slice(3).replaceAll(" ", "");
    const file = "Manual/" + tag + ".list";
    assert.equal(b["rule-providers"][tag].url, "https://raw.githubusercontent.com/nowaytouse/script_hub/master/rulesets/" + file);
    assert.equal(b.rules[i + 3], "RULE-SET," + tag + "," + name);
    assert.deepEqual(manual[i], { name, type: "select", proxies: options.split(", ").filter(v => labels.has(v)) });
    const domains = surge.split("[Ruleset Hub Route " + name.slice(3) + "]\n")[1].split("\n\n")[0];
    assert.equal(read(file).trim(), domains);
  }
});

test("upgrading an old A retires only complete Hub triples, not private groups", () => {
  const a = apply(profile());
  const tag = "HubManualHuluUS";
  const name = "🧭 Hulu US";
  a["proxy-groups"].push({ name, type: "select", proxies: exits });
  const local = { name: "🧭 Riot", type: "select", proxies: ["fixture"] };
  a["proxy-groups"].push(local);
  a["rule-providers"][tag] = { ...a["rule-providers"].HubManualSteam,
    url: a["rule-providers"].HubManualSteam.url.replace("Steam.list", "HuluUS.list") };
  a.rules.splice(3, 0, "RULE-SET," + tag + "," + name);
  const b = apply(a);
  assert.deepEqual(apply(b), b);
  assert.equal(b["proxy-groups"].some(g => g.name === name), false);
  assert.deepEqual(b["proxy-groups"].find(g => g.name === local.name), local);
  assert.equal(b["rule-providers"][tag], undefined);
  assert.ok(!b.rules.some(r => r.includes(tag)));
  local.proxies.push(name);
  assert.throws(() => apply(a), /retired/);
  local.proxies.pop();
  a.rules.unshift("DOMAIN,custom.invalid," + name);
  assert.throws(() => apply(a), /retired/);
});

test("incompatible profiles fail without replacing exits or nodes", () => {
  for (const breakProfile of [
    a => a["proxy-groups"].shift(),
    a => a.rules.splice(2, 1),
    a => a.rules.unshift("MATCH,DIRECT"),
    a => a["proxy-groups"].push({name:"🧭 Apple", type:"select", proxies:["fixture"]}),
    a => a.proxies.push({name:"🧭 Apple"}),
    a => a["rule-providers"] = { HubManualApple: { url:"https://example.invalid/local" } },
    a => a.rules.unshift("RULE-SET,HubManualApple,DIRECT"),
  ]) {
    const a = profile();
    breakProfile(a);
    assert.throws(() => apply(a), /exit|Hub|Conflicting|Duplicate/);
  }
});

test("Mihomo rule spelling cannot hide an earlier terminal or conflicting selector", () => {
  for (const rule of [
    "match,REJECT", " MATCH , REJECT", "Final ,DIRECT",
    "rule-set, HubManualApple,DIRECT", "RULE-SET,HubManualApple ,REJECT",
    "rule-set, Apple, REJECT", "RULE-SET, Microsoft_direct, REJECT",
  ]) {
    const a = profile();
    a.rules.unshift(rule);
    assert.throws(() => apply(a), /Hub|Conflicting/, rule);
  }
});

test("accept padded anchors without rewriting local rules or policy names", () => {
  const a = profile();
  a.rules[1] = "rule-set, Profile_Exceptions, DIRECT";
  a.rules[2] = " RULE-SET , Microsoft_direct, DIRECT, no-resolve";
  a.rules[3] = "RULE-SET, Apple ,DIRECT";
  const b = apply(a);
  assert.deepEqual(b.rules.slice(0, 3), a.rules.slice(0, 3));
  assert.deepEqual(b.rules.slice(-2), a.rules.slice(-2));
  assert.equal(b.rules.filter(r => r.startsWith("RULE-SET,HubManual")).length, 8);
  assert.deepEqual(apply(b), b);
  a.rules[3] = "RULE-SET,apple,DIRECT";
  assert.throws(() => apply(a), /Hub/);
});

test("Bilibili has only DIRECT and the existing HK-MO-TW selector", () => {
  const a = profile();
  a.rules.unshift("DOMAIN,cm.ad.bilibili.com,REJECT");
  const b = apply(a);
  assert.equal(b.rules[0], a.rules[0]);
  assert.deepEqual(b["proxy-groups"].find(g => g.name === "🧭 Bilibili"),
    { name: "🧭 Bilibili", type: "select", proxies: ["DIRECT", "⛵ HK-MO-TW"] });
  assert.equal(b.rules.filter(r => r === "RULE-SET,HubManualBilibili,🧭 Bilibili").length, 1);
  a["proxy-groups"] = a["proxy-groups"].filter(g => g.name !== "⛵ HK-MO-TW");
  assert.throws(() => apply(a), /Missing Bilibili exit/);
  assert.deepEqual(apply(b), b);
});
