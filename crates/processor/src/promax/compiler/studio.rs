use super::{CatalogJson, DomainActions, audit::Partitions};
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
            "🚫 PROMAX Studio · https://promax.studio.invalid/「全选」只选 11 类，不切换模式。Rules 仅分类；Full 另加原生处理。勿叠加旧版 PROMAX。"
        }
        "Studio-Lite" => {
            "PROMAX Studio · 旧版精简扩展，仅供已安装设备。请先关闭此扩展，再选择 Rules 或 Full。"
        }
        "Studio-Full" => {
            "PROMAX Studio · Full 扩展：主模块选 Rules，网页切换 Full。脚本、复写、MITM 与 IP Rewrite 独立运行。切换分类不卸载扩展。"
        }
        _ => "PROMAX 旧版独立分类，不受 Studio 网页开关控制。使用 Studio 时请停用此模块。",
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

// Reassign existing blocks only. A reference feed must not introduce a new
// reject, turn an exact match into a suffix, or weaken a threat verdict.
fn scoped_owner<'a>(owner: &'a str, host: &str, httpdns: &HashSet<&str>) -> &'a str {
    if matches!(owner, "apps" | "ads" | "anti" | "ultimate" | "privacy")
        && (httpdns.contains(host)
            || host.split('.').any(|label| {
                matches!(label, "httpdns" | "httpsdns") || label.starts_with("httpdns-")
            }))
    {
        return "security";
    }
    if owner == "apps"
        && (host.starts_with("analytics.")
            || host.starts_with("metrics.")
            || matches!(
                host,
                "feedback.uc.cn"
                    | "log.aliyuncs.com"
                    | "log.cs.pp.cn"
                    | "log.hunantv.com"
                    | "log.web.kugou.com"
                    | "log.yex.youdao.com"
            ))
    {
        return "privacy";
    }
    owner
}

// Only inspect the request authority, never a script URL or a response payload.
fn request_host(line: &str) -> Option<String> {
    let pattern = crate::promax::safety::functional_request_pattern(line)
        .trim_matches('"')
        .trim_start_matches('^')
        .replace(r"\/", "/");
    let (scheme, rest) = pattern.split_once("://")?;
    if !matches!(scheme, "http" | "https" | "https?") {
        return None;
    }
    let host = rest
        .split(['/', ':', '$'])
        .next()?
        .replace(r"\.", ".")
        .to_ascii_lowercase();
    crate::dns_name::is_dotted_ascii_host(&host).then_some(host)
}

// Only native processing and IP fallbacks belong in an extension. All domain
// and port decisions remain with the controller, even when changing mode.
fn native_layer(
    classic: &str,
    lite: bool,
    drop_nets: &[ipnet::IpNet],
    gated_urls: &HashSet<String>,
    gated: &impl Fn(&str) -> bool,
) -> Result<String, String> {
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
        if let Some(hosts) = line.strip_prefix("hostname = %APPEND% ") {
            let kept = hosts
                .split(',')
                .map(str::trim)
                .filter(|host| !gated(host))
                .collect::<Vec<_>>();
            native.push_str("hostname = %APPEND% ");
            native.push_str(&kept.join(", "));
            native.push('\n');
            continue;
        }
        // Static handlers cannot read switches. Do not re-block hosts owned by a gate.
        if matches!(
            section,
            "[URL Rewrite]" | "[Map Local]" | "[Script]" | "[Body Rewrite]" | "[Header Rewrite]"
        ) && request_host(line).is_some_and(|host| gated(&host))
        {
            continue;
        }
        // Keep MITM for gated HTTPS paths, but never reject them unconditionally.
        if section == "[URL Rewrite]"
            && line
                .strip_suffix(" _ reject")
                .is_some_and(|p| gated_urls.contains(&p.replace(r"\/", "/")))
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

// Intersect audited Classic actions with the final Studio owner. A suffix
// action must never expand an exact block or enable a disabled category.
fn scoped_actions<'a>(
    classic: &str,
    domains: &BTreeMap<&'a str, Vec<&str>>,
    nested: &BTreeMap<&str, Vec<&str>>,
    masks: &mut BTreeMap<String, String>,
) -> Result<BTreeMap<&'a str, DomainActions>, String> {
    use crate::dns_name::ancestors;
    use std::collections::HashMap;
    let mut children = HashMap::<_, Vec<_>>::new();
    let mut suffixes = HashMap::new();
    let mut exact = HashMap::new();
    for line in classic.lines() {
        let mut f = line.split(',');
        let (
            Some(kind @ ("DOMAIN" | "DOMAIN-SUFFIX")),
            Some(host),
            Some(action @ ("REJECT-DROP" | "REJECT-NO-DROP")),
        ) = (f.next(), f.next(), f.next())
        else {
            continue;
        };
        if kind == "DOMAIN" {
            exact.insert(host, action);
        } else {
            suffixes.insert(host, action);
        }
        for parent in ancestors(host) {
            children
                .entry(parent)
                .or_default()
                .push((kind, host, action));
        }
    }
    let mut result = BTreeMap::new();
    for (&owner, rows) in domains {
        let mut actions = DomainActions::default();
        for row in rows {
            let mut fields = row.split(',');
            let kind = fields.next().unwrap();
            let host = fields.next().unwrap();
            let mut add = |target: &str, child: &str, action: &str| {
                if kind == "DOMAIN-SUFFIX"
                    && matches!(owner, "ultimate" | "anti" | "ads" | "apps")
                    && let Some(excluded) = nested.get(host)
                {
                    if target == "DOMAIN" && excluded.contains(&child) {
                        return Ok(());
                    }
                    if target == "DOMAIN-SUFFIX" {
                        let guard = excluded
                            .iter()
                            .filter(|h| ancestors(h).any(|p| p == child))
                            .map(|h| format!(",(NOT,((DOMAIN,{h},extended-matching)))"))
                            .collect::<String>();
                        if !guard.is_empty() {
                            masks.insert(child.to_owned(), guard);
                        }
                    }
                }
                actions.insert(target, child, action)
            };
            if kind == "DOMAIN-SUFFIX"
                && let Some(matches) = children.get(host)
            {
                for &(target, child, action) in matches {
                    add(target, child, action)?;
                }
            }
            let action = exact
                .get(host)
                .filter(|_| kind == "DOMAIN")
                .or_else(|| ancestors(host).find_map(|p| suffixes.get(p)));
            if let Some(action) = action {
                add(kind, host, action)?;
            }
        }
        result.insert(owner, actions);
    }
    Ok(result)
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
    let mut exact = HashSet::new();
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
        if let Some(host) = row.strip_prefix("DOMAIN,") {
            exact.insert(host.split(',').next().unwrap());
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
    for line in classic
        .lines()
        .filter(|s| s.split(',').nth(2) == Some("REJECT-NO-DROP"))
    {
        peers.take(line);
    }
    let mut patterns = BTreeMap::new();
    let mut domains = BTreeMap::<_, Vec<_>>::new();
    let reference = read_public_bounded(
        root,
        &root.join("rulesets/AdBlock/HTTPDNS_Hijack.list"),
        1024 * 1024,
    )?;
    let httpdns: HashSet<_> = reference
        .lines()
        .filter_map(|row| {
            let (kind, host) = row.split_once(',')?;
            matches!(kind, "DOMAIN" | "DOMAIN-SUFFIX").then_some(host)
        })
        .collect();
    let mut gated_urls = HashSet::new();
    let mut ports = crate::firewall_sync::read_port_rules(&root.join(PORTS))?
        .into_iter()
        .collect::<BTreeSet<_>>();
    let mut moved = BTreeMap::<_, BTreeSet<_>>::new();
    // Split just the listed endpoint out of a broader mixed-list suffix.
    let mut nested = BTreeMap::<_, Vec<_>>::new();
    for &host in &httpdns {
        if let Some(parent) = crate::dns_name::ancestors(host).find(|s| suffixes.contains(s))
            && scoped_owner("ads", parent, &httpdns) != "security"
        {
            nested.entry(parent).or_default().push(host);
        }
    }
    // Reuse the validated, compacted publication. Only shards with moved rows need a projection.
    for (shard, (category, rows)) in catalog.shards.iter().zip(parts) {
        if shard.file.contains("_ip") {
            continue;
        }
        let key = layer(category)?;
        let mut file = shard.file.clone();
        let mut excluded = BTreeSet::new();
        let kept: Vec<_> = rows[0]
            .iter()
            .copied()
            .filter(|&r| {
                if peers.take(r) || covered(r) {
                    return false;
                }
                let base = r.strip_suffix(",extended-matching").unwrap_or(r);
                if matches!(
                    base.split_once(','),
                    Some(("DEST-PORT" | "IN-PORT" | "SRC-PORT", _))
                ) {
                    ports.insert(format!("{base},REJECT"));
                    return false;
                }
                if let Some(url) = base.strip_prefix("URL-REGEX,") {
                    gated_urls.insert(url.replace(r"\/", "/"));
                }
                let Some((kind @ ("DOMAIN" | "DOMAIN-SUFFIX"), host)) = base.split_once(',') else {
                    return true;
                };
                let target = scoped_owner(key, host, &httpdns);
                if target != key {
                    moved.entry(target).or_default().insert(base.to_owned());
                    return false;
                }
                if kind == "DOMAIN-SUFFIX"
                    && matches!(key, "ultimate" | "anti" | "ads" | "apps")
                    && let Some(children) = nested.get(host)
                {
                    for child in children {
                        let exact = format!("DOMAIN,{child}");
                        excluded.insert(exact.clone());
                        moved.entry("security").or_default().insert(exact);
                    }
                }
                true
            })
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
        if !broad.is_empty() || !excluded.is_empty() {
            patterns.insert(format!("{RAW}/{file}"), (key, broad, excluded));
        }
        groups.entry(key).or_default().push(format!("RULE-SET,{RAW}/{file},REJECT,extended-matching,pre-matching,update-interval=86400,no-resolve"));
    }
    groups.insert("pcdn", peers.rules());
    for (&owner, rows) in &moved {
        domains
            .entry(owner)
            .or_default()
            .extend(rows.iter().map(String::as_str));
        groups.entry(owner).or_default().extend(
            rows.iter()
                .map(|row| format!("{row},REJECT,extended-matching")),
        );
    }
    let mut masks = BTreeMap::new();
    let mut actions = scoped_actions(&classic, &domains, &nested, &mut masks)?;
    domains.insert("pcdn", groups["pcdn"].iter().map(String::as_str).collect());
    // Only mask overlapping hosts in the offending matcher. This never routes
    // traffic DIRECT and leaves the keyword intact for unclassified names.
    let mut guards = BTreeMap::new();
    let mut broad_hosts = Vec::new();
    for (url, (owner, broad, mut excluded)) in patterns {
        if !broad.is_empty() {
            let re = regex::RegexBuilder::new(&broad.join("|"))
                .case_insensitive(true)
                .build()
                .map_err(|e| e.to_string())?;
            for (&other, entries) in &domains {
                if other == owner {
                    continue;
                }
                for &entry in entries {
                    let mut fields = entry.split(',');
                    let kind = fields.next().unwrap();
                    let host = fields.next().unwrap();
                    if re.is_match(host) || (other == "pcdn" && kind == "DOMAIN-SUFFIX") {
                        excluded.insert(format!("{kind},{host}"));
                    }
                }
            }
            broad_hosts.push(re);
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
    groups.insert("ports", ports.into_iter().collect());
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
    for row in &groups["pcdn"] {
        let mut fields = row.split(',');
        if fields.next() == Some("DOMAIN-SUFFIX") {
            suffixes.insert(fields.next().unwrap());
        } else {
            exact.insert(fields.next().unwrap());
        }
    }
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
    let mut priority = String::new();
    let mut rules = String::new();
    let mut scripts = String::new();
    for (name, ordinary) in &groups {
        let mut lines = actions
            .remove(*name)
            .unwrap_or_default()
            .0
            .into_values()
            .collect::<Vec<_>>();
        let replaced: HashSet<_> = lines
            .iter()
            .filter_map(|row| {
                row.split_once(",REJECT-")
                    .map(|(matcher, _)| matcher.to_owned())
            })
            .collect();
        lines.extend(
            ordinary
                .iter()
                .filter(|row| {
                    !row.split_once(",REJECT,")
                        .is_some_and(|(matcher, _)| replaced.contains(matcher))
                })
                .cloned(),
        );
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
            let guard = if fields[0] == "DOMAIN-SUFFIX" {
                masks.get(fields[1])
            } else {
                guards.get(fields[1])
            }
            .map(String::as_str)
            .unwrap_or("");
            let output = if policy == "REJECT" {
                &mut rules
            } else {
                &mut priority
            };
            output.push_str(&format!(
                "AND,(({}){guard},(SCRIPT,{hook})),{policy}\n",
                fields.join(",")
            ));
        }
    }
    let rules = priority + &rules;
    let gated = |host: &str| {
        let host = host.split(':').next().unwrap();
        !host.starts_with('-')
            && (exact.contains(host)
                || crate::dns_name::ancestors(host).any(|parent| suffixes.contains(parent))
                || (!host.contains(['*', '?']) && broad_hosts.iter().any(|re| re.is_match(host))))
    };
    let native = native_layer(&classic, false, &drop_nets, &gated_urls, &gated)?;
    for (name, layer) in [
        ("Studio-Full", native.clone()),
        (
            "Studio-Lite",
            native_layer(&classic, true, &drop_nets, &gated_urls, &gated)?,
        ),
    ] {
        module(
            root,
            name,
            &format!(
                "#!requirement=CORE_VERSION>=6011000\n#!arguments-desc=只与 Rules 主模块配合，不叠加其他扩展。\\n网页切换 Rules 可停用扩展，分类选项不改变模式。\n# Notices: rulesets/Sources/licenses/README.md\n{}",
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
#!arguments-desc=本机控制台：https://promax.studio.invalid/（需信任 Surge MITM）\n系统代理也可打开 http://promax.studio.invalid/\nHubMode: Rules（默认）仅分类，Full 加载原生处理。\n全选仅勾选 11 类。分类开关不切换模式。\nFull 另有脚本、复写、MITM 和 IP Rewrite。\n若要网页切换模式，选 Rules 并安装 Full 扩展。\n使用内置 Full 时无需扩展。勿叠加旧版 PROMAX。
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
    fn explicit_actions_only_refine_existing_enabled_targets() {
        let classic = "DOMAIN,ad.fixture.test,REJECT-DROP,extended-matching,pre-matching\nDOMAIN-SUFFIX,peer.test,REJECT-NO-DROP\nDOMAIN,unowned.test,REJECT-DROP";
        let domains = BTreeMap::from([
            ("ads", vec!["DOMAIN-SUFFIX,fixture.test"]),
            ("security", vec!["DOMAIN,ad.fixture.test"]),
            ("apps", vec!["DOMAIN,only.peer.test"]),
        ]);
        let nested = BTreeMap::from([("fixture.test", vec!["ad.fixture.test"])]);
        let policies = scoped_actions(classic, &domains, &nested, &mut BTreeMap::new()).unwrap();
        assert!(policies["ads"].0.is_empty());
        for (owner, expected) in [
            ("security", "DOMAIN,ad.fixture.test,REJECT-DROP"),
            ("apps", "DOMAIN,only.peer.test,REJECT-NO-DROP"),
        ] {
            assert_eq!(policies[owner].0.len(), 1);
            assert!(
                policies[owner]
                    .0
                    .values()
                    .next()
                    .unwrap()
                    .starts_with(expected)
            );
        }
    }

    #[test]
    fn scope_is_label_bounded_and_never_demotes_threat_intel() {
        let reference = HashSet::from(["dns.jd.com"]);
        for host in [
            "dns.jd.com",
            "httpdns.alicdn.com",
            "httpdns-sc.aliyuncs.com",
        ] {
            assert_eq!(scoped_owner("ads", host, &reference), "security");
            assert_eq!(scoped_owner("intel", host, &reference), "intel");
        }
        for host in [
            "dns.jd.com.example.org",
            "nothttpdns.example.org",
            "analytics-login.example.org",
        ] {
            assert_eq!(scoped_owner("apps", host, &reference), "apps");
        }
        assert_eq!(
            scoped_owner("apps", "analytics.tuhu.com", &reference),
            "privacy"
        );
    }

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
