# Imported projects

| Directory | Source and scope |
| --- | --- |
| `v2rayn-config-manager` | Standalone Rust source from both historical branches. The current tree follows the later `master` implementation. The signed-in user supplies any subscription settings locally. |
| `rule` | Original router rules and templates. Configurations containing private connection identifiers were excluded throughout history. |
| `Mononoke` | Historical rules for Surge, Mihomo, sing-box and other clients, with their source notices and GPL license. The ColorWeather crack override was excluded. |

The merge parents retain author and committer dates. Personal addresses in private metadata, local configuration, old executables, and the standalone history-rewriting utility are excluded from the relevant imports. Active Script Hub exports are generated from the sources described in the [maintenance guide](../docs/UPDATE_GUIDE.md).

Run the manager independently with Cargo from its own directory. Its upstream build manifest and shell scripts are kept separate from the desktop application.
