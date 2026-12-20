use super::{valid_name, write_snapshot};
use crate::filesystem::read_public;
use crate::pipeline::source_registry::FeedUse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

const SHARED: &str = "SukkaW/Surge (AGPL-3.0) https://ruleset.skk.moe";
const CHINA: &str = "rulesets/AdBlockHelper/ChinaDNS.list";
const APPLE: &str = "rulesets/AdBlockHelper/AppleDNS.list";
pub(crate) const APPLE_MAPPING: &str = "rulesets/Sources/dns/mapping/DNS_Global_Apple.list";

fn data(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
}

fn public(name: &str) -> bool {
    valid_name(name)
        && name.parse::<std::net::IpAddr>().is_err()
        && psl::domain_str(name).is_some()
        && !matches!(
            name.rsplit('.').next(),
            Some(
                "local"
                    | "lan"
                    | "localhost"
                    | "internal"
                    | "arpa"
                    | "test"
                    | "invalid"
                    | "example"
                    | "home"
                    | "router"
                    | "localdomain"
                    | "m2m"
                    | "bogon"
            )
        )
}

fn render(source: &str, mut rules: BTreeSet<String>) -> String {
    crate::pipeline::general_update::compact_domains(&mut rules);
    let mut result = format!("# DNS only: {source}\n# Rules: {}\n", rules.len());
    for line in rules {
        result.push_str(&line);
        result.push('\n');
    }
    result
}

fn domain(line: &str) -> Option<&str> {
    line.strip_prefix("DOMAIN,")
        .or_else(|| line.strip_prefix("DOMAIN-SUFFIX,"))
}

fn shared_rules(input: &str, usage: FeedUse) -> Result<BTreeSet<String>, String> {
    let rules: BTreeSet<_> = data(input)
        .filter(|line| {
            domain(line).is_some_and(|host| {
                public(host) && (usage == FeedUse::Apple || host.ends_with(".cn"))
            })
        })
        .map(str::to_owned)
        .collect();
    if rules.is_empty() {
        return Err("no usable domains in shared DNS input".into());
    }
    Ok(rules)
}

fn dedicated(
    root: &Path,
    mut apple: BTreeSet<String>,
) -> Result<(String, HashSet<String>), String> {
    let input = read_public(root, &root.join(APPLE_MAPPING))?;
    let mut reserved = HashSet::new();
    let baseline = data(&input)
        .filter(|line| domain(line).is_some_and(|host| public(host) || host == "apple"))
        .map(str::to_owned)
        .collect::<BTreeSet<_>>();
    if !baseline.contains("DOMAIN-SUFFIX,apple.com")
        || !baseline.contains("DOMAIN-SUFFIX,icloud.com")
    {
        return Err("incomplete Apple DNS source".into());
    }
    apple.extend(baseline);
    for rule in &apple {
        let host = domain(rule)
            .filter(|host| public(host) || *host == "apple")
            .ok_or("unexpected AppleDNS rule")?;
        reserved.insert(host.to_owned());
    }
    for file in ["AlibabaDNS.list", "TencentDNS.list", "360DNS.list"] {
        let input = read_public(root, &root.join("rulesets/AdBlockHelper").join(file))?;
        if data(&input).next().is_none() {
            return Err(format!("empty {file}"));
        }
        for line in data(&input) {
            let host = line
                .strip_prefix("DOMAIN-SUFFIX,")
                .filter(|h| public(h))
                .ok_or_else(|| format!("expected a DNS suffix in {file}"))?;
            if !reserved.insert(host.to_owned()) {
                return Err(format!("duplicate DNS zone in {file}: {host}"));
            }
        }
    }
    reserved.extend(
        [
            "doh.pub",
            "18bit.cn",
            "dns.alidns.com",
            "silverleafglow.com",
            "daacc.org",
            "hongtizi.com",
        ]
        .map(str::to_owned),
    );
    Ok((
        render(&format!("DNS_Global_Apple + {SHARED}"), apple),
        reserved,
    ))
}

fn covered(mut host: &str, zones: &HashSet<String>) -> bool {
    loop {
        if zones.contains(host) {
            return true;
        }
        let Some((_, parent)) = host.split_once('.') else {
            return false;
        };
        host = parent;
    }
}

fn convert(
    input: &str,
    reserved: &HashSet<String>,
    mut domains: BTreeSet<String>,
) -> Result<String, String> {
    domains.retain(|line| domain(line).is_some_and(|host| !covered(host, reserved)));
    for line in data(input) {
        let host = line
            .strip_prefix("server=/")
            .and_then(|s| s.strip_suffix("/114.114.114.114"))
            .filter(|h| valid_name(h))
            .ok_or("unexpected dnsmasq source format")?;
        if public(host) && !covered(host, reserved) {
            domains.insert(format!("DOMAIN-SUFFIX,{host}"));
        }
    }
    Ok(render(
        &format!("felixonmars/dnsmasq-china-list (WTFPL-2.0) + {SHARED}"),
        domains,
    ))
}

fn check_china(text: &str, reserved: &HashSet<String>) -> Result<(), String> {
    let mut previous = "";
    let mut count = 0;
    for line in data(text) {
        let host = domain(line).ok_or("unexpected ChinaDNS rule")?;
        if line <= previous || !public(host) || covered(host, reserved) {
            return Err(format!("unexpected ChinaDNS domain: {host}"));
        }
        count += 1;
        previous = line;
    }
    if count < 80_000
        || !text.contains("\nDOMAIN-SUFFIX,jd.com\n")
        || !text.contains("\nDOMAIN-SUFFIX,baidu.com\n")
    {
        return Err("incomplete ChinaDNS list".into());
    }
    Ok(())
}

pub(crate) fn refresh(
    root: &Path,
    feeds: &BTreeMap<String, FeedUse>,
    downloads: &HashMap<String, String>,
) -> Result<(), String> {
    let mut apple = BTreeSet::new();
    let mut mainland = BTreeSet::new();
    let mut dnsmasq = None;
    for (url, &usage) in feeds {
        let input = downloads
            .get(url)
            .ok_or_else(|| format!("missing DNS input: {}", crate::redact_url(url)))?;
        match usage {
            FeedUse::Apple => apple.extend(shared_rules(input, usage)?),
            FeedUse::Mainland => mainland.extend(shared_rules(input, usage)?),
            FeedUse::Dnsmasq if dnsmasq.is_none() => dnsmasq = Some(input),
            _ => return Err("invalid or duplicate DNS input".into()),
        }
    }
    let (apple, reserved) = dedicated(root, apple)?;
    let china = convert(dnsmasq.ok_or("missing dnsmasq feed")?, &reserved, mainland)?;
    check_china(&china, &reserved)?;
    write_snapshot(root, APPLE, &apple)?;
    write_snapshot(root, CHINA, &china)
}

pub(crate) fn validate(root: &Path) -> Result<(), String> {
    let published = read_public(root, &root.join(APPLE))?;
    let (apple, reserved) = dedicated(root, data(&published).map(str::to_owned).collect())?;
    if published != apple {
        return Err("stale AppleDNS list".into());
    }
    check_china(&read_public(root, &root.join(CHINA))?, &reserved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_domains_preserve_exact_scope_without_inheriting_route_options() {
        let input = "DOMAIN,assets.example.cn\nDOMAIN-SUFFIX,example.org\nDOMAIN-SUFFIX,co.uk\nDOMAIN,invalid.cn,DIRECT\nDOMAIN,host.local\nIP-CIDR,17.0.0.0/8\nPROCESS-NAME,example.cn\nDOMAIN-KEYWORD,example.cn";
        assert_eq!(shared_rules(input, FeedUse::Apple).unwrap().len(), 2);
        assert_eq!(
            shared_rules(input, FeedUse::Mainland).unwrap(),
            BTreeSet::from(["DOMAIN,assets.example.cn".to_owned()])
        );
        assert!(shared_rules("<html>temporarily unavailable</html>", FeedUse::Apple).is_err());
    }

    #[test]
    fn dnsmasq_import_never_copies_resolvers_or_disabled_and_dedicated_domains() {
        let input = [
            "cn",
            "co.uk",
            "router.lan",
            "qq.com",
            "wx.qq.com",
            "jd.com",
            "jd.com",
            "notqq.com",
            "127.0.0.1",
        ]
        .map(|host| format!("server=/{host}/114.114.114.114"))
        .join("\n");
        let zones = HashSet::from(["qq.com".to_owned()]);
        let result = convert(
            &format!("{input}\n#server=/disabled.com/114.114.114.114"),
            &zones,
            BTreeSet::new(),
        )
        .unwrap();
        assert_eq!(
            data(&result).collect::<Vec<_>>(),
            ["DOMAIN-SUFFIX,jd.com", "DOMAIN-SUFFIX,notqq.com"]
        );
        assert!(check_china(&result, &zones).is_err());
        assert!(convert("PROCESS-NAME,agent", &zones, BTreeSet::new()).is_err());
    }
}
