//! Clients without Surge Host rule-set imports get literal, bounded mappings.
use super::{ALIDNS_RESOLVER, BIT18_DOH, DIRECT_RESOLVER, DnsMode, HelperTarget, VENDORS};
use std::{collections::BTreeSet, path::Path};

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

    pub(super) fn append(&self, target: HelperTarget, mode: DnsMode, hosts: &mut Vec<String>) {
        let mut existing = hosts
            .iter()
            .filter_map(|l| l.split_once(" = ").map(|(name, _)| name.to_owned()))
            .collect::<BTreeSet<_>>();
        let direct = if target == HelperTarget::FlClash && mode != DnsMode::Bit18 {
            DIRECT_RESOLVER.to_owned()
        } else {
            format!("server:{BIT18_DOH}")
        };
        for (key, server) in &self.0 {
            if !existing.insert(key.clone()) {
                continue;
            }
            let resolver = match server {
                Resolver::Apple => ALIDNS_RESOLVER.to_owned(),
                Resolver::Vendor(doh) if mode == DnsMode::Vendor => {
                    format!("server:https://{doh}/dns-query")
                }
                _ => direct.clone(),
            };
            hosts.push(format!("{key} = {resolver}"));
        }
    }
}

#[test]
fn bit18_exempts_exact_compatibility_hosts_before_wildcards() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../modules/flclash-rs/head_expanse/github");
    let content = std::fs::read_to_string(path.join(super::BIT18_RS)).unwrap();
    assert!(!content.contains("DirectDoH") && !content.contains("#!REQUIREMENT"));
    for (host, parent) in [
        ("app-monitor.ele.me", "ele.me"),
        ("api.installer.xiaomi.com", "xiaomi.com"),
        ("auth.be.sec.miui.com", "miui.com"),
    ] {
        let key = format!("{host} = {ALIDNS_RESOLVER}");
        let wildcard = format!("*.{parent} = server:{BIT18_DOH}");
        let count = content.lines().filter(|line| *line == key).count();
        assert_eq!(count, 1, "{host}");
        assert!(content.find(&key).unwrap() < content.find(&wildcard).unwrap());
        assert!(!content.contains(&format!("*.{host} = ")));
    }
    let wildcard = content
        .find("*.weibo.com = server:https://doh.18bit.cn/dns-query")
        .unwrap();
    for host in super::BIT18_COMPAT_HOSTS {
        assert!(
            content[..wildcard]
                .lines()
                .any(|line| line == format!("{host} = {ALIDNS_RESOLVER}"))
        );
    }
    for host in [
        "*.mcdn.bilivideo.cn",
        "apple.com",
        "doh.18bit.cn",
        "i0.hdslb.com",
        "i1.hdslb.com",
        "i2.hdslb.com",
    ] {
        assert!(content.contains(&format!("{host} = {ALIDNS_RESOLVER}")));
    }
}

#[test]
fn published_helpers_resolve_each_name_once_without_surge_conditionals() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../modules");
    for (dir, files, general) in [
        (
            "flclash-rs/head_expanse/github",
            [super::HELPER_SURGE_FILE, super::VENDOR_RS],
            DIRECT_RESOLVER,
        ),
        (
            "shadowrocket/head_expanse",
            [
                "🌟 AdBlock Helper .module",
                "🌟 AdBlock Helper (Vendor).module",
            ],
            "server:https://doh.18bit.cn/dns-query",
        ),
    ] {
        for (index, file) in files.into_iter().enumerate() {
            let text = std::fs::read_to_string(root.join(dir).join(file)).unwrap();
            assert!(!text.contains("RULE-SET:") && !text.contains("#!REQUIREMENT"));
            let mut hosts = std::collections::HashMap::new();
            for (key, value) in text.lines().filter_map(|line| line.split_once(" = ")) {
                assert!(
                    hosts.insert(key, value).is_none(),
                    "{file}: duplicate {key}"
                );
            }
            for host in [
                "apple.com",
                "*.icloud.com",
                "doh.18bit.cn",
                "doh.pub",
                "dns.nextdns.io",
            ] {
                assert_eq!(hosts[host], ALIDNS_RESOLVER);
            }
            assert_eq!(hosts["baidu.com"], general);
            if general == DIRECT_RESOLVER {
                assert_eq!(hosts["*.hdslb.com"], general);
                for image in ["i0.hdslb.com", "i1.hdslb.com", "i2.hdslb.com"] {
                    assert_eq!(hosts[image], ALIDNS_RESOLVER);
                    assert!(text.find(image).unwrap() < text.find("*.hdslb.com").unwrap());
                }
                assert_eq!(hosts["*.mcdn.bilivideo.cn"], ALIDNS_RESOLVER);
                assert_eq!(hosts["*.bilivideo.cn"], general);
                assert!(
                    text.find("*.mcdn.bilivideo.cn").unwrap()
                        < text.find("*.bilivideo.cn").unwrap()
                );
            }
            for (key, resolver) in [
                ("taobao.com", ALIDNS_RESOLVER),
                ("*.qq.com", "server:https://doh.pub/dns-query"),
                ("360.cn", "server:https://doh.360.cn/dns-query"),
            ] {
                assert_eq!(hosts[key], if index == 0 { general } else { resolver });
            }
        }
    }
}
