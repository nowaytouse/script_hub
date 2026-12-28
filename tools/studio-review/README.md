# Offline Studio editor

Use a recent Node.js LTS release from the repository root. No packages or local server are needed.

```sh
node tools/studio-review/build.cjs --out /absolute/path/to/new-review.html
node tools/studio-review/build.cjs --inventory
```

Use a new filename in a real directory outside the checkout. Open the page locally. Choices, draft tests and synthetic counters stay in memory. The page previews the diff, can undo the last selection and never reads a live profile. Downloads are local files. Disable overlapping PROMAX modules before importing one export. To roll back, disable it and enable your previous module. Rebuild after source updates.

- **App filters** select a whole service or individual endpoints. All start off. The labels describe hosts and paths, not the calling process. A selected HTTPS host exposes *all* its paths to MITM, including login. Only the listed responses run the Hub script. Surge and FlClash RS exports fetch it from GitHub Raw. Verify client support and resource readiness. A version query refreshes caches and provides no integrity guarantee.
- **Destinations** use ordinary connection-layer rejection for 13 exact hosts, without DNS pre-matching or extended matching. Mihomo gets a rules fragment. Frozen sing-box retains six choices. Neither format takes scripts.
- **Surge categories** compile Studio Rules into native conditions in source order with exceptions, extended matching and DROP / NO-DROP intact. The full Privacy category takes precedence over its individual choices. These exports reference live Raw rule sets. Other rules can still match an unchecked endpoint. Check manual routes and priority before use.

### Review a change

Choose a template and edit literal paths, exceptions and synthetic input/output. Preview replays the same bounded adapter. Downloaded JSON has pending evidence and cannot authorize installation. Never use real requests. The inventory reports effective Raw bindings, distinct upstream scripts and mirrors. Repository license labels are leads for review, not permission to redistribute.

For an approved replacement, verify the original author, file, license, commit and blob. Record these in [placements.json](../../modules/source/placements.json) and keep attribution in [notices](../../rulesets/Sources/licenses/). Match the exact previous binding. Retire a row only after checking adjacent business flows. Unknown or restricted material stays out of the implementation. Keep the editor digests pinned until the generated script, fixtures, protected hosts and routing diff have been reviewed.

```sh
cargo run --locked --release --bin update -- --root . --execute --exports-only
cargo run --locked --release --bin validate -- --root .
node --test .github/scripts/placements.test.cjs .github/scripts/promax-studio.test.cjs tools/studio-review/test.cjs
```
