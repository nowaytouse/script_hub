use super::{CatalogJson, audit::Partitions};
use crate::filesystem::read_public_bounded;
use crate::promax::artifact::{ArtifactKind, GeneratedArtifact, publish_generated_artifacts};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const RAW: &str = "https://raw.githubusercontent.com/nowaytouse/script_hub/master";
const PORTS: &str = "rulesets/Sources/conf/SurgeConf_DirectPorts.list";
const PEER_INDEX: &str = "rulesets/Studio/peer-sources.txt";

// Provenance only. Membership never adds a block absent from the audited rules.
pub(super) fn peer_index(root: &Path, text: &str) -> Result<GeneratedArtifact, String> {
    let hosts: BTreeSet<_> = text
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('#'))
        .collect();
    if hosts.is_empty()
        || hosts.len() > 2048
        || hosts
            .iter()
            .any(|s| !crate::dns_name::is_dotted_ascii_host(s))
    {
        return Err("invalid Anti-AD PCDN classification feed".into());
    }
    Ok(GeneratedArtifact {
        target: root.join(PEER_INDEX),
        content: format!(
            "# Anti-AD discretion/pcdn.txt · classification only\n{}\n",
            hosts.into_iter().collect::<Vec<_>>().join("\n")
        ),
        kind: ArtifactKind::Metadata,
    })
}

fn layer(category: &str) -> Result<&'static str, String> {
    Ok(match category {
        "Local" => "apps",
        "Advertising" => "ads",
        "Privacy" => "privacy",
        "Privacy_CNAME" => "tracking",
        "Security" => "security",
        "ThreatIntel_TIF" | "ThreatIntel" => "intel",
        "ThreatIntel_Ultimate" => "ultimate",
        "AntiAD" => "anti",
        _ => return Err(format!("unclassified Studio source: {category}")),
    })
}

// Never classify arbitrary hosts by substring: even login hosts can contain "pcdn".
fn video_peer(host: &str) -> bool {
    matches!(
        host,
        "p2p.huya.com" | "p2p.tracker.tv.sohu.com" | "pcdn.yximgs.com" | "pcdn.xmcdn.com"
    ) || host.ends_with("pcdn.msstatic.com")
        || host.ends_with("pcdn.cdn.huya.com")
        || host.strip_suffix(".douyucdn.cn").is_some_and(|name| {
            ["p2p-", "p2pchunk-", "p2plive-", "p2pvod-"]
                .iter()
                .any(|p| name.starts_with(p))
        })
}

#[derive(Default)]
struct Peers<'a> {
    sources: std::collections::HashSet<&'a str>,
    hosts: BTreeMap<String, bool>,
}

impl Peers<'_> {
    fn take(&mut self, row: &str) -> bool {
        let mut fields = row.split(',');
        let suffix = match fields.next() {
            Some("DOMAIN-SUFFIX") => true,
            Some("DOMAIN") => false,
            _ => return false,
        };
        let host = fields.next().unwrap_or_default();
        if !video_peer(host) && !self.sources.contains(host) {
            return false;
        }
        *self.hosts.entry(host.to_owned()).or_default() |= suffix;
        true
    }

    fn rules(self) -> Vec<String> {
        self.hosts
            .into_iter()
            .map(|(host, suffix)| {
                let kind = if suffix { "DOMAIN-SUFFIX" } else { "DOMAIN" };
                format!("{kind},{host},REJECT-NO-DROP,extended-matching")
            })
            .collect()
    }
}

fn module(root: &Path, name: &str, body: &str, out: &mut Vec<GeneratedArtifact>) {
    let date = crate::publication_now().strftime("%Y.%m.%d");
    for mirror in ["", "github/"] {
        out.push(GeneratedArtifact {
            target: root.join(format!("modules/surge/studio/{mirror}PROMAX-{name}.sgmodule")),
            content: format!("#!name=PROMAX-{name}\n#!category=PROMAX Studio\n#!version={date}.1\n#!desc=Manage at http://promax.studio.invalid/ · Do not combine with classic PROMAX.\n{body}\n"),
            kind: ArtifactKind::Surge,
        });
    }
}

pub(super) fn sync(
    root: &Path,
    catalog: &CatalogJson,
    parts: &[Partitions<'_>],
    write: bool,
) -> Result<(), String> {
    if !root.join("modules/surge").is_dir() {
        return Ok(());
    }
    let mut out = Vec::new();
    let mut groups: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let index = read_public_bounded(root, &root.join(PEER_INDEX), 1024 * 1024)?;
    if peer_index(root, &index)?.content != index {
        return Err("noncanonical Studio PCDN index".into());
    }
    let mut peers = Peers {
        sources: index.lines().skip(1).collect(),
        ..Default::default()
    };
    let classic = read_public_bounded(
        root,
        &root.join(crate::promax::SURGE_PROMAX_PATH),
        16 * 1024 * 1024,
    )?;
    for line in classic.lines().filter(|s| s.ends_with(",REJECT-NO-DROP")) {
        peers.take(line);
    }
    // Reuse the validated, compacted publication. Only shards with moved rows need a projection.
    for (shard, (category, rows)) in catalog.shards.iter().zip(parts) {
        if shard.file.contains("_ip") {
            continue;
        }
        let key = layer(category)?;
        let mut file = shard.file.clone();
        let kept: Vec<_> = rows[0].iter().copied().filter(|r| !peers.take(r)).collect();
        if kept.is_empty() {
            continue;
        }
        if kept.len() != rows[0].len() {
            file = file.replace("rulesets/AdBlock/", "rulesets/Studio/");
            out.push(GeneratedArtifact {
                target: root.join(&file),
                content: format!(
                    "# PROMAX Studio · {key}\n# Total Rules: {}\n{}\n",
                    kept.len(),
                    kept.join("\n")
                ),
                kind: ArtifactKind::ExternalRuleset,
            });
        }
        groups.entry(key).or_default().push(format!("RULE-SET,{RAW}/{file},REJECT,extended-matching,pre-matching,update-interval=86400,no-resolve"));
    }
    groups.insert("pcdn", peers.rules());
    groups.insert(
        "ports",
        crate::firewall_sync::read_port_rules(&root.join(PORTS))?
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect(),
    );
    let drop_list = "rulesets/ThreatIntel/Spamhaus_DROP_ip.list";
    read_public_bounded(root, &root.join(drop_list), 4 * 1024 * 1024)?;
    groups.insert(
        "drop",
        vec![format!(
            "RULE-SET,{RAW}/{drop_list},REJECT,no-resolve,update-interval=86400"
        )],
    );
    if groups.len() != 11 || groups.values().any(Vec::is_empty) {
        return Err("incomplete PROMAX Studio layers".into());
    }
    for (name, lines) in groups {
        module(
            root,
            name,
            &format!("[Rule]\n{}", lines.join("\n")),
            &mut out,
        );
    }
    let script = "modules/source/scripts/promax-studio.js";
    read_public_bounded(root, &root.join(script), 256 * 1024)?;
    module(
        root,
        "Studio",
        &format!(
            r"#!arguments=StudioKey:ChangeMe
#!arguments-desc=StudioKey: 独立控制码，16 至 64 位字母、数字、_ 或 -。\n打开 http://promax.studio.invalid/

[General]
force-http-engine-hosts = %APPEND% promax.studio.invalid:80

[Host]
promax.studio.invalid = 192.0.2.1

[Script]
PROMAX Studio = type=http-request,pattern=^http://promax\.studio\.invalid/(?:state|apply)?$,requires-body=true,max-size=4096,timeout=10,argument={{{{{{StudioKey}}}}}},script-path={RAW}/{script},script-update-interval=86400"
        ),
        &mut out,
    );
    if write {
        return publish_generated_artifacts(root, &out);
    }
    for item in out {
        let path = &item.target;
        let actual = read_public_bounded(root, path, 64 * 1024 * 1024)?;
        let stale = if item.kind == ArtifactKind::Surge {
            let rendered = crate::url_rewriter::publication_variant(
                path,
                &crate::rewrite_syntax::normalize_module(&item.content)
                    .map_err(|e| e.to_string())?,
            )?;
            let clean = crate::url_rewriter::semantic_content_for_path_pub;
            clean(path, &actual) != clean(path, &rendered)
        } else {
            actual != item.content
        };
        if stale {
            return Err(format!("stale PROMAX Studio resource: {}", path.display()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn peers_have_one_owner_across_sources() {
        let mut peers = Peers::default();
        assert!(peers.take("DOMAIN,pcdn.yximgs.com,extended-matching"));
        assert!(peers.take("DOMAIN-SUFFIX,pcdn.yximgs.com"));
        assert!(!peers.take("DOMAIN,apd-pcdnwxlogin.teg.tencent-cloud.net"));
        assert!(!peers.take("DOMAIN,pcdn.yximgs.com.invalid"));
        assert_eq!(
            peers.rules(),
            ["DOMAIN-SUFFIX,pcdn.yximgs.com,REJECT-NO-DROP,extended-matching"]
        );
        assert!(layer("Other").is_err());
    }
}
