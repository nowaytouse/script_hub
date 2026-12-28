# FlClash RS and Surge modules

Use the dedicated links instead of the Surge links. The exported hostname list removes negative entries and overlapping patterns across modules. Some broad HTTPS rewrites may no longer apply.

Surge Helper uses %INSERT% for system, encrypted DNS, game and [sensitive service exclusions](../crates/processor/src/promax/safety.rs). Surge uses the [first matching hostname](https://manual.nssurge.com/profile/host-list.html). Check that the exact `-host:0` entries still precede wildcards after other modules insert or replace the list. PROMAX has its own exclusion list. FlClash RS exports filter overlapping hosts across modules. Check other subscriptions and manual wildcards separately. Routing to DIRECT or Gaming_Play does not disable HTTPS interception. [Concord hostname matching](https://github.com/concord-net/concord/blob/597a1daa411e65fbe7f4f1d2610ea8c276a20956/crates/mitm/src/hostlist.rs#L443-L471)

[English](FLCLASH_RS.md) · [简体中文](FLCLASH_RS.zh-CN.md)

## Helper DNS

Both modes put reviewed mainland service endpoints on AliDNS and international endpoints on standard Cloudflare ahead of broader feeds. These mappings apply to local lookups. A proxy receiving a hostname can resolve it elsewhere. Security rules and manual routing still apply.

Set `DNSMode` in Surge. In FlClash RS enable one Helper, either the original Unified link or [Vendor](../modules/flclash-rs/head_expanse/github/🌟%20AdBlock%20Helper%20%28Vendor%29.sgmodule).

- **Unified** uses AliDNS for the listed mainland domains.
- **Vendor** uses the public DNSPod endpoint for Tencent entries and AliDNS for other mainland entries. RS uses `#DIRECT` for both resolvers. This affects the DNS connection only.
- Surge no longer reads `DirectDoH`. Surge treats old `18bit` and unrecognized values as Unified. The old RS and Mihomo 18bit URLs serve the Unified policy. Switch to Unified and keep only one copy. The seven exact sign-in and installer exceptions remain on AliDNS. Existing private profiles and independent DNS settings remain under your control.

The optional read-only comparison checks public names against an external filter. Run `cargo run --locked --bin validate -- --dns-audit .` to opt in locally. The scheduled comparison requires the repository variable `HUB_DNS_AUDIT=true`. It does not edit rules or enable a resolver.

One Potterli20 feed runs per day. Append `--potter foreign` to compare a single feed without DNS probes. Choices: `pro`, `lite`, `youtube`, `allow`, `curated`, `domestic`, `foreign`. Pro and Lite each exceed 200 MB. Name overlap is a review signal, not a routing verdict. Verify the affected operation before granting an exception. AliDNS is a comparison, not ground truth.

Apple, Bilibili MCDN and `i0.hdslb.com`, `i1.hdslb.com`, `i2.hdslb.com` use AliDNS in both modes. Local system and bootstrap mappings take priority. RS uses [Concord DNS patterns](https://github.com/concord-net/concord/blob/597a1daa411e65fbe7f4f1d2610ea8c276a20956/crates/dns/src/trie.rs) for common names. `+.zone` includes the apex and descendants, `.zone` covers descendants alone. For complete feeds, merge one [Mihomo](../rulesets/AdBlockHelper/Mihomo) fragment instead. Keep exact policies ahead of broad GeoSite or rule sets. Shadowrocket and sing-box retain their frozen modes.

## Import

In Script Hub, open **Modules → Surge + FlClash RS** and use the **FlClash RS** button to copy a
`.sgmodule` link. In FlClash RS, import it under **MITM → Modules → Add**.
Review the effective and ignored entries and confirm that the rule sets
downloaded successfully. For HTTPS rewrites, follow the client's certificate
trust and script authorization flows.

For the **PROMAX-Studio** row, **FlClash RS · PROMAX** copies the independent
RS module. Bulk copy includes the same module when selected. Surge's web
console and switches do not transfer. For individual app filters, choose an
[offline RS export](../tools/studio-review/) instead. Enable one version at a
time and check its external rule sets. Replace old links containing
`/flclash-rs/studio/` with the link below.
[FlClash RS PROMAX](https://raw.githubusercontent.com/nowaytouse/script_hub/master/modules/flclash-rs/head_expanse/github/%F0%9F%9A%AB%20Universal%20Ad-Blocking%20Rules%20Dependency%20Component%20PROMAX%20%28Kali-style%29.sgmodule)

Use the [FlClash YAML template](TEMPLATES.md) for profile routing. To add the
complete 217heidai source to profile routing, load the Mihomo provider
from the [multi-client bundle](COMPATIBILITY.md#complete-217heidai-input).

[FlClash RS build](https://github.com/chen08209/FlClash/actions/runs/44287831009) · [Rule-set importer tests](https://github.com/chen08209/FlClash/blob/e06994ed6e15c6e80f8691cc4f933d34d8d60819/test/common/mitm_module_test.dart#L466-L525)
