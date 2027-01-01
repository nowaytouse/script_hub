//! Public linked profile: selectors and domain rules only, never the user's main profile.
use super::{RuleBoundary, compact_domains, read_rules};
use std::{collections::BTreeSet, fs, path::Path};

pub(crate) const FILE: &str = "rulesets/Surge/ManualRouting.dconf";
pub(crate) const URL: &str = "https://raw.githubusercontent.com/nowaytouse/script_hub/master/rulesets/Surge/ManualRouting.dconf";
const JP: &str = "🇯🇵 Japan";
const US: &str = "🇺🇸 United States";
// The video module's quoted argument defaults and manual selectors share the
// same exact policy labels (including emoji and spacing).
pub(crate) const HMT_ARGUMENT: &str = r#""⛵ HK-MO-TW""#;
pub(crate) const DIRECT_ARGUMENT: &str = r#""DIRECT""#;
const fn policy_label(argument: &str) -> &str {
    argument.split_at(1).1.split_at(argument.len() - 2).0
}
const HMT: &str = policy_label(HMT_ARGUMENT);
const DIRECT: &str = policy_label(DIRECT_ARGUMENT);
type Rules = BTreeSet<String>;

// Only reviewed services with selectable exits belong here. Keep the automatic
// profile defaults and never widen the existing service boundary.
const SERVICES: &[(&str, &str)] = &[
    (
        "Epic",
        "epicgames.com epicgames.dev epicgamescdn.com =epicgames-download1.akamaized.net =cdn1-epicgames-1251447533.file.myqcloud.com",
    ),
    (
        "Epic Web",
        "fortnite.com unrealengine.com fab.com =egdownload.fastly-edge.com =fortnite-vod.akamaized.net",
    ),
    ("Steam Delivery", "steamcontent.com"),
    (
        "Steam",
        "steampowered.com steamcommunity.com steamstatic.com steamusercontent.com steam-chat.com steamgames.com",
    ),
    (
        "Apple",
        "apple.com icloud.com icloud.com.cn apple-cloudkit.com mzstatic.com cdn-apple.com aaplimg.com apple-dns.net apple.news apple.co",
    ),
    (
        "Microsoft",
        "microsoft.com windows.com live.com office.com office365.com outlook.com microsoft365.com onedrive.com",
    ),
    ("GitHub", ""),
    (
        "Bilibili",
        "b23.tv biliapi.com biliapi.net bilibili.cn bilibili.com bilibili.tv bilivideo.cn bilivideo.com hdslb.com",
    ),
];
pub(crate) const FLCLASH: &str = "rulesets/FlClash/ManualRouting.js";

fn domain(rule: &str) -> Option<&str> {
    let ("DOMAIN" | "DOMAIN-SUFFIX", host) = rule.split_once(',')? else {
        return None;
    };
    crate::dns_name::is_dotted_ascii_host(host).then_some(host)
}

fn groups(root: &Path) -> Result<Vec<(&'static str, Rules)>, String> {
    let dir = root.join("rulesets/RULE-SET");
    let mut groups = Vec::new();
    for &(name, zones) in SERVICES {
        let mut rules: Rules = zones
            .split_whitespace()
            .map(|zone| match zone.strip_prefix('=') {
                Some(host) => format!("DOMAIN,{host}"),
                None => format!("DOMAIN-SUFFIX,{zone}"),
            })
            .collect();
        match name {
            "Apple" | "Microsoft" => {
                // Never infer brand ownership from a regional or catch-all list.
                let source = if name == "Apple" {
                    "Apple"
                } else {
                    "Microsoft_proxy"
                };
                let brand = name.to_ascii_lowercase();
                rules.extend(
                    read_rules(&dir.join(format!("{source}.list")))?
                        .into_iter()
                        .filter(|r| {
                            domain(r).is_some_and(|host| {
                                host.split_once('.')
                                    .is_some_and(|(first, _)| first == brand)
                                    && host.rsplit('.').next().is_some_and(|tld| tld.len() == 2)
                                    && psl::domain_str(host) == Some(host)
                            })
                        }),
                );
            }
            "GitHub" => {
                rules = read_rules(&root.join("rulesets/Sources/custom/GitHub_manual.list"))?;
                rules.retain(|r| domain(r).is_some_and(|host| host != "github.io"));
            }
            _ => (),
        }
        compact_domains(&mut rules);
        groups.push((name, rules));
    }
    let by_name = |key| groups.iter().position(|(name, _)| *name == key).unwrap();
    let steam = RuleBoundary::from_rules(&groups[by_name("Steam")].1);
    let delivery = by_name("Steam Delivery");
    let rules = &mut groups[delivery].1;
    for rule in read_rules(&dir.join("Gaming_Download.list"))? {
        let Some(host) = domain(&rule) else { continue };
        // Shared CDNs must never turn into whole-zone overrides.
        if steam.covers(&rule)
            || (rule.starts_with("DOMAIN,")
                && matches!(
                    host,
                    "steampipe.akamaized.net"
                        | "steampipe-kr.akamaized.net"
                        | "steampipe-partner.akamaized.net"
                        | "steam.apac.qtlglb.com"
                        | "steam.eca.qtlglb.com"
                        | "steam.naeu.qtlglb.com"
                        | "steam.ru.qtlglb.com"
                        | "edge.steam-dns.top.comcast.net"
                ))
        {
            rules.insert(rule);
        }
    }
    compact_domains(rules);
    Ok(groups)
}

// Only subtract matches. The active blocker or profile still owns the decision.
fn exclusions(root: &Path, boundary: RuleBoundary, mut skip: Rules) -> Result<Rules, String> {
    let mut consider = |rule: &str| {
        let Some((kind, value)) = rule.split_once(',') else {
            return;
        };
        match kind {
            "DOMAIN" | "DOMAIN-SUFFIX" if boundary.intersects(rule) => (),
            "DOMAIN-KEYWORD" | "DOMAIN-WILDCARD" | "DEST-PORT" | "IN-PORT" => (),
            _ => return,
        }
        if !value.contains(',') {
            skip.insert(rule.to_owned());
        }
    };
    let frozen = crate::promax::compatibility_shards(root)?;
    for entry in fs::read_dir(root.join("rulesets/AdBlock")).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if frozen.contains(&path) {
            continue;
        }
        if path.extension().is_some_and(|e| e == "list") {
            for rule in fs::read_to_string(path).map_err(|e| e.to_string())?.lines() {
                consider(rule.trim());
            }
        }
    }
    let promax = fs::read_to_string(root.join(crate::promax::SURGE_PROMAX_PATH))
        .map_err(|e| e.to_string())?;
    for line in promax.lines() {
        if let Some((rule, _)) = line.split_once(",REJECT") {
            consider(rule);
        } else if line.starts_with("DEST-PORT,") || line.starts_with("IN-PORT,") {
            consider(line);
        }
    }
    compact_domains(&mut skip);
    Ok(skip)
}

// Match the profile's first domain owner, including narrower hosts inside a service suffix.
// Regional groups are selectable themselves and must not be replaced by their default exit.
pub(crate) const AUTOMATIC: &[(&str, &[&str])] = &[
    (
        DIRECT,
        &[
            "Profile_Exceptions",
            "AI_direct",
            "Microsoft_direct",
            "Apple",
            "Gaming_Download",
            "Gaming_Play",
            "Bilibili",
            "PayPal",
            "Direct",
        ],
    ),
    ("🇰🇷 South Korea", &["KR", "StreamKR"]),
    ("🇸🇬 Singapore", &["SG", "StreamSG"]),
    ("🇲🇾 Malaysia", &["MY", "StreamMY"]),
    ("🇮🇳 India", &["IN", "StreamIN"]),
    ("🇩🇪 Germany", &["DE", "StreamDE"]),
    ("🇫🇷 France", &["FR", "StreamFR"]),
    ("🇬🇧 United Kingdom", &["GB", "StreamGB"]),
    ("🇳🇱 Netherlands", &["NL", "StreamNL"]),
    ("🇱🇹 Lithuania", &["LT", "StreamLT"]),
    (JP, &["JP", "Pixiv", "StreamJP", "NSFW"]),
    (
        US,
        &[
            "Gaming_Web",
            "Google",
            "Netflix",
            "Microsoft_proxy",
            "AI_proxy",
            "SocialMedia",
            "StreamUS",
            "Spotify",
            "Crypto",
        ],
    ),
    (HMT, &["HK", "MO", "TW"]),
    (US, &["GlobalProxy"]),
];

fn check_defaults(
    root: &Path,
    groups: &[(&str, Rules)],
    scope: &RuleBoundary,
) -> Result<Rules, String> {
    let manual: Vec<_> = groups
        .iter()
        .map(|(name, rules)| (*name, selector(name).1[0], RuleBoundary::from_rules(rules)))
        .collect();
    let mut candidates: Rules = groups
        .iter()
        .flat_map(|(_, rules)| rules.iter().cloned())
        .collect();
    let mut automatic = Vec::new();
    let mut protected = Rules::new();
    for &(policy, stems) in AUTOMATIC {
        let mut owners = RuleBoundary::default();
        for &stem in stems {
            if matches!(stem, "Profile_Exceptions" | "Microsoft_direct") {
                protected.extend(
                    read_rules(&root.join(format!("rulesets/RULE-SET/{stem}.list")))?
                        .into_iter()
                        .filter(|r| domain(r).is_some()),
                );
                continue;
            }
            let input = fs::read_to_string(root.join(format!("rulesets/RULE-SET/{stem}.list")))
                .map_err(|e| format!("{stem}: {e}"))?;
            for rule in input
                .lines()
                .map(str::trim)
                .filter(|r| r.starts_with("DOMAIN,") || r.starts_with("DOMAIN-SUFFIX,"))
            {
                if !scope.intersects(rule) {
                    continue;
                }
                owners.insert(rule);
                candidates.insert(rule.to_owned());
            }
        }
        automatic.push((policy, owners));
    }
    let exceptions = RuleBoundary::from_rules(&protected);
    for rule in candidates {
        if exceptions.covers(&rule) {
            continue;
        }
        let Some((name, default, _)) = manual.iter().find(|(_, _, rules)| rules.covers(&rule))
        else {
            continue;
        };
        let expected = automatic
            .iter()
            .find(|(_, rules)| rules.covers(&rule))
            .map_or("unclassified", |(policy, _)| policy);
        if *default != expected {
            return Err(format!(
                "manual group {name} would override {rule}: expected {expected}, got {default}"
            ));
        }
    }
    Ok(protected)
}

pub(crate) fn provider_tag(name: &str) -> String {
    format!("HubManual{}", name.replace(' ', ""))
}

#[cfg(feature = "gui")]
pub(crate) fn names() -> impl Iterator<Item = &'static str> {
    SERVICES.iter().map(|&(name, _)| name)
}

#[cfg(feature = "gui")]
pub(crate) fn client_groups() -> String {
    names()
        .map(|name| format!("🧭 {name} = select, {}\n", selector(name).1.join(", ")))
        .collect()
}

// The public linked document owns these names and references the regional
// selectors produced by this exact generator. Local-only provider names are
// not part of this contract. Do not fetch remote includes while editing.
#[cfg(all(feature = "gui", any(test, target_os = "macos", target_os = "windows")))]
pub(crate) fn references_group(name: &str) -> bool {
    SERVICES.iter().any(|(service, _)| {
        format!("🧭 {service}").eq_ignore_ascii_case(name)
            || selector(service)
                .1
                .iter()
                .any(|choice| choice.eq_ignore_ascii_case(name))
    })
}

fn selector(name: &str) -> (&'static str, Vec<&'static str>) {
    if name == "Bilibili" {
        return ("Services", vec![DIRECT, HMT]);
    }
    let (category, default) = match name {
        "Epic" | "Steam Delivery" => ("Games", DIRECT),
        "Epic Web" | "Steam" => ("Games", US),
        "Apple" => ("Services", DIRECT),
        "Microsoft" | "GitHub" => ("Services", US),
        _ => unreachable!("only reviewed services have manual selectors"),
    };
    let mut options = vec![default];
    match name {
        "Epic Web" => options.push("🧭 Epic"),
        "Steam Delivery" => options.push("🧭 Steam"),
        _ => (),
    }
    options.extend([US, JP, HMT, DIRECT].into_iter().filter(|&p| p != default));
    // Reuse the template's regional selectors, never the possibly empty node pools.
    options.extend(
        AUTOMATIC
            .iter()
            .map(|&(policy, _)| policy)
            .filter(|p| ![DIRECT, US, JP, HMT].contains(p)),
    );

    (category, options)
}

fn render(root: &Path) -> Result<Vec<(String, String)>, String> {
    let mut files = Vec::new();
    let groups = groups(root)?;
    let boundary = RuleBoundary::from_rules(groups.iter().flat_map(|(_, rules)| rules));
    let protected = check_defaults(root, &groups, &boundary)?;
    let exceptions = RuleBoundary::from_rules(&protected);
    let skip = exclusions(root, boundary, protected)?;
    let mut profile = format!(
        "#!MANAGED-CONFIG {URL} interval=86400 strict=false\n\n# Linked sections only. The first option is the default.\n[Proxy Group]\n"
    );
    let mut routes = String::from("\n[Rule]\n");
    let mut sections = String::new();
    let mut selectors = Vec::new();
    for (name, mut rules) in groups {
        rules.retain(|r| !exceptions.covers(r));
        if rules.is_empty() {
            return Err(format!("empty manual routing group: {name}"));
        }
        let (category, options) = selector(name);
        profile.push_str(&format!(
            "🧭 {name} = select, {}, category=🧭 {category}\n",
            options.join(", ")
        ));
        routes.push_str(&format!(
            "AND,((RULE-SET,Hub Route {name}),(NOT,((RULE-SET,Hub Route Exclusions)))),🧭 {name}\n"
        ));
        sections.push_str(&format!("\n[Ruleset Hub Route {name}]\n"));
        let tag = provider_tag(name);
        let stem = format!("rulesets/Manual/{tag}");
        selectors.push(
            serde_json::to_string(&(format!("🧭 {name}"), tag, options))
                .map_err(|e| e.to_string())?,
        );
        let mut plain = String::new();
        for rule in &rules {
            domain(rule).ok_or_else(|| format!("invalid manual domain in {name}"))?;
            plain.push_str(rule);
            plain.push('\n');
        }
        sections.push_str(&plain);
        files.push((format!("{stem}.list"), plain));
    }
    files.push((
        FLCLASH.to_owned(),
        include_str!("manual_routing.js").replace("/* selectors */", &selectors.join(",\n    ")),
    ));
    files.push((
        FILE.to_owned(),
        format!(
            "{profile}{routes}{sections}\n[Ruleset Hub Route Exclusions]\n{}\n",
            skip.into_iter().collect::<Vec<_>>().join("\n")
        ),
    ));
    Ok(files)
}

pub(crate) fn sync(root: &Path, write: bool) -> Result<usize, String> {
    let path = root.join(FILE);
    if !path.exists()
        && !root
            .join("rulesets/Sources/Links/RegionalServices_sources.list")
            .exists()
    {
        return Ok(0);
    }
    let files = render(root)?;
    let count = files.len();
    for (relative, content) in files {
        let path = root.join(relative);
        if write {
            fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
            if !crate::safe_write_file_internal(&path, &content, true) {
                return Err(format!("cannot write {}", path.display()));
            }
        } else if fs::read_to_string(&path).as_deref().ok() != Some(&content) {
            return Err(format!(
                "missing or stale {}: regenerate exports",
                path.display()
            ));
        }
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turnstile_keeps_the_shared_proxy_route_without_joining_a_manual_app_group() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut probes = [
            ("grok.com", "AI_proxy"),
            ("accounts.x.ai", "AI_proxy"),
            ("challenges.cloudflare.com", "GlobalProxy"),
        ]
        .map(|(host, stem)| (format!("DOMAIN,{host}"), stem, None));
        for (_, rules) in groups(&root).unwrap() {
            let manual = RuleBoundary::from_rules(&rules);
            for (probe, _, _) in &probes {
                assert!(!manual.covers(probe), "unexpected manual owner of {probe}");
            }
        }
        for &(policy, stems) in AUTOMATIC {
            for &stem in stems {
                let path = root.join(format!("rulesets/RULE-SET/{stem}.list"));
                let boundary = RuleBoundary::from_rules(&read_rules(&path).unwrap());
                for (probe, _, first) in &mut probes {
                    if first.is_none() && boundary.covers(probe) {
                        *first = Some((stem, policy));
                    }
                }
            }
        }
        for (probe, stem, first) in probes {
            assert_eq!(first, Some((stem, US)), "{probe}");
        }
    }

    #[test]
    fn catches_downloads_under_proxy_service_domains() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let rules = Rules::from(["DOMAIN-SUFFIX,steampowered.com".to_owned()]);
        let scope = RuleBoundary::from_rules(&rules);
        let error = check_defaults(&root, &[("Steam", rules)], &scope).unwrap_err();
        assert!(error.contains("content-origin.steampowered.com"), "{error}");
    }

    #[test]
    fn published_manual_routes_match_the_generator() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        assert_eq!(sync(&root, false).unwrap(), SERVICES.len() + 2);
    }

    #[test]
    fn selectors_keep_profile_defaults_and_service_boundaries() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let module = fs::read_to_string(root.join(FILE)).unwrap();
        assert!(module.starts_with(&format!(
            "#!MANAGED-CONFIG {URL} interval=86400 strict=false\n"
        )));
        let (selectors, routes) = module.split_once("[Rule]\n").unwrap();
        assert_eq!(selector("Bilibili").1, vec![DIRECT, HMT]);
        assert!(
            selectors.contains("🧭 Bilibili = select, DIRECT, ⛵ HK-MO-TW, category=🧭 Services")
        );
        assert!(!module.contains("FINAL,"));
        for (name, default) in [
            ("Apple", DIRECT),
            ("Epic", DIRECT),
            ("Epic Web", US),
            ("Steam", US),
            ("Steam Delivery", DIRECT),
            ("Microsoft", US),
            ("GitHub", US),
            ("Bilibili", DIRECT),
        ] {
            assert!(selectors.contains(&format!("🧭 {name} = select, {default}, ")));
        }
        assert_eq!(
            selectors.lines().filter(|l| l.starts_with("🧭 ")).count(),
            SERVICES.len()
        );
        for line in selectors.lines().filter(|l| l.starts_with("🧭 ")) {
            let (name, _) = line.split_once(" = select, ").unwrap();
            assert_eq!(routes.matches(&format!(",{name}\n")).count(), 1);
        }
        let contains = |name, host| {
            let key = format!("[Ruleset Hub Route {name}]\n");
            let block = module
                .split_once(&key)
                .unwrap()
                .1
                .split("\n\n")
                .next()
                .unwrap();
            RuleBoundary::from_rules(&super::super::parse_rules(block))
                .covers(&format!("DOMAIN,{host}"))
        };
        for (name, host) in [
            ("Epic", "store.epicgames.com"),
            ("Epic", "epicgames-download1.akamaized.net"),
            ("Apple", "www.apple.jp"),
            ("Microsoft", "microsoft.jp"),
            ("Exclusions", "account.live.com"),
            ("GitHub", "github.com"),
            ("Bilibili", "www.bilibili.com"),
            ("Bilibili", "api.bilibili.com"),
            ("Bilibili", "i0.hdslb.com"),
            ("Steam Delivery", "steampipe-kr.akamaized.net"),
            ("Steam Delivery", "content-origin.steampowered.com"),
            ("Exclusions", "login.microsoftonline.com"),
            ("Exclusions", "login.microsoft.com"),
        ] {
            assert!(contains(name, host), "{name} should include {host}");
        }
        for (name, host) in [
            ("Bilibili", "unrelated.akamaized.net"),
            ("Bilibili", "youtube.com"),
            ("Epic", "unrelated.akamaized.net"),
            ("Epic", "easyanticheat.net"),
            ("GitHub", "personal.github.io"),
            ("Microsoft", "github.com"),
            ("Microsoft", "microsoft.red"),
            ("Apple", "apple.xyz"),
            ("Steam Delivery", "steamserver.net"),
            ("Steam Delivery", "other.akamaized.net"),
        ] {
            assert!(!contains(name, host), "{name} captures {host}");
        }
        assert!(
            routes.find("Route Steam Delivery)").unwrap() < routes.find("Route Steam)").unwrap()
        );
    }
}
