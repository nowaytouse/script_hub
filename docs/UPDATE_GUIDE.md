# Maintenance

[English](UPDATE_GUIDE.md) · [简体中文](UPDATE_GUIDE.zh-CN.md)

Local builds and CI use rolling Rust nightly through `rust-toolchain.toml`. The processor requires Rust 1.100 or newer.

Run from the repository root and replace the sing-box path.

```sh
cargo run --release --locked --bin update -- --root . --execute --singbox /path/to/sing-box
cargo run --locked --bin validate -- --root .
```

`--quick` still accesses the network. Updates do not automatically commit or push. On failure, inspect logs and the worktree; preserve recovery backups.

`--exports-only --execute` regenerates client formats from the current lists without fetching upstreams; pass `--singbox` to include SRS.
`--classify-only --execute` also reapplies local category boundaries before exporting.

`--ipgeo-only --execute --singbox /path/to/sing-box` refreshes only the two MMDBs, release notices and native country lists/SRS. The scheduled full update runs this conversion too. A verified unchanged release needs only a manifest request.

See [Threat feeds and Surge notifications](THREAT_FEEDS.md) for the destination lists, their scope and optional rate-limited alerts.

`--tools-only --execute` refreshes the Script Hub and Sub-Store Beta definitions and panel sources, then publishes the Surge and Shadowrocket tools bundles and their GitHub mirrors locally. The scheduled full update also refreshes these sources and the scoped Crush Cloud DNS mapping. Unknown handlers or invalid DNS endpoints do not replace the last good inputs. Manual rules, safety boundaries and restricted snapshots (including Kelee Speedtest) are not rolling feeds.

AdBlock Helper maps its [LocalDNS rule set](../rulesets/AdBlockHelper/LocalDNS.list) to the system resolver in the Surge module. Exact router names stay exact. Local forward and reverse zones include subdomains only where reviewed. FlClash RS and Shadowrocket use inline mappings generated from the same inputs. Refresh the module along with the list to retire removed inline names. Resolver-specific IPv4/IPv6 bootstrap addresses and split DNS remain in the module.

The full update refreshes five response scripts. Use `--scripts-only --execute` to run this step on its own. FamilyMart, CoCo and Qingju use reviewed field deletions. EMS and Meituan use optimized handlers while their upstream code matches the reviewed snapshot. A mismatch retains the last validated handler and reports the affected source. Run `node --test .github/scripts/response-scripts.test.cjs` to check the generated handlers and the X timeline filter.

## Template upstreams

Open **Resource Library → Rulesets → Template sources** in an official checkout. Unlock the bundled sample, select the final list, then its contributing manifest. Add or remove a public source and review its local diff. Record it before refreshing. The full refresh validates the outputs; publishing is a separate confirmation tied to the reviewed revision. A failed or stale refresh cannot be published here. Local inputs, compiled snapshots and non-template resources are not editable in this view.

## Desktop translations

Edit the English, Simplified Chinese, and Japanese JSON catalogs together. Keep the same keys and placeholder names in all three. Rust callers use the generated `Text` enum. [Translation catalogs](../crates/processor/assets/locales/)

Run `cargo check --locked -p rust_processor --features gui` to check the catalogs. The build rejects duplicate keys, missing or extra keys, empty translations, and mismatched placeholders.

## Desktop notices

After dependency, desktop feature, or target changes, regenerate with cargo-about 0.9.3 and review the diff:

```sh
cargo fetch --locked --manifest-path crates/processor/Cargo.toml
cargo about generate --offline --locked --fail --features gui \
  --manifest-path crates/processor/Cargo.toml \
  --config crates/processor/about.toml \
  --output-file /path/to/scratch/THIRD_PARTY_LICENSES.txt crates/processor/about.hbs
```

Keep the full notices and license texts. Before release, verify bundled and upstream terms, package notices, and the exact source referenced by `SOURCE.txt`.

[Home](../README.md) · [Workflow](../.github/workflows/update_rulesets.yml)
