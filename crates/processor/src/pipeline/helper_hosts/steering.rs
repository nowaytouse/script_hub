use super::{valid_name, write_snapshot};
use crate::filesystem::read_public;
use crate::pipeline::source_registry::{FeedUse, VENDORS, Vendor};
use crate::pipeline::{firewall_sync, general_update};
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

pub(crate) fn public(name: &str) -> bool {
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
                public(host)
                    && match usage {
                        FeedUse::Apple => true,
                        FeedUse::Mainland => host.ends_with(".cn"),
                        FeedUse::MainlandOnly => {
                            host.ends_with(".cn")
                                && vendor_zone(host)
                                && !["-test", "staging", "cozetest", "feishu-pre", "cloud", "cdn"]
                                    .iter()
                                    .any(|s| host.contains(s))
                        }
                        _ => false,
                    }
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
    // Import exact CDN aliases and regional storefronts, not third-party brand registrations.
    let mapping = read_public(root, &root.join(APPLE_MAPPING))?;
    let baseline = general_update::read_apple_source_domain_rules(root)?;
    if !baseline.contains("DOMAIN-SUFFIX,apple.com")
        || !baseline.contains("DOMAIN-SUFFIX,icloud.com")
    {
        return Err("incomplete Apple DNS source".into());
    }
    apple.extend(baseline);
    apple.extend(
        data(&mapping)
            .filter(|rule| {
                rule.strip_prefix("DOMAIN-SUFFIX,").is_some_and(|host| {
                    matches!(
                        host.split_once('.'),
                        Some(("apple" | "icloud" | "itunes", _))
                    ) && psl::domain_str(host) == Some(host)
                })
            })
            .map(str::to_owned),
    );
    apple.extend(
        [
            "apple",
            "apple.cn",
            "apple.com.cn",
            "icloud.cn",
            "icloud.com.cn",
            "apple-livephotoskit.com",
            "appleid.com",
            "apple-pay.com",
            "facetime.net",
            "icloud-sandbox.com",
            "apzones.com",
            "applemusic.com",
            "musickit.net",
            "iwork.com",
            "mac.com",
            "shazam.com",
            "apple-dns.cn",
            "apple-dns.com",
            "apple-dns.com.cn",
            "apple-maps.cn",
            "appleschoolcontent.com",
            "axm-usercontent-apple.com",
        ]
        .map(|host| format!("DOMAIN-SUFFIX,{host}")),
    );
    apple.extend(
        [
            "notary-submissions-prod.s3-accelerate.amazonaws.com",
            "notary-submissions-prod.s3.us-west-2.amazonaws.com",
            "appldnld.apple.com.edgesuite.net",
        ]
        .map(|host| format!("DOMAIN,{host}")),
    );
    if !["aaplimg.com", "cdn-apple.com", "apple-dns.net", "me.com"]
        .iter()
        .all(|host| apple.contains(&format!("DOMAIN-SUFFIX,{host}")))
    {
        return Err("incomplete Apple service feed".into());
    }
    let local = super::load(root)?;
    let mut reserved: HashSet<_> = firewall_sync::system_hosts(false, &local)
        .into_iter()
        .filter(|name| public(name))
        .map(str::to_owned)
        .collect();
    for rule in &apple {
        let host = domain(rule)
            .filter(|host| public(host) || *host == "apple")
            .ok_or("unexpected AppleDNS rule")?;
        reserved.insert(host.to_owned());
    }
    reserved.extend(
        [
            "18bit.cn",
            "dns.pub",
            "silverleafglow.com",
            "daacc.org",
            "hongtizi.com",
        ]
        .map(str::to_owned),
    );
    reserved.extend(VENDORS.iter().map(|v| v.doh.to_owned()));
    Ok((
        render(
            &format!("Apple services + reviewed CDN aliases + {SHARED}"),
            apple,
        ),
        reserved,
    ))
}

fn covered(host: &str, zones: &HashSet<String>) -> bool {
    crate::dns_name::ancestors(host).any(|zone| zones.contains(zone))
}

fn vendor_zone(host: &str) -> bool {
    // Keep only registrable domestic service zones, not resolver or multi-tenant namespaces.
    public(host)
        && psl::domain_str(host) == Some(host)
        && matches!(host.rsplit('.').next(), Some("cn" | "com" | "net" | "org"))
        && !host.contains("dns")
        && !matches!(
            host,
            "myqcloud.com"
                | "my-qcloud.com"
                | "aliyuncs.com"
                | "qcloudapps.com"
                | "cloudbase.net"
                | "tcloudbase.net"
                | "tcloudbaseapp.com"
                | "wxcloudrun.com"
                | "alicloudapi.com"
                | "cdngslb.com"
                | "qcloudcos.com"
                | "qcloudcdn.com"
        )
}

fn vendor_rules(vendor: &Vendor, input: &str, mainland: &BTreeSet<String>) -> BTreeSet<String> {
    let mut rules: BTreeSet<_> = data(input)
        .filter(|line| {
            line.strip_prefix("DOMAIN-SUFFIX,").is_some_and(vendor_zone) && mainland.contains(*line)
        })
        .map(str::to_owned)
        .collect();
    rules.extend(
        vendor
            .core
            .iter()
            .map(|host| format!("DOMAIN-SUFFIX,{host}")),
    );
    rules
}

fn check_vendor(vendor: &Vendor, text: &str, reserved: &mut HashSet<String>) -> Result<(), String> {
    let mut count = 0;
    let mut core_count = 0;
    let mut previous = "";
    for line in data(text) {
        let host = line
            .strip_prefix("DOMAIN-SUFFIX,")
            .ok_or("expected vendor suffix")?;
        let core = vendor.core.contains(&host);
        if host <= previous || !(core || vendor_zone(host)) || covered(host, reserved) {
            return Err(format!(
                "invalid or conflicting entry in {}: {host}",
                vendor.file
            ));
        }
        reserved.insert(host.to_owned());
        previous = host;
        count += 1;
        core_count += usize::from(core);
    }
    if count < vendor.minimum || core_count != vendor.core.len() {
        return Err(format!("incomplete vendor DNS list: {}", vendor.file));
    }
    Ok(())
}

fn convert(input: &str, mut domains: BTreeSet<String>) -> Result<BTreeSet<String>, String> {
    for line in data(input) {
        let host = line
            .strip_prefix("server=/")
            .and_then(|s| s.strip_suffix("/114.114.114.114"))
            .filter(|h| valid_name(h))
            .ok_or("unexpected dnsmasq source format")?;
        if public(host) {
            domains.insert(format!("DOMAIN-SUFFIX,{host}"));
        }
    }
    Ok(domains)
}

fn china_dns(mut domains: BTreeSet<String>, reserved: &HashSet<String>) -> String {
    domains.retain(|line| domain(line).is_some_and(|host| !covered(host, reserved)));
    render(
        &format!(
            "felixonmars/dnsmasq-china-list (WTFPL-2.0) + MetaCubeX/meta-rules-dat (GPL-3.0) + {SHARED}"
        ),
        domains,
    )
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
    let mut vendors = BTreeMap::new();
    for (url, &usage) in feeds {
        let input = downloads
            .get(url)
            .ok_or_else(|| format!("missing DNS input: {}", crate::redact_url(url)))?;
        match usage {
            FeedUse::Apple => apple.extend(shared_rules(input, usage)?),
            FeedUse::Mainland | FeedUse::MainlandOnly => {
                mainland.extend(shared_rules(input, usage)?)
            }
            FeedUse::Vendor(v) if vendors.insert(v.file, input).is_none() => (),
            FeedUse::Dnsmasq if dnsmasq.is_none() => dnsmasq = Some(input),
            _ => return Err("invalid or duplicate DNS input".into()),
        }
    }
    let (apple, mut reserved) = dedicated(root, apple)?;
    let mainland = convert(dnsmasq.ok_or("missing dnsmasq feed")?, mainland)?;
    let mut outputs = Vec::new();
    for vendor in VENDORS {
        let input = vendors
            .get(vendor.file)
            .ok_or_else(|| format!("missing vendor source: {}", vendor.source))?;
        let rules = vendor_rules(vendor, input, &mainland);
        let text = render(
            &format!(
                "MetaCubeX/meta-rules-dat (GPL-3.0) {} + mainland DNS overlap and reviewed roots",
                vendor.source
            ),
            rules,
        );
        check_vendor(vendor, &text, &mut reserved)?;
        outputs.push((vendor.file, text));
    }
    let china = china_dns(mainland, &reserved);
    check_china(&china, &reserved)?;
    for (file, text) in outputs {
        write_snapshot(root, &format!("rulesets/AdBlockHelper/{file}"), &text)?;
    }
    write_snapshot(root, APPLE, &apple)?;
    write_snapshot(root, CHINA, &china)
}

pub(crate) fn validate(root: &Path) -> Result<(), String> {
    let published = read_public(root, &root.join(APPLE))?;
    let (apple, mut reserved) = dedicated(root, data(&published).map(str::to_owned).collect())?;
    if published != apple {
        return Err("stale AppleDNS list".into());
    }
    for vendor in VENDORS {
        let text = read_public(root, &root.join("rulesets/AdBlockHelper").join(vendor.file))?;
        check_vendor(vendor, &text, &mut reserved)?;
    }
    check_china(&read_public(root, &root.join(CHINA))?, &reserved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vendor_sources_move_only_confirmed_zones_and_allow_them_to_expire() {
        let vendor = Vendor {
            source: "example.list",
            file: "VendorDNS.list",
            doh: "resolver.example.org",
            minimum: 2,
            core: &["owned.cn"],
        };
        let candidates = "DOMAIN-SUFFIX,app.cn\nDOMAIN-SUFFIX,api.app.cn\nDOMAIN-SUFFIX,shared.co.uk\nDOMAIN-SUFFIX,other.com\nDOMAIN-SUFFIX,cloudbase.net\nDOMAIN-SUFFIX,cn\nDOMAIN-SUFFIX,host.lan\nDOMAIN-SUFFIX,foo.org";
        let mainland = data(candidates).map(str::to_owned).collect();
        let feed = format!("{candidates}\nDOMAIN-SUFFIX,overseas.com")
            .replace("DOMAIN-SUFFIX,other.com", "DOMAIN,other.com")
            .replace("DOMAIN-SUFFIX,foo.org", "DOMAIN-SUFFIX,foo.org,REJECT");
        let approved = vendor_rules(&vendor, &feed, &mainland);
        assert_eq!(
            approved,
            BTreeSet::from([
                "DOMAIN-SUFFIX,app.cn".into(),
                "DOMAIN-SUFFIX,owned.cn".into()
            ])
        );
        let mut reserved = HashSet::new();
        let rendered = render("test", approved);
        check_vendor(&vendor, &rendered, &mut reserved).unwrap();
        assert!(check_vendor(&vendor, &rendered, &mut reserved).is_err());
        let next = vendor_rules(&vendor, "DOMAIN-SUFFIX,other.com", &mainland);
        assert!(!next.contains("DOMAIN-SUFFIX,app.cn"));
        assert!(!china_dns(mainland, &reserved).contains("app.cn"));
        assert!(check_vendor(&vendor, "DOMAIN-SUFFIX,owned.cn", &mut HashSet::new()).is_err());
    }

    #[test]
    fn mainland_supplements_keep_domestic_service_names_only() {
        let names = "DOMAIN-SUFFIX,jd.com.cn\nDOMAIN-SUFFIX,bytedance.cn\nDOMAIN-SUFFIX,global.com\nDOMAIN-SUFFIX,sharedcloud.cn\nDOMAIN-SUFFIX,foo.cdn.cn\nDOMAIN-SUFFIX,foo-test.cn\nDOMAIN-SUFFIX,corp-dns.cn\nDOMAIN-SUFFIX,co.uk\nDOMAIN-SUFFIX,cn\nIP-CIDR,17.0.0.0/8";
        assert_eq!(
            shared_rules(names, FeedUse::MainlandOnly).unwrap(),
            BTreeSet::from([
                "DOMAIN-SUFFIX,bytedance.cn".into(),
                "DOMAIN-SUFFIX,jd.com.cn".into()
            ])
        );
        assert!(!FeedUse::MainlandOnly.routes());
    }

    #[test]
    fn service_dns_preserves_apple_aliases_and_reserves_device_and_resolver_names() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let services = ["aaplimg.com", "cdn-apple.com", "apple-dns.net", "me.com"]
            .map(|host| format!("DOMAIN-SUFFIX,{host}"))
            .into_iter()
            .collect();
        let (apple, reserved) = dedicated(&root, services).unwrap();
        for required in [
            "DOMAIN-SUFFIX,apple.com",
            "DOMAIN-SUFFIX,icloud.com.cn",
            "DOMAIN-SUFFIX,apple.co.jp",
            "DOMAIN-SUFFIX,applemusic.com",
            "DOMAIN,apple.com.edgesuite.net",
        ] {
            assert!(data(&apple).any(|row| row == required), "{required}");
        }
        for unrelated in [
            "airport.brussels",
            "bestshoesale2014.net",
            "apple.comscoreresearch.com",
            "edgesuite.net",
        ] {
            assert!(!covered(unrelated, &reserved), "{unrelated}");
        }
        for host in [
            "miwifi.com",
            "www.miwifi.com",
            "leike.cc",
            "tendawifi.com",
            "doh.360.cn",
            "doh.pub",
            "dns.pub",
            "dns.alidns.com",
            "doh.18bit.cn",
        ] {
            assert!(covered(host, &reserved), "{host}");
        }
        assert!(!covered("notmiwifi.com", &reserved));
        assert!(dedicated(&root, BTreeSet::new()).is_err());
    }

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
            BTreeSet::new(),
        )
        .unwrap();
        let result = china_dns(result, &zones);
        assert_eq!(
            data(&result).collect::<Vec<_>>(),
            ["DOMAIN-SUFFIX,jd.com", "DOMAIN-SUFFIX,notqq.com"]
        );
        assert!(check_china(&result, &zones).is_err());
        assert!(convert("PROCESS-NAME,agent", BTreeSet::new()).is_err());
    }
}
