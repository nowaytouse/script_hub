# Client compatibility

[English](COMPATIBILITY.md) · [简体中文](COMPATIBILITY.zh-CN.md)

The intended consumption targets are Shadowrocket, the latest Surge, FlClash
RS for Surge modules, Mihomo for routing providers, and the latest sing-box.
Other clients are not publication or compatibility targets. Client versions,
platforms, settings and individual upstream resources can affect behavior;
an artifact passing repository checks is not a device runtime test.
`Sources/` contains build inputs and upstream references, not client-ready configurations.

| Target | Artifact and boundary |
| --- | --- |
| Shadowrocket | Use the Shadowrocket-specific modules and compatible rule lists. Module conversion is not a guarantee that every upstream script, rewrite or MITM behavior is equivalent. |
| Surge / FlClash RS | Use the link for your client. FlClash RS has separate exports. See the [module and DNS guide](FLCLASH_RS.md). |
| Mihomo / FlClash routing | Generated providers use `rulesets/Mihomo/NAME.yaml` or `rulesets/AdBlock/Mihomo/NAME.yaml`; configure `behavior: classical` and `format: yaml`. `_supported.yaml` has omissions or adaptations, counted in its header. Use the provider, not a Surge or Shadowrocket module. |
| sing-box | Use the generated `.srs` rule sets, not a Surge or Shadowrocket module. Support targets the latest version. Files marked `_supported` contain only the supported subset, not an equivalent complete ruleset. |

Domain, IP and extra families are separate. Select an appropriate policy in
the client and account for rule order and DNS resolution; an IP family can
contain ASN rules, so it is not necessarily an IP-CIDR-only set. A partial
export may omit important matches. Neither routing rules nor binary rule sets
reproduce module scripts, HTTP rewrites, response modifications or MITM.
For Mihomo, an adapted Surge `extended-matching` rule retains only its basic
domain matcher; matching TLS SNI or HTTP Host depends on target sniffing
configuration and is not guaranteed equivalent to Surge.
SRS conversion does not carry Surge's per-rule `no-resolve` or `extended-matching`
options. Such adapted exports also use `_supported`; select current filenames,
as old unmarked SRS names are not retained. Resolution depends
on the referencing sing-box route and DNS configuration, not that option.

References: [Mihomo rule providers](https://wiki.metacubex.one/en/config/rule-providers/),
[provider contents](https://wiki.metacubex.one/en/config/rule-providers/content/),
[sing-box rule sets](https://sing-box.sagernet.org/configuration/rule-set/),
[Surge scripting](https://manual.nssurge.com/scripting/http-request.html),
and the [Shadowrocket App Store listing](https://apps.apple.com/us/app/shadowrocket/id932747118).

## PROMAX domain actions

An explicit source row overrides its feed default. A missing action defaults to
`REJECT`. For overlapping blocks, Surge Full and Lite evaluate exact DROP and
NO-DROP actions, then longer suffixes, then patterns before ordinary providers
in [both matching phases](https://manual.nssurge.com/rules/overview.html).
Opposing DROP and NO-DROP verdicts on the same matcher stop compilation.
A plain provider retains the action you assign in your own profile.
Whitelist checks still apply. PROMAX does not install DIRECT routes from feeds.

Studio refines existing exact and suffix blocks within their owning switch.
Its SCRIPT gates run at connection time. Classic keyword and wildcard overrides
are not imported into Studio. The frozen Shadowrocket modules retain ordinary
REJECT. The compiler treats legacy IMG and TINYGIF feed actions as plain blocks
without an image response.

[FlClash RS](https://github.com/chen08209/FlClash/blob/e06994ed6e15c6e80f8691cc4f933d34d8d60819/lib/common/mitm_module.dart#L723-L727)
retains domain REJECT-DROP by order. It ignores Surge pre-matching and extended
matching flags, maps NO-DROP to REJECT and handles HTTP URL and user-agent
rejections as ordinary rejects.

## Complete 217heidai input

The local exporter checks the declared counts of the official complete DNS
release and projects one shared set of protected domain suffixes. It applies
upstream exceptions before deduplication and checks the repository's service
allowlist, Direct routing, public resolvers and the shared Surge PROMAX MITM hosts.
The manifest records the source version, SHA-256 and matcher counts.

~~~sh
cargo run --locked --package rust_processor --bin promax -- --root . --export-heidai-bundle /path/outside/repository/new-heidai-bundle --singbox /path/to/sing-box
~~~

Choose a new output directory each time. Omit `--singbox` to export the
source-format JSON only for that client.

| Client | Generated file and use |
| --- | --- |
| Surge | `.Surge.list` via `RULE-SET,<path>,REJECT`. Resolve the path relative to the profile directory or use an absolute path. |
| Shadowrocket | Import `.Shadowrocket.module` as a routing module. |
| Mihomo / FlClash routing | Load `.Mihomo.yaml` as a local rule provider with `type: file`, `behavior: classical` and `format: yaml`, then select a reject policy for the rule provider. Put it under the core's home directory. |
| sing-box | Register `.SingBox.srs` as a local binary rule set or `.SingBox.json` as a local source rule set and select a reject action in the route or DNS rules that reference it. |
| AdGuard Home | Add `.AdGuardHome.txt` as a DNS filter from a location allowed by the server. |

Use the output for your client and keep the original raw 217heidai provider
disabled to preserve the reviewed exclusions. These files are local exports
because the complete feed aggregates sources with different redistribution
terms. The source-specific exceptions apply to that feed.

PROMAX treats its REJECT shards as one subscription. A domain suffix can
cover narrower matches in other categories with the same matching options.
Subscribe to the full module for complete coverage. Individual categories
can shrink. The standalone 217heidai export remains separate.

Each rebuild publishes [audit.json](../rulesets/AdBlock/audit.json).
`automatic_whitelist` lists eligible first-party login, checkout and download
hosts corroborated by service routes. Only plain exact Advertising or AntiAD
matches can appear in `applied`. Parent suffixes and conflicting privacy or
threat entries prevent automatic exceptions. The compiler recomputes these
decisions from source data. Entries in `review_only` remain blocked.

A reviewed block appears in `reviewed_blocked` only while its routing source and
all recorded domain matches remain the same. A changed match returns to
`review_only`. Neither group grants access. Review the [registry](../crates/processor/src/promax/compiler/audit_reviews.json)
when a service changes. Export-only jobs check the published catalog
and cannot grant new exceptions. Only a feed rebuild can do that.
