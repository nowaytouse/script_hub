# FlClash RS and Surge modules

Use the dedicated links instead of the Surge links. The exported hostname list removes negative entries and overlapping patterns across modules. Some broad HTTPS rewrites may no longer apply.

Surge Helper uses %INSERT% for system, encrypted DNS and game exclusions. PROMAX has its own exclusion list. FlClash RS exports filter overlapping hosts across modules. Check other subscriptions and manual wildcards separately. Routing to DIRECT or Gaming_Play does not disable HTTPS interception. [Concord hostname matching](https://github.com/concord-net/concord/blob/597a1daa411e65fbe7f4f1d2610ea8c276a20956/crates/mitm/src/hostlist.rs#L443-L471)

[English](FLCLASH_RS.md) · [简体中文](FLCLASH_RS.zh-CN.md)

## Helper DNS

**Unified** defaults to 18Bit. **Vendor** sends Alibaba, Tencent and 360 to their own resolvers. Apple stays on AliDNS. Resolver bootstrap and local exceptions take priority.

- Surge: set `DNSMode` in Helper. Paste a complete HTTPS URL into `DirectDoH` to change the default.
- FlClash RS and Shadowrocket: activate **one** Helper only. The existing link is Unified. For Vendor, use the [RS](../modules/flclash-rs/head_expanse/github/🌟%20AdBlock%20Helper%20%28Vendor%29.sgmodule) or [Shadowrocket](../modules/shadowrocket/head_expanse/github/🌟%20AdBlock%20Helper%20%28Vendor%29.module) file. RS accepts `DirectDoH`; Shadowrocket uses 18Bit. Literal hosts cover Apple, the three vendors and selected common services, not the entire mainland feed.
- Full DNS feeds: merge one [Mihomo](../rulesets/AdBlockHelper/Mihomo) or [sing-box](../rulesets/AdBlockHelper/SingBox) Unified/Vendor fragment into your profile. Append the providers and servers, keep your default resolver, and place the DNS rules before any catch-all. Do not replace the whole profile.

## Import

In Script Hub, open **Modules → Surge + FlClash RS** and use the **FlClash RS** button to copy a
`.sgmodule` link. In FlClash RS, import it under **MITM → Modules → Add**.
Review the effective and ignored entries and confirm that the rule sets
downloaded successfully. For HTTPS rewrites, follow the client's certificate
trust and script authorization flows.

The FlClash RS PROMAX module is under 1 MB and loads its AdBlock rule sets
separately. Replace any previous PROMAX entry with the FlClash RS link and keep
one active PROMAX module. Use **Update** in FlClash RS to refresh it.
[FlClash RS PROMAX](https://raw.githubusercontent.com/nowaytouse/script_hub/master/modules/flclash-rs/head_expanse/github/%F0%9F%9A%AB%20Universal%20Ad-Blocking%20Rules%20Dependency%20Component%20PROMAX%20%28Kali-style%29.sgmodule)

Use the [FlClash YAML template](TEMPLATES.md) for profile routing. To add the
complete 217heidai source to profile routing, load the Mihomo provider
from the [multi-client bundle](COMPATIBILITY.md#complete-217heidai-input).

[FlClash RS build](https://github.com/chen08209/FlClash/actions/runs/44287831009) · [Rule-set importer tests](https://github.com/chen08209/FlClash/blob/e06994ed6e15c6e80f8691cc4f933d34d8d60819/test/common/mitm_module_test.dart#L466-L525)
