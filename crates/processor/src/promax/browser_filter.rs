use std::collections::{BTreeMap, HashSet};

const EASYLIST_SERVERS: &str =
    "https://raw.githubusercontent.com/easylist/easylist/master/easylist/easylist_adservers.txt";
const FIRST_PARTY_TRACKERS: &str = "https://raw.githubusercontent.com/AdguardTeam/AdguardFilters/master/SpywareFilter/sections/tracking_servers_firstparty.txt";
const TIF_FULL: &str =
    "https://raw.githubusercontent.com/hagezi/dns-blocklists/main/adblock/tif.txt";
const AMAZON: &str =
    "https://raw.githubusercontent.com/hagezi/dns-blocklists/main/adblock/native.amazon.txt";
const HEYTAP: &str =
    "https://raw.githubusercontent.com/hagezi/dns-blocklists/main/adblock/native.oppo-realme.txt";
const BASE_FIRST: &str = "https://raw.githubusercontent.com/AdguardTeam/AdguardFilters/master/BaseFilter/sections/adservers_firstparty.txt";
const JAPAN: &str = "https://raw.githubusercontent.com/AdguardTeam/AdguardFilters/master/JapaneseFilter/sections/adservers.txt";
pub(super) const BASE_BUCKETS: &[&str] = &[
    "instaread-ads.s3.amazonaws.com",
    "ads-banner.s3.ap-south-1.amazonaws.com",
];
pub(super) const JAPAN_BUCKETS: &[&str] = &[
    "cdj-dap.s3-ap-northeast-1.amazonaws.com",
    "seedapp-creative.s3.amazonaws.com",
];
pub(super) const AMAZON_ADS: &[&str] = &[
    "aax-audio.amazon-adsystem.amazon.com",
    "aax-cpm.amazon-adsystem.amazon.com",
    "aax-dtb-cf.amazon-adsystem.amazon.com",
    "aax-dtb-legacy.amazon-adsystem.amazon.com",
    "aax-dtb-mobile-bids-geo.amazon-adsystem.amazon.com",
    "aax-dtb-mobile-events.amazon-adsystem.amazon.com",
    "aax-dtb-mobile-geo.amazon-adsystem.amazon.com",
    "aax-dtb-mobile.amazon-adsystem.amazon.com",
    "aax-dtb-web-bids-geo.amazon-adsystem.amazon.com",
    "aax-dtb-web-geo-aax.amazon-adsystem.amazon.com",
    "aax-dtb-web-geo.amazon-adsystem.amazon.com",
    "aax-dtb-web.amazon-adsystem.amazon.com",
    "aax-ott-sdk.amazon-adsystem.amazon.com",
    "aax-ott.amazon-adsystem.amazon.com",
    "aax-us-east-1-ott.amazon-adsystem.amazon.com",
    "aax-us-ott.amazon-adsystem.amazon.com",
    "aax-us.amazon-adsystem.amazon.com",
    "ads-setu-proxy-eu.amazon.com",
    "ads-setu-proxy-fe.amazon.com",
    "ads-setu-proxy.amazon.com",
    "vaes.amazon-adsystem.amazon.com",
];
const HEYTAP_ADS: &[&str] = &[
    "bdapi-ads-in.heytapmobile.com",
    "bdapi-ads-sg.heytapmobile.com",
    "ads-bdapi-my.heytapmobile.com",
    "ads-bdapi-ph.heytapmobile.com",
    "ads-bdapi-th.heytapmobile.com",
    "ads-bdapi-vn.heytapmobile.com",
];
pub(super) const EASYLIST_AD_HOSTS: &[&str] = &[
    "adtago.s3.amazonaws.com",
    "advice-ads.s3.amazonaws.com",
    "adx1js.s3.amazonaws.com",
    "mads-fe.amazon.com",
];
pub(super) const FIRST_PARTY_HOSTS: &[&str] = &[
    "analytics.zoomit.ir",
    "pixel.spotify.com",
    "pixels.spotify.com",
    "pixel.byspotify.com",
    "pixel-config.reddit.com",
];

const HEIDAI_SUPPLEMENT: &str =
    "https://raw.githubusercontent.com/217heidai/adblockfilters/main/rules/myblock.txt";
const HEIDAI_ADS: &[&str] = &[
    "adx-data.yfanads.com",
    "api.yfanads.com",
    "tracker.yfanads.com",
];
pub(super) const ADGUARD_MOBILE_ADSERVERS: &str = "https://raw.githubusercontent.com/AdguardTeam/AdguardFilters/master/MobileFilter/sections/adservers.txt";
const REVIEWED_MOBILE_ADSERVERS: &[&str] = &[
    "ad-creatives-public.commondatastorage.googleapis.com",
    "adhub.porcino-kinoko.workers.dev",
    "admarvel.s3.amazonaws.com",
    "adpublisher.s3.amazonaws.com",
    "ads-bidder-api.twitter.com",
    "adstrategy.biz.weibo.com",
    "appgiftwall.oss-us-west-1.aliyuncs.com",
    "appnext-a.akamaihd.net",
    "goshare-fleet-ads.s3.ap-southeast-1.amazonaws.com",
    "inmobisdk-a.akamaihd.net",
    "mads.amazon.com",
    "nativead.s3.amazonaws.com",
    "p16-ad.byteoversea.com",
    "p3-ad-sign.byteimg.com",
    "supersonicads-a.akamaihd.net",
    "tapdaq-adverts.global.ssl.fastly.net",
    "v16-ad.byteoversea.com",
    "yc-ads.s3.amazonaws.com",
];
pub(super) const AWAVENUE_ADS_ONLY: &str = "https://raw.githubusercontent.com/TG-Twilight/AWAvenue-Ads-Rule/main/Filters/AWAvenue-Ads-Rule-Adguard-Only.Ads.txt";
pub(super) const ADGUARD_TRACKING_SERVERS: &str = "https://raw.githubusercontent.com/AdguardTeam/AdguardFilters/master/SpywareFilter/sections/tracking_servers.txt";
const REVIEWED_ADGUARD_TRACKERS: &[&str] = &[
    "analytics.authoritymedia.com",
    "analytics.m7g.twitch.tv",
    "analytics.pgncs.notion.so",
    "log.mediacategory.com",
    "pixel.nudgify.com",
    "track.fusionmedia.io",
    "trackszn.median.eu",
];

const BRAVE_FIRST_PARTY: &str =
    "https://raw.githubusercontent.com/brave/adblock-lists/master/brave-lists/brave-firstparty.txt";
const BRAVE_REVIEWED_AD_HOSTS: &[&str] = &[
    "adserver.cgchannel.com",
    "ads.coingecko.com",
    "dmads.dailymotion.com",
    "edge.ads.twitch.tv",
];
const BRAVE_IOS: &str = "https://raw.githubusercontent.com/brave/adblock-lists/master/brave-lists/brave-ios-specific.txt";
// Selected from the maintainer's Adservers section, not its player or compatibility rules.
const BRAVE_IOS_AD_HOSTS: &[&str] = &[
    "akuigesf.com",
    "arcasticnotarycontrived.com",
    "carpfreshtying.com",
    "corylussunroof.com",
    "dingytiredfollowing.com",
    "donnishsubgrin.com",
    "easierroamaccommodation.com",
    "eugegisler.com",
    "glossydollyknock.com",
    "gnomicmaness.com",
    "grisselegoist.com",
    "gurgehumours.com",
    "indiesalong.com",
    "kcaactpkyp.com",
    "mufaommef.com",
    "nohcutlips.com",
    "noticedbibi.com",
    "nudistsscalma.com",
    "piroquealcmene.com",
    "ppqqmnssuxzd.com",
    "prinksdammit.com",
    "rausteehih.net",
    "searswalers.com",
    "sljtqfcyi.com",
    "sonraifishnet.website",
    "splintmuses.com",
    "staumersleep.com",
    "subdebclavi.com",
    "tabletsregrind.com",
    "tapewherever.com",
    "tzhrmcnidxqwrb.com",
    "ykqcsawnlnvsgo.com",
    "yuntodifrz.com",
    "zaxtapoa.com",
    "ztulcrynw.online",
    "zygomalingers.com",
];
pub(super) const PHISHING_DATABASE: &str =
    "https://phish.co.za/latest/phishing-domains-ACTIVE.adblock";
const UBO_PRIVACY: &str = "https://ublockorigin.github.io/uAssetsCDN/filters/privacy.min.txt";
const UBO_BADWARE: &str = "https://ublockorigin.github.io/uAssetsCDN/filters/badware.min.txt";
const UBO_REVIEWED_TRACKERS: &[&str] = &[
    "analytics-service.api.linkme.global",
    "analytics.dawg.network",
    "analytics.fmovies4u.com",
    "analytics.freezehost.pro",
    "analytics.fsicomics.com",
    "analytics.fullstak.pl",
    "analytics.meaww.com",
    "analytics.strapi.io",
    "analytics.tiendaenoferta.com",
    "metrics.surinenglish.com",
    "stats.index.hr",
    "stats.pronouns.page",
    "stats.webgames.io",
    "track.vtcnews.vn",
    "umami.webtor.io",
];
const ADGUARD_BASE_ADSERVERS: &str = "https://raw.githubusercontent.com/AdguardTeam/AdguardFilters/master/BaseFilter/sections/adservers.txt";
const ADGUARD_BASE_REVIEWED_AD_HOSTS: &[&str] = &["api-ao.adison.co"];
const ONE_HOSTS_LITE: &str =
    "https://raw.githubusercontent.com/badmojr/1Hosts/master/Lite/adblock.txt";
const ONE_HOSTS_REVIEWED_AD_HOSTS: &[&str] = &[
    "ads.publick.apa.net",
    "ads.rtvslo.si",
    "ads.xda-developers.com",
    "adserver.fa-mag.com",
    "adserver.gadu-gadu.pl",
    "adx.panet.co.il",
];
const GREEK_FILTER: &str =
    "https://raw.githubusercontent.com/kargig/greek-adblockplus-filter/master/void-gr-filters.txt";
const GREEK_REVIEWED_AD_HOSTS: &[&str] = &[
    "ad.gr.doubleclick.net",
    "ad2.linkwise.gr",
    "adman.kathimerini.gr",
    "adman.otenet.gr",
    "ads.24media.gr",
    "ads.naftemporiki.gr",
    "adserver.linkwise.gr",
    "banners.dol.gr",
    "gazzetta.adman.gr",
    "obj.adman.gr",
    "phaistos-ssp.adman.gr",
    "serve.ads.gr",
    "static.adman.gr",
];

fn host(text: &str) -> Option<String> {
    let canonical = text.to_ascii_lowercase();
    (canonical.len() <= 253
        && canonical.parse::<std::net::IpAddr>().is_err()
        && canonical.contains('.')
        && canonical.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        }))
    .then_some(canonical)
}

// Extra high-value targets without a Hub keyword rule. The rest come from
// the active policy, so a new keyword doesn't need a matching code change.
fn brand(word: &str, keywords: &HashSet<String>) -> bool {
    matches!(
        word,
        "coinbase"
            | "docusign"
            | "ledger"
            | "metamask"
            | "microsoft"
            | "paypal"
            | "binance"
            | "icloud"
            | "steamcommunity"
    ) || word.len() >= 4 && keywords.contains(word)
}

const LURES: &[&str] = &[
    "account",
    "auth",
    "connect",
    "login",
    "secure",
    "signin",
    "support",
    "update",
    "verify",
    "verification",
    "gift",
    "nitro",
    "walletcodes",
    "verifyhelp",
];

fn impersonation_apex(name: &str, keywords: &HashSet<String>) -> bool {
    let Some((label, suffix)) = name.split_once('.') else {
        return false;
    };
    if suffix.contains('.') {
        return false;
    }
    if !label.contains('-') {
        let compact = label.strip_prefix("free").unwrap_or(label);
        return LURES.iter().any(|lure| {
            compact
                .strip_prefix(lure)
                .is_some_and(|s| brand(s, keywords))
                || compact
                    .strip_suffix(lure)
                    .is_some_and(|s| brand(s, keywords))
        });
    }
    let mut words = label.split('-');
    words.clone().any(|w| brand(w, keywords))
        && words.any(|w| {
            LURES.contains(&w)
                || w.strip_prefix("auth")
                    .or_else(|| w.strip_suffix("auth"))
                    .is_some_and(|part| {
                        matches!(
                            part,
                            "api"
                                | "cdn"
                                | "node"
                                | "push"
                                | "chat"
                                | "cloud"
                                | "core"
                                | "data"
                                | "edge"
                                | "host"
                                | "link"
                                | "mail"
                                | "net"
                                | "sync"
                                | "sys"
                        )
                    })
        })
}

pub(super) const SCAM_HOSTS: &str =
    "https://raw.githubusercontent.com/durablenapkin/scamblocklist/master/hosts.txt";

// Validate before admission: a partial or repurposed hosts file must not
// silently withdraw protections or introduce arbitrary rule syntax.
pub(super) fn scam_hosts(text: &str) -> Result<Vec<(usize, String)>, String> {
    let mut lines = text.lines().enumerate();
    if lines.next().map(|(_, line)| line) != Some("# Scam Blocklist by DurableNapkin") {
        return Err("unexpected feed title".into());
    }
    let Some(count) = lines
        .next()
        .and_then(|(_, l)| l.strip_prefix("# Domains: "))
        .and_then(|n| n.parse::<usize>().ok())
        .filter(|n| *n > 0)
    else {
        return Err("missing or invalid domain count".into());
    };
    let mut license = false;
    let mut seen = HashSet::new();
    let mut rules = Vec::new();
    for (index, line) in lines {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            license |= line == "# License: MIT (https://mit-license.org/)";
            continue;
        }
        let number = index + 1;
        // Validate and emit the same DNS identity, including Unicode aliases.
        let name = line
            .strip_prefix("0.0.0.0 ")
            .and_then(|raw| idna::domain_to_ascii_strict(raw).ok())
            .and_then(|ascii| host(&ascii))
            .ok_or_else(|| format!("invalid host at line {number}"))?;
        if !seen.insert(name.clone()) {
            return Err(format!("duplicate normalized host at line {number}"));
        }
        rules.push((number, format!("DOMAIN,{name}")));
    }
    if !license {
        return Err("missing MIT notice".into());
    }
    if rules.len() != count {
        return Err(format!("expected {count} hosts, got {}", rules.len()));
    }
    Ok(rules)
}

// Return only the parent zone whose blanket protection may be ignored.
// Infrastructure names and broader or deeper rules are not tenant evidence.
pub(super) fn tenant_zone(source: &str, name: &str) -> Option<&'static str> {
    if source != SCAM_HOSTS {
        return None;
    }
    let labels: Vec<_> = name.split('.').collect();
    if let [id, "execute-api", region, "amazonaws", "com"] = labels.as_slice() {
        return (id.len() == 10
            && id.bytes().all(|b| b.is_ascii_alphanumeric())
            && region.contains('-')
            && region.ends_with(|c: char| c.is_ascii_digit()))
        .then_some("amazonaws.com");
    }
    let (tenant, zone) = match labels.as_slice() {
        [worker, user, "workers", "dev"] if !user.is_empty() => (*worker, "workers.dev"),
        ["www" | "store", worker, _, "workers", "dev"] => (*worker, "workers.dev"),
        [tenant, a, b] | ["www" | "store", tenant, a, b] => (
            *tenant,
            match (*a, *b) {
                ("pages", "dev") => "pages.dev",
                ("vercel", "app") => "vercel.app",
                ("github", "io") => "github.io",
                ("notion", "site") => "notion.site",
                _ => return None,
            },
        ),
        _ => return None,
    };
    (tenant.len() >= 3
        && !matches!(
            tenant,
            "api" | "admin" | "cdn" | "login" | "status" | "docs" | "support"
        )
        && (zone == "workers.dev" || !matches!(tenant, "store" | "www")))
    .then_some(zone)
}

pub(super) fn confirmed_impersonation(
    source: &str,
    name: &str,
    keywords: &HashSet<String>,
) -> bool {
    match source {
        PHISHING_DATABASE | TIF_FULL => {
            impersonation_apex(name, keywords)
                && psl::suffix(name.as_bytes()).is_some_and(|s| s.typ() == Some(psl::Type::Icann))
                && psl::domain_str(name) == Some(name)
        }
        SCAM_HOSTS => {
            let base = name
                .strip_prefix("www.")
                .or_else(|| name.strip_prefix("store."))
                .unwrap_or(name);
            !brand(base.split('.').next().unwrap_or_default(), keywords)
                && psl::domain_str(base) == Some(base)
                && psl::suffix(base.as_bytes()).is_some_and(|s| s.typ() == Some(psl::Type::Icann))
        }
        _ => false,
    }
}

pub(super) const PHONE_A: &str = "https://bufanche.com/downloads/privacy-blocklist/domains-A.txt";

// Only exact hosts. Apple aliases and shared parent domains stay out of this feed.
fn phone_telemetry(text: &str) -> Result<Vec<(usize, String)>, String> {
    // A mixed list or a B-tier heading can mention A without being the A feed.
    const TITLE: &str = "# 不翻车 bufanche.com 手机隐私上传屏蔽清单 ";
    let count = text
        .lines()
        .next()
        .and_then(|header| header.strip_prefix(TITLE))
        .and_then(|rest| rest.split_once('，'))
        .filter(|(tier, _)| matches!(*tier, "A 级" | "A 级（纯统计/遥测）"))
        .and_then(|(_, rest)| rest.split_once(" 条"))
        .filter(|(_, tail)| tail.is_empty() || (tail.starts_with('，') && !tail.contains('级')))
        .and_then(|(digits, _)| digits.trim().parse::<usize>().ok())
        .ok_or("missing A-tier domain count")?;
    let mut seen = HashSet::new();
    let mut rules = Vec::new();
    for (index, line) in text.lines().enumerate().skip(1) {
        let line = line.trim();
        if line.starts_with(TITLE) {
            return Err("multiple phone telemetry feeds".into());
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let name = host(line).ok_or("invalid phone telemetry host")?;
        if !seen.insert(name.clone()) {
            return Err("duplicate phone telemetry host".into());
        }
        if psl::domain_str(&name).is_some_and(|root| root != name)
            && !crate::dns_name::ancestors(&name).any(|suffix| {
                matches!(
                    suffix,
                    "apple-dns.cn"
                        | "apple-dns.net"
                        | "apple.com.cn"
                        | "apple.com"
                        | "icloud.com"
                        | "icloud.com.cn"
                        | "aaplimg.com"
                        | "cdn-apple.com"
                        | "mzstatic.com"
                        | "shazam.com"
                        | "cstat.apple.com.edgesuite.net"
                )
            })
        {
            rules.push((index + 1, format!("DOMAIN,{name}")));
        }
    }
    if seen.len() != count || rules.is_empty() {
        return Err("incomplete or unrecognized phone telemetry feed".into());
    }
    Ok(rules)
}

pub(super) fn skip_covered_hosts(source: &str) -> bool {
    matches!(source, PHONE_A | AMAZON | HEYTAP | BASE_FIRST | JAPAN)
}

pub(super) fn category(source: &str) -> Option<&'static str> {
    match source {
        BRAVE_FIRST_PARTY
        | EASYLIST_SERVERS
        | BRAVE_IOS
        | GREEK_FILTER
        | HEIDAI_SUPPLEMENT
        | ADGUARD_MOBILE_ADSERVERS
        | ADGUARD_BASE_ADSERVERS
        | ONE_HOSTS_LITE
        | AMAZON
        | BASE_FIRST
        | JAPAN
        | HEYTAP
        | AWAVENUE_ADS_ONLY => Some("Advertising"),
        PHONE_A | UBO_PRIVACY | ADGUARD_TRACKING_SERVERS | FIRST_PARTY_TRACKERS => Some("Privacy"),
        UBO_BADWARE | PHISHING_DATABASE | TIF_FULL => Some("ThreatIntel"),
        _ => None,
    }
}

fn exception_host(rule: &str) -> Result<Option<(String, bool)>, &'static str> {
    let (target, options) = rule.split_once('$').unwrap_or((rule, ""));
    if !options.is_empty() {
        let options = options.split(',').collect::<Vec<_>>();
        let modifier = |option: &str| option == "removeparam" || option.starts_with("removeparam=");
        if options.iter().any(|option| modifier(option))
            && options.iter().all(|option| {
                modifier(option)
                    || matches!(*option, "doc" | "document")
                    || option.starts_with("to=")
                    || option.starts_with("from=")
                    || option.starts_with("domain=")
            })
            || options
                .iter()
                .any(|option| matches!(*option, "elemhide" | "generichide" | "specifichide"))
                && options.iter().all(|option| {
                    matches!(*option, "elemhide" | "generichide" | "specifichide")
                        || option.starts_with("domain=")
                })
        {
            return Ok(None);
        }
    }
    let anchor = target
        .strip_prefix("||")
        .or_else(|| target.strip_prefix("|https://"))
        .or_else(|| target.strip_prefix("|http://"))
        .ok_or("network exception has no bounded request host")?;
    let boundary = anchor.find(['/', '^', '|', '?']);
    let authority = boundary.map_or(anchor, |index| &anchor[..index]);
    let (name, has_port) = if let Some((name, port)) = authority.split_once(':') {
        if !port.bytes().all(|byte| byte.is_ascii_digit()) || port.parse::<u16>().is_err() {
            return Err("network exception has an unsupported request port");
        }
        (name, true)
    } else {
        (authority, false)
    };
    // For wildcard exceptions preserve the fixed suffix. Candidates inside
    // that suffix must not become unconditional blocks.
    if let Some((_, pattern)) = name.rsplit_once('*') {
        return pattern
            .split_once('.')
            .and_then(|(_, suffix)| host(suffix))
            .map(|suffix| Some((suffix, true)))
            .ok_or("network exception has no bounded wildcard suffix");
    }
    host(name.strip_suffix('.').unwrap_or(name))
        .map(|name| Some((name, boundary.is_some() || has_port)))
        .ok_or("network exception has an unsupported request host")
}

pub(super) fn project(
    source: &str,
    text: &str,
    keywords: &HashSet<String>,
) -> Result<Vec<(usize, String)>, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let reviewed = match source {
        PHONE_A => return phone_telemetry(text),
        BASE_FIRST => Some(BASE_BUCKETS),
        JAPAN => Some(JAPAN_BUCKETS),
        AMAZON | HEYTAP => {
            let (title, hosts) = if source == AMAZON {
                ("Amazon Tracker", AMAZON_ADS)
            } else {
                ("OPPO & Realme Tracker", HEYTAP_ADS)
            };
            let expected = format!("! Title: HaGeZi's {title} - ");
            if !text
                .lines()
                .take(12)
                .any(|line| line.starts_with(&expected))
            {
                return Err("unexpected HaGeZi feed title".into());
            }
            super::feed::parse_tif(source, text)?;
            Some(hosts)
        }
        EASYLIST_SERVERS => Some(EASYLIST_AD_HOSTS),
        FIRST_PARTY_TRACKERS => Some(FIRST_PARTY_HOSTS),
        TIF_FULL => {
            // Validate the entire feed, but only project exact impersonation hosts.
            super::feed::parse_tif(source, text)?;
            None
        }
        BRAVE_FIRST_PARTY => Some(BRAVE_REVIEWED_AD_HOSTS),
        BRAVE_IOS => Some(BRAVE_IOS_AD_HOSTS),
        UBO_PRIVACY => Some(UBO_REVIEWED_TRACKERS),
        GREEK_FILTER => Some(GREEK_REVIEWED_AD_HOSTS),
        HEIDAI_SUPPLEMENT => Some(HEIDAI_ADS),
        ADGUARD_MOBILE_ADSERVERS => Some(REVIEWED_MOBILE_ADSERVERS),
        ADGUARD_BASE_ADSERVERS => Some(ADGUARD_BASE_REVIEWED_AD_HOSTS),
        ONE_HOSTS_LITE => Some(ONE_HOSTS_REVIEWED_AD_HOSTS),
        ADGUARD_TRACKING_SERVERS => Some(REVIEWED_ADGUARD_TRACKERS),
        UBO_BADWARE | AWAVENUE_ADS_ONLY | PHISHING_DATABASE => None,
        _ => return Err("browser filter source is not reviewed".into()),
    };
    if source == PHISHING_DATABASE
        && !text.lines().take(12).any(|line| line == "! License: MIT (https://github.com/Phishing-Database/Phishing.Database/raw/master/LICENSE)")
    {
        return Err("active phishing feed missing its reviewed MIT license header".into());
    }
    let mut blocks = BTreeMap::new();
    let mut exceptions = HashSet::new();
    let mut prefixes = HashSet::new();
    let mut conditions = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        let error = |reason| format!("browser filter line {}: {reason}", index + 1);
        if let Some(directive) = line.strip_prefix("!#") {
            // CNAME sections have their own source policy. This projection uses only
            // the reviewed hosts present in the source file itself.
            let separate_cname_source = directive
                .strip_prefix("include https://adguardteam.github.io/cname-trackers/data/")
                .and_then(|path| path.split_once('/'))
                .is_some_and(|(kind, file)| {
                    matches!(
                        (source, kind),
                        (
                            ADGUARD_TRACKING_SERVERS,
                            "trackers" | "mail_trackers" | "microsites"
                        ) | (ADGUARD_BASE_ADSERVERS, "ads" | "clickthroughs")
                    ) && file.ends_with(".txt")
                        && file
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.()".contains(&byte))
                });
            match directive.split_ascii_whitespace().next() {
                Some("include") if separate_cname_source => {}
                Some("if") => conditions.push(false),
                Some("else") if conditions.last() == Some(&false) => {
                    if let Some(branch) = conditions.last_mut() {
                        *branch = true;
                    }
                }
                Some("endif") if conditions.pop().is_some() => {}
                _ => return Err(error("unsupported or unmatched preprocessor directive")),
            }
        } else if let Some(rule) = line.strip_prefix("@@") {
            // Brave's Adobe script exceptions can match a hostname prefix, not just adobedtm.com.
            if source == BRAVE_IOS && rule.starts_with("||adobedtm.com*") {
                prefixes.insert("adobedtm.com".into());
                continue;
            }
            if let Some((name, bounded)) = exception_host(rule).map_err(error)? {
                if bounded {
                    exceptions.insert(name);
                } else if reviewed.is_some() {
                    prefixes.insert(name);
                } else {
                    return Err(error(
                        "unbounded exception in a non-curated feed needs review",
                    ));
                }
            }
        } else if conditions.is_empty()
            && let Some(name) = line
                .strip_prefix("||")
                .and_then(|line| line.strip_suffix('^'))
                .filter(|s| source != TIF_FULL || s.bytes().filter(|&b| b == b'.').count() == 1)
                .and_then(host)
            && (!matches!(source, PHISHING_DATABASE | TIF_FULL)
                || confirmed_impersonation(source, &name, keywords))
            && psl::suffix(name.as_bytes()).is_some_and(|suffix| suffix.is_known())
            && psl::domain_str(&name).is_some()
            && reviewed.is_none_or(|names| names.contains(&name.as_str()))
        {
            blocks.entry(name).or_insert(index + 1);
        }
    }
    if !conditions.is_empty() {
        return Err("browser filter has an unclosed conditional".into());
    }
    // Keep the generic Badware projection conservative when a child is excepted.
    let exception_parents: HashSet<_> = exceptions
        .iter()
        .flat_map(|name| crate::dns_name::ancestors(name))
        .collect();
    Ok(blocks
        .into_iter()
        .filter(|(name, _)| {
            !crate::dns_name::ancestors(name).any(|suffix| exceptions.contains(suffix))
                && (reviewed.is_some() || !exception_parents.contains(name.as_str()))
                && !crate::dns_name::ancestors(name)
                    .any(|suffix| prefixes.iter().any(|prefix| suffix.starts_with(prefix)))
        })
        .map(|(name, line)| (line, format!("DOMAIN,{name}")))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn project(source: &str, body: &str) -> Result<Vec<(usize, String)>, String> {
        let keywords = ["discord", "steam", "whatsapp", "spotify", "github"].map(str::to_owned);
        super::project(source, body, &keywords.into())
    }

    #[test]
    #[ignore = "fetches the public A-tier phone list"]
    fn live_phone_feed() {
        use crate::promax::source::{DownloadConfig, Downloader};
        let text = Downloader::new(DownloadConfig::default())
            .get(PHONE_A)
            .unwrap();
        let rules = project(PHONE_A, &text).unwrap();
        println!(
            "phone: {} lines, {} exact candidates",
            text.lines().count(),
            rules.len()
        );
    }

    #[test]
    fn new_ad_buckets_and_phishing_are_not_parent_domain_blocks() {
        let body = "||seedapp-creative.s3.amazonaws.com^\n||s3.amazonaws.com^\n||instaread-ads.s3.amazonaws.com^\n";
        assert_eq!(
            project(JAPAN, body).unwrap(),
            [(1, "DOMAIN,seedapp-creative.s3.amazonaws.com".into())]
        );
        assert_eq!(
            project(BASE_FIRST, body).unwrap(),
            [(3, "DOMAIN,instaread-ads.s3.amazonaws.com".into())]
        );
        let keywords = HashSet::from(["github".to_owned()]);
        assert!(impersonation_apex("steamcommunity-verify.com", &keywords));
        for host in [
            "github.com",
            "login.github.com",
            "github-pages.org",
            "notgithub-login.com",
        ] {
            assert!(!impersonation_apex(host, &keywords));
        }
    }

    #[test]
    fn vendor_feeds_are_scoped_and_reject_swaps_or_truncation() {
        let feed = "[Adblock Plus]\n! Title: HaGeZi's Amazon Tracker - fixture\n! Version: 1\n! Last modified: today\n! Number of entries: 3\n||aax-us.amazon-adsystem.amazon.com^\n||www.amazon.com^\n||example.org^\n";
        assert_eq!(
            project(AMAZON, feed).unwrap(),
            [(6, "DOMAIN,aax-us.amazon-adsystem.amazon.com".into())]
        );
        assert!(project(HEYTAP, feed).is_err());
        assert!(project(AMAZON, &feed.replace("entries: 3", "entries: 4")).is_err());
    }

    #[test]
    fn phone_feed_is_exact_complete_and_tier_bound() {
        let body = "# 不翻车 bufanche.com 手机隐私上传屏蔽清单 A 级（纯统计/遥测），4 条，2026-11-26。\ndm.wo.com.cn\nzzhc.vnet.cn\nmetrics.icloud.com\nwo.com.cn\n";
        assert_eq!(
            project(PHONE_A, body).unwrap(),
            [
                (2, "DOMAIN,dm.wo.com.cn".into()),
                (3, "DOMAIN,zzhc.vnet.cn".into())
            ]
        );
        for invalid in [
            body.replace("4 条", "5 条"),
            body.replace(" A 级", " AB 级"),
            body.replace(" A 级（纯统计/遥测）", " B 级（包含 A 级）"),
            body.replace(" A 级", " A 级 + B 级"),
            body.replace("手机隐私上传屏蔽清单", "测试手册"),
            body.replace("4 条", "4 条，另含 B 级"),
            body.replace(
                "zzhc.vnet.cn",
                "# 不翻车 bufanche.com 手机隐私上传屏蔽清单 B 级，3 条\nzzhc.vnet.cn",
            ),
            body.replace("metrics.icloud.com", "dm.wo.com.cn"),
        ] {
            assert!(project(PHONE_A, &invalid).is_err());
        }
    }

    #[test]
    fn tenant_boundaries_are_source_scoped_and_do_not_trust_infrastructure() {
        for name in [
            "new-site.github.io",
            "www.new-site.pages.dev",
            "store.fresh.vercel.app",
            "temporary.notion.site",
            "job.account.workers.dev",
            "12345abcde.execute-api.us-west-2.amazonaws.com",
        ] {
            assert!(tenant_zone(SCAM_HOSTS, name).is_some(), "{name}");
            assert!(tenant_zone(PHISHING_DATABASE, name).is_none(), "{name}");
            assert!(tenant_zone(TIF_FULL, name).is_none(), "{name}");
        }
        for name in [
            "github.io",
            "www.pages.dev",
            "admin.vercel.app",
            "api.notion.site",
            "account.workers.dev",
            "objects.s3.amazonaws.com",
            "execute-api.us-west-2.amazonaws.com",
            "bad.pages.dev.other.net",
            "deep.nested.fresh.pages.dev",
        ] {
            assert!(tenant_zone(SCAM_HOSTS, name).is_none(), "{name}");
        }
    }

    #[test]
    fn active_keyword_drives_the_projection_and_never_grants_a_suffix() {
        let data = "[Adblock Plus]\n! Version: fixture\n! Last modified: today\n! Number of entries: 3\n||newbrand-signin.xyz^\n||newbrand-login.pages.dev^\n||newbrand.com^";
        let keys = HashSet::from(["newbrand".to_owned()]);
        assert_eq!(
            super::project(TIF_FULL, data, &keys).unwrap(),
            [(5, "DOMAIN,newbrand-signin.xyz".to_owned())]
        );
        assert!(
            super::project(TIF_FULL, data, &HashSet::new())
                .unwrap()
                .is_empty()
        );
        let exception = format!("{data}\n@@||newbrand-signin.xyz^");
        assert!(super::project(TIF_FULL, &exception, &keys).is_err());
        let phishing = format!(
            "! License: MIT (https://github.com/Phishing-Database/Phishing.Database/raw/master/LICENSE)\n{exception}"
        );
        assert!(
            super::project(PHISHING_DATABASE, &phishing, &keys)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn detects_new_brand_lures_but_not_incidental_substrings() {
        let body = "[Adblock Plus]\n! Version: fixture\n! Last modified: today\n! Number of entries: 5\n||spotifylogin.net^\n||edgeauth-whatsapp.org^\n||author-whatsapp.com^\n||discord.com^\n||login.spotify.com^";
        assert_eq!(
            project(TIF_FULL, body).unwrap(),
            [
                (6, "DOMAIN,edgeauth-whatsapp.org".into()),
                (5, "DOMAIN,spotifylogin.net".into())
            ]
        );
    }

    #[test]
    fn brand_review_is_not_a_substring_rule() {
        let data = "[Adblock Plus]\n! Version: fixture\n! Last modified: today\n! Number of entries: 5\n||authapi-whatsapp.com^\n||steamverifyhelp.com^\n||author-whatsapp.com^\n||login.whatsapp.com^\n||authapi-whatsapp.com.example.org^";
        assert_eq!(
            project(TIF_FULL, data).unwrap(),
            [
                (5, "DOMAIN,authapi-whatsapp.com".into()),
                (6, "DOMAIN,steamverifyhelp.com".into()),
            ]
        );
    }

    #[test]
    fn supplement_requires_complete_feeds_and_restricts_shared_hosts() {
        let body = "[Adblock Plus]\n! Version: fixture\n! Last modified: today\n! Number of entries: 5\n||discordlogin.com^\n||freediscordnitro.com^\n||freesteamwalletcodes.com^\n||steamcommunity.com^\n||login.discord.com^";
        assert_eq!(
            project(TIF_FULL, body).unwrap(),
            [
                (5, "DOMAIN,discordlogin.com".into()),
                (6, "DOMAIN,freediscordnitro.com".into()),
                (7, "DOMAIN,freesteamwalletcodes.com".into()),
            ]
        );
        let data = "[Adblock Plus]\n! Version: fixture\n! Last modified: today\n! Number of entries: 2\n||ledger-login-fixture.com^\n||ordinary.org^";
        assert_eq!(
            project(TIF_FULL, data).unwrap(),
            [(5, "DOMAIN,ledger-login-fixture.com".into())]
        );
        assert!(project(TIF_FULL, data.replace("entries: 2", "entries: 3").as_str()).is_err());
        for (source, host) in [
            (EASYLIST_SERVERS, "adtago.s3.amazonaws.com"),
            (FIRST_PARTY_TRACKERS, "pixel.spotify.com"),
        ] {
            let text = format!("||{host}^\n||spotify.com^\n||s3.amazonaws.com^");
            assert_eq!(
                project(source, &text).unwrap(),
                [(1, format!("DOMAIN,{host}"))]
            );
            assert!(
                project(source, &format!("{text}\n@@||{host}^"))
                    .unwrap()
                    .is_empty()
            );
        }
    }

    #[test]
    fn phishing_requires_an_active_unconditional_apex_and_keeps_exceptions() {
        let header = "! License: MIT (https://github.com/Phishing-Database/Phishing.Database/raw/master/LICENSE)";
        let body = "||ledger-login-fixture.com^\n||paypal-auth-fixture.net^\n@@||paypal-auth-fixture.net/path\n\
                    ||secure-ledger.pages.dev^\n||login.paypal.com^\n||notpaypal-auth.net^\n\
                    ||ledger-fixture.com^\n||login-fixture.org^\n||192.0.2.1^\n\
                    ||ledger-login-conditional.com^$third-party\n||paypal-auth.net/path";
        assert_eq!(category(PHISHING_DATABASE), Some("ThreatIntel"));
        assert!(project(PHISHING_DATABASE, body).is_err());
        assert_eq!(
            project(PHISHING_DATABASE, &format!("{header}\n{body}")).unwrap(),
            [(2, "DOMAIN,ledger-login-fixture.com".into())]
        );
        assert!(
            project(PHISHING_DATABASE, &format!("{header}\n||unrelated.com^"))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn brave_ios_keeps_only_listed_exact_adservers() {
        assert!(BRAVE_IOS_AD_HOSTS.windows(2).all(|pair| pair[0] < pair[1]));
        let scoped = "||akuigesf.com^\n||cloudimagesb.com^\n||api.akuigesf.com^\n\
                      ||zygomalingers.com^\n@@||zygomalingers.com/keep";
        assert_eq!(
            project(BRAVE_IOS, scoped).unwrap(),
            [(1, "DOMAIN,akuigesf.com".into())]
        );
        let body = "||carpfreshtying.com^\n||glossydollyknock.com^\n@@||glossydollyknock.com/legit\n\
                    ||edge.carpfreshtying.com^\n||cloudfront.net^\n||api.example.com^\n\
                    ||donnishsubgrin.com^$third-party\n@@||adobedtm.com*/launch-$script";
        assert_eq!(category(BRAVE_IOS), Some("Advertising"));
        assert_eq!(
            project(BRAVE_IOS, body).unwrap(),
            [(1, "DOMAIN,carpfreshtying.com".into())]
        );
    }

    #[test]
    fn scoped_browser_rules_and_exceptions_never_become_network_blocks() {
        let text = "||AD.valid.com^\n||safe.com^\n@@||www.safe.com/image$domain=site.com\n\
                    ||ads.nested.com^\n@@||nested.com^\n||option.com^$third-party\n\
                    ||paths.com/path\n||wild*.com^\n||end.com^|\n||co.uk^\n||printer.local^\n||127.1^\n\
                    site.com##.advert\n!#if env_chromium\n||browser.com^\n!#else\n\
                    ||else.com^\n!#endif\n@@||archive.*/http$removeparam,doc,to=archive.test\n";
        assert_eq!(
            project(UBO_BADWARE, text).unwrap(),
            [(1, "DOMAIN,ad.valid.com".into())]
        );
    }

    #[test]
    fn supplemental_ads_keep_exceptions_scoped_to_their_feed() {
        assert_eq!(
            project(
                HEIDAI_SUPPLEMENT,
                "||api.yfanads.com^\n||ordinary.example.com^\n@@||r.*.awstrack.me^\n\
                 @@||lients2.googleusercontent.com/crx/blobs/Ad_*\n",
            )
            .unwrap(),
            [(1, "DOMAIN,api.yfanads.com".into())],
        );
        assert_eq!(
            project(
                AWAVENUE_ADS_ONLY,
                "||ad.example.com^\n||mail.awstrack.me^\n@@||r.*.awstrack.me^\n\
                 ||thirdparty.example.com^$third-party\n||wild*.example.com^\n",
            )
            .unwrap(),
            [(1, "DOMAIN,ad.example.com".into())],
        );
        assert_eq!(
            project(
                ADGUARD_MOBILE_ADSERVERS,
                "||mads.amazon.com^\n||iadsdk.apple.com^\n||another.example.com^",
            )
            .unwrap(),
            [(1, "DOMAIN,mads.amazon.com".into())],
        );
    }

    #[test]
    fn unsupported_exceptions_and_preprocessing_fail_closed() {
        for line in [
            "@@/script.js$domain=site.test",
            "@@||ad.test$script",
            "@@|https://login.example.test:p@ad.test/path",
            "!#include nested.txt",
            "!#if env_firefox",
            "!#endif",
        ] {
            assert!(project(UBO_BADWARE, &format!("||ad.test^\n{line}")).is_err());
        }
        assert!(project("https://example.test/unknown", "||ad.test^").is_err());
    }

    #[test]
    fn brave_mixed_source_can_only_supply_reviewed_exact_ads() {
        assert_eq!(
            project(
                BRAVE_FIRST_PARTY,
                "||edge.ads.twitch.tv^\n||login.example.com^\n"
            )
            .unwrap(),
            [(1, "DOMAIN,edge.ads.twitch.tv".into())]
        );
    }

    #[test]
    fn mixed_regional_and_privacy_feeds_do_not_block_unreviewed_sites() {
        assert_eq!(
            project(GREEK_FILTER, "||ads.24media.gr^\n||gr.partypoker.com^\n").unwrap(),
            [(1, "DOMAIN,ads.24media.gr".into())]
        );
        assert_eq!(
            project(
                UBO_PRIVACY,
                "||analytics.fsicomics.com^\n||copyhomework.com^\n"
            )
            .unwrap(),
            [(1, "DOMAIN,analytics.fsicomics.com".into())]
        );
    }

    #[test]
    fn unbounded_exceptions_veto_reviewed_names_at_label_boundaries() {
        let text = "||edge.ads.twitch.tv^\n@@||ads.twitch.t$script\n";
        assert!(project(BRAVE_FIRST_PARTY, text).unwrap().is_empty());
    }

    #[test]
    fn adguard_tracking_projects_reviewed_exact_hosts_without_service_traffic() {
        let text = "||analytics.authoritymedia.com^\n\
                    ||analytics.m7g.twitch.tv^\n@@||analytics.m7g.twitch.tv^\n\
                    ||analytics.pgncs.notion.so^$third-party\n\
                    ||api.twitch.tv^\n||www.notion.so^\n||doh.dns.apple.com^\n\
                    ||extra.analytics.authoritymedia.com^\n\
                    !#include https://adguardteam.github.io/cname-trackers/data/trackers/actioniq.txt\n";
        assert_eq!(category(ADGUARD_TRACKING_SERVERS), Some("Privacy"));
        assert_eq!(
            project(ADGUARD_TRACKING_SERVERS, text).unwrap(),
            [(1, "DOMAIN,analytics.authoritymedia.com".into())],
        );
        assert!(
            project(
                ADGUARD_TRACKING_SERVERS,
                "!#include https://unreviewed.example.com/tracking.txt\n"
            )
            .is_err()
        );
    }

    #[test]
    fn bom_cannot_hide_the_first_exception() {
        let text = "\u{feff}@@||ads.example.com^\n||ads.example.com^\n";
        assert!(project(UBO_BADWARE, text).unwrap().is_empty());
    }

    #[test]
    fn shared_public_suffixes_can_veto_blocks_but_cannot_be_blocked() {
        let text =
            "||cloudfront.net^\n||ads.cloudfront.net^\n@@||cloudfront.net^$domain=example.com\n";
        assert!(project(UBO_BADWARE, text).unwrap().is_empty());
    }

    #[test]
    fn supplements_keep_only_reviewed_exact_hosts() {
        let body = "||ads.rtvslo.si^\n||api-ao.adison.co^\n||videoads.hotstar.com^\n||rtvslo.si^\n||adison.co^";
        assert_eq!(
            project(ONE_HOSTS_LITE, body).unwrap(),
            vec![(1, "DOMAIN,ads.rtvslo.si".into())]
        );
        assert_eq!(
            project(ADGUARD_BASE_ADSERVERS, &format!("{body}\n!#include https://adguardteam.github.io/cname-trackers/data/ads/known.txt")).unwrap(),
            vec![(2, "DOMAIN,api-ao.adison.co".into())]
        );
        assert!(
            project(
                ADGUARD_BASE_ADSERVERS,
                "!#include https://example.com/unknown.txt"
            )
            .is_err()
        );
    }

    #[test]
    #[ignore = "downloads the complete public active phishing feed"]
    fn live_phishing_snapshot() {
        let body = crate::promax::source::Downloader::new(Default::default())
            .get(PHISHING_DATABASE)
            .unwrap();
        let rules = project(PHISHING_DATABASE, &body).unwrap();
        assert!(!rules.is_empty());
        println!("{} exact phishing candidates", rules.len());
    }

    #[test]
    #[ignore = "fetches current public browser filter sources"]
    fn live_reviewed_feeds_project_without_scope_errors() {
        use crate::promax::source::{DownloadConfig, Downloader};
        use std::time::Duration;

        let downloader = Downloader::new(DownloadConfig {
            attempts: 2,
            timeout: Duration::from_secs(25),
            batch_timeout: Duration::from_secs(55),
            concurrency: 1,
            max_bytes: 24 * 1024 * 1024,
            ..DownloadConfig::default()
        });
        for source in [
            BRAVE_FIRST_PARTY,
            BRAVE_IOS,
            PHISHING_DATABASE,
            EASYLIST_SERVERS,
            FIRST_PARTY_TRACKERS,
            AMAZON,
            HEYTAP,
            BASE_FIRST,
            JAPAN,
            TIF_FULL,
            UBO_PRIVACY,
            UBO_BADWARE,
            GREEK_FILTER,
            ADGUARD_TRACKING_SERVERS,
            ADGUARD_BASE_ADSERVERS,
            ONE_HOSTS_LITE,
        ] {
            let body = downloader.get(source).unwrap();
            let rules = project(source, &body).unwrap_or_else(|error| panic!("{source}: {error}"));
            assert!(!rules.is_empty(), "{source}");
            println!(
                "{source}: {} projected candidates before shared safety and deduplication",
                rules.len()
            );
        }
    }
}
