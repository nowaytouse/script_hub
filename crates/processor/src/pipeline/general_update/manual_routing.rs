//! Public linked profile: selectors and domain rules only, never the user's main profile.
use super::{
    RuleBoundary, compact_domains, read_rules, service_ownership::MICROSOFT_SIGN_IN_HOSTS,
};
use std::{collections::BTreeSet, fs, path::Path};

pub(crate) const FILE: &str = "rulesets/Surge/ManualRouting.dconf";
pub(crate) const URL: &str = "https://raw.githubusercontent.com/nowaytouse/script_hub/master/rulesets/Surge/ManualRouting.dconf";
const JP: &str = "🇯🇵 Japan";
const US: &str = "🇺🇸 United States";
const HMT: &str = "⛵ HK-MO-TW";
const DIRECT: &str = "DIRECT";
type Rules = BTreeSet<String>;

// Only first-party zones. Prefix shared infrastructure endpoints with '=' for exact matches.
const SERVICES: &[(&str, &str)] = &[
    (
        "Epic",
        "epicgames.com epicgames.dev epicgamescdn.com =epicgames-download1.akamaized.net =cdn1-epicgames-1251447533.file.myqcloud.com",
    ),
    (
        "Epic Web",
        "fortnite.com unrealengine.com fab.com =egdownload.fastly-edge.com =fortnite-vod.akamaized.net",
    ),
    (
        "Steam",
        "steampowered.com steamcommunity.com steamstatic.com steamusercontent.com steam-chat.com steamgames.com",
    ),
    (
        "Steam Delivery",
        "steamcontent.com steamserver.net =steampipe.akamaized.net",
    ),
    (
        "PlayStation",
        "playstation.com playstation.net playstationnetwork.com sonyentertainmentnetwork.com",
    ),
    (
        "Nintendo",
        "nintendo.com nintendo.net nintendo.co.jp nintendowifi.net nintendo-europe.com",
    ),
    (
        "Apple",
        "apple.com icloud.com icloud.com.cn apple-cloudkit.com mzstatic.com cdn-apple.com aaplimg.com apple-dns.net apple.news apple.co",
    ),
    (
        "Microsoft",
        "microsoft.com windows.com live.com office.com office365.com outlook.com microsoft365.com onedrive.com",
    ),
    ("Amazon", "amazon.com amazonpay.com media-amazon.com"),
    ("PayPal", "paypal.com paypalobjects.com paypal.me"),
    ("Pinterest", "pinterest.com pinimg.com pin.it"),
    ("Google", "google.com gstatic.com gmail.com googlemail.com"),
    (
        "YouTube",
        "youtube.com youtu.be youtube-nocookie.com ytimg.com googlevideo.com =youtubei.googleapis.com =youtube.googleapis.com",
    ),
    (
        "Bilibili",
        "bilibili.com bilibili.tv biliapi.com biliapi.net bilivideo.com bilivideo.cn hdslb.com bilibili.cn b23.tv",
    ),
    (
        "Netflix",
        "netflix.com netflix.net nflxext.com nflximg.com nflximg.net nflxso.net nflxvideo.net",
    ),
    (
        "Spotify",
        "spotify.com spotifycdn.com scdn.co spotifycdn.net",
    ),
    (
        "OpenAI",
        "openai.com chatgpt.com oaiusercontent.com oaistatic.com",
    ),
    (
        "Anthropic",
        "anthropic.com claude.ai claude.com claudeusercontent.com",
    ),
    ("Misskey", "misskey.io misskeyusercontent.jp"),
];

fn domain(rule: &str) -> Option<&str> {
    let ("DOMAIN" | "DOMAIN-SUFFIX", host) = rule.split_once(',')? else {
        return None;
    };
    crate::dns_name::is_dotted_ascii_host(host).then_some(host)
}

fn groups(root: &Path) -> Result<Vec<(&'static str, Rules)>, String> {
    let dir = root.join("rulesets/RULE-SET");
    let mut groups = Vec::new();
    let mut aliases = Rules::new();
    for name in [
        "Apple",
        "Google",
        "SocialMedia",
        "Gaming_Web",
        "GlobalProxy",
        "PayPal",
        "Microsoft_proxy",
    ] {
        for rule in read_rules(&dir.join(format!("{name}.list")))? {
            if let Some(host) = domain(&rule)
                && host.rsplit('.').next().is_some_and(|tld| tld.len() == 2)
                && psl::domain_str(host) == Some(host)
            {
                aliases.insert(rule);
            }
        }
    }
    // The other nine regions already have separate selectors in the base profile.
    // Local storefronts precede global brand suffixes (jp.pinterest.com vs pinterest.com).
    for (name, code) in [
        ("Japan Sites", "JP"),
        ("Hong Kong", "HK"),
        ("Macao", "MO"),
        ("Taiwan", "TW"),
    ] {
        let mut rules = read_rules(&dir.join(format!("{code}.list")))?;
        if code == "JP" {
            rules.extend(read_rules(&dir.join("StreamJP.list"))?);
            rules.retain(|r| !matches!(domain(r), Some("misskey.io" | "misskeyusercontent.jp")));
        }
        rules.retain(|r| domain(r).is_some());
        compact_domains(&mut rules);
        groups.push((name, rules));
    }
    for &(name, zones) in SERVICES {
        let mut rules: Rules = zones
            .split_whitespace()
            .map(|zone| match zone.strip_prefix('=') {
                Some(host) => format!("DOMAIN,{host}"),
                None => format!("DOMAIN-SUFFIX,{zone}"),
            })
            .collect();
        // Country editions must already be classified, never synthesize brand.<cc>.
        if matches!(
            name,
            "Apple"
                | "Nintendo"
                | "PlayStation"
                | "Google"
                | "YouTube"
                | "Microsoft"
                | "Pinterest"
                | "Amazon"
                | "PayPal"
        ) {
            let brand = name.to_ascii_lowercase();
            rules.extend(
                aliases
                    .iter()
                    .filter(|r| {
                        domain(r)
                            .and_then(|host| host.split_once('.'))
                            .is_some_and(|(first, _)| first == brand)
                    })
                    .cloned(),
            );
        }
        compact_domains(&mut rules);
        groups.push((name, rules));
    }
    let mut github = read_rules(&root.join("rulesets/Sources/custom/GitHub_manual.list"))?;
    github.retain(|r| domain(r).is_some_and(|host| host != "github.io"));
    groups.push(("GitHub", github));
    Ok(groups)
}

// Only subtract matches. The active blocker or profile still owns the decision.
fn exclusions(root: &Path, boundary: RuleBoundary) -> Result<Rules, String> {
    let mut skip: Rules = MICROSOFT_SIGN_IN_HOSTS
        .iter()
        .map(|h| format!("DOMAIN,{h}"))
        .collect();
    skip.extend(
        read_rules(&root.join("rulesets/RULE-SET/Profile_Exceptions.list"))?
            .into_iter()
            .filter(|r| domain(r).is_some()),
    );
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
    for entry in fs::read_dir(root.join("rulesets/AdBlock")).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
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

fn render(root: &Path) -> Result<String, String> {
    let groups = groups(root)?;
    let boundary = RuleBoundary::from_rules(groups.iter().flat_map(|(_, rules)| rules));
    let skip = exclusions(root, boundary)?;
    let mut profile = format!(
        "#!MANAGED-CONFIG {URL} interval=86400 strict=false\n\n# Linked sections only. The first option is the default.\n[Proxy Group]\n"
    );
    let mut routes = String::from("\n[Rule]\n");
    let mut sections = String::new();
    for (name, rules) in groups {
        if rules.is_empty() {
            return Err(format!("empty manual routing group: {name}"));
        }
        let (category, default) = match name {
            "Japan Sites" => ("Regions", JP),
            "Hong Kong" | "Macao" | "Taiwan" => ("Regions", HMT),
            "Epic" | "Steam Delivery" => ("Games", DIRECT),
            "Epic Web" | "Steam" | "PlayStation" | "Nintendo" => ("Games", US),
            "Apple" | "PayPal" | "Bilibili" => ("Services", DIRECT),
            "Misskey" => ("Services", JP),
            _ => ("Services", US),
        };
        let mut options = vec![default];
        match name {
            "Epic Web" => options.push("🧭 Epic"),
            "Steam Delivery" => options.push("🧭 Steam"),
            _ => (),
        }
        options.extend([US, JP, HMT, DIRECT].into_iter().filter(|&p| p != default));
        // Reuse the template's regional selectors, never the possibly empty node pools.
        options.extend([
            "🇰🇷 South Korea",
            "🇸🇬 Singapore",
            "🇲🇾 Malaysia",
            "🇮🇳 India",
            "🇩🇪 Germany",
            "🇫🇷 France",
            "🇬🇧 United Kingdom",
            "🇳🇱 Netherlands",
            "🇱🇹 Lithuania",
        ]);
        profile.push_str(&format!(
            "🧭 {name} = select, {}, category=🧭 {category}\n",
            options.join(", ")
        ));
        routes.push_str(&format!(
            "AND,((RULE-SET,Hub Route {name}),(NOT,((RULE-SET,Hub Route Exclusions)))),🧭 {name}\n"
        ));
        sections.push_str(&format!("\n[Ruleset Hub Route {name}]\n"));
        for rule in rules {
            sections.push_str(&rule);
            sections.push('\n');
        }
    }
    Ok(format!(
        "{profile}{routes}{sections}\n[Ruleset Hub Route Exclusions]\n{}\n",
        skip.into_iter().collect::<Vec<_>>().join("\n")
    ))
}

pub(crate) fn sync(root: &Path, write: bool) -> Result<(), String> {
    let path = root.join(FILE);
    if !path.exists()
        && !root
            .join("rulesets/Sources/Links/RegionalServices_sources.list")
            .exists()
    {
        return Ok(());
    }
    let content = render(root)?;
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
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selectors_keep_profile_defaults_and_service_boundaries() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let module = fs::read_to_string(root.join(FILE)).unwrap();
        assert!(module.starts_with(&format!(
            "#!MANAGED-CONFIG {URL} interval=86400 strict=false\n"
        )));
        let (selectors, routes) = module.split_once("[Rule]\n").unwrap();
        assert!(!module.contains("FINAL,"));
        for (name, default) in [
            ("Apple", DIRECT),
            ("Epic", DIRECT),
            ("Epic Web", US),
            ("Steam", US),
            ("Steam Delivery", DIRECT),
            ("Japan Sites", JP),
            ("Hong Kong", HMT),
            ("Macao", HMT),
            ("Taiwan", HMT),
            ("Misskey", JP),
            ("GitHub", US),
        ] {
            assert!(selectors.contains(&format!("🧭 {name} = select, {default}, ")));
        }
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
            ("Japan Sites", "jp.pinterest.com"),
            ("Pinterest", "jp.pinterest.com"),
            ("Misskey", "media.misskeyusercontent.jp"),
            ("Exclusions", "account.live.com"),
            ("GitHub", "github.com"),
            ("Exclusions", "login.microsoftonline.com"),
            ("Exclusions", "ads.pinterest.com"),
            ("Exclusions", "cm.ad.bilibili.com"),
        ] {
            assert!(contains(name, host), "{name} should include {host}");
        }
        for (name, host) in [
            ("Epic", "unrelated.akamaized.net"),
            ("Epic", "easyanticheat.net"),
            ("PayPal", "visa.com"),
            ("Microsoft", "github.com"),
            ("Japan Sites", "example.jp"),
            ("Misskey", "misskey.gg"),
        ] {
            assert!(!contains(name, host), "{name} captures {host}");
        }
        assert!(
            routes.find("Route Japan Sites)").unwrap() < routes.find("Route Pinterest)").unwrap()
        );
    }
}
