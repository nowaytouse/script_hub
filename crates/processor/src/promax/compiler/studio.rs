use super::{CatalogJson, audit::Partitions};
use crate::filesystem::read_public_bounded;
use crate::promax::artifact::{ArtifactKind, GeneratedArtifact, publish_generated_artifacts};
use std::collections::{BTreeMap, BTreeSet, HashSet};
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
    let now = crate::publication_now();
    let date = now.strftime("%Y.%m.%d");
    let timestamp = now.strftime("%Y-%m-%d %H:%M:%S");
    let desc = match name {
        "Studio" => {
            "🚫 PROMAX Studio · 11 类防护，5 种预设。打开 https://promax.studio.invalid/ 管理本机拦截。请停用旧版 PROMAX。"
        }
        "Studio-Lite" => {
            "PROMAX Studio · 轻量扩展。精简脚本与复写，无 IP Rewrite。由主模块切换，请勿与 Full 同开。"
        }
        "Studio-Full" => {
            "PROMAX Studio · 完整扩展。含脚本、复写与 IP Rewrite。由主模块切换，请勿与 Lite 同开。"
        }
        _ => "PROMAX 旧版独立分类。使用 Studio 时请停用此模块。",
    };
    for mirror in ["", "github/"] {
        out.push(GeneratedArtifact {
            target: root.join(format!(
                "modules/surge/studio/{mirror}PROMAX-{name}.sgmodule"
            )),
            content: format!(
                "#!name=PROMAX-{name}
#!version={date}.1
#!desc={desc}
#!author=ScriptHub-Automated
#!icon=https://raw.githubusercontent.com/luestr/IconResource/main/Other_icon/120px/KeLee.png
#!category=『 🔝 Head Expanse › 首端扩域 』
#!tag=AdBlock, Privacy, Firewall, Studio
#!date={timestamp}
{body}\n"
            ),
            kind: ArtifactKind::Surge,
        });
    }
}

// Only native processing and IP fallbacks belong in an extension. All domain
// and port decisions remain with the controller, even when changing mode.
fn native_layer(classic: &str, lite: bool, drop_nets: &[ipnet::IpNet]) -> Result<String, String> {
    let plain = crate::url_rewriter::surge_options::project(classic, false, lite);
    let expanded = crate::promax::inline::expand(&plain)?;
    let mut section = "";
    let mut native = String::new();
    for line in expanded.as_deref().unwrap_or(&plain).lines() {
        if line.starts_with('[') {
            section = line;
        } else if section.is_empty()
            || (section == "[Rule]"
                && !line.starts_with("IP-CIDR,")
                && !line.starts_with("IP-CIDR6,"))
        {
            continue;
        }
        let address = match section {
            "[IP Rewrite]" => line.split_once('=').map(|(ip, _)| ip.trim()),
            "[Rule]" => line.split(',').nth(1),
            _ => None,
        };
        if let Some(address) = address {
            let net = address
                .parse::<ipnet::IpNet>()
                .or_else(|_| address.parse::<std::net::IpAddr>().map(ipnet::IpNet::from))
                .map_err(|_| "invalid Studio IP fallback")?;
            if drop_nets.iter().any(|other| other.contains(&net)) {
                continue;
            }
            if drop_nets.iter().any(|other| net.contains(other)) {
                return Err(format!(
                    "Studio IP fallback overlaps a smaller DROP network: {net}"
                ));
            }
        }
        native.push_str(line);
        native.push('\n');
    }
    if !native.contains("[Script]\n") || !native.contains("hostname = %APPEND% ") {
        return Err("missing Studio native processing".into());
    }
    Ok(native)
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
    // Studio applies extended-matching to the entire subscription. A second
    // extended copy would keep matching even after the owning switch is off.
    let mut suffixes = HashSet::new();
    let mut plain = HashSet::new();
    let extended: HashSet<_> = parts
        .iter()
        .flat_map(|(_, rows)| &rows[0])
        .filter_map(|row| row.strip_suffix(",extended-matching"))
        .collect();
    for &row in parts.iter().flat_map(|(_, rows)| &rows[0]) {
        if let Some(host) = row.strip_prefix("DOMAIN-SUFFIX,") {
            suffixes.insert(host.split(',').next().unwrap());
        }
        if extended.contains(row) {
            plain.insert(row);
        }
    }
    let covered = |row: &str| {
        let base = row.strip_suffix(",extended-matching").unwrap_or(row);
        if base != row && plain.contains(base) {
            return true;
        }
        let Some((kind, host)) = base.split_once(',') else {
            return false;
        };
        matches!(kind, "DOMAIN" | "DOMAIN-SUFFIX")
            && !host.contains(',')
            && crate::dns_name::ancestors(host)
                .skip(usize::from(kind == "DOMAIN-SUFFIX"))
                .any(|p| p.contains('.') && suffixes.contains(p))
    };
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
    let mut patterns = BTreeMap::new();
    let mut domains = BTreeMap::<_, Vec<_>>::new();
    // Reuse the validated, compacted publication. Only shards with moved rows need a projection.
    for (shard, (category, rows)) in catalog.shards.iter().zip(parts) {
        if shard.file.contains("_ip") {
            continue;
        }
        let key = layer(category)?;
        let mut file = shard.file.clone();
        let kept: Vec<_> = rows[0]
            .iter()
            .copied()
            .filter(|r| !peers.take(r) && !covered(r))
            .collect();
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
        let mut broad = Vec::new();
        for row in kept {
            let Some((kind, rest)) = row.split_once(',') else {
                continue;
            };
            let host = rest.split(',').next().unwrap();
            match kind {
                "DOMAIN" | "DOMAIN-SUFFIX" => domains.entry(key).or_default().push(row),
                "DOMAIN-KEYWORD" => broad.push(regex::escape(host)),
                "DOMAIN-WILDCARD" => broad.push(format!(
                    "^{}$",
                    regex::escape(host).replace(r"\*", ".*").replace(r"\?", ".")
                )),
                _ => {}
            }
        }
        if !broad.is_empty() {
            patterns.insert(format!("{RAW}/{file}"), (key, broad));
        }
        groups.entry(key).or_default().push(format!("RULE-SET,{RAW}/{file},REJECT,extended-matching,pre-matching,update-interval=86400,no-resolve"));
    }
    groups.insert("pcdn", peers.rules());
    domains.insert("pcdn", groups["pcdn"].iter().map(String::as_str).collect());
    // Only mask overlapping hosts in the offending matcher. This never routes
    // traffic DIRECT and leaves the keyword intact for unclassified names.
    let mut guards = BTreeMap::new();
    for (url, (owner, broad)) in patterns {
        let re = regex::RegexBuilder::new(&broad.join("|"))
            .case_insensitive(true)
            .build()
            .map_err(|e| e.to_string())?;
        let mut excluded = BTreeSet::new();
        for (&other, entries) in &domains {
            if other == owner {
                continue;
            }
            for &entry in entries {
                let mut fields = entry.split(',');
                let kind = fields.next().unwrap();
                let host = fields.next().unwrap();
                if re.is_match(host) {
                    excluded.insert(format!("{kind},{host}"));
                }
            }
        }
        if !excluded.is_empty() {
            let path = format!(
                "rulesets/Studio/{}_Exceptions.list",
                url.rsplit('/').next().unwrap().trim_end_matches(".list")
            );
            guards.insert(url,format!(",(NOT,((RULE-SET,{RAW}/{path},extended-matching,update-interval=86400,no-resolve)))"));
            out.push(GeneratedArtifact {
                target: root.join(path),
                content: format!(
                    "# Studio: explicit owners outside {owner}\n# Total Rules: {}\n{}\n",
                    excluded.len(),
                    excluded.into_iter().collect::<Vec<_>>().join("\n")
                ),
                kind: ArtifactKind::ExternalRuleset,
            });
        }
    }
    groups.insert(
        "ports",
        crate::firewall_sync::read_port_rules(&root.join(PORTS))?
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect(),
    );
    let drop_list = "rulesets/ThreatIntel/Spamhaus_DROP_ip.list";
    let drop_nets = read_public_bounded(root, &root.join(drop_list), 4 * 1024 * 1024)?
        .lines()
        .filter(|line| line.starts_with("IP-CIDR"))
        .map(|line| {
            line.split(',')
                .nth(1)
                .and_then(|ip| ip.parse().ok())
                .ok_or("invalid Studio DROP rule")
        })
        .collect::<Result<Vec<ipnet::IpNet>, _>>()?;
    groups.insert(
        "drop",
        vec![format!(
            "RULE-SET,{RAW}/{drop_list},REJECT,no-resolve,update-interval=86400"
        )],
    );
    if groups.len() != 11 || groups.values().any(Vec::is_empty) {
        return Err("incomplete PROMAX Studio layers".into());
    }
    // Surge caches script resources independently of the module subscription.
    let versioned = |path: &str| -> Result<String, String> {
        use sha2::{Digest, Sha256};
        let code = read_public_bounded(root, &root.join(path), 256 * 1024)?;
        use std::fmt::Write;
        let mut url = format!("{path}?v=");
        for byte in &Sha256::digest(code.as_bytes())[..8] {
            write!(url, "{byte:02x}").expect("writing to a string cannot fail");
        }
        Ok(url)
    };
    let script = versioned("modules/source/scripts/promax-studio.js")?;
    let gate = versioned("modules/source/scripts/promax-gate.js")?;
    let mut rules = String::new();
    let mut scripts = String::new();
    for (name, lines) in groups {
        // Keep existing subscriptions current for users migrating from separate modules.
        module(
            root,
            name,
            &format!("[Rule]\n{}", lines.join("\n")),
            &mut out,
        );
        let hook = format!("PROMAX Studio {name}");
        scripts.push_str(&format!("{hook} = type=rule,script-path={RAW}/{gate},argument={name},script-update-interval=86400\n"));
        for row in lines {
            let mut fields: Vec<_> = row.split(',').collect();
            let policy = fields.remove(2);
            fields.retain(|f| *f != "pre-matching");
            // Reject only if the native matcher AND the user's local switch match.
            let guard = guards.get(fields[1]).map(String::as_str).unwrap_or("");
            rules.push_str(&format!(
                "AND,(({}){guard},(SCRIPT,{hook})),{policy}\n",
                fields.join(",")
            ));
        }
    }
    let native = native_layer(&classic, false, &drop_nets)?;
    for (name, layer) in [
        ("Studio-Full", native.clone()),
        ("Studio-Lite", native_layer(&classic, true, &drop_nets)?),
    ] {
        module(
            root,
            name,
            &format!(
                "#!requirement=CORE_VERSION>=6011000\n# Notices: rulesets/Sources/licenses/README.md\n{}",
                layer.trim_end()
            ),
            &mut out,
        );
    }
    let hosts = native
        .lines()
        .find(|line| line.starts_with("hostname = %APPEND% "))
        .ok_or("missing MITM hosts")?;
    let native = native
        .replacen("[Rule]\n", &format!("[Rule]\n{rules}"), 1)
        .replacen(hosts, &format!("{hosts}, promax.studio.invalid"), 1)
        .replacen("[Script]\n", &format!(r"[Script]
PROMAX Studio = type=http-request,pattern=^https?://promax\.studio\.invalid/(?:state|apply|mode)?$,requires-body=true,max-size=4096,timeout=10,argument={{{{{{HubMode}}}}}},script-path={RAW}/{script},script-update-interval=86400
{scripts}"), 1);
    if !native.contains(&scripts)
        || !native.contains(&rules)
        || !native.contains("[IP Rewrite]")
        || !native.contains("[MITM]")
    {
        return Err("incomplete Studio native sections".into());
    }
    module(
        root,
        "Studio",
        &format!(
            r"#!requirement=CORE_VERSION>=6011000
#!homepage=https://promax.studio.invalid/
#!arguments=HubMode:Rules
#!arguments-desc=本机控制台：https://promax.studio.invalid/（需信任 Surge MITM）\n系统代理也可打开 http://promax.studio.invalid/\nHubMode: Rules（默认，网页切换扩展）、Lite 或 Full（单模块固定模式）。\n首次使用请选择预设并应用，勿叠加旧版或重复启用扩展。
# Notices: rulesets/Sources/licenses/README.md

[General]
force-http-engine-hosts = %APPEND% promax.studio.invalid:80

[Host]
promax.studio.invalid = 192.0.2.1

{}",
            native.trim_end()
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
