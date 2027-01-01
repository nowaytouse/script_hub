# Using configuration templates

[English](TEMPLATES.md) · [简体中文](TEMPLATES.zh-CN.md)

## Unlock the sample

Open the [desktop app](../crates/processor/README.md) and choose **Library → Templates**. Paste the public passphrase below and press Return. No account or private library is required.

<!-- public-template-rotation: 2026-12-31 -->

```text
f3f2aba8343093ba7e3daf07fb9925bdd678a9c009d53e936225ae1f9cfce0ac
```

Use **Show local CODE file** to reveal a revision-specific public code file matching the selected encrypted package. Open that file and enter its code manually. The bundled CODE and any previously retrieved matching CODE remain available offline. The current public revision is listed in the [release manifest](../crates/processor/assets/templates.release.json). If the GitHub guide still shows an earlier code after rotation, prefer the revision-matched local file; the app will not fill it automatically.

Starting with Hub 0.15.3, open the template page to fetch the latest encrypted public sample before manually entering its current code. If offline, use the bundled or previously verified copy and its corresponding code. Hub 0.15.2 and older can use the [previous public revision 3 guide](https://github.com/nowaytouse/script_hub/blob/7423e541123ae62c09abc7637a79afe9d96a5d7a/docs/TEMPLATES.md) until the new app is installed. The public code rotates monthly; prior public versions remain readable. A rotation with changed source contents requires a reviewed newer app rather than bypassing the existing content guard.

The bundled library stays encrypted on disk. Its public password is a manual gate, not confidentiality or bot protection. Do not reuse it for private libraries.

## Prepare a profile

Choose a client and fill in the subscriptions. **Add subscription** creates a named group with its own address and the routes of the group you select. In Surge, expand **Test URLs**, **MITM** or **MTProto** as needed. **Check details** summarizes the local checks without showing credentials. Hub never contacts the subscriptions or runs speed tests.

In Surge, **Use existing profile** or drop one local .conf file. **Edit original** changes only the fields you edit. **Use current template** carries over compatible subscriptions, test settings, MITM, MTProto and the local HTTP API. It uses the new routing and omits separate controllers and custom rules. If migration is ambiguous, keep the original. Hub checks the structure of newly pasted P12 data. It does not check certificate passwords, install certificates or change trust settings.

**Copy full configuration** and **Save new file** use the same result, including the API password and any private settings. Clipboard history and synced folders may expose them. On macOS, **Replace original** requires confirmation and checks the file for changes. **Restore original** is available in the same session. A private plaintext recovery file is kept in the app’s ProfileRecovery folder. Hub does not reload Surge.

For Surge or Shadowrocket, refresh the BiliBili + YouTube bundle if installed. For the latest Surge module and its scripts, choose **Copy GitHub link**. Legacy CDN links can serve older revisions or return HTTP 403 at the package size limit. Its HKG, MAC and TWN policies must match `⛵ HK-MO-TW` exactly, including the emoji. If you renamed the group, set all three to your own group name.

## Surge HTTP API

A new profile uses a random 64-character password by default. You may enter 1–64 ASCII letters, digits or characters from `!$%&*+-.^_~?=`. This is a Hub limit. Use a long unique password. A short password gets a warning. Repeated copies use the same password until you change it or clear the session.

[Surge HTTP API](https://manual.nssurge.com/tools/http-api.html) grants full control. A new listener is limited to `127.0.0.1:6171` with authentication. HTTPS is on by default. The client must trust the Surge MITM CA to verify the API certificate. New profiles leave the dashboard, MCP and other controllers off. Migrating a compatible local API to the new template keeps its explicit MCP setting while the API is enabled. Existing TLS is retained when editing a compatible original. A password change only takes effect when you load the new configuration in Surge. Update clients at that time.

## Manual routing

Choose an exit under **🧭 Games / Services**. The first option is the default. Epic and Steam separate delivery from web traffic. Apple, Microsoft and GitHub have independent selectors. Regions and streaming services follow the automatic rules.

The linked Surge and FlClash routes also include **🧭 Bilibili**, with just DIRECT (default) and the existing HK-MO-TW group. The BiliBili + YouTube enhancement module remains separate.

Keep the original region group names. The three `#!include` lines load [one linked file](../rulesets/Surge/ManualRouting.dconf), not a standalone profile. Allow the first download. Surge checks for updates while open, at most once per day automatically. Remove all three lines and the empty `[Ruleset *]` header to detach.

**FlClash (regular edition, Windows 0.9.7):** import the Hub YAML as a regular file profile. In Hub, open **Library → Rule sets → FlClash / FlClash RS · Manual Routing** and copy the [ManualRouting.js URL](https://raw.githubusercontent.com/nowaytouse/script_hub/master/rulesets/FlClash/ManualRouting.js). In FlClash, open the profile menu → Extension → Go to profile scripts → Import by URL. Bind the imported extension script to the profile, enable automatic resource updates and manually refresh it once. The native Concord core executed the bound script against an isolated synthetic profile. The [v0.9.7 upstream CI](https://github.com/concord-net/FlClash/actions/runs/50665864389) also passed the mocked timed-resource-refresh test; live UI import/binding and real long-duration refresh were not tested.

**FlClash RS:** import the Hub YAML as a regular file profile. Add [Manual Routing.js](https://raw.githubusercontent.com/nowaytouse/script_hub/master/rulesets/FlClash/ManualRouting.js) by URL under override scripts, bind it to that profile and enable resource auto-update. Update the script once and look for **🧭 Steam Delivery** without **🧭 Riot**. The Custom profile type skips scripts. Both editions require the original region group names and sign-in rules. Each regular profile has one script slot; use only the first-party Hub URL or another source you trust, as the script receives the configuration. Unbind to return to the local groups.

**Shadowrocket and sing-box:** export once for the final seven-selector snapshot. No B file is required. Routing and client-specific artifacts remain frozen. Revision 3 changes only DNS defaults in those snapshots. Shared lists still update.

## Make it yours

The FlClash entry is `FlClash-Surge.yaml`, generated from the unlocked bundled Surge source. It keeps source group/rule order, compatible members, subscription slots, probe settings and encrypted DNS. The public template contains no real nodes or subscription URLs and adds no extra advertising rule providers. Surge `smart` is approximated by `url-test` with provider health checks; unsupported settings are noted in the projection. Custom/private libraries are not silently replaced.

After unlocking, choose Surge, Shadowrocket, FlClash or sing-box. FlClash is generated locally from the verified Surge template. Shadowrocket and sing-box are separate snapshots in the same encrypted package. Explicit Japan rules run before the broader US fallback. GitHub belongs to `Microsoft_proxy`; for exported profiles still using retired ruleset links, export a fresh copy. Existing files are not rewritten.

All four public templates use non-filtering DNS by default. [Surge races encrypted resolvers](https://manual.nssurge.com/dns/encrypted-dns.html), so there is a single service for each lookup. Mainland direct traffic and proxy nodes use AliDNS over a direct connection. A proxy receiving the destination hostname can resolve it at the exit. Native Hub blocking rules, including AdGuard-derived domain data, remain active when enabled.

Surge uses AliDNS for local resolution. Only the direct PayPal API keeps a Cloudflare [Host mapping](https://manual.nssurge.com/dns/local-dns-mapping.html). Local DoH connects directly. A local mapping cannot choose an exit node’s resolver. FlClash uses an encrypted dual-stack AliDNS bootstrap, respects domain policies for direct lookups and uses standard Cloudflare for other local lookups. Windows exports preserve explicit policy order and no longer add `geosite:cn` ahead of [Helper](FLCLASH_RS.md). These DNS choices do not select a routing group.

The full editor for private libraries is under **Settings → Manage encrypted libraries**. In the editor, use ⌘F or Ctrl+F to find text. Enter `:42` to jump to line 42. **Name & format** shows the template details.

Re-export from the updated public sample to replace old defaults. An existing file, private library or independent DNS module keeps its own settings. Check for a previously generated `geosite:cn` override and remove it only if unintended. A resolver hostname in a bootstrap or TLS exclusion does not activate it. Frozen Shadowrocket and sing-box samples retain their previous resolver choices.

Surge and Shadowrocket use [Microsoft NCSI](https://learn.microsoft.com/en-us/troubleshoot/windows-server/networking/troubleshoot-ncsi-guidance) (HTTP 200) for direct checks and the [GrapheneOS HTTPS endpoint](https://grapheneos.org/faq#default-connections) (204) for proxy and group checks. The direct probe uses plaintext HTTP; either service can see the source address of its probe.

Surge uses `example.com@1.1.1.1` for UDP relay checks, independently of its DNS and HTTPS probe settings. The regional rule groups are inline in Surge and expanded for the other clients. Shadowrocket expands Surge's documented LAN entries, including `.local` and special-use ranges, and honors an enclosing `no-resolve` flag. Surge-specific SYSTEM, MTProto matching, extended matching and FINAL DNS-failure options are not translated into Shadowrocket rules.

Re-export the profile to use the [Country and ASN databases](../rulesets/GeoData/README.md). Surge updates the Country MMDB; its ASN database is bundled with the app. FlClash (Mihomo) checks both MMDBs and the [project-maintained GeoSite domain database](../rulesets/GeoData/GEOSITE.md) weekly. In Shadowrocket, paste the two URLs from the template comments into **Settings → GeoLite2 Database → Country / ASN** and update. sing-box uses the corresponding country SRS at the same fallback positions.

In FlClash **Resources → Geo → GEOSITE**, edit the URL, paste the [direct download link](https://github.com/nowaytouse/script_hub/releases/download/geosite/geosite.dat), save, and update that entry. The resource row shows the local file size and modification time. All three Geo URLs are also in the [profile fragment](../rulesets/GeoData/flclash-geo.yaml); do not import it as a complete subscription.

Surge enables hybrid networking on iOS (cellular data may be used) and always enables IPv6 on the virtual interface. On IPv4-only networks, switch the latter to `auto` if an app cannot connect. Manual Mac throughput tests use Cloudflare: two connections per direction, eight seconds, and a 25 MB upload limit. These are not the automatic latency probes.

FlClash inherits the Surge source's declared routing rules. Select **FlClash RS** for exclusion-safe module links. Re-export with Windows DNS enabled to add port 443 and 853 fallbacks for reviewed AliDNS, DNSPod and 360 resolver addresses before MATCH or FINAL. Earlier policies keep priority. In the private Surge editor, Changes shows counts per known section and groups unknown headers under Other. For private Surge drafts, MITM and MTProto jump to the relevant section or insert a commented example. Never publish certificates or proxy secrets. See the [module guide](FLCLASH_RS.md). The template does not activate MITM or grant script permissions. sing-box retains its existing native AdBlock providers and does not execute these modules. Script Hub checks its own ruleset references against the bundled catalog, not third-party availability.

Regional groups match flags, Chinese and English names, region and airport codes, including HK01 and TPE-2. Surge Mac enables [VIF Lockdown](https://manual.nssurge.com/features/enhanced-mode.html). With Enhanced Mode active, loss of the virtual interface can block network access. Set `vif-lockdown = false` if this is not desired.

## Updating official templates

Revision 3 requires Hub 0.15.1 or later. Older versions keep their previous copy because the DNS defaults are pinned. Upgrade Hub once, unlock the public sample and export again.

**Check updates** reads only the official GitHub manifest and encrypted bundle over HTTPS. Hub checks the revision, size, digest, decryption and allowed rule changes. The digest is not a publisher signature. Failed updates leave the prior validated copy in place. The app includes an offline fallback. Template updates never rewrite your saved profiles or private libraries.

**Settings → Template auto-lock** defaults to 15 idle minutes or 5 consecutive minutes in the background, whichever comes first. Switching windows does not immediately lock the library. Locking discards unsaved changes. If you turn off auto-lock, lock manually before leaving.

Add a Shadowrocket subscription separately. For FlClash/Mihomo, fill the provider slots with Clash-compatible URLs and import the exported `.yaml` as a local profile. For sing-box 1.14 or later, export `.json`; run a local SOCKS proxy at `127.0.0.1:1080` or replace the `script-hub-proxy` outbound with your own while keeping its tag. The sing-box template does not accept a subscription URL.

FlClash YAML contains plaintext subscription URLs. Keep it private. To store private templates, use a separate encrypted library under Settings.

Install optional modules listed in the comments separately. Keep plaintext exports and subscription URLs out of Git.

For maintenance, change domain membership in `rulesets/Sources`, not in the sample. Change routing order once in the encrypted public Surge sample and run `cargo test --locked -p rust_processor --features gui --lib vault::`. Do not provision the public sample from a personal profile or use the public password for a private backup.
