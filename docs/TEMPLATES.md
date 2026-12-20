# Using configuration templates

[English](TEMPLATES.md) · [简体中文](TEMPLATES.zh-CN.md)

## Unlock the sample

Open the [desktop app](../crates/processor/README.md) and go to **Library → Templates → Open library**. **Current bundled templates** is selected by default. Paste the full line below into **Password**, then click **Unlock**. No account, token, or subscription is needed to view the sample.

```text
tTUa!Acdb7!vhUpSUD1Rl9g*^bm@S#Xahrj1TK72KrA!TMty$lhh6zl1aIbOvAODzM#N2SxzG53iEgVRu571DNGU9rLWijO!0jZCDGPDQmLu%cmnC&QT9vOfqZ75V7*m
```

The bundled library stays encrypted on disk. Its public password is a manual gate, not confidentiality or bot protection. Do not reuse it for private libraries.

## Updating an existing profile

Unlock the current built-in library and export a new copy. Compare it with your saved profile before switching. Updating the app does not rewrite your files.

For Surge or Shadowrocket, refresh the BiliBili + YouTube bundle if installed. Its HKG, MAC and TWN policies must match `⛵ HK-MO-TW` exactly, including the emoji. If you renamed the group, set all three to your own group name.

## Manual routing

Choose an exit under **🧭 Games / Services**. The first option is the default. Epic and Steam separate delivery from web traffic. Apple, Microsoft and GitHub have independent selectors. Regions and streaming services follow the automatic rules.

Keep the original region group names. The three `#!include` lines load [one linked file](../rulesets/Surge/ManualRouting.dconf), not a standalone profile. Allow the first download. Surge checks for updates while open, at most once per day automatically. Remove all three lines and the empty `[Ruleset *]` header to detach.

**FlClash RS:** import the Hub YAML as a regular file profile. Add [Manual Routing.js](https://raw.githubusercontent.com/nowaytouse/script_hub/master/rulesets/FlClash/ManualRouting.js) by URL under override scripts, bind it to that profile and enable resource auto-update. Update the script once and look for **🧭 Steam Delivery** without **🧭 Riot**. Keep the region names and sign-in rules. The Custom profile type skips scripts. Each profile has one script slot; only bind a trusted URL, as the script receives the configuration. Unbind to return to the local groups.

**Shadowrocket and sing-box:** export once for the final seven-selector snapshot. No B file is required. Templates and client-specific artifacts are frozen; shared lists still update.

## Make it yours

The FlClash entry is `FlClash-Surge.yaml`, generated from the unlocked bundled Surge source. It keeps source group/rule order, compatible members, subscription slots, probe settings and encrypted DNS. The public template contains no real nodes or subscription URLs and adds no extra advertising rule providers. Surge `smart` is approximated by `url-test` with provider health checks; unsupported settings are noted in the projection. Custom/private libraries are not silently replaced.

After unlocking, choose Surge, Shadowrocket, FlClash or sing-box. The companion rule orders are generated from the same bundled Surge baseline, using only the rule formats each client supports. Explicit Japan rules run before the broader US fallback. GitHub belongs to `Microsoft_proxy`; for exported profiles still using retired ruleset links, export a fresh copy. Existing files are not rewritten.

All four profiles include AliDNS, [18Bit](https://www.18bit.cn/help-docs/help-docs-chrome.html), Cloudflare and AdGuard DNS over HTTPS. Dual-stack AliDNS resolves `doh.18bit.cn`; TLS still uses 18Bit’s hostname. No module is required for this lookup.

In the editor, use ⌘F or Ctrl+F to find text. Enter `:42` to jump to line 42. **Name & format** shows the template details.

The standard AdGuard endpoint filters ads and trackers. Hybrid post-quantum TLS also requires support in the connecting client. [AdGuard DNS transport details](https://adguard-dns.io/en/blog/adguard-dns-v2-19.html). sing-box handles DNS sent to port 53 through the local proxy in the listed order, trying the next resolver on failure. Its direct outbound resolves destination names using AliDNS.

Surge and Shadowrocket use [Microsoft NCSI](https://learn.microsoft.com/en-us/troubleshoot/windows-server/networking/troubleshoot-ncsi-guidance) (HTTP 200) for direct checks and the [GrapheneOS HTTPS endpoint](https://grapheneos.org/faq#default-connections) (204) for proxy and group checks. The direct probe uses plaintext HTTP; either service can see the source address of its probe.

Surge uses `example.com@1.1.1.1` for UDP relay checks, independently of its DNS and HTTPS probe settings. The regional rule groups are inline in Surge and expanded for the other clients. Shadowrocket expands Surge's documented LAN entries, including `.local` and special-use ranges, and honors an enclosing `no-resolve` flag. Surge-specific SYSTEM, MTProto matching, extended matching and FINAL DNS-failure options are not translated into Shadowrocket rules.

Re-export the profile to use the [Country and ASN databases](../rulesets/GeoData/README.md). Surge updates the Country MMDB; its ASN database is bundled with the app. FlClash (Mihomo) checks both MMDBs and the [project-maintained GeoSite domain database](../rulesets/GeoData/GEOSITE.md) weekly. In Shadowrocket, paste the two URLs from the template comments into **Settings → GeoLite2 Database → Country / ASN** and update. sing-box uses the corresponding country SRS at the same fallback positions.

In FlClash **Resources → Geo → GEOSITE**, edit the URL, paste the [direct download link](https://github.com/nowaytouse/script_hub/releases/download/geosite/geosite.dat), save, and update that entry. The resource row shows the local file size and modification time. All three Geo URLs are also in the [profile fragment](../rulesets/GeoData/flclash-geo.yaml); do not import it as a complete subscription.

Surge enables hybrid networking on iOS (cellular data may be used) and always enables IPv6 on the virtual interface. On IPv4-only networks, switch the latter to `auto` if an app cannot connect. Manual Mac throughput tests use Cloudflare: two connections per direction, eight seconds, and a 25 MB upload limit. These are not the automatic latency probes.

FlClash inherits the Surge source's declared routing rules. Select **FlClash RS** for exclusion-safe module links. Re-export with Windows DNS enabled to add port 443 and 853 fallbacks for reviewed AliDNS, DNSPod and 360 resolver addresses before MATCH or FINAL. Earlier policies keep priority. In the private Surge editor, Changes shows counts per known section and groups unknown headers under Other. For private Surge drafts, MITM and MTProto jump to the relevant section or insert a commented example. Never publish certificates or proxy secrets. See the [module guide](FLCLASH_RS.md). The template does not activate MITM or grant script permissions. sing-box retains its existing native AdBlock providers and does not execute these modules. Script Hub checks its own ruleset references against the bundled catalog, not third-party availability.

Regional groups match flags, Chinese and English names, region and airport codes, including HK01 and TPE-2. Surge Mac enables [VIF Lockdown](https://manual.nssurge.com/features/enhanced-mode.html). With Enhanced Mode active, loss of the virtual interface can block network access. Set `vif-lockdown = false` if this is not desired.

1. Select a template for your client and enable **Show full template** to read its original text.
2. Acknowledge the plaintext warning and use **Copy template text** to keep placeholders without filling any subscriptions. In the editor, **Copy current draft** includes unapplied changes. To keep edits in the app, choose **Apply changes**, then **Save encrypted library** with a project available. This writes a local copy, not the public sample.
3. Fill any subscription fields needed by the client, acknowledge the plaintext warning, then choose **Copy configuration** or **Export configuration** to a path outside the repository. Import the result as a new profile and keep your existing profile until the new one works.

**Settings → Template auto-lock** defaults to 15 idle minutes or 5 consecutive minutes in the background, whichever comes first. Switching windows does not immediately lock the library. Locking discards unsaved changes. If you turn off auto-lock, lock manually before leaving.

Subscription URLs are inserted only when copying or exporting, and Script Hub does not fetch them. Add a Shadowrocket subscription separately. For FlClash/Mihomo, fill the provider slots with Clash-compatible URLs and import the exported `.yaml` as a local profile. For sing-box 1.14 or later, export `.json`; run a local SOCKS proxy at `127.0.0.1:1080` or replace the `script-hub-proxy` outbound with your own while keeping its tag. The sing-box template does not accept a subscription URL.

The FlClash YAML produced by **Copy configuration** or **Export configuration** is unencrypted so the client can import it. It includes any subscription URLs you entered. The password field is masked in Script Hub, and the template library stays encrypted on disk. Use **Save encrypted library** to keep template edits in an encrypted local library.

Install optional modules listed in the comments separately. Keep plaintext exports and subscription URLs out of Git.

For maintenance, change domain membership in `rulesets/Sources`, not in the sample. Change routing order once in the encrypted public Surge sample and run `cargo test --locked -p rust_processor --features gui --lib vault::`. Do not provision the public sample from a personal profile or use the public password for a private backup.
