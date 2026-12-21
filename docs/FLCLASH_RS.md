# FlClash RS and Surge modules

Use the dedicated links instead of the Surge links. The exported hostname list removes negative entries and overlapping patterns across modules. Some broad HTTPS rewrites may no longer apply.

Surge Helper uses %INSERT% for system, encrypted DNS and game exclusions. PROMAX has its own exclusion list. FlClash RS exports filter overlapping hosts across modules. Check other subscriptions and manual wildcards separately. Routing to DIRECT or Gaming_Play does not disable HTTPS interception. [Concord hostname matching](https://github.com/concord-net/concord/blob/597a1daa411e65fbe7f4f1d2610ea8c276a20956/crates/mitm/src/hostlist.rs#L443-L471)

[English](FLCLASH_RS.md) · [简体中文](FLCLASH_RS.zh-CN.md)

## Helper DNS

Set `DNSMode` in Surge. Enable **one** FlClash RS Helper: the original Unified link, [Vendor](../modules/flclash-rs/head_expanse/github/🌟%20AdBlock%20Helper%20%28Vendor%29.sgmodule) or [18bit](../modules/flclash-rs/head_expanse/github/🌟%20AdBlock%20Helper%20%2818bit%29.sgmodule).

- **Unified** uses `DirectDoH` (AdGuard by default) for listed domains. Enter a complete HTTPS URL to customize it.
- **Vendor** uses Alibaba, Tencent and 360 resolvers for their respective services and `DirectDoH` for other listed domains.
- **18bit** uses 18Bit with [exact AliDNS exceptions](../crates/processor/src/pipeline/firewall_sync.rs) for Weibo sign-in, Taobao Shanguo and Xiaomi (`BIT18_COMPAT_HOSTS`). Surge also enables them when Unified or Vendor uses `https://doh.18bit.cn/dns-query` as `DirectDoH`. In FlClash RS use the dedicated 18bit Helper.

The daily Update Rulesets summary reports potential conflicts for review. Run locally with `cargo run --locked --bin validate -- --dns-audit .`. The audit never edits the exceptions.

One Potterli20 feed runs per day. Append `--potter foreign` to compare a single feed without DNS probes. Choices: `pro`, `lite`, `youtube`, `allow`, `curated`, `domestic`, `foreign`. Pro and Lite each exceed 200 MB. Name overlap is a review signal, not a routing verdict. Verify the affected operation before granting an exception. AliDNS is a comparison, not ground truth.

Apple, Bilibili MCDN and three Bilibili image hosts (`i0.hdslb.com`, `i1.hdslb.com`, `i2.hdslb.com`) use AliDNS in all three modes. Bootstrap and local entries take priority. Blocked answers are not retried. RS expands common hosts only. For full feeds, merge one [Mihomo](../rulesets/AdBlockHelper/Mihomo) fragment instead and keep your default resolver. Shadowrocket and sing-box retain their two original modes.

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
