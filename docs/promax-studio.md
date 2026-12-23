# PROMAX Studio

1. Install or update [PROMAX-Studio](https://raw.githubusercontent.com/nowaytouse/script_hub/master/modules/surge/studio/github/PROMAX-Studio.sgmodule) in Surge. Disable classic PROMAX, offline exports and the old individual Studio layers. Keep scripting and resource updates enabled.
2. Open [Studio over HTTPS](https://promax.studio.invalid/) in Safari on the same device if Surge MITM is enabled and trusted. Otherwise use [Studio over HTTP](http://promax.studio.invalid/) with Surge System Proxy enabled. Choose a preset and apply. Fresh installs start with all switches off.

This is a local page, not a public website. In VIF-only mode, Disable HTTP Engine prevents HTTP interception. Use HTTPS instead. Do not bypass certificate warnings. No control code is required. Studio checks the request ID, URL and local flag against Surge's active requests and refuses access if it cannot verify a local connection.

**Update in place:** In Surge → Modules, select the installed PROMAX-Studio subscription and choose Update. Reopen the console and compare the version beside the heading. Updating external resources alone does not replace the module. The subscription address stays fixed; the console and switch scripts get new resource URLs when their contents change. CDN mirrors can lag.

**Max / 全选** enables all 11 categories, including PCDN and ports. These may affect video, gaming or local services. Rules stay subscribed; switching changes enforcement, not downloads. DNS and other modules are independent.

**Switch modes on the page:** Leave the main module on **HubMode = Rules**. Install the optional [Lite](https://raw.githubusercontent.com/nowaytouse/script_hub/master/modules/surge/studio/github/PROMAX-Studio-Lite.sgmodule) and [Full](https://raw.githubusercontent.com/nowaytouse/script_hub/master/modules/surge/studio/github/PROMAX-Studio-Full.sgmodule) extensions once, then refresh Studio. Keep them off until selected. Changing modes does not reset categories.

**One module only:** Set HubMode in Surge instead. Do not combine a fixed Lite or Full mode with an active extension.

- **Rules** (default): native matchers plus local switch scripts.
- **Lite**: adds selected HTTP hooks, rewrites, MITM hosts and IP rules.
- **Full**: full HTTP hooks, rewrites, MITM hosts and IP Rewrite with proxy fallbacks.

The last two modes keep native processing active even with all categories off. HTTPS rewriting requires separately configured MITM. Use Rules for category isolation, Full plus Max for maximum coverage. Disable the module to stop both.

Studio requires Surge iOS 6+ or Mac 6.11+ with core 6011000+. The updater reuses the audited PROMAX catalog and derives both native modes from the same snapshot.
