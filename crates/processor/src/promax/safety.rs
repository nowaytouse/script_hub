use crate::promax::rule::{RuleKind, SurgeRule};
use fancy_regex::{Assertion, Expr, Regex as FancyRegex};
use once_cell::sync::Lazy;
use regex::Regex;
use serde::Serialize;
use std::collections::HashSet;
use std::net::IpAddr;

pub(crate) const WHITELIST_PATH: &str = "rulesets/Sources/adblock_whitelist.list";

static MEDIA_MARKER: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?i)(png|jpe?g|gif|webp|avif|heic|mp4|m3u8|images?|media|videos?|avatars?|thumbnails?|thumb|[0-9]{2,4}x[0-9]{2,4})",
    )
    .unwrap()
});

static AD_INTENT: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?i)(^|[./_?&=\\-])(ads?|adx|adserver|adnet|adtech|adverts?|advertis(?:e|ing|ement)?|splash(?:_?ad)?|promotion|promote|commercial|launchad|feed_ad|rtb|sponsor)([./_?&=$\\-]|$)",
    )
    .unwrap()
});

static TELEMETRY_INTENT: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)(^|[./_?&=\\-])(extlogs?|logs?|logging|logservice|tracking|telemetry|track|mistat|sentry|analytics|metrics|stats|collect|collector|datacollection|events?|adashx|pangolin|bugly)([./_?&=$\\-]|$)").unwrap()
});

static MAINLAND_AD_INTENT: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)(^|[./_?&=\\-])(ads?|adx|adserver|adnet|adtech|adverts?|advertis(?:e|ing|ement)?|splash(?:_?ad)?|launchad|feed_ad|rtb|sponsor)([./_?&=$\\-]|$)").unwrap()
});

static CORE_SERVICE_PATH: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)(^|/)(auth|oauth|login|logout|updates?|playurl|thumbnails?|thumb)([/\\?$]|$)")
        .unwrap()
});

// Ownership, not TLD or GeoIP: only remove ad/telemetry exemptions inside these service families.
const MAINLAND_SERVICE_SUFFIXES: &[&str] = &[
    "amap.com",
    "amemv.com",
    "baidu.com",
    "biliapi.com",
    "biliapi.net",
    "bilibili.com",
    "bilivideo.com",
    "bytedance.com",
    "dianping.com",
    "douyin.com",
    "meituan.com",
    "meituan.net",
    "mi.com",
    "miui.com",
    "music.163.com",
    "qq.com",
    "snssdk.com",
    "toutiao.com",
    "umeng.com",
    "umengcloud.com",
    "weibo.cn",
    "weibo.com",
    "xiaohongshu.com",
    "xiaomi.com",
    "xiaomi.net",
    "zhihu.com",
    "zijieapi.com",
];

const USER_CONFIRMED_IP_DROP_SOURCE: &str = "rulesets/Sources/IP_Drop_Reviewed.list";

// Existing Tieba HTTPDNS policy plus explicitly user-confirmed targets; never infer additional IPs.
// https://raw.githubusercontent.com/app2smile/rules/master/rule/tieba-ad.list
pub(crate) const REVIEWED_IP_DROPS: &[(&str, &str)] = &[
    (
        "180.76.76.200",
        "https://raw.githubusercontent.com/app2smile/rules/master/rule/tieba-ad.list",
    ),
    ("101.36.166.17", USER_CONFIRMED_IP_DROP_SOURCE),
    ("101.36.166.18", USER_CONFIRMED_IP_DROP_SOURCE),
    ("101.36.166.19", USER_CONFIRMED_IP_DROP_SOURCE),
    ("47.106.88.76", USER_CONFIRMED_IP_DROP_SOURCE),
];

fn mainland_service_hostname(hostname: &str) -> bool {
    MAINLAND_SERVICE_SUFFIXES.iter().any(|suffix| {
        hostname == *suffix
            || hostname
                .strip_suffix(suffix)
                .is_some_and(|prefix| prefix.ends_with('.'))
    })
}

pub(crate) fn is_mainland_ad_or_telemetry_domain(rule: &SurgeRule) -> bool {
    matches!(rule.kind, RuleKind::Domain | RuleKind::DomainSuffix)
        && mainland_service_hostname(&rule.payload)
        && (MAINLAND_AD_INTENT.is_match(&rule.payload) || TELEMETRY_INTENT.is_match(&rule.payload))
}

// Desktop promoted-card billing redirect. Only an exact native rule may
// retain the HTTPS host. Scripts and functional rewrites get no exemption.
pub(super) const BILI_PC_PROMOTION: &str =
    r"^https://cm\.bilibili\.com/cm/api/fees/pc/sync/v2(?:[?]|$)";

fn mainland_functional_hostname(request: &str) -> Option<String> {
    let request_tree = Expr::parse_tree(request).ok()?;
    if matches!(request_tree.expr, Expr::Alt(_)) {
        return None;
    }
    let hostname = literal_request_hostname(request)?;
    if !mainland_service_hostname(&hostname) {
        return None;
    }
    let normalized = request.replace(r"\/", "/");
    let path = normalized.split_once("://")?.1.split_once('/')?.1;
    if CORE_SERVICE_PATH.is_match(&format!("/{path}")) {
        return None;
    }
    let full_path = format!("/{path}");
    let path_tree = Expr::parse_tree(&full_path).ok()?;
    let parts = match &path_tree.expr {
        Expr::Concat(parts) => parts.as_slice(),
        single => std::slice::from_ref(single),
    };
    let mut prefix = String::new();
    let mut terminal = false;
    for part in parts {
        match part {
            Expr::Literal { val, .. } => prefix.push_str(val),
            Expr::Assertion(Assertion::EndText) => {
                terminal = true;
                break;
            }
            _ => break,
        }
    }
    if !prefix.starts_with('/') || CORE_SERVICE_PATH.is_match(&prefix) {
        return None;
    }
    let query_boundary = if let Some(query) = prefix.find('?') {
        prefix.truncate(query);
        true
    } else {
        false
    };
    let literal_prefix = if terminal || query_boundary {
        prefix.as_str()
    } else {
        // AST literals exclude optional separators and comments; only a complete segment proves intent.
        &prefix[..=prefix.rfind('/')?]
    };
    // This reviewed endpoint is an exact source-pattern exception, not a general report-prefix exemption.
    let click_report = path == "x/report/click"
        || path == "x/report/click$"
        || path.starts_with(r"x/report/click\?") && query_boundary;
    // The reviewed source is narrowed to this complete endpoint and boundary.
    let meituan_wechat_ad = hostname == "rms.meituan.com"
        && path == r"api/v\d/rmsmina/c/queryWechatAdvertisement(?:\?|$)";
    (MAINLAND_AD_INTENT.is_match(&hostname)
        || TELEMETRY_INTENT.is_match(&hostname)
        || MAINLAND_AD_INTENT.is_match(literal_prefix)
        || TELEMETRY_INTENT.is_match(literal_prefix)
        || click_report
        || meituan_wechat_ad)
        .then_some(hostname)
}

static HOST_CANDIDATE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)(?:[a-z0-9*?_-]+\.)+[a-z0-9*?_-]+").unwrap());

/// Operational Apple hosts shared by AdBlock routing and MITM exclusions.
/// https://support.apple.com/101555
pub const APPLE_CRITICAL_EXACT: &[&str] = &[
    "account.apple.com",
    "albert.apple.com",
    "appldnld.apple.com",
    "appleid.cdn-apple.com",
    "apple-relay.apple.com",
    "captive.apple.com",
    "configuration.apple.com",
    "doh.dns.apple.com",
    "deviceenrollment.apple.com",
    "deviceservices-external.apple.com",
    "gdmf.apple.com",
    "identity.apple.com",
    "idmsa.apple.com",
    "iprofiles.apple.com",
    "gsa.apple.com",
    "gateway.icloud.com",
    "known-issues.apple.com",
    "mask.icloud.com",
    "mask-h2.icloud.com",
    "mask-api.icloud.com",
    "probe.icloud.com",
    "pong.icloud.com",
    "metrics.icloud.com",
    "weather-analytics-events.apple.com",
    "apple-native-relay.apple.com",
    "certs.apple.com",
    "crl.apple.com",
    "ocsp.apple.com",
    "ocsp2.apple.com",
    "ocsp.digicert.cn",
    "valid.apple.com",
    "mdmenrollment.apple.com",
    "mesu.apple.com",
    "oscdn.apple.com",
    "osrecovery.apple.com",
    "ppq.apple.com",
    "swcdn.apple.com",
    "swdist.apple.com",
    "swdownload.apple.com",
    "swscan.apple.com",
    "xp.apple.com",
    "audio-ssl.itunes.apple.com",
    "audio.itunes.apple.com",
    "aod-ssl.itunes.apple.com",
    "aod.itunes.apple.com",
];

pub const APPLE_CRITICAL_EXACT_ONLY: &[&str] = &[
    "cu-cn-north00001.gala.convection.cn",
    "cu-cn-north00002.gala.convection.cn",
];

/// Apple documents these domains as required for iCloud and related services.
pub const APPLE_CRITICAL_SUFFIXES: &[&str] = &[
    // IANA delegates .apple to Apple; it includes Safe Browsing proxy/token services.
    "apple",
    "apple-cloudkit.com",
    "apple-livephotoskit.com",
    "apzones.com",
    "appattest.apple.com",
    "apps.apple.com",
    "apps-marketplace.apple.com",
    "cdn-apple.com",
    "gc.apple.com",
    "icloud.com",
    "icloud.com.cn",
    "icloud.apple.com",
    "icloud-content.com",
    "iwork.apple.com",
    "apple-dns.net",
    "music.apple.com",
    "mzstatic.com",
    "push.apple.com",
];

/// Exact ad/analytics endpoints present in maintained upstream feeds already
/// ingested by this project. These override parent-whitelist intersections only
/// for DOMAIN rules matching a hostname byte-for-byte; suffix, keyword,
/// wildcard, regex, and functional rules remain protected.
/// Reviewed exact host → maintained upstream source evidence. The rule inputs
/// are kept in rulesets/Sources/Privacy_Reviewed.list with matching citations.
const REVIEWED_EXACT_PRIVACY_HOSTS: &[(&str, &str)] = &[
    (
        "s-cdn.anthropic.com",
        "https://tin.computer/blog/claude-s-cdn-anthropic-sift-tracker",
    ),
    (
        "static.ads-twitter.com",
        "https://adguardteam.github.io/HostlistsRegistry/assets/filter_2.txt",
    ),
    (
        "ads-api.twitter.com",
        "https://adguardteam.github.io/HostlistsRegistry/assets/filter_40.txt",
    ),
    (
        "events.redditmedia.com",
        "https://adguardteam.github.io/HostlistsRegistry/assets/filter_40.txt",
    ),
    (
        "analytics-sg.tiktok.com",
        "https://adguardteam.github.io/HostlistsRegistry/assets/filter_40.txt",
    ),
    (
        "ads.tiktok.com",
        "https://adguardteam.github.io/HostlistsRegistry/assets/filter_40.txt",
    ),
    (
        "api-adservices.apple.com",
        "https://adguardteam.github.io/HostlistsRegistry/assets/filter_53.txt",
    ),
    (
        "iadsdk.apple.com",
        "https://adguardteam.github.io/HostlistsRegistry/assets/filter_53.txt",
    ),
    (
        "alb.reddit.com",
        "https://adguardteam.github.io/HostlistsRegistry/assets/filter_40.txt",
    ),
    (
        "mads-eu.amazon.com",
        "https://raw.githubusercontent.com/hagezi/dns-blocklists/main/wildcard/native.amazon-onlydomains.txt",
    ),
    (
        "adstrategy.biz.weibo.com",
        "https://adguardteam.github.io/AdGuardSDNSFilter/Filters/filter.txt",
    ),
    (
        "admarvel.s3.amazonaws.com",
        super::browser_filter::ADGUARD_MOBILE_ADSERVERS,
    ),
    (
        "adpublisher.s3.amazonaws.com",
        super::browser_filter::ADGUARD_MOBILE_ADSERVERS,
    ),
    (
        "ads-bidder-api.twitter.com",
        super::browser_filter::ADGUARD_MOBILE_ADSERVERS,
    ),
    (
        "goshare-fleet-ads.s3.ap-southeast-1.amazonaws.com",
        super::browser_filter::ADGUARD_MOBILE_ADSERVERS,
    ),
    (
        "mads.amazon.com",
        super::browser_filter::ADGUARD_MOBILE_ADSERVERS,
    ),
    (
        "nativead.s3.amazonaws.com",
        super::browser_filter::ADGUARD_MOBILE_ADSERVERS,
    ),
    (
        "supersonicads-a.akamaihd.net",
        super::browser_filter::ADGUARD_MOBILE_ADSERVERS,
    ),
    (
        "ads-img-al.xhscdn.com",
        super::browser_filter::AWAVENUE_ADS_ONLY,
    ),
    (
        "ads-img-bak.xhscdn.com",
        super::browser_filter::AWAVENUE_ADS_ONLY,
    ),
    (
        "ads-img-qc.xhscdn.com",
        super::browser_filter::AWAVENUE_ADS_ONLY,
    ),
    (
        "analytics.m7g.twitch.tv",
        super::browser_filter::ADGUARD_TRACKING_SERVERS,
    ),
    (
        "analytics.pgncs.notion.so",
        super::browser_filter::ADGUARD_TRACKING_SERVERS,
    ),
];

/// Whether a parsed DNS rule is one of the specifically reviewed exact-host
/// privacy rules. Callers must still run the normal protected-service policy;
/// this identity check does not grant a general whitelist exemption.
pub(crate) fn is_reviewed_exact_privacy_domain(rule: &SurgeRule) -> bool {
    rule.kind == RuleKind::Domain
        && (rule.payload == "mon.zijieapi.com"
            || super::browser_filter::EASYLIST_AD_HOSTS.contains(&rule.payload.as_str())
            || super::browser_filter::AMAZON_ADS.contains(&rule.payload.as_str())
            || super::browser_filter::BASE_BUCKETS.contains(&rule.payload.as_str())
            || super::browser_filter::JAPAN_BUCKETS.contains(&rule.payload.as_str())
            || super::browser_filter::FIRST_PARTY_HOSTS.contains(&rule.payload.as_str())
            || REVIEWED_EXACT_PRIVACY_HOSTS
                .iter()
                .any(|(host, _source)| *host == rule.payload.as_str()))
}

// Only the exact service endpoints below. This is an interception boundary, never
// an allowlist, routing override or exemption from malware / tracking rules.
pub(crate) const MAINLAND_ENDPOINTS: &[&str] = &[
    // https://www.icbc.com.cn/icbc/电子银行/安全专区/安全知识学苑/安全技巧/网上支付安全宝典.htm
    "mybank.icbc.com.cn",
    "b2c.icbc.com.cn",
    // https://www.boc.cn/fimarkets/fp4/202304/t20230427_22976130.html
    "ebsnew.boc.cn",
    // https://market.cmbchina.com/personal/aqkjzrsb/aqkjzrsb.htm
    "pbsz.ebank.cmbchina.com",
    // https://www.18.cn/onlineService/gsgg/gsgg?id=1341
    "jywg.18.cn",
    // https://pay.wechatpay.cn/doc/v3/merchant/4012551764
    "api.mch.weixin.qq.com",
    "api2.mch.weixin.qq.com",
    // https://github.com/alipay/alipay-sdk-nodejs-all/blob/master/src/alipay.ts
    "openapi.alipay.com",
    // https://login.gjzwfw.gov.cn/tacs-uc/naturalMan/naturalFwd
    "login.gjzwfw.gov.cn",
];

pub(crate) const INTERNATIONAL_ENDPOINTS: &[&str] = &[
    // https://www.interactivebrokers.com/docs/web-api/v1/endpoints/introduction
    "api.ibkr.com",
    // https://www.schwab.com/system/file/P-8283068#page=5
    "client.schwab.com",
    // https://developer.paypal.com/api/rest/production/
    "api-m.paypal.com",
    // https://developers.login.gov/production/
    "secure.login.gov",
    // https://support.1password.com/sign-in-troubleshooting/
    "my.1password.com",
    "my.1password.ca",
    "my.1password.eu",
    // https://bitwarden.com/help/getting-started-webvault/
    "vault.bitwarden.com",
    "vault.bitwarden.eu",
    // https://bitwarden.com/help/licensing-on-premise/
    "api.bitwarden.com",
    "api.bitwarden.eu",
    "identity.bitwarden.com",
    "identity.bitwarden.eu",
];

// Cloudflare requires this exact script and frame origin. Leave the challenge
// to the browser and the site's normal routing policy, including on partial exports.
// https://developers.cloudflare.com/turnstile/reference/content-security-policy/
const TURNSTILE_HOST: &str = "challenges.cloudflare.com";

// Interception only. Wool.ADBlock and adultraplus target BankComm login and
// version checks. Other bank app handlers include ports 441 and 8090.
// Do not add resolver bindings, route overrides or network exceptions here.
const BANK_APP_HOSTS: [&str; 4] = [
    "creditcardapp.bankcomm.cn",
    "creditcardapp.bankcomm.com",
    "mobilepaas.abchina.com.cn",
    "zjmbank.js96008.com",
];

fn endpoints() -> impl Iterator<Item = &'static str> {
    MAINLAND_ENDPOINTS
        .iter()
        .chain(INTERNATIONAL_ENDPOINTS)
        .copied()
        .chain([TURNSTILE_HOST])
        .chain(BANK_APP_HOSTS)
}

pub(crate) fn sensitive_mitm_target(pattern: &str) -> bool {
    matches_endpoint(pattern, endpoints())
}

pub(super) fn turnstile_mapping(pattern: &str) -> bool {
    matches_endpoint(pattern, std::iter::once(TURNSTILE_HOST))
}

fn matches_endpoint<'a>(pattern: &str, mut hosts: impl Iterator<Item = &'a str>) -> bool {
    let name = pattern
        .trim()
        .split(':')
        .next()
        .unwrap_or("")
        .trim_end_matches('.');
    if !name.contains(['*', '?']) {
        return hosts.any(|host| host.eq_ignore_ascii_case(name));
    }
    if name.len() > 253 {
        return true; // Reject oversized wildcard inputs before compiling them.
    }
    let glob = wildcard_regex(&name.to_ascii_lowercase());
    hosts.any(|host| glob.is_match(host))
}

// Two independent sources blank out a brokerage verification response.
// Check the actual matched path, including rules limited to a particular query.
fn targets_broker_verification(tail: &str) -> bool {
    if !tail[..authority_boundary(tail, false)].contains(':') {
        return false;
    }
    let covers_token = |pattern: &str| {
        regex::RegexBuilder::new(&format!("^(?:{pattern})"))
            .case_insensitive(true)
            .size_limit(256 * 1024)
            .build()
            .is_ok_and(|re| re.is_match("geetest.htsc.com:8888/pre_get_token"))
    };
    covers_token(tail)
        || tail
            .split_once(r"\?")
            .is_some_and(|(path, _)| covers_token(path))
}

// Inspect the request pattern only. A script's download URL, a redirect
// destination and untrusted query parameters are not the matched service.
pub(super) fn sensitive_request(line: &str) -> bool {
    let request = functional_request_pattern(line).trim_matches('"');
    let normalized = request.replace(r"\/", "/");
    let Some((_, tail)) = normalized.split_once("://") else {
        return false;
    };
    if targets_broker_verification(tail) {
        return true;
    }
    // Match the hostname independently of the port expression. A colon
    // inside a group such as (?:api|api2) is part of the hostname regex.
    let authority = &tail[..authority_boundary(tail, true)];
    let name = authority.trim_end_matches('$').replace(r"\.", ".");
    if !name.contains(['*', '+', '?', '(', '[', '{', '|', '\\']) {
        return sensitive_mitm_target(&name);
    }
    // Anchored to the authority, not a substring of a look-alike host.
    // Non-regular expressions remain subject to the separate TLS host gate.
    let pattern = regex::RegexBuilder::new(&format!("^(?:{authority})$"))
        .case_insensitive(true)
        .size_limit(256 * 1024)
        .build();
    match pattern {
        Ok(re) => endpoints().any(|host| re.is_match(host) || re.is_match(&format!("{host}:443"))),
        Err(_) => request_host_patterns(request)
            .iter()
            .any(|name| sensitive_mitm_target(name)),
    }
}

pub(crate) fn login_mitm_exclusions() -> impl Iterator<Item = String> {
    ["misskey.io", "email.misskey.io", TURNSTILE_HOST]
        .into_iter()
        .map(|host| format!("-{host}"))
        .chain(BANK_APP_HOSTS.map(|host| format!("-{host}:0")))
}

// Routing through Gaming_Play or DIRECT does not opt a service out of TLS interception.
pub(crate) fn game_mitm_exclusions() -> impl Iterator<Item = String> {
    [
        "hypergryph.com",
        "hypergryph.net",
        "gryphline.com",
        "anticheatexpert.com",
        "battleye.com",
        "easyanticheat.net",
    ]
    .into_iter()
    .flat_map(|zone| [format!("-{zone}"), format!("-*.{zone}")])
}

pub fn apple_mitm_exclusions() -> Vec<String> {
    let mut exclusions: Vec<String> = APPLE_CRITICAL_EXACT
        .iter()
        .chain(APPLE_CRITICAL_EXACT_ONLY)
        .map(|host| format!("-{host}"))
        .collect();
    for suffix in APPLE_CRITICAL_SUFFIXES {
        exclusions.push(format!("-{suffix}"));
        exclusions.push(format!("-*.{suffix}"));
    }
    exclusions.sort();
    exclusions.dedup();
    exclusions
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SafetyDecision {
    Keep,
    DropDuplicate,
    Quarantine(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RiskClass {
    Invalid,
    ProtectedService,
    BroadMedia,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct QuarantineRecord {
    pub source: String,
    #[serde(skip_serializing)]
    pub line: usize,
    pub candidate: String,
    pub reason: String,
    pub risk: RiskClass,
}

#[derive(Debug, Default)]
pub struct SafetyPolicy {
    protected_domains: HashSet<String>,
    protected_suffixes: HashSet<String>,
    pub(super) protected_keywords: HashSet<String>,
    protected_ips: Vec<IpNetwork>,
    reversed_hosts: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProtectionStats {
    pub domain_patterns: usize,
    pub ip_networks: usize,
    pub invalid_entries: usize,
}

pub fn apple_host_pattern_is_critical(pattern: &str) -> bool {
    // An ancestor of a protected host is risky itself, but its other children are not.
    static HOSTS: Lazy<HashSet<&'static str>> = Lazy::new(|| {
        APPLE_CRITICAL_EXACT
            .iter()
            .chain(APPLE_CRITICAL_SUFFIXES)
            .copied()
            .collect()
    });
    static PARENTS: Lazy<HashSet<&'static str>> = Lazy::new(|| {
        HOSTS
            .iter()
            .flat_map(|host| crate::dns_name::ancestors(host).skip(1))
            .collect()
    });
    static LONGEST: Lazy<usize> =
        Lazy::new(|| HOSTS.iter().map(|host| host.len()).max().unwrap_or(0));
    let pattern = pattern
        .trim()
        .trim_start_matches('-')
        .trim_start_matches("*.")
        .split(':')
        .next()
        .unwrap_or("");
    let lower;
    let pattern = if pattern.bytes().any(|byte| byte.is_ascii_uppercase()) {
        lower = pattern.to_ascii_lowercase();
        lower.as_str()
    } else {
        pattern
    };
    if pattern.contains('*') || pattern.contains('?') {
        let glob = wildcard_regex(pattern);
        return HOSTS
            .iter()
            .chain(PARENTS.iter())
            .any(|host| glob.is_match(host));
    }
    (pattern.len() <= *LONGEST && PARENTS.contains(pattern))
        || crate::dns_name::ancestors(pattern)
            .any(|name| name.len() <= *LONGEST && HOSTS.contains(name))
}

impl ProtectionStats {
    pub fn is_publish_ready(self) -> bool {
        self.domain_patterns >= 300 && self.ip_networks >= 200 && self.invalid_entries == 0
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct IpNetwork {
    address: IpAddr,
    prefix: u8,
}

impl IpNetwork {
    pub(crate) fn parse(value: &str) -> Option<Self> {
        let (address, prefix) = value.split_once('/').unwrap_or((value, ""));
        let address: IpAddr = address.parse().ok()?;
        let max_prefix = if address.is_ipv4() { 32 } else { 128 };
        let prefix = if prefix.is_empty() {
            max_prefix
        } else {
            prefix.parse().ok()?
        };
        (prefix <= max_prefix).then_some(Self { address, prefix })
    }

    pub(crate) fn overlaps(self, other: Self) -> bool {
        let prefix = self.prefix.min(other.prefix);
        match (self.address, other.address) {
            (IpAddr::V4(left), IpAddr::V4(right)) => {
                let mask = if prefix == 0 {
                    0
                } else {
                    u32::MAX << (32 - prefix)
                };
                u32::from(left) & mask == u32::from(right) & mask
            }
            (IpAddr::V6(left), IpAddr::V6(right)) => {
                let mask = if prefix == 0 {
                    0
                } else {
                    u128::MAX << (128 - prefix)
                };
                u128::from(left) & mask == u128::from(right) & mask
            }
            _ => false,
        }
    }

    pub(crate) fn covers(self, other: Self) -> bool {
        self.prefix <= other.prefix && self.overlaps(other)
    }
}

impl SafetyPolicy {
    pub fn from_lines<I, S>(lines: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        Self::from_lines_with_stats(lines).0
    }

    pub fn from_lines_with_stats<I, S>(lines: I) -> (Self, ProtectionStats)
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut policy = Self::default();
        let mut invalid_entries = 0;
        for line in lines {
            let raw = line.as_ref().trim();
            if raw.is_empty() || raw.starts_with('#') {
                continue;
            }
            let Ok(rule) = SurgeRule::parse(raw) else {
                invalid_entries += 1;
                continue;
            };
            let payload = rule.payload.to_ascii_lowercase();
            match rule.kind {
                RuleKind::Domain => {
                    policy.protected_domains.insert(payload);
                }
                RuleKind::DomainSuffix => {
                    policy.protected_suffixes.insert(payload);
                }
                RuleKind::DomainKeyword => {
                    policy.protected_keywords.insert(payload);
                }
                RuleKind::IpCidr | RuleKind::IpCidr6 => {
                    if let Some(network) = IpNetwork::parse(&payload) {
                        policy.protected_ips.push(network);
                    }
                }
                _ => invalid_entries += 1,
            }
        }
        let stats = ProtectionStats {
            domain_patterns: policy.protected_domains.len()
                + policy.protected_suffixes.len()
                + policy.protected_keywords.len(),
            ip_networks: policy.protected_ips.len(),
            invalid_entries,
        };
        policy.protected_domains.extend(
            APPLE_CRITICAL_EXACT
                .iter()
                .chain(APPLE_CRITICAL_EXACT_ONLY)
                .map(|host| (*host).to_owned()),
        );
        policy.protected_suffixes.extend(
            APPLE_CRITICAL_SUFFIXES
                .iter()
                .map(|host| (*host).to_owned()),
        );
        policy.reversed_hosts = policy
            .protected_domains
            .iter()
            .chain(&policy.protected_suffixes)
            .map(|host| host.split('.').rev().collect::<Vec<_>>().join("."))
            .collect();
        policy.reversed_hosts.sort();
        policy.reversed_hosts.dedup();
        (policy, stats)
    }

    pub fn decision(&self, rule: &SurgeRule) -> SafetyDecision {
        self.source_decision(rule, "")
    }

    pub(super) fn source_decision(&self, rule: &SurgeRule, source: &str) -> SafetyDecision {
        let payload = rule.payload.to_ascii_lowercase();
        if rule.kind == RuleKind::UrlRegex && is_bilibili_playurl_endpoint(&payload) {
            return SafetyDecision::Quarantine("broad-media-match");
        }
        if is_mainland_ad_or_telemetry_domain(rule)
            && !self.protected_domains.contains(&payload)
            && !self.has_descendant(&payload)
        {
            return SafetyDecision::Keep;
        }
        if rule.kind == RuleKind::UrlRegex
            && (self.mainland_functional_override(&rule.payload)
                || (rule.payload == BILI_PC_PROMOTION
                    && matches!(rule.policy.as_deref(), None | Some("REJECT"))
                    && self.hostname_can_have_mainland_handler("cm.bilibili.com")))
        {
            return classify_functional_url(&rule.payload);
        }
        let intersects = match rule.kind {
            RuleKind::Domain => {
                let reviewed_exact_privacy_host = is_reviewed_exact_privacy_domain(rule)
                    && !self.protected_domains.contains(&payload)
                    && !apple_host_pattern_is_critical(&payload);
                if let Some(parent) = super::browser_filter::tenant_zone(source, &payload) {
                    self.has_ancestor(&payload, &self.protected_domains)
                        || self.has_descendant(&payload)
                        || crate::dns_name::ancestors(&payload)
                            .any(|zone| zone != parent && self.protected_suffixes.contains(zone))
                } else if super::browser_filter::confirmed_impersonation(
                    source,
                    &payload,
                    &self.protected_keywords,
                ) {
                    self.hierarchy_intersects(&payload)
                } else if reviewed_exact_privacy_host {
                    false
                } else {
                    self.domain_is_protected(&payload)
                }
            }
            RuleKind::DomainSuffix => self.suffix_intersects(&payload),
            RuleKind::DomainKeyword => self.keyword_intersects(&payload),
            RuleKind::DomainWildcard => self.pattern_intersects(&wildcard_regex(&payload)),
            RuleKind::DomainRegex => FancyRegex::new(&payload)
                .ok()
                .is_some_and(|pattern| self.fancy_pattern_intersects(&pattern)),
            RuleKind::UrlRegex => {
                request_host_patterns(&payload)
                    .iter()
                    .any(|candidate| self.candidate_intersects_protected(candidate))
                    || FancyRegex::new(&payload).ok().is_some_and(|pattern| {
                        self.protected_hosts().any(|host| {
                            [
                                format!("https://{host}/"),
                                format!("https://probe.{host}/"),
                                format!("https://r1---sn-probe.{host}/videoplayback"),
                            ]
                            .iter()
                            .any(|probe| pattern.is_match(probe).unwrap_or(false))
                        })
                    })
            }
            RuleKind::IpCidr | RuleKind::IpCidr6 => {
                IpNetwork::parse(&payload).is_some_and(|blocked| {
                    self.protected_ips
                        .iter()
                        .any(|protected| protected.overlaps(blocked))
                })
            }
            _ => false,
        };

        if intersects {
            SafetyDecision::Quarantine("protected-domain-intersection")
        } else if rule.kind == RuleKind::UrlRegex {
            classify_functional_url(&rule.payload)
        } else {
            SafetyDecision::Keep
        }
    }

    pub fn functional_decision(&self, line: &str) -> SafetyDecision {
        if sensitive_request(line) {
            return SafetyDecision::Quarantine("sensitive-service-interception");
        }
        if super::functional::is_reviewed_x_web_script(line)
            || super::script_resources::reviewed_netease_ad_line(line)
        {
            return SafetyDecision::Keep;
        }
        let request = functional_request_pattern(line);
        let normalized = request
            .replace(r"\\/", "/")
            .replace(r"\/", "/")
            .replace(r"\\.", ".")
            .replace(r"\.", ".")
            .to_ascii_lowercase();
        if matches!(
            normalized.trim_end_matches('$'),
            r"^https?://waimai-guide.ele.me/\w+/mtop.alsc.eleme.\w+.trigger.respond"
                | r"^https://waimai-guide.ele.me/\w+/mtop.alsc.eleme.\w+.trigger.respond"
        ) && line.to_ascii_lowercase().contains("data=")
        {
            return SafetyDecision::Quarantine("broad-commerce-handler");
        }
        let hosts = request_host_patterns(request);
        let protected = hosts.iter().any(|candidate| {
            self.candidate_intersects_protected(candidate)
                || self
                    .protected_keywords
                    .iter()
                    .any(|keyword| candidate.contains(keyword))
        });
        if protected && !self.mainland_functional_override(request) {
            SafetyDecision::Quarantine("protected-functional-intersection")
        } else if is_bilibili_playurl_endpoint(request)
            && (is_empty_map_local(line) || is_reject_action(line))
        {
            SafetyDecision::Quarantine("broad-media-match")
        } else if let SafetyDecision::Quarantine(reason) = classify_functional_url(request) {
            SafetyDecision::Quarantine(reason)
        } else {
            SafetyDecision::Keep
        }
    }

    pub fn hostname_is_protected(&self, hostname: &str) -> bool {
        let hostname = hostname
            .trim()
            .trim_start_matches('-')
            .trim_start_matches("*.")
            .split(':')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        self.domain_is_protected(&hostname) || self.hierarchy_intersects(&hostname)
    }

    pub(crate) fn hostname_can_have_mainland_handler(&self, hostname: &str) -> bool {
        let hostname = hostname
            .split(':')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        !hostname.contains(['*', '?'])
            && mainland_service_hostname(&hostname)
            && !self.protected_domains.contains(&hostname)
    }

    fn mainland_functional_override(&self, request: &str) -> bool {
        mainland_functional_hostname(request)
            .is_some_and(|hostname| self.hostname_can_have_mainland_handler(&hostname))
    }

    pub fn hostname_is_referenced(&self, hostname: &str, functional_lines: &[String]) -> bool {
        let patterns = Self::functional_host_patterns(functional_lines);
        self.hostname_is_referenced_by_patterns(hostname, &patterns)
    }

    pub fn functional_host_patterns(functional_lines: &[String]) -> Vec<String> {
        let mut patterns: Vec<String> = functional_lines
            .iter()
            .map(|line| (line, functional_request_pattern(line)))
            .filter(|(_, request)| !is_proven_plain_http(request))
            .flat_map(|(line, request)| {
                if let Some(hostname) = literal_request_hostname(request) {
                    let mut references = vec![
                        format!("observed:{}", hostname_reference_token(&hostname)),
                        format!("host:{hostname}"),
                    ];
                    if line == BILI_PC_PROMOTION || mainland_functional_hostname(request).is_some()
                    {
                        references.push(format!("mainland-handler:{hostname}"));
                    }
                    if super::functional::is_reviewed_x_web_script(line) {
                        references.push("reviewed-x-web:x.com".to_owned());
                    }
                    references
                } else {
                    request_host_patterns(request)
                        .into_iter()
                        .flat_map(|hostname| {
                            let token = hostname_reference_token(&hostname);
                            [format!("observed:{token}"), format!("fallback:{token}")]
                        })
                        .collect()
                }
            })
            .filter(|pattern| {
                pattern
                    .rsplit(':')
                    .next()
                    .is_some_and(|token| token.len() >= 4)
            })
            .collect();
        patterns.sort();
        patterns.dedup();
        patterns
    }

    pub fn hostname_is_referenced_by_patterns(&self, hostname: &str, patterns: &[String]) -> bool {
        let hostname = hostname.trim();
        if hostname.starts_with('-') {
            return true;
        }
        // Split modules must not retain a sensitive host via a sibling's fallback token.
        if sensitive_mitm_target(hostname) {
            return false;
        }
        if hostname == super::functional::X_WEB_HOST
            && patterns
                .binary_search_by(|pattern| pattern.as_str().cmp("reviewed-x-web:x.com"))
                .is_ok()
        {
            return true;
        }
        let hostname = hostname.split_once(':').map_or(hostname, |(host, _)| host);
        if self.hostname_is_protected(hostname)
            && !(self.hostname_can_have_mainland_handler(hostname)
                && patterns
                    .binary_search(&format!("mainland-handler:{hostname}"))
                    .is_ok())
        {
            return false;
        }
        let token = hostname_reference_token(hostname);
        // Refinement may reduce the old scope, never activate a previously unreferenced wildcard.
        if patterns
            .binary_search(&format!("observed:{token}"))
            .is_err()
        {
            return false;
        }
        let normalized = hostname.to_ascii_lowercase();
        if normalized.is_empty() {
            return false;
        }
        let matches_host = if normalized.contains(['*', '?']) {
            let glob = wildcard_regex(&normalized);
            patterns[patterns.partition_point(|pattern| pattern.as_str() < "host:")..]
                .iter()
                .map_while(|pattern| pattern.strip_prefix("host:"))
                .any(|host| glob.is_match(host))
        } else {
            patterns
                .binary_search(&format!("host:{normalized}"))
                .is_ok()
        };
        if matches_host {
            return true;
        }
        if token.len() < 4 {
            return false;
        }
        patterns.binary_search(&format!("fallback:{token}")).is_ok()
    }

    pub fn refine_mitm_hosts(&self, hosts: &[String], patterns: &[String]) -> Vec<String> {
        let mut refined = Vec::new();
        for host in hosts {
            if host.starts_with('-') {
                refined.push(host.clone());
                continue;
            }
            let (pattern_host, port) =
                host.split_once(':')
                    .map_or((host.as_str(), None), |(value, port)| {
                        if !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit()) {
                            (value, Some(port))
                        } else {
                            (host.as_str(), None)
                        }
                    });
            let Some(suffix) = pattern_host.strip_prefix("*.") else {
                refined.push(host.clone());
                continue;
            };
            let token = hostname_reference_token(suffix);
            if patterns.binary_search(&format!("fallback:{token}")).is_ok() {
                refined.push(host.clone());
                continue;
            }
            let glob = wildcard_regex(pattern_host);
            let mut matches: Vec<String> = patterns
                [patterns.partition_point(|pattern| pattern.as_str() < "host:")..]
                .iter()
                .map_while(|pattern| pattern.strip_prefix("host:"))
                .filter(|hostname| glob.is_match(hostname))
                .map(|hostname| match port {
                    Some(port) => format!("{hostname}:{port}"),
                    None => hostname.to_string(),
                })
                .collect();
            matches.sort();
            matches.dedup();
            if matches.is_empty() {
                refined.push(host.clone());
            } else {
                refined.extend(matches);
            }
        }
        refined.sort();
        refined.dedup();
        refined
    }

    fn protected_hosts(&self) -> impl Iterator<Item = &str> {
        self.protected_domains
            .iter()
            .chain(self.protected_suffixes.iter())
            .map(String::as_str)
    }

    fn candidate_intersects_protected(&self, candidate: &str) -> bool {
        let candidate = candidate.trim_matches('.');
        if candidate.contains(['*', '?']) {
            let pattern = wildcard_regex(candidate);
            return self
                .protected_hosts()
                .any(|host| pattern.is_match(host) || pattern.is_match(&format!("probe.{host}")));
        }
        self.hierarchy_intersects(candidate)
    }

    fn domain_is_protected(&self, domain: &str) -> bool {
        self.protected_domains.contains(domain)
            || self.has_ancestor(domain, &self.protected_suffixes)
            || self
                .protected_keywords
                .iter()
                .any(|keyword| domain.contains(keyword))
    }

    fn suffix_intersects(&self, blocked: &str) -> bool {
        // An exact exception protects that host, while a suffix rule also
        // matches its own apex and descendants. A child suffix cannot hit an
        // exact exception on its parent.
        self.domain_is_protected(blocked) || self.has_descendant(blocked)
    }

    fn hierarchy_intersects(&self, host: &str) -> bool {
        self.has_ancestor(host, &self.protected_domains)
            || self.has_ancestor(host, &self.protected_suffixes)
            || self.has_descendant(host)
    }

    fn has_ancestor(&self, host: &str, protected: &HashSet<String>) -> bool {
        crate::dns_name::ancestors(host).any(|candidate| protected.contains(candidate))
    }

    fn has_descendant(&self, host: &str) -> bool {
        let prefix = format!("{}.", host.split('.').rev().collect::<Vec<_>>().join("."));
        let index = self
            .reversed_hosts
            .partition_point(|candidate| candidate < &prefix);
        self.reversed_hosts
            .get(index)
            .is_some_and(|candidate| candidate.starts_with(&prefix))
    }

    fn keyword_intersects(&self, blocked: &str) -> bool {
        self.protected_hosts()
            .any(|protected| protected.contains(blocked) || blocked.contains(protected))
            || self
                .protected_keywords
                .iter()
                .any(|protected| protected.contains(blocked) || blocked.contains(protected))
    }

    fn pattern_intersects(&self, pattern: &Regex) -> bool {
        self.protected_hosts().any(|host| {
            [
                host.to_string(),
                format!("probe.{host}"),
                format!("r.{host}"),
                format!("r1.{host}"),
                format!("r-probe.{host}"),
            ]
            .iter()
            .any(|probe| pattern.is_match(probe))
        })
    }

    fn fancy_pattern_intersects(&self, pattern: &FancyRegex) -> bool {
        self.protected_hosts().any(|host| {
            pattern.is_match(host).unwrap_or(false)
                || pattern.is_match(&format!("probe.{host}")).unwrap_or(false)
        })
    }
}

pub(super) fn functional_request_pattern(line: &str) -> &str {
    let mut fields = line.split_whitespace();
    let first = fields.next().unwrap_or("");
    if first.starts_with("http-request") || first.starts_with("http-response") {
        return fields.next().unwrap_or(first);
    }
    if !first.starts_with('^')
        && !first.contains("://")
        && !first.contains(r":\/\/")
        && let Some((_, parameters)) = line.split_once('=')
    {
        let mut pattern = None;
        let mut script_type = None;
        for (key, value) in crate::smart_cleanup::split_script_parameters(parameters)
            .into_iter()
            .filter_map(|field| field.split_once('='))
        {
            if key.trim().eq_ignore_ascii_case("pattern") && pattern.is_none() {
                pattern = Some(value.trim());
            } else if key.trim().eq_ignore_ascii_case("type") && script_type.is_none() {
                script_type = Some(value.trim());
            }
        }
        if matches!(script_type, Some("http-request" | "http-response"))
            && let Some(pattern) = pattern
        {
            return pattern;
        }
    }
    first
}

fn is_proven_plain_http(request: &str) -> bool {
    (request.starts_with("^http://") || request.starts_with(r"^http:\/\/"))
        && (!request.contains('|')
            || Expr::parse_tree(request).is_ok_and(|tree| !matches!(tree.expr, Expr::Alt(_))))
}

fn literal_request_hostname(request: &str) -> Option<String> {
    let normalized = request.replace(r"\/", "/");
    let rest = normalized
        .strip_prefix("^https://")
        .or_else(|| normalized.strip_prefix("^https?://"))?;
    let authority = rest.split_once('/')?.0;
    if authority.is_empty()
        || authority.contains(':')
        || authority.contains(['*', '?', '+', '|', '[', ']', '(', ')', '{', '}', '^', '$'])
    {
        return None;
    }
    let hostname = authority.replace(r"\.", ".");
    if hostname.contains('.')
        && hostname.split('.').all(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
        && authority.matches(r"\.").count() == hostname.matches('.').count()
    {
        Some(hostname.to_ascii_lowercase())
    } else {
        None
    }
}

fn request_host_patterns(request: &str) -> Vec<String> {
    // Keep source admission unchanged; runtime refinements must not enable extra handlers.
    let normalized = request
        .replace(r"\.", ".")
        .replace(r"\/", "/")
        .to_ascii_lowercase();
    let authority = normalized
        .find("://")
        .map_or(normalized.as_str(), |scheme| {
            normalized[scheme + 3..]
                .split(['/', '?', '#'])
                .next()
                .unwrap_or("")
        });
    HOST_CANDIDATE
        .find_iter(authority)
        .map(|candidate| candidate.as_str().trim_matches('.').to_string())
        .collect()
}

pub(crate) fn regex_authority_end(pattern: &str) -> usize {
    authority_boundary(pattern, false)
}

fn authority_boundary(pattern: &str, stop_at_port: bool) -> usize {
    let mut depth = 0u32;
    let mut in_class = false;
    let mut escaped = false;
    for (index, character) in pattern.char_indices() {
        if escaped {
            escaped = false;
            if !in_class && (character == '/' || character == '?') {
                return index.saturating_sub(1);
            }
            continue;
        }
        match character {
            '\\' => escaped = true,
            '[' if !in_class => in_class = true,
            ']' if in_class => in_class = false,
            '(' if !in_class => depth += 1,
            ')' if !in_class => depth = depth.saturating_sub(1),
            ':' if stop_at_port && !in_class && depth == 0 => return index,
            '/' | '#' if !in_class => return index,
            _ => {}
        }
    }
    pattern.len()
}

fn hostname_reference_token(hostname: &str) -> String {
    let hostname = hostname
        .trim()
        .trim_start_matches('-')
        .split(':')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let cleaned = hostname
        .trim_matches(['*', '.', '?'])
        .replace(['*', '?'], "");
    let labels: Vec<&str> = cleaned
        .split('.')
        .filter(|label| !label.is_empty())
        .collect();
    if labels.len() > 2 {
        labels[labels.len() - 2..].join(".")
    } else {
        labels.join(".")
    }
}

pub fn classify_functional_url(line: &str) -> SafetyDecision {
    let normalized = line
        .trim_matches(['"', '\''])
        .replace(r"\/", "/")
        .to_ascii_lowercase();
    let has_url_scheme = normalized.starts_with("^http://")
        || normalized.starts_with("^https://")
        || normalized.starts_with("^https?://")
        || normalized.starts_with("^(http://")
        || normalized.starts_with("^(https://")
        || normalized.starts_with("^(https?://");
    if has_url_scheme && request_host_patterns(line).is_empty() {
        SafetyDecision::Quarantine("broad-cross-site-rewrite")
    } else if MEDIA_MARKER.is_match(line) && !AD_INTENT.is_match(line) {
        SafetyDecision::Quarantine("broad-media-match")
    } else {
        SafetyDecision::Keep
    }
}

fn is_bilibili_playurl_endpoint(pattern: &str) -> bool {
    let normalized = pattern
        .replace(r"\\/", "/")
        .replace(r"\/", "/")
        .replace(r"\\.", ".")
        .replace(r"\.", ".");
    let normalized = normalized.to_ascii_lowercase();
    let Some((_, authority_and_path)) = normalized.split_once("://") else {
        return false;
    };
    let Some((authority, path)) = authority_and_path.split_once('/') else {
        return false;
    };
    let bili_api_host = matches!(authority, "api.bilibili.com" | "api.biliapi.net")
        || authority == "api.bili(bili.com|api.net)";
    if !bili_api_host {
        return false;
    }
    [
        "pgc/player/api/playurl",
        "pgc/player/web/playurl",
        "pgc/player/(api|web)/playurl",
        "x/player/playurl",
    ]
    .iter()
    .any(|endpoint| {
        path.strip_prefix(endpoint).is_some_and(|tail| {
            tail.is_empty()
                || tail.starts_with(r"\?")
                || tail.starts_with(r"\\?")
                || tail.starts_with('?')
                || tail.starts_with('$')
        })
    })
}

fn is_empty_map_local(line: &str) -> bool {
    let normalized = line.to_ascii_lowercase();
    normalized.contains("data=\"\"") || normalized.contains("data=''")
}

fn is_reject_action(line: &str) -> bool {
    let action = line
        .split_whitespace()
        .last()
        .unwrap_or("")
        .to_ascii_lowercase();
    action == "reject" || action.starts_with("reject-")
}

pub fn classify_domain_payload(payload: &str) -> SafetyDecision {
    if MEDIA_MARKER.is_match(payload) && !AD_INTENT.is_match(payload) {
        SafetyDecision::Quarantine("broad-media-domain")
    } else {
        SafetyDecision::Keep
    }
}

pub(crate) fn wildcard_regex(value: &str) -> Regex {
    let escaped = regex::escape(value)
        .replace(r"\*", ".*")
        .replace(r"\?", ".");
    Regex::new(&format!("^{escaped}$")).expect("escaped wildcard must compile")
}

#[cfg(test)]
mod tests {
    use super::{
        QuarantineRecord, REVIEWED_EXACT_PRIVACY_HOSTS, RiskClass, SafetyDecision, SafetyPolicy,
        apple_host_pattern_is_critical, classify_domain_payload, classify_functional_url,
    };
    use crate::promax::rule::{RuleKind, SurgeRule};
    use std::{collections::BTreeSet, fs, path::Path};

    #[test]
    fn reviewed_tenant_cannot_bypass_specific_protection() {
        let source =
            "https://raw.githubusercontent.com/durablenapkin/scamblocklist/master/hosts.txt";
        let rule = SurgeRule::parse("DOMAIN,store.telegramweb.vercel.app").unwrap();
        for explicit in [
            "DOMAIN,store.telegramweb.vercel.app",
            "DOMAIN-SUFFIX,telegramweb.vercel.app",
            "DOMAIN-SUFFIX,store.telegramweb.vercel.app",
        ] {
            let safety = SafetyPolicy::from_lines(["DOMAIN-SUFFIX,vercel.app", explicit]);
            assert_eq!(
                safety.source_decision(&rule, source),
                SafetyDecision::Quarantine("protected-domain-intersection"),
                "{explicit}"
            );
        }
    }

    #[test]
    fn indexed_apple_intersections_match_label_boundaries_in_both_directions() {
        for &host in super::APPLE_CRITICAL_EXACT
            .iter()
            .chain(super::APPLE_CRITICAL_SUFFIXES)
        {
            assert!(apple_host_pattern_is_critical(&format!(
                " -*.{}:443 ",
                host.to_ascii_uppercase()
            )));
            assert!(apple_host_pattern_is_critical(&format!("a.b.{host}")));
            assert!(crate::dns_name::ancestors(host).all(apple_host_pattern_is_critical));
        }
        for unrelated in [
            "noticloud.com",
            "unprotected.example.com",
            "icloud.com.example",
            "x.digicert.cn",
            "",
            ".",
        ] {
            assert!(!apple_host_pattern_is_critical(unrelated), "{unrelated}");
        }
    }

    #[test]
    fn commerce_login_and_shared_image_hosts_are_protected_by_real_whitelist() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../rulesets/Sources/adblock_whitelist.list");
        let content = fs::read_to_string(path).unwrap();
        let safety = SafetyPolicy::from_lines(content.lines());
        for host in [
            "wgo.mmstat.com",
            "app-monitor.ele.me",
            "ipassport.ele.me",
            "fuss10.elemecdn.com",
            "s2.hdslb.com",
        ] {
            for kind in ["DOMAIN", "DOMAIN-SUFFIX"] {
                let rule = SurgeRule::parse(&format!("{kind},{host}")).unwrap();
                assert_eq!(
                    safety.decision(&rule),
                    SafetyDecision::Quarantine("protected-domain-intersection"),
                    "{kind},{host}"
                );
            }
        }
        for host in [
            "ads.mmstat.com",
            "ads.ele.me",
            "ads.elemecdn.com",
            "adashx.ut.ele.me",
            "cm.ad.bilibili.com",
        ] {
            let rule = SurgeRule::parse(&format!("DOMAIN,{host}")).unwrap();
            assert_eq!(safety.decision(&rule), SafetyDecision::Keep, "{host}");
        }
        assert_eq!(
            safety.functional_decision(
                r"^https?:\/\/fuss10\.elemecdn\.com\/.+\/w\/750\/h\/\d{3,4} _ reject"
            ),
            SafetyDecision::Quarantine("protected-functional-intersection")
        );
    }

    #[test]
    fn adobe_startup_endpoints_are_protected_by_real_whitelist() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../rulesets/Sources/adblock_whitelist.list");
        let content = fs::read_to_string(path).unwrap();
        let safety = SafetyPolicy::from_lines(content.lines());
        for candidate in [
            "DOMAIN-SUFFIX,adobe.io",
            "DOMAIN,cc-api-data.adobe.io",
            "DOMAIN,ims-na1.adobelogin.com",
            "DOMAIN-SUFFIX,adobeoobe.com",
            "DOMAIN-SUFFIX,cr.adobe.com",
            "DOMAIN,na1r.services.adobe.com",
            "DOMAIN,na2m-pr.licenses.adobe.com",
            "DOMAIN,activate.adobe.com",
            "DOMAIN,assets.adobe.com",
            "DOMAIN-SUFFIX,assets.adobe.com",
        ] {
            let rule = SurgeRule::parse(candidate).unwrap();
            assert_eq!(
                safety.decision(&rule),
                SafetyDecision::Quarantine("protected-domain-intersection"),
                "{candidate}"
            );
        }
        for candidate in [
            "DOMAIN,sstats.adobe.com",
            "DOMAIN,notadobe.io",
            "DOMAIN,adobe.io.example.test",
        ] {
            let rule = SurgeRule::parse(candidate).unwrap();
            assert_eq!(safety.decision(&rule), SafetyDecision::Keep, "{candidate}");
        }
        assert_eq!(
            safety.functional_decision(r"^https://cc-api-data\.adobe\.io/ _ reject"),
            SafetyDecision::Quarantine("protected-functional-intersection")
        );
    }

    #[test]
    fn broad_eleme_trigger_handler_is_quarantined_without_blocking_other_handlers() {
        let safety = SafetyPolicy::default();
        for pattern in [
            r"^https?:\/\/waimai-guide\.ele\.me\/\w+\/mtop\.alsc\.eleme\.\w+\.trigger\.respond",
            r"^https?://waimai-guide\.ele\.me/\w+/mtop\.alsc\.eleme\.\w+\.trigger\.respond",
        ] {
            assert_eq!(
                safety.functional_decision(&format!(
                    r#"{pattern} data-type=text data="{{}}" status-code=200"#
                )),
                SafetyDecision::Quarantine("broad-commerce-handler")
            );
        }
        for line in [
            r"^https?:\/\/waimai-guide\.ele\.me\/\w+\/mtop\.alsc\.wamai\.store\.detail\.miniapp\.popup _ reject",
            r"^https?:\/\/waimai-guide\.ele\.me\/\w+\/mtop\.alsc\.eleme\.shop\.trigger\.respond _ reject",
        ] {
            assert_eq!(
                safety.functional_decision(line),
                SafetyDecision::Keep,
                "{line}"
            );
        }
    }

    #[test]
    fn keyword_rule_intersecting_protected_media_is_quarantined() {
        let safety = SafetyPolicy::from_lines(["DOMAIN-SUFFIX,googlevideo.com"]);
        let rule = SurgeRule::parse("DOMAIN-KEYWORD,googlevideo").unwrap();

        assert_eq!(
            safety.decision(&rule),
            SafetyDecision::Quarantine("protected-domain-intersection")
        );
    }

    #[test]
    fn reviewed_browser_hosts_never_override_explicit_protection_or_apply_to_suffixes() {
        let policy = SafetyPolicy::from_lines(
            include_str!("../../../../rulesets/Sources/adblock_whitelist.list").lines(),
        );
        for host in super::super::browser_filter::EASYLIST_AD_HOSTS
            .iter()
            .chain(super::super::browser_filter::FIRST_PARTY_HOSTS)
        {
            let exact = SurgeRule::parse(&format!("DOMAIN,{host}")).unwrap();
            let suffix = SurgeRule::parse(&format!("DOMAIN-SUFFIX,{host}")).unwrap();
            assert_eq!(policy.decision(&exact), SafetyDecision::Keep, "{host}");
            assert_ne!(policy.decision(&suffix), SafetyDecision::Keep, "{host}");
            assert_ne!(
                SafetyPolicy::from_lines([format!("DOMAIN,{host}")]).decision(&exact),
                SafetyDecision::Keep
            );
        }
    }

    #[test]
    fn reviewed_exact_privacy_hosts_override_only_their_parent_whitelist_match() {
        let safety = SafetyPolicy::from_lines([
            "DOMAIN-SUFFIX,googleapis.com",
            "DOMAIN-KEYWORD,twitter",
            "DOMAIN-SUFFIX,redditmedia.com",
            "DOMAIN-SUFFIX,reddit.com",
            "DOMAIN-SUFFIX,tiktok.com",
            "DOMAIN-SUFFIX,amazon.com",
            "DOMAIN-SUFFIX,apple.com",
            "DOMAIN-SUFFIX,icloud.com",
            "DOMAIN-SUFFIX,weibo.com",
            "DOMAIN-SUFFIX,anthropic.com",
        ]);

        for host in [
            "s-cdn.anthropic.com",
            "static.ads-twitter.com",
            "ads-api.twitter.com",
            "events.redditmedia.com",
            "alb.reddit.com",
            "analytics-sg.tiktok.com",
            "ads.tiktok.com",
            "api-adservices.apple.com",
            "iadsdk.apple.com",
            "mads-eu.amazon.com",
            "adstrategy.biz.weibo.com",
        ] {
            let exact = SurgeRule::parse(&format!("DOMAIN,{host}")).unwrap();
            assert_eq!(safety.decision(&exact), SafetyDecision::Keep, "{host}");
            let explicit = SafetyPolicy::from_lines([format!("DOMAIN,{host}")]);
            assert_eq!(
                explicit.decision(&exact),
                SafetyDecision::Quarantine("protected-domain-intersection"),
                "explicit host protection must win: {host}"
            );
        }

        for line in [
            "DOMAIN,firebaselogging-pa.googleapis.com",
            "DOMAIN,weather-analytics-events.apple.com",
            "DOMAIN,firebaselogging.googleapis.com",
            "DOMAIN,api.twitter.com",
            "DOMAIN,images.redditmedia.com",
            "DOMAIN,video.tiktok.com",
            "DOMAIN,images.amazon.com",
            "DOMAIN,sub.alb.reddit.com",
            "DOMAIN-SUFFIX,alb.reddit.com",
            "DOMAIN-SUFFIX,mads-eu.amazon.com",
            "DOMAIN-SUFFIX,weather-analytics-events.apple.com",
            "DOMAIN,weather-data.apple.com",
            "DOMAIN-SUFFIX,ads-api.twitter.com",
            "DOMAIN-SUFFIX,googleapis.com",
            "DOMAIN-KEYWORD,tiktok",
            "DOMAIN-SUFFIX,apple.com",
            "DOMAIN,metrics.icloud.com",
            "DOMAIN-SUFFIX,icloud.com",
            "DOMAIN,sub.adstrategy.biz.weibo.com",
            "DOMAIN-SUFFIX,adstrategy.biz.weibo.com",
            "DOMAIN,api.weibo.com",
        ] {
            let rule = SurgeRule::parse(line).unwrap();
            assert_eq!(
                safety.decision(&rule),
                SafetyDecision::Quarantine("protected-domain-intersection"),
                "{line}"
            );
        }

        let exact_whitelist =
            SafetyPolicy::from_lines(["DOMAIN-SUFFIX,twitter.com", "DOMAIN,ads-api.twitter.com"]);
        let exact = SurgeRule::parse("DOMAIN,ads-api.twitter.com").unwrap();
        assert_eq!(
            exact_whitelist.decision(&exact),
            SafetyDecision::Quarantine("protected-domain-intersection")
        );
    }

    #[test]
    fn reviewed_meituan_ad_endpoint_is_exactly_bounded() {
        let safety =
            SafetyPolicy::from_lines(["DOMAIN-SUFFIX,meituan.com", "DOMAIN-SUFFIX,apple.com"]);
        for request in [
            r"^https?:\/\/rms\.meituan\.com\/api\/v\d\/rmsmina\/c\/queryWechatAdvertisement(?:\?|$)",
            r"^https?://rms\.meituan\.com/api/v\d/rmsmina/c/queryWechatAdvertisement(?:\?|$)",
        ] {
            assert_eq!(
                safety.functional_decision(&format!(
                    r#"{request} data-type=text data="{{}}" status-code=200"#
                )),
                SafetyDecision::Keep,
                "{request}"
            );
        }
        for request in [
            r"^https?://rms\.meituan\.com/api/v\d/rmsmina/c/queryWechatAdvertisement",
            r"^https?://rms\.meituan\.com/api/v\d/rmsmina/c/queryWechatAdvertisementExtra(?:\?|$)",
            r"^https?://other\.meituan\.com/api/v\d/rmsmina/c/queryWechatAdvertisement(?:\?|$)",
            r"^https?://rms\.meituan\.com/api/login(?:\?|$)",
            r"^https?://rms\.meituan\.com/images/photo(?:\?|$)",
            r"^https?://account\.apple\.com/login(?:\?|$)",
        ] {
            assert_ne!(
                safety.functional_decision(&format!(
                    r#"{request} data-type=text data="{{}}" status-code=200"#
                )),
                SafetyDecision::Keep,
                "{request}"
            );
        }
    }

    #[test]
    fn reviewed_privacy_input_matches_safety_exceptions_and_real_whitelist() {
        let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let source_path = repo_root.join("rulesets/Sources/Privacy_Reviewed.list");
        let source_text = fs::read_to_string(&source_path)
            .unwrap_or_else(|error| panic!("read {}: {error}", source_path.display()));
        let manifest_path = repo_root.join("rulesets/Sources/Links/AdBlock_sources.list");
        let manifest = fs::read_to_string(&manifest_path)
            .unwrap_or_else(|error| panic!("read {}: {error}", manifest_path.display()));
        assert_eq!(
            manifest
                .lines()
                .filter(|line| line.trim() == "../Privacy_Reviewed.list|REJECT|auto|Privacy")
                .count(),
            1,
            "the reviewed local privacy input must be referenced exactly once"
        );

        let source_rules: Vec<SurgeRule> = source_text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(|line| {
                SurgeRule::parse(line)
                    .unwrap_or_else(|_| panic!("invalid reviewed privacy rule: {line}"))
            })
            .collect();
        assert!(
            source_rules
                .iter()
                .all(|rule| rule.kind == RuleKind::Domain),
            "reviewed privacy input must contain only exact DOMAIN rules"
        );

        let actual_hosts: BTreeSet<String> = source_rules
            .iter()
            .map(|rule| rule.payload.to_ascii_lowercase())
            .collect();
        let expected_hosts: BTreeSet<String> = REVIEWED_EXACT_PRIVACY_HOSTS
            .iter()
            .map(|(host, _source)| (*host).to_string())
            .collect();
        assert_eq!(
            source_rules.len(),
            actual_hosts.len(),
            "reviewed privacy input must not duplicate exact hosts"
        );
        assert_eq!(actual_hosts, expected_hosts);

        let whitelist_path = repo_root.join("rulesets/Sources/adblock_whitelist.list");
        let whitelist_text = fs::read_to_string(&whitelist_path)
            .unwrap_or_else(|error| panic!("read {}: {error}", whitelist_path.display()));
        let (whitelist, stats) = SafetyPolicy::from_lines_with_stats(whitelist_text.lines());
        assert!(
            stats.domain_patterns > 0,
            "real whitelist has no domain protections"
        );
        assert!(
            stats.ip_networks > 0,
            "real whitelist has no IP protections"
        );

        for rule in &source_rules {
            assert_eq!(
                whitelist.decision(rule),
                SafetyDecision::Keep,
                "real whitelist still protects {}",
                rule.payload
            );
        }
    }

    #[test]
    fn broad_shared_cdn_image_rewrite_is_quarantined() {
        let decision =
            classify_functional_url(r#"^https?://cdn.example.com/.+\.(png|jpe?g|webp)$ _ reject"#);

        assert_eq!(decision, SafetyDecision::Quarantine("broad-media-match"));
    }

    #[test]
    fn explicit_ad_asset_path_is_kept() {
        let decision =
            classify_functional_url(r#"^https?://cdn.example.com/advert/splash.webp$ _ reject"#);

        assert_eq!(decision, SafetyDecision::Keep);
    }

    #[test]
    fn generic_media_domain_is_quarantined_but_ad_cdn_is_kept() {
        assert_eq!(
            classify_domain_payload("feed-image.example.com"),
            SafetyDecision::Quarantine("broad-media-domain")
        );
        assert_eq!(
            classify_domain_payload("cdn.adserver.example.com"),
            SafetyDecision::Keep
        );
    }

    #[test]
    fn quarantine_report_omits_volatile_upstream_line_numbers() {
        let record = QuarantineRecord {
            source: "source.list".to_string(),
            line: 42,
            candidate: "DOMAIN,media.example".to_string(),
            reason: "broad-media-domain".to_string(),
            risk: RiskClass::BroadMedia,
        };
        let json = serde_json::to_string(&record).unwrap();
        assert!(!json.contains("line"));
        assert!(json.contains("broad-media-domain"));
    }

    #[test]
    fn overlapping_protected_ip_network_is_quarantined() {
        let safety = SafetyPolicy::from_lines(["IP-CIDR,192.0.2.0/24"]);
        let rule = SurgeRule::parse("IP-CIDR,192.0.2.128/25").unwrap();

        assert_eq!(
            safety.decision(&rule),
            SafetyDecision::Quarantine("protected-domain-intersection")
        );
    }

    #[test]
    fn sensitive_services_exclude_processing_without_granting_network_access() {
        let safety = SafetyPolicy::from_lines(std::iter::empty::<&str>());
        for request in [
            r"^https:\/\/api\.mch\.weixin\.qq\.com/pay _ reject",
            r"^https?://(?:api|api2)\.mch\.weixin\.qq\.com/v3 _ reject",
            r"^https://(?:api|api2)\.mch\.weixin\.qq\.com:8443/v3 _ reject",
            r"^https://(?:api|api2)\.mch\.weixin\.qq\.com:8\d{3}/v3 _ reject",
            r#"Login = type=http-response,pattern="^https://SECURE\.LOGIN\.GOV/authorize",script-path=https://example.test/script.js"#,
            r"http-request ^https://mybank\.icbc\.com\.cn:8443/user header-del X-Demo",
            r"^https://.*\.bitwarden\.eu/api data=empty",
        ] {
            assert_eq!(
                safety.functional_decision(request),
                SafetyDecision::Quarantine("sensitive-service-interception"),
                "{request}"
            );
        }
        for request in [
            r"^https://telemetry\.bitwarden\.eu/event _ reject",
            r"^https://secure\.login\.gov\.example\.test/path _ reject",
            r#"Safe = type=http-request,pattern=^https://example\.test/path,script-path=https://secure.login.gov/demo.js"#,
        ] {
            assert_eq!(
                safety.functional_decision(request),
                SafetyDecision::Keep,
                "{request}"
            );
        }
        assert!(!super::sensitive_request(
            r"^https://(?:api|api2)\.mch\.weixin\.qq\.com\.test:8443/pay _ reject"
        ));
        for host in [
            "secure.login.gov",
            "secure.login.gov.example.test",
            "telemetry.bitwarden.eu",
        ] {
            let rule = SurgeRule::parse(&format!("DOMAIN,{host},REJECT-DROP")).unwrap();
            assert_eq!(safety.decision(&rule), SafetyDecision::Keep);
        }
    }

    #[test]
    fn functional_matching_uses_request_pattern_not_script_download_url() {
        let safety = SafetyPolicy::from_lines(["DOMAIN-SUFFIX,githubusercontent.com"]);

        assert_eq!(
            safety.functional_decision(
                r#"x = type=http-response,pattern=^https://raw\.githubusercontent\.com/media,script-path=https://example.test/a.js"#
            ),
            SafetyDecision::Quarantine("protected-functional-intersection")
        );
        assert_eq!(
            safety.functional_decision(
                r#"x = type=http-response,pattern=^https://ads.example.test/feed,script-path=https://raw.githubusercontent.com/a.js"#
            ),
            SafetyDecision::Keep
        );
    }

    #[test]
    fn protected_media_subdomain_url_regex_is_quarantined() {
        let safety = SafetyPolicy::from_lines(["DOMAIN-SUFFIX,googlevideo.com"]);
        let rule = SurgeRule::parse(
            r#"URL-REGEX,^https://r[0-9]+---sn.*\.googlevideo\.com/videoplayback,REJECT"#,
        )
        .unwrap();

        assert_eq!(
            safety.decision(&rule),
            SafetyDecision::Quarantine("protected-domain-intersection")
        );
    }

    #[test]
    fn mitm_host_must_be_referenced_by_a_kept_request_pattern() {
        let safety = SafetyPolicy::from_lines(["DOMAIN-SUFFIX,github.com"]);
        let patterns = vec![
            r#"x = type=http-response,pattern=^https://api\.ads\.example/feed,script-path=https://github.com/script.js"#.to_string(),
        ];

        assert!(safety.hostname_is_referenced("*.ads.example", &patterns));
        assert!(!safety.hostname_is_referenced("baidu.com", &patterns));
        assert!(!safety.hostname_is_referenced("github.com", &patterns));
    }

    #[test]
    fn protected_host_checks_use_dns_label_boundaries_and_wildcards() {
        let safety = SafetyPolicy::from_lines(["DOMAIN-SUFFIX,googlevideo.com"]);

        let unrelated =
            SurgeRule::parse(r#"URL-REGEX,^https://notgooglevideo\.com/ads,REJECT"#).unwrap();
        assert_eq!(safety.decision(&unrelated), SafetyDecision::Keep);

        let protected = SurgeRule::parse(r#"DOMAIN-WILDCARD,r*.googlevideo.com,REJECT"#).unwrap();
        assert_eq!(
            safety.decision(&protected),
            SafetyDecision::Quarantine("protected-domain-intersection")
        );
    }

    #[test]
    fn script_url_cannot_hide_a_broad_media_request() {
        let safety = SafetyPolicy::default();
        assert_eq!(
            safety.functional_decision(
                r#"x = type=http-response,pattern=^https://cdn.example.test/a{1,4}\.(png|webp)$,script-path=https://scripts.example/ads/remove.js"#
            ),
            SafetyDecision::Quarantine("broad-media-match")
        );
    }

    #[test]
    fn mitm_reference_uses_hostname_boundaries() {
        let safety = SafetyPolicy::default();
        let functions = vec![
            r#"x = type=http-response,pattern=^https://notads\.example/path,script-path=https://example.test/x.js"#.to_string(),
        ];

        assert!(!safety.hostname_is_referenced("*.ads.example", &functions));
    }

    #[test]
    fn literal_request_hosts_do_not_cross_retain_sibling_or_public_suffix_hosts() {
        let safety = SafetyPolicy::default();
        let functions = vec![
            r#"x = type=http-response,pattern=^https://api\.example\.com/feed,script-path=https://scripts.example/x.js"#.to_string(),
            r#"^https://api\.service\.com\.cn/path _ reject"#.to_string(),
        ];

        assert!(safety.hostname_is_referenced("api.example.com", &functions));
        assert!(!safety.hostname_is_referenced("telemetry.example.com", &functions));
        assert!(safety.hostname_is_referenced("api.service.com.cn", &functions));
        assert!(!safety.hostname_is_referenced("other.service.com.cn", &functions));
        assert!(!safety.hostname_is_referenced("scripts.example", &functions));
    }

    #[test]
    fn functional_safety_uses_the_actual_matcher_not_embedded_pattern_text() {
        let safety = SafetyPolicy::from_lines(["DOMAIN-SUFFIX,protected.test"]);
        let script = r#"x = type=http-response, argument="pattern=^https://ordinary\.test/ads", Pattern = ^https://protected\.test/feed, script-path=https://example.test/a.js"#;
        let map_local = r#"^https://protected\.test/feed data-type=text data="pattern=^https://ordinary\.test/ads""#;
        for line in [script, map_local] {
            assert_eq!(
                safety.functional_decision(line),
                SafetyDecision::Quarantine("protected-functional-intersection")
            );
        }

        let valid = r#"x = type=http-response, argument="pattern=^https://unrelated\.test/ads", Pattern = ^https://ordinary\.test/ads, script-path=https://example.test/a.js"#;
        let references = [valid.to_string()];
        assert!(safety.hostname_is_referenced("ordinary.test", &references));
        assert!(!safety.hostname_is_referenced("unrelated.test", &references));
    }

    #[test]
    fn plain_http_does_not_justify_https_interception() {
        let safety = SafetyPolicy::default();
        let http_only = [r"^http:\/\/api\.example\.test/ads _ reject".to_string()];
        assert!(!safety.hostname_is_referenced("api.example.test", &http_only));
        let both = [r"^https?://api\.example\.test/ads _ reject".to_string()];
        assert!(safety.hostname_is_referenced("api.example.test", &both));
        let alternatives = [
            r"^http://api\.example\.test/ads|^https://api\.example\.test/ads _ reject".to_string(),
        ];
        assert!(safety.hostname_is_referenced("api.example.test", &alternatives));
    }

    #[test]
    fn wildcard_mitm_hosts_refine_only_for_proven_literal_requests() {
        let safety = SafetyPolicy::default();
        let wildcard = vec!["*.example.com".to_string()];
        let literal = vec![r#"^https://api\.example\.com/feed _ reject"#.to_string()];
        let complex = vec![r#"^https://api[0-9]+\.example\.com/feed _ reject"#.to_string()];

        assert_eq!(
            safety.refine_mitm_hosts(&wildcard, &SafetyPolicy::functional_host_patterns(&literal)),
            vec!["api.example.com"]
        );
        assert_eq!(
            safety.refine_mitm_hosts(&wildcard, &SafetyPolicy::functional_host_patterns(&complex)),
            wildcard
        );
        assert!(safety.hostname_is_referenced("api.example.com", &literal));
    }

    #[test]
    fn literal_escaped_slashes_still_filter_sibling_hosts() {
        let safety = SafetyPolicy::default();
        let functions = vec![r#"^https?:\/\/api\.example\.test/path _ reject"#.to_string()];

        assert!(safety.hostname_is_referenced("api.example.test", &functions));
        assert!(!safety.hostname_is_referenced("telemetry.example.test", &functions));
    }

    #[test]
    fn narrowed_authority_character_class_preserves_host_fallback_and_safety() {
        let broad = vec![r#"^https?://.*\.example\.test/ads _ reject"#.to_string()];
        let narrowed =
            vec![r#"^https?://[^\x2f\x3f\x23]*\.example\.test/ads _ reject"#.to_string()];

        assert_eq!(
            SafetyPolicy::functional_host_patterns(&broad),
            SafetyPolicy::functional_host_patterns(&narrowed)
        );
        assert_eq!(
            SafetyPolicy::default().functional_decision(&narrowed[0]),
            SafetyDecision::Keep
        );
    }

    #[test]
    fn runtime_refinement_does_not_activate_previously_unclassified_sources() {
        let source = r"^https?://[^/]+\.example\.test/ads _ reject";
        assert!(matches!(
            SafetyPolicy::default().functional_decision(source),
            SafetyDecision::Quarantine(_)
        ));
    }

    #[test]
    fn precise_references_do_not_activate_a_new_broad_mitm_glob() {
        let patterns = SafetyPolicy::functional_host_patterns(&[
            r"^https://api\.ximalaya\.com/ads _ reject".to_string(),
        ]);
        assert!(
            !SafetyPolicy::default().hostname_is_referenced_by_patterns("*.xima*.*", &patterns)
        );
        assert!(
            SafetyPolicy::default().hostname_is_referenced_by_patterns("*.ximalaya.com", &patterns)
        );
    }

    #[test]
    fn wildcard_reference_matching_handles_internal_stars_and_question_marks() {
        let safety = SafetyPolicy::default();
        let patterns = SafetyPolicy::functional_host_patterns(&[
            r"^https://api\.example\.test/ads _ reject".to_string(),
            r"^https://api1\.example\.test/ads _ reject".to_string(),
        ]);

        assert!(safety.hostname_is_referenced_by_patterns("api*.example.test", &patterns));
        assert!(safety.hostname_is_referenced_by_patterns("api?.example.test", &patterns));
    }

    #[test]
    fn indexed_mitm_matching_keeps_exact_wildcard_and_fallback_behavior() {
        let safety = SafetyPolicy::default();
        let patterns = SafetyPolicy::functional_host_patterns(&[
            r"^https://api\.example\.test/ads _ reject".to_string(),
            r"^https://img\.example\.test/ads _ reject".to_string(),
            r"^https://api[0-9]+\.other\.test/ads _ reject".to_string(),
        ]);
        assert!(safety.hostname_is_referenced_by_patterns("API.example.test", &patterns));
        assert!(!safety.hostname_is_referenced_by_patterns("missing.example.test", &patterns));
        assert!(safety.hostname_is_referenced_by_patterns("*.example.test:443", &patterns));
        assert!(safety.hostname_is_referenced_by_patterns("*.other.test", &patterns));
        assert_eq!(
            safety.refine_mitm_hosts(&["*.example.test:443".to_string()], &patterns),
            vec!["api.example.test:443", "img.example.test:443"]
        );
    }

    #[test]
    fn mitm_ports_and_exclusions_are_preserved_for_reference_filtering() {
        let safety = SafetyPolicy::from_lines(["DOMAIN-SUFFIX,protected.test"]);
        let patterns = SafetyPolicy::functional_host_patterns(&[
            r"^https://api\.example\.test/ads _ reject".to_string(),
        ]);

        assert!(safety.hostname_is_referenced_by_patterns("*.example.test:443", &patterns));
        assert_eq!(
            safety.refine_mitm_hosts(&["*.example.test:443".to_string()], &patterns),
            vec!["api.example.test:443"]
        );
        assert!(safety.hostname_is_referenced_by_patterns("-protected.test", &[]));
        assert_eq!(
            safety.refine_mitm_hosts(&["-protected.test".to_string()], &[]),
            vec!["-protected.test"]
        );
    }

    #[test]
    fn hostless_and_malformed_cross_site_rewrites_are_quarantined() {
        for pattern in [
            r"^https?:\/\/[^(apple|10010)]+\.(com|cn)\/(a|A)d(s|v)?",
            r"^(https?://)?([a-z0-9-]+\.)+[a-z]{2,}/wp-json/.+",
        ] {
            assert_eq!(
                classify_functional_url(pattern),
                SafetyDecision::Quarantine("broad-cross-site-rewrite")
            );
        }
        assert_eq!(
            classify_functional_url(r"^https://ads\.example\.com/banner"),
            SafetyDecision::Keep
        );
        assert_eq!(
            classify_functional_url(r"^https?://.*/yyting/advertclient/ClientAdvertList.action"),
            SafetyDecision::Quarantine("broad-cross-site-rewrite")
        );
        assert_eq!(
            classify_functional_url(
                r"^https?://dapis\.mting\.info/yyting/advertclient/ClientAdvertList.action"
            ),
            SafetyDecision::Keep
        );
    }

    #[test]
    fn apple_critical_host_matching_catches_broad_patterns() {
        assert!(apple_host_pattern_is_critical("account.apple.com"));
        assert!(apple_host_pattern_is_critical("*.icloud.com"));
        assert!(apple_host_pattern_is_critical("*.apple.com"));
        assert!(apple_host_pattern_is_critical("proxy.safebrowsing.apple"));
        assert!(apple_host_pattern_is_critical("token.safebrowsing.apple"));
        assert!(!apple_host_pattern_is_critical("apple.example"));
        assert!(!apple_host_pattern_is_critical("weatherkit.apple.com"));
    }

    #[test]
    fn documented_apple_services_share_block_and_mitm_protection() {
        let safety = SafetyPolicy::from_lines(std::iter::empty::<&str>());
        for host in [
            "api.push.apple.com",
            "your-app.apps.apple.com",
            "updates.apps-marketplace.apple.com",
            "device.appattest.apple.com",
            "captive.apple.com",
            "albert.apple.com",
            "gdmf.apple.com",
            "swcdn.apple.com",
            "apple-relay.apple.com",
            "doh.dns.apple.com",
            "ocsp.digicert.cn",
        ] {
            let rule = SurgeRule::parse(&format!("DOMAIN,{host},REJECT")).unwrap();
            assert_ne!(safety.decision(&rule), SafetyDecision::Keep, "{host}");
            assert!(apple_host_pattern_is_critical(host), "{host}");
        }
        for host in ["api-adservices.apple.com", "iadsdk.apple.com"] {
            let rule = SurgeRule::parse(&format!("DOMAIN,{host},REJECT")).unwrap();
            assert_eq!(safety.decision(&rule), SafetyDecision::Keep);
            assert!(!apple_host_pattern_is_critical(host));
        }
    }

    #[test]
    fn whole_bilibili_playurl_reject_is_quarantined() {
        let rule = SurgeRule::parse(
            r"URL-REGEX,^https?://api\.bilibili\.com/pgc/player/(api|web)/playurl\?,REJECT",
        )
        .unwrap();

        assert_eq!(
            SafetyPolicy::default().decision(&rule),
            SafetyDecision::Quarantine("broad-media-match")
        );
    }

    #[test]
    fn empty_maplocal_for_bilibili_playurl_is_quarantined() {
        let map_local = r#"^https?://api\.bili(bili\.com|api\.net)/pgc/player/(api|web)/playurl\? data-type=text data="" status-code=200"#;

        assert_eq!(
            SafetyPolicy::default().functional_decision(map_local),
            SafetyDecision::Quarantine("broad-media-match")
        );
    }

    #[test]
    fn whole_bilibili_playurl_rewrite_reject_is_quarantined() {
        let rewrite = r#"^https?://api\.bilibili\.com/pgc/player/api/playurl\? - ReJeCt-DROP"#;

        assert_eq!(
            SafetyPolicy::default().functional_decision(rewrite),
            SafetyDecision::Quarantine("broad-media-match")
        );
    }

    #[test]
    fn non_reject_bilibili_playurl_redirect_is_kept() {
        let redirect = r#"^https?://api\.bilibili\.com/pgc/player/api/playurl\? https://api.bilibili.com/pgc/player/api/playurl 302"#;

        assert_eq!(
            SafetyPolicy::default().functional_decision(redirect),
            SafetyDecision::Keep
        );
    }

    #[test]
    fn non_destructive_bilibili_playurl_response_script_is_kept() {
        let script = r#"BiliBili.PlayURL.response = type=http-response, pattern=^https?://api\.bilibili\.com/pgc/player/api/playurl\?, script-path=https://example.test/response.js"#;

        assert_eq!(
            SafetyPolicy::default().functional_decision(script),
            SafetyDecision::Keep
        );
    }

    #[test]
    fn official_bilibili_adblock_playurl_response_script_is_kept() {
        let script = r#"📺 BiliBili.ADBlock.playurl.response.grpc = type=http-response, pattern=^https?:\\/\\/(grpc|app)\\.bili(bili\\.com|api\\.net)\\/bilibili\\.app\\.playurl\\.v1\\.PlayURL\\/PlayView$, requires-body=1, binary-body-mode=1, engine=webview, script-path=https://github.com/Biliverse/ADBlock/releases/download/v0.7.5/response.bundle.js"#;

        assert_eq!(
            SafetyPolicy::default().functional_decision(script),
            SafetyDecision::Keep
        );
    }
}
