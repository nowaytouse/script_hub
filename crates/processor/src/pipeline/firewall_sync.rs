use super::helper_hosts::crush_cloud;
use super::source_registry::VENDORS;
mod native;
mod portable;
use once_cell::sync::Lazy;
use portable::Zones;
use regex::Regex;
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::Path;

static VERSION_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"#!version=.*").unwrap());

// A port alone must not block web, DNS, Bilibili live chat or Apple/LAN services.
// Endpoint-specific threat rules still apply.
const PROTECTED_SERVICE_PORTS: &[u16] = &[
    53, 80, 443, 548, 853, 2245, 3283, 4659, 5223, 5353, 5900, 6000, 7000, 9100, 9418,
];

fn is_protected_service_port(rule: &str) -> bool {
    let mut fields = rule.split(',').map(str::trim);
    if !matches!(fields.next(), Some("DEST-PORT" | "SRC-PORT" | "IN-PORT")) {
        return false;
    }
    let Some(port) = fields.next() else {
        return false;
    };
    let (start, end) = port.split_once('-').unwrap_or((port, port));
    match (start.parse::<u16>(), end.parse::<u16>()) {
        (Ok(start), Ok(end)) => PROTECTED_SERVICE_PORTS
            .iter()
            .any(|port| (start..=end).contains(port)),
        _ => false,
    }
}

pub fn read_port_rules(path: &Path) -> Result<Vec<String>, String> {
    let source_content = fs::read_to_string(path)
        .map_err(|error| format!("cannot read port rules {}: {error}", path.display()))?;
    let mut port_rules = Vec::new();

    for (index, line) in source_content.lines().enumerate() {
        let cleaned = crate::strip_inline_comment(line);
        let trimmed = cleaned.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let rule = crate::promax::rule::SurgeRule::parse(trimmed)
            .map_err(|error| format!("invalid port rule at line {}: {error}", index + 1))?;
        if !matches!(
            rule.kind,
            crate::promax::rule::RuleKind::DestPort
                | crate::promax::rule::RuleKind::SrcPort
                | crate::promax::rule::RuleKind::InPort
        ) || !matches!(
            rule.policy.as_deref(),
            Some("REJECT" | "REJECT-DROP" | "REJECT-NO-DROP")
        ) || !rule.options.is_empty()
            || rule
                .payload
                .split('-')
                .any(|port| port.parse::<u16>() == Ok(0))
        {
            return Err(format!(
                "invalid port rule at line {}: {trimmed}",
                index + 1
            ));
        }
        let rendered = rule.render_module("REJECT");
        if is_protected_service_port(&rendered) {
            println!("\x1b[0;34m[INFO]\x1b[0m   Protected service port omitted: {rendered}");
        } else {
            port_rules.push(rendered);
        }
    }
    port_rules.sort();
    port_rules.dedup();

    if port_rules.is_empty() {
        return Err(format!("no port rules found in {}", path.display()));
    }
    Ok(port_rules)
}

pub fn sync_ports(ports_source: &str, firewall_modules: &[&str], execute: bool, version_str: &str) {
    println!("--- Firewall Port Sync (English Script Interface) ---");
    let port_rules = match read_port_rules(Path::new(ports_source)) {
        Ok(rules) => rules,
        Err(error) => {
            println!("\x1b[0;31m[ERROR]\x1b[0m {error}");
            return;
        }
    };

    println!(
        "\x1b[0;34m[INFO]\x1b[0m Extracted {} valid rules from source.",
        port_rules.len()
    );

    let mut managed_keys = HashSet::new();
    for rule in &port_rules {
        let mut fields = rule.split(',');
        if let (Some(rule_type), Some(port)) = (fields.next(), fields.next()) {
            let key = format!(
                "{},{}",
                rule_type.trim().to_uppercase(),
                port.trim().to_uppercase()
            );
            managed_keys.insert(key);
        }
    }

    for module_path_str in firewall_modules {
        let module_path = Path::new(module_path_str);
        if !module_path.exists() {
            println!(
                "\x1b[0;33m[WARN]\x1b[0m Firewall module not found: {}",
                module_path_str
            );
            continue;
        }

        let module_content = match fs::read_to_string(module_path) {
            Ok(c) => c,
            Err(_) => continue,
        };

        let mut new_module_content = Vec::new();
        let start_marker = "# --- SYNCED PORT RULES START ---";
        let end_marker = "# --- SYNCED PORT RULES END ---";
        let has_markers =
            module_content.contains(start_marker) && module_content.contains(end_marker);
        let mut skip = false;
        let mut in_rule_section = false;
        let mut inserted = false;

        for line in module_content.lines() {
            let stripped = line.trim();
            if stripped.starts_with('[') && stripped.ends_with(']') {
                in_rule_section = stripped.eq_ignore_ascii_case("[rule]");
            }

            if in_rule_section && !has_markers && !inserted {
                new_module_content.push(line.to_string());
                new_module_content.push(start_marker.to_string());
                new_module_content.push("# Automated update from ports source".to_string());
                new_module_content.extend(port_rules.iter().cloned());
                new_module_content.push(end_marker.to_string());
                inserted = true;
                continue;
            }

            if line.contains(start_marker) {
                new_module_content.push(line.to_string());
                new_module_content.push("# Automated update from ports source".to_string());

                new_module_content.extend(port_rules.iter().cloned());
                skip = true;
                continue;
            }

            if line.contains(end_marker) {
                skip = false;
                new_module_content.push(line.to_string());
                continue;
            }

            if !skip {
                if in_rule_section && is_protected_service_port(stripped) {
                    continue;
                }
                if in_rule_section && !stripped.is_empty() && !stripped.starts_with('#') {
                    let mut fields = stripped.split(',');
                    if let (Some(rule_type), Some(port)) = (fields.next(), fields.next()) {
                        let key = format!(
                            "{},{}",
                            rule_type.trim().to_uppercase(),
                            port.trim().to_uppercase()
                        );
                        if managed_keys.contains(&key) {
                            continue;
                        }
                    }
                }
                new_module_content.push(line.to_string());
            }
        }

        if !inserted && !has_markers {
            new_module_content.push(String::new());
            new_module_content.push("[Rule]".to_string());
            new_module_content.push(start_marker.to_string());
            new_module_content.push("# Automated update from ports source".to_string());
            new_module_content.extend(port_rules.iter().cloned());
            new_module_content.push(end_marker.to_string());
        }

        let mut final_content = new_module_content.join("\n");
        if !final_content.ends_with('\n') {
            final_content.push('\n');
        }

        let file_name = module_path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();

        if execute {
            let new_version = format!("#!version={}", version_str);
            final_content = VERSION_RE
                .replace_all(&final_content, new_version.as_str())
                .to_string();
            let success = crate::safe_write_file_internal(module_path, &final_content, true);
            if success {
                println!(
                    "\x1b[0;32m[✓]\x1b[0m Firewall module updated successfully: {}",
                    file_name
                );
            }
        } else {
            println!(
                "\x1b[0;34m[INFO]\x1b[0m Dry Run: Use execute=true to apply changes to {}.",
                file_name
            );
        }
    }
}

// Only local namespaces and exact vendor-documented LAN management names.
// Never derive system-DNS exceptions from public service routing lists.
const LOCAL_SYSTEM_DNS_HOSTS: &[&str] = &[
    "localhost",
    "*.localhost",
    "local",
    "*.local",
    "*.lan",
    "lan",
    "home.arpa",
    "*.home.arpa",
    "localdomain",
    "*.localdomain",
    "internal",
    "*.internal",
    "*.127.in-addr.arpa",
    "*.d.f.ip6.arpa",
    "*.8.e.f.ip6.arpa",
    "*.9.e.f.ip6.arpa",
    "*.a.e.f.ip6.arpa",
    "*.b.e.f.ip6.arpa",
    "router.asus.com",
    "router.synology.com",
    "www.asusrouter.com",
    "expertwifi.net",
    "my.keenetic.net",
    "routerlogin.com",
    "routerlogin.net",
    "www.routerlogin.com",
    "www.routerlogin.net",
    "orbilogin.com",
    "orbilogin.net",
    "www.orbilogin.com",
    "www.orbilogin.net",
    // NETGEAR range extender setup: https://kb.netgear.com/29746/
    "mywifiext",
    "www.mywifiext.net",
    "www.mywifiext.com",
    "aplogin.com",
    "aplogin.net",
    "miwifi.com",
    "www.miwifi.com",
    "tplogin.cn",
    "tplinkwifi.net",
    "tplinkap.net",
    "tplinkdeco.net",
    "tplinkmifi.net",
    "tplinkmodem.net",
    "tplinkplc.net",
    "tplinkrepeater.net",
    "fritz.box",
    // https://uk.fritz.com/service/knowledge-base/dok/FRITZ-Box-3490/412_Opening-the-user-interface-of-FRITZ-Repeater/
    "fritz.repeater",
    // https://uk.fritz.com/service/knowledge-base/dok/FRITZ-Box-3490/1189_Opening-the-FRITZ-Powerline-user-interface/
    "fritz.powerline",
    "melogin.cn",
    "falogin.cn",
    "tendawifi.com",
];

pub(crate) const ALIDNS_DOH_HOST: &str = "dns.alidns.com";
// 18Bit routes its DoH hostname dynamically. AliDNS resolves it, never impersonates it.
pub(crate) const BIT18_DOH_HOST: &str = "doh.18bit.cn";
pub(crate) const ALIDNS_DOH_BOOTSTRAP: &str =
    "223.5.5.5, 223.6.6.6, 2400:3200::1, 2400:3200:baba::1";

// Exact public resolver bootstrap addresses. These never select a DNS provider.
// https://www.alidns.com/
// https://developers.cloudflare.com/1.1.1.1/ip-addresses/
// https://developers.google.com/speed/public-dns/docs/using
// https://quad9.net/service/service-addresses-and-features/
// https://adguard-dns.io/en/public-dns.html
pub(crate) const PUBLIC_DOH_BOOTSTRAPS: &[(&str, &str)] = &[
    (ALIDNS_DOH_HOST, ALIDNS_DOH_BOOTSTRAP),
    (
        "cloudflare-dns.com",
        "1.1.1.1, 1.0.0.1, 2606:4700:4700::1111, 2606:4700:4700::1001",
    ),
    (
        "security.cloudflare-dns.com",
        "1.1.1.2, 1.0.0.2, 2606:4700:4700::1112, 2606:4700:4700::1002",
    ),
    (
        "family.cloudflare-dns.com",
        "1.1.1.3, 1.0.0.3, 2606:4700:4700::1113, 2606:4700:4700::1003",
    ),
    (
        "dns.google",
        "8.8.8.8, 8.8.4.4, 2001:4860:4860::8888, 2001:4860:4860::8844",
    ),
    (
        "dns.quad9.net",
        "9.9.9.9, 149.112.112.112, 2620:fe::fe, 2620:fe::9",
    ),
    (
        "dns10.quad9.net",
        "9.9.9.10, 149.112.112.10, 2620:fe::10, 2620:fe::fe:10",
    ),
    (
        "dns11.quad9.net",
        "9.9.9.11, 149.112.112.11, 2620:fe::11, 2620:fe::fe:11",
    ),
    (
        "dns12.quad9.net",
        "9.9.9.12, 149.112.112.12, 2620:fe::12, 2620:fe::fe:12",
    ),
    (
        "dns.adguard-dns.com",
        "94.140.14.14, 94.140.15.15, 2a10:50c0::ad1:ff, 2a10:50c0::ad2:ff",
    ),
    (
        "unfiltered.adguard-dns.com",
        "94.140.14.140, 94.140.14.141, 2a10:50c0::1:ff, 2a10:50c0::2:ff",
    ),
    (
        "family.adguard-dns.com",
        "94.140.14.15, 94.140.15.16, 2a10:50c0::bad1:ff, 2a10:50c0::bad2:ff",
    ),
    // https://docs.controld.com/docs/control-d-ip-ranges
    (
        "freedns.controld.com",
        "76.76.2.11, 76.76.10.11, 2606:1a40::11, 2606:1a40:1::11",
    ),
    // The short alias is the direct service, separate from the CDN-backed doh.dns.sb.
    // https://dns.sb/doh/
    ("doh.sb", "185.222.222.222, 45.11.45.11, 2a09::, 2a11::"),
    // https://joindns4.eu/for-public
    (
        "unfiltered.joindns4.eu",
        "86.54.11.100, 86.54.11.200, 2a13:1001::86:54:11:100, 2a13:1001::86:54:11:200",
    ),
    (
        "protective.joindns4.eu",
        "86.54.11.1, 86.54.11.201, 2a13:1001::86:54:11:1, 2a13:1001::86:54:11:201",
    ),
    // https://www.cira.ca/en/canadian-shield/configure/summary-cira-canadian-shield-dns-resolver-addresses/
    (
        "private.canadianshield.cira.ca",
        "149.112.121.10, 149.112.122.10, 2620:10a:80bb::10, 2620:10a:80bc::10",
    ),
    (
        "protected.canadianshield.cira.ca",
        "149.112.121.20, 149.112.122.20, 2620:10a:80bb::20, 2620:10a:80bc::20",
    ),
    (
        "family.canadianshield.cira.ca",
        "149.112.121.30, 149.112.122.30, 2620:10a:80bb::30, 2620:10a:80bc::30",
    ),
    // https://www.nic.cz/en/domains/tools/odvr/
    (
        "odvr.nic.cz",
        "193.17.47.1, 185.43.135.1, 2001:148f:ffff::1, 2001:148f:fffe::1",
    ),
    // https://blog.uncensoreddns.org/dns-servers/
    (
        "anycast.uncensoreddns.org",
        "91.239.100.100, 2001:67c:28a4::",
    ),
    (
        "unicast.uncensoreddns.org",
        "89.233.43.71, 2a01:3a0:53:53::",
    ),
    // https://forums.he.net/index.php?topic=3996.0
    ("ordns.he.net", "74.82.42.42, 2001:470:20::2"),
    // https://blogs.cisco.com/security/cisco-interop-discovery-of-designated-resolvers-protocol-implemented
    ("doh.opendns.com", "146.112.41.2, 2620:119:fc::2"),
];
const ENCRYPTED_DNS_MITM_EXCLUSIONS: &[&str] = &[
    BIT18_DOH_HOST,
    // DNSPod's provider hostnames are resolved dynamically as recommended by its operator.
    "dot.pub",
    "dns.pub",
    "dot.360.cn",
    // Old Helper profiles may still select these endpoints; exempt them without adding resolvers.
    "adblock.dns.mullvad.net",
    "dns.digitale-gesellschaft.ch",
    "doh.applied-privacy.net",
    "doh.dns.sb",
    "doh.ffmuc.net",
    "doh.libredns.gr",
];

pub(crate) const HELPER_SURGE_FILE: &str = "🌟 AdBlock Helper .sgmodule";
pub(crate) const SYSTEM_SET: &str = "rulesets/AdBlockHelper/LocalDNS.list";
const SYSTEM_SET_KEY: &str = "RULE-SET:https://cdn.jsdelivr.net/gh/nowaytouse/script_hub@master/rulesets/AdBlockHelper/LocalDNS.list";
const SYSTEM_SET_RAW_KEY: &str = "RULE-SET:https://raw.githubusercontent.com/nowaytouse/script_hub/master/rulesets/AdBlockHelper/LocalDNS.list";

const DNS_CDN: &str =
    "RULE-SET:https://cdn.jsdelivr.net/gh/nowaytouse/script_hub@master/rulesets/AdBlockHelper/";
const DNS_RAW: &str = "RULE-SET:https://raw.githubusercontent.com/nowaytouse/script_hub/master/rulesets/AdBlockHelper/";
#[cfg(feature = "gui")]
pub(crate) const ALIDNS_DOH: &str = "https://dns.alidns.com/dns-query";
#[cfg(feature = "gui")]
pub(crate) const CLOUDFLARE_DOH: &str = "https://cloudflare-dns.com/dns-query";
// Exact exceptions only. The published 18Bit feed list is historical, not the live policy:
// https://www.18bit.cn/pr/dns-ad-list.html
pub(crate) const BIT18_COMPAT_HOSTS: &[&str] = &[
    // Weibo sign-in compatibility; timeouts alone do not establish blocking.
    "login.sina.com.cn",
    "login.weibo.cn",
    "passport.weibo.cn",
    "passport.weibo.com",
    // Hub-protected endpoints returning 0.0.0.0 from 18Bit, public A records from AliDNS.
    "app-monitor.ele.me", // Taobao Shanguo login
    "api.installer.xiaomi.com",
    "auth.be.sec.miui.com",
];
pub(crate) const BIT18_DOH: &str = "https://doh.18bit.cn/dns-query";
const UNIFIED_MODE: &str = r#"#!REQUIREMENT "'{{{DNSMode}}}'!='Vendor'""#;
const VENDOR_MODE: &str = r#"#!REQUIREMENT "'{{{DNSMode}}}'=='Vendor'""#;
// Literal fallbacks for clients which only interpret individual Host keys.
// https://support.apple.com/en-us/101555
const APPLE_DNS_ZONES: &[&str] = &[
    "apple.com",
    "apple.com.cn",
    "icloud.com",
    "icloud.com.cn",
    "mzstatic.com",
    "cdn-apple.com",
];
const ALIDNS_RESOLVER: &str = "server:https://dns.alidns.com/dns-query";
// Keep the media exceptions scoped to the reviewed zone and image hosts.
const BILI_MCDN: &str = "mcdn.bilivideo.cn";
const BILI_IMAGE_HOSTS: &[&str] = &["i0.hdslb.com", "i1.hdslb.com", "i2.hdslb.com"];

pub(crate) fn is_apple_alidns_binding(host: &str, resolver: &str) -> bool {
    let zone = host.strip_prefix("*.").unwrap_or(host);
    resolver == ALIDNS_RESOLVER
        && (APPLE_DNS_ZONES.contains(&zone)
            || host == "*.apple"
            || matches!(
                zone,
                "apple-cloudkit.com"
                    | "apple-dns.net"
                    | "apple-livephotoskit.com"
                    | "apzones.com"
                    | "icloud-content.com"
            ))
}

pub(crate) fn is_helper_set_binding(key: &str, value: &str) -> bool {
    let direct = value == ALIDNS_RESOLVER;
    matches!(
        (key, value),
        (SYSTEM_SET_KEY | SYSTEM_SET_RAW_KEY, "server:system")
    ) || key
        .strip_prefix(DNS_CDN)
        .or_else(|| key.strip_prefix(DNS_RAW))
        .is_some_and(|name| match name {
            "AppleDNS.list" => value == ALIDNS_RESOLVER,
            "ChinaDNS.list" => direct,
            _ => VENDORS.iter().any(|v| {
                v.file == name
                    && (direct
                        || value
                            == format!(
                                "server:https://{}/dns-query",
                                DnsMode::Vendor.resolver(v.doh)
                            ))
            }),
        })
}

pub(super) fn system_hosts(shadowrocket: bool, upstream: &[String]) -> BTreeSet<&str> {
    LOCAL_SYSTEM_DNS_HOSTS
        .iter()
        .copied()
        .chain(upstream.iter().map(String::as_str))
        // Surge already resolves Bonjour names through the system.
        .filter(|host| shadowrocket || !matches!(*host, "local" | "*.local"))
        .collect()
}

fn render_system_set(upstream: &[String]) -> String {
    let names = system_hosts(false, upstream);
    let mut lines =
        vec!["# AdBlock Helper: system DNS for local names and reverse zones".to_owned()];
    lines.extend(super::helper_hosts::source_comments());
    let header = lines.len();
    for &name in &names {
        if let Some(apex) = name.strip_prefix("*.") {
            if names.contains(apex) {
                lines.push(format!("DOMAIN-SUFFIX,{apex}"));
            } else {
                lines.push(format!("DOMAIN-WILDCARD,{name}"));
            }
        } else if !names.contains(format!("*.{name}").as_str()) {
            lines.push(format!("DOMAIN,{name}"));
        }
    }
    lines.insert(1, format!("# Rules: {}", lines.len() - header));
    lines.push(String::new());
    lines.join("\n")
}

pub(super) const FIREWALL_SURGE_FILE: &str = "🔥 Firewall Port Blocker 🛡️🚫.sgmodule";
#[derive(Clone, Copy, PartialEq, Eq)]
enum HelperTarget {
    Surge,
    Shadowrocket,
    FlClash,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DnsMode {
    Unified,
    Vendor,
}

impl DnsMode {
    const ALL: [Self; 2] = [Self::Unified, Self::Vendor];

    // An upstream listed for bootstrapping is not automatically an approved
    // destination resolver. 360's security service uses threat intelligence.
    fn resolver(self, vendor: &'static str) -> &'static str {
        match (self, vendor) {
            (Self::Vendor, "doh.pub") => "doh.pub",
            _ => ALIDNS_DOH_HOST,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Unified => "Unified",
            Self::Vendor => "Vendor",
        }
    }
}

// Existing subscriptions retain a safe migration path, never a selectable mode.
pub(super) const RETIRED_RS: &str = "🌟 AdBlock Helper (18bit).sgmodule";
pub(crate) const VENDOR_RS: &str = "🌟 AdBlock Helper (Vendor).sgmodule";
const HELPER_OUTPUTS: &[(&str, &str, HelperTarget, DnsMode)] = &[
    (
        "surge/head_expanse",
        HELPER_SURGE_FILE,
        HelperTarget::Surge,
        DnsMode::Unified,
    ),
    (
        "shadowrocket/head_expanse",
        "🌟 AdBlock Helper .module",
        HelperTarget::Shadowrocket,
        DnsMode::Unified,
    ),
    (
        "shadowrocket/head_expanse",
        "🌟 AdBlock Helper (Vendor).module",
        HelperTarget::Shadowrocket,
        DnsMode::Vendor,
    ),
];

pub(super) const ALIDNS_SURGE_FILE: &str = "🔐 AliDNS DoH (Opt-In).sgmodule";
const ALIDNS_OUTPUTS: &[(&str, &str, bool)] = &[
    ("surge/head_expanse", ALIDNS_SURGE_FILE, false),
    (
        "shadowrocket/head_expanse",
        "🔐 AliDNS DoH (Opt-In).module",
        true,
    ),
];

// Keep exact endpoints ahead of provider sets. DNS never picks a traffic group.
pub(crate) fn sensitive_bindings() -> impl Iterator<Item = (&'static str, &'static str)> {
    use crate::promax::safety::{INTERNATIONAL_ENDPOINTS, MAINLAND_ENDPOINTS};
    MAINLAND_ENDPOINTS
        .iter()
        .map(|&host| (host, ALIDNS_DOH_HOST))
        .chain(
            INTERNATIONAL_ENDPOINTS
                .iter()
                .map(|&host| (host, "cloudflare-dns.com")),
        )
}

fn domestic_exceptions() -> impl Iterator<Item = &'static str> {
    BILI_IMAGE_HOSTS.iter().chain(BIT18_COMPAT_HOSTS).copied()
}

pub(crate) fn exact_dns_bindings() -> impl Iterator<Item = (&'static str, &'static str)> {
    sensitive_bindings().chain(domestic_exceptions().map(|host| (host, ALIDNS_DOH_HOST)))
}

pub(crate) fn regional_zones() -> impl Iterator<Item = &'static str> {
    APPLE_DNS_ZONES.iter().copied().chain([BILI_MCDN])
}

#[cfg(feature = "gui")]
pub(crate) use portable::mihomo_doh;

fn helper_sections(
    target: HelperTarget,
    upstream_hosts: &[String],
    split: &crush_cloud::Mapping,
) -> (Vec<String>, Vec<String>) {
    let shadowrocket = target == HelperTarget::Shadowrocket;
    let mut hosts = Vec::new();
    let mut exclusions = crate::promax::safety::apple_mitm_exclusions();
    if !shadowrocket {
        for (host, resolver) in sensitive_bindings() {
            hosts.push(format!("{host} = server:https://{resolver}/dns-query"));
            // Surge host-list exclusions are first-match. :0 covers all ports.
            exclusions.push(format!("-{host}:0"));
        }
    }
    if target == HelperTarget::Surge {
        hosts.push(format!("{SYSTEM_SET_KEY} = server:system"));
    }
    // FlClash RS reads literal Host keys from its generated variant.
    hosts.extend(
        system_hosts(shadowrocket, upstream_hosts)
            .into_iter()
            .map(|host| format!("{host} = server:system")),
    );
    hosts.extend(
        PUBLIC_DOH_BOOTSTRAPS
            .iter()
            .map(|(host, addresses)| format!("{host} = {addresses}")),
    );
    hosts.push(format!("{BIT18_DOH_HOST} = {ALIDNS_RESOLVER}"));
    hosts.push(format!("dns.nextdns.io = {ALIDNS_RESOLVER}"));
    // AliDNS itself has literal addresses above. Never ask a vendor to bootstrap itself.
    for host in VENDORS
        .iter()
        .map(|v| v.doh)
        .filter(|&h| h != ALIDNS_DOH_HOST)
    {
        hosts.push(format!("{host} = {ALIDNS_RESOLVER}"));
    }
    if !shadowrocket {
        hosts.extend(domestic_exceptions().map(|host| format!("{host} = {ALIDNS_RESOLVER}")));
    }
    for zone in regional_zones().filter(|zone| !shadowrocket || *zone != BILI_MCDN) {
        hosts.push(format!("{zone} = {ALIDNS_RESOLVER}"));
        hosts.push(format!("*.{zone} = {ALIDNS_RESOLVER}"));
    }
    hosts.push(split.host_line());
    const ASHNET_RESOLVER: &str = "yichuan.hongtizi.com";
    hosts.push(format!("{ASHNET_RESOLVER} = {ALIDNS_RESOLVER}"));
    hosts.push(format!(
        "*.silverleafglow.com = server:https://{ASHNET_RESOLVER}/dns-query"
    ));

    exclusions.push("-dns.nextdns.io".into());
    exclusions.extend(crate::promax::safety::game_mitm_exclusions());
    exclusions.extend(crate::promax::safety::login_mitm_exclusions());
    exclusions.extend(
        ENCRYPTED_DNS_MITM_EXCLUSIONS
            .iter()
            .copied()
            .chain(PUBLIC_DOH_BOOTSTRAPS.iter().map(|&(host, _)| host))
            .chain(VENDORS.iter().map(|v| v.doh))
            .chain([split.resolver.as_str(), ASHNET_RESOLVER])
            .map(|host| format!("-{host}")),
    );
    exclusions.sort_unstable();
    exclusions.dedup();
    (hosts, exclusions)
}

// User-supplied split DNS for Surge only; do not treat it as a general resolver.
const TNTBOOMS_HOSTS: &[&str] = &[
    "cdnhost.nexolinkapi.com = 36.248.14.174, 112.49.65.191",
    "*.tntbooms.com = server:https://cdn1.nexolinkapi.com:25985/0x3f,https://cdn2.nexolinkapi.com/0x3f,https://cdnhost.nexolinkapi.com:25985/0x3f,https://118.128.63.250/0x3f",
];

// iOS has host-based raw TCP, not the Mac request-keyword exceptions.
// Keep each General key unique: Surge merges module settings by key.
const IOS_EXTRAS: &str = r#"SYSTEM=='iOS' AND '{{{iOSExtras}}}'=='true'"#;
const IOS_GENERAL: &[&str] = &[
    "hijack-dns = %APPEND% 8.8.8.8:53, 8.8.4.4:53",
    "always-real-ip = %APPEND% *.srv.nintendo.net, *.stun.playstation.net, xbox.*.microsoft.com, *.xboxlive.com, dns.msftncsi.com, lancache.steamcontent.com",
    "always-raw-tcp-hosts = %APPEND% *.windowsupdate.com:80, *.steamcontent.com:80, *.dl.playstation.net:80, assets1.xboxlive.com:80, assets2.xboxlive.com:80, packagespc.xboxlive.com:80, xvcf1.xboxlive.com:80, xvcf2.xboxlive.com:80",
    "force-http-engine-hosts = %APPEND% router.com, www.router.com",
];
const ROUTER_SHORTCUT: &str =
    r"^http://(?:www\.)?router\.com(?::80)?/?$ http://{{{GATEWAY_ADDRESS}}} 302";

fn render_helper(
    target: HelperTarget,
    version: &str,
    upstream_hosts: &[String],
    split: &crush_cloud::Mapping,
    zones: &Zones,
    mode: DnsMode,
) -> String {
    let shadowrocket = target == HelperTarget::Shadowrocket;
    let (mut hosts, exclusions) = helper_sections(target, upstream_hosts, split);
    let name = if target == HelperTarget::Surge {
        "🌟 AdBlock Helper".to_owned()
    } else {
        zones.append(mode, &mut hosts);
        if target == HelperTarget::FlClash {
            hosts = portable::flclash_hosts(&hosts);
        }
        format!("🌟 AdBlock Helper · {}", mode.label())
    };
    let prefix = if shadowrocket { "[🚀SR] " } else { "" };
    let dns_description = match (target, mode) {
        (HelperTarget::Surge, _) => {
            "国内清单用 AliDNS，Vendor 模式下腾讯清单改用 DNSPod。旧 18bit 归入 Unified，不再读取自定义解析地址。Apple、B 站媒体使用 AliDNS。"
        }
        (_, DnsMode::Vendor) => {
            "Vendor：腾讯清单用 DNSPod，其余国内清单用 AliDNS。只启用一份 Helper。"
        }
        (_, DnsMode::Unified) => "Unified：国内清单用 AliDNS。只启用一份 Helper。",
    };
    let sensitive = match target {
        HelperTarget::Surge => {
            "敏感服务仅限核实主机，境内用 AliDNS，境外用 Cloudflare，排除 TLS 解密。"
        }
        HelperTarget::FlClash => "敏感服务仅限核实主机，境内用 AliDNS，境外用 Cloudflare。",
        HelperTarget::Shadowrocket => "",
    };
    let mut output = vec![
        format!("#!name={name}"),
        format!(
            "#!desc={prefix}保留全局 DNS 与分流。局域网名称及本地反查区交给系统 DNS，为常用 DoH 提供双栈引导地址；*.node.daacc.org 使用 Crush Cloud DoH，*.silverleafglow.com 使用 AshNet DoH。{dns_description}{sensitive}"
        ),
        "#!author=ScriptHub".to_string(),
        "#!category=『 🔝 Head Expanse › 首端扩域 』".to_string(),
        "#!tag=AdBlock, DNS, Apple Safety".to_string(),
        format!("#!version={version}"),
    ];
    if target == HelperTarget::Surge {
        output.push("#!arguments=DNSMode:Unified,iOSExtras:true".into());
        output.push(
            concat!(
                r"#!arguments-desc=DNSMode: Unified（默认） / Vendor。其他旧值按 Unified 处理。\n",
                r"Unified：国内清单用 AliDNS。Vendor：仅腾讯清单改用 DNSPod。\n",
                r"Apple、B 站 MCDN 和图文图片始终用 AliDNS。\n",
                r"iOSExtras：true（默认）/ false，仅 iOS。接管 Google DNS :53。\n",
                "兼容主机 STUN、Windows 联网检测与分片下载；http://router.com/ 打开网关。"
            )
            .into(),
        );
        let guarded = |line: &str| format!(r#"#!REQUIREMENT "{IOS_EXTRAS}" {line}"#);
        output.extend([String::new(), "[General]".into()]);
        output.extend(IOS_GENERAL.iter().map(|line| guarded(line)));
        output.extend([
            String::new(),
            "[URL Rewrite]".into(),
            guarded(ROUTER_SHORTCUT),
        ]);
    }
    output.extend([String::new(), "[Host]".to_string()]);
    if !upstream_hosts.is_empty() {
        output.extend(super::helper_hosts::source_comments());
    }
    output.push(format!(
        "# Reviewed Crush Cloud split DNS: {}",
        crush_cloud::SOURCE
    ));
    output.push("# AshNet split DNS: https://client.ash.do/downloads/ashnet-loon.lpx".into());
    if target == HelperTarget::Surge {
        output.push("# User-supplied split DNS; provider and certificates unverified.".into());
        output.extend(TNTBOOMS_HOSTS.iter().map(|line| (*line).to_owned()));
    }
    output.extend(hosts);
    if target == HelperTarget::Surge {
        output.push(format!("{DNS_CDN}AppleDNS.list = {ALIDNS_RESOLVER}"));
        for vendor in VENDORS {
            let key = format!("{DNS_CDN}{}", vendor.file);
            let address = DnsMode::Vendor.resolver(vendor.doh);
            if address == ALIDNS_DOH_HOST {
                output.push(format!("{key} = {ALIDNS_RESOLVER}"));
            } else {
                output.push(format!("{UNIFIED_MODE} {key} = {ALIDNS_RESOLVER}"));
                output.push(format!(
                    "{VENDOR_MODE} {key} = server:https://{address}/dns-query"
                ));
            }
        }
        output.push(format!("{DNS_CDN}ChinaDNS.list = {ALIDNS_RESOLVER}"));
    }
    output.extend([
        String::new(),
        "[MITM]".to_string(),
        format!("hostname = %INSERT% {}", exclusions.join(", ")),
        String::new(),
    ]);
    crate::url_rewriter::module_variant(&output.join("\n"), true)
}

pub(super) fn flclash_helpers(root: &Path, source: &str) -> Result<[String; 3], String> {
    let version = source
        .lines()
        .find_map(|line| line.strip_prefix("#!version="))
        .ok_or("missing Helper version")?;
    let zones = Zones::load(root)?;
    let hosts = super::helper_hosts::load(root)?;
    let split = crush_cloud::load(root)?;
    let [unified, vendor] = DnsMode::ALL.map(|mode| {
        let content = render_helper(HelperTarget::FlClash, version, &hosts, &split, &zones, mode);
        crate::url_rewriter::github_variant(&content).into_owned()
    });
    let retired = unified.replacen("· Unified", "· 18bit", 1).replacen(
        "#!desc=",
        "#!desc=此旧地址已停用 DNS 过滤，请改订 Unified。",
        1,
    );
    Ok([unified, vendor, retired])
}

fn render_alidns(shadowrocket: bool, version: &str) -> String {
    let tls = if shadowrocket {
        ""
    } else {
        "\nencrypted-dns-skip-cert-verification = false"
    };
    let (description, setting) = if shadowrocket {
        (
            "[🚀SR] 可选：将 AliDNS 加入备用 DNS，保留已有设置。需要时单独启用。",
            "fallback-dns-server = %APPEND%",
        )
    } else {
        (
            "可选：将全局加密 DNS 列表替换为 AliDNS，不与已有服务商抢答。停用模块即可恢复配置。",
            "encrypted-dns-server =",
        )
    };
    format!(
        "#!name=🔐 AliDNS DoH (Opt-In)\n#!desc={description}\n#!author=ScriptHub\n#!category=『 🔝 Head Expanse › 首端扩域 』\n#!tag=DNS, Optional\n#!version={version}\n\n[General]\n{setting} https://{ALIDNS_DOH_HOST}/dns-query{tls}\n\n[Host]\n{ALIDNS_DOH_HOST} = {ALIDNS_DOH_BOOTSTRAP}\n\n[MITM]\nhostname = %INSERT% -{ALIDNS_DOH_HOST}\n"
    )
}

fn dns_modules<'a>(
    version: &'a str,
    upstream_hosts: &'a [String],
    split: &'a crush_cloud::Mapping,
    zones: &'a Zones,
) -> impl Iterator<Item = (&'static str, &'static str, String)> + 'a {
    HELPER_OUTPUTS
        .iter()
        .filter(|(_, _, target, _)| *target != HelperTarget::Shadowrocket)
        .map(move |&(dir, file, target, mode)| {
            (
                dir,
                file,
                render_helper(target, version, upstream_hosts, split, zones, mode),
            )
        })
        .chain(
            ALIDNS_OUTPUTS
                .iter()
                .filter(|(_, _, shadowrocket)| !shadowrocket)
                .map(move |&(dir, file, shadowrocket)| {
                    (dir, file, render_alidns(shadowrocket, version))
                }),
        )
}

fn render_firewall(shadowrocket: bool, version: &str) -> String {
    let prefix = if shadowrocket { "[🚀SR] " } else { "" };
    format!(
        "#!name=🔥 Firewall Port Blocker 🛡️\n#!desc={prefix}高级可选出站端口过滤。会阻断部分开发、数据库、矿池与 IRC 服务；Apple、Bonjour、AirPlay、打印和 Xcode 常用端口永久排除。\n#!author=ScriptHub\n#!category=『 🔝 Head Expanse › 首端扩域 』\n#!tag=Security, Firewall, Advanced\n#!version={version}\n\n[Rule]\n# --- SYNCED PORT RULES START ---\n# Automated update from ports source\n# --- SYNCED PORT RULES END ---\n"
    )
}

pub(crate) fn refresh_dns_modules(root: &Path, version: &str) -> Result<usize, String> {
    native::sync(root, true)?;
    let modules = root.join("modules");
    let upstream_hosts = super::helper_hosts::load(root)?;
    let split = crush_cloud::load(root)?;
    let set_path = root.join(SYSTEM_SET);
    fs::create_dir_all(set_path.parent().unwrap()).map_err(|e| e.to_string())?;
    if !crate::safe_write_file_internal(&set_path, &render_system_set(&upstream_hosts), true) {
        return Err(format!("failed to refresh {SYSTEM_SET}"));
    }
    let zones = Zones::load(root)?;
    let mut written = 0;
    for (dir, file, content) in dns_modules(version, &upstream_hosts, &split, &zones) {
        let dir = modules.join(dir);
        fs::create_dir_all(dir.join("github")).map_err(|e| e.to_string())?;
        for path in [dir.join(file), dir.join("github").join(file)] {
            let published = crate::url_rewriter::publication_variant(&path, &content)?;
            if !crate::safe_write_file_internal(&path, &published, true) {
                return Err(format!("failed to refresh {}", path.display()));
            }
        }
        written += 1;
    }
    Ok(written)
}

pub fn refresh_security_modules(root: &Path, version: &str) -> Result<usize, String> {
    let modules = root.join("modules");
    let mut written = refresh_dns_modules(root, version)?;
    let firewalls = [(
        modules.join("surge/head_expanse").join(FIREWALL_SURGE_FILE),
        render_firewall(false, version),
    )];
    for (path, content) in firewalls {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        if !crate::safe_write_file_internal(&path, &content, true) {
            return Err(format!("failed to refresh {}", path.display()));
        }
        written += 1;
    }
    Ok(written)
}

fn helper_dns_settings(content: &str) -> Vec<&str> {
    content
        .lines()
        .map(str::trim)
        .filter(|line| {
            !line.is_empty()
                && (!line.starts_with('#')
                    || line.starts_with("#!arguments=")
                    || line.starts_with("#!arguments-desc=")
                    || line.starts_with("#!REQUIREMENT"))
        })
        .collect()
}

pub(crate) fn validate_published_helpers(root: &Path) -> Result<(), String> {
    native::sync(root, false)?;
    let upstream_hosts = super::helper_hosts::load(root)?;
    let split = crush_cloud::load(root)?;
    let set = crate::filesystem::read_public_bounded(root, &root.join(SYSTEM_SET), 256 * 1024)?;
    if set != render_system_set(&upstream_hosts) {
        return Err(format!(
            "DNS helper ruleset differs from validated generation: {SYSTEM_SET}"
        ));
    }
    let zones = Zones::load(root)?;
    for (dir, file, expected) in dns_modules("", &upstream_hosts, &split, &zones) {
        let dir = root.join("modules").join(dir);
        let mirror = crate::url_rewriter::github_variant(&expected);
        for (path, body) in [
            (dir.join(file), expected.as_str()),
            (dir.join("github").join(file), mirror.as_ref()),
        ] {
            if !fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.is_file()) {
                return Err(format!(
                    "missing regular DNS helper publication: {}",
                    path.display()
                ));
            }
            let current = fs::read_to_string(&path)
                .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
            let current = crate::url_rewriter::surge_options::project(
                &current,
                !path.parent().unwrap().ends_with("github"),
                false,
            );
            if helper_dns_settings(&current) != helper_dns_settings(body) {
                return Err(format!(
                    "DNS helper settings differ from validated generation: {}",
                    path.display()
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{ALIDNS_DOH_HOST, HelperTarget, render_alidns, render_helper, sync_ports};
    use std::collections::HashSet;
    use std::fs;
    use std::net::IpAddr;

    #[test]
    fn system_set_preserves_exact_wildcard_and_bonjour_boundaries() {
        let set = super::render_system_set(&[
            "*.sub.example".into(),
            "device.example".into(),
            "home.arpa".into(),
        ]);
        let rules: HashSet<_> = set.lines().filter(|s| !s.starts_with('#')).collect();
        assert!(rules.contains("DOMAIN-WILDCARD,*.sub.example"));
        assert!(!rules.contains("DOMAIN-SUFFIX,sub.example"));
        assert!(rules.contains("DOMAIN,device.example"));
        assert!(!rules.contains("DOMAIN-SUFFIX,device.example"));
        assert!(rules.contains("DOMAIN-SUFFIX,home.arpa"));
        assert!(!rules.contains("DOMAIN,home.arpa"));
        assert!(!rules.iter().any(|line| line.ends_with(",local")));
        assert!(!rules.contains("DOMAIN,dns.alidns.com"));
    }

    #[test]
    fn publication_guard_rejects_dns_drift_in_a_helper_mirror() {
        let root =
            std::env::temp_dir().join(format!("script-hub-helper-guard-{}", std::process::id()));
        super::super::helper_hosts::seed_test_snapshots(&root);
        super::refresh_security_modules(&root, "test").unwrap();
        let split = super::crush_cloud::load(&root).unwrap();
        for (dir, file, _) in super::dns_modules("test", &[], &split, &super::Zones::default()) {
            let dir = root.join("modules").join(dir);
            fs::create_dir_all(dir.join("github")).unwrap();
            let content = fs::read_to_string(dir.join(file)).unwrap();
            fs::write(
                dir.join("github").join(file),
                crate::url_rewriter::github_variant(&content).as_bytes(),
            )
            .unwrap();
        }
        super::validate_published_helpers(&root).unwrap();
        let rules = root.join(super::SYSTEM_SET);
        let original = fs::read_to_string(&rules).unwrap();
        fs::write(&rules, format!("{original}DOMAIN-SUFFIX,example.com\n")).unwrap();
        assert!(super::validate_published_helpers(&root).is_err());
        fs::write(&rules, original).unwrap();
        for (dir, file, _) in super::dns_modules("test", &[], &split, &super::Zones::default()) {
            let dir = root.join("modules").join(dir);
            for path in [dir.join(file), dir.join("github").join(file)] {
                let original = fs::read_to_string(&path).unwrap();
                for injected in [
                    format!("{original}\n[rUlE]\nDEST-PORT,4444,REJECT\n"),
                    format!("{original}\n[IP Rewrite]\n127.0.0.1 = 0.0.0.0\n"),
                    original.replace("[Host]\n", "[Host]\ncdn.example.com = cdn.example.com\n"),
                    original.replace("[Host]\n", "[Host]\ncdn.example.com = vendor.example.net\n"),
                ] {
                    fs::write(&path, injected).unwrap();
                    let error = super::validate_published_helpers(&root).unwrap_err();
                    assert!(
                        error.starts_with("DNS helper settings differ from validated generation:"),
                        "{error}"
                    );
                }
                fs::write(&path, original).unwrap();
            }
        }
        let mirror = root.join("modules/surge/head_expanse/github/🌟 AdBlock Helper .sgmodule");
        let original = fs::read_to_string(&mirror).unwrap();
        fs::write(&mirror, original.replace(super::VENDOR_MODE, "")).unwrap();
        assert!(super::validate_published_helpers(&root).is_err());
        fs::write(&mirror, original).unwrap();
        let drift = fs::read_to_string(&mirror)
            .unwrap()
            .replace("[Host]\n", "[Host]\n*.example.com = server:system\n");
        fs::write(mirror, drift).unwrap();
        assert!(super::validate_published_helpers(&root).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn sync_inserts_markers_and_never_blocks_apple_service_ports() {
        let directory =
            std::env::temp_dir().join(format!("script-hub-firewall-sync-{}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).unwrap();
        let source = directory.join("ports.list");
        let module = directory.join("firewall.sgmodule");
        fs::write(
            &source,
            "DEST-PORT,4444,REJECT-DROP\nDEST-PORT,3333,REJECT-DROP\nDEST-PORT,4444,REJECT-DROP\nDEST-PORT,5223,REJECT-DROP\n",
        )
        .unwrap();
        fs::write(
            &module,
            "#!name=test\n#!version=old\n[rUlE]\nDEST-PORT,3283,REJECT\n",
        )
        .unwrap();

        sync_ports(
            &source.to_string_lossy(),
            &[&module.to_string_lossy()],
            true,
            "2026.01.01",
        );
        let actual = fs::read_to_string(&module).unwrap();
        assert!(actual.contains("# --- SYNCED PORT RULES START ---"));
        assert!(actual.contains("DEST-PORT,4444,REJECT-DROP"));
        assert_eq!(actual.matches("DEST-PORT,4444,REJECT-DROP").count(), 1);
        assert!(actual.find("DEST-PORT,3333").unwrap() < actual.find("DEST-PORT,4444").unwrap());
        assert!(!actual.contains("5223"));
        assert!(!actual.contains("3283"));
        assert!(!actual.contains("DEST-PORTABLE"));
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn port_rules_fail_closed_on_missing_or_invalid_source() {
        let directory =
            std::env::temp_dir().join(format!("script-hub-port-reader-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let source = directory.join("ports.list");
        assert!(super::read_port_rules(&source).is_err());
        fs::write(&source, "DEST-PORT,4444\n").unwrap();
        assert!(super::read_port_rules(&source).is_err());
        fs::write(
            &source,
            "DEST-PORT,53,REJECT\nDEST-PORT,80,REJECT\nDEST-PORT,443,REJECT-DROP\nDEST-PORT,853,REJECT\nDEST-PORT,2244-2245,REJECT\nDEST-PORT,5223,REJECT\nDEST-PORT,4444,REJECT\nDEST-PORT,4444,REJECT\n",
        )
        .unwrap();
        assert_eq!(
            super::read_port_rules(&source).unwrap(),
            ["DEST-PORT,4444,REJECT"]
        );
        for invalid in [
            "DEST-PORTABLE,7777,REJECT",
            "DOMAIN,example.com,REJECT",
            "DEST-PORT,4444,DIRECT",
            "DEST-PORT,4444,PROXY",
            "DEST-PORT,4444,REJECT-IMG",
            "DEST-PORT,4444,",
            "DEST-PORT,0,REJECT",
            "DEST-PORT,9000-8000,REJECT",
            "DEST-PORT,65536,REJECT",
        ] {
            fs::write(&source, invalid).unwrap();
            assert!(super::read_port_rules(&source).is_err(), "{invalid}");
        }
        fs::write(
            &source,
            "DEST-PORT,5222-5224,REJECT-DROP\nSRC-PORT,5340-5360,REJECT\nIN-PORT,547-549,REJECT\nDEST-PORT,4444,REJECT-NO-DROP # comment\n",
        )
        .unwrap();
        assert_eq!(
            super::read_port_rules(&source).unwrap(),
            ["DEST-PORT,4444,REJECT-NO-DROP"]
        );
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn user_split_dns_is_surge_only_and_exactly_scoped() {
        let split = super::crush_cloud::parse(
            "[Host]\n*.node.daacc.org = server:https://fixture.daacc.org/dns-query",
        )
        .unwrap();
        for target in [
            HelperTarget::Surge,
            HelperTarget::Shadowrocket,
            HelperTarget::FlClash,
        ] {
            let module = render_helper(
                target,
                "test",
                &[],
                &split,
                &super::Zones::default(),
                super::DnsMode::Unified,
            );
            if target != HelperTarget::Surge {
                assert!(!module.contains("nexolinkapi.com"));
                assert!(!module.contains("tntbooms.com"));
                continue;
            }
            for cdn in [false, true] {
                let body = crate::url_rewriter::surge_options::project(&module, cdn, false);
                assert!(
                    body.lines()
                        .any(|line| line == "#!arguments=DNSMode:Unified,iOSExtras:true")
                );
                let section = body
                    .split_once("[Host]\n")
                    .unwrap()
                    .1
                    .split_once("\n\n[MITM]")
                    .unwrap()
                    .0;
                let rows: Vec<_> = section
                    .lines()
                    .filter(|line| {
                        line.contains("nexolinkapi.com") || line.contains("tntbooms.com")
                    })
                    .collect();
                assert_eq!(rows.len(), 2);
                for (row, expected) in rows.into_iter().zip(super::TNTBOOMS_HOSTS) {
                    assert_eq!(row, *expected);
                    assert!(crate::url_rewriter::surge_options::conditional(row).is_none());
                }
                assert!(crate::promax::validation::validate_surge_module(&body).is_empty());
                assert!(!body.contains("\ndns-server ="));
                assert!(!body.contains("\n[Rule]"));
            }
        }
    }

    #[test]
    fn ios_device_settings_are_scoped_and_do_not_redirect_lookalikes() {
        let split = super::crush_cloud::parse(
            "[Host]\n*.node.daacc.org = server:https://fixture.daacc.org/dns-query",
        )
        .unwrap();
        let module = render_helper(
            HelperTarget::Surge,
            "test",
            &[],
            &split,
            &super::Zones::default(),
            super::DnsMode::Unified,
        );
        let settings = module
            .split_once("[General]\n")
            .unwrap()
            .1
            .split_once("[Host]")
            .unwrap()
            .0;
        let mut names = HashSet::new();
        for line in settings
            .lines()
            .filter(|s| !s.is_empty() && !s.starts_with('['))
        {
            let (condition, item) = crate::url_rewriter::surge_options::conditional(line).unwrap();
            assert_eq!(condition, "SYSTEM=='iOS' AND '{{{iOSExtras}}}'=='true'");
            if item == super::ROUTER_SHORTCUT {
                assert!(names.insert("router"));
                continue;
            }
            let (key, value) = item.split_once(" = %APPEND% ").unwrap();
            assert!(names.insert(key));
            match key {
                "hijack-dns" => assert_eq!(value, "8.8.8.8:53, 8.8.4.4:53"),
                "always-real-ip" => assert!(value.contains("dns.msftncsi.com")),
                "always-raw-tcp-hosts" => assert!(
                    value
                        .split(", ")
                        .all(|host| host.ends_with(":80") && host.contains('.'))
                ),
                "force-http-engine-hosts" => assert_eq!(value, "router.com, www.router.com"),
                _ => panic!("unexpected iOS setting: {key}"),
            }
        }
        assert_eq!(names.len(), 5);
        let (pattern, target) = super::ROUTER_SHORTCUT.split_once(' ').unwrap();
        assert_eq!(target, "http://{{{GATEWAY_ADDRESS}}} 302");
        let pattern = regex::Regex::new(pattern).unwrap();
        for url in ["http://router.com/", "http://www.router.com:80/"] {
            assert!(pattern.is_match(url));
        }
        for url in [
            "http://router.com.invalid/",
            "http://router.com@other.test/",
            "http://router.com/admin",
            "https://router.com/",
            "http://promax.studio.invalid/",
        ] {
            assert!(!pattern.is_match(url));
        }
    }

    #[test]
    fn helper_preserves_the_users_dns_provider() {
        let split = super::crush_cloud::parse(
            "[Host]\n*.node.daacc.org = server:https://fixture.daacc.org/dns-query",
        )
        .unwrap();
        for target in [
            HelperTarget::Surge,
            HelperTarget::Shadowrocket,
            HelperTarget::FlClash,
        ] {
            let shadowrocket = target == HelperTarget::Shadowrocket;
            let surge = target == HelperTarget::Surge;
            let module = render_helper(
                target,
                "test",
                &[
                    "unifi".into(),
                    "*.16.172.in-addr.arpa".into(),
                    "home.arpa".into(),
                    "*.local".into(),
                    "my.router".into(),
                    "router.ctc".into(),
                    "leike.cc".into(),
                    "router.asus.com".into(),
                ],
                &split,
                &super::Zones::default(),
                super::DnsMode::Unified,
            );
            assert_eq!(module.contains("[General]"), surge);
            assert_eq!(module.contains("[URL Rewrite]"), surge);
            assert_eq!(module.contains("iOSExtras:true"), surge);
            assert!(!module.contains("always-raw-tcp-keywords"));
            assert!(!module.contains("encrypted-dns-server ="));
            assert!(!module.contains("\ndns-server ="));
            assert!(!module.contains("use-local-host-item-for-proxy"));
            assert!(!module.contains("force-syslib"));
            // Check the common scope assertions below against the inverse
            // projection as well as the actual RS syntax and route pins.
            let module = if target == HelperTarget::FlClash {
                assert!(!module.contains("*.apple.com = "));
                module
                    .lines()
                    .flat_map(|line| {
                        if let Some((key, value)) = line.split_once(" = ") {
                            let value = if value.starts_with(super::ALIDNS_RESOLVER) {
                                value.strip_suffix("#DIRECT").unwrap()
                            } else {
                                value
                            };
                            if let Some(zone) = key.strip_prefix("+.") {
                                return vec![
                                    format!("{zone} = {value}"),
                                    format!("*.{zone} = {value}"),
                                ];
                            }
                            if key.starts_with('.') {
                                return vec![format!("*{key} = {value}")];
                            }
                            return vec![format!("{key} = {value}")];
                        }
                        vec![line.to_owned()]
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                module
            };
            let (_, host_section) = module.split_once("[Host]\n").unwrap();
            let (hosts, mitm) = host_section.split_once("\n\n[MITM]\n").unwrap();
            assert_eq!(
                hosts
                    .lines()
                    .filter(|line| line.starts_with(super::SYSTEM_SET_KEY))
                    .count(),
                usize::from(surge)
            );
            let mut names = HashSet::new();
            assert_eq!(hosts.contains("RULE-SET:"), surge);
            assert_eq!(
                module.contains("#!arguments=DNSMode:Unified,iOSExtras:true"),
                surge
            );
            assert_eq!(module.contains("{{{DNSMode}}}"), surge);
            assert!(!module.contains("DirectDoH"));
            assert!(!module.contains("DoHPath"));
            for (host, mapping) in hosts
                .lines()
                .filter(|line| !line.starts_with('#'))
                .map(|line| line.split_once(" = ").unwrap())
            {
                assert!(names.insert(host), "duplicate Host mapping: {host}");
                if surge && host.starts_with(super::DNS_CDN) && host != super::SYSTEM_SET_KEY {
                    assert!(super::is_helper_set_binding(host, mapping));
                    continue;
                }
                if let Some((_, expected)) =
                    super::sensitive_bindings().find(|&(name, _)| name == host)
                {
                    assert!(!shadowrocket);
                    assert_eq!(mapping, format!("server:https://{expected}/dns-query"));
                    continue;
                }
                if matches!(
                    host,
                    "doh.pub" | "doh.360.cn" | "dns.nextdns.io" | "yichuan.hongtizi.com"
                ) || super::BIT18_COMPAT_HOSTS.contains(&host)
                {
                    assert_eq!(mapping, super::ALIDNS_RESOLVER);
                    continue;
                }
                if host == super::BIT18_DOH_HOST
                    || super::BILI_IMAGE_HOSTS.contains(&host)
                    || host.trim_start_matches("*.") == super::BILI_MCDN
                    || super::APPLE_DNS_ZONES.contains(&host.trim_start_matches("*."))
                {
                    assert_eq!(mapping, super::ALIDNS_RESOLVER);
                    continue;
                }
                if let Some((_, expected)) = super::TNTBOOMS_HOSTS
                    .iter()
                    .filter_map(|line| line.split_once(" = "))
                    .find(|&(name, _)| name == host)
                {
                    assert!(surge);
                    assert_eq!(mapping, expected);
                    continue;
                }
                if host == "*.node.daacc.org" {
                    assert_eq!(mapping, "server:https://fixture.daacc.org/dns-query");
                    continue;
                }
                if host == "*.silverleafglow.com" {
                    assert_eq!(mapping, "server:https://yichuan.hongtizi.com/dns-query");
                    continue;
                }
                if let Some((_, expected)) = super::PUBLIC_DOH_BOOTSTRAPS
                    .iter()
                    .find(|&&(resolver, _)| resolver == host)
                {
                    assert_eq!(mapping, *expected);
                    let addresses: Vec<IpAddr> = mapping
                        .split(',')
                        .map(|ip| ip.trim().parse().unwrap())
                        .collect();
                    assert!(addresses.iter().any(IpAddr::is_ipv4));
                    assert!(addresses.iter().any(IpAddr::is_ipv6));
                    assert_eq!(
                        addresses.iter().collect::<HashSet<_>>().len(),
                        addresses.len()
                    );
                    continue;
                }
                assert_eq!(mapping, "server:system");
                assert!(
                    !host.contains(['*', '?'])
                        || host
                            .strip_prefix("*.")
                            .is_some_and(crate::pipeline::helper_hosts::local_zone)
                );
            }
            for required in [
                "localhost",
                "home.arpa",
                "*.home.arpa",
                "www.asusrouter.com",
                "www.routerlogin.com",
                "www.orbilogin.com",
                "www.orbilogin.net",
                "tplinkrepeater.net",
                "fritz.box",
                "unifi",
                "router.synology.com",
                "expertwifi.net",
                "my.keenetic.net",
                "*.internal",
                "*.16.172.in-addr.arpa",
                "*.d.f.ip6.arpa",
                "my.router",
                "router.ctc",
                "leike.cc",
                "*.node.daacc.org",
                "yichuan.hongtizi.com",
                "*.silverleafglow.com",
            ] {
                assert!(names.contains(required), "missing Host mapping: {required}");
            }
            for zone in super::APPLE_DNS_ZONES {
                assert!(names.contains(zone) && names.contains(format!("*.{zone}").as_str()));
            }
            for public_host in [
                "account.apple.com",
                "*.akadns.net",
                "a1.mzstatic.com",
                "*.akamaized.net",
                "dot.pub",
                "*.daacc.org",
                "node.daacc.org",
                "fixture.daacc.org",
                "silverleafglow.com",
                "*.hongtizi.com",
                "*.expertwifi.net",
                "*.keenetic.net",
                "*.tplinkwifi.net",
                "tplinklogin.net",
                "*.c.f.ip6.arpa",
                "*.my.router",
                "*.router.ctc",
                "*.leike.cc",
            ] {
                assert!(!names.contains(public_host));
            }
            assert_eq!(names.contains("*.local"), shadowrocket);
            assert_eq!(names.contains("local"), shadowrocket);
            let excluded: HashSet<_> = mitm
                .trim_end()
                .strip_prefix("hostname = %INSERT% ")
                .unwrap()
                .split(", ")
                .collect();
            assert!(excluded.contains("-account.apple.com"));
            for host in crate::promax::safety::game_mitm_exclusions() {
                assert!(excluded.contains(host.as_str()), "missing {host}");
            }
            assert!(excluded.contains("-yichuan.hongtizi.com"));
            assert!(excluded.contains("-dns.alidns.com"));
            assert!(excluded.contains("-dns.nextdns.io"));
            assert!(
                excluded.contains("-misskey.io") && excluded.contains("-challenges.cloudflare.com")
            );
            assert!(names.contains("doh.18bit.cn"));
            assert!(excluded.contains("-doh.18bit.cn"));
            assert!(excluded.contains("-cloudflare-dns.com"));
            assert!(excluded.contains("-fixture.daacc.org"));
            assert!(!excluded.contains("-*.daacc.org"));
            for &(host, _) in super::PUBLIC_DOH_BOOTSTRAPS {
                assert!(names.contains(host));
                assert!(excluded.contains(format!("-{host}").as_str()));
            }
            for host in [
                "doh.pub",
                "dot.pub",
                "dns.pub",
                "doh.360.cn",
                "dot.360.cn",
                "adblock.dns.mullvad.net",
                "dns.digitale-gesellschaft.ch",
                "doh.applied-privacy.net",
                "doh.dns.sb",
                "doh.ffmuc.net",
                "doh.libredns.gr",
            ] {
                assert!(excluded.contains(format!("-{host}").as_str()));
                assert_eq!(
                    names.contains(host),
                    matches!(host, "doh.pub" | "doh.360.cn")
                );
            }
            assert!(!module.contains("[Rule]"));
            assert!(!module.contains("[IP Rewrite]"));
            assert!(!module.contains("SYNCED PORT RULES START"));
            assert!(!module.contains(",DIRECT"));
        }
    }

    #[test]
    fn sensitive_services_precede_broad_dns_feeds_without_routing_overrides() {
        let split = super::crush_cloud::parse(
            "[Host]\n*.node.daacc.org = server:https://fixture.daacc.org/dns-query",
        )
        .unwrap();
        for target in [HelperTarget::Surge, HelperTarget::FlClash] {
            let body = render_helper(
                target,
                "test",
                &[],
                &split,
                &super::Zones::default(),
                super::DnsMode::Unified,
            );
            for (host, resolver) in super::sensitive_bindings() {
                let via = if target == HelperTarget::FlClash && resolver == super::ALIDNS_DOH_HOST {
                    "#DIRECT"
                } else {
                    ""
                };
                let entry = format!("{host} = server:https://{resolver}/dns-query{via}");
                assert_eq!(body.lines().filter(|&s| s == entry).count(), 1, "{host}");
                if target == HelperTarget::Surge {
                    assert!(body.find(&entry).unwrap() < body.find("RULE-SET:").unwrap());
                    let (_, exclusions) = body.split_once("hostname = %INSERT% ").unwrap();
                    assert!(
                        exclusions
                            .trim()
                            .split(", ")
                            .any(|x| x == format!("-{host}:0"))
                    );
                }
            }
            assert!(!body.contains("[Rule]"));
            assert!(!body.contains("*.mch.weixin.qq.com = "));
            assert!(!body.contains("*.bitwarden.eu = "));
        }
    }

    #[test]
    fn surge_picks_one_resolver_before_the_dns_catch_all() {
        let split = super::crush_cloud::parse(
            "[Host]\n*.node.daacc.org = server:https://fixture.daacc.org/dns-query",
        )
        .unwrap();
        let module = render_helper(
            HelperTarget::Surge,
            "test",
            &[],
            &split,
            &super::Zones::default(),
            super::DnsMode::Unified,
        );
        assert!(!module.contains("DirectDoH"));
        for (body, prefix) in [
            (module.clone(), super::DNS_CDN),
            (
                crate::url_rewriter::github_variant(&module).into_owned(),
                super::DNS_RAW,
            ),
        ] {
            let hosts = body
                .split_once("[Host]\n")
                .unwrap()
                .1
                .split_once("\n\n[MITM]")
                .unwrap()
                .0;
            assert!(!hosts.contains("/RULE-SET/"));
            assert!(!hosts.contains("{{{DirectDoH}}} = "));
            let media = hosts
                .find("*.mcdn.bilivideo.cn = server:https://dns.alidns.com/dns-query")
                .unwrap();
            assert!(media < hosts.find("ChinaDNS.list").unwrap());
            assert!(!hosts.contains("*.bilivideo.cn = "));
            for image in ["i0.hdslb.com", "i1.hdslb.com", "i2.hdslb.com"] {
                let binding = format!("{image} = {}", super::ALIDNS_RESOLVER);
                assert!(hosts.lines().any(|line| line == binding), "{image}");
                assert!(hosts.find(&binding).unwrap() < hosts.find("ChinaDNS.list").unwrap());
            }
            assert!(!hosts.contains("*.hdslb.com = "));
            for mode in ["Unified", "Vendor", "18bit", "unknown", ""] {
                let expanded = hosts.replace("{{{DNSMode}}}", mode);
                assert!(!expanded.contains("{{{"));
                let mut bindings = Vec::new();
                let mut exceptions = Vec::new();
                for line in expanded.lines() {
                    let line = if let Some(expr) = line.strip_prefix("#!REQUIREMENT \"") {
                        let (test, item) = expr.split_once("\" ").unwrap();
                        let enabled = if test == format!("'{mode}'=='Vendor'") {
                            mode == "Vendor"
                        } else {
                            assert_eq!(test, format!("'{mode}'!='Vendor'"));
                            mode != "Vendor"
                        };
                        if !enabled {
                            continue;
                        }
                        item
                    } else {
                        line
                    };
                    if let Some((host, value)) = line.split_once(" = ")
                        && super::BIT18_COMPAT_HOSTS.contains(&host)
                    {
                        assert_eq!(value, super::ALIDNS_RESOLVER);
                        assert_eq!(bindings.len(), 1);
                        exceptions.push(host);
                    }
                    if let Some(pair) = line.strip_prefix(prefix) {
                        bindings.push(pair.split_once(" = ").unwrap());
                    }
                }
                assert_eq!(exceptions, super::BIT18_COMPAT_HOSTS);
                let ali = super::ALIDNS_RESOLVER;
                assert_eq!(
                    bindings,
                    [
                        ("LocalDNS.list", "server:system"),
                        ("AppleDNS.list", ali),
                        ("AlibabaDNS.list", ali),
                        (
                            "TencentDNS.list",
                            if mode == "Vendor" {
                                "server:https://doh.pub/dns-query"
                            } else {
                                ali
                            }
                        ),
                        ("360DNS.list", ali),
                        ("ChinaDNS.list", ali),
                    ]
                );
            }
            let first = hosts.find("AppleDNS.list").unwrap();
            let before = &hosts[..first];
            assert!(before.contains(&format!(
                "dns.alidns.com = {}\n",
                super::ALIDNS_DOH_BOOTSTRAP
            )));
            for host in ["doh.360.cn", "doh.pub", "doh.18bit.cn", "dns.nextdns.io"] {
                assert!(before.contains(&format!("{host} = {}\n", super::ALIDNS_RESOLVER)));
            }
            for value in [
                "server:https://dns.adguard-dns.com/dns-query",
                "server:https://dns.nextdns.io/dns-query",
                "server:https://doh.18bit.cn/dns-query",
                "server:{{{DirectDoH}}}",
                "server:system",
                "server:https://doh.360.cn/dns-query",
            ] {
                assert!(!super::is_helper_set_binding(
                    &format!("{prefix}ChinaDNS.list"),
                    value
                ));
            }
        }
    }

    #[test]
    fn optional_alidns_has_one_encrypted_endpoint_and_exact_dual_stack_bootstrap() {
        for (shadowrocket, setting) in [
            (false, "encrypted-dns-server ="),
            (true, "fallback-dns-server = %APPEND%"),
        ] {
            let module = render_alidns(shadowrocket, "test");
            let (_, body) = module.split_once("[General]\n").unwrap();
            let (general, rest) = body.split_once("\n\n[Host]\n").unwrap();
            assert_eq!(
                general,
                format!(
                    "{setting} https://{ALIDNS_DOH_HOST}/dns-query{}",
                    if shadowrocket {
                        ""
                    } else {
                        "\nencrypted-dns-skip-cert-verification = false"
                    }
                )
            );
            let (hosts, mitm) = rest.split_once("\n\n[MITM]\n").unwrap();
            let (host, mapping) = hosts.split_once(" = ").unwrap();
            assert_eq!(host, ALIDNS_DOH_HOST);
            let addresses: Vec<IpAddr> = mapping
                .split(',')
                .map(|ip| ip.trim().parse().unwrap())
                .collect();
            assert_eq!(addresses.iter().filter(|ip| ip.is_ipv4()).count(), 2);
            assert_eq!(addresses.iter().filter(|ip| ip.is_ipv6()).count(), 2);
            assert_eq!(mitm.trim_end(), format!("hostname = %INSERT% -{host}"));
            assert!(!module.contains("[Rule]"));
            assert!(!module.contains("use-local-host-item-for-proxy"));
        }
    }
}
