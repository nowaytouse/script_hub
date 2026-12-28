# Imported projects

| Directory | Source and scope |
| --- | --- |
| [userscripts](userscripts/) | Browser-only fork of [eight04's image retry shortcut](https://github.com/eight04/show-and-reload-broken-images/tree/5314bf772699f71faf28c2e32a0120741ee5fe82). [Install in Tampermonkey](https://raw.githubusercontent.com/nowaytouse/script_hub/master/integrations/userscripts/reload-broken-images.user.js), disable the original, then press Alt+R (Option+R on Mac). For a cross-origin frame, focus it first. |
| `v2rayn-config-manager` | Standalone Rust source from both historical branches. The current tree follows the later `master` implementation. The signed-in user supplies any subscription settings locally. |
| `rule` | Original router rules and templates. Configurations containing private connection identifiers were excluded throughout history. |
| `Mononoke` | Historical rules for Surge, Mihomo, sing-box and other clients, with their source notices and GPL license. The ColorWeather crack override was excluded. |

The merge parents retain author and committer dates. Personal addresses in private metadata, local configuration, old executables, and the standalone history-rewriting utility are excluded from the relevant imports. Active Script Hub exports are generated from the sources described in the [maintenance guide](../docs/UPDATE_GUIDE.md).

Run the manager independently with Cargo from its own directory. Its upstream build manifest and shell scripts are kept separate from the desktop application.
