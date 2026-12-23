# PROMAX Studio

1. Install or update [PROMAX-Studio](https://raw.githubusercontent.com/nowaytouse/script_hub/master/modules/surge/studio/github/PROMAX-Studio.sgmodule) in Surge. Disable classic PROMAX, offline exports and the old individual Studio layers. Keep scripting and resource updates enabled.
2. Set **StudioKey** to a unique random code (16 to 64 letters, digits, `_` or `-`). Never reuse an API key. Use a trusted device, not a shared proxy.
3. Open **http://promax.studio.invalid/** through Surge on that device. Enter the code, choose a preset and apply. Fresh installs start with all switches off.

**Max / 全选** enables all 11 categories, including PCDN and ports. These may affect video, gaming or local services. Rules stay subscribed; switching changes enforcement, not downloads. DNS and other modules are independent.

**HubMode** is a separate Surge module setting, not a page switch:

- **Rules** (default): native matchers plus local switch scripts.
- **Lite**: adds selected HTTP hooks, rewrites, MITM hosts and IP rules.
- **Full**: full HTTP hooks, rewrites, MITM hosts and IP Rewrite with proxy fallbacks.

The last two modes keep native processing active even with all categories off. HTTPS rewriting requires separately configured MITM. Use Rules for category isolation, Full plus Max for maximum coverage. Disable the module to stop both.

Studio requires Surge iOS 6+ or Mac 6.11+ with core 6011000+. The updater reuses the audited PROMAX catalog and derives both native modes from the same snapshot.
