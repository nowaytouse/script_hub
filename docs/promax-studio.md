# PROMAX Studio

Surge iOS 6+ or Mac 6.11+. Rule layers only. Keep classic PROMAX instead if you need its response scripts, MITM or IP Rewrite.

1. Install [PROMAX-Studio](https://raw.githubusercontent.com/nowaytouse/script_hub/master/modules/surge/studio/github/PROMAX-Studio.sgmodule) in Surge. Set **StudioKey** in its arguments to a unique random code (16 to 64 letters, digits, `_` or `-`). Don't reuse any credential.
2. Open **http://promax.studio.invalid/** through Surge on the same device. Enter the code. No external API server or HTTPS decryption is required. Use only a trusted device, not a shared HTTP proxy.
3. Disable classic PROMAX and the offline Studio export. Install the [layers](../modules/surge/studio/github) you want once using their subscription links. Installation may enable a layer immediately. Return to Studio and refresh.
4. Choose a preset or adjust switches, then apply. Missing layers are skipped. Studio reads the result back from Surge. Check remote resource downloads separately in Surge.

Surge retains each module's enabled state. Keep module updates enabled for new shard layouts. To revert, disable all Studio layers and the controller before enabling classic PROMAX.

PCDN includes some game updates and STUN. Port blocking can affect local services. Turning off a layer does not override DNS filters or other modules.

The updater projects the audited PROMAX catalog into Studio. Anti-AD's PCDN feed supplies classification hints only. Unchanged shards are shared. Rebuild locally with `cargo run --locked --bin update -- --root . --execute --exports-only`.
