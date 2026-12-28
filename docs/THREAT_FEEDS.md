# Threat feeds and Surge notifications

[English](THREAT_FEEDS.md) · [简体中文](THREAT_FEEDS.zh-CN.md)

Threat rules block quietly by default. A match means that a destination was listed, not that a device is infected. The feeds have different scopes:

| Source | What Script Hub uses |
| --- | --- |
| [Spamhaus DROP](https://www.spamhaus.org/blocklists/do-not-route-or-peer/) | [Dedicated IPv4 and IPv6 destination prefixes](../rulesets/ThreatIntel/Spamhaus_DROP_ip.list). This is not the Spamhaus email blocklist or ASN-DROP. Check the dates in the file when investigating a match. |
| HaGeZi TIF Medium | Domain threats in the [published PROMAX shards](../rulesets/AdBlock/README.md). The separate Multi ULTIMATE shards also contain ads and trackers; don't use them for threat-only notifications. |
| DurableNapkin / HaGeZi TIF Full / Phishing Database | A verified scam snapshot can name individual tenants on supported platforms. The two browser feeds require a brand and a lure at the registered domain. Only exact hosts override keyword matches; specific protections win. Each refresh rechecks current evidence. |
| [Feodo Tracker](https://feodotracker.abuse.ch/blocklist/) | Not included directly: its short-lived controller IPs need a faster refresh than this subscription provides. The 30-day and historical lists risk blocking reassigned IPs. |
| [URLhaus](https://urlhaus.abuse.ch/api/) and [ThreatFox](https://threatfox.abuse.ch/api/) | Offline, exact-host imports for personal use. No public mirror, API key or automatic network lookup. |

The updater fetches both DROP families from the publisher, normally once per UTC day. It verifies both footers, filters protected networks and publishes complete snapshots; delisted networks disappear. A failed refresh keeps the last published snapshot and reports an error. Its dates are source change dates, not a guarantee that the most recent scheduled run succeeded. Use the [update history](https://github.com/nowaytouse/script_hub/actions/workflows/update_rulesets.yml) to check that.

To refresh just this resource, run `cargo run --locked --bin promax -- --root . --refresh-drop`. The dataset retains its original [DROP terms](https://www.spamhaus.org/blocklists/drop-fair-use-policy/), attribution and change dates; it is not relicensed under the repository's GPL.

## Personal imports

Save an official URLhaus **hostfile** or a ThreatFox **`get_iocs` recent JSON response** yourself, under the provider's [terms](https://abuse.ch/terms-of-use/). From the checkout:

```sh
cargo run --locked --bin promax -- --root . --private-feed urlhaus-hosts /path/to/hosts.txt /personal/urlhaus.list
cargo run --locked --bin promax -- --root . --private-feed threatfox-recent /path/to/recent.json /personal/threatfox.list
```

Choose a **new** file in an existing private directory outside Git; use a private folder on Windows. Reference the result as a local RULE-SET with your own policy. URLhaus imports require a hostfile updated within 48 hours. ThreatFox accepts only high-confidence (≥90) C2 domains first seen within 7 days and explicitly marked not compromised. Some official responses omit that field and yield no output. URLs, ports and hashes are never widened to domain or IP blocks. These are one-time exports: replace or remove old local lists yourself. No samples, credentials or indicators are uploaded.

## Optional notification in Surge

In a rule-based profile you control, put the following in your existing `[Rule]` section **before the first competing match and before `FINAL`**. If you already have a rule for this list, add the two `notification-` options to that rule instead of adding a second copy.

```ini
RULE-SET,https://raw.githubusercontent.com/nowaytouse/script_hub/master/rulesets/ThreatIntel/Spamhaus_DROP_ip.list,REJECT,no-resolve,pre-matching,update-interval=86400,notification-text=Threat feed match,notification-interval=3600
```

Surge rejects matching destinations and requests at most one notification per hour **for this rule**, not per IP. `update-interval=86400` controls the client’s daily list refresh, not the alert timer. `no-resolve` avoids extra DNS lookups; an unresolved hostname can therefore pass this IP rule. No HTTP capture, script or MITM is needed. Allow Surge notifications in the OS if you want to see them. To keep blocking silently, remove only the two notification options. [Rule options](https://manual.nssurge.com/rules/overview.html) · [External rule sets](https://manual.nssurge.com/rules/ruleset.html)

The example uses `pre-matching` to take priority over PROMAX's ordinary DROP rule. Omit it if you use only the standalone list and want normal rule order. Earlier pre-matches and [IP Rewrite](https://manual.nssurge.com/features/ip-rewrite.html) can still block traffic first; don't disable them to force a notification.

For a local syntax check use `surge-cli --check /path/to/test.conf` on a disposable profile and a local rule set of documentation IPs. It does not demonstrate notification delivery or rule priority in your active profile; even unknown rule options can be silently ignored. This example makes no notification-support claim for Shadowrocket or other clients.
