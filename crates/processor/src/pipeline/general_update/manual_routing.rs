//! Public linked profile: selectors and domain rules only, never the user's main profile.
use super::{RuleBoundary, compact_domains, read_rules};
use std::{collections::BTreeSet, fs, path::Path};

pub(crate) const FILE: &str = "rulesets/Surge/ManualRouting.dconf";
pub(crate) const URL: &str = "https://raw.githubusercontent.com/nowaytouse/script_hub/master/rulesets/Surge/ManualRouting.dconf";
const JP: &str = "🇯🇵 Japan";
const US: &str = "🇺🇸 United States";
const HMT: &str = "⛵ HK-MO-TW";
const DIRECT: &str = "DIRECT";
type Rules = BTreeSet<String>;

const REGIONS: &[(&str, &str)] = &[
    ("Japan Sites", "JP"),
    ("Hong Kong", "HK"),
    ("Macao", "MO"),
    ("Taiwan", "TW"),
];

// Prefix shared infrastructure endpoints with '=' for exact matches.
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
        "Steam Delivery",
        "steamcontent.com steamserver.net =steampipe.akamaized.net",
    ),
    ("Console Delivery", ""),
    (
        "Steam",
        "steampowered.com steamcommunity.com steamstatic.com steamusercontent.com steam-chat.com steamgames.com",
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
    ("Grok", "grok.com x.ai grok.x.com"),
    ("X", "x.com twitter.com twitter.jp t.co twimg.com"),
    ("Perplexity", "perplexity.ai perplexity.com pplx.ai"),
    ("Twitch", "twitch.tv twitchcdn.net ttvnw.net jtvnw.net"),
    (
        "Disney",
        "disneyplus.com disney-plus.net disneystreaming.com dssott.com",
    ),
    (
        "Pixiv",
        "pixiv.net pixiv.co.jp pximg.net fanbox.cc pixivision.net",
    ),
    ("Xbox", "xbox.com xboxlive.com xboxservices.com"),
    (
        "Discord",
        "discord.com discord.gg discord.media discordapp.com discordapp.net discordcdn.com",
    ),
    (
        "Telegram",
        "t.me telegram.me telegram.org telegram-cdn.org telegra.ph telesco.pe",
    ),
    ("WhatsApp", "whatsapp.com whatsapp.net wa.me"),
    (
        "Proton",
        "proton.me protonmail.ch protonmail.com protonstatus.com",
    ),
    (
        "Reddit",
        "reddit.com redditmedia.com redditstatic.com redd.it",
    ),
    ("Misskey", "misskey.io misskeyusercontent.jp"),
];

// New groups ship through linked profiles. Standalone exports keep their existing roster.
const PC_GAMES: &[(&str, &str)] = &[
    ("Blizzard", "battle.net battlenet.com blizzard.com"),
    (
        "Riot",
        "riotgames.com riotgames.net riotgames.jp riotgames.co.kr leagueoflegends.com leagueoflegends.co.kr playvalorant.com riotcdn.net",
    ),
    ("EA", "ea.com easports.com easports.jp origin.com"),
    (
        "Minecraft",
        "minecraft.net minecraft-services.net minecraftservices.com",
    ),
    ("Ubisoft", "ubi.com ubisoft.com uplay.com"),
    ("GOG", "gog.com gog-statics.com"),
    ("Wargaming", "wargaming.net wargaming.com"),
];
const STREAMING: &[(&str, &str)] = &[
    ("Hulu US", "hulu.com hulu.tv hulu.us huluim.com"),
    ("HBO Max", "hbo.com hbomax.com hbonow.com max.com"),
    ("Prime Video", "primevideo.com amazonvideo.com aiv-cdn.net"),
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
    for &(name, code) in REGIONS {
        let mut rules = read_rules(&dir.join(format!("{code}.list")))?;
        if code == "JP" {
            rules.extend(read_rules(&dir.join("StreamJP.list"))?);
            rules.retain(|r| !matches!(domain(r), Some("misskey.io" | "misskeyusercontent.jp")));
        }
        rules.retain(|r| domain(r).is_some());
        compact_domains(&mut rules);
        groups.push((name, rules));
    }
    groups.push(("PC Game Delivery", Rules::new()));
    for &(name, zones) in SERVICES.iter().chain(PC_GAMES).chain(STREAMING) {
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
    // The download feed distinguishes exact cache hosts from whole delivery zones.
    let downloads = read_rules(&dir.join("Gaming_Download.list"))?;
    let pc: Vec<_> = PC_GAMES.iter().map(|&(name, _)| name).collect();
    for (delivery, services) in [
        ("PC Game Delivery", pc.as_slice()),
        ("Steam Delivery", &["Steam"][..]),
        ("Console Delivery", &["Xbox", "PlayStation", "Nintendo"][..]),
    ] {
        let parents = RuleBoundary::from_rules(
            groups
                .iter()
                .filter(|(name, _)| services.contains(name))
                .flat_map(|(_, rules)| rules),
        );
        let (_, rules) = groups
            .iter_mut()
            .find(|(name, _)| *name == delivery)
            .ok_or_else(|| format!("missing selector: {delivery}"))?;
        rules.extend(
            downloads
                .iter()
                .filter(|r| domain(r).is_some() && parents.covers(r))
                .cloned(),
        );
        compact_domains(rules);
    }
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

pub(crate) fn names() -> impl Iterator<Item = &'static str> {
    REGIONS
        .iter()
        .chain(SERVICES)
        .map(|&(name, _)| name)
        .chain(["GitHub"])
}

#[cfg(feature = "gui")]
pub(crate) fn client_groups() -> String {
    names()
        .map(|name| format!("🧭 {name} = select, {}\n", selector(name).1.join(", ")))
        .collect()
}

fn selector(name: &str) -> (&'static str, Vec<&'static str>) {
    let (category, default) = match name {
        "Japan Sites" => ("Regions", JP),
        "Hong Kong" | "Macao" | "Taiwan" => ("Regions", HMT),
        "Epic" | "PC Game Delivery" | "Console Delivery" | "Steam Delivery" => ("Games", DIRECT),
        "Epic Web" | "Steam" | "PlayStation" | "Nintendo" | "Xbox" => ("Games", US),
        name if PC_GAMES.iter().any(|&(game, _)| name == game) => ("Games", US),
        "Apple" | "PayPal" | "Bilibili" => ("Services", DIRECT),
        "Misskey" | "Pixiv" => ("Services", JP),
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
    options.extend(
        AUTOMATIC
            .iter()
            .map(|&(policy, _)| policy)
            .filter(|p| ![DIRECT, US, JP, HMT].contains(p)),
    );

    (category, options)
}

fn sing_source(fields: &std::collections::BTreeMap<&str, Vec<&str>>) -> String {
    // GUI dependencies enable serde_json's preserve_order; workers must emit the same bytes.
    let mut source = serde_json::json!({"version":3,"rules":[fields]});
    source.sort_all_objects();
    format!("{source:#}\n")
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
        let mut fields = std::collections::BTreeMap::<&str, Vec<&str>>::new();
        for rule in &rules {
            let host = domain(rule).ok_or_else(|| format!("invalid manual domain in {name}"))?;
            let key = if rule.starts_with("DOMAIN,") {
                "domain"
            } else {
                "domain_suffix"
            };
            fields.entry(key).or_default().push(host);
            plain.push_str(rule);
            plain.push('\n');
        }
        sections.push_str(&plain);
        files.push((format!("{stem}.list"), plain));
        if names().any(|base| base == name) {
            files.push((format!("{stem}.json"), sing_source(&fields)));
        }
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
    fn manual_json_is_canonical_with_or_without_gui() {
        let source = sing_source(&std::collections::BTreeMap::from([
            ("domain_suffix", vec!["example.org"]),
            ("domain", vec!["a.example.com"]),
        ]));
        assert!(source.starts_with("{\n  \"rules\": ["));
        assert!(source.ends_with("  \"version\": 3\n}\n"));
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
            ("Console Delivery", DIRECT),
            ("Pixiv", JP),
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
            ("Grok", "grok.x.com"),
            ("Console Delivery", "download.xbox.com"),
            ("Steam Delivery", "content-origin.steampowered.com"),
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
