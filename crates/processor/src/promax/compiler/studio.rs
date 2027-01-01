use super::{CatalogJson, DomainActions, audit::Partitions};
use crate::filesystem::read_public_bounded;
use crate::promax::artifact::{ArtifactKind, GeneratedArtifact, publish_generated_artifacts};
use crate::promax::rule::{RuleKind, SurgeRule};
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

// The Classic keywords are not DNS boundaries. Restrict them to the pull
// host family: a name ending in ".com.example" must not inherit this policy.
// A withdrawn source row withdraws its projection on the next compilation.
fn peer_wildcards(classic: &str) -> Result<BTreeSet<String>, String> {
    let mut patterns = BTreeSet::new();
    for line in classic.lines() {
        let mut parts = line.splitn(3, ',');
        let (Some(kind), Some(host), Some(options)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let pattern = match (kind, host) {
            (
                "DOMAIN-WILDCARD",
                "p2p-*.douyucdn.cn"
                | "p2pchunk-*.douyucdn.cn"
                | "dyp2p-*.douyucdn.cn"
                | "p2plive-*.douyucdn.cn",
            ) => host.to_owned(),
            ("DOMAIN-KEYWORD", "-p2p.pull.yximgs.com" | "-p2p-v2.pull.yximgs.com") => {
                format!("*{host}")
            }
            _ => continue,
        };
        if options != "REJECT-NO-DROP,extended-matching,pre-matching" {
            return Err("review changed Classic peer verdict or options".into());
        }
        patterns.insert(pattern);
    }
    Ok(patterns)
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
                format!("{kind},{host},REJECT,extended-matching")
            })
            .collect()
    }
}

const LAYERS: [&str; 11] = [
    "apps", "ads", "pcdn", "privacy", "tracking", "security", "intel", "drop", "ports", "anti",
    "ultimate",
];

// Build a native condition at the original policy position. No request-time script.
fn studio_rule(owner: &str, terms: &str, action: &str) -> Result<String, String> {
    use crate::promax::validation::take_logical_group;
    let index = LAYERS
        .iter()
        .position(|id| *id == owner)
        .ok_or("unknown Studio category")?;
    if !matches!(action, "REJECT" | "REJECT-DROP" | "REJECT-NO-DROP")
        || terms.contains("SCRIPT,")
        || terms.contains("pre-matching")
    {
        return Err("unsupported Studio snapshot predicate".into());
    }
    let (term, rest) = take_logical_group(terms).ok_or("invalid Studio scope")?;
    let rule = if rest.starts_with(",(") {
        format!("AND,({terms}),{action}")
    } else if !rest.is_empty() {
        return Err("invalid Studio condition boundary".into());
    } else if term.starts_with("OR,") {
        format!("{term},{action}")
    } else {
        // A single matcher cannot be wrapped in a one-operand AND. Its
        // policy precedes options such as extended-matching and no-resolve.
        let (kind, fields) = term.split_once(',').ok_or("missing Studio value")?;
        if !matches!(
            kind,
            "DOMAIN"
                | "DOMAIN-SUFFIX"
                | "DOMAIN-WILDCARD"
                | "RULE-SET"
                | "IN-PORT"
                | "DEST-PORT"
                | "URL-REGEX"
        ) || fields.contains(['(', ')', '"'])
        {
            return Err("unsupported Studio leaf".into());
        }
        let value = fields.split(',').next().unwrap();
        // Use the early phase only on
        // native leaves with the same standalone policy, never on other
        // port actions, URL conditions or mixed rule sets.
        let phase = match (owner, kind, action) {
            ("ports", "DEST-PORT", "REJECT") | ("pcdn", "DOMAIN-WILDCARD", "REJECT-NO-DROP") => {
                ",pre-matching"
            }
            _ => "",
        };
        format!("{kind},{value},{action}{}{phase}", &fields[value.len()..])
    };
    let after = LAYERS.len() - index - 1;
    let condition = format!("'{{{{{{HubRules}}}}}}' MATCHES '^N[01]{{{index}}}1[01]{{{after}}}$'");
    Ok(format!(
        r#"#!REQUIREMENT "{condition}" {rule}
"#
    ))
}

fn module(root: &Path, name: &str, body: &str, out: &mut Vec<GeneratedArtifact>) {
    let now = crate::publication_now();
    let date = now.strftime("%Y.%m.%d");
    let timestamp = now.strftime("%Y-%m-%d %H:%M:%S");
    let desc = match name {
        "Studio" => {
            "PROMAX Studio · 订阅即生效。默认全部基础分类；原生参数可自定义，精细分类可选本机模块。旧 Setup / Web 需手动改为 N 参数。"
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
        } else if section.is_empty() {
            continue;
        } else if section == "[Rule]" {
            let Some(kind) = RuleKind::ip_matcher(line) else {
                continue;
            };
            // ASN and country are native IP predicates, not CIDRs. Keep their
            // no-resolve and phase options without treating an ASN as an address.
            if matches!(kind, RuleKind::IpAsn | RuleKind::GeoIp) {
                let rule = SurgeRule::parse(line).map_err(|err| err.to_string())?;
                if !rule.options.iter().any(|option| option == "NO-RESOLVE")
                    || !matches!(
                        rule.policy.as_deref(),
                        Some("REJECT" | "REJECT-DROP" | "REJECT-NO-DROP")
                    )
                {
                    return Err("unsafe Studio IP predicate".into());
                }
                native.push_str(line);
                native.push('\n');
                continue;
            }
        }
        if let Some(hosts) = line.strip_prefix("hostname = %APPEND% ") {
            let kept = hosts
                .split(',')
                .map(str::trim)
                // The only remaining infoAdviseService mock already has an
                // exact host. The wildcard would recapture the gated sibling.
                .filter(|host| *host != "emdcad*.eastmoney.com" && !gated(host))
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
        // These two Classic mocks also match the gated requests above via
        // alternatives or a host regex. Do not serve a blank response to
        // arbitrary brokerage hosts or an image in place of account data.
        if section == "[Map Local]" {
            let pattern = crate::promax::safety::functional_request_pattern(line);
            match pattern.trim_matches('"').replace(r"\/", "/").as_str() {
                r"^https?://[a-z]+\.eastmoney\.com/infoService/" => continue,
                r"^https?://m\.client\.10010\.com/mobileService/(activity|customer)/(accountListData|get_client_adv|get_startadv)" =>
                {
                    native.push_str(&line.replacen("(accountListData|", "(", 1));
                    native.push('\n');
                    continue;
                }
                _ => {}
            }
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

// Sukka reject-drop (Privacy). Only the reviewed apex is in scope.
// Replacing the Classic suffix in action 00 would mask a second authority
// even with Privacy off. Keep the tier intact and defer this exact match.
fn privacy_endpoint(classic: &str, covered: &impl Fn(&str) -> bool) -> Option<&'static str> {
    const HOST: &str = "femetrics.qagr.io";
    if covered(HOST) {
        return None;
    }
    let mut rows = classic
        .lines()
        .filter(|s| s.split(',').nth(1) == Some(HOST));
    let row = rows.next()?;
    (rows.next().is_none()
        && row == format!("DOMAIN-SUFFIX,{HOST},REJECT-DROP,extended-matching,pre-matching"))
    .then_some(HOST)
}

// Reviewed Wool endpoints only. A URL predicate is a connection-time decision
// and must never expand the HTTPS interception list or imply a whole-host block.
fn path_owner(pattern: &str) -> Option<&'static str> {
    match pattern {
        r"^https://sch\.line\.me/api/v\d/ads$"
        | r"^https://w\.line\.me/adp/api/ad/v\d/"
        | r"^https://scdn\.line-apps\.com/lan/document/pageEvent/line/ios/" => Some("apps"),
        r"^https?://api-cloudim\.api\.weibo\.com/v1/log/" => Some("privacy"),
        _ => None,
    }
}

fn any_of(terms: &[String]) -> String {
    match terms {
        [only] => only.clone(),
        _ => format!("(OR,({}))", terms.join(",")),
    }
}

// A wildcard can cross dots. Testing only the root of a suffix loses child
// overrides, so let Surge intersect the original pattern with the live scope.
// Coalesce adjacent equal actions without changing Classic's first match.
fn pattern_actions<'a>(
    classic: &'a str,
    assigned: &BTreeSet<String>,
) -> Result<Vec<(Vec<String>, &'a str)>, String> {
    let mut groups: Vec<(&str, Vec<String>)> = Vec::new();
    for row in classic.lines() {
        let mut fields = row.split(',');
        let (
            Some(kind @ ("DOMAIN" | "DOMAIN-SUFFIX" | "DOMAIN-WILDCARD" | "DOMAIN-KEYWORD")),
            Some(host),
            Some(action @ ("REJECT-DROP" | "REJECT-NO-DROP")),
        ) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        if host.is_empty() || host.contains(['(', ')']) {
            return Err("invalid Studio action pattern".into());
        }
        // An exact owner does not consume a Classic suffix. A child can
        // still be in scope through a keyword or wildcard in another shard.
        if assigned.contains(&format!("{kind},{host}")) {
            continue;
        }
        let rule = format!("{kind},{host}");
        if let Some((last, rules)) = groups.last_mut()
            && *last == action
        {
            rules.push(rule);
        } else {
            groups.push((action, vec![rule]));
        }
    }
    Ok(groups
        .into_iter()
        .map(|(action, rules)| (rules, action))
        .collect())
}

// A RULE-SET is an OR of its typed matchers. Combine only unions of the
// existing deferred tiers, never the explicit owner scope (action 00).
// Keep the original first-match order, phase, options, and per-owner switches.
// If future inputs exceed the inline format's bounds, retain the old checks.
fn action_layout(
    assigned: &BTreeSet<String>,
    patterns: &[(Vec<String>, &str)],
) -> (String, Vec<String>, String) {
    use crate::promax::inline::{MAX_GROUP_ROWS, studio_group, studio_reference};
    use std::fmt::Write as _;

    let mut sets = String::new();
    let mut explicit = String::new();
    if !assigned.is_empty() {
        sets.push_str(&studio_group(
            0,
            &assigned.iter().cloned().collect::<Vec<_>>(),
        ));
        explicit = format!(",(NOT,({}))", studio_reference(0));
    }
    let mut earlier = explicit.clone();
    let mut prefix = BTreeSet::new();
    let mut extras = BTreeMap::new();
    let mut checks = Vec::with_capacity(patterns.len());
    for (index, (terms, _)) in patterns.iter().enumerate() {
        let tier = index + 1;
        sets.push_str(&studio_group(tier, terms));
        let predicate = studio_reference(tier);
        let union_id = patterns.len() + tier;
        if index >= 2 && union_id <= 99 && prefix.len() <= MAX_GROUP_ROWS {
            extras.insert(union_id, prefix.iter().cloned().collect::<Vec<_>>());
            checks.push(format!(
                "{predicate}{explicit},(NOT,({}))",
                studio_reference(union_id)
            ));
        } else {
            checks.push(format!("{predicate}{earlier}"));
        }
        let _ = write!(earlier, ",(NOT,({predicate}))");
        prefix.extend(terms.iter().cloned());
    }
    let mut ordinary = String::new();
    if !patterns.is_empty() {
        let union_id = patterns.len() + 1;
        let deferred = if patterns.len() > 1 && union_id <= 99 && prefix.len() <= MAX_GROUP_ROWS {
            extras.insert(union_id, prefix.into_iter().collect::<Vec<_>>());
            studio_reference(union_id)
        } else {
            any_of(
                &(1..=patterns.len())
                    .map(studio_reference)
                    .collect::<Vec<_>>(),
            )
        };
        ordinary = if assigned.is_empty() {
            format!(",(NOT,({deferred}))")
        } else {
            // A second hostname (SNI or HTTP Host) may have an unrelated
            // explicit verdict. Never use it to disable this entire owner.
            format!(",(OR,({},(NOT,({deferred}))))", studio_reference(0))
        };
    }
    for (id, rows) in extras {
        sets.push_str(&studio_group(id, &rows));
    }
    (sets, checks, ordinary)
}

// A disabled or failing switch must not get a second vote on a parent
// suffix, or retry as plain REJECT. Subtract only the more specific rows.
fn exclude_children(assigned: &BTreeSet<String>, masks: &mut BTreeMap<String, String>) {
    for child in assigned {
        let (kind, host) = child.split_once(',').unwrap();
        for parent in crate::dns_name::ancestors(host) {
            if (kind == "DOMAIN" || host != parent)
                && assigned.contains(&format!("DOMAIN-SUFFIX,{parent}"))
            {
                let skip = format!(",(NOT,(({child},extended-matching)))");
                let mask = masks.entry(parent.into()).or_default();
                if !mask.contains(&skip) {
                    mask.push_str(&skip);
                }
            }
        }
    }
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

// Studio projects only live rows already owned by Studio. A NOT on an entire
// extended matcher could suppress a different authority (e.g. SNI).
#[derive(Default)]
struct Purposes {
    live: BTreeMap<String, (String, bool)>,
    typed: BTreeMap<String, BTreeMap<String, String>>,
    counts: BTreeMap<String, BTreeMap<String, usize>>,
    slices: BTreeMap<String, (String, String, String)>,
    reviewed: BTreeMap<String, &'static str>,
    manifest: BTreeSet<String>,
}

impl Purposes {
    fn load(root: &Path) -> Result<Self, String> {
        let mut data = Self::default();
        for label in [
            "Delivery",
            "Measurement",
            "HTTPDNS",
            "Threat",
            "Popup",
            "Device",
            "Analytics",
            "GamePeer",
            "Stun",
        ] {
            let path = root.join(format!("rulesets/Studio/Purpose/{label}.list"));
            let body = read_public_bounded(root, &path, 12 * 1024 * 1024)?;
            for row in body
                .lines()
                .filter(|s| !s.is_empty() && !s.starts_with('#'))
            {
                if data.reviewed.insert(row.to_owned(), label).is_some() {
                    return Err(format!("duplicate Studio purpose: {row}"));
                }
            }
        }
        let path = root.join("rulesets/Studio/Purpose/review.tsv");
        let raw = read_public_bounded(root, &path, 12 * 1024 * 1024)?;
        for line in raw.lines().filter(|line| !line.starts_with('#')) {
            let mut fields = line.split('\t');
            let (Some(owner), Some(parent), Some(id), Some(row), Some(_), None) = (
                fields.next(),
                fields.next(),
                fields.next(),
                fields.next(),
                fields.next(),
                fields.next(),
            ) else {
                return Err("invalid Studio evidence".into());
            };
            if !matches!(parent, "Threat" | "Other")
                || id.is_empty()
                || id == "Pending"
                || !id.bytes().all(|b| b.is_ascii_alphabetic())
                || data
                    .slices
                    .insert(row.into(), (owner.into(), parent.into(), id.into()))
                    .is_some()
            {
                return Err(format!("invalid Studio slice: {row}"));
            }
        }
        let raw = read_public_bounded(
            root,
            &root.join(super::studio_live::INDEX),
            24 * 1024 * 1024,
        )?;
        let review = read_public_bounded(
            root,
            &root.join("rulesets/Studio/Purpose/typed-review.tsv"),
            256 * 1024,
        )?;
        data.load_typed(&review, &raw)?;
        for line in raw.lines().filter(|s| !s.starts_with('#')) {
            let mut f = line.split('\t');
            let (Some(host), Some(id), Some(source), None) =
                (f.next(), f.next(), f.next(), f.next())
            else {
                return Err("invalid Studio live row".into());
            };
            if (!super::studio_live::IDS.contains(&id) && id != "Conflict")
                || !crate::dns_name::is_dotted_ascii_host(host)
                || data
                    .live
                    .insert(
                        host.into(),
                        (
                            id.into(),
                            source.split(',').any(|s| s.starts_with("other_")),
                        ),
                    )
                    .is_some()
            {
                return Err("invalid Studio live evidence".into());
            }
        }
        Ok(data)
    }

    // P4 Pending is a compatibility provider. A local file uses either
    // that provider or its selected P5 children, never both.
    // Review records certify one exact typed matcher against an immutable
    // upstream revision. A changed/missing feed withdraws the assignment.
    fn load_typed(&mut self, review: &str, live: &str) -> Result<(), String> {
        let hashes: HashSet<_> = live
            .lines()
            .filter_map(|line| line.strip_prefix("# ")?.split_once(' '))
            .collect();
        let mut seen = HashSet::new();
        for line in review
            .lines()
            .filter(|s| !s.is_empty() && !s.starts_with('#'))
        {
            let fields: Vec<_> = line.split('\t').collect();
            let [base, row, feed, original, dns, hash] = fields.as_slice() else {
                return Err("invalid typed review".into());
            };
            if !base.starts_with("Other_AdBlock_Advertising_")
                || !base.ends_with(".list")
                || !row.strip_prefix("DOMAIN-WILDCARD,").is_some_and(|expr| {
                    expr.contains('*')
                        && expr.bytes().all(|b| {
                            b.is_ascii_lowercase() || b.is_ascii_digit() || b".*-".contains(&b)
                        })
                })
                || ![original, dns]
                    .iter()
                    .all(|n| n.parse::<usize>().is_ok_and(|i| i > 0))
                || hash.len() != 64
                || !hash.bytes().all(|b| b.is_ascii_hexdigit())
                || !seen.insert((*base, *row))
            {
                return Err("invalid or duplicate typed evidence".into());
            }
            let id = match *feed {
                "cad" => "CnameAd",
                "agtrack" | "agtrack1" => "Analytics",
                "mobile" | "cnfirst" => "Delivery",
                _ => return Err("unsupported typed evidence feed".into()),
            };
            if hashes.contains(&(*feed, *hash)) {
                self.typed
                    .entry((*base).into())
                    .or_default()
                    .insert((*row).into(), id.into());
            }
        }
        Ok(())
    }

    fn rolling(
        &mut self,
        root: &Path,
        base: &str,
        rows: &[&str],
        out: &mut Vec<GeneratedArtifact>,
    ) {
        let mut parts = BTreeMap::<&str, Vec<&str>>::new();
        let eligible = base.starts_with("Other_AdBlock_Advertising_")
            || base.starts_with("Other_AdBlock_Privacy_");
        let counts = self.counts.entry(base.into()).or_default();
        for &row in rows {
            let label = match row.split_once(',') {
                Some(("DOMAIN" | "DOMAIN-SUFFIX", host)) => self
                    .live
                    .get(host)
                    .filter(|(_, ordinary_only)| !*ordinary_only || eligible)
                    .map_or("Pending", |(id, _)| id.as_str()),
                Some(("DOMAIN-WILDCARD", _)) => self
                    .typed
                    .get(base)
                    .and_then(|m| m.get(row))
                    .map_or("Pending", String::as_str),
                _ => "Pending",
            };
            *counts.entry(label.into()).or_default() += 1;
            parts
                .entry(if label == "Conflict" {
                    "Pending"
                } else {
                    label
                })
                .or_default()
                .push(row);
        }
        let split = parts.len() > 1;
        if split || !parts.contains_key("Pending") {
            let ids = parts
                .keys()
                .map(|id| id.to_string())
                .collect::<Vec<_>>()
                .join(",");
            self.manifest.insert(format!("# StudioLive {base} {ids}"));
        }
        for (id, part) in parts {
            let target = root.join(format!("rulesets/Studio/Purpose/P5{id}_{base}"));
            // A saved partial export may still reference the sole surviving child.
            if split || target.is_file() {
                out.push(GeneratedArtifact {
                    target,
                    content: format!(
                        "# Studio live: {id}\n# Total Rules: {}\n{}\n",
                        part.len(),
                        part.join("\n")
                    ),
                    kind: ArtifactKind::ExternalRuleset,
                });
            }
        }
    }

    fn finish_live(&self, root: &Path, out: &mut Vec<GeneratedArtifact>) -> Result<(), String> {
        let dir = root.join("rulesets/Studio/Purpose");
        let current: HashSet<_> = out.iter().map(|a| a.target.clone()).collect();
        // A retired URL may still be referenced by a saved local module.
        // Leave a valid empty provider, never the last nonempty reject list.
        for entry in std::fs::read_dir(&dir).map_err(|e| e.to_string())? {
            let path = entry.map_err(|e| e.to_string())?.path();
            if !current.contains(&path)
                && path.file_name().and_then(|s| s.to_str()).is_some_and(|n| {
                    n.ends_with(".list")
                        && n.split_once("_AdBlock_").is_some_and(|(id, _)| {
                            matches!(
                                id,
                                "Other"
                                    | "Threat"
                                    | "HTTPDNS"
                                    | "Delivery"
                                    | "Measurement"
                                    | "Device"
                                    | "Popup"
                                    | "Analytics"
                            ) || id.starts_with("P4")
                                || id.starts_with("P5")
                        })
                })
            {
                out.push(GeneratedArtifact {
                    target: path,
                    content: "# Studio live retired\n# Total Rules: 0\n".into(),
                    kind: ArtifactKind::ExternalRuleset,
                });
            }
        }
        out.push(GeneratedArtifact {
            target: dir.join("live.json"),
            content: format!(
                "{}\n",
                serde_json::to_string_pretty(&self.counts).map_err(|e| e.to_string())?
            ),
            kind: ArtifactKind::Metadata,
        });
        Ok(())
    }

    // Keep P3 providers intact for previously exported local modules. Only a
    // partial selection uses the narrower files, never both copies at once.
    fn slice(
        &mut self,
        root: &Path,
        owner: &str,
        parent: &str,
        name: &str,
        rows: &[&str],
        out: &mut Vec<GeneratedArtifact>,
    ) {
        if !matches!(parent, "Other" | "Threat") {
            return;
        }
        let mut parts = BTreeMap::<String, Vec<&str>>::new();
        for &row in rows {
            let id = self
                .slices
                .get(row)
                .filter(|(o, p, _)| o == owner && p == parent)
                .map_or("Pending", |(_, _, id)| id.as_str());
            parts.entry(id.to_owned()).or_default().push(row);
        }
        if let Some(pending) = parts.get("Pending") {
            self.rolling(root, &format!("{parent}_{name}"), pending, out);
        }
        let split = parts.len() > 1;
        if split || !parts.contains_key("Pending") {
            let ids = parts
                .keys()
                .map(|id| id.to_string())
                .collect::<Vec<_>>()
                .join(",");
            self.manifest
                .insert(format!("# StudioSlice {parent}_{name} {ids}"));
        }
        for (id, part) in parts {
            let target = root.join(format!("rulesets/Studio/Purpose/P4{id}_{parent}_{name}"));
            // A saved partial export may still reference the sole surviving child.
            if split || target.is_file() {
                out.push(GeneratedArtifact {
                    target,
                    content: format!(
                        "# Studio slice: {id}\n# Total Rules: {}\n{}\n",
                        part.len(),
                        part.join("\n")
                    ),
                    kind: ArtifactKind::ExternalRuleset,
                });
            }
        }
    }

    fn label(&self, owner: &str, row: &str) -> &'static str {
        match (owner, self.reviewed.get(row).copied()) {
            ("security" | "anti" | "ultimate" | "ads", Some("HTTPDNS")) => "HTTPDNS",
            ("privacy" | "anti" | "ultimate", Some("Delivery")) => "Delivery",
            ("ads" | "anti" | "ultimate", Some("Measurement")) => "Measurement",
            ("ads" | "privacy" | "security" | "anti" | "ultimate", Some("Threat")) => "Threat",
            ("ads" | "privacy" | "security" | "ultimate", Some("Popup")) => "Popup",
            ("ads" | "privacy" | "anti" | "ultimate", Some("Device")) => "Device",
            ("ads" | "privacy" | "ultimate", Some("Analytics")) => "Analytics",
            ("pcdn", Some("GamePeer")) => "GamePeer",
            ("pcdn", Some("Stun")) => "Stun",
            _ => "Other",
        }
    }

    fn project(
        &mut self,
        root: &Path,
        owner: &str,
        file: &str,
        rows: &[&str],
        out: &mut Vec<GeneratedArtifact>,
    ) {
        if !matches!(owner, "security" | "privacy" | "ads" | "anti" | "ultimate") {
            return;
        }
        let mut split = BTreeMap::<_, Vec<_>>::new();
        for &row in rows {
            split.entry(self.label(owner, row)).or_default().push(row);
        }
        let name = file.rsplit('/').next().unwrap();
        let labels = split.keys().copied().collect::<Vec<_>>().join(",");
        self.manifest
            .insert(format!("# StudioPart {name} {labels}"));
        let divided = split.len() > 1;
        for (label, part) in split {
            let target = root.join(format!("rulesets/Studio/Purpose/{label}_{name}"));
            // A never-split provider has no historic child URL to maintain.
            if divided || target.is_file() {
                self.slice(root, owner, label, name, &part, out);
                out.push(GeneratedArtifact {
                    target,
                    content: format!(
                        "# Studio partition: {label}\n# Total Rules: {}\n{}\n",
                        part.len(),
                        part.join("\n")
                    ),
                    kind: ArtifactKind::ExternalRuleset,
                });
            }
        }
    }

    // An explicit DROP below a live suffix must move with that suffix.
    // Only consider the owning provider; an identical name on a second
    // authority must never change an unrelated policy.
    fn refinements(&mut self, owner: &str, rows: &[&str], actions: &DomainActions) {
        let children: Vec<_> = actions
            .0
            .values()
            .filter_map(|s| {
                let (term, _) = s.split_once(",REJECT-")?;
                let (kind, host) = term.split_once(',')?;
                matches!(kind, "DOMAIN" | "DOMAIN-SUFFIX").then_some((term, host))
            })
            .collect();
        if children.is_empty() {
            return;
        }
        let ancestors: HashSet<_> = children
            .iter()
            .flat_map(|(_, h)| crate::dns_name::ancestors(h))
            .collect();
        let live: HashSet<_> = rows
            .iter()
            .filter_map(|r| r.strip_prefix("DOMAIN-SUFFIX,"))
            .filter(|h| ancestors.contains(h))
            .collect();
        for (term, host) in children {
            if let Some(parent) = crate::dns_name::ancestors(host).find(|h| live.contains(h)) {
                let label = self.label(owner, &format!("DOMAIN-SUFFIX,{parent}"));
                if label != "Other" {
                    self.manifest
                        .insert(format!("# StudioLeaf {owner} {term} {label}"));
                }
            }
        }
    }

    fn inline(&mut self, owner: &str, rows: &[String]) {
        for row in rows {
            if let Some((term, _)) = row.split_once(",REJECT") {
                let label = self.label(owner, term);
                if label != "Other" {
                    self.manifest
                        .insert(format!("# StudioLeaf {owner} {term} {label}"));
                }
            }
        }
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
    let mut purposes = Purposes::load(root)?;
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
    let explicit_wildcards: HashSet<_> = classic
        .lines()
        .filter_map(|line| {
            let mut f = line.split(',');
            match (f.next(), f.next(), f.next()) {
                (Some("DOMAIN-WILDCARD"), Some(host), Some("REJECT-DROP" | "REJECT-NO-DROP")) => {
                    Some(host)
                }
                _ => None,
            }
        })
        .collect();
    let wildcards = peer_wildcards(&classic)?;
    let pull_tails: Vec<_> = wildcards
        .iter()
        .filter_map(|p| p.strip_prefix('*'))
        .collect();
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
                    // Preserve the original standalone SYN phase.
                    let phase = if crate::promax::matching::eligible(base) {
                        ",pre-matching"
                    } else {
                        ""
                    };
                    ports.insert(format!("{base},REJECT{phase}"));
                    return false;
                }
                if let Some(url) = base.strip_prefix("URL-REGEX,") {
                    gated_urls.insert(url.replace(r"\/", "/"));
                }
                let Some((kind @ ("DOMAIN" | "DOMAIN-SUFFIX"), host)) = base.split_once(',') else {
                    return true;
                };
                // '*' includes dots, so the reviewed wildcard covers both
                // the apex and all descendants of a matching provider row.
                // Split the data here. A NOT on extended-matching could let
                // a second authority suppress an unrelated threat verdict.
                if matches!(key, "apps" | "ads" | "anti" | "ultimate")
                    && pull_tails.iter().any(|tail| host.ends_with(tail))
                {
                    return false;
                }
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
        purposes.project(root, key, &file, &kept, &mut out);
        let pre = kept.iter().copied().all(crate::promax::matching::eligible);
        let mut broad = Vec::new();
        let mut tails = BTreeSet::new();
        for row in kept {
            let Some((kind, rest)) = row.split_once(',') else {
                continue;
            };
            let host = rest.split(',').next().unwrap();
            if kind == "DOMAIN-WILDCARD"
                && explicit_wildcards.contains(host)
                && let Some((_, tail)) = host.rsplit_once('*')
                && !tail.is_empty()
                && !tail.contains(['?', '['])
            {
                tails.insert(tail);
            }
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
            patterns.insert(format!("{RAW}/{file}"), (key, broad, tails, excluded));
        }
        groups
            .entry(key)
            .or_default()
            .push(crate::promax::matching::binding(
                &format!("{RAW}/{file}"),
                pre,
            ));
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
    // Peer membership chooses a switch, never an action.
    domains.insert("pcdn", groups["pcdn"].iter().map(String::as_str).collect());
    let mut actions = scoped_actions(&classic, &domains, &nested, &mut masks)?;
    for (&owner, entries) in &domains {
        if let Some(rows) = actions.get(owner) {
            purposes.refinements(owner, entries, rows);
        }
    }
    for host in &wildcards {
        actions
            .entry("pcdn")
            .or_default()
            .insert("DOMAIN-WILDCARD", host, "REJECT-NO-DROP")?;
    }
    // Only mask overlapping hosts in the offending matcher. This never routes
    // traffic DIRECT and leaves the keyword intact for unclassified names.
    let mut guards = BTreeMap::new();
    let mut broad_hosts = Vec::new();
    for (url, (owner, broad, tails, mut excluded)) in patterns {
        let mut specific = String::new();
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
            // A Classic wildcard may match a child even when it misses the
            // suffix apex. Keep this exclusion on that single provider.
            if !tails.is_empty() {
                for (&other, rows) in &actions {
                    if other == owner {
                        continue;
                    }
                    for row in rows.0.values() {
                        if let Some(("DOMAIN-SUFFIX", rest)) = row.split_once(',') {
                            let host = rest.split(',').next().unwrap();
                            if tails.iter().any(|tail| host.ends_with(tail))
                                && !excluded.contains(&format!("DOMAIN-SUFFIX,{host}"))
                            {
                                specific.push_str(&format!(
                                    ",(NOT,((DOMAIN-SUFFIX,{host},extended-matching)))"
                                ));
                            }
                        }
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
            specific.insert_str(0,&format!(",(NOT,((RULE-SET,{RAW}/{path},extended-matching,update-interval=86400,no-resolve)))"));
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
        if !specific.is_empty() {
            guards.insert(url, specific);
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
    purposes.finish_live(root, &mut out)?;
    // CDN caches can ignore query parameters. Publish a new path for each
    // controller, retaining older immutable paths for existing local exports.
    use sha2::{Digest, Sha256};
    let source = "modules/source/scripts/promax-studio.js";
    let code = read_public_bounded(root, &root.join(source), 256 * 1024)?;
    use std::fmt::Write;
    let mut script = String::from("modules/source/scripts/promax-studio-");
    for byte in Sha256::digest(code.as_bytes()) {
        write!(script, "{byte:02x}").unwrap();
    }
    script.push_str(".js");
    let target = root.join(&script);
    if target.try_exists().map_err(|e| e.to_string())?
        && read_public_bounded(root, &target, 256 * 1024)? != code
    {
        return Err("Studio controller digest mismatch".into());
    }
    out.push(GeneratedArtifact {
        target,
        content: code,
        kind: ArtifactKind::Metadata,
    });

    let assigned: BTreeSet<_> = actions
        .values()
        .flat_map(|rows| rows.0.values())
        .filter_map(|row| {
            row.split_once(",REJECT-")
                .map(|(matcher, _)| matcher.to_owned())
        })
        .collect();
    exclude_children(&assigned, &mut masks);
    let patterns = pattern_actions(&classic, &assigned)?;
    let (sets, checks, ordinary_guard) = action_layout(&assigned, &patterns);
    let tiers: Vec<_> = patterns
        .iter()
        .zip(checks)
        .map(|((terms, action), checks)| {
            let standalone = any_of(
                &terms
                    .iter()
                    .map(|term| format!("({term},extended-matching)"))
                    .collect::<Vec<_>>(),
            );
            (checks, standalone, *action)
        })
        .collect();
    let gated = |host: &str| {
        let host = host.split(':').next().unwrap();
        !host.starts_with('-')
            && (exact.contains(host)
                || crate::dns_name::ancestors(host).any(|parent| suffixes.contains(parent))
                || (!host.contains(['*', '?']) && broad_hosts.iter().any(|re| re.is_match(host))))
    };
    let mut exact_tail = String::new();
    let mut url_tail = String::new();
    let mut priority = String::new();
    let mut pattern_priority = vec![String::new(); patterns.len()];
    let mut rules = String::new();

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
        let first_ordinary = lines.len();
        lines.extend(
            ordinary
                .iter()
                .filter(|row| {
                    !row.split_once(",REJECT,")
                        .is_some_and(|(matcher, _)| replaced.contains(matcher))
                })
                .cloned(),
        );
        purposes.inline(name, &lines);
        let mut scopes = Vec::new();
        let mut legacy_scopes = Vec::new();
        let mut connection_scopes = Vec::new();
        for row in &lines {
            let mut fields: Vec<_> = row.split(',').collect();
            let policy = fields.remove(2);
            let pre = fields[0] != "RULE-SET" || fields.contains(&"pre-matching");
            fields.retain(|f| *f != "pre-matching");
            // Reject only if the native matcher AND the user's local switch match.
            let guard = if fields[0] == "DOMAIN-SUFFIX" {
                masks.get(fields[1])
            } else {
                guards.get(fields[1])
            }
            .map(String::as_str)
            .unwrap_or("");
            let matcher = format!("({})", fields.join(","));
            let scope = format!("{matcher}{guard}");
            if policy == "REJECT"
                && *name != "drop"
                && matches!(fields[0], "RULE-SET" | "DOMAIN" | "DOMAIN-SUFFIX")
            {
                // Standalone subscriptions predate Studio's cross-category
                // exclusions. Reuse only the matchers they already fetch.
                if pre {
                    legacy_scopes.push(matcher);
                } else {
                    connection_scopes.push(matcher);
                }
                scopes.push(if guard.is_empty() {
                    scope
                } else {
                    format!("(AND,({scope}))")
                });
                continue;
            }
            let output = if policy == "REJECT" {
                &mut rules
            } else {
                &mut priority
            };
            output.push_str(&studio_rule(name, &scope, policy)?);
        }
        if !scopes.is_empty() {
            let owner = any_of(&scopes);
            let standalone = [(&legacy_scopes, ",pre-matching"), (&connection_scopes, "")]
                .into_iter()
                .filter(|(rows, _)| !rows.is_empty())
                .map(|(rows, flag)| (any_of(rows), flag))
                .collect::<Vec<_>>();
            let mut legacy = Vec::new();
            for ((checks, pattern, action), output) in tiers.iter().zip(&mut pattern_priority) {
                output.push_str(&studio_rule(name, &format!("{checks},{owner}"), action)?);
                // Split the OR by phase. URL/UA/process matchers
                // cannot participate in DNS or SYN decisions.
                for (scope, flag) in &standalone {
                    legacy.push(format!("AND,({pattern},{scope}),{action}{flag}"));
                }
            }
            let mut local = String::new();
            if first_ordinary != 0 {
                let terms = lines[..first_ordinary]
                    .iter()
                    .map(|line| {
                        let (matcher, _) = line.split_once(",REJECT-").unwrap();
                        format!("({matcher},extended-matching)")
                    })
                    .collect::<Vec<_>>();
                local = format!(",(NOT,({}))", any_of(&terms));
            }
            rules.push_str(&studio_rule(
                name,
                &format!("{owner}{local}{ordinary_guard}"),
                "REJECT",
            )?);
            lines.splice(first_ordinary..first_ordinary, legacy);
        }
        if *name == "privacy"
            && let Some(host) = privacy_endpoint(&classic, &gated)
        {
            lines.push(format!("DOMAIN,{host},REJECT-DROP,pre-matching"));
            exact_tail = studio_rule(name, &format!("(DOMAIN,{host})"), "REJECT-DROP")?;
        }
        // Keep these after the ordinary host decisions, as in Classic. Never
        // subscribe a previously gated pattern through a second switch.
        for row in classic.lines().filter(|s| s.starts_with("URL-REGEX,")) {
            let Some((predicate, action)) = row.rsplit_once(',') else {
                continue;
            };
            let pattern = predicate["URL-REGEX,".len()..].replace(r"\/", "/");
            if path_owner(&pattern) != Some(*name) {
                continue;
            }
            if action != "REJECT-DROP" || !gated_urls.insert(pattern) {
                return Err("review Studio URL action or competing owner".into());
            }
            lines.push(row.to_owned());
            url_tail.push_str(&studio_rule(name, &format!("({predicate})"), action)?);
        }
        module(
            root,
            name,
            &format!("[Rule]\n{}", lines.join("\n")),
            &mut out,
        );
    }
    priority.extend(pattern_priority);
    priority.push_str(&rules);
    let rules = priority;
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
    // Classic applies its native IP predicates before the URL decisions.
    // Keep the latter outside the Full/Lite guards so Rules still honors
    // its selected categories without enabling IP handling or MITM.
    let (before, rest) = native
        .split_once("[Rule]\n")
        .ok_or("missing Studio rules")?;
    let (ip_rules, after) = rest.split_once("\n[").ok_or("unterminated Studio rules")?;
    let native = format!("{before}[Rule]\n{rules}{ip_rules}\n{exact_tail}{url_tail}\n[{after}")
        .replacen(hosts, &format!("{hosts}, promax.studio.invalid"), 1)
        .replacen("[Script]\n", &format!(r"[Script]
PROMAX Studio = type=http-request,pattern=^https?://promax\.studio\.invalid/(?:state|apply|mode|resources)?$,requires-body=true,max-size=4096,timeout=10,argument=Native1:{{{{{{HubMode}}}}}}:{{{{{{HubRules}}}}}}:{{{{{{HubSource}}}}}},script-path={RAW}/{script},script-update-interval=86400
"), 1);
    if !native.contains(&rules)
        || !native.contains(&url_tail)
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
#!arguments=HubMode:Rules,HubRules:N11111111111
#!arguments-desc=HubRules: N + 11 位（1 开/0 关），默认 N11111111111。\nHubMode: Rules 仅规则；Full 另启响应处理。\n依次：应用广告、通用广告、PCDN、隐私统计、隐蔽追踪。\n安全、威胁情报、DROP、端口、Anti-AD、Ultimate。\nPCDN/端口可能影响游戏、下载及局域网。\n旧 Setup/Web 改 N 参数；订阅无需导出，勿叠加模块。\n精细分类：https://promax.studio.invalid/（信任 MITM）
# Notices: rulesets/Sources/licenses/README.md

[General]
force-http-engine-hosts = %APPEND% promax.studio.invalid:80
{}

[Host]
promax.studio.invalid = 192.0.2.1

{}",
            purposes.manifest.into_iter().collect::<Vec<_>>().join("\n"),
            format_args!("{}\n{}", native.trim_end(), sets.trim_end())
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
    fn typed_reviews_require_the_original_matcher_owner_and_feed_revision() {
        let base = "Other_AdBlock_Advertising_04.list";
        let row = "DOMAIN-WILDCARD,*.example.test";
        let hash = "a".repeat(64);
        let review = format!("{base}\t{row}\tcad\t6\t4502\t{hash}\n");
        let live = format!("# cad {hash}\n");
        for (index, label) in [
            (&live[..], "CnameAd"),
            ("", "Pending"),
            ("# cad changed", "Pending"),
        ] {
            let mut p = Purposes::default();
            p.load_typed(&review, index).unwrap();
            let rows = [
                row,
                "DOMAIN,example.test",
                "DOMAIN-SUFFIX,example.test",
                "DOMAIN-WILDCARD,*.example.test,extended-matching",
                "DOMAIN-KEYWORD,example.test",
            ];
            p.rolling(Path::new("."), base, &rows, &mut vec![]);
            assert_eq!(
                p.counts[base].get("CnameAd").copied().unwrap_or_default(),
                usize::from(label == "CnameAd")
            );
            let other = "Threat_AdBlock_Advertising_04.list";
            p.rolling(Path::new("."), other, &rows, &mut vec![]);
            assert_eq!(p.counts[other]["Pending"], rows.len());
        }
        assert!(
            Purposes::default()
                .load_typed(&review.repeat(2), &live)
                .is_err()
        );
    }

    #[test]
    fn collapsed_providers_keep_only_surviving_rows_at_each_depth() {
        let root = &std::env::temp_dir().join(format!("studio-collapse-{}", std::process::id()));
        let dir = root.join("rulesets/Studio/Purpose");
        std::fs::create_dir_all(&dir).unwrap();
        let file = "AdBlock_AntiAD.list";
        let names = [
            "Other",
            "P4Pending_Other",
            "P5Mining_Other",
            "Threat",
            "P4Scam_Threat",
            "P5Push_Other",
        ];
        for name in names {
            std::fs::write(dir.join(format!("{name}_{file}")), "DOMAIN,old.test\n").unwrap();
        }
        let mut p = Purposes::default();
        p.live.insert("new.test".into(), ("Mining".into(), false));
        let mut out = Vec::new();
        p.project(root, "anti", file, &["DOMAIN,new.test"], &mut out);
        p.finish_live(root, &mut out).unwrap();
        for (i, name) in names.iter().enumerate() {
            let a = out
                .iter()
                .find(|a| a.target == dir.join(format!("{name}_{file}")))
                .unwrap();
            assert!(!a.content.contains("old.test"));
            assert_eq!(a.content.contains("DOMAIN,new.test"), i < 3);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn supplemental_labels_only_split_ordinary_residuals() {
        let mut p = Purposes::default();
        p.live.insert("a.test".into(), ("CnameTrack".into(), true));
        let mut out = Vec::new();
        for (base, expected) in [
            ("Other_AdBlock_Advertising_01.list", "CnameTrack"),
            ("Other_AdBlock_Privacy_01.list", "CnameTrack"),
            ("Threat_AdBlock_Advertising_01.list", "Pending"),
            ("Other_AdBlock_ThreatIntel_Ultimate_01.list", "Pending"),
            ("Other_AdBlock_AntiAD.list", "Pending"),
            ("Other_AdBlock_Security.list", "Pending"),
        ] {
            p.rolling(Path::new("."), base, &["DOMAIN,a.test"], &mut out);
            assert_eq!(p.counts[base][expected], 1);
        }
    }

    #[test]
    fn live_projection_reclassifies_only_surviving_residual_rows() {
        let root = &std::env::temp_dir().join(format!("p5-studio-{}", std::process::id()));
        std::fs::create_dir(root).unwrap();
        let dir = root.join("rulesets/Studio/Purpose");
        std::fs::create_dir_all(&dir).unwrap();
        let retired = dir.join("P5Mining_Other_AdBlock_AntiAD.list");
        std::fs::write(&retired, "DOMAIN,old.test\n").unwrap();
        let mut p = Purposes::default();
        p.live.insert("new.test".into(), ("Phish".into(), false));
        p.live.insert("old.test".into(), ("Mining".into(), false));
        p.live
            .insert("shared.test".into(), ("Conflict".into(), false));
        p.live.insert("legacy.test".into(), ("Phish".into(), false));
        p.slices.insert(
            "DOMAIN,legacy.test".into(),
            ("anti".into(), "Other".into(), "Device".into()),
        );
        let mut out = Vec::new();
        p.slice(
            root,
            "anti",
            "Other",
            "AdBlock_AntiAD.list",
            &[
                "DOMAIN,new.test",
                "DOMAIN,shared.test",
                "DOMAIN,legacy.test",
            ],
            &mut out,
        );
        p.finish_live(root, &mut out).unwrap();
        let get = |name: &str| {
            &out.iter()
                .find(|a| a.target == dir.join(name))
                .unwrap()
                .content
        };
        assert!(get("P5Mining_Other_AdBlock_AntiAD.list").ends_with("Total Rules: 0\n"));
        assert!(get("P5Phish_Other_AdBlock_AntiAD.list").ends_with("1\nDOMAIN,new.test\n"));
        assert!(get("P5Pending_Other_AdBlock_AntiAD.list").ends_with("1\nDOMAIN,shared.test\n"));
        assert!(get("P4Device_Other_AdBlock_AntiAD.list").ends_with("1\nDOMAIN,legacy.test\n"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn refinements_follow_only_the_live_suffix_and_its_owner() {
        let mut purposes = Purposes::default();
        purposes
            .reviewed
            .insert("DOMAIN-SUFFIX,metrics.example".into(), "Measurement");
        let mut actions = DomainActions::default();
        for name in ["in.metrics.example", "notmetrics.example"] {
            actions.insert("DOMAIN", name, "REJECT-DROP").unwrap();
        }
        purposes.refinements("ultimate", &["DOMAIN,metrics.example"], &actions);
        purposes.refinements("security", &["DOMAIN-SUFFIX,metrics.example"], &actions);
        assert!(purposes.manifest.is_empty());
        purposes.refinements("ultimate", &["DOMAIN-SUFFIX,metrics.example"], &actions);
        assert_eq!(purposes.manifest.len(), 1);
        assert!(
            purposes
                .manifest
                .contains("# StudioLeaf ultimate DOMAIN,in.metrics.example Measurement")
        );
    }

    #[test]
    fn peer_projection_requires_the_reviewed_kind_name_and_action() {
        let line =
            "DOMAIN-KEYWORD,-p2p.pull.yximgs.com,REJECT-NO-DROP,extended-matching,pre-matching";
        assert_eq!(
            peer_wildcards(line).unwrap(),
            BTreeSet::from(["*-p2p.pull.yximgs.com".into()])
        );
        for other in [
            "".into(),
            line.replace("KEYWORD", "SUFFIX"),
            line.replace(".com,", ".com.example,"),
            line.replace("-p2p.", "-cdn."),
            line.replace("yximgs.com", "example.com"),
        ] {
            assert!(peer_wildcards(&other).unwrap().is_empty());
        }
        assert!(peer_wildcards(&line.replace("-NO-DROP", "-DROP")).is_err());
        assert!(peer_wildcards(&line.replace(",pre-matching", "")).is_err());
    }

    #[test]
    fn metrics_projection_requires_one_live_unassigned_drop() {
        let host = "femetrics.qagr.io";
        let row = format!("DOMAIN-SUFFIX,{host},REJECT-DROP,extended-matching,pre-matching");
        assert_eq!(privacy_endpoint(&row, &|_| false), Some(host));
        assert_eq!(privacy_endpoint(&row, &|name| name == host), None);
        for other in [
            String::new(),
            row.replace("REJECT-DROP", "REJECT"),
            row.replace("REJECT-DROP", "REJECT-NO-DROP"),
            format!("{row}\nDOMAIN,{host},REJECT-NO-DROP"),
        ] {
            assert_eq!(privacy_endpoint(&other, &|_| false), None);
        }
    }

    #[test]
    fn native_ip_predicates_preserve_phase_without_new_dns_lookups() {
        let render = |rows: &str| {
            let classic =
                format!("[Rule]\n{rows}\n[Script]\n[MITM]\nhostname = %APPEND% fixture.test\n");
            native_layer(&classic, false, &[], &HashSet::new(), &|_| false)
        };
        let rows =
            "IP-ASN,64512,REJECT,no-resolve,pre-matching\nGEOIP,JP,REJECT-NO-DROP,no-resolve";
        let native = render(&format!("{rows}\nDOMAIN,near.test,REJECT")).unwrap();
        assert!(native.contains(rows));
        assert!(!native.contains("near.test"));
        for unsafe_row in [
            "IP-ASN,64512,REJECT",
            "GEOIP,JP,DIRECT,no-resolve",
            "IP-ASN,abc,REJECT,no-resolve",
        ] {
            assert!(render(unsafe_row).is_err());
        }
    }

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
    fn pattern_actions_coalesce_only_adjacent_equal_verdicts() {
        let actions = pattern_actions(
            concat!(
                "DOMAIN-WILDCARD,edge-*.cdn.test,REJECT-DROP,extended-matching,pre-matching\n",
                "DOMAIN-KEYWORD,-peer-,REJECT-DROP\n",
                "DOMAIN-KEYWORD,cdn,REJECT\n",
                "DOMAIN-WILDCARD,x[01]?.cdn.test,REJECT-NO-DROP\n",
                "DOMAIN-KEYWORD,suffix,REJECT-DROP\n",
            ),
            &BTreeSet::new(),
        )
        .unwrap();
        assert_eq!(actions.len(), 3);
        assert_eq!(
            actions[0].0,
            ["DOMAIN-WILDCARD,edge-*.cdn.test", "DOMAIN-KEYWORD,-peer-"]
        );
        assert_eq!(actions[1].0, ["DOMAIN-WILDCARD,x[01]?.cdn.test"]);
        assert_eq!(actions[1].1, "REJECT-NO-DROP");
        assert_eq!(actions[2].1, "REJECT-DROP");
        assert!(pattern_actions("DOMAIN-KEYWORD,bad),REJECT-DROP", &BTreeSet::new()).is_err());
    }

    #[test]
    fn action_layout_unions_only_deferred_tiers_and_preserves_precedence() {
        use crate::promax::inline::studio_reference as reference;
        let assigned = BTreeSet::from(["DOMAIN,explicit.test".to_owned()]);
        let patterns = vec![
            (vec!["DOMAIN-SUFFIX,first.test".into()], "REJECT-DROP"),
            (vec!["DOMAIN,second.test".into()], "REJECT-NO-DROP"),
            (vec!["DOMAIN-WILDCARD,x*.third.test".into()], "REJECT-DROP"),
            (vec!["DOMAIN-KEYWORD,-last-".into()], "REJECT-NO-DROP"),
        ];
        let (groups, checks, ordinary) = action_layout(&assigned, &patterns);
        assert_eq!(
            checks[0],
            format!("{},(NOT,({}))", reference(1), reference(0))
        );
        assert_eq!(
            checks[1],
            format!(
                "{},(NOT,({})),(NOT,({}))",
                reference(2),
                reference(0),
                reference(1)
            )
        );
        assert_eq!(
            checks[2],
            format!(
                "{},(NOT,({})),(NOT,({}))",
                reference(3),
                reference(0),
                reference(7)
            )
        );
        assert_eq!(
            checks[3],
            format!(
                "{},(NOT,({})),(NOT,({}))",
                reference(4),
                reference(0),
                reference(8)
            )
        );
        assert_eq!(
            ordinary,
            format!(",(OR,({},(NOT,({}))))", reference(0), reference(5))
        );
        let contents = |id| {
            let header = format!("[Ruleset Script Hub Studio action {id:02}]\n");
            groups
                .split_once(&header)
                .unwrap()
                .1
                .split("\n[Ruleset ")
                .next()
                .unwrap()
                .trim()
        };
        assert_eq!(contents(0), "DOMAIN,explicit.test");
        assert_eq!(contents(7), "DOMAIN,second.test\nDOMAIN-SUFFIX,first.test");
        assert_eq!(
            contents(8),
            "DOMAIN,second.test\nDOMAIN-SUFFIX,first.test\nDOMAIN-WILDCARD,x*.third.test"
        );
        assert_eq!(
            contents(5),
            "DOMAIN,second.test\nDOMAIN-KEYWORD,-last-\nDOMAIN-SUFFIX,first.test\nDOMAIN-WILDCARD,x*.third.test"
        );
        let (_, _, no_explicit) = action_layout(&BTreeSet::new(), &patterns);
        assert_eq!(no_explicit, format!(",(NOT,({}))", reference(5)));
        assert_eq!(
            action_layout(&BTreeSet::new(), &[]),
            (String::new(), Vec::new(), String::new())
        );
    }

    #[test]
    fn action_layout_keeps_original_guards_when_union_exceeds_bounds() {
        use crate::promax::inline::studio_reference as reference;
        let patterns = (0..3)
            .map(|i| {
                (
                    (0..2049).map(|j| format!("DOMAIN,x{i}-{j}.test")).collect(),
                    "REJECT-DROP",
                )
            })
            .collect::<Vec<_>>();
        let (groups, checks, guard) = action_layout(&BTreeSet::new(), &patterns);
        assert!(!groups.contains("action 04]"));
        assert!(!groups.contains("action 06]"));
        assert_eq!(
            checks[2],
            format!(
                "{},(NOT,({})),(NOT,({}))",
                reference(3),
                reference(1),
                reference(2)
            )
        );
        assert_eq!(
            guard,
            format!(
                ",(NOT,((OR,({},{},{}))))",
                reference(1),
                reference(2),
                reference(3)
            )
        );
    }

    #[test]
    fn a_gate_cannot_vote_on_both_a_child_and_its_ancestor() {
        let assigned = BTreeSet::from([
            "DOMAIN,peer.test".to_string(),
            "DOMAIN-SUFFIX,peer.test".to_string(),
            "DOMAIN-SUFFIX,child.peer.test".to_string(),
            "DOMAIN,otherpeer.test".to_string(),
        ]);
        let mut masks = BTreeMap::new();
        exclude_children(&assigned, &mut masks);
        assert_eq!(masks.len(), 1);
        assert_eq!(
            masks["peer.test"],
            ",(NOT,((DOMAIN,peer.test,extended-matching))),(NOT,((DOMAIN-SUFFIX,child.peer.test,extended-matching)))"
        );
        let rows = pattern_actions(
            "DOMAIN,otherpeer.test,REJECT-NO-DROP\nDOMAIN-SUFFIX,otherpeer.test,REJECT-DROP",
            &assigned,
        )
        .unwrap();
        assert_eq!(
            rows,
            [(
                vec!["DOMAIN-SUFFIX,otherpeer.test".to_string()],
                "REJECT-DROP"
            )]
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
            ["DOMAIN-SUFFIX,pcdn.yximgs.com,REJECT,extended-matching"]
        );
        assert!(layer("Other").is_err());
    }
}
