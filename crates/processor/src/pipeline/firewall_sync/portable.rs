//! Clients without Surge Host rule-set imports get literal, bounded mappings.
use super::{ALIDNS_DOH_HOST, ALIDNS_RESOLVER, DnsMode, VENDORS};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

// Expanding ChinaDNS into 200,000+ Host entries would burden mobile importers.
// Only include these common services while their zones are in the DNS feed.
const COMMON: &[&str] = &[
    "12306.cn",
    "163.com",
    "baidu.com",
    "biliapi.net",
    "bilibili.com",
    "bilivideo.com",
    "bilivideo.cn",
    "bytedance.com",
    "douban.com",
    "douyin.com",
    "hdslb.com",
    "iqiyi.com",
    "jd.com",
    "kuaishou.com",
    "meituan.com",
    "mi.com",
    "miui.com",
    "sina.com.cn",
    "sohu.com",
    "weibo.com",
    "xhslink.com",
    "xiaohongshu.com",
    "xiaomi.com",
    "zhihu.com",
    "zhimg.com",
];

#[derive(Clone, Copy, PartialEq)]
enum Resolver {
    Apple,
    Vendor(&'static str),
    General,
}

#[derive(Default)]
pub(super) struct Zones(Vec<(String, Resolver)>);

impl Zones {
    pub(super) fn load(root: &Path) -> Result<Self, String> {
        let dir = root.join("rulesets/AdBlockHelper");
        let mut zones = Vec::new();
        let files = [
            ("AppleDNS.list", Resolver::Apple),
            ("ChinaDNS.list", Resolver::General),
        ]
        .into_iter()
        .chain(VENDORS.iter().map(|v| (v.file, Resolver::Vendor(v.doh))));
        #[cfg(test)]
        if !dir.join("AppleDNS.list").exists() && !dir.join("ChinaDNS.list").exists() {
            return Ok(Self::default());
        }
        for (file, server) in files {
            let contents = crate::filesystem::read_public(root, &dir.join(file))?;
            for line in contents
                .lines()
                .filter(|s| !s.is_empty() && !s.starts_with('#'))
            {
                let (kind, host) = line.split_once(',').ok_or("malformed DNS rule")?;
                if !matches!(kind, "DOMAIN" | "DOMAIN-SUFFIX")
                    || !crate::pipeline::helper_hosts::valid_name(host)
                {
                    return Err(format!("invalid portable DNS rule in {file}"));
                }
                if file == "ChinaDNS.list" && !COMMON.contains(&host) {
                    continue;
                }
                if host.contains('.') {
                    zones.push((host.to_owned(), server));
                }
                if kind == "DOMAIN-SUFFIX" {
                    zones.push((format!("*.{host}"), server));
                }
            }
        }
        Ok(Self(zones))
    }

    pub(super) fn append(&self, mode: DnsMode, hosts: &mut Vec<String>) {
        let mut existing = hosts
            .iter()
            .filter_map(|l| l.split_once(" = ").map(|(name, _)| name.to_owned()))
            .collect::<BTreeSet<_>>();
        for (key, server) in &self.0 {
            if !existing.insert(key.clone()) {
                continue;
            }
            let resolver = match server {
                Resolver::Vendor(doh) => format!("server:https://{}/dns-query", mode.resolver(doh)),
                Resolver::Apple | Resolver::General => ALIDNS_RESOLVER.to_owned(),
            };
            hosts.push(format!("{key} = {resolver}"));
        }
    }
}

pub(crate) fn mihomo_doh(host: &str) -> String {
    let path = match host {
        ALIDNS_DOH_HOST | "doh.pub" => "/dns-query#DIRECT",
        _ => "/dns-query",
    };
    format!("https://{host}{path}")
}

// Input here is exclusively the literal Helper mappings above, never user globs.
// Concord's DNS trie consumes one label for "*", but Surge's "*.zone" consumes
// all descendants. Fold an apex only when both DNS decisions are identical.
pub(super) fn flclash_hosts(lines: &[String]) -> Vec<String> {
    let entries = lines
        .iter()
        .map(|line| line.split_once(" = ").expect("generated Helper binding"));
    let by_name: BTreeMap<_, _> = entries.clone().collect();
    let mut output = Vec::new();
    for (key, value) in entries {
        let label = if let Some(zone) = key.strip_prefix("*.") {
            if by_name.get(zone) == Some(&value) {
                format!("+.{zone}")
            } else {
                format!(".{zone}")
            }
        } else if by_name.get(format!("*.{key}").as_str()) == Some(&value) {
            continue;
        } else {
            key.to_owned()
        };
        let value = match value
            .strip_prefix("server:https://")
            .and_then(|s| s.strip_suffix("/dns-query"))
        {
            Some(host) => format!("server:{}", mihomo_doh(host)),
            None => value.to_owned(),
        };
        output.push(format!("{label} = {value}"));
    }
    output
}

#[test]
fn rs_dns_patterns_keep_apex_and_descendant_scope_separate() {
    let rows = [
        "*.both.test = server:system",
        "both.test = server:system",
        "only.test = server:system",
        "*.under.test = server:system",
        "split.test = server:https://dns.alidns.com/dns-query",
        "*.split.test = server:https://cloudflare-dns.com/dns-query",
    ]
    .map(String::from);
    assert_eq!(
        flclash_hosts(&rows),
        [
            "+.both.test = server:system",
            "only.test = server:system",
            ".under.test = server:system",
            "split.test = server:https://dns.alidns.com/dns-query#DIRECT",
            ".split.test = server:https://cloudflare-dns.com/dns-query",
        ]
    );
}

#[test]
fn published_helpers_resolve_each_name_once_without_surge_conditionals() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../modules");
    let rs = root.join("flclash-rs/head_expanse/github");
    let ali = "server:https://dns.alidns.com/dns-query#DIRECT";
    let mut unified = None;
    for name in [
        super::HELPER_SURGE_FILE,
        super::VENDOR_RS,
        super::RETIRED_RS,
    ] {
        let text = std::fs::read_to_string(rs.join(name)).unwrap();
        assert!(!text.contains("RULE-SET:") && !text.contains("#!REQUIREMENT"));
        assert!(!text.contains("DirectDoH") && !text.contains("{{{"));
        let mut hosts = BTreeMap::new();
        for (key, value) in text.lines().filter_map(|line| line.split_once(" = ")) {
            assert!(!key.contains('*'));
            assert!(
                hosts.insert(key.to_owned(), value.to_owned()).is_none(),
                "{name}: duplicate {key}"
            );
            if value.starts_with("server:") {
                assert!(
                    matches!(
                        value,
                        "server:system" | "server:https://cloudflare-dns.com/dns-query"
                    ) || value == ali
                        || (name == super::VENDOR_RS
                            && value == "server:https://doh.pub/dns-query#DIRECT")
                        || matches!(key, ".node.daacc.org" | ".silverleafglow.com"),
                    "{key}"
                );
            }
        }
        for (host, resolver) in super::sensitive_bindings() {
            let expected = if resolver == ALIDNS_DOH_HOST {
                ali
            } else {
                "server:https://cloudflare-dns.com/dns-query"
            };
            assert_eq!(hosts[host], expected);
        }
        for &host in super::BIT18_COMPAT_HOSTS
            .iter()
            .chain(super::BILI_IMAGE_HOSTS)
        {
            assert_eq!(hosts[host], ali);
            assert!(!hosts.contains_key(&format!("+.{host}")));
        }
        for key in [
            "+.apple.com",
            "+.icloud.com",
            ".apple",
            "doh.18bit.cn",
            "doh.pub",
            "dns.nextdns.io",
            "+.mcdn.bilivideo.cn",
            "+.bilivideo.cn",
            "+.hdslb.com",
            "+.taobao.com",
            "+.baidu.com",
            "+.360.cn",
        ] {
            assert_eq!(hosts[key], ali);
        }
        assert_eq!(hosts["+.home.arpa"], "server:system");
        for zone in ["node.daacc.org", "silverleafglow.com", "apple"] {
            assert!(!hosts.contains_key(zone) && !hosts.contains_key(&format!("+.{zone}")));
            assert!(hosts.contains_key(&format!(".{zone}")));
        }
        assert_eq!(
            hosts["+.qq.com"],
            if name == super::VENDOR_RS {
                "server:https://doh.pub/dns-query#DIRECT"
            } else {
                ali
            }
        );
        assert!(text.find("i0.hdslb.com = ").unwrap() < text.find("+.hdslb.com = ").unwrap());
        assert!(
            text.find("+.mcdn.bilivideo.cn = ").unwrap() < text.find("+.bilivideo.cn = ").unwrap()
        );
        if name == super::HELPER_SURGE_FILE {
            unified = Some(hosts);
        } else if name == super::RETIRED_RS {
            assert_eq!(Some(hosts), unified);
        }
    }
}

#[test]
fn frozen_shadowrocket_helpers_keep_their_published_dialect() {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../modules/shadowrocket/head_expanse");
    for (index, file) in [
        "🌟 AdBlock Helper .module",
        "🌟 AdBlock Helper (Vendor).module",
    ]
    .iter()
    .enumerate()
    {
        let text = std::fs::read_to_string(root.join(file)).unwrap();
        assert!(!text.contains("RULE-SET:") && !text.contains("#!REQUIREMENT"));
        let mut hosts = BTreeMap::new();
        for (key, value) in text.lines().filter_map(|l| l.split_once(" = ")) {
            assert!(
                hosts.insert(key, value).is_none(),
                "{file}: duplicate {key}"
            );
        }
        for name in [
            "apple.com",
            "*.icloud.com",
            "doh.18bit.cn",
            "doh.pub",
            "dns.nextdns.io",
        ] {
            assert_eq!(hosts[name], ALIDNS_RESOLVER);
        }
        let general = "server:https://doh.18bit.cn/dns-query";
        assert_eq!(hosts["baidu.com"], general);
        for (key, resolver) in [
            ("taobao.com", ALIDNS_RESOLVER),
            ("*.qq.com", "server:https://doh.pub/dns-query"),
            ("360.cn", "server:https://doh.360.cn/dns-query"),
        ] {
            assert_eq!(hosts[key], if index == 0 { general } else { resolver });
        }
    }
}
