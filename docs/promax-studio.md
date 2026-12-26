# PROMAX Studio

1. Install or update [PROMAX-Studio](https://raw.githubusercontent.com/nowaytouse/script_hub/master/modules/surge/studio/github/PROMAX-Studio.sgmodule) in Surge. Disable classic PROMAX, offline exports and the old individual Studio layers. Keep scripting and resource updates enabled.
2. Open [Studio over HTTPS](https://promax.studio.invalid/) in Safari on the same device if Surge MITM is enabled and trusted. Otherwise use [Studio over HTTP](http://promax.studio.invalid/) with Surge System Proxy enabled. Choose a preset and apply. Fresh installs start with all switches off.

This is a local page, not a public website. In VIF-only mode, Disable HTTP Engine prevents HTTP interception. Use HTTPS instead. Do not bypass certificate warnings. No control code is required. Studio checks the request ID, URL and local flag against Surge's active requests and refuses access if it cannot verify a local connection.

**Update in place:** In Surge → Modules, select the installed PROMAX-Studio subscription and choose Update. Reopen the console and compare the version beside the heading. Updating external resources alone does not replace the module. The subscription address stays fixed; the console and switch scripts get new resource URLs when their contents change. CDN mirrors can lag.

**One module:** choose `HubMode` in Surge. Use the page to change any of the 11 categories in either mode.

- **Rules** (default) runs the selected categories and the local console.
- **Full** also runs native scripts, rewrites, MITM and IP Rewrite. HTTPS processing requires trusted MITM.

**Select all / 全选** changes only the draft categories. Apply saves them. Switching off PCDN leaves Full and the other categories running. Turning off every category does not stop Full's independent handlers. Use Rules for that. Category changes do not cancel downloads or existing connections, or affect DNS and other modules.

**Optional web mode switching:** leave the main module on Rules and install or update the [Full extension](https://raw.githubusercontent.com/nowaytouse/script_hub/master/modules/surge/studio/github/PROMAX-Studio-Full.sgmodule) once. Refresh the page. Rules and Full now switch immediately without changing your categories. Do not stack the extension with built-in Full. If migrating from Lite, switch back to Rules first.

Studio requires Surge iOS 6+ or Mac 6.11+ with core 6011000+. The updater derives both forms of Full from the same audited PROMAX snapshot. It removes duplicate literal host handlers, matching URL rejects and overlapping DROP entries. Distinct paths, complex patterns and independent IP rules can still match the same service.

**Diagnostics:** Category gates explicitly use JavaScriptCore, while the local console retains Surge's default engine. If a gate cannot read valid switch state, it returns no match rather than blocking a connection. A Surge script can still time out before it begins if an engine queue is saturated; increasing the timeout alone does not fix this. In Surge Logbook, inspect `PROMAX Studio <category>` execution records for timing, and `PROMAX Studio` for verified local settings changes or configuration failures. The controller's custom entries contain only category toggles, mode transitions and fixed diagnostic messages, not URLs, headers, bodies, subscriptions or per-request matches. If a mode or category change reports a failure, refresh the console before retrying.
