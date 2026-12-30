//! Rust-owned refresh for the non-PROMAX ruleset manifests.

use super::geo_rulesets::model::{Kind, parse_geosite, v2fly_host_rules};
use super::source_registry::FeedUse;
use crate::promax::safety::IpNetwork;
use crate::promax::source::{DownloadConfig, Downloader};
use crate::rulesets::{REGIONAL_INPUTS, REGIONAL_SERVICES};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub(crate) mod manual_routing;
mod regions;
mod reviewed;
mod service_ownership;

const NSFW_PROTECTED_CATEGORY_FILES: &[&str] = &[
    "AI_direct.list",
    "AI_proxy.list",
    "Apple.list",
    "AppleNews.list",
    "Bilibili.list",
    "Binance.list",
    "Cloudflare.list",
    "Direct.list",
    "Gaming.list",
    "Gaming_Download.list",
    "Gaming_Play.list",
    "Gaming_Web.list",
    "Google.list",
    "Microsoft_direct.list",
    "Microsoft_proxy.list",
    "Netflix.list",
    "PayPal.list",
    "SocialMedia.list",
    "Spotify.list",
    "StreamDE.list",
    "StreamFR.list",
    "StreamGB.list",
    "StreamNL.list",
    "StreamLT.list",
    "StreamIN.list",
    "StreamSG.list",
    "StreamMY.list",
    "StreamHK.list",
    "StreamMO.list",
    "StreamJP.list",
    "StreamKR.list",
    "StreamTW.list",
    "StreamUS.list",
    "Pixiv.list",
];

const NSFW_PROTECTED_DOMAINS: &[&str] = &[
    "10bet.com",
    "1xbet.cm",
    "1xbet.co.ke",
    "9anime.to",
    "booth.pm",
    "cehd.uchicago.edu",
    "cdn.discordapp.com",
    "cdn.statically.io",
    "chicagoreader.com",
    "crunchyroll.com",
    "deviantart.com",
    "df-bet.com",
    "fanbox.cc",
    "fantia.jp",
    "fc2.com",
    "fhm.com",
    "hidive.com",
    "hulu.com",
    "hulu.jp",
    "images.pexels.com",
    "images.weserv.nl",
    "media.discordapp.net",
    "netflix.com",
    "patreon.com",
    "pinterest.com",
    "pixiv.net",
    "retrocrush.tv",
    "tubi.tv",
    "tumblr.com",
    "uploads-ssl.webflow.com",
    "wortfm.org",
];

#[derive(Debug)]
struct Manifest {
    name: String,
    local_paths: Vec<PathBuf>,
    remote_urls: Vec<String>,
}

const INTERNAL_RULESETS: &[&str] = &[
    "RegionJP",
    "RegionHK",
    "RegionMO",
    "RegionTW",
    "StreamHK",
    "StreamMO",
    "StreamTW",
    "AppleNews",
    "CDN",
    "Cloudflare",
    "substore",
    "Gaming",
    "Binance",
];

// Preserve regional ownership before the general deduplication pass.
fn compiled_input(name: &str) -> bool {
    matches!(name, "MainlandGaming" | "RegionalServices") || INTERNAL_RULESETS.contains(&name)
}

fn input_path(root: &Path, name: &str, suffix: &str) -> PathBuf {
    let public = root.join(format!("rulesets/RULE-SET/{name}{suffix}.list"));
    if public.is_file() || !compiled_input(name) {
        public
    } else {
        root.join(format!("rulesets/Sources/compiled/{name}{suffix}.list"))
    }
}

/// Internal categories are build inputs, not backwards-compatible subscriptions.
pub fn prepare_ruleset_inputs(root: &Path) -> Result<(), String> {
    let snapshot = root.join("rulesets/Sources/compiled");
    fs::create_dir_all(&snapshot).map_err(|e| e.to_string())?;
    for name in INTERNAL_RULESETS {
        let source = snapshot.join(format!("{name}.list"));
        if !source.is_file() {
            let paths: Vec<PathBuf> = ["", "_ip", "_extra"]
                .iter()
                .map(|suffix| root.join(format!("rulesets/RULE-SET/{name}{suffix}.list")))
                .filter(|path| path.is_file())
                .collect();
            if paths.is_empty() {
                return Err(format!(
                    "missing internal ruleset input {name}; run a full upstream update"
                ));
            }
            crate::process_ruleset(crate::RulesetInput {
                name,
                target_dir: &snapshot,
                conflict_domains: &[],
                skip_conflict: false,
                description: "Internal upstream snapshot; not a subscription",
                local_paths: &paths,
                remote_content: "",
            })?;
        }
        let snapshot_paths: Vec<PathBuf> = ["", "_ip", "_extra"]
            .iter()
            .map(|suffix| snapshot.join(format!("{name}{suffix}.list")))
            .filter(|path| path.is_file())
            .collect();
        crate::process_ruleset(crate::RulesetInput {
            name,
            target_dir: &snapshot,
            conflict_domains: &[],
            skip_conflict: false,
            description: "Internal typed upstream snapshot; not a subscription",
            local_paths: &snapshot_paths,
            remote_content: "",
        })?;
        for suffix in ["", "_ip", "_extra"] {
            let from = snapshot.join(format!("{name}{suffix}.list"));
            match fs::read_to_string(&from) {
                Ok(content) => {
                    let to = root.join(format!("rulesets/RULE-SET/{name}{suffix}.list"));
                    if !crate::safe_write_file_internal(&to, &content, true) {
                        return Err(format!("cannot prepare {}", to.display()));
                    }
                }
                Err(e) if !suffix.is_empty() && e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("cannot prepare {}: {e}", from.display())),
            }
        }
    }
    Ok(())
}

/// Remove only retired public names, after their cleaned inputs were persisted.
pub fn retire_ruleset_inputs(root: &Path) -> Result<usize, String> {
    let snapshot = root.join("rulesets/Sources/compiled");
    fs::create_dir_all(&snapshot).map_err(|e| e.to_string())?;
    for name in INTERNAL_RULESETS {
        for suffix in ["", "_ip", "_extra"] {
            let from = root.join(format!("rulesets/RULE-SET/{name}{suffix}.list"));
            match fs::read_to_string(&from) {
                Ok(content) => {
                    let to = snapshot.join(format!("{name}{suffix}.list"));
                    if !crate::safe_write_file_internal(&to, &content, true) {
                        return Err(format!("cannot preserve {}", to.display()));
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("cannot preserve {}: {e}", from.display())),
            }
        }
    }
    let mut removed = 0;
    for name in INTERNAL_RULESETS
        .iter()
        .copied()
        .chain(std::iter::once("AdBlock"))
    {
        for suffix in ["", "_ip", "_extra"] {
            for directory in ["rulesets/RULE-SET", "rulesets/RULE-SET/github"] {
                let path = root.join(format!("{directory}/{name}{suffix}.list"));
                match fs::remove_file(&path) {
                    Ok(()) => removed += 1,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(format!("cannot retire {}: {e}", path.display())),
                }
            }
        }
    }
    let adblock = root.join("rulesets/AdBlock");
    if adblock.is_dir() {
        for entry in fs::read_dir(&adblock).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            if !entry.file_type().map_err(|e| e.to_string())?.is_file() {
                continue;
            }
            let file = entry.file_name().to_string_lossy().into_owned();
            if !file.starts_with("AdBlock_") || !file.ends_with(".list") {
                continue;
            }
            let content = fs::read_to_string(entry.path()).map_err(|e| e.to_string())?;
            if content.starts_with("# Retired PROMAX shard") && parse_rules(&content).is_empty() {
                for path in [entry.path(), adblock.join("github").join(&file)] {
                    match fs::remove_file(&path) {
                        Ok(()) => removed += 1,
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
                        Err(error) => {
                            return Err(format!("cannot retire {}: {error}", path.display()));
                        }
                    }
                }
            }
        }
        for file in ["reject-drop.list", "reject-no-drop.list"] {
            for directory in ["rulesets/AdBlock", "rulesets/AdBlock/github"] {
                let path = root.join(directory).join(file);
                match fs::remove_file(&path) {
                    Ok(()) => removed += 1,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(format!("cannot retire {}: {e}", path.display())),
                }
            }
        }
    }
    Ok(removed)
}

/// Normalize every upstream-derived category, including Direct, through the
/// same splitter. Non-domain matchers survive only in explicit extra files.
pub fn split_published_rulesets(root: &Path) -> Result<(), String> {
    let directory = root.join("rulesets/RULE-SET");
    let mut names = Vec::new();
    for entry in fs::read_dir(&directory).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.file_type().map_err(|e| e.to_string())?.is_file()
            && let Some(stem) = name.strip_suffix(".list")
            && stem != "AdBlock"
        {
            names.push(
                stem.strip_suffix("_ip")
                    .or_else(|| stem.strip_suffix("_extra"))
                    .unwrap_or(stem)
                    .to_string(),
            );
        }
    }
    names.sort();
    names.dedup();
    for name in names {
        let paths: Vec<PathBuf> = ["", "_ip", "_extra"]
            .iter()
            .map(|suffix| directory.join(format!("{name}{suffix}.list")))
            .filter(|path| path.is_file())
            .collect();
        let mut count = 0;
        for path in &paths {
            count += read_rules(path)?.len();
        }
        if count == 0 {
            for path in paths {
                fs::remove_file(&path).map_err(|error| {
                    format!("cannot remove empty ruleset {}: {error}", path.display())
                })?;
            }
        } else {
            crate::process_ruleset(crate::RulesetInput {
                name: &name,
                target_dir: &directory,
                conflict_domains: &[],
                skip_conflict: false,
                description: "Current typed ruleset; policy selected by consumer",
                local_paths: &paths,
                remote_content: "",
            })?;
        }
    }
    // A game client process is not a store URL. Keep an explicit Direct
    // process match instead of publishing it again as a web-only route.
    let direct = read_optional_rules(&directory.join("Direct_extra.list"))?;
    for (name, owners) in [
        ("Gaming_Web_extra", direct),
        ("GlobalProxy_extra", published_extra_owners(&directory)?),
    ] {
        let path = directory.join(format!("{name}.list"));
        let mut rules = read_optional_rules(&path)?;
        let before = rules.len();
        rules.retain(|rule| !owners.contains(rule));
        if before != rules.len() {
            write_rules(&path, name, &rules)?;
        }
    }
    let adblock = root.join("rulesets/AdBlock");
    let httpdns: Vec<PathBuf> = ["HTTPDNS_Hijack.list", "HTTPDNS_Hijack_ip.list"]
        .iter()
        .map(|name| adblock.join(name))
        .filter(|path| path.is_file())
        .collect();
    if !httpdns.is_empty() {
        crate::process_ruleset(crate::RulesetInput {
            name: "HTTPDNS_Hijack",
            target_dir: &adblock,
            conflict_domains: &[],
            skip_conflict: false,
            description: "HTTPDNS endpoints; domain and IP matchers published separately",
            local_paths: &httpdns,
            remote_content: "",
        })?;
    }
    Ok(())
}

// Only final subscriptions can satisfy a fallback. Compiled inputs may
// still be present in RULE-SET until the end of a full update.
fn published_extra_owners(directory: &Path) -> Result<BTreeSet<String>, String> {
    let mut owners = BTreeSet::new();
    for entry in fs::read_dir(directory).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let file = entry.file_name();
        let Some(name) = file.to_str().and_then(|s| s.strip_suffix("_extra.list")) else {
            continue;
        };
        if name != "GlobalProxy"
            && !compiled_input(name)
            && entry.file_type().map_err(|e| e.to_string())?.is_file()
        {
            owners.extend(read_rules(&entry.path())?);
        }
    }
    Ok(owners)
}

pub fn validate_published_layout(root: &Path) -> Result<Vec<String>, String> {
    let directory = root.join("rulesets/RULE-SET");
    let mut errors = Vec::new();
    for entry in fs::read_dir(&directory).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if !entry.file_type().map_err(|e| e.to_string())?.is_file() {
            continue;
        }
        let file = entry.file_name().to_string_lossy().into_owned();
        let Some(name) = file.strip_suffix(".list") else {
            continue;
        };
        let base = name
            .strip_suffix("_ip")
            .or_else(|| name.strip_suffix("_extra"))
            .unwrap_or(name);
        if INTERNAL_RULESETS.contains(&base) || matches!(base, "AdBlock" | "AI" | "us") {
            errors.push(format!("retired subscription remains published: {file}"));
        }
        let rules = read_rules(&entry.path())?;
        if rules.is_empty() {
            errors.push(format!("empty ruleset remains published: {file}"));
        }
        for rule in rules {
            let kind = rule.split(',').next().unwrap_or("");
            let domain = matches!(
                kind,
                "DOMAIN" | "DOMAIN-SUFFIX" | "DOMAIN-KEYWORD" | "DOMAIN-WILDCARD" | "DOMAIN-REGEX"
            );
            let ip = matches!(kind, "IP-CIDR" | "IP-CIDR6" | "IP-ASN" | "GEOIP");
            if (name.ends_with("_ip") && !ip)
                || (name.ends_with("_extra") && (domain || ip))
                || (!name.ends_with("_ip") && !name.ends_with("_extra") && !domain)
            {
                errors.push(format!(
                    "{file} contains a matcher outside its declared type: {kind}"
                ));
                break;
            }
        }
    }
    Ok(errors)
}

fn read_jp_ownership(root: &Path) -> Result<BTreeSet<String>, String> {
    let mut owned = read_rules(&root.join("rulesets/Sources/custom/JP_manual.list"))?;
    owned.extend(read_rules(&input_path(root, "Pixiv", ""))?);
    Ok(owned)
}

fn jp_covers(boundary: &RuleBoundary, rule: &str) -> bool {
    // Only a complete literal tail after the last wildcard can prove ownership.
    // cdn-msp?.18comic.vip is inside 18comic.vip; *.vip is not.
    boundary.covers(rule)
        || rule
            .strip_prefix("DOMAIN-WILDCARD,")
            .and_then(|host| host.rsplit_once(['*', '?']))
            .and_then(|(_, tail)| tail.split_once('.'))
            .is_some_and(|(_, suffix)| boundary.suffix_ancestor(suffix))
}

pub fn enforce_jp_ownership(root: &Path) -> Result<usize, String> {
    let owned = read_jp_ownership(root)?;
    let boundary = RuleBoundary::from_rules(&owned);
    let directory = root.join("rulesets/RULE-SET");
    let mut removed = 0;
    for entry in fs::read_dir(&directory).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if !entry.file_type().map_err(|e| e.to_string())?.is_file() {
            continue;
        }
        let file = entry.file_name().to_string_lossy().into_owned();
        let Some(name) = file.strip_suffix(".list") else {
            continue;
        };
        if name == "JP" || name == "Pixiv" || name.ends_with("_ip") || name.ends_with("_extra") {
            continue;
        }
        let mut rules = read_rules(&entry.path())?;
        let before = rules.len();
        rules.retain(|rule| !jp_covers(&boundary, rule));
        let count = before - rules.len();
        if count > 0 {
            write_rules(&entry.path(), name, &rules)?;
            removed += count;
        }
    }
    Ok(removed)
}

#[derive(Default)]
struct UpdatePlan {
    routes: Vec<Manifest>,
    dns: BTreeMap<String, FeedUse>,
}
impl UpdatePlan {
    // A truncated shared response must look unavailable to both consumers.
    fn check_shared(&self, downloads: &mut HashMap<String, String>) {
        for url in self.dns.keys() {
            if url.starts_with("https://ruleset.skk.moe/")
                && let Some(input) = downloads.get(url)
                && let Err(error) = super::helper_hosts::check_sukka(input)
            {
                eprintln!("[WARN] {}: {error}", crate::redact_url(url));
                downloads.remove(url);
            }
        }
    }

    fn urls(&self) -> BTreeSet<&str> {
        self.routes
            .iter()
            .flat_map(|manifest| &manifest.remote_urls)
            .chain(self.dns.keys())
            .map(String::as_str)
            .collect()
    }
}

fn discover_manifests(root: &Path) -> Result<Vec<Manifest>, String> {
    Ok(discover_plan(root)?.routes)
}

fn discover_plan(root: &Path) -> Result<UpdatePlan, String> {
    let directory = root.join("rulesets/Sources/Links");
    let mut paths: Vec<PathBuf> = fs::read_dir(&directory)
        .map_err(|error| error.to_string())?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with("_sources.list") && !name.starts_with("AdBlock"))
        })
        .collect();
    paths.sort();

    let mut plan = UpdatePlan::default();
    for path in paths {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_suffix("_sources.list"))
            .ok_or_else(|| format!("invalid ruleset manifest name: {}", path.display()))?
            .to_string();
        let content = fs::read_to_string(&path).map_err(|error| error.to_string())?;
        let mut local_paths = BTreeSet::new();
        let mut remote_urls = BTreeSet::new();
        for (number, line) in super::source_registry::manifest_lines(&content) {
            let usage = FeedUse::parse(&name, &line)
                .map_err(|e| format!("{name}_sources.list:{number}: {e}"))?;
            let source = super::source_registry::location(&line);
            if source.is_empty() {
                continue;
            }
            if source.starts_with("https://") || source.starts_with("http://") {
                if usage != FeedUse::Routing
                    && (!is_removable_template_source_url(source)
                        || plan.dns.insert(source.to_owned(), usage).is_some())
                {
                    return Err(format!(
                        "{name}_sources.list:{number}: invalid or repeated DNS input"
                    ));
                }
                if usage.routes() {
                    remote_urls.insert(source.to_string());
                }
            } else {
                let resolved = path
                    .parent()
                    .unwrap_or(&directory)
                    .join(source)
                    .components()
                    .collect::<PathBuf>();
                local_paths.insert(resolved);
            }
        }
        plan.routes.push(Manifest {
            name,
            local_paths: local_paths.into_iter().collect(),
            remote_urls: remote_urls.into_iter().collect(),
        });
    }
    Ok(plan)
}

fn downloader() -> Downloader {
    Downloader::new(DownloadConfig {
        attempts: 3,
        timeout: Duration::from_secs(75),
        batch_timeout: Duration::from_secs(10 * 60),
        backoff: Duration::from_secs(1),
        concurrency: 4,
        max_bytes: 32 * 1024 * 1024,
        max_total_bytes: 256 * 1024 * 1024,
    })
}

pub(super) const CLASSICAL_GEOSITE: &str =
    "https://raw.githubusercontent.com/MetaCubeX/meta-rules-dat/meta/geo/geosite/classical/";
const V2FLY_GEOSITE: &str =
    "https://raw.githubusercontent.com/v2fly/domain-list-community/master/data/";

// DLC services sometimes include parked brand variants, cross-region domains
// or shared infrastructure. Keep the reviewed matcher as well as the hostname.
fn reviewed_v2fly_rules(category: &str, source: &str) -> Option<&'static [(Kind, &'static str)]> {
    use Kind::DomainSuffix;
    Some(match source.strip_prefix(V2FLY_GEOSITE)? {
        // A shared feed is downloaded once, but each storefront belongs to one region.
        "amazon" => match category {
            "DE" => &[(DomainSuffix, "amazon.de")],
            "FR" => &[(DomainSuffix, "amazon.fr")],
            "GB" => &[(DomainSuffix, "amazon.co.uk")],
            "IN" => &[(DomainSuffix, "amazon.in")],
            "NL" => &[(DomainSuffix, "amazon.nl")],
            "SG" => &[(DomainSuffix, "amazon.sg")],
            _ => return None,
        },
        "shopee" => match category {
            "SG" => &[(DomainSuffix, "shopee.sg")],
            "MY" => &[(DomainSuffix, "shopee.com.my")],
            _ => return None,
        },
        "asahi" if category == "RegionJP" => &[
            (DomainSuffix, "asagaku.com"),
            (DomainSuffix, "asahi.com"),
            (DomainSuffix, "asahicom.jp"),
            (DomainSuffix, "nikkansports.com"),
        ],
        "kyodonews" if category == "RegionJP" => &[
            (DomainSuffix, "47news.jp"),
            (DomainSuffix, "kyodoimages.jp"),
            (DomainSuffix, "kyodonews.jp"),
            (DomainSuffix, "kyodonews.net"),
            (DomainSuffix, "nna.jp"),
        ],
        "nikkei" if category == "RegionJP" => &[
            (DomainSuffix, "nikkei.co.jp"),
            (DomainSuffix, "nikkei.com"),
            (DomainSuffix, "nikkei.jp"),
            (DomainSuffix, "nikkei4946.com"),
            (DomainSuffix, "nikkeibp.co.jp"),
        ],
        "scmp" if category == "RegionHK" => {
            &[(DomainSuffix, "i-scmp.com"), (DomainSuffix, "scmp.com")]
        }
        "singtaonewscorp" if category == "RegionHK" => &[
            (DomainSuffix, "eastweek.com.hk"),
            (DomainSuffix, "hkheadline.com"),
            (DomainSuffix, "singtao.com"),
            (DomainSuffix, "singtaonewscorp.com"),
            (DomainSuffix, "stheadline.com"),
            (DomainSuffix, "thestandard.com.hk"),
        ],
        "zaobao" if category == "SG" => &[
            (DomainSuffix, "zaobao.com"),
            (DomainSuffix, "zaobao.com.sg"),
            (DomainSuffix, "zaobao.sg"),
        ],
        "ft" if category == "GB" => &[
            (DomainSuffix, "ft.com"),
            (DomainSuffix, "ftadviser.com"),
            (DomainSuffix, "investorschronicle.co.uk"),
        ],
        "theguardian" if category == "GB" => &[
            (DomainSuffix, "guardianapis.com"),
            (DomainSuffix, "guim.co.uk"),
            (DomainSuffix, "guimcode.co.uk"),
            (DomainSuffix, "theguardian.com"),
        ],
        "thetimes" if category == "GB" => &[
            (DomainSuffix, "mytimesplus.co.uk"),
            (DomainSuffix, "thesundaytimes.co.uk"),
            (DomainSuffix, "thetimes.co.uk"),
            (DomainSuffix, "timesmembership.com"),
        ],
        "coupang" if category == "KR" => &[
            (DomainSuffix, "coupang.com"),
            (DomainSuffix, "coupangcdn.com"),
        ],
        "kakao" if category == "KR" => &[
            (DomainSuffix, "daum.net"),
            (DomainSuffix, "daumcdn.net"),
            (DomainSuffix, "daumkakao.io"),
            (DomainSuffix, "kakao.com"),
            (DomainSuffix, "kakao.co.kr"),
            (DomainSuffix, "kakaocdn.net"),
            (DomainSuffix, "kakaocorp.com"),
            (DomainSuffix, "kakaomobility.com"),
            (DomainSuffix, "kakaopay.com"),
            (DomainSuffix, "onkakao.net"),
        ],
        "naver" if category == "KR" => &[
            (DomainSuffix, "naver.com"),
            (DomainSuffix, "naver.me"),
            (DomainSuffix, "naver.net"),
            (DomainSuffix, "navercorp.com"),
            (DomainSuffix, "naverfincorp.com"),
            (DomainSuffix, "naverlabs.com"),
            (DomainSuffix, "pstatic.net"),
        ],
        // The upstream game-download category also contains store, marketing and OS update hosts.
        "category-game-platforms-download" => &[
            (Kind::Domain, "cloudflare.epicgamescdn.com"),
            (Kind::Domain, "content.cdp.bethesda.net"),
            (Kind::Domain, "download.cdp.bethesda.net"),
            (Kind::Domain, "eu.cdn.blizzard.com"),
            (Kind::Domain, "gog-cdn-fastly-cp77.gog.com"),
            (Kind::Domain, "gog-cdn-fastly.gog.com"),
            (Kind::Domain, "kr.cdn.blizzard.com"),
            (Kind::Domain, "lol.secure.dyn.riotcdn.net"),
            (Kind::Domain, "riot-client.secure.dyn.riotcdn.net"),
            (Kind::Domain, "us.cdn.blizzard.com"),
            (Kind::Domain, "valorant.secure.dyn.riotcdn.net"),
            (Kind::Domain, "wildrift.secure.dyn.riotcdn.net"),
        ],
        "elevenlabs" => &[
            (DomainSuffix, "elevenlabs.com"),
            (DomainSuffix, "elevenlabs.io"),
            (DomainSuffix, "elevenlabsusercontent.com"),
        ],
        // The playback endpoint already matches StreamUS's bamgrid.com suffix.
        "hulu" => &[(DomainSuffix, "hulu.com")],
        "tubi" => &[(DomainSuffix, "tubi.tv"), (DomainSuffix, "tubitv.com")],
        "plutotv" => &[(DomainSuffix, "pluto.tv")],
        "litv" => &[(DomainSuffix, "ofiii.com")],
        "ftv" => &[(DomainSuffix, "4gtv.tv")],
        // Only the named playback endpoints, never the shared CDN or reporting API.
        "bbc" => &[
            (Kind::Domain, "aod-pod-uk-live.akamaized.net"),
            (Kind::Domain, "ve-dash-uk-live.akamaized.net"),
            (Kind::Domain, "ve-uhd-push-uk-live.akamaized.net"),
            (Kind::Domain, "vs-cmaf-pushb-ww-live.akamaized.net"),
            (Kind::Domain, "vs-hls-push-uk-live.akamaized.net"),
            (Kind::Domain, "vs-hls-pushb-uk-live.akamaized.net"),
        ],
        "tumblr" => &[(DomainSuffix, "tumblr.com")],
        _ => return None,
    })
}

fn is_geosite_supplement(source: &str) -> bool {
    source.starts_with(CLASSICAL_GEOSITE) || source.starts_with(V2FLY_GEOSITE)
}

fn portable_geosite(category: &str, source: &str, content: &str) -> Result<String, String> {
    use std::fmt::Write as _;
    let mainland_service = category == "Direct"
        && source
            .strip_prefix(CLASSICAL_GEOSITE)
            .is_some_and(|name| name.starts_with("category-") && name.ends_with("-cn.list"));
    let mut output = String::new();
    let mut excluded = 0;
    let rules = if source.starts_with(V2FLY_GEOSITE) {
        let approved = reviewed_v2fly_rules(category, source).ok_or_else(|| {
            format!(
                "unreviewed GeoSite source for {category}: {}",
                crate::redact_url(source)
            )
        })?;
        v2fly_host_rules(content)
            .filter(|rule| approved.contains(&(rule.kind, rule.value)))
            .collect()
    } else {
        parse_geosite(content).map_err(|error| format!("{}: {error}", crate::redact_url(source)))?
    };
    for rule in rules {
        // Country lists mix domestic brands, overseas editions and shared service endpoints.
        if mainland_service
            && (!rule.value.ends_with(".cn") || psl::domain_str(rule.value).is_none())
        {
            excluded += 1;
            continue;
        }
        if matches!(rule.kind, Kind::Domain | Kind::DomainSuffix) {
            let row = format!("{},{}", rule.kind.as_str(), rule.value);
            if let Some(rule) = crate::normalize_rule(&row) {
                writeln!(output, "{rule}").expect("writing to a string");
            } else {
                excluded += 1;
            }
        } else {
            // Existing ownership guards reason about exact and suffix hosts.
            // Do not broaden a regex/keyword into one of those host matchers.
            excluded += 1;
        }
    }
    if output.is_empty() {
        return Err(format!(
            "no portable GeoSite rules in {}",
            crate::redact_url(source)
        ));
    }
    if excluded > 0 {
        println!(
            "[INFO] GeoSite {}: {excluded} rules outside the portable host subset",
            crate::redact_url(source)
        );
    }
    Ok(output)
}

#[cfg(test)]
#[test]
fn regional_feeds_cannot_expand_to_other_stores_or_shared_infrastructure() {
    let amazon = format!("{V2FLY_GEOSITE}amazon");
    let feeds = "amazon.fr\namazon.de\namazon.com\namazonaws.com\nfull:amazon.sg\n";
    assert_eq!(
        portable_geosite("FR", &amazon, feeds).unwrap(),
        "DOMAIN-SUFFIX,amazon.fr\n"
    );
    assert_eq!(
        portable_geosite("DE", &amazon, feeds).unwrap(),
        "DOMAIN-SUFFIX,amazon.de\n"
    );
    assert!(portable_geosite("SG", &amazon, feeds).is_err());
    assert!(portable_geosite("KR", &amazon, feeds).is_err());
    for (category, source, accepted, excluded) in [
        ("GB", "ft", "ft.com", "ftchinese.com"),
        ("GB", "thetimes", "thetimes.co.uk", "thetimes.ie"),
        (
            "GB",
            "theguardian",
            "theguardian.com",
            "gu-web.net\nguardianapps.co.uk",
        ),
        (
            "RegionHK",
            "singtaonewscorp",
            "singtao.com",
            "singtaousa.com",
        ),
        (
            "RegionJP",
            "asahi",
            "asahi.com",
            "full:asahishimbun.sc.omtrdc.net",
        ),
    ] {
        let url = format!("{V2FLY_GEOSITE}{source}");
        let mixed = format!("{accepted}\n{excluded}\nunknown.example\n");
        assert_eq!(
            portable_geosite(category, &url, &mixed).unwrap(),
            format!("DOMAIN-SUFFIX,{accepted}\n")
        );
        assert!(portable_geosite("KR", &url, &mixed).is_err());
    }
    let kakao = format!("{V2FLY_GEOSITE}kakao");
    assert_eq!(
        portable_geosite(
            "KR",
            &kakao,
            "daum.net\nkakao.com\nkakaotalk.jp\nkgslb.com\nkakaocloud.com\nmelon.com\nfull:kakaocdn.net"
        )
        .unwrap(),
        "DOMAIN-SUFFIX,daum.net\nDOMAIN-SUFFIX,kakao.com\n"
    );
    assert!(portable_geosite("JP", &kakao, "kakao.com").is_err());
    let naver = format!("{V2FLY_GEOSITE}naver");
    assert_eq!(
        portable_geosite(
            "KR",
            &naver,
            "naver.com\ninclude:line\nnaver.jp\nwebtoons.com\nncloud.com\nnaverads.com"
        )
        .unwrap(),
        "DOMAIN-SUFFIX,naver.com\n"
    );
}

#[cfg(test)]
#[test]
fn geosite_supplements_keep_exact_and_suffix_semantics() {
    let input = "DOMAIN,one.example.test\nDOMAIN-SUFFIX,example.test\nDOMAIN-SUFFIX,com\nDOMAIN-KEYWORD,example\nDOMAIN-REGEX,^host[0-9]{1,3}\\.example\\.test$\n";
    let output = portable_geosite("GlobalProxy", "fixture", input).unwrap();
    assert_eq!(
        output,
        "DOMAIN,one.example.test\nDOMAIN-SUFFIX,example.test\n"
    );
    assert!(
        portable_geosite(
            "GlobalProxy",
            "fixture",
            "DOMAIN,host.test,unexpected-policy"
        )
        .is_err()
    );

    let banks = format!("{CLASSICAL_GEOSITE}category-bank-cn.list");
    let mixed = "DOMAIN-SUFFIX,com.cn\nDOMAIN,login.bank.cn\nDOMAIN-SUFFIX,bank.com.cn\nDOMAIN-SUFFIX,global.com\nDOMAIN-SUFFIX,bank.cn.example.org\n";
    assert_eq!(
        portable_geosite("Direct", &banks, mixed).unwrap(),
        "DOMAIN,login.bank.cn\nDOMAIN-SUFFIX,bank.com.cn\n"
    );
    let games = format!("{V2FLY_GEOSITE}category-game-platforms-download");
    let mixed = "full:download.cdp.bethesda.net\nfull:recommendations-api.gog.com\nfull:dl.delivery.mp.microsoft.com @cn\ndomain:us.cdn.blizzard.com\ninclude:steam\n";
    assert_eq!(
        portable_geosite("Gaming_Download", &games, mixed).unwrap(),
        "DOMAIN,download.cdp.bethesda.net\n"
    );
    let hulu = format!("{V2FLY_GEOSITE}hulu");
    let input = "domain:hulu.com # US service\nhulu.jp\nhulu.playback.edge.bamgrid.com\nfull:hulu.playback.edge.bamgrid.com\ninclude:disney\n";
    assert_eq!(
        portable_geosite("StreamUS", &hulu, input).unwrap(),
        "DOMAIN-SUFFIX,hulu.com\n"
    );
    assert!(v2fly_host_rules(input).any(|rule| {
        rule.kind == Kind::Domain && rule.value == "hulu.playback.edge.bamgrid.com"
    }));
    assert!(portable_geosite("StreamUS", &hulu, "hulu.com @ads\nregexp:hulu.com\n").is_err());
    let bbc = format!("{V2FLY_GEOSITE}bbc");
    assert_eq!(
        portable_geosite("StreamGB", &bbc, "full:ve-dash-uk-live.akamaized.net\nve-dash-uk-live.akamaized.net\nakamaized.net\nbbc-reporting-api.app\n").unwrap(),
        "DOMAIN,ve-dash-uk-live.akamaized.net\n"
    );
}

const SEARXNG_INSTANCES: &str =
    "https://raw.githubusercontent.com/searxng/searx-instances/master/searxinstances/instances.yml";

fn searxng_hosts(content: &str) -> Result<String, String> {
    // Only the top-level HTTPS origins identify public instances. Nested URLs
    // describe alternate transports and must never turn into routing rules.
    let mut rules = BTreeSet::new();
    for line in content.lines() {
        let Some(origin) = line.strip_prefix("https://") else {
            continue;
        };
        let Some(host) = origin
            .trim_end()
            .strip_suffix(": {}")
            .or_else(|| origin.trim_end().strip_suffix(':'))
        else {
            continue;
        };
        let host = host.trim_end_matches('/');
        if host.split('.').count() < 2
            || host.parse::<std::net::IpAddr>().is_ok()
            || [
                "onion",
                "local",
                "localhost",
                "internal",
                "arpa",
                "test",
                "invalid",
            ]
            .contains(&host.rsplit('.').next().unwrap_or_default())
            || !host.split('.').all(|label| {
                !label.is_empty()
                    && label.len() <= 63
                    && !label.starts_with('-')
                    && !label.ends_with('-')
                    && label
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            })
        {
            continue;
        }
        if let Some(rule) = crate::normalize_rule(&format!("DOMAIN,{host}")) {
            rules.insert(rule);
        }
    }
    if rules.is_empty() {
        return Err("no public HTTPS search instance hosts in SearXNG source".into());
    }
    Ok(rules.into_iter().collect::<Vec<_>>().join("\n"))
}

#[test]
fn search_instances_are_exact_public_origins() {
    let sample = "https://search.example.org: {}\nhttps://search.example.org/:\n  additional_urls:\n    https://alias.example.net: redirect\nhttps://bad.local: {}\nhttps://example.org/search: {}\nhttps://127.0.0.1: {}\nhttps://user@example.org: {}\n";
    assert_eq!(searxng_hosts(sample).unwrap(), "DOMAIN,search.example.org");
    assert!(searxng_hosts("unexpected format").is_err());
}

fn remote_content(
    category: &str,
    remote_urls: &[String],
    downloads: &HashMap<String, String>,
) -> Result<String, String> {
    let (source_count, content_bytes) = remote_urls
        .iter()
        .filter_map(|url| downloads.get(url))
        .fold((0usize, 0usize), |(count, bytes), content| {
            (count + 1, bytes.saturating_add(content.len()))
        });
    let capacity = content_bytes.saturating_add(source_count.saturating_sub(1));
    let mut output = String::with_capacity(capacity);
    let mut first_source = true;
    for url in remote_urls {
        if let Some(content) = downloads.get(url) {
            if !first_source {
                output.push('\n');
            }
            if category == "RegionalServices" {
                output.push_str(&regions::project(content)?);
            } else if let Some(file) = url.strip_prefix(reviewed::CACHE) {
                output.push_str(&reviewed::packages(category, file, content)?);
            } else if url == reviewed::CHANNELS {
                output.push_str(&reviewed::stations(category, content)?);
            } else if url == SEARXNG_INSTANCES {
                output.push_str(&searxng_hosts(content)?);
            } else if is_geosite_supplement(url) {
                output.push_str(&portable_geosite(category, url, content)?);
            } else {
                output.push_str(content);
            }
            first_source = false;
        }
    }
    Ok(output)
}

/// Refresh the reviewed GeoSite supplements on top of the last good categories
/// without refreshing unrelated remote sources.
pub(crate) fn refresh_geosite_supplements(root: &Path) -> Result<(), String> {
    let manifests = discover_manifests(root)?;
    let urls: BTreeSet<_> = manifests
        .iter()
        .flat_map(|manifest| &manifest.remote_urls)
        .filter(|url| is_geosite_supplement(url))
        .cloned()
        .collect();
    let batch = downloader().download_many(&urls);
    if batch.contents.len() != urls.len() {
        return Err("one or more reviewed GeoSite sources could not be refreshed".into());
    }
    let mut changes = Vec::new();
    for manifest in manifests {
        let sources: Vec<_> = manifest
            .remote_urls
            .into_iter()
            .filter(|url| is_geosite_supplement(url))
            .collect();
        if sources.is_empty() {
            continue;
        }
        let path = input_path(root, &manifest.name, "");
        let mut rules = read_rules(&path)?;
        let before = rules.len();
        rules.extend(parse_rules(&remote_content(
            &manifest.name,
            &sources,
            &batch.contents,
        )?));
        println!(
            "[INFO] {}: {} new unique rows from reviewed GeoSite sources",
            manifest.name,
            rules.len() - before
        );
        if rules.len() != before {
            changes.push((path, manifest.name, rules));
        }
    }
    for (path, name, rules) in changes {
        write_rules(&path, &name, &rules)?;
    }
    consolidate_rulesets(root)?;
    split_gaming_rules(root)?;
    enforce_category_boundaries(root)?;
    enforce_jp_ownership(root)?;
    Ok(())
}

fn process_manifest(
    root: &Path,
    manifest: &Manifest,
    downloads: &HashMap<String, String>,
) -> Result<(), String> {
    let missing_local: Vec<String> = manifest
        .local_paths
        .iter()
        .filter(|path| !path.is_file())
        .map(|path| path.display().to_string())
        .collect();
    if !missing_local.is_empty() {
        return Err(format!(
            "missing local source(s): {}",
            missing_local.join(", ")
        ));
    }
    let missing_remote: Vec<&str> = manifest
        .remote_urls
        .iter()
        .filter(|url| !downloads.contains_key(*url))
        .map(String::as_str)
        .collect();
    if !missing_remote.is_empty() {
        return Err(format!(
            "missing remote source(s): {}",
            missing_remote
                .iter()
                .map(|url| crate::redact_url(url))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }

    let target = root.join(if compiled_input(&manifest.name) {
        "rulesets/Sources/compiled"
    } else {
        "rulesets/RULE-SET"
    });
    fs::create_dir_all(&target).map_err(|error| error.to_string())?;
    let mut remote_content = remote_content(&manifest.name, &manifest.remote_urls, downloads)?;
    if manifest.name == "Apple" {
        let aliases = read_apple_alias_rules(root)?;
        if !aliases.is_empty() {
            remote_content.push('\n');
            for alias in aliases {
                remote_content.push_str(&alias);
                remote_content.push('\n');
            }
        }
    }
    // Exact shared hosts stay with their parent service, not the app using them.
    let mut conflicts = if matches!(manifest.name.as_str(), "AI_direct" | "AI_proxy") {
        [
            "algolia.net",
            "api.github.com",
            "api.microsoftapp.net",
            "api.msn.com",
            "apis.google.com",
            "assets.msn.com",
            "auth0.com",
            "challenges.cloudflare.com",
            "client-api.arkoselabs.com",
            "edgeservices.bing.com",
            "envato-static.com",
            "envato.com",
            "envatousercontent.com",
            "identrust.com",
            "intercom.io",
            "intercomcdn.com",
            "launchdarkly.com",
            "location.microsoft.com",
            "odc.officeapps.live.com",
            "r.bing.com",
            "self.events.data.microsoft.com",
            "services.bingapis.com",
            "static.cloudflareinsights.com",
            "stripe.com",
            "themeforest.net",
            "www.bing.com",
        ]
        .into_iter()
        .map(str::to_string)
        .collect()
    } else if manifest.name == "SocialMedia" {
        [
            "adsgram.ai",
            "snssdk.com",
            "bytedapm.com",
            "zijieapi.com",
            "bytednsdoc.com",
        ]
        .into_iter()
        .map(str::to_string)
        .collect()
    } else if manifest.name == "Pixiv" {
        // The ecosystem aggregate also names its advertising domain.
        vec!["ads-pixiv.net".to_string()]
    } else if manifest.name == "Netflix" {
        // Shared AWS region, not a Netflix service boundary.
        vec!["us-west-2.amazonaws.com".to_string()]
    } else if manifest.name == "StreamGB" {
        // Keep reviewed BBC playback hosts instead of matching unrelated UK traffic.
        ["uk-live", "uk", "co.uk", "dotmetrics.net"]
            .map(String::from)
            .into()
    } else if manifest.name == "StreamTW" {
        ["digicert.com", "gvt1.com"].map(String::from).into()
    } else if manifest.name == "StreamHK" {
        [
            "mobileanalytics.us-east-1.amazonaws.com",
            "cognito-identity.us-east-1.amazonaws.com",
        ]
        .map(String::from)
        .into()
    } else if manifest.name == "StreamUS" {
        // Hulu Japan and shared AWS API gateways are not US streaming services.
        [
            "hulu.jp",
            "execute-api.ap-southeast-1.amazonaws.com",
            "execute-api.us-east-1.amazonaws.com",
        ]
        .map(String::from)
        .into()
    } else {
        Vec::new()
    };
    if manifest.name != "GlobalProxy" {
        // Shared providers belong to the fallback; exact app/region project hosts remain.
        conflicts.extend(
            [
                "sentry.io",
                "bam.nr-data.net",
                "js-agent.newrelic.com",
                "mobile-collector.newrelic.com",
            ]
            .into_iter()
            .map(str::to_string),
        );
    }
    crate::process_ruleset(crate::RulesetInput {
        name: &manifest.name,
        target_dir: &target,
        conflict_domains: &conflicts,
        skip_conflict: false,
        description: "Rust-merged canonical ruleset",
        local_paths: &manifest.local_paths,
        remote_content: &remote_content,
    })
    .map_err(|error| format!("Rust ruleset merge failed for {}: {error}", manifest.name))
}

pub(crate) fn refresh_helper_dns(root: &Path) -> Result<(), String> {
    let plan = discover_plan(root)?;
    if plan.dns.is_empty() {
        return Err("no registered DNS sources".into());
    }
    println!("[INFO] refreshing {} Helper DNS feeds", plan.dns.len());
    let mut batch = downloader().download_many(plan.dns.keys());
    plan.check_shared(&mut batch.contents);
    super::helper_hosts::steering::refresh(root, &plan.dns, &batch.contents)?;
    super::helper_hosts::steering::validate(root)?;
    let version = crate::publication_now().strftime("%Y.%m.%d").to_string();
    super::firewall_sync::refresh_dns_modules(root, &version)?;
    super::functional_update::flclash_helpers_only(root)?;
    crate::update_cli::stamp_modules(root)?;
    super::firewall_sync::validate_published_helpers(root)
}

pub fn run_general_updates(root: &Path) -> Vec<String> {
    let plan = match discover_plan(root) {
        Ok(plan) => plan,
        Err(error) => return vec![error],
    };
    let urls = plan.urls();
    println!(
        "[INFO] refreshing {} general ruleset(s) and {} Helper DNS feed(s) from {} unique remote source(s)",
        plan.routes.len(),
        plan.dns.len(),
        urls.len()
    );
    let mut batch = downloader().download_many(urls);
    plan.check_shared(&mut batch.contents);
    for failure in &batch.failures {
        eprintln!(
            "[WARN] general source unavailable: {} ({})",
            crate::redact_url(&failure.url),
            failure.error
        );
    }

    let mut failures = Vec::new();
    if !plan.dns.is_empty() {
        match super::helper_hosts::steering::refresh(root, &plan.dns, &batch.contents) {
            Ok(()) => println!("[SUCCESS] refreshed Helper DNS sets from the shared batch"),
            Err(error) => {
                eprintln!("[WARN] Helper DNS refresh incomplete: {error}");
                failures.push("Helper DNS".into());
            }
        }
    }
    for manifest in &plan.routes {
        match process_manifest(root, manifest, &batch.contents) {
            Ok(()) => println!("[SUCCESS] general ruleset refreshed: {}", manifest.name),
            Err(error) => {
                eprintln!(
                    "[WARN] general ruleset kept at last validated version: {} ({error})",
                    manifest.name
                );
                failures.push(manifest.name.clone());
            }
        }
    }
    failures
}

fn read_rules(path: &Path) -> Result<BTreeSet<String>, String> {
    let content = fs::read_to_string(path).map_err(|error| error.to_string())?;
    Ok(parse_rules(&content))
}

fn parse_rules(content: &str) -> BTreeSet<String> {
    content
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            if line.starts_with("IP-") || line.starts_with("GEOIP,") {
                crate::normalize_rule(line).unwrap_or_else(|| line.to_string())
            } else {
                line.to_string()
            }
        })
        .collect()
}

fn read_optional_rules(path: &Path) -> Result<BTreeSet<String>, String> {
    match fs::read_to_string(path) {
        Ok(content) => Ok(parse_rules(&content)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            crate::verify_missing_directory(path)?;
            Ok(BTreeSet::new())
        }
        Err(error) => Err(format!("cannot read {}: {error}", path.display())),
    }
}

const CONSOLIDATED_RULESETS: &[(&str, &[&str])] = &[
    ("JP", &["RegionJP"]),
    ("Crypto", &["Binance"]),
    ("HK", &["RegionHK", "StreamHK"]),
    ("MO", &["RegionMO", "StreamMO"]),
    ("TW", &["RegionTW", "StreamTW"]),
    ("Apple", &["Apple", "AppleNews"]),
    (
        "GlobalProxy",
        &["GlobalProxy", "CDN", "Cloudflare", "substore"],
    ),
];

const CONSOLIDATED_REGIONS: &[&str] = &["JP.list", "HK.list", "MO.list", "TW.list"];

/// An input to a final ruleset. A contributor is not a guarantee that every
/// rule survives classification, ownership and deduplication.
#[derive(Debug, PartialEq, Eq)]
pub struct TemplateContributor {
    pub category: String,
    pub remote_sources: Vec<String>,
    pub shared_dns: BTreeSet<String>,
    pub local_sources: Vec<PathBuf>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct TemplateContributors {
    pub contributors: Vec<TemplateContributor>,
    pub warnings: Vec<String>,
}

/// Inspect manifest inputs for a public final ruleset selected by the caller.
/// This does not read template contents or fetch sources.
pub fn template_contributors(
    root: &Path,
    final_name: &str,
) -> Result<TemplateContributors, String> {
    let (base, categories) = checked_template_categories(final_name)?;
    template_contributors_for(root, base, categories)
}

/// Resolve the refresh allowlist in one discovery pass, without rendering inspection details.
pub fn template_manifest_paths(root: &Path, names: &[String]) -> Result<Vec<String>, String> {
    let mut categories = HashSet::new();
    for name in names {
        categories.extend(checked_template_categories(name)?.1);
    }
    Ok(discover_manifests(root)?
        .into_iter()
        .filter(|manifest| categories.contains(manifest.name.as_str()))
        .map(|manifest| format!("rulesets/Sources/Links/{}_sources.list", manifest.name))
        .collect())
}

fn checked_template_categories(final_name: &str) -> Result<(&str, Vec<&str>), String> {
    if final_name.is_empty()
        || !final_name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
    {
        return Err("invalid final ruleset name".into());
    }
    Ok(template_categories(final_name))
}

pub(crate) fn template_categories(final_name: &str) -> (&str, Vec<&str>) {
    let base = final_name
        .strip_suffix("_extra")
        .or_else(|| final_name.strip_suffix("_ip"))
        .unwrap_or(final_name);
    let mut categories: Vec<&str> = CONSOLIDATED_RULESETS
        .iter()
        .find(|(target, _)| *target == base)
        .map(|(_, inputs)| inputs.to_vec())
        .unwrap_or_else(|| match base {
            "Direct" if final_name == "Direct" => vec!["Direct", "MainlandGaming"],
            "Gaming_Download" => vec!["Gaming", "Gaming_Download"],
            "Gaming_Play" | "Gaming_Web" => vec!["Gaming"],
            _ => vec![base],
        });
    if base != final_name {
        categories.retain(|name| !name.starts_with("Region"));
    }
    categories.sort_unstable();
    categories.dedup();
    (base, categories)
}

fn template_contributors_for(
    root: &Path,
    base: &str,
    categories: Vec<&str>,
) -> Result<TemplateContributors, String> {
    let plan = discover_plan(root)?;
    let mut result = TemplateContributors {
        contributors: Vec::new(),
        warnings: vec!["Classification, ownership and deduplication can remove rules from these inputs; this is not per-rule provenance.".into()],
    };
    for category in categories {
        if let Some(manifest) = plan
            .routes
            .iter()
            .find(|manifest| manifest.name == category)
        {
            if manifest
                .remote_urls
                .iter()
                .any(|url| !is_removable_template_source_url(url))
            {
                result.warnings.push(format!("{category} includes unsupported or potentially private URLs; those entries cannot be removed here."));
            }
            result.contributors.push(TemplateContributor {
                category: category.to_owned(),
                shared_dns: manifest
                    .remote_urls
                    .iter()
                    .filter(|url| plan.dns.contains_key(*url))
                    .cloned()
                    .collect(),
                remote_sources: manifest
                    .remote_urls
                    .iter()
                    .map(|url| crate::redact_url(url))
                    .collect(),
                local_sources: manifest
                    .local_paths
                    .iter()
                    .map(|path| path.strip_prefix(root).unwrap_or(path).to_path_buf())
                    .collect(),
            });
        } else if category != "Microsoft_direct" {
            result.warnings.push(format!("{category} has no general source manifest; it may be generated or maintained separately."));
        }
    }
    if let Some(shared) = plan.routes.iter().find(|m| m.name == "RegionalServices")
        && regions::groups(root)?.contains_key(base)
    {
        let sources = shared
            .remote_urls
            .iter()
            .map(|url| crate::redact_url(url))
            .collect::<Vec<_>>();
        result.warnings.push(format!("Read-only regional inputs: RegionalServices_manual.list and {}. Shared across regions; only reviewed hosts apply.", sources.join(", ")));
    }
    match base {
        "Microsoft_direct" => result.warnings.push(format!("Read-only generated exact sign-in hosts (service_ownership.rs): {}", service_ownership::MICROSOFT_SIGN_IN_HOSTS.join(", "))),
        "Microsoft_proxy" => result.warnings.push("Read-only curated ownership inputs: rulesets/Sources/custom/GitHub_manual.list and rulesets/Sources/custom/Microsoft_manual.list; exact sign-in hosts are assigned to Microsoft_direct.".into()),
        "JP" => result.warnings.push("Read-only manual input: rulesets/Sources/custom/JP_manual.list.".into()),
        "Gaming_Download" => result.warnings.push("Read-only inputs: rulesets/Sources/custom/Gaming_Download_manual.list, rulesets/Sources/custom/Gaming_Play_manual.list, and the existing Gaming_Download.list snapshot.".into()),
        "Gaming_Play" | "Gaming_Web" => result.warnings.push("Read-only classification inputs: rulesets/Sources/custom/Gaming_Download_manual.list and rulesets/Sources/custom/Gaming_Play_manual.list; Gaming_Web also receives unmatched Gaming rules.".into()),
        _ => {}
    }
    if matches!(
        base,
        "JP" | "Gaming_Download"
            | "Gaming_Play"
            | "Gaming_Web"
            | "Microsoft_direct"
            | "Microsoft_proxy"
            | "Apple"
            | "Direct"
            | "GlobalProxy"
    ) {
        result.warnings.push("Additional classification, ownership and retained snapshot inputs can affect this output and are not editable here.".into());
    }
    Ok(result)
}

fn editable_manifest(root: &Path, final_name: &str, category: &str) -> Result<PathBuf, String> {
    let inspection = template_contributors(root, final_name)?;
    if !inspection
        .contributors
        .iter()
        .any(|item| item.category == category)
    {
        return Err("category is not a manifest contributor to the selected final ruleset".into());
    }
    let path = root.join(format!("rulesets/Sources/Links/{category}_sources.list"));
    let root = root
        .canonicalize()
        .map_err(|e| format!("cannot inspect repository: {e}"))?;
    let parent = path
        .parent()
        .ok_or("missing manifest parent")?
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if !parent.starts_with(&root)
        || fs::symlink_metadata(&path)
            .map_err(|e| e.to_string())?
            .file_type()
            .is_symlink()
    {
        return Err("manifest is outside the repository or is a symlink".into());
    }
    Ok(path)
}

fn validate_public_rule_url(url: &str) -> Result<(), String> {
    let path = url
        .strip_prefix("https://raw.githubusercontent.com/")
        .ok_or("only public raw.githubusercontent.com HTTPS URLs are supported")?;
    if url.len() > 2048
        || !path.bytes().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, b'/' | b'-' | b'_' | b'.' | b'~' | b'!' | b'@')
        })
        || path
            .split('/')
            .any(|s| s.is_empty() || s == "." || s == "..")
        || path.split('/').count() < 4
        || !path.ends_with(".list")
    {
        return Err("URL must identify a public raw GitHub .list file without credentials, query, fragment or encoded path".into());
    }
    Ok(())
}

/// Whether an existing URL has a public-domain HTTPS shape suitable for removal.
/// This does not fetch it or verify DNS; the manifest must contain one exact,
/// unannotated occurrence before removal is allowed.
pub fn is_removable_template_source_url(url: &str) -> bool {
    if url.len() > 2048
        || !url.starts_with("https://")
        || url.contains(['?', '#', '\\'])
        || !url.bytes().all(|c| c.is_ascii_graphic())
    {
        return false;
    }
    let Ok(uri) = url.parse::<ureq::http::Uri>() else {
        return false;
    };
    let Some(authority) = uri.authority() else {
        return false;
    };
    if authority.as_str().contains('@') || authority.port_u16().is_some_and(|port| port != 443) {
        return false;
    }
    let host = authority.host().to_ascii_lowercase();
    if !(authority.as_str().eq_ignore_ascii_case(&host)
        || authority
            .as_str()
            .eq_ignore_ascii_case(&format!("{host}:443")))
        || !host.contains('.')
        || host
            .rsplit('.')
            .next()
            .is_none_or(|last| last.bytes().all(|c| c.is_ascii_digit()))
        || host.parse::<std::net::IpAddr>().is_ok()
        || [
            ".localhost",
            ".local",
            ".internal",
            ".invalid",
            ".test",
            ".example",
        ]
        .iter()
        .any(|suffix| host.ends_with(suffix))
    {
        return false;
    }
    host.split('.').all(|label| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-')
    })
}

fn validate_public_rule_body(body: &str) -> Result<(), String> {
    let mut count = 0;
    for line in body.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') || matches!(line, "payload:" | "payload") {
            continue;
        }
        if crate::rulesets::clean_rule(line, "source", &[], true).is_none() {
            return Err("source contains unsupported or invalid rules; no change was made".into());
        }
        count += 1;
    }
    if count == 0 {
        return Err("source contains no valid rules".into());
    }
    Ok(())
}

fn fetch_public_rule_body(category: &str, url: &str) -> Result<(), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .max_redirects(0)
        .http_status_as_error(false)
        .build()
        .into();
    let mut response = agent
        .get(url)
        .call()
        .map_err(|e| format!("source fetch failed: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("source fetch returned HTTP {}", response.status()));
    }
    let body = response
        .body_mut()
        .with_config()
        .limit(8 * 1024 * 1024)
        .read_to_string()
        .map_err(|e| format!("source read failed: {e}"))?;
    if is_geosite_supplement(url) {
        portable_geosite(category, url, &body).map(|_| ())
    } else {
        validate_public_rule_body(&body)
    }
}

/// Add a validated public source to one manifest contributing to the selected final ruleset.
/// The caller must obtain final_name from the unlocked template's effective references.
pub fn add_template_source(
    root: &Path,
    final_name: &str,
    category: &str,
    url: &str,
) -> Result<(), String> {
    validate_public_rule_url(url)?;
    let path = editable_manifest(root, final_name, category)?;
    let original = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    if let Some(line) = super::source_registry::registered_line(&original, url) {
        return Err(format!(
            "Upstream already registered at {category}_sources.list:{line}"
        ));
    }
    fetch_public_rule_body(category, url)?;
    if fs::read_to_string(&path).map_err(|e| e.to_string())? != original {
        return Err("manifest changed during validation; retry".into());
    }
    let ending = if original.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let separator = if original.is_empty() || original.ends_with('\n') {
        ""
    } else {
        ending
    };
    crate::filesystem::replace_file(
        &path,
        format!("{original}{separator}{url}{ending}").as_bytes(),
    )
    .map_err(|e| format!("cannot save manifest: {e}"))
}

/// Remove one exact unannotated public URL, preserving all other manifest text.
pub fn remove_template_source(
    root: &Path,
    final_name: &str,
    category: &str,
    url: &str,
) -> Result<(), String> {
    if !is_removable_template_source_url(url) {
        return Err(
            "only public-domain HTTPS URLs without credentials, query or fragment can be removed"
                .into(),
        );
    }
    let path = editable_manifest(root, final_name, category)?;
    let original = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let matching_sources = original
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .filter(|line| {
            crate::strip_inline_comment(line)
                .split('|')
                .next()
                .unwrap_or("")
                .trim()
                == url
        })
        .count();
    if matching_sources != 1 || original.lines().filter(|line| line.trim() == url).count() != 1 {
        return Err("source must occur exactly once as an unannotated line".into());
    }
    let updated: String = original
        .split_inclusive('\n')
        .filter(|line| line.trim() != url)
        .collect();
    if fs::read_to_string(&path).map_err(|e| e.to_string())? != original {
        return Err("manifest changed; retry".into());
    }
    crate::filesystem::replace_file(&path, updated.as_bytes())
        .map_err(|e| format!("cannot save manifest: {e}"))
}

/// Rebuild the requested subscription unions from sanitized categories. Legacy
/// inputs keep their scope; a quick update reuses their last validated snapshot.
pub fn consolidate_rulesets(root: &Path) -> Result<(), String> {
    let directory = root.join("rulesets/RULE-SET");
    let mut outputs = Vec::new();
    for (target, inputs) in CONSOLIDATED_RULESETS {
        let mut domains = BTreeSet::new();
        for input in *inputs {
            domains.extend(read_rules(&input_path(root, input, ""))?);
            domains.extend(read_optional_rules(&input_path(root, input, "_ip"))?);
            domains.extend(read_optional_rules(&input_path(root, input, "_extra"))?);
        }
        if *target == "JP" {
            domains.extend(read_rules(
                &root.join("rulesets/Sources/custom/JP_manual.list"),
            )?);
        }
        if domains.is_empty() {
            return Err(format!("refusing empty consolidated ruleset {target}"));
        }
        outputs.push((target.to_string(), domains));
    }
    let regional = regions::plan(root, &mut outputs)?;
    // Read every dependency before changing any target: a missing leaf must not
    // publish an incomplete union or replace the previous good subscription.
    for (name, rules) in outputs {
        crate::process_ruleset(crate::RulesetInput {
            name: &name,
            target_dir: &directory,
            conflict_domains: &[],
            skip_conflict: false,
            description: "Current consolidated subscription; policy selected by consumer",
            local_paths: &[],
            remote_content: &rules.into_iter().collect::<Vec<_>>().join("\n"),
        })?;
    }
    for (name, rules) in regional {
        write_rules(&directory.join(format!("{name}.list")), &name, &rules)?;
    }
    Ok(())
}

fn validate_consolidated_rulesets(
    root: &Path,
    adblock: &RuleBoundary,
) -> Result<Vec<String>, String> {
    let directory = root.join("rulesets/RULE-SET");
    if !root
        .join("rulesets/Sources/custom/JP_manual.list")
        .is_file()
        && !directory.join("JP.list").is_file()
        && !directory.join("TW.list").is_file()
    {
        return Ok(Vec::new());
    }
    let mut errors = Vec::new();
    for (owner, expected) in regions::groups(root)? {
        let output = read_rules(&directory.join(format!("{owner}.list")))?;
        let published = RuleBoundary::from_rules(&output);
        if let Some(rule) = expected.iter().find(|rule| !published.covers(rule)) {
            errors.push(format!("{owner} missing regional service: {rule}"));
        }
    }
    // GlobalProxy is a fallback: a domain removed because a published owner or
    // AdBlock fully covers it still satisfies the consolidated input contract.
    let direct = read_optional_rules(&directory.join("Direct.list"))?;
    let proxy_specialized = proxy_specialized_boundary(&directory, &direct)?;
    let extra_owners = published_extra_owners(&directory)?;
    let direct_extra = read_optional_rules(&directory.join("Direct_extra.list"))?;
    if !direct_extra.is_disjoint(&read_optional_rules(
        &directory.join("Gaming_Web_extra.list"),
    )?) {
        errors.push("Gaming_Web_extra duplicates Direct_extra".into());
    }
    let proxy_apple = RuleBoundary::from_rules(&read_apple_ownership_rules(root)?);
    let jp = RuleBoundary::from_rules(&read_jp_ownership(root)?);
    for (target, inputs) in CONSOLIDATED_RULESETS {
        let output = read_rules(&directory.join(format!("{target}.list")))?;
        let output_ip = read_optional_rules(&directory.join(format!("{target}_ip.list")))?;
        let output_extra = read_optional_rules(&directory.join(format!("{target}_extra.list")))?;
        let proxy = (*target == "GlobalProxy").then(|| RuleBoundary::from_rules(&output));
        if proxy.is_some() && !output_extra.is_disjoint(&extra_owners) {
            errors.push("GlobalProxy_extra duplicates published service matchers".into());
        }
        for input in *inputs {
            let domains = read_rules(&input_path(root, input, ""))?;
            let missing_domains = domains.difference(&output).any(|rule| {
                // A classification-only run reads the unfiltered internal snapshot.
                if (input.starts_with("Region") || input.starts_with("Stream"))
                    && adblock.covers(rule)
                {
                    return false;
                }
                proxy.as_ref().is_none_or(|published| {
                    !(published.covers(rule)
                        || proxy_specialized.covers(rule)
                        || proxy_apple.covers(rule)
                        || adblock.covers(rule)
                        || jp_covers(&jp, rule))
                })
            });
            if missing_domains
                || !read_optional_rules(&input_path(root, input, "_ip"))?.is_subset(&output_ip)
                || read_optional_rules(&input_path(root, input, "_extra"))?
                    .difference(&output_extra)
                    .any(|rule| proxy.is_none() || !extra_owners.contains(rule))
            {
                errors.push(format!("{target} is missing consolidated {input} rules"));
            }
        }
        if *target == "JP"
            && !read_rules(&root.join("rulesets/Sources/custom/JP_manual.list"))?.is_subset(&output)
        {
            errors.push("JP is missing explicitly maintained services".to_string());
        }
    }
    Ok(errors)
}

fn write_rules(path: &Path, name: &str, rules: &BTreeSet<String>) -> Result<(), String> {
    if rules.is_empty() {
        return match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(format!(
                "cannot remove empty ruleset {}: {error}",
                path.display()
            )),
        };
    }
    let description = match name {
        "JP" => "Explicit Japan-oriented destinations; streaming, Pixiv and NSFW are separate",
        "HK" => "Hong Kong services",
        "MO" => "Macao services",
        "TW" => "Taiwan services",
        "Gaming_Download" => "Game packages and patches",
        "Gaming_Play" => "Game networking and matchmaking",
        "Gaming_Web" => {
            "Stores, accounts, communities and shared-platform fallback; not a gameplay-only list"
        }
        "Microsoft_direct" => "Exact Microsoft sign-in endpoints; apply before Microsoft_proxy",
        "Microsoft_proxy" => "Microsoft services including GitHub; policy selected by consumer",
        _ => "Rust-merged canonical ruleset",
    };
    let mut content = crate::generate_header(name, description, rules.len());
    for rule in rules {
        content.push_str(rule);
        content.push('\n');
    }
    crate::safe_write_file_internal(path, &content, true)
        .then_some(())
        .ok_or_else(|| format!("failed to publish {}", path.display()))
}

const MAINLAND_GAMES: &str = "rulesets/Sources/custom/MainlandGaming_manual.list";
const DIRECT_GAMES: &str = "rulesets/Sources/custom/DirectGaming_manual.list";

fn mainland_games(root: &Path) -> Result<BTreeSet<String>, String> {
    let mut games = read_optional_rules(&root.join(MAINLAND_GAMES))?;
    games.extend(read_optional_rules(&root.join(DIRECT_GAMES))?);
    let snapshot = input_path(root, "MainlandGaming", "");
    if snapshot.is_file()
        || root
            .join("rulesets/Sources/Links/MainlandGaming_sources.list")
            .is_file()
    {
        let upstream = read_rules(&snapshot)?;
        if upstream.is_empty()
            || upstream
                .iter()
                .any(|r| !r.starts_with("DOMAIN,") && !r.starts_with("DOMAIN-SUFFIX,"))
        {
            return Err("invalid mainland gaming domain snapshot".into());
        }
        games.extend(upstream);
    }
    Ok(games)
}

/// Split the compatibility union using explicit endpoints, retaining ambiguous
/// publisher domains only in the last, shared-platform fallback group.
pub fn split_gaming_rules(root: &Path) -> Result<(), String> {
    let directory = root.join("rulesets/RULE-SET");
    let mut legacy = read_rules(&input_path(root, "Gaming", ""))?;
    // A gaming-only refresh can precede the next full upstream rebuild.
    for row in read_optional_rules(&root.join("rulesets/Sources/custom/Gaming_manual.list"))? {
        let rule = crate::normalize_rule(&row)
            .ok_or_else(|| format!("invalid Gaming classification rule: {row}"))?;
        legacy.insert(rule);
    }
    let load = |name: &str| -> Result<BTreeSet<String>, String> {
        read_rules(&root.join(format!("rulesets/Sources/custom/{name}_manual.list")))?
            .into_iter()
            .map(|rule| {
                crate::normalize_rule(&rule)
                    .ok_or_else(|| format!("invalid {name} classification rule: {rule}"))
            })
            .collect()
    };
    let mut download = if directory.join("Gaming_Download.list").is_file() {
        read_rules(&directory.join("Gaming_Download.list"))?
    } else {
        BTreeSet::new()
    };
    download.extend(load("Gaming_Download")?);
    let mut play = load("Gaming_Play")?;
    let exclusive = RuleBoundary::from_rules(&read_optional_rules(&root.join(DIRECT_GAMES))?);
    remove_covered(&mut play, &exclusive);
    remove_covered(&mut download, &exclusive);
    let download_boundary = RuleBoundary::from_rules(&download);
    let play_boundary = RuleBoundary::from_rules(&play);
    if play.iter().any(|rule| download_boundary.intersects(rule)) {
        return Err("Gaming Download and Play classification endpoints overlap".to_string());
    }
    let mut web = BTreeSet::new();
    let direct_path = directory.join("Direct.list");
    let mut direct = read_optional_rules(&direct_path)?;
    let original_direct_count = direct.len();
    direct.extend(mainland_games(root)?);
    let direct_boundary = RuleBoundary::from_rules(&direct);
    for rule in legacy {
        if download_boundary.covers(&rule) {
            download.insert(rule);
        } else if !play_boundary.covers(&rule)
            && (rule.starts_with("DOMAIN,") || rule.starts_with("DOMAIN-SUFFIX,"))
        {
            // Shared Microsoft sign-in also serves non-game apps; keep its normal routing.
            if !direct_boundary.covers(&rule)
                && !matches!(
                    rule.split(',').nth(1),
                    Some("login.live.com" | "logincdn.msauth.net")
                )
            {
                web.insert(rule);
            }
        }
    }
    if direct.len() != original_direct_count {
        write_rules(&direct_path, "Direct", &direct)?;
    }
    let mirror = directory.join("github");
    fs::create_dir_all(&mirror).map_err(|error| error.to_string())?;
    for (name, rules) in [
        ("Gaming_Download", &download),
        ("Gaming_Play", &play),
        ("Gaming_Web", &web),
    ] {
        write_rules(&directory.join(format!("{name}.list")), name, rules)?;
        write_rules(&mirror.join(format!("{name}.list")), name, rules)?;
    }
    let extra = read_optional_rules(&input_path(root, "Gaming", "_extra"))?;
    write_rules(
        &directory.join("Gaming_Web_extra.list"),
        "Gaming_Web_extra",
        &extra,
    )?;
    let ips = read_optional_rules(&input_path(root, "Gaming", "_ip"))?;
    write_rules(&directory.join("Gaming_Web_ip.list"), "Gaming_Web_ip", &ips)?;
    Ok(())
}

#[derive(Default)]
struct RuleBoundary {
    domains: HashSet<String>,
    suffixes: HashSet<String>,
    other: HashSet<String>,
    reversed_hosts: std::cell::OnceCell<Vec<String>>,
    ip_networks: Vec<IpNetwork>,
}

fn parse_ip_rule(rule: &str) -> Option<IpNetwork> {
    let mut fields = rule.split(',');
    let kind = fields.next()?;
    let value = fields.next()?;
    let expected_ipv6 = if kind.eq_ignore_ascii_case("IP-CIDR") {
        false
    } else if kind.eq_ignore_ascii_case("IP-CIDR6") {
        true
    } else {
        return None;
    };
    let address = value.split('/').next()?;
    (address.contains(':') == expected_ipv6)
        .then(|| IpNetwork::parse(value))
        .flatten()
}

fn reverse_domain_labels(host: &str) -> String {
    let mut reversed = String::with_capacity(host.len());
    let mut first = true;
    for label in host.rsplit('.') {
        if !first {
            reversed.push('.');
        }
        first = false;
        reversed.push_str(label);
    }
    reversed
}

impl RuleBoundary {
    fn from_rules<'a>(rules: impl IntoIterator<Item = &'a String>) -> Self {
        let mut boundary = Self::default();
        for rule in rules {
            boundary.insert(rule);
        }
        boundary
    }

    fn insert(&mut self, rule: &str) {
        self.reversed_hosts.take();
        let mut fields = rule.split(',');
        match (fields.next(), fields.next()) {
            (Some(kind), Some(value)) if kind.eq_ignore_ascii_case("DOMAIN") => {
                self.domains.insert(value.to_ascii_lowercase());
            }
            (Some(kind), Some(value)) if kind.eq_ignore_ascii_case("DOMAIN-SUFFIX") => {
                self.suffixes.insert(value.to_ascii_lowercase());
            }
            (Some(kind), Some(_))
                if kind.eq_ignore_ascii_case("IP-CIDR")
                    || kind.eq_ignore_ascii_case("IP-CIDR6") =>
            {
                if let Some(network) = parse_ip_rule(rule) {
                    self.ip_networks.push(network);
                } else {
                    self.other.insert(rule.to_string());
                }
            }
            _ => {
                self.other.insert(rule.to_string());
            }
        }
    }

    fn suffix_ancestor(&self, host: &str) -> bool {
        crate::dns_name::ancestors(host).any(|candidate| self.suffixes.contains(candidate))
    }

    fn has_descendant(&self, suffix: &str) -> bool {
        let mut prefix = reverse_domain_labels(suffix);
        prefix.push('.');
        let hosts = self.reversed_hosts.get_or_init(|| {
            let mut hosts: Vec<_> = self
                .domains
                .iter()
                .chain(&self.suffixes)
                .map(|host| reverse_domain_labels(host))
                .collect();
            hosts.sort();
            hosts.dedup();
            hosts
        });
        let index = hosts.partition_point(|host| host < &prefix);
        hosts
            .get(index)
            .is_some_and(|host| host.starts_with(&prefix))
    }

    fn intersects(&self, rule: &str) -> bool {
        let mut fields = rule.split(',');
        match (fields.next(), fields.next()) {
            (Some(kind), Some(value)) if kind.eq_ignore_ascii_case("DOMAIN") => {
                let value = value.to_ascii_lowercase();
                self.domains.contains(&value) || self.suffix_ancestor(&value)
            }
            (Some(kind), Some(value)) if kind.eq_ignore_ascii_case("DOMAIN-SUFFIX") => {
                let value = value.to_ascii_lowercase();
                self.domains.contains(&value)
                    || self.suffix_ancestor(&value)
                    || self.has_descendant(&value)
            }
            (Some(kind), Some(_))
                if kind.eq_ignore_ascii_case("IP-CIDR")
                    || kind.eq_ignore_ascii_case("IP-CIDR6") =>
            {
                parse_ip_rule(rule).map_or_else(
                    || self.other.contains(rule),
                    |network| {
                        self.ip_networks
                            .iter()
                            .any(|boundary| boundary.overlaps(network))
                    },
                )
            }
            _ => self.other.contains(rule),
        }
    }

    /// Returns true only when this boundary covers the rule's own match target.
    ///
    /// This is intentionally directional. A broad DIRECT suffix may contain a
    /// more-specific advertising child without being contaminated itself (for
    /// example, `example.com` and `ads.example.com`). Removing the broad suffix
    /// would send all normal service traffic to FINAL merely to eliminate that
    /// valid parent/child relationship.
    fn covers(&self, rule: &str) -> bool {
        let mut fields = rule.split(',');
        match (fields.next(), fields.next()) {
            (Some(kind), Some(value)) if kind.eq_ignore_ascii_case("DOMAIN") => {
                let value = value.to_ascii_lowercase();
                self.domains.contains(&value) || self.suffix_ancestor(&value)
            }
            (Some(kind), Some(value)) if kind.eq_ignore_ascii_case("DOMAIN-SUFFIX") => {
                self.suffix_ancestor(&value.to_ascii_lowercase())
            }
            (Some(kind), Some(_))
                if kind.eq_ignore_ascii_case("IP-CIDR")
                    || kind.eq_ignore_ascii_case("IP-CIDR6") =>
            {
                parse_ip_rule(rule).map_or_else(
                    || self.other.contains(rule),
                    |network| {
                        self.ip_networks
                            .iter()
                            .any(|boundary| boundary.covers(network))
                    },
                )
            }
            _ => self.other.contains(rule),
        }
    }
}

fn read_adblock_boundary(
    root: &Path,
    apple: Option<&RuleBoundary>,
) -> Result<(RuleBoundary, usize), String> {
    let mut boundary = RuleBoundary::default();
    let mut apple_overlaps = 0;
    let frozen = crate::promax::compatibility_shards(root)?;
    for entry in fs::read_dir(root.join("rulesets/AdBlock")).map_err(|error| error.to_string())? {
        let path = entry.map_err(|error| error.to_string())?.path();
        if frozen.contains(&path) {
            continue;
        }
        if path.extension().and_then(|value| value.to_str()) == Some("list") {
            let rules = read_rules(&path)?;
            if let Some(apple) = apple {
                apple_overlaps += rules
                    .iter()
                    .filter(|rule| {
                        let reviewed_ad_host = crate::promax::rule::SurgeRule::parse(rule)
                            .is_ok_and(|parsed| {
                                crate::promax::safety::is_reviewed_exact_privacy_domain(&parsed)
                                    && !crate::promax::safety::apple_host_pattern_is_critical(
                                        &parsed.payload,
                                    )
                            });
                        apple.intersects(rule) && !reviewed_ad_host
                    })
                    .count();
            }
            for rule in rules {
                boundary.insert(&rule);
            }
        }
    }
    Ok((boundary, apple_overlaps))
}

fn read_nsfw_protected_rules(root: &Path) -> Result<BTreeSet<String>, String> {
    let mut protected = BTreeSet::new();
    for name in NSFW_PROTECTED_CATEGORY_FILES
        .iter()
        .chain(REGIONAL_SERVICES)
        .chain(REGIONAL_INPUTS)
    {
        let stem = name.trim_end_matches(".list");
        let path = input_path(root, stem, "");
        if path.is_file() {
            protected.extend(read_rules(&path)?);
        }
    }
    for domain in NSFW_PROTECTED_DOMAINS {
        protected.insert(format!("DOMAIN,{domain}"));
        protected.insert(format!("DOMAIN-SUFFIX,{domain}"));
    }
    Ok(protected)
}

fn overlap_count(rules: &BTreeSet<String>, boundary: &RuleBoundary) -> usize {
    rules
        .iter()
        .filter(|rule| boundary.intersects(rule))
        .count()
}

fn coverage_count(rules: &BTreeSet<String>, boundary: &RuleBoundary) -> usize {
    rules.iter().filter(|rule| boundary.covers(rule)).count()
}

const APPLE_OWNERSHIP_EXCLUDED_RULESETS: &[&str] = &[
    "Apple.list",
    "Apple_ip.list",
    "AppleNews.list",
    "AppleNews_ip.list",
    // Legacy ad rules are compiled from rulesets/AdBlock under a separate guard.
    "AdBlock.list",
];

fn apple_ownership_category_paths(directory: &Path) -> Result<Vec<(String, PathBuf)>, String> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(directory).map_err(|error| error.to_string())? {
        let path = entry.map_err(|error| error.to_string())?.path();
        if path.extension().and_then(|value| value.to_str()) != Some("list") {
            continue;
        }
        let Some(file_name) = path.file_name().and_then(|value| value.to_str()) else {
            continue;
        };
        if APPLE_OWNERSHIP_EXCLUDED_RULESETS.contains(&file_name) {
            continue;
        }
        let Some(name) = path.file_stem().and_then(|value| value.to_str()) else {
            continue;
        };
        paths.push((name.to_string(), path));
    }
    paths.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(paths)
}

fn read_apple_manual_domain_rules(root: &Path) -> Result<BTreeSet<String>, String> {
    let manual = root.join("rulesets/Sources/custom/Apple_manual.list");
    let mut rules = BTreeSet::new();
    if manual.is_file() {
        rules.extend(
            read_rules(&manual)?
                .into_iter()
                .filter(|rule| rule.starts_with("DOMAIN,") || rule.starts_with("DOMAIN-SUFFIX,")),
        );
    }
    Ok(rules)
}

fn read_apple_alias_rules(root: &Path) -> Result<BTreeSet<String>, String> {
    // Follow the maintained Apple DNS mapping only for exact CNAME-style
    // aliases under shared CDN/DNS providers; never import provider suffixes.
    let aliases = root.join(super::helper_hosts::steering::APPLE_MAPPING);
    let mut rules = BTreeSet::new();
    if aliases.is_file() {
        for rule in read_rules(&aliases)? {
            let Some(host) = rule.strip_prefix("DOMAIN,") else {
                continue;
            };
            let host = host.to_ascii_lowercase();
            if [".akadns.net", ".edgesuite.net", ".edgekey.net"]
                .iter()
                .any(|suffix| host.ends_with(suffix))
            {
                rules.insert(rule);
            }
        }
    }
    Ok(rules)
}

pub(super) fn read_apple_source_domain_rules(root: &Path) -> Result<BTreeSet<String>, String> {
    let mut rules = read_apple_manual_domain_rules(root)?;
    rules.extend(read_apple_alias_rules(root)?);
    Ok(rules)
}

fn read_apple_ownership_rules(root: &Path) -> Result<BTreeSet<String>, String> {
    let mut rules = BTreeSet::new();
    for name in [
        "Apple.list",
        "Apple_ip.list",
        "AppleNews.list",
        "AppleNews_ip.list",
    ] {
        let stem = name.trim_end_matches(".list");
        let (base, suffix) = stem
            .strip_suffix("_ip")
            .map_or((stem, ""), |base| (base, "_ip"));
        let path = input_path(root, base, suffix);
        if path.is_file() {
            rules.extend(read_rules(&path)?);
        }
    }
    rules.extend(read_apple_source_domain_rules(root)?);
    Ok(rules)
}

fn sync_apple_owner_domains(root: &Path) -> Result<usize, String> {
    let path = root.join("rulesets/RULE-SET/Apple.list");
    let mut owner = if path.is_file() {
        read_rules(&path)?
    } else {
        BTreeSet::new()
    };
    let before = owner.len();
    owner.extend(read_apple_source_domain_rules(root)?);
    let added = owner.len() - before;
    if added > 0 {
        write_rules(&path, "Apple", &owner)?;
    }
    Ok(added)
}

fn remove_overlaps(rules: &mut BTreeSet<String>, boundary: &RuleBoundary) -> usize {
    let before = rules.len();
    rules.retain(|rule| !boundary.intersects(rule));
    before - rules.len()
}

fn remove_covered(rules: &mut BTreeSet<String>, boundary: &RuleBoundary) -> usize {
    let before = rules.len();
    rules.retain(|rule| !boundary.covers(rule));
    before - rules.len()
}

fn speedtest_boundary(root: &Path) -> Result<(RuleBoundary, RuleBoundary), String> {
    fn read_lists(root: &Path, paths: &[&str]) -> Result<BTreeSet<String>, String> {
        let mut rules = BTreeSet::new();
        let mut loaded = 0;
        for relative in paths {
            let path = root.join(relative);
            let content = match fs::read_to_string(&path) {
                Ok(content) => content,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
            };
            loaded += 1;
            for (index, line) in content.lines().enumerate() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') || line == "payload:" {
                    continue;
                }
                let value = line.strip_prefix("- ").ok_or_else(|| {
                    format!("invalid speedtest rule at {}:{}", path.display(), index + 1)
                })?;
                // Some speedtest mirrors include a URL scheme as a bare hostname.
                if value.eq_ignore_ascii_case("DOMAIN,http")
                    || value.eq_ignore_ascii_case("DOMAIN,https")
                {
                    continue;
                }
                let rule = crate::normalize_rule(value).ok_or_else(|| {
                    format!("invalid speedtest rule at {}:{}", path.display(), index + 1)
                })?;
                rules.insert(rule);
            }
        }
        if loaded == 0
            && root
                .join("rulesets/Sources/Links/Direct_sources.list")
                .is_file()
        {
            return Err(format!(
                "no readable speedtest source among {}",
                paths.join(", ")
            ));
        }
        Ok(rules)
    }
    let china = read_lists(
        root,
        &[
            "rulesets/Sources/Links/Kelee_SpeedtestChina_local.yaml",
            "rulesets/Sources/kelee/SpeedtestChina.yaml",
        ],
    )?;
    let china = RuleBoundary::from_rules(&china);
    let mut international = read_lists(
        root,
        &[
            "rulesets/Sources/Links/Kelee_SpeedtestInternational_local.yaml",
            "rulesets/Sources/kelee/SpeedtestInternational.yaml",
        ],
    )?;
    remove_covered(&mut international, &china);
    Ok((china, RuleBoundary::from_rules(&international)))
}

fn international_speedtest_count(
    rules: &BTreeSet<String>,
    china: &RuleBoundary,
    international: &RuleBoundary,
) -> usize {
    rules
        .iter()
        .filter(|rule| international.covers(rule) && !china.covers(rule))
        .count()
}

// Only fold literal children within the same ruleset. An exact host never
// covers its descendants, and an overlapping rule in another group may win.
pub(super) fn compact_domains(rules: &mut BTreeSet<String>) {
    let suffixes: HashSet<_> = rules
        .iter()
        .filter_map(|rule| rule.strip_prefix("DOMAIN-SUFFIX,").map(str::to_owned))
        .collect();
    rules.retain(|rule| {
        let host = if let Some(host) = rule.strip_prefix("DOMAIN,") {
            host
        } else if let Some((_, parent)) = rule
            .strip_prefix("DOMAIN-SUFFIX,")
            .and_then(|host| host.split_once('.'))
        {
            parent
        } else {
            return true;
        };
        !crate::dns_name::ancestors(host).any(|name| suffixes.contains(name))
    });
}

// Only published domain categories own proxy traffic here. Retired internal
// inputs, IP/extra companions and broad fallback categories are not owners.
fn proxy_specialized_boundary(
    directory: &Path,
    direct: &BTreeSet<String>,
) -> Result<RuleBoundary, String> {
    let mut boundary = RuleBoundary::default();
    // A CDN feed may also carry CA endpoints. Only prune them under an actual Direct owner.
    for domain in [
        "digicert.com",
        "comodoca.com",
        "sectigo.com",
        "verisign.com",
    ] {
        let suffix = format!("DOMAIN-SUFFIX,{domain}");
        if direct.contains(&suffix) {
            boundary.insert(&suffix);
        }
    }
    for entry in fs::read_dir(directory).map_err(|error| error.to_string())? {
        let path = entry.map_err(|error| error.to_string())?.path();
        if path.extension().and_then(|value| value.to_str()) != Some("list") {
            continue;
        }
        let Some(name) = path.file_stem().and_then(|value| value.to_str()) else {
            continue;
        };
        if matches!(name, "Direct" | "GlobalProxy" | "Apple" | "AdBlock")
            || INTERNAL_RULESETS.contains(&name)
            || name.ends_with("_ip")
            || name.ends_with("_extra")
        {
            continue;
        }
        for rule in read_rules(&path)? {
            if rule.starts_with("DOMAIN,") || rule.starts_with("DOMAIN-SUFFIX,") {
                boundary.insert(&rule);
            }
        }
    }
    Ok(boundary)
}

// Check the actual published shards as well as compiler inputs. A partial
// refresh can otherwise leave an old parent block in another category.
fn blocked_whitelist_hosts(root: &Path, adblock: &RuleBoundary) -> Result<Vec<String>, String> {
    let whitelist = read_optional_rules(&root.join(crate::promax::safety::WHITELIST_PATH))?;
    let mut conflicts = BTreeSet::new();
    for line in whitelist {
        let Some((kind, host)) = line.split_once(',') else {
            continue;
        };
        if !kind.eq_ignore_ascii_case("DOMAIN") && !kind.eq_ignore_ascii_case("DOMAIN-SUFFIX") {
            continue;
        }
        // Check the apex of a protected suffix here. The compiler separately
        // handles reviewed privacy exceptions underneath protected suffixes.
        let host = host.trim().to_ascii_lowercase();
        if adblock.covers(&format!("DOMAIN,{host}")) {
            conflicts.insert(format!("AdBlock still blocks protected host {host}"));
        }
    }
    Ok(conflicts.into_iter().collect())
}

fn regional_conflicts(
    directory: &Path,
    direct: &RuleBoundary,
    adblock: &RuleBoundary,
) -> Result<Vec<String>, String> {
    let mut errors = Vec::new();
    let mut claimed = RuleBoundary::default();
    let mut earlier = RuleBoundary::default();
    let mut keywords: Vec<_> = direct
        .other
        .iter()
        .filter_map(|r| r.strip_prefix("DOMAIN-KEYWORD,").map(str::to_owned))
        .collect();
    // Only an earlier provider can shadow a service. Reuse the profile's actual order.
    for &stem in manual_routing::AUTOMATIC
        .iter()
        .flat_map(|(_, names)| *names)
    {
        if matches!(stem, "Direct" | "GlobalProxy") {
            continue;
        }
        let file = format!("{stem}.list");
        let services = read_optional_rules(&directory.join(&file))?;
        let stream = stem.starts_with("Stream");
        if !stream
            && !REGIONAL_SERVICES.contains(&file.as_str())
            && !CONSOLIDATED_REGIONS.contains(&file.as_str())
        {
            for rule in services {
                if let Some(key) = rule.strip_prefix("DOMAIN-KEYWORD,") {
                    keywords.push(key.to_owned());
                } else if stem != "Apple" {
                    // The dedicated Apple ownership audit already reports these literals.
                    earlier.insert(&rule);
                }
            }
            continue;
        }
        for rule in &services {
            // A blocked tracker below a publisher is fine; a blocked publisher is not.
            if adblock.covers(rule) {
                errors.push(format!("{file} is shadowed by AdBlock: {rule}"));
            }
            if earlier.covers(rule)
                || rule
                    .split_once(',')
                    .is_some_and(|(_, host)| keywords.iter().any(|k| host.contains(k)))
            {
                errors.push(format!("{file} is shadowed by an earlier service: {rule}"));
            }
            if stream {
                if direct.covers(rule) || claimed.intersects(rule) {
                    errors.push(format!(
                        "{file} conflicts with Direct or another region: {rule}"
                    ));
                }
                continue;
            }
            match rule.split_once(',') {
                Some(("DOMAIN" | "DOMAIN-SUFFIX", host)) if psl::domain_str(host).is_some() => {
                    if direct.intersects(rule) || claimed.intersects(rule) {
                        errors.push(format!(
                            "{file} conflicts with Direct, media or another region: {rule}"
                        ));
                    }
                }
                Some(("DOMAIN-KEYWORD", "nowtv100" | "rthklive")) if file == "HK.list" => (),
                _ => errors.push(format!(
                    "{file} contains a non-host or public suffix: {rule}"
                )),
            }
        }
        for rule in services {
            if let Some(key) = rule.strip_prefix("DOMAIN-KEYWORD,") {
                keywords.push(key.to_owned());
            }
            claimed.insert(&rule);
        }
    }
    Ok(errors)
}

pub fn validate_category_boundaries(root: &Path) -> Result<Vec<String>, String> {
    let directory = root.join("rulesets/RULE-SET");
    let direct = read_rules(&directory.join("Direct.list"))?;
    let proxy = read_rules(&directory.join("GlobalProxy.list"))?;
    let apple_rules = read_apple_ownership_rules(root)?;
    let apple = (!apple_rules.is_empty()).then(|| RuleBoundary::from_rules(&apple_rules));
    let cdn_path = input_path(root, "CDN", "");
    let cdn = if cdn_path.is_file() {
        Some(read_rules(&cdn_path)?)
    } else {
        None
    };
    let (adblock, apple_adblock) = read_adblock_boundary(root, apple.as_ref())?;
    let mut errors = validate_consolidated_rulesets(root, &adblock)?;
    let reviewed_ai =
        read_optional_rules(&root.join("rulesets/Sources/custom/AI_direct_manual.list"))?;
    let modelscope = ["DOMAIN,modelscope.cn", "DOMAIN,www.modelscope.cn"];
    if modelscope.iter().all(|rule| reviewed_ai.contains(*rule)) {
        let published_ai = read_rules(&directory.join("AI_direct.list"))?;
        if !modelscope.iter().all(|rule| published_ai.contains(*rule))
            || published_ai
                .iter()
                .any(|rule| crate::rulesets::widened_modelscope_rule(rule))
        {
            errors.push("AI_direct widened or lost reviewed exact ModelScope routes".into());
        }
    }
    errors.extend(blocked_whitelist_hosts(root, &adblock)?);
    let direct_domains = RuleBoundary::from_rules(&direct);
    errors.extend(regional_conflicts(&directory, &direct_domains, &adblock)?);
    let mut mainland = mainland_games(root)?;
    remove_covered(&mut mainland, &adblock);
    if mainland
        .difference(&direct)
        .any(|rule| !direct_domains.covers(rule))
    {
        errors.push("Direct is missing reviewed mainland game routes".into());
    }
    let gaming_web = read_optional_rules(&directory.join("Gaming_Web.list"))?;
    if coverage_count(&gaming_web, &RuleBoundary::from_rules(&mainland)) > 0 {
        errors.push("Gaming_Web contains mainland game routes owned by Direct".into());
    }
    for change in service_ownership::plan(root)? {
        errors.push(format!(
            "{} violates Microsoft direct/proxy service ownership",
            change.name
        ));
    }
    let apple_owner_domains = read_apple_source_domain_rules(root)?;
    if !apple_owner_domains.is_empty() {
        let owner_path = directory.join("Apple.list");
        let owner_rules = if owner_path.is_file() {
            read_rules(&owner_path)?
        } else {
            BTreeSet::new()
        };
        let owner_boundary = RuleBoundary::from_rules(&owner_rules);
        let missing = apple_owner_domains
            .iter()
            .filter(|rule| !owner_boundary.covers(rule))
            .count();
        if missing > 0 {
            errors.push(format!(
                "Apple.list is missing {missing} curated Apple service domain(s)"
            ));
        }
    }
    if directory.join("Gaming_Web.list").exists() {
        let download = read_rules(&directory.join("Gaming_Download.list"))?;
        let play = read_rules(&directory.join("Gaming_Play.list"))?;
        let web = read_rules(&directory.join("Gaming_Web.list"))?;
        let download_boundary = RuleBoundary::from_rules(&download);
        if play.iter().any(|rule| download_boundary.intersects(rule)) {
            errors.push("Gaming Download and Play overlap".to_string());
        }
        if [&download, &play, &web].into_iter().any(|rules| {
            rules
                .iter()
                .any(|rule| !rule.starts_with("DOMAIN,") && !rule.starts_with("DOMAIN-SUFFIX,"))
        }) {
            errors
                .push("Gaming profiles contain ambiguous process/keyword/global rules".to_string());
        }
        if !web.is_disjoint(&download) || !web.is_disjoint(&play) {
            errors.push("Gaming Web contains exact Download/Play overlaps".to_string());
        }
    }
    let direct_adblock = coverage_count(&direct, &adblock);
    if direct_adblock > 0 {
        errors.push(format!(
            "Direct contains {direct_adblock} AdBlock-covered rule(s)"
        ));
    }
    let (china_speedtest, international_speedtest) = speedtest_boundary(root)?;
    let direct_international =
        international_speedtest_count(&direct, &china_speedtest, &international_speedtest);
    if direct_international > 0 {
        errors.push(format!(
            "Direct contains {direct_international} international-only speedtest rule(s)"
        ));
    }
    let proxy_adblock = coverage_count(&proxy, &adblock);
    if proxy_adblock > 0 {
        errors.push(format!(
            "GlobalProxy contains {proxy_adblock} AdBlock-covered rule(s)"
        ));
    }
    let specialized = proxy_specialized_boundary(&directory, &direct)?;
    let proxy_specialized = coverage_count(&proxy, &specialized);
    if proxy_specialized > 0 {
        errors.push(format!(
            "GlobalProxy contains {proxy_specialized} specialized-category-covered rule(s)"
        ));
    }
    let mut requested_proxy_additions = BTreeSet::new();
    for name in ["CDN", "Cloudflare", "substore"] {
        requested_proxy_additions.extend(read_optional_rules(&input_path(root, name, ""))?);
    }
    let direct_proxy = direct
        .intersection(&proxy)
        .filter(|rule| !requested_proxy_additions.contains(*rule))
        .count();
    if direct_proxy > 0 {
        errors.push(format!(
            "GlobalProxy contains {direct_proxy} exact Direct overlap(s)"
        ));
    }
    if let Some(apple) = &apple {
        let direct_apple = coverage_count(&direct, apple);
        if direct_apple > 0 {
            errors.push(format!(
                "Direct contains {direct_apple} Apple-owned rule(s); Apple routing belongs to Apple.list"
            ));
        }
        let proxy_apple = coverage_count(&proxy, apple);
        if proxy_apple > 0 {
            errors.push(format!(
                "GlobalProxy contains {proxy_apple} Apple-owned rule(s); Apple routing belongs to Apple.list"
            ));
        }
        if let Some(cdn) = &cdn {
            let cdn_apple = coverage_count(cdn, apple);
            if cdn_apple > 0 {
                errors.push(format!(
                    "CDN contains {cdn_apple} Apple-owned rule(s); Apple service routing belongs to Apple.list"
                ));
            }
        }
        for (name, message) in [
            (
                "GlobalProxy_ip",
                "GlobalProxy_ip contains {count} Apple-owned IP rule(s); Apple routing belongs to Apple_ip",
            ),
            (
                "CDN_ip",
                "CDN_ip contains {count} Apple-owned IP rule(s); Apple service routing belongs to Apple_ip",
            ),
        ] {
            let (base, suffix) = name
                .strip_suffix("_ip")
                .map_or((name, ""), |base| (base, "_ip"));
            let path = input_path(root, base, suffix);
            if path.is_file() {
                let rules = read_rules(&path)?;
                let count = coverage_count(&rules, apple);
                if count > 0 {
                    errors.push(message.replace("{count}", &count.to_string()));
                }
            }
        }
        for (name, path) in apple_ownership_category_paths(&directory)? {
            if matches!(
                name.as_str(),
                "Direct" | "GlobalProxy" | "CDN" | "GlobalProxy_ip" | "CDN_ip"
            ) {
                continue;
            }
            let rules = read_rules(&path)?;
            let count = coverage_count(&rules, apple);
            if count > 0 {
                let owner = if name.ends_with("_ip") {
                    "Apple_ip"
                } else {
                    "Apple.list"
                };
                errors.push(format!(
                    "{name} contains {count} Apple-owned rule(s); Apple routing belongs to {owner}"
                ));
            }
        }
    }
    let nsfw_path = input_path(root, "NSFW", "");
    if nsfw_path.is_file() {
        let nsfw = read_rules(&nsfw_path)?;
        let protected = read_nsfw_protected_rules(root)?;
        let protected = RuleBoundary::from_rules(&protected);
        let nsfw_shared = overlap_count(&nsfw, &protected);
        if nsfw_shared > 0 {
            errors.push(format!(
                "NSFW contains {nsfw_shared} shared-service overlap(s)"
            ));
        }
    }
    if apple_adblock > 0 {
        errors.push(format!(
            "AdBlock contains {apple_adblock} Apple service overlap(s)"
        ));
    }
    Ok(errors)
}

pub fn enforce_category_boundaries(root: &Path) -> Result<(usize, usize, usize, usize), String> {
    let directory = root.join("rulesets/RULE-SET");
    // Read and validate the speedtest sources before any output can be changed.
    let (china_speedtest, international_speedtest) = speedtest_boundary(root)?;
    for change in service_ownership::plan(root)? {
        write_rules(&change.path, &change.name, &change.rules)?;
    }
    let synced_apple_owner_domains = sync_apple_owner_domains(root)?;
    let direct_path = directory.join("Direct.list");
    let proxy_path = directory.join("GlobalProxy.list");
    let mut direct = read_rules(&direct_path)?;
    let mut proxy = read_rules(&proxy_path)?;

    // Generic cleanup ranks the unsplit Gaming input ahead of Direct. Restore
    // reviewed mainland owners before the web fallback and proxy are compared.
    let mainland = mainland_games(root)?;
    if !mainland.is_empty() {
        let web_path = directory.join("Gaming_Web.list");
        let mut web = read_optional_rules(&web_path)?;
        let boundary = RuleBoundary::from_rules(&mainland);
        if remove_covered(&mut web, &boundary) > 0 {
            write_rules(&web_path, "Gaming_Web", &web)?;
        }
        remove_covered(&mut proxy, &boundary);
        direct.extend(mainland);
    }

    let apple_rules = read_apple_ownership_rules(root)?;
    let apple = RuleBoundary::from_rules(&apple_rules);
    let removed_apple_from_direct = remove_covered(&mut direct, &apple);
    let removed_apple_from_proxy = remove_covered(&mut proxy, &apple);
    let cdn_path = input_path(root, "CDN", "");
    let mut cdn = if cdn_path.is_file() {
        Some(read_rules(&cdn_path)?)
    } else {
        None
    };
    let removed_apple_from_cdn = cdn
        .as_mut()
        .map(|rules| remove_covered(rules, &apple))
        .unwrap_or(0);
    let global_proxy_ip_path = directory.join("GlobalProxy_ip.list");
    let mut global_proxy_ip = if global_proxy_ip_path.is_file() {
        Some(read_rules(&global_proxy_ip_path)?)
    } else {
        None
    };
    let removed_apple_from_global_proxy_ip = global_proxy_ip
        .as_mut()
        .map(|rules| remove_covered(rules, &apple))
        .unwrap_or(0);
    let cdn_ip_path = input_path(root, "CDN", "_ip");
    let mut cdn_ip = if cdn_ip_path.is_file() {
        Some(read_rules(&cdn_ip_path)?)
    } else {
        None
    };
    let removed_apple_from_cdn_ip = cdn_ip
        .as_mut()
        .map(|rules| remove_covered(rules, &apple))
        .unwrap_or(0);
    let (adblock, _) = read_adblock_boundary(root, None)?;

    let removed_from_direct = remove_covered(&mut direct, &adblock);
    let migrated_speedtests: BTreeSet<String> = direct
        .iter()
        .filter(|rule| international_speedtest.covers(rule) && !china_speedtest.covers(rule))
        .cloned()
        .collect();
    let removed_international_from_direct = migrated_speedtests.len();
    direct.retain(|rule| !international_speedtest.covers(rule) || china_speedtest.covers(rule));
    proxy.extend(migrated_speedtests.iter().cloned());
    let removed_adblock_from_proxy = remove_covered(&mut proxy, &adblock);
    let specialized = proxy_specialized_boundary(&directory, &direct)?;
    let removed_specialized_from_proxy = remove_covered(&mut proxy, &specialized);
    let proxy_before = proxy.len();
    proxy.retain(|rule| !direct.contains(rule));
    let removed_direct_from_proxy = proxy_before - proxy.len();
    let before_keywords = proxy.len();
    // A substring match would reclaim regional stores and even unrelated hostnames.
    proxy.retain(|rule| {
        !matches!(
            rule.as_str(),
            "DOMAIN-KEYWORD,amazon"
                | "DOMAIN-KEYWORD,pinterest"
                | "DOMAIN-KEYWORD,hbogoasia"
                | "DOMAIN-KEYWORD,abema"
                | "DOMAIN-KEYWORD,uk-live"
        )
    });
    let removed_keywords = before_keywords - proxy.len();
    if removed_keywords > 0 {
        println!("[INFO] removed {removed_keywords} regional keyword overlaps from GlobalProxy");
    }
    let removed_from_proxy = removed_apple_from_proxy
        + removed_keywords
        + removed_direct_from_proxy
        + removed_adblock_from_proxy
        + removed_specialized_from_proxy;
    let proxy_boundary = RuleBoundary::from_rules(&proxy);
    if migrated_speedtests.iter().any(|rule| {
        !(proxy_boundary.covers(rule)
            || specialized.covers(rule)
            || adblock.covers(rule)
            || apple.covers(rule))
    }) {
        return Err("international speedtest migration would leave an uncovered rule".to_string());
    }

    let nsfw_path = input_path(root, "NSFW", "");
    let removed_from_nsfw = if nsfw_path.is_file() {
        let mut nsfw = read_rules(&nsfw_path)?;
        let protected = read_nsfw_protected_rules(root)?;
        let protected = RuleBoundary::from_rules(&protected);
        let removed = remove_overlaps(&mut nsfw, &protected);
        write_rules(&nsfw_path, "NSFW", &nsfw)?;
        removed
    } else {
        0
    };

    compact_domains(&mut direct);
    compact_domains(&mut proxy);
    write_rules(&direct_path, "Direct", &direct)?;
    write_rules(&proxy_path, "GlobalProxy", &proxy)?;
    if removed_apple_from_cdn > 0
        && let Some(cdn) = &cdn
    {
        write_rules(&cdn_path, "CDN", cdn)?;
    }
    if removed_apple_from_global_proxy_ip > 0
        && let Some(rules) = &global_proxy_ip
    {
        write_rules(&global_proxy_ip_path, "GlobalProxy_ip", rules)?;
    }
    if removed_apple_from_cdn_ip > 0
        && let Some(rules) = &cdn_ip
    {
        write_rules(&cdn_ip_path, "CDN_ip", rules)?;
    }
    let mut removed_apple_by_category = BTreeMap::new();
    for (name, path) in apple_ownership_category_paths(&directory)? {
        if matches!(
            name.as_str(),
            "Direct" | "GlobalProxy" | "CDN" | "GlobalProxy_ip" | "CDN_ip"
        ) {
            continue;
        }
        let mut rules = read_rules(&path)?;
        let original_len = rules.len();
        let removed = remove_covered(&mut rules, &apple);
        let file = path
            .file_name()
            .and_then(|f| f.to_str())
            .unwrap_or_default();
        let regional_input = (name.starts_with("Stream") && !name.contains('_'))
            || REGIONAL_SERVICES.contains(&file)
            || REGIONAL_INPUTS.contains(&file);
        if regional_input || CONSOLIDATED_REGIONS.contains(&file) {
            remove_covered(&mut rules, &adblock);
        }
        if regional_input {
            compact_domains(&mut rules);
        }
        if rules.len() != original_len {
            write_rules(&path, &name, &rules)?;
        }
        if removed > 0 {
            removed_apple_by_category.insert(name, removed);
        }
    }
    let category_counts = removed_apple_by_category
        .iter()
        .map(|(name, count)| format!("{name}={count}"))
        .collect::<Vec<_>>()
        .join(", ");
    println!(
        "[INFO] category boundaries synced {synced_apple_owner_domains} curated Apple service domain(s) into Apple.list; removed {removed_from_direct} AdBlock-covered, {removed_international_from_direct} international-only speedtest and {removed_apple_from_direct} Apple-owned rule(s) from Direct, {removed_apple_from_proxy} Apple-owned, {removed_direct_from_proxy} Direct overlap(s), {removed_adblock_from_proxy} AdBlock-covered and {removed_specialized_from_proxy} specialized-category-covered rule(s) from GlobalProxy, {removed_apple_from_cdn} Apple-owned rule(s) from CDN, {removed_apple_from_global_proxy_ip} Apple-owned IP rule(s) from GlobalProxy_ip, {removed_apple_from_cdn_ip} Apple-owned IP rule(s) from CDN_ip, and {removed_from_nsfw} shared-service overlap(s) from NSFW; other Apple ownership removals: [{}]",
        category_counts,
    );
    Ok((
        removed_from_direct,
        removed_apple_from_direct,
        removed_from_proxy,
        removed_from_nsfw,
    ))
}

#[cfg(test)]
mod tests {
    use super::{
        Manifest, discover_manifests, enforce_category_boundaries, process_manifest, read_rules,
        remote_content, reverse_domain_labels, split_gaming_rules, validate_category_boundaries,
    };
    use std::collections::HashMap;
    use std::fs;
    use std::path::Path;

    #[test]
    fn regional_services_reject_shadowing_and_country_wide_matches() {
        let root = consolidation_fixture();
        let dir = root.join("rulesets/RULE-SET");
        let direct = super::RuleBoundary::from_rules(&["DOMAIN-SUFFIX,local.example".to_string()]);
        fs::write(dir.join("StreamFR.list"), "DOMAIN,play.media.example\n").unwrap();
        fs::write(dir.join("KR.list"), "DOMAIN-SUFFIX,portal.example\n").unwrap();
        fs::write(dir.join("DE.list"), "DOMAIN,train.example\n").unwrap();
        let adblock = super::RuleBoundary::from_rules(&[
            "DOMAIN-SUFFIX,ads.portal.example".to_owned(),
            "DOMAIN-SUFFIX,blocked.example".to_owned(),
        ]);
        assert!(
            super::regional_conflicts(&dir, &direct, &adblock)
                .unwrap()
                .is_empty()
        );
        fs::write(
            dir.join("DE.list"),
            concat!(
                "DOMAIN-SUFFIX,media.example\n",
                "DOMAIN-SUFFIX,co.uk\n",
                "DOMAIN,login.portal.example\n",
                "DOMAIN,img.blocked.example\n",
                "DOMAIN,pay.local.example\n",
                "DOMAIN-KEYWORD,amazon\n",
            ),
        )
        .unwrap();
        fs::write(dir.join("HK.list"), "DOMAIN,bank.portal.example\n").unwrap();
        fs::write(dir.join("TW.list"), "DOMAIN-SUFFIX,example.tw\n").unwrap();
        let direct = super::RuleBoundary::from_rules(&[
            "DOMAIN-SUFFIX,local.example".to_owned(),
            "DOMAIN,login.example.tw".to_owned(),
        ]);
        let issues = super::regional_conflicts(&dir, &direct, &adblock).unwrap();
        assert_eq!(issues.len(), 8);
        assert!(
            issues
                .iter()
                .any(|s| s.contains("shadowed by AdBlock: DOMAIN,img.blocked.example"))
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn regional_routes_check_earlier_services_but_not_later_fallbacks() {
        let root = consolidation_fixture();
        let dir = root.join("rulesets/RULE-SET");
        fs::write(
            dir.join("StreamUS.list"),
            "DOMAIN-SUFFIX,abcnews.edgesuite.net\n",
        )
        .unwrap();
        fs::write(dir.join("HK.list"), "DOMAIN,news.portal.example\n").unwrap();
        fs::write(
            dir.join("GlobalProxy.list"),
            "DOMAIN-SUFFIX,edgesuite.net\n",
        )
        .unwrap();
        let check =
            || super::regional_conflicts(&dir, &Default::default(), &Default::default()).unwrap();
        assert!(check().is_empty());
        fs::write(
            dir.join("Microsoft_proxy.list"),
            "DOMAIN-SUFFIX,edgesuite.net\n",
        )
        .unwrap();
        fs::write(dir.join("SocialMedia.list"), "DOMAIN-KEYWORD,portal\n").unwrap();
        let errors = check();
        assert!(errors.iter().any(|s| s.contains("abcnews.edgesuite.net")));
        assert!(errors.iter().any(|s| s.contains("news.portal.example")));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn one_download_plan_keeps_dns_only_rows_out_of_routing() {
        let root = consolidation_fixture();
        let links = root.join("rulesets/Sources/Links");
        fs::create_dir_all(&links).unwrap();
        let file = links.join("Direct_sources.list");
        let shared = "https://ruleset.skk.moe/List/non_ip/domestic.conf";
        let dns = "https://example.org/dnsmasq.conf";
        let route = "https://example.org/only.list";
        fs::write(
            &file,
            format!("# inputs\n{dns}|dns-only\n{shared}|dns # shared\n{route}\n"),
        )
        .unwrap();
        let plan = super::discover_plan(&root).unwrap();
        assert_eq!(plan.urls().len(), 3);
        assert_eq!(plan.dns.len(), 2);
        assert!(!plan.dns.contains_key(route));
        let manifest = plan.routes.iter().find(|m| m.name == "Direct").unwrap();
        assert_eq!(manifest.remote_urls, [route, shared]);
        let contributors = super::template_contributors(&root, "Direct").unwrap();
        let direct = contributors
            .contributors
            .iter()
            .find(|c| c.category == "Direct")
            .unwrap();
        assert_eq!(direct.remote_sources, [route, shared]);
        assert!(direct.shared_dns.contains(shared));
        assert!(super::remove_template_source(&root, "Direct", "Direct", shared).is_err());
        let mut downloads = HashMap::from([
            (
                shared.to_owned(),
                "# Size: 1\nDOMAIN-SUFFIX,shared.cn\n### EOF ###\n".into(),
            ),
            (route.to_owned(), "DOMAIN,route.example.org\n".into()),
        ]);
        plan.check_shared(&mut downloads);
        process_manifest(&root, manifest, &downloads).unwrap();
        let saved = root.join("rulesets/AdBlockHelper/ChinaDNS.list");
        fs::create_dir_all(saved.parent().unwrap()).unwrap();
        fs::write(&saved, "prior").unwrap();
        assert!(
            crate::pipeline::helper_hosts::steering::refresh(&root, &plan.dns, &downloads)
                .unwrap_err()
                .contains("missing DNS input")
        );
        assert_eq!(fs::read_to_string(saved).unwrap(), "prior");
        downloads.insert(
            shared.to_owned(),
            "# Size: 2\nDOMAIN,partial.cn\n### EOF ###".into(),
        );
        plan.check_shared(&mut downloads);
        assert!(!downloads.contains_key(shared));
        assert!(process_manifest(&root, manifest, &downloads).is_err());
        for line in [
            format!("{shared}|dns-typo"),
            format!("{shared}|dns\n{shared}|dns"),
            format!("{shared}?private=1|dns"),
            "http://example.org/data|dns".into(),
        ] {
            fs::write(&file, line).unwrap();
            assert!(super::discover_plan(&root).is_err());
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn template_refresh_only_allows_existing_contributors_once() {
        let root = consolidation_fixture();
        let links = root.join("rulesets/Sources/Links");
        fs::create_dir_all(&links).unwrap();
        for category in ["Gaming", "AppleNews", "StreamUS", "AdBlock"] {
            fs::write(links.join(format!("{category}_sources.list")), "").unwrap();
        }
        let names = ["Gaming_Play", "Gaming_Web", "Apple_ip", "Apple", "AdBlock"];
        assert_eq!(
            super::template_manifest_paths(&root, &names.map(str::to_owned)).unwrap(),
            [
                "rulesets/Sources/Links/AppleNews_sources.list",
                "rulesets/Sources/Links/Gaming_sources.list",
            ]
        );
        assert!(super::template_manifest_paths(&root, &["../Apple".into()]).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn template_sources_scope_validation_and_preserve_manifest_text() {
        let root = consolidation_fixture();
        let links = root.join("rulesets/Sources/Links");
        fs::create_dir_all(&links).unwrap();
        let url = "https://raw.githubusercontent.com/owner/repo/main/rules.list";
        let manifest = links.join("StreamUS_sources.list");
        fs::write(&manifest, format!("# keep\r\n{url}\r\n# end\r\n")).unwrap();
        fs::write(links.join("AdBlock_sources.list"), format!("{url}\n")).unwrap();
        let result = super::template_contributors(&root, "StreamUS_ip").unwrap();
        assert!(
            result
                .contributors
                .iter()
                .any(|item| item.category == "StreamUS" && item.remote_sources == [url])
        );
        assert_eq!(result.contributors.len(), 1);
        assert!(super::remove_template_source(&root, "StreamGB", "StreamUS", url).is_err());
        let microsoft = super::template_contributors(&root, "Microsoft_direct").unwrap();
        assert!(
            microsoft
                .warnings
                .iter()
                .any(|w| w.contains("login.live.com"))
        );
        let jp = super::template_contributors(&root, "JP").unwrap();
        assert!(jp.warnings.iter().any(|w| w.contains("JP_manual.list")));
        let gaming = super::template_contributors(&root, "Gaming_Web").unwrap();
        assert!(
            gaming
                .warnings
                .iter()
                .any(|w| w.contains("Gaming_Play_manual.list"))
        );
        assert!(super::remove_template_source(&root, "StreamUS", "AdBlock", url).is_err());
        assert!(super::remove_template_source(&root, "../us", "StreamUS", url).is_err());
        assert!(
            super::validate_public_rule_url(
                "https://raw.githubusercontent.com/owner/repo/main/rules.list?token=private"
            )
            .is_err()
        );
        assert!(super::validate_public_rule_url("https://127.0.0.1/rules.list").is_err());
        assert!(super::validate_public_rule_body("# empty\n").is_err());
        assert!(super::validate_public_rule_body("DOMAIN,example.com\ninvalid,@@\n").is_err());
        assert!(super::validate_public_rule_body("DOMAIN,example.com\n").is_ok());
        super::remove_template_source(&root, "StreamUS", "StreamUS", url).unwrap();
        assert_eq!(fs::read_to_string(manifest).unwrap(), "# keep\r\n# end\r\n");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn template_source_removal_is_unique_public_and_unannotated() {
        let root = consolidation_fixture();
        let links = root.join("rulesets/Sources/Links");
        fs::create_dir_all(&links).unwrap();
        let path = links.join("StreamUS_sources.list");
        let source = "https://cdn.jsdelivr.net/gh/owner/repo@main/rules.txt";
        for value in [source, "https://ruleset.skk.moe/List/non_ip/example.txt"] {
            assert!(super::is_removable_template_source_url(value));
        }
        for value in [
            "http://example.com/x",
            "https://user@example.com/x",
            "https://example.com/x?token=secret",
            "https://example.com/x#fragment",
            "https://127.0.0.1/x",
            "https://device.local/x",
            "https://example.com:8443/x",
            "https://example.com/white space",
        ] {
            assert!(!super::is_removable_template_source_url(value), "{value}");
        }
        for content in [
            format!("{source} | kind\n"),
            format!("{source} # comment\n"),
            format!("{source}\n{source}|kind\n"),
        ] {
            fs::write(&path, &content).unwrap();
            assert!(super::remove_template_source(&root, "StreamUS", "StreamUS", source).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), content);
        }
        fs::write(&path, format!("# preserved\n{source}\n")).unwrap();
        super::remove_template_source(&root, "StreamUS", "StreamUS", source).unwrap();
        assert_eq!(fs::read_to_string(path).unwrap(), "# preserved\n");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn template_source_fetch_rejects_redirect_html_empty_and_invalid_rules() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        for (status, body, valid) in [
            ("302 Found\r\nLocation: /other", "", false),
            ("200 OK", "<html>error</html>", false),
            ("200 OK", "", false),
            ("200 OK", "DOMAIN,example.com\nINVALID,???\n", false),
            ("200 OK", "DOMAIN,example.com\n", true),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let server = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 4096];
                let _ = stream.read(&mut request);
                stream.write_all(response.as_bytes()).unwrap();
            });
            assert_eq!(
                super::fetch_public_rule_body("Direct", &format!("http://{address}/fixture"))
                    .is_ok(),
                valid
            );
            server.join().unwrap();
        }
    }

    fn consolidation_fixture() -> std::path::PathBuf {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "script-hub-consolidation-{}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let rules = root.join("rulesets/RULE-SET");
        fs::create_dir_all(&rules).unwrap();
        let custom = root.join("rulesets/Sources/custom");
        fs::create_dir_all(&custom).unwrap();
        fs::write(custom.join("JP_manual.list"), "DOMAIN-SUFFIX,misskey.io\n").unwrap();
        for name in [
            "NSFW",
            "Pixiv",
            "RegionJP",
            "RegionHK",
            "RegionMO",
            "RegionTW",
            "StreamJP",
            "StreamTW",
            "StreamHK",
            "StreamMO",
            "StreamKR",
            "Apple",
            "AppleNews",
            "GlobalProxy",
            "CDN",
            "Cloudflare",
            "substore",
            "Spotify",
            "StreamGB",
            "StreamUS",
            "Binance",
            "Gaming",
        ] {
            fs::write(
                rules.join(format!("{name}.list")),
                format!("DOMAIN-SUFFIX,{}.example.test\n", name.to_ascii_lowercase()),
            )
            .unwrap();
        }
        root
    }

    #[test]
    fn published_service_families_keep_global_and_china_variants() {
        let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../rulesets/RULE-SET");
        for (family, hosts) in [
            (
                "GlobalProxy",
                vec![
                    "example.cdn.cloudflareanycast.net",
                    "example.cdn.cloudflarecn.net",
                ],
            ),
            (
                "Google",
                vec!["googleapis.cn", "gstatic-cn.com", "googlecnapps.cn"],
            ),
            (
                "Microsoft_proxy",
                vec![
                    "login.partner.microsoftonline.cn",
                    "office365.cn",
                    "chinacloudapi.cn",
                ],
            ),
        ] {
            let rules = read_rules(&directory.join(format!("{family}.list"))).unwrap();
            let boundary = super::RuleBoundary::from_rules(&rules);
            for host in hosts {
                assert!(
                    boundary.covers(&format!("DOMAIN,{host}")),
                    "missing {family} service variant {host}"
                );
            }
        }
    }

    #[test]
    fn blizzard_downloads_only_accept_the_reviewed_host_and_keep_the_last_good_set() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut manifest = discover_manifests(&repo)
            .unwrap()
            .into_iter()
            .find(|manifest| manifest.name == "Gaming_Download")
            .unwrap();
        let source = format!("{}blizzard.txt", super::reviewed::CACHE);
        manifest.remote_urls.retain(|url| url == &source);
        assert_eq!(manifest.remote_urls.len(), 1);
        manifest.local_paths.clear();

        let root = consolidation_fixture();
        let published = root.join("rulesets/RULE-SET/Gaming_Download.list");
        let host = "edge.blizzard.top.comcast.net";
        let unrelated = "*.cdn.blizzard.com\nlogin.battle.net\ncomcast.net\ncdn.edge.blizzard.top.comcast.net\n";
        let body = format!("{unrelated}{host}\n{host}\n");
        process_manifest(&root, &manifest, &HashMap::from([(source.clone(), body)])).unwrap();
        assert_eq!(
            read_rules(&published).unwrap(),
            [format!("DOMAIN,{host}")].into()
        );
        let saved = fs::read(&published).unwrap();
        for missing in [HashMap::new(), HashMap::from([(source, unrelated.into())])] {
            assert!(process_manifest(&root, &manifest, &missing).is_err());
            assert_eq!(fs::read(&published).unwrap(), saved);
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn pinterest_service_family_follows_upstream_variants_without_claiming_shared_cdn_parents() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut manifest = discover_manifests(&repo)
            .unwrap()
            .into_iter()
            .find(|manifest| manifest.name == "SocialMedia")
            .unwrap();
        let source = "https://raw.githubusercontent.com/MetaCubeX/meta-rules-dat/meta/geo/geosite/pinterest.list";
        assert!(manifest.remote_urls.iter().any(|url| url == source));
        manifest.remote_urls.retain(|url| url == source);
        manifest.local_paths.clear();
        let root = consolidation_fixture();
        for feed in [
            "+.pinterest.com\n+.pinterest.de\n+.pinterest.com.au\n+.pinimg.com\n+.pinterest.map.fastly.net\n",
            "+.pinterest.com\n+.pinterest.de\n+.pinterest.com.au\n+.pinimg.com\n+.pinterest.map.fastly.net\n+.pinterest.co.nz\n",
        ] {
            process_manifest(
                &root,
                &manifest,
                &HashMap::from([(source.into(), feed.into())]),
            )
            .unwrap();
            let rules = read_rules(&root.join("rulesets/RULE-SET/SocialMedia.list")).unwrap();
            for domain in [
                "pinterest.com",
                "pinterest.de",
                "pinterest.com.au",
                "pinimg.com",
                "pinterest.map.fastly.net",
            ] {
                assert!(
                    rules.contains(&format!("DOMAIN-SUFFIX,{domain}")),
                    "missing service variant {domain}"
                );
            }
            assert_eq!(
                rules.contains("DOMAIN-SUFFIX,pinterest.co.nz"),
                feed.contains("+.pinterest.co.nz")
            );
            assert!(!rules.contains("DOMAIN-SUFFIX,fastly.net"));
            assert!(!root.join("rulesets/RULE-SET/SocialMedia_ip.list").exists());
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn jp_regional_web_entries_distinguish_dedicated_and_shared_media() {
        let root = consolidation_fixture();
        let manual = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../rulesets/Sources/custom/JP_manual.list");
        fs::copy(manual, root.join("rulesets/Sources/custom/JP_manual.list")).unwrap();
        fs::write(
            root.join("rulesets/RULE-SET/CDN.list"),
            "DOMAIN-SUFFIX,misskeyusercontent.jp\nDOMAIN,media.misskeyusercontent.jp\nDOMAIN-SUFFIX,pinimg.com\n",
        )
        .unwrap();
        super::consolidate_rulesets(&root).unwrap();
        super::enforce_jp_ownership(&root).unwrap();
        let jp = read_rules(&root.join("rulesets/RULE-SET/JP.list")).unwrap();
        let proxy = read_rules(&root.join("rulesets/RULE-SET/GlobalProxy.list")).unwrap();
        assert!(jp.contains("DOMAIN-SUFFIX,misskey.io"));
        assert!(jp.contains("DOMAIN-SUFFIX,misskeyusercontent.jp"));
        assert!(
            !proxy
                .iter()
                .any(|rule| rule.ends_with("misskeyusercontent.jp"))
        );
        assert!(proxy.contains("DOMAIN-SUFFIX,pinimg.com"));
        assert!(jp.contains("DOMAIN,jp.pinterest.com"));
        assert!(jp.contains("DOMAIN-SUFFIX,pinterest.jp"));
        assert!(jp.contains("DOMAIN-SUFFIX,elegra.ph"));
        assert!(jp.contains("DOMAIN-SUFFIX,exloli.org"));
        for host in [
            "18comic.vip",
            "jmcomic.me",
            "jmapinode.vip",
            "hentai-sharing.net",
        ] {
            assert!(jp.contains(&format!("DOMAIN-SUFFIX,{host}")));
        }
        for unrelated in [
            "DOMAIN-SUFFIX,jp",
            "DOMAIN-KEYWORD,misskey",
            "DOMAIN-SUFFIX,pinterest.com",
            "DOMAIN-SUFFIX,pinimg.com",
            "DOMAIN,i.pinimg.com",
            "DOMAIN,www.pinterest.com",
            "DOMAIN,uk.pinterest.com",
            "DOMAIN-SUFFIX,telegra.ph",
        ] {
            assert!(
                !jp.contains(unrelated),
                "unrequested regional scope: {unrelated}"
            );
        }
        assert!(!root.join("rulesets/RULE-SET/JP_ip.list").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn stream_us_never_imports_hulu_japans_domain() {
        let root = consolidation_fixture();
        let url = "https://example.test/hulu.list";
        let manifest = Manifest {
            name: "StreamUS".into(),
            local_paths: Vec::new(),
            remote_urls: vec![url.into()],
        };
        process_manifest(
            &root,
            &manifest,
            &HashMap::from([(
                url.into(),
                "DOMAIN-SUFFIX,hulu.com\nDOMAIN-SUFFIX,hulu.jp\nDOMAIN-SUFFIX,execute-api.us-east-1.amazonaws.com\n".into(),
            )]),
        )
        .unwrap();
        let us = read_rules(&root.join("rulesets/RULE-SET/StreamUS.list")).unwrap();
        assert_eq!(
            us,
            std::collections::BTreeSet::from(["DOMAIN-SUFFIX,hulu.com".into()])
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn fallback_compaction_only_folds_literal_children_of_suffixes() {
        let mut rules = super::BTreeSet::from([
            "DOMAIN-SUFFIX,example.org".to_string(),
            "DOMAIN-SUFFIX,cdn.example.org".to_string(),
            "DOMAIN,images.cdn.example.org".to_string(),
            "DOMAIN,notexample.org".to_string(),
            "DOMAIN,child.notexample.org".to_string(),
            "DOMAIN-KEYWORD,example.org".to_string(),
        ]);
        super::compact_domains(&mut rules);
        assert_eq!(rules.len(), 4);
        assert!(rules.contains("DOMAIN-SUFFIX,example.org"));
        assert!(rules.contains("DOMAIN,notexample.org"));
        assert!(rules.contains("DOMAIN,child.notexample.org"));
        assert!(rules.contains("DOMAIN-KEYWORD,example.org"));
    }

    #[test]
    fn published_extras_displace_fallbacks_without_masking_missing_sources() {
        let root = consolidation_fixture();
        let dir = root.join("rulesets/RULE-SET");
        fs::write(
            dir.join("CDN_extra.list"),
            "USER-AGENT,Viu*\nUSER-AGENT,Other*\n",
        )
        .unwrap();
        fs::write(dir.join("StreamHK_extra.list"), "USER-AGENT,Viu*\n").unwrap();
        for name in ["Direct_extra", "Gaming_Web_extra"] {
            fs::write(dir.join(format!("{name}.list")), "PROCESS-NAME,Game\n").unwrap();
        }
        for _ in 0..2 {
            super::consolidate_rulesets(&root).unwrap();
            assert!(
                !super::validate_consolidated_rulesets(&root, &Default::default())
                    .unwrap()
                    .is_empty()
            );
            super::split_published_rulesets(&root).unwrap();
            assert!(!dir.join("Gaming_Web_extra.list").exists());
            assert_eq!(
                read_rules(&dir.join("GlobalProxy_extra.list")).unwrap(),
                super::BTreeSet::from(["USER-AGENT,Other*".to_string()])
            );
            assert!(
                super::validate_consolidated_rulesets(&root, &Default::default())
                    .unwrap()
                    .is_empty()
            );
        }
        fs::remove_file(dir.join("HK_extra.list")).unwrap();
        assert!(
            super::validate_consolidated_rulesets(&root, &Default::default())
                .unwrap()
                .iter()
                .any(|msg| msg.contains("GlobalProxy is missing consolidated CDN"))
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn consolidation_preserves_leaf_scope_and_merges_only_requested_services() {
        let root = consolidation_fixture();
        let rules = root.join("rulesets/RULE-SET");
        let nsfw = fs::read(rules.join("NSFW.list")).unwrap();
        let jp_stream = fs::read(rules.join("StreamJP.list")).unwrap();
        fs::write(
            rules.join("CDN_ip.list"),
            "IP-CIDR,198.51.100.0/24,no-resolve\n",
        )
        .unwrap();
        fs::write(rules.join("CDN_extra.list"), "USER-AGENT,Example*\n").unwrap();
        super::consolidate_rulesets(&root).unwrap();
        let jp = read_rules(&rules.join("JP.list")).unwrap();
        assert_eq!(jp.len(), 2);
        assert!(jp.contains("DOMAIN-SUFFIX,regionjp.example.test"));
        assert!(jp.contains("DOMAIN-SUFFIX,misskey.io"));
        for region in ["HK", "MO", "TW"] {
            let source = format!("Stream{region}");
            let mut expected = read_rules(&rules.join(format!("{source}.list"))).unwrap();
            expected.extend(read_rules(&rules.join(format!("Region{region}.list"))).unwrap());
            assert_eq!(
                read_rules(&rules.join(format!("{region}.list"))).unwrap(),
                expected
            );
            assert_eq!(
                super::template_categories(&format!("{region}_extra")).1,
                [source.as_str()]
            );
        }
        assert_eq!(read_rules(&rules.join("Apple.list")).unwrap().len(), 2);
        let proxy = read_rules(&rules.join("GlobalProxy.list")).unwrap();
        assert_eq!(proxy.len(), 4);
        assert!(
            read_rules(&rules.join("StreamKR.list"))
                .unwrap()
                .is_disjoint(&proxy)
        );
        assert_eq!(
            read_rules(&rules.join("GlobalProxy_ip.list")).unwrap(),
            read_rules(&rules.join("CDN_ip.list")).unwrap()
        );
        assert_eq!(fs::read(rules.join("NSFW.list")).unwrap(), nsfw);
        assert_eq!(fs::read(rules.join("StreamJP.list")).unwrap(), jp_stream);
        let before = fs::read(rules.join("JP.list")).unwrap();
        super::consolidate_rulesets(&root).unwrap();
        assert_eq!(fs::read(rules.join("JP.list")).unwrap(), before);
        assert!(
            super::validate_consolidated_rulesets(&root, &Default::default())
                .unwrap()
                .is_empty()
        );
        fs::remove_file(rules.join("GlobalProxy_extra.list")).unwrap();
        assert!(
            super::validate_consolidated_rulesets(&root, &Default::default())
                .unwrap()
                .iter()
                .any(|error| error.contains("GlobalProxy is missing consolidated CDN"))
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn separate_media_and_crypto_preserve_types_on_refresh() {
        let root = consolidation_fixture();
        let directory = root.join("rulesets/RULE-SET");
        fs::write(
            directory.join("Spotify_ip.list"),
            "IP-CIDR,192.0.2.0/24,no-resolve\n",
        )
        .unwrap();
        fs::write(
            directory.join("Spotify_extra.list"),
            "PROCESS-NAME,Spotify\n",
        )
        .unwrap();
        fs::write(
            directory.join("StreamGB_extra.list"),
            "USER-AGENT,Europe*\n",
        )
        .unwrap();
        fs::write(
            directory.join("StreamUS_extra.list"),
            "USER-AGENT,America*\n",
        )
        .unwrap();
        fs::write(
            directory.join("Binance_ip.list"),
            "IP-CIDR,198.51.100.0/24,no-resolve\n",
        )
        .unwrap();
        super::prepare_ruleset_inputs(&root).unwrap();
        super::consolidate_rulesets(&root).unwrap();
        super::retire_ruleset_inputs(&root).unwrap();
        assert!(!directory.join("us.list").exists());
        assert_eq!(
            read_rules(&directory.join("Spotify_ip.list"))
                .unwrap()
                .len(),
            1
        );
        for name in ["StreamUS", "StreamGB", "Spotify"] {
            assert_eq!(
                read_rules(&directory.join(format!("{name}.list")))
                    .unwrap()
                    .len(),
                1
            );
            assert_eq!(
                read_rules(&directory.join(format!("{name}_extra.list")))
                    .unwrap()
                    .len(),
                1
            );
        }
        assert!(
            read_rules(&directory.join("Crypto.list"))
                .unwrap()
                .contains("DOMAIN-SUFFIX,binance.example.test")
        );
        assert!(
            read_rules(&directory.join("Crypto_ip.list"))
                .unwrap()
                .contains("IP-CIDR,198.51.100.0/24,no-resolve")
        );
        assert!(!directory.join("Binance.list").exists());
        assert!(
            root.join("rulesets/Sources/compiled/Binance.list")
                .is_file()
        );
        let source = directory.join("Spotify.list");
        fs::write(source, "DOMAIN-SUFFIX,new-spotify.example.test\n").unwrap();
        super::prepare_ruleset_inputs(&root).unwrap();
        super::consolidate_rulesets(&root).unwrap();
        super::retire_ruleset_inputs(&root).unwrap();
        let current = read_rules(&directory.join("Spotify.list")).unwrap();
        assert!(current.contains("DOMAIN-SUFFIX,new-spotify.example.test"));
        assert!(!current.contains("DOMAIN-SUFFIX,spotify.example.test"));
        assert!(
            super::validate_consolidated_rulesets(&root, &Default::default())
                .unwrap()
                .is_empty()
        );
        assert!(super::validate_published_layout(&root).unwrap().is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn consolidation_rebuilds_regions_and_follows_refreshed_base_removals() {
        let root = consolidation_fixture();
        let rules = root.join("rulesets/RULE-SET");
        super::consolidate_rulesets(&root).unwrap();
        for name in ["Binance", "CDN", "AppleNews", "RegionHK", "RegionJP"] {
            fs::write(
                rules.join(format!("{name}.list")),
                format!(
                    "DOMAIN-SUFFIX,new-{}.example.test\n",
                    name.to_ascii_lowercase()
                ),
            )
            .unwrap();
        }
        // A full manifest update refreshes these bases before consolidation.
        fs::write(
            rules.join("Apple.list"),
            "DOMAIN-SUFFIX,apple.example.test\n",
        )
        .unwrap();
        fs::write(
            rules.join("GlobalProxy.list"),
            "DOMAIN-SUFFIX,globalproxy.example.test\n",
        )
        .unwrap();
        super::consolidate_rulesets(&root).unwrap();
        for (target, removed) in [
            ("Crypto", "binance"),
            ("Apple", "applenews"),
            ("GlobalProxy", "cdn"),
            ("HK", "regionhk"),
            ("JP", "regionjp"),
        ] {
            let content = read_rules(&rules.join(format!("{target}.list"))).unwrap();
            assert!(!content.contains(&format!("DOMAIN-SUFFIX,{removed}.example.test")));
            assert!(content.contains(&format!("DOMAIN-SUFFIX,new-{removed}.example.test")));
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn missing_consolidation_dependency_preserves_all_existing_outputs() {
        let root = consolidation_fixture();
        let rules = root.join("rulesets/RULE-SET");
        super::consolidate_rulesets(&root).unwrap();
        let before = fs::read(rules.join("JP.list")).unwrap();
        let apple = fs::read(rules.join("Apple.list")).unwrap();
        fs::write(rules.join("NSFW.list"), "DOMAIN-SUFFIX,new.example.test\n").unwrap();
        fs::remove_file(rules.join("CDN.list")).unwrap();
        assert!(super::consolidate_rulesets(&root).is_err());
        assert_eq!(fs::read(rules.join("JP.list")).unwrap(), before);
        assert_eq!(fs::read(rules.join("Apple.list")).unwrap(), apple);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cleanup_does_not_let_regional_unions_consume_legacy_members() {
        let root = consolidation_fixture();
        let rules = root.join("rulesets/RULE-SET");
        fs::create_dir_all(root.join("rulesets/AdBlock")).unwrap();
        fs::write(
            rules.join("Direct.list"),
            "DOMAIN-SUFFIX,direct.example.test\n",
        )
        .unwrap();
        super::consolidate_rulesets(&root).unwrap();
        let nsfw = read_rules(&rules.join("NSFW.list")).unwrap();
        let hk = read_rules(&rules.join("StreamHK.list")).unwrap();
        for _ in 0..2 {
            crate::smart_cleanup::run_cleanup(&root.to_string_lossy()).unwrap();
            enforce_category_boundaries(&root).unwrap();
            super::consolidate_rulesets(&root).unwrap();
            assert_eq!(read_rules(&rules.join("NSFW.list")).unwrap(), nsfw);
            assert_eq!(read_rules(&rules.join("StreamHK.list")).unwrap(), hk);
            assert!(
                super::validate_consolidated_rulesets(&root, &Default::default())
                    .unwrap()
                    .is_empty()
            );
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn consolidated_coverage_guard_rejects_missing_members() {
        let root = consolidation_fixture();
        super::consolidate_rulesets(&root).unwrap();
        fs::write(
            root.join("rulesets/RULE-SET/JP.list"),
            "DOMAIN-SUFFIX,unrelated.example\n",
        )
        .unwrap();
        assert!(
            !super::validate_consolidated_rulesets(&root, &Default::default())
                .unwrap()
                .is_empty()
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn latest_publication_retires_aliases_but_keeps_reusable_internal_inputs() {
        let root = consolidation_fixture();
        let directory = root.join("rulesets/RULE-SET");
        let adblock = root.join("rulesets/AdBlock");
        fs::create_dir_all(adblock.join("github")).unwrap();
        for (name, header) in [
            (
                "AdBlock_Old_01.list",
                "# Retired PROMAX shard: upstream coverage changed.\n",
            ),
            (
                "AdBlock_Old_02.list",
                "# Retired PROMAX shard; refresh required.\n",
            ),
        ] {
            fs::write(adblock.join(name), header).unwrap();
            fs::write(adblock.join("github").join(name), header).unwrap();
        }
        fs::write(
            adblock.join("AdBlock_User.list"),
            "# User-owned empty list\n",
        )
        .unwrap();
        fs::write(
            directory.join("Gaming.list"),
            "DOMAIN-SUFFIX,game.example.test\n",
        )
        .unwrap();
        super::prepare_ruleset_inputs(&root).unwrap();
        super::consolidate_rulesets(&root).unwrap();
        super::split_published_rulesets(&root).unwrap();
        super::retire_ruleset_inputs(&root).unwrap();
        assert!(!adblock.join("AdBlock_Old_01.list").exists());
        assert!(!adblock.join("github/AdBlock_Old_02.list").exists());
        assert!(adblock.join("AdBlock_User.list").exists());
        assert!(directory.join("NSFW.list").is_file());
        assert!(!directory.join("Gaming.list").exists());
        assert!(!root.join("rulesets/Sources/compiled/NSFW.list").exists());
        assert!(!directory.join("JP_ip.list").exists());
        assert!(super::validate_published_layout(&root).unwrap().is_empty());
        let before = fs::read(directory.join("JP.list")).unwrap();
        super::prepare_ruleset_inputs(&root).unwrap();
        super::consolidate_rulesets(&root).unwrap();
        super::retire_ruleset_inputs(&root).unwrap();
        assert_eq!(before, fs::read(directory.join("JP.list")).unwrap());
        assert!(
            super::validate_consolidated_rulesets(&root, &Default::default())
                .unwrap()
                .is_empty()
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn jp_ownership_removes_service_children_without_claiming_shared_cdn_parents() {
        let root = consolidation_fixture();
        let directory = root.join("rulesets/RULE-SET");
        fs::write(
            root.join("rulesets/Sources/custom/JP_manual.list"),
            "DOMAIN-SUFFIX,misskey.io\nDOMAIN-SUFFIX,pixiv.net\nDOMAIN-SUFFIX,pximg.net\nDOMAIN-SUFFIX,18comic.vip\n",
        )
        .unwrap();
        fs::write(
            directory.join("GlobalProxy.list"),
            "DOMAIN-SUFFIX,pixiv.net\nDOMAIN,i.pximg.net\nDOMAIN-WILDCARD,cdn-msp?.18comic.vip\nDOMAIN-WILDCARD,cdn-msp?.vip\nDOMAIN-SUFFIX,cloudfront.net\n",
        )
        .unwrap();
        let compiled = root.join("rulesets/Sources/compiled");
        fs::create_dir_all(&compiled).unwrap();
        fs::rename(directory.join("CDN.list"), compiled.join("CDN.list")).unwrap();
        fs::write(
            compiled.join("CDN.list"),
            "DOMAIN-WILDCARD,cdn-msp?.18comic.vip\n",
        )
        .unwrap();
        super::consolidate_rulesets(&root).unwrap();
        super::enforce_jp_ownership(&root).unwrap();
        let global = read_rules(&directory.join("GlobalProxy.list")).unwrap();
        assert!(!global.contains("DOMAIN-SUFFIX,pixiv.net"));
        assert!(!global.contains("DOMAIN,i.pximg.net"));
        assert!(global.contains("DOMAIN-SUFFIX,cloudfront.net"));
        assert!(!global.contains("DOMAIN-WILDCARD,cdn-msp?.18comic.vip"));
        assert!(global.contains("DOMAIN-WILDCARD,cdn-msp?.vip"));
        assert!(
            super::validate_consolidated_rulesets(&root, &Default::default())
                .unwrap()
                .is_empty()
        );
        assert!(
            read_rules(&directory.join("JP.list"))
                .unwrap()
                .contains("DOMAIN-SUFFIX,pixiv.net")
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn category_headers_leave_routing_to_the_consumer() {
        let header = crate::generate_header(
            "Apple",
            "Apple service domains; routing is selected by the consumer",
            1,
        );
        assert!(header.lines().any(|line| line == "# Policy: USER-DEFINED"));
        assert!(header.lines().all(|line| line.starts_with('#')));
    }

    #[test]
    fn social_service_sources_exclude_an_ad_platform_without_blocking_services() {
        let root =
            std::env::temp_dir().join(format!("script-hub-collaboration-{}", std::process::id()));
        let manifest = super::Manifest {
            name: "SocialMedia".to_string(),
            local_paths: Vec::new(),
            remote_urls: vec!["https://fixture.test/communication.list".to_string()],
        };
        let downloads = HashMap::from([(
            manifest.remote_urls[0].clone(),
            "+.slack.com\n+.adsgram.ai\n+.matrix.org\n".to_string(),
        )]);
        super::process_manifest(&root, &manifest, &downloads).unwrap();
        let path = root.join("rulesets/RULE-SET/SocialMedia.list");
        let content = fs::read_to_string(&path).unwrap();
        assert!(!content.contains("adsgram.ai"));
        assert!(content.contains("DOMAIN-SUFFIX,slack.com\n"));
        assert!(content.contains("DOMAIN-SUFFIX,matrix.org\n"));
        assert!(content.contains("# Policy: USER-DEFINED\n"));
        let before = fs::read(&path).unwrap();
        super::process_manifest(&root, &manifest, &downloads).unwrap();
        assert_eq!(fs::read(path).unwrap(), before);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn shared_diagnostics_do_not_claim_ai_or_streaming_ownership() {
        let root = std::env::temp_dir().join(format!(
            "script-hub-operational-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
        ));
        for (name, body, retained, excluded) in [
            (
                "AI_proxy",
                "+.sentry.io\no33249.ingest.sentry.io\n+.openai.com\n+.auth0.com\n+.stripe.com\n+.tiktok.com\n",
                "DOMAIN,o33249.ingest.sentry.io",
                vec![
                    "DOMAIN-SUFFIX,sentry.io",
                    "DOMAIN-SUFFIX,auth0.com",
                    "DOMAIN-SUFFIX,stripe.com",
                    "DOMAIN-SUFFIX,tiktok.com",
                ],
            ),
            (
                "AI_direct",
                "+.doubao.com\n+.zijieapi.com\nmon.zijieapi.com\n+.bytednsdoc.com\n",
                "DOMAIN-SUFFIX,doubao.com",
                vec![
                    "DOMAIN-SUFFIX,zijieapi.com",
                    "DOMAIN,mon.zijieapi.com",
                    "DOMAIN-SUFFIX,bytednsdoc.com",
                ],
            ),
            (
                "StreamUS",
                "+.bam.nr-data.net\n+.js-agent.newrelic.com\n+.mobile-collector.newrelic.com\n+.hulu.com\n",
                "DOMAIN-SUFFIX,hulu.com",
                vec![
                    "DOMAIN-SUFFIX,bam.nr-data.net",
                    "DOMAIN-SUFFIX,js-agent.newrelic.com",
                    "DOMAIN-SUFFIX,mobile-collector.newrelic.com",
                ],
            ),
            (
                "StreamJP",
                "+.sentry.io\n+.niconico.jp\n",
                "DOMAIN-SUFFIX,niconico.jp",
                vec!["DOMAIN-SUFFIX,sentry.io"],
            ),
            (
                "Pixiv",
                "+.sentry.io\n+.pixiv.net\n",
                "DOMAIN-SUFFIX,pixiv.net",
                vec!["DOMAIN-SUFFIX,sentry.io"],
            ),
        ] {
            let manifest = super::Manifest {
                name: name.into(),
                local_paths: Vec::new(),
                remote_urls: vec!["https://fixture.test/services.list".into()],
            };
            process_manifest(
                &root,
                &manifest,
                &HashMap::from([(manifest.remote_urls[0].clone(), body.into())]),
            )
            .unwrap();
            let rules = read_rules(&super::input_path(&root, name, "")).unwrap();
            assert!(rules.contains(retained), "missing {name}: {retained}");
            for rule in excluded {
                assert!(!rules.contains(rule), "shared provider in {name}: {rule}");
            }
        }
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../rulesets/Sources/conf/SurgeConf_GlobalProxy.list");
        let fallback = read_rules(&source).unwrap();
        for rule in [
            "DOMAIN-SUFFIX,sentry.io",
            "DOMAIN-SUFFIX,bam.nr-data.net",
            "DOMAIN-SUFFIX,js-agent.newrelic.com",
            "DOMAIN-SUFFIX,mobile-collector.newrelic.com",
        ] {
            assert!(fallback.contains(rule), "lost shared fallback: {rule}");
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn service_upstreams_refresh_typed_domains_without_broadening_shared_parents() {
        const CURSOR: &str = "https://raw.githubusercontent.com/MetaCubeX/meta-rules-dat/meta/geo/geosite/cursor.list";
        const PERPLEXITY: &str = "https://raw.githubusercontent.com/MetaCubeX/meta-rules-dat/meta/geo/geosite/perplexity.list";
        const BLUESKY: &str = "https://raw.githubusercontent.com/MetaCubeX/meta-rules-dat/meta/geo/geosite/bluesky.list";
        const THREADS: &str = "https://raw.githubusercontent.com/MetaCubeX/meta-rules-dat/meta/geo/geosite/threads.list";
        let elevenlabs = format!("{}elevenlabs", super::V2FLY_GEOSITE);
        let tumblr = format!("{}tumblr", super::V2FLY_GEOSITE);
        let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut ai = None;
        let mut social = None;
        for manifest in super::discover_manifests(&repo_root).unwrap() {
            match manifest.name.as_str() {
                "AI_proxy" => ai = Some(manifest),
                "SocialMedia" => social = Some(manifest),
                _ => {}
            }
        }
        let mut ai = ai.unwrap();
        let mut social = social.unwrap();
        assert!(
            [CURSOR, PERPLEXITY, elevenlabs.as_str()]
                .iter()
                .all(|url| ai.remote_urls.iter().any(|source| source == *url))
        );
        assert!(
            [BLUESKY, THREADS, tumblr.as_str()]
                .iter()
                .all(|url| social.remote_urls.iter().any(|source| source == *url))
        );

        ai.local_paths.clear();
        social.local_paths.clear();
        let mut downloads: HashMap<String, String> = ai
            .remote_urls
            .iter()
            .chain(&social.remote_urls)
            .map(|url| (url.clone(), String::new()))
            .collect();
        for (url, body) in [
            (
                "https://raw.githubusercontent.com/MetaCubeX/meta-rules-dat/meta/geo/geosite/classical/category-ai-ru.list",
                "DOMAIN-SUFFIX,giga.chat",
            ),
            (CURSOR, "+.cursorapi.com\n+.cursorvm.com\n+.cursor-cdn.com"),
            (
                PERPLEXITY,
                "ppl-ai-file-upload.s3.amazonaws.com\npplx-res.cloudinary.com\n+.perplexity.com\n+.pplx.ai",
            ),
            (BLUESKY, "+.bsky.app\n+.bsky.network\n+.bsky.social"),
            (THREADS, "+.threads.com\n+.threads.net"),
            (elevenlabs.as_str(), "elevenlabsusercontent.com"),
            (tumblr.as_str(), "tumblr.com"),
        ] {
            downloads.insert(url.to_string(), body.to_string());
        }

        let root = std::env::temp_dir().join(format!(
            "script-hub-service-refresh-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let output = root.join("rulesets/RULE-SET");
        fs::create_dir_all(&output).unwrap();
        fs::write(output.join("AI_proxy.list"), "DOMAIN,retired-ai.example\n").unwrap();
        fs::write(
            output.join("SocialMedia.list"),
            "DOMAIN,retired-social.example\n",
        )
        .unwrap();
        let apple_before = b"DOMAIN-SUFFIX,apple.com\n";
        fs::write(output.join("Apple.list"), apple_before).unwrap();

        process_manifest(&root, &ai, &downloads).unwrap();
        process_manifest(&root, &social, &downloads).unwrap();

        let ai_rules = fs::read_to_string(output.join("AI_proxy.list")).unwrap();
        let social_rules = fs::read_to_string(output.join("SocialMedia.list")).unwrap();
        for rule in [
            "DOMAIN-SUFFIX,giga.chat",
            "DOMAIN-SUFFIX,cursorapi.com",
            "DOMAIN-SUFFIX,cursorvm.com",
            "DOMAIN-SUFFIX,cursor-cdn.com",
            "DOMAIN-SUFFIX,perplexity.com",
            "DOMAIN-SUFFIX,pplx.ai",
            "DOMAIN-SUFFIX,elevenlabsusercontent.com",
            "DOMAIN,ppl-ai-file-upload.s3.amazonaws.com",
            "DOMAIN,pplx-res.cloudinary.com",
        ] {
            assert!(ai_rules.lines().any(|line| line == rule), "missing {rule}");
        }
        for rule in [
            "DOMAIN-SUFFIX,bsky.network",
            "DOMAIN-SUFFIX,threads.com",
            "DOMAIN-SUFFIX,threads.net",
            "DOMAIN-SUFFIX,tumblr.com",
        ] {
            assert!(
                social_rules.lines().any(|line| line == rule),
                "missing {rule}"
            );
        }
        assert!(!ai_rules.contains("retired-ai.example"));
        assert!(!social_rules.contains("retired-social.example"));
        assert!(!ai_rules.contains("DOMAIN-SUFFIX,amazonaws.com"));
        assert!(!ai_rules.contains("DOMAIN-SUFFIX,cloudinary.com"));
        assert_eq!(fs::read(output.join("Apple.list")).unwrap(), apple_before);
        assert!(!output.join("AI_proxy_ip.list").exists());
        assert!(!output.join("SocialMedia_ip.list").exists());
        assert!(!output.join("AI_proxy_extra.list").exists());
        assert!(!output.join("SocialMedia_extra.list").exists());
        fs::remove_dir_all(root).unwrap();
    }

    fn rule_matches_host(rule: &str, host: &str) -> bool {
        let Some((kind, value)) = rule.split_once(',') else {
            return false;
        };
        let host = host.to_ascii_lowercase();
        let value = value.to_ascii_lowercase();
        match kind.to_ascii_uppercase().as_str() {
            "DOMAIN" => host == value,
            "DOMAIN-SUFFIX" => host == value || host.ends_with(&format!(".{value}")),
            "DOMAIN-KEYWORD" => host.contains(&value),
            "DOMAIN-WILDCARD" => {
                let pattern = regex::escape(&value)
                    .replace(r"\*", ".*")
                    .replace(r"\?", ".");
                regex::Regex::new(&format!("^{pattern}$"))
                    .is_ok_and(|pattern| pattern.is_match(&host))
            }
            "DOMAIN-REGEX" => {
                regex::Regex::new(&value).is_ok_and(|pattern| pattern.is_match(&host))
            }
            _ => false,
        }
    }

    #[test]
    fn reviewed_services_keep_exact_owners_in_profile_order() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../rulesets/RULE-SET");
        let routes: Vec<_> = super::manual_routing::AUTOMATIC
            .iter()
            .flat_map(|(_, names)| *names)
            .map(|&name| {
                (
                    name,
                    read_rules(&root.join(format!("{name}.list"))).unwrap(),
                )
            })
            .collect();
        for (host, expected) in [
            ("gradle.org", "GlobalProxy"),
            ("downloads.gradle.org", "GlobalProxy"),
            ("plugins.gradle.org", "GlobalProxy"),
            ("repo.gradle.org", "GlobalProxy"),
            ("services.gradle.org", "GlobalProxy"),
            ("swiftpackageindex.com", "GlobalProxy"),
            ("modelscope.cn", "AI_direct"),
            ("www.modelscope.cn", "AI_direct"),
            ("jywg.18.cn", "Direct"),
            ("login.gjzwfw.gov.cn", "Direct"),
            ("secure.login.gov", "GlobalProxy"),
        ] {
            let (owner, rules) = routes
                .iter()
                .find(|(_, rules)| rules.iter().any(|r| rule_matches_host(r, host)))
                .unwrap_or_else(|| panic!("no policy for {host}"));
            assert_eq!(*owner, expected, "{host}");
            assert!(rules.contains(&format!("DOMAIN,{host}")), "{host}");
            let neighbor = format!("fixture.{host}");
            assert!(
                !rules.iter().any(|r| rule_matches_host(r, &neighbor)),
                "{neighbor}"
            );
        }
    }

    #[test]
    fn published_search_and_regional_game_routes_match_the_flclash_domain_order() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../rulesets");
        let rules = |name: &str| read_rules(&root.join(format!("RULE-SET/{name}.list"))).unwrap();
        let direct = rules("Direct");
        let web = rules("Gaming_Web");
        let proxy = rules("GlobalProxy");
        for host in [
            "api-takumi.mihoyo.com",
            "dispatchcnglobal.yuanshen.com",
            "asset-mihayo.akamaized.net",
        ] {
            assert!(direct.iter().any(|r| rule_matches_host(r, host)), "{host}");
            assert!(!web.iter().any(|r| rule_matches_host(r, host)), "{host}");
        }
        for host in ["api-os-takumi.hoyoverse.com", "act.hoyolab.com"] {
            assert!(!direct.iter().any(|r| rule_matches_host(r, host)), "{host}");
            assert!(web.iter().any(|r| rule_matches_host(r, host)), "{host}");
        }
        assert!(
            !direct
                .iter()
                .any(|r| rule_matches_host(r, "another-publisher.akamaized.net"))
        );
        for rule in read_rules(&root.join("Sources/custom/PublicSearch_manual.list")).unwrap() {
            assert!(
                rule.starts_with("DOMAIN,") && proxy.contains(&rule),
                "{rule}"
            );
        }
    }

    #[test]
    fn published_game_endpoints_match_by_region_and_purpose() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../rulesets/RULE-SET");
        let owners = ["Gaming_Download", "Gaming_Play", "Direct", "Gaming_Web"].map(|name| {
            let rules = read_rules(&root.join(format!("{name}.list"))).unwrap();
            (name, super::RuleBoundary::from_rules(&rules))
        });
        let fallback =
            super::RuleBoundary::from_rules(&read_rules(&root.join("GlobalProxy.list")).unwrap());
        for host in [
            "comcast.net",
            "blizzard.top.comcast.net",
            "cdn.edge.blizzard.top.comcast.net",
        ] {
            assert!(!owners[0].1.covers(&format!("DOMAIN,{host}")), "{host}");
        }
        for host in ["anticheatexpert.com", "battleye.com", "easyanticheat.net"] {
            let query = format!("DOMAIN,{host}");
            assert!(!fallback.covers(&query), "{host} routed by GlobalProxy");
            assert!(!owners[3].1.covers(&query), "{host} routed by Gaming_Web");
        }
        for (host, expected) in [
            ("account.battlenet.com.cn", "Direct"),
            ("wow.blizzard.cn", "Direct"),
            ("ff.web.sdo.com", "Direct"),
            ("www.wegame.com.cn", "Direct"),
            ("endfield.hypergryph.com", "Direct"),
            ("csgo.com.cn", "Direct"),
            ("www.4399.com", "Direct"),
            ("www.xoyo.com", "Direct"),
            ("www.papegames.com", "Direct"),
            ("www.wanmei.com", "Direct"),
            ("store.epicgames.com", "Direct"),
            ("friends-public-service-prod06.ol.epicgames.com", "Direct"),
            ("master1.ddnet.org", "Direct"),
            ("ddnet.tw", "Direct"),
            ("anticheatexpert.com", "Gaming_Play"),
            ("service.anticheatexpert.com", "Gaming_Play"),
            ("pubg1.battleye.com", "Gaming_Play"),
            ("easyanticheat.net", "Gaming_Play"),
            ("patchcdn.pathofexile.com", "Gaming_Download"),
            ("account.battle.net", "Gaming_Web"),
            ("store.steampowered.com", "Gaming_Web"),
            ("api.steampowered.com", "Gaming_Web"),
            ("login.steampowered.com", "Gaming_Web"),
            ("store.steamstatic.com", "Gaming_Web"),
            ("shared.steamstatic.com", "Gaming_Web"),
            ("store.fastly.steamstatic.com", "Gaming_Web"),
            ("shared.fastly.steamstatic.com", "Gaming_Web"),
            ("content-origin.steampowered.com", "Gaming_Download"),
            ("patch-dl.ffxiv.com", "Gaming_Download"),
            ("edge.blizzard.top.comcast.net", "Gaming_Download"),
            ("riotgamespatcher-a.akamaihd.net", "Gaming_Download"),
            ("patches.rockstargames.com", "Gaming_Download"),
            ("resources.download.minecraft.net", "Gaming_Download"),
            ("libraries.minecraft.net", "Gaming_Download"),
            ("sessionserver.mojang.com", "Gaming_Web"),
            ("multiplayer.factorio.com", "Gaming_Play"),
            ("auth.factorio.com", "Gaming_Web"),
            ("coordinator.openttd.org", "Gaming_Play"),
            ("binaries.openttd.org", "Gaming_Download"),
            ("servers.luanti.org", "Gaming_Play"),
            ("content.luanti.org", "Gaming_Web"),
            ("www.arknights.global", "Gaming_Web"),
        ] {
            let query = format!("DOMAIN,{host}");
            let first = owners.iter().find(|(_, rules)| rules.covers(&query));
            assert_eq!(first.map(|(name, _)| *name), Some(expected), "{host}");
        }
    }

    #[test]
    fn broadcaster_routes_and_exact_playback_exceptions_precede_shared_cdns() {
        let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../rulesets/RULE-SET");
        let boundary = |name: &str| {
            super::RuleBoundary::from_rules(
                &read_rules(&directory.join(format!("{name}.list"))).unwrap(),
            )
        };
        let fallback = read_rules(&directory.join("GlobalProxy.list")).unwrap();
        let global = super::RuleBoundary::from_rules(&fallback);
        for (name, hosts) in [
            ("StreamJP", ["www.fujitv.co.jp", "www.ntv.co.jp"]),
            ("StreamDE", ["www.zdf.de", "www.ardmediathek.de"]),
            ("StreamDE", ["www.dw.com", "www1.wdr.de"]),
            ("StreamDE", ["www.rbb-online.de", "www.rbb24.de"]),
            ("StreamFR", ["www.france.tv", "www.tf1.fr"]),
            ("StreamFR", ["www.bfmtv.com", "www.francetvinfo.fr"]),
            ("StreamGB", ["www.bbc.co.uk", "www.itv.com"]),
            ("StreamIN", ["www.indiatoday.in", "www.ndtv.com"]),
            ("StreamLT", ["www.lrt.lt", "www.tv3.lt"]),
            ("StreamMY", ["www.astro.com.my", "tv1.rtm.gov.my"]),
            ("StreamNL", ["npo.nl", "www.rtl.nl"]),
            ("StreamNL", ["www.sbs6.nl", "www.kijk.nl"]),
            ("StreamNL", ["nos.nl", "www.nos.nl"]),
            ("StreamSG", ["www.channelnewsasia.com", "www.mewatch.sg"]),
            ("HK", ["hoy.tv", "www.rthk.hk"]),
            ("MO", ["www.tdm.com.mo", "www.macaucabletv.com"]),
            ("TW", ["www.ftv.com.tw", "www.pts.org.tw"]),
            ("StreamUS", ["pluto.tv", "tubitv.com"]),
            ("StreamUS", ["www.primevideo.com", "amazonvideo.com"]),
            ("StreamUS", ["aiv-cdn.net", "hulu.com"]),
            ("Gaming_Web", ["riotgames.com", "leagueoflegends.com"]),
        ] {
            let service = boundary(name);
            for host in hosts {
                let rule = format!("DOMAIN,{host}");
                assert!(service.covers(&rule), "{name} missing {host}");
                assert!(!global.covers(&rule), "fallback still owns {host}");
            }
        }
        for host in [
            "www.ebs.co.kr",
            "kbsworld.kbs.co.kr",
            "www.ytn.co.kr",
            "tving.com",
        ] {
            let rule = format!("DOMAIN,{host}");
            assert!(boundary("StreamKR").covers(&rule));
            assert!(!global.covers(&rule), "fallback still owns {host}");
        }
        // An exact BBC exception must not reclassify the shared Akamai parent.
        let playback = "DOMAIN,ve-dash-uk-live.akamaized.net";
        assert!(
            read_rules(&directory.join("StreamGB.list"))
                .unwrap()
                .contains(playback)
        );
        assert!(!fallback.contains(playback));
        assert!(global.covers("DOMAIN,unrelated.akamaized.net"));
        assert!(!boundary("StreamGB").covers("DOMAIN,unrelated.akamaized.net"));
        let gb = read_rules(&directory.join("StreamGB.list")).unwrap();
        assert!(!gb.contains("DOMAIN-KEYWORD,uk-live"));
        assert!(!boundary("StreamGB").covers("DOMAIN,unrelated.co.uk"));
    }

    #[test]
    fn apple_music_hosts_are_owned_by_apple_and_not_generic_routing_categories() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let directory = root.join("rulesets/RULE-SET");
        let apple = read_rules(&directory.join("Apple.list")).unwrap();
        let apple_boundary = super::RuleBoundary::from_rules(&apple);
        let music_hosts = [
            "music.apple.com",
            "amp-api-edge.music.apple.com",
            "audio-ssl.itunes.apple.com",
            "aod-ssl.itunes.apple.com",
            "is1-ssl.mzstatic.com",
            "s.mzstatic.com",
        ];

        for host in music_hosts {
            assert!(
                apple_boundary.covers(&format!("DOMAIN,{host}")),
                "Apple.list should own {host}"
            );
            for category in ["GlobalProxy", "CDN", "AppleNews"] {
                let rules = read_rules(&super::input_path(&root, category, "")).unwrap();
                let matching: Vec<_> = rules
                    .iter()
                    .filter(|rule| rule_matches_host(rule, host))
                    .collect();
                assert!(
                    matching.is_empty(),
                    "{host} also matches {category}: {matching:?}"
                );
            }
        }
    }

    #[test]
    fn remote_content_joins_borrowed_sources_in_order_including_empty_bodies() {
        let urls = ["first", "empty", "last", "missing"]
            .map(str::to_string)
            .to_vec();
        let downloads = HashMap::from([
            ("first".to_string(), "alpha".to_string()),
            ("empty".to_string(), String::new()),
            ("last".to_string(), "omega".to_string()),
        ]);

        assert_eq!(
            remote_content("GlobalProxy", &urls, &downloads).unwrap(),
            "alpha\n\nomega"
        );
    }

    #[test]
    fn reverse_domain_labels_avoids_intermediate_storage_without_changing_labels() {
        assert_eq!(reverse_domain_labels("www.example.com"), "com.example.www");
        assert_eq!(reverse_domain_labels("bücher.example"), "example.bücher");
        assert_eq!(reverse_domain_labels("example."), ".example");
    }

    #[test]
    fn regional_games_refresh_privately_and_survive_a_bad_download() {
        let root = consolidation_fixture();
        let links = root.join("rulesets/Sources/Links");
        fs::create_dir_all(&links).unwrap();
        let url = format!("{}category-games-cn.list", super::CLASSICAL_GEOSITE);
        fs::write(links.join("MainlandGaming_sources.list"), &url).unwrap();
        let manifest = discover_manifests(&root).unwrap().pop().unwrap();
        let refresh = |body: &str| {
            process_manifest(
                &root,
                &manifest,
                &HashMap::from([(url.clone(), body.to_string())]),
            )
        };
        assert!(super::mainland_games(&root).is_err());
        refresh("DOMAIN-SUFFIX,old.example").unwrap();
        refresh("DOMAIN,play.example\nDOMAIN-REGEX,^ignored$").unwrap();
        assert!(refresh("! unavailable").is_err());
        let games = super::mainland_games(&root).unwrap();
        assert_eq!(
            games,
            std::collections::BTreeSet::from(["DOMAIN,play.example".into()])
        );
        assert!(!root.join("rulesets/RULE-SET/MainlandGaming.list").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn gaming_split_prioritizes_endpoints_and_keeps_shared_domains_in_web() {
        let root = std::env::temp_dir().join(format!("script-hub-gaming-{}", std::process::id()));
        let rules = root.join("rulesets/RULE-SET");
        let sources = root.join("rulesets/Sources/custom");
        fs::create_dir_all(&rules).unwrap();
        fs::create_dir_all(&sources).unwrap();
        let legacy = "DOMAIN-SUFFIX,epicgames.com\nDOMAIN,download.epicgames.com\nDOMAIN,match.epicgames.com\nDOMAIN-SUFFIX,patchy-game.test\nDOMAIN,login.live.com\nDOMAIN-KEYWORD,epicgames\nPROCESS-NAME,launcher.exe\n";
        fs::write(
            root.join(super::MAINLAND_GAMES),
            "DOMAIN-SUFFIX,game-cn.example\n",
        )
        .unwrap();
        fs::write(rules.join("Direct.list"), "DOMAIN,local.example\n").unwrap();
        fs::write(
            sources.join("Gaming_manual.list"),
            "DOMAIN,portal.example,DIRECT\nDOMAIN,login.game-cn.example\nDOMAIN,match.epicgames.com\n",
        )
        .unwrap();
        let legacy = format!("{legacy}DOMAIN,login.game-cn.example\n");
        fs::write(rules.join("Gaming.list"), &legacy).unwrap();
        fs::write(
            rules.join("Direct.list"),
            "DOMAIN-SUFFIX,patchy-game.test\n",
        )
        .unwrap();
        fs::write(
            rules.join("Gaming_Download.list"),
            "DOMAIN-SUFFIX,game-cdn.example\n",
        )
        .unwrap();
        fs::write(
            sources.join("Gaming_Download_manual.list"),
            "# download\nDOMAIN,download.epicgames.com\n",
        )
        .unwrap();
        fs::write(
            sources.join("Gaming_Play_manual.list"),
            "DOMAIN,match.epicgames.com\n",
        )
        .unwrap();
        split_gaming_rules(&root).unwrap();
        assert!(
            read_rules(&rules.join("Direct.list"))
                .unwrap()
                .contains("DOMAIN-SUFFIX,game-cn.example")
        );
        assert!(
            !read_rules(&rules.join("Gaming_Web.list"))
                .unwrap()
                .contains("DOMAIN,login.game-cn.example")
        );
        let download = fs::read_to_string(rules.join("Gaming_Download.list")).unwrap();
        assert!(download.contains("DOMAIN-SUFFIX,game-cdn.example"));
        assert!(download.contains("DOMAIN,download.epicgames.com"));
        let web = fs::read_to_string(rules.join("Gaming_Web.list")).unwrap();
        assert!(web.contains("DOMAIN-SUFFIX,epicgames.com"));
        assert!(web.lines().any(|line| line == "DOMAIN,portal.example"));
        assert!(!web.contains("DOMAIN-SUFFIX,patchy-game.test"));
        assert!(!web.contains("download.epicgames.com"));
        assert!(!web.contains("match.epicgames.com"));
        assert!(!web.contains("login.live.com"));
        assert!(!web.contains("PROCESS-NAME") && !web.contains("DOMAIN-KEYWORD"));
        assert_eq!(
            fs::read_to_string(rules.join("Gaming.list")).unwrap(),
            legacy
        );
        fs::write(
            sources.join("Gaming_Play_manual.list"),
            "DOMAIN-SUFFIX,epicgames.com\n",
        )
        .unwrap();
        assert!(split_gaming_rules(&root).is_err());
        assert_eq!(
            fs::read_to_string(rules.join("Gaming_Web.list")).unwrap(),
            web
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn international_speedtest_boundary_keeps_china_and_shared_parent() {
        let root = consolidation_fixture();
        fs::remove_file(root.join("rulesets/Sources/custom/JP_manual.list")).unwrap();
        let rules = root.join("rulesets/RULE-SET");
        let links = root.join("rulesets/Sources/Links");
        fs::create_dir_all(&links).unwrap();
        fs::create_dir_all(root.join("rulesets/AdBlock")).unwrap();
        fs::write(
            links.join("Kelee_SpeedtestInternational_local.yaml"),
            "# International\npayload:\n  - DOMAIN,http\n  - DOMAIN,foreign.test\n  - DOMAIN,shared.test\n  - DOMAIN,child.cdn.test\n",
        ).unwrap();
        fs::write(
            links.join("Kelee_SpeedtestChina_local.yaml"),
            "payload:\n  - DOMAIN,shared.test\n  - DOMAIN,china.test\n",
        )
        .unwrap();
        fs::write(
            rules.join("Direct.list"),
            "DOMAIN,foreign.test\nDOMAIN,shared.test\nDOMAIN,china.test\nDOMAIN-SUFFIX,cdn.test\n",
        )
        .unwrap();
        let errors = validate_category_boundaries(&root).unwrap();
        assert!(
            errors
                .iter()
                .any(|error| error == "Direct contains 1 international-only speedtest rule(s)")
        );
        enforce_category_boundaries(&root).unwrap();
        let direct = fs::read_to_string(rules.join("Direct.list")).unwrap();
        assert!(!direct.contains("DOMAIN,foreign.test"));
        assert!(direct.contains("DOMAIN,shared.test"));
        assert!(direct.contains("DOMAIN,china.test"));
        assert!(direct.contains("DOMAIN-SUFFIX,cdn.test"));
        let proxy = fs::read_to_string(rules.join("GlobalProxy.list")).unwrap();
        assert!(proxy.contains("DOMAIN,foreign.test"));
        assert!(validate_category_boundaries(&root).unwrap().is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn international_speedtest_migration_preserves_specialized_ownership() {
        let root = consolidation_fixture();
        fs::remove_file(root.join("rulesets/Sources/custom/JP_manual.list")).unwrap();
        let rules = root.join("rulesets/RULE-SET");
        let links = root.join("rulesets/Sources/Links");
        fs::create_dir_all(&links).unwrap();
        fs::create_dir_all(root.join("rulesets/AdBlock")).unwrap();
        fs::write(
            links.join("Kelee_SpeedtestInternational_local.yaml"),
            "payload:\n  - DOMAIN,foreign.test\n",
        )
        .unwrap();
        fs::write(
            links.join("Kelee_SpeedtestChina_local.yaml"),
            "payload:\n  - DOMAIN,china.test\n",
        )
        .unwrap();
        fs::write(
            rules.join("Direct.list"),
            "DOMAIN,foreign.test\nDOMAIN,china.test\n",
        )
        .unwrap();
        let owner = "DOMAIN,foreign.test\n";
        fs::write(rules.join("Google.list"), owner).unwrap();

        enforce_category_boundaries(&root).unwrap();

        assert!(
            !read_rules(&rules.join("Direct.list"))
                .unwrap()
                .contains("DOMAIN,foreign.test")
        );
        assert!(
            !read_rules(&rules.join("GlobalProxy.list"))
                .unwrap()
                .contains("DOMAIN,foreign.test")
        );
        assert_eq!(
            fs::read_to_string(rules.join("Google.list")).unwrap(),
            owner
        );
        assert!(validate_category_boundaries(&root).unwrap().is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn maintained_speedtest_sources_parse() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let (china, international) = super::speedtest_boundary(&root).unwrap();
        assert!(china.covers("DOMAIN,cesu-hz.zjtelecom.com.cn"));
        assert!(international.covers("DOMAIN,speedtest-london-east.vodafone.co.uk"));
    }

    #[test]
    fn unavailable_speedtest_sources_leave_outputs_unchanged() {
        let root = consolidation_fixture();
        let rules = root.join("rulesets/RULE-SET");
        let links = root.join("rulesets/Sources/Links");
        fs::create_dir_all(&links).unwrap();
        fs::write(links.join("Direct_sources.list"), "# fixture\n").unwrap();
        fs::write(rules.join("Direct.list"), "DOMAIN,foreign.test\n").unwrap();
        let direct = fs::read(rules.join("Direct.list")).unwrap();
        let proxy = fs::read(rules.join("GlobalProxy.list")).unwrap();
        let apple = fs::read(rules.join("Apple.list")).unwrap();
        assert!(enforce_category_boundaries(&root).is_err());
        assert_eq!(fs::read(rules.join("Direct.list")).unwrap(), direct);
        assert_eq!(fs::read(rules.join("GlobalProxy.list")).unwrap(), proxy);
        assert_eq!(fs::read(rules.join("Apple.list")).unwrap(), apple);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn global_proxy_removes_covered_specialized_rules_without_removing_parents() {
        let root = consolidation_fixture();
        let rules = root.join("rulesets/RULE-SET");
        let adblock = root.join("rulesets/AdBlock");
        fs::create_dir_all(&adblock).unwrap();
        let cdn = fs::read_to_string(rules.join("CDN.list")).unwrap();
        fs::write(
            rules.join("CDN.list"),
            format!("{cdn}\nDOMAIN,cdn-owner.ai.test\n"),
        )
        .unwrap();
        super::consolidate_rulesets(&root).unwrap();
        fs::write(rules.join("Direct.list"), "DOMAIN,direct.test\n").unwrap();
        let apple = fs::read_to_string(rules.join("Apple.list")).unwrap();
        fs::write(
            rules.join("Apple.list"),
            format!("{apple}\nDOMAIN-SUFFIX,apple.test\n"),
        )
        .unwrap();
        let jp = fs::read_to_string(rules.join("JP.list")).unwrap();
        fs::write(
            rules.join("JP.list"),
            format!("{jp}\nDOMAIN-SUFFIX,japan.test\nDOMAIN,asset.shared.test\n"),
        )
        .unwrap();
        fs::write(rules.join("AI_proxy.list"), "DOMAIN-SUFFIX,ai.test\n").unwrap();
        // A retired input must not independently claim a public fallback rule.
        fs::write(rules.join("Gaming.list"), "DOMAIN,legacy.test\n").unwrap();
        fs::write(adblock.join("Advertising.list"), "DOMAIN-SUFFIX,ads.test\n").unwrap();
        let proxy = fs::read_to_string(rules.join("GlobalProxy.list")).unwrap();
        fs::write(
            rules.join("GlobalProxy.list"),
            format!("{proxy}\nDOMAIN,store.apple.test\nDOMAIN,video.japan.test\nDOMAIN,api.ai.test\nDOMAIN,track.ads.test\nDOMAIN,legacy.test\nDOMAIN-SUFFIX,shared.test\n"),
        )
        .unwrap();

        let errors = validate_category_boundaries(&root).unwrap();
        assert!(errors.iter().any(|error| error.contains("AdBlock-covered")));
        assert!(
            errors
                .iter()
                .any(|error| error.contains("specialized-category-covered"))
        );
        assert!(errors.iter().any(|error| error.contains("Apple-owned")));
        assert_eq!(enforce_category_boundaries(&root).unwrap().2, 5);
        assert!(validate_category_boundaries(&root).unwrap().is_empty());
        let proxy = fs::read_to_string(rules.join("GlobalProxy.list")).unwrap();
        for host in [
            "store.apple.test",
            "video.japan.test",
            "api.ai.test",
            "track.ads.test",
            "cdn-owner.ai.test",
        ] {
            assert!(!proxy.contains(host), "unexpected proxy rule for {host}");
        }
        assert!(proxy.contains("DOMAIN,legacy.test"));
        assert!(proxy.contains("DOMAIN-SUFFIX,shared.test"));
        let cdn = fs::read_to_string(rules.join("CDN.list")).unwrap();
        fs::write(
            rules.join("CDN.list"),
            format!("{cdn}\nDOMAIN,missing-unowned.test\n"),
        )
        .unwrap();
        assert!(
            validate_category_boundaries(&root)
                .unwrap()
                .iter()
                .any(|error| error == "GlobalProxy is missing consolidated CDN rules")
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn exact_domain_overlaps_its_suffix_apex_without_covering_the_subtree() {
        let rules = std::collections::BTreeSet::from(["DOMAIN,lookup.example".to_string()]);
        let boundary = super::RuleBoundary::from_rules(&rules);
        assert!(boundary.intersects("DOMAIN-SUFFIX,lookup.example"));
        assert!(!boundary.intersects("DOMAIN-SUFFIX,tracker.lookup.example"));
        assert!(!boundary.covers("DOMAIN-SUFFIX,lookup.example"));
    }

    #[test]
    fn regional_cleanup_drops_blocked_descendants_not_playback_or_parent_sites() {
        let root = consolidation_fixture();
        let dir = root.join("rulesets/RULE-SET");
        fs::create_dir_all(root.join("rulesets/AdBlock")).unwrap();
        fs::write(
            root.join("rulesets/AdBlock/Privacy.list"),
            "DOMAIN-SUFFIX,tracker.test\nDOMAIN,ads.publisher.test\n",
        )
        .unwrap();
        fs::write(dir.join("Direct.list"), "DOMAIN,local.test\n").unwrap();
        fs::write(
            dir.join("StreamHK.list"),
            "DOMAIN,vod.tv.test\nDOMAIN,metrics.tracker.test\n",
        )
        .unwrap();
        fs::write(
            dir.join("StreamUS.list"),
            "DOMAIN,play.tv.test\nDOMAIN-SUFFIX,us.tracker.test\n",
        )
        .unwrap();
        fs::write(
            dir.join("GB.list"),
            "DOMAIN-SUFFIX,publisher.test\nDOMAIN,stats.tracker.test\n",
        )
        .unwrap();
        super::prepare_ruleset_inputs(&root).unwrap();
        super::retire_ruleset_inputs(&root).unwrap();
        for _ in 0..2 {
            super::consolidate_rulesets(&root).unwrap();
            enforce_category_boundaries(&root).unwrap();
            for (file, keep) in [
                ("HK", "DOMAIN,vod.tv.test"),
                ("StreamUS", "DOMAIN,play.tv.test"),
                ("GB", "DOMAIN-SUFFIX,publisher.test"),
            ] {
                let output = read_rules(&dir.join(format!("{file}.list"))).unwrap();
                assert!(output.contains(keep));
                assert!(
                    !output.iter().any(|r| r.ends_with(".tracker.test")),
                    "{file}"
                );
            }
            let issues = validate_category_boundaries(&root).unwrap();
            assert!(issues.is_empty(), "{issues:?}");
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn category_boundaries_remove_only_mutually_exclusive_exact_rules() {
        let root =
            std::env::temp_dir().join(format!("script-hub-general-update-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("rulesets/RULE-SET")).unwrap();
        fs::create_dir_all(root.join("rulesets/AdBlock")).unwrap();
        fs::write(
            root.join("rulesets/RULE-SET/Direct.list"),
            "DOMAIN,cn.example\nDOMAIN,track.ads.example\nDOMAIN-SUFFIX,shop.test\n",
        )
        .unwrap();
        fs::write(
            root.join("rulesets/RULE-SET/GlobalProxy.list"),
            "DOMAIN,cn.example\nDOMAIN,global.example\n",
        )
        .unwrap();
        fs::write(
            root.join("rulesets/RULE-SET/SocialMedia.list"),
            "DOMAIN-SUFFIX,social.example\n",
        )
        .unwrap();
        fs::write(
            root.join("rulesets/RULE-SET/NSFW.list"),
            "DOMAIN-SUFFIX,adult.example\nDOMAIN,cdn.social.example\nDOMAIN-SUFFIX,crunchyroll.com\nDOMAIN-SUFFIX,10bet.com\n",
        )
        .unwrap();
        fs::write(
            root.join("rulesets/RULE-SET/Apple.list"),
            "DOMAIN-SUFFIX,apple.example\n",
        )
        .unwrap();
        fs::write(
            root.join("rulesets/AdBlock/Advertising.list"),
            "DOMAIN-SUFFIX,ads.example\nDOMAIN,ad.shop.test\n",
        )
        .unwrap();

        assert_eq!(validate_category_boundaries(&root).unwrap().len(), 3);
        assert_eq!(enforce_category_boundaries(&root).unwrap(), (1, 0, 1, 3));
        assert!(validate_category_boundaries(&root).unwrap().is_empty());
        let direct = fs::read_to_string(root.join("rulesets/RULE-SET/Direct.list")).unwrap();
        let proxy = fs::read_to_string(root.join("rulesets/RULE-SET/GlobalProxy.list")).unwrap();
        let nsfw = fs::read_to_string(root.join("rulesets/RULE-SET/NSFW.list")).unwrap();
        assert!(direct.contains("# Policy: USER-DEFINED"));
        assert!(direct.contains("DOMAIN,cn.example"));
        assert!(direct.contains("DOMAIN-SUFFIX,shop.test"));
        assert!(!direct.contains("track.ads.example"));
        assert!(proxy.contains("DOMAIN,global.example"));
        assert!(!proxy.contains("cn.example"));
        assert!(nsfw.contains("DOMAIN-SUFFIX,adult.example"));
        assert!(!nsfw.contains("social.example"));
        assert!(!nsfw.contains("crunchyroll.com"));
        assert!(!nsfw.contains("10bet.com"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn microsoft_split_retires_legacy_rules_without_ingesting_them() {
        let root = consolidation_fixture();
        let rules = root.join("rulesets/RULE-SET");
        let sources = root.join("rulesets/Sources");
        fs::create_dir_all(sources.join("Links")).unwrap();
        fs::create_dir_all(root.join("rulesets/AdBlock")).unwrap();
        fs::write(
            sources.join("Links/Microsoft_proxy_sources.list"),
            "# Microsoft and GitHub\n",
        )
        .unwrap();
        let github = "DOMAIN-SUFFIX,github.com\nDOMAIN-SUFFIX,githubusercontent.com\nDOMAIN,github-cloud.s3.amazonaws.com\n";
        let microsoft = "DOMAIN-SUFFIX,cloud.microsoft\nDOMAIN-SUFFIX,static.microsoft\nDOMAIN-SUFFIX,usercontent.microsoft\n";
        fs::write(sources.join("custom/GitHub_manual.list"), github).unwrap();
        fs::write(sources.join("custom/Microsoft_manual.list"), microsoft).unwrap();
        super::consolidate_rulesets(&root).unwrap();
        for (name, content) in [
            (
                "GitHub",
                "DOMAIN-SUFFIX,jetbrains.com\nDOMAIN-KEYWORD,github\n",
            ),
            ("GitHub_extra", "DOMAIN-KEYWORD,github\n"),
            ("Microsoft", "DOMAIN-SUFFIX,retired.example\n"),
            ("Microsoft_extra", "PROCESS-NAME,Retired\n"),
            (
                "Microsoft_proxy",
                "DOMAIN-SUFFIX,githubusercontent.com\nDOMAIN-SUFFIX,github-cloud.s3.amazonaws.com\nDOMAIN-SUFFIX,microsoftonline.com\nDOMAIN-SUFFIX,windows.net\nDOMAIN,login.microsoftonline.com\nDOMAIN-SUFFIX,edgesuite.net\nDOMAIN-SUFFIX,akadns.net\nDOMAIN,ms.example.edgekey.net\n",
            ),
            ("Microsoft_proxy_extra", "PROCESS-NAME,OneDrive\n"),
            ("AI_proxy", "DOMAIN,api.github.com\nDOMAIN,api.ai.test\n"),
            (
                "Direct",
                "DOMAIN,github.com\nDOMAIN-SUFFIX,login.live.com\nDOMAIN,notgithub.com\nDOMAIN-SUFFIX,edgekey.net\nDOMAIN-SUFFIX,edgesuite.net\nDOMAIN-SUFFIX,downloads.example.edgesuite.net\n",
            ),
        ] {
            fs::write(rules.join(format!("{name}.list")), content).unwrap();
        }
        let proxy = fs::read_to_string(rules.join("GlobalProxy.list")).unwrap();
        fs::write(
            rules.join("GlobalProxy.list"),
            format!("{proxy}\nDOMAIN,raw.githubusercontent.com\nDOMAIN,github-cloud.s3.amazonaws.com\nDOMAIN-SUFFIX,s3.amazonaws.com\nDOMAIN,account.live.com\nDOMAIN-SUFFIX,static.microsoft\n"),
        )
        .unwrap();

        assert!(
            validate_category_boundaries(&root)
                .unwrap()
                .iter()
                .any(|error| error.contains("violates Microsoft direct/proxy service ownership"))
        );
        enforce_category_boundaries(&root).unwrap();
        super::split_published_rulesets(&root).unwrap();
        assert!(validate_category_boundaries(&root).unwrap().is_empty());
        for retired in ["GitHub", "GitHub_extra", "Microsoft", "Microsoft_extra"] {
            assert!(!rules.join(format!("{retired}.list")).exists());
        }
        assert_eq!(
            read_rules(&rules.join("Microsoft_proxy.list")).unwrap(),
            super::parse_rules(&format!(
                "{github}{microsoft}DOMAIN-SUFFIX,microsoftonline.com\nDOMAIN-SUFFIX,windows.net\nDOMAIN,ms.example.edgekey.net\n"
            ))
        );
        assert_eq!(
            read_rules(&rules.join("Microsoft_proxy_extra.list")).unwrap(),
            super::parse_rules("PROCESS-NAME,OneDrive\n")
        );
        assert!(!rules.join("Microsoft_direct_ip.list").exists());
        assert_eq!(
            read_rules(&rules.join("AI_proxy.list")).unwrap(),
            super::parse_rules("DOMAIN,api.ai.test\n")
        );
        let direct = read_rules(&rules.join("Microsoft_direct.list")).unwrap();
        assert_eq!(
            direct,
            super::service_ownership::MICROSOFT_SIGN_IN_HOSTS
                .iter()
                .map(|host| format!("DOMAIN,{host}"))
                .collect()
        );
        assert_eq!(
            read_rules(&rules.join("Direct.list")).unwrap(),
            super::parse_rules(
                "DOMAIN,notgithub.com\nDOMAIN-SUFFIX,downloads.example.edgesuite.net\n"
            )
        );
        let proxy = read_rules(&rules.join("GlobalProxy.list")).unwrap();
        assert!(proxy.contains("DOMAIN-SUFFIX,s3.amazonaws.com"));
        for zone in ["edgesuite.net", "edgekey.net", "akadns.net"] {
            assert!(proxy.contains(&format!("DOMAIN-SUFFIX,{zone}")));
        }
        assert!(!proxy.contains("DOMAIN-SUFFIX,jetbrains.com"));
        assert!(!proxy.contains("DOMAIN,raw.githubusercontent.com"));
        assert!(!proxy.contains("DOMAIN,account.live.com"));
        assert!(!proxy.contains("DOMAIN-SUFFIX,static.microsoft"));
        assert!(super::service_ownership::plan(&root).unwrap().is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn category_boundaries_detect_apple_adblock_hierarchy() {
        let root =
            std::env::temp_dir().join(format!("script-hub-apple-boundary-{}", std::process::id()));
        let rules = root.join("rulesets/RULE-SET");
        let adblock = root.join("rulesets/AdBlock");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&rules).unwrap();
        fs::create_dir_all(&adblock).unwrap();
        fs::write(
            rules.join("Direct.list"),
            "DOMAIN,direct.example\nDOMAIN,weather.apple.test\n",
        )
        .unwrap();
        fs::write(
            rules.join("GlobalProxy.list"),
            "DOMAIN,proxy.example\nDOMAIN,store.apple.test\nDOMAIN-SUFFIX,shared.test\n",
        )
        .unwrap();
        fs::write(
            rules.join("Apple.list"),
            "DOMAIN-SUFFIX,apple.test\nDOMAIN,asset.shared.test\n",
        )
        .unwrap();
        fs::write(
            adblock.join("Advertising.list"),
            "DOMAIN,metrics.apple.test\n",
        )
        .unwrap();
        fs::write(
            adblock.join("Telemetry.list"),
            "DOMAIN,notifications.apple.test\n",
        )
        .unwrap();

        let errors = validate_category_boundaries(&root).unwrap();
        assert_eq!(
            errors,
            vec![
                "Direct contains 1 Apple-owned rule(s); Apple routing belongs to Apple.list",
                "GlobalProxy contains 1 Apple-owned rule(s); Apple routing belongs to Apple.list",
                "AdBlock contains 2 Apple service overlap(s)",
            ]
        );
        assert_eq!(enforce_category_boundaries(&root).unwrap(), (0, 1, 1, 0));
        let direct = fs::read_to_string(rules.join("Direct.list")).unwrap();
        let proxy = fs::read_to_string(rules.join("GlobalProxy.list")).unwrap();
        assert!(!direct.contains("weather.apple.test"));
        assert!(!proxy.contains("store.apple.test"));
        assert!(proxy.contains("DOMAIN-SUFFIX,shared.test"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn boundary_builds_descendant_index_only_when_needed_and_invalidates_it() {
        let mut boundary = super::RuleBoundary::default();
        boundary.insert("DOMAIN,one.example.test");
        assert!(boundary.covers("DOMAIN,one.example.test"));
        assert!(boundary.reversed_hosts.get().is_none());
        assert!(boundary.intersects("DOMAIN-SUFFIX,example.test"));
        assert!(boundary.reversed_hosts.get().is_some());
        boundary.insert("DOMAIN,two.other.test");
        assert!(boundary.reversed_hosts.get().is_none());
        assert!(boundary.intersects("DOMAIN-SUFFIX,other.test"));
    }

    #[test]
    fn published_blocks_cannot_shadow_whitelisted_service_hosts() {
        let root = consolidation_fixture();
        let path = root.join(crate::promax::safety::WHITELIST_PATH);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            path,
            "DOMAIN,Login.Service.test\nDOMAIN,example.test\nDOMAIN-SUFFIX,store.test\n",
        )
        .unwrap();
        let mut boundary = super::RuleBoundary::default();
        for rule in [
            "DOMAIN-SUFFIX,ads.example.test",
            "DOMAIN,service.test",
            "DOMAIN-SUFFIX,otherstore.test",
        ] {
            boundary.insert(rule);
        }
        assert!(
            super::blocked_whitelist_hosts(&root, &boundary)
                .unwrap()
                .is_empty()
        );
        boundary.insert("DOMAIN-SUFFIX,service.test");
        boundary.insert("DOMAIN,store.test");
        assert_eq!(
            super::blocked_whitelist_hosts(&root, &boundary).unwrap(),
            [
                "AdBlock still blocks protected host login.service.test",
                "AdBlock still blocks protected host store.test",
            ]
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn apple_ad_boundary_allows_only_reviewed_exact_ad_hosts() {
        let root = consolidation_fixture();
        let adblock = root.join("rulesets/AdBlock");
        fs::create_dir_all(&adblock).unwrap();
        let apple = super::RuleBoundary::from_rules(&std::collections::BTreeSet::from([
            "DOMAIN-SUFFIX,apple.com".into(),
            "DOMAIN-SUFFIX,icloud.com".into(),
        ]));
        let path = adblock.join("fixture.list");
        fs::write(
            &path,
            "DOMAIN,api-adservices.apple.com\nDOMAIN,iadsdk.apple.com\n",
        )
        .unwrap();
        let (boundary, overlaps) = super::read_adblock_boundary(&root, Some(&apple)).unwrap();
        assert_eq!(overlaps, 0);
        assert!(boundary.intersects("DOMAIN,api-adservices.apple.com"));
        fs::write(&path, "DOMAIN-SUFFIX,api-adservices.apple.com\nDOMAIN,metrics.icloud.com\nDOMAIN,account.apple.com\n").unwrap();
        assert_eq!(
            super::read_adblock_boundary(&root, Some(&apple)).unwrap().1,
            3
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn category_boundaries_remove_only_apple_owned_cdn_rules() {
        let root = std::env::temp_dir().join(format!(
            "script-hub-apple-cdn-boundary-{}",
            std::process::id()
        ));
        let rules = root.join("rulesets/RULE-SET");
        let adblock = root.join("rulesets/AdBlock");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&rules).unwrap();
        fs::create_dir_all(&adblock).unwrap();
        fs::write(rules.join("Direct.list"), "DOMAIN,direct.example\n").unwrap();
        fs::write(rules.join("GlobalProxy.list"), "DOMAIN,proxy.example\n").unwrap();
        fs::write(
            rules.join("Apple.list"),
            "DOMAIN-SUFFIX,apple.com\nDOMAIN-SUFFIX,itunes.apple.com\nDOMAIN-SUFFIX,mzstatic.com\n",
        )
        .unwrap();
        let cdn = rules.join("CDN.list");
        fs::write(
            &cdn,
            "DOMAIN,hls-svod.itunes.apple.com\nDOMAIN,music.apple.com\nDOMAIN-SUFFIX,akamaized.net\nDOMAIN,cdn.fastly.net\n",
        )
        .unwrap();

        assert_eq!(
            validate_category_boundaries(&root).unwrap(),
            vec!["CDN contains 2 Apple-owned rule(s); Apple service routing belongs to Apple.list"]
        );
        assert_eq!(enforce_category_boundaries(&root).unwrap(), (0, 0, 0, 0));
        assert!(validate_category_boundaries(&root).unwrap().is_empty());
        let cdn = fs::read_to_string(cdn).unwrap();
        assert!(!cdn.contains("hls-svod.itunes.apple.com"));
        assert!(!cdn.contains("music.apple.com"));
        assert!(cdn.contains("DOMAIN-SUFFIX,akamaized.net"));
        assert!(cdn.contains("DOMAIN,cdn.fastly.net"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn category_boundaries_move_only_apple_covered_networks_to_apple_ip() {
        let root = std::env::temp_dir().join(format!(
            "script-hub-apple-ip-boundary-{}",
            std::process::id()
        ));
        let rules = root.join("rulesets/RULE-SET");
        let adblock = root.join("rulesets/AdBlock");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&rules).unwrap();
        fs::create_dir_all(&adblock).unwrap();
        fs::write(rules.join("Direct.list"), "DOMAIN,direct.example\n").unwrap();
        fs::write(rules.join("GlobalProxy.list"), "DOMAIN,proxy.example\n").unwrap();
        fs::write(rules.join("Apple.list"), "DOMAIN-SUFFIX,apple.com\n").unwrap();
        fs::write(
            rules.join("Apple_ip.list"),
            "IP-CIDR,17.0.0.0/8,NO-RESOLVE\n",
        )
        .unwrap();
        fs::write(
            rules.join("GlobalProxy_ip.list"),
            "IP-CIDR,17.252.156.0/23,NO-RESOLVE\nIP-CIDR,17.0.0.0/7,NO-RESOLVE\nIP-CIDR6,2001:db8::/32,NO-RESOLVE\n",
        )
        .unwrap();
        fs::write(
            rules.join("CDN_ip.list"),
            "IP-CIDR,17.252.156.0/23,NO-RESOLVE\nIP-CIDR6,2606:4700::/32,NO-RESOLVE\n",
        )
        .unwrap();
        let apple_news = "DOMAIN,gspe1-ssl.ls.apple.com\nDOMAIN,news-client-search.apple.com\n";
        fs::write(rules.join("AppleNews.list"), apple_news).unwrap();

        assert_eq!(
            validate_category_boundaries(&root).unwrap(),
            vec![
                "GlobalProxy_ip contains 1 Apple-owned IP rule(s); Apple routing belongs to Apple_ip",
                "CDN_ip contains 1 Apple-owned IP rule(s); Apple service routing belongs to Apple_ip",
            ]
        );
        assert_eq!(enforce_category_boundaries(&root).unwrap(), (0, 0, 0, 0));
        assert!(validate_category_boundaries(&root).unwrap().is_empty());

        let proxy_ip = fs::read_to_string(rules.join("GlobalProxy_ip.list")).unwrap();
        assert!(!proxy_ip.contains("17.252.156.0/23"));
        assert!(proxy_ip.contains("17.0.0.0/7"));
        assert!(proxy_ip.contains("2001:db8::/32"));
        let cdn_ip = fs::read_to_string(rules.join("CDN_ip.list")).unwrap();
        assert!(!cdn_ip.contains("17.252.156.0/23"));
        assert!(cdn_ip.contains("2606:4700::/32"));
        assert_eq!(
            fs::read_to_string(rules.join("AppleNews.list")).unwrap(),
            apple_news
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn apple_ownership_is_enforced_across_categories_without_broad_parent_removal() {
        let root = std::env::temp_dir().join(format!(
            "script-hub-apple-all-category-boundary-{}",
            std::process::id()
        ));
        let rules = root.join("rulesets/RULE-SET");
        let adblock = root.join("rulesets/AdBlock");
        let custom = root.join("rulesets/Sources/custom");
        let apple_mapping = root.join("rulesets/Sources/dns/mapping");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&rules).unwrap();
        fs::create_dir_all(&adblock).unwrap();
        fs::create_dir_all(&custom).unwrap();
        fs::create_dir_all(&apple_mapping).unwrap();

        fs::write(rules.join("Direct.list"), "DOMAIN,direct.example\n").unwrap();
        fs::write(rules.join("GlobalProxy.list"), "DOMAIN,proxy.example\n").unwrap();
        fs::write(
            rules.join("Apple.list"),
            "DOMAIN-SUFFIX,apple.com\nDOMAIN,store.apple.com.edgekey.net\nDOMAIN,ocsp-lb.apple.com.akadns.net\nDOMAIN,icloud-cdn.icloud.com.akadns.net\n",
        )
        .unwrap();
        fs::write(
            custom.join("Apple_manual.list"),
            "DOMAIN,manual-alias.apple.test\n",
        )
        .unwrap();
        fs::write(
            rules.join("Google.list"),
            "DOMAIN,store.apple.com.edgekey.net\nDOMAIN-SUFFIX,akadns.net\n",
        )
        .unwrap();
        fs::write(
            rules.join("Microsoft.list"),
            "DOMAIN,ocsp-lb.apple.com.akadns.net\nDOMAIN-SUFFIX,edgesuite.net\n",
        )
        .unwrap();
        fs::write(
            rules.join("StreamUS.list"),
            "DOMAIN-SUFFIX,itunes.apple.com\nDOMAIN-SUFFIX,amazonaws.com\n",
        )
        .unwrap();
        fs::write(
            apple_mapping.join("DNS_Global_Apple.list"),
            "DOMAIN,login.apple.com.edgesuite.net\nDOMAIN-SUFFIX,edgesuite.net\nDOMAIN-SUFFIX,akadns.net\n",
        )
        .unwrap();
        fs::write(
            rules.join("SocialMedia.list"),
            "DOMAIN,login.apple.com.edgesuite.net\nDOMAIN-SUFFIX,edgesuite.net\nDOMAIN-SUFFIX,akadns.net\n",
        )
        .unwrap();
        fs::write(
            rules.join("Gaming.list"),
            "DOMAIN,icloud-cdn.icloud.com.akadns.net\nDOMAIN-SUFFIX,game-cdn.example\n",
        )
        .unwrap();
        let apple_news = "DOMAIN,gspe1-ssl.ls.apple.com\nDOMAIN,manual-alias.apple.test\n";
        fs::write(rules.join("AppleNews.list"), apple_news).unwrap();
        fs::write(
            rules.join("AdBlock.list"),
            "DOMAIN,manual-alias.apple.test\n",
        )
        .unwrap();

        assert_eq!(
            validate_category_boundaries(&root).unwrap(),
            vec![
                "Apple.list is missing 2 curated Apple service domain(s)",
                "Gaming contains 1 Apple-owned rule(s); Apple routing belongs to Apple.list",
                "Google contains 1 Apple-owned rule(s); Apple routing belongs to Apple.list",
                "Microsoft contains 1 Apple-owned rule(s); Apple routing belongs to Apple.list",
                "SocialMedia contains 1 Apple-owned rule(s); Apple routing belongs to Apple.list",
                "StreamUS contains 1 Apple-owned rule(s); Apple routing belongs to Apple.list",
            ]
        );
        assert_eq!(enforce_category_boundaries(&root).unwrap(), (0, 0, 0, 0));
        assert!(validate_category_boundaries(&root).unwrap().is_empty());
        let apple = fs::read_to_string(rules.join("Apple.list")).unwrap();
        assert!(apple.contains("DOMAIN,manual-alias.apple.test"));
        assert!(apple.contains("DOMAIN,login.apple.com.edgesuite.net"));

        for (name, alias, preserved_parent) in [
            (
                "Gaming",
                "icloud-cdn.icloud.com.akadns.net",
                "game-cdn.example",
            ),
            ("Google", "store.apple.com.edgekey.net", "akadns.net"),
            ("Microsoft", "ocsp-lb.apple.com.akadns.net", "edgesuite.net"),
            (
                "SocialMedia",
                "login.apple.com.edgesuite.net",
                "edgesuite.net",
            ),
            ("StreamUS", "itunes.apple.com", "amazonaws.com"),
        ] {
            let content = fs::read_to_string(rules.join(format!("{name}.list"))).unwrap();
            assert!(!content.contains(alias), "{name} retained {alias}");
            assert!(
                content.contains(preserved_parent),
                "{name} lost {preserved_parent}"
            );
            let entries: Vec<_> = content
                .lines()
                .filter(|line| !line.starts_with('#'))
                .collect();
            let sorted: std::collections::BTreeSet<_> = entries.iter().copied().collect();
            assert_eq!(entries, sorted.into_iter().collect::<Vec<_>>());
        }
        assert_eq!(
            fs::read_to_string(rules.join("AppleNews.list")).unwrap(),
            apple_news
        );
        assert!(
            fs::read_to_string(rules.join("AdBlock.list"))
                .unwrap()
                .contains("manual-alias.apple.test")
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn apple_refresh_publishes_exact_aliases_from_maintained_mapping() {
        let root = std::env::temp_dir().join(format!(
            "script-hub-apple-alias-refresh-{}",
            std::process::id()
        ));
        let mapping = root.join("rulesets/Sources/dns/mapping");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&mapping).unwrap();
        fs::write(
            mapping.join("DNS_Global_Apple.list"),
            "DOMAIN,ocsp-lb.apple.com.akadns.net\nDOMAIN-SUFFIX,akadns.net\n",
        )
        .unwrap();

        process_manifest(
            &root,
            &Manifest {
                name: "Apple".to_string(),
                local_paths: Vec::new(),
                remote_urls: Vec::new(),
            },
            &HashMap::new(),
        )
        .unwrap();

        let apple = fs::read_to_string(root.join("rulesets/RULE-SET/Apple.list")).unwrap();
        assert!(apple.contains("DOMAIN,ocsp-lb.apple.com.akadns.net"));
        assert!(!apple.contains("DOMAIN-SUFFIX,akadns.net"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn manifest_comments_are_not_treated_as_local_paths() {
        let root = std::env::temp_dir().join(format!(
            "script-hub-general-manifest-{}",
            std::process::id()
        ));
        let links = root.join("rulesets/Sources/Links");
        fs::create_dir_all(&links).unwrap();
        fs::write(
            links.join("Direct_sources.list"),
            "# description\n../local.list\nhttps://example.test/direct.list\n",
        )
        .unwrap();

        let manifests = discover_manifests(&root).unwrap();
        assert_eq!(manifests.len(), 1);
        assert_eq!(manifests[0].local_paths.len(), 1);
        assert_eq!(manifests[0].remote_urls.len(), 1);
        fs::remove_dir_all(root).unwrap();
    }
}
