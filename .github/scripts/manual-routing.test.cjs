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
