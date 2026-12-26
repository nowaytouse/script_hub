# Offline Studio review

Run from the repository root with a recent Node.js LTS release. No npm packages, server or profile are needed.

```sh
node --test tools/studio-review/test.cjs
node tools/studio-review/build.cjs --out /absolute/path/to/new-review.html
```

Use an existing real directory and a new filename outside the checkout. Open the page locally to review the sources and risk notes, select functions and inspect a download. Every switch starts off. Selections and synthetic counters exist only in memory. There is no integration with live traffic or the Studio API.

This opt-in example selects eight existing exact hosts from `rulesets/Sources/Privacy_Reviewed.list`, which records source links and attribution. The service labels describe destinations. Any application using the host can be affected. Each export is a connection-layer subset. It does not add DNS pre-matching, extended matching, MITM, scripts, fallback routes or app detection. Existing policies can still match disabled items.

Surge and FlClash RS receive independent modules. Check module priority on the target device before use. Mihomo and sing-box receive rule fragments to review before the final route. Keep safety exceptions and intentional overrides ahead of these entries. Avoid overlapping modules. Default reject behavior varies by client.

The builder checks the source row, active shard, classic bindings, Studio action groups and exception masks. Changes to pinned inputs require a fresh review of ownership, action, overlap, provenance and nearby services before updating a digest. Unsupported actions such as DROP and NO-DROP cannot be projected into ordinary rejects. No candidate feeds, generated pages or downloads belong in published artifacts.
