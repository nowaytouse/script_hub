//! Territory-specific services, never a blanket ccTLD policy.
use super::{RuleBoundary, compact_domains, read_rules, remove_covered};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

fn destination(rule: &str) -> Option<String> {
    let ("DOMAIN" | "DOMAIN-SUFFIX", host) = rule.split_once(',')? else {
        return None;
    };
    let region =
        match host.rsplit_once('.')?.1 {
            "uk" => "GB".to_owned(),
            cc @ ("jp" | "kr" | "hk" | "mo" | "tw" | "sg" | "my" | "in" | "de" | "fr" | "nl"
            | "lt") => cc.to_ascii_uppercase(),
            _ => return None,
        };
    let site = psl::domain_str(host)?;
    if [
        ".go.jp", ".ac.jp", ".go.kr", ".ac.kr", ".gov.hk", ".gov.tw", ".gov.mo", ".gov.sg",
        ".gov.my", ".gov.in", ".gov.uk", ".gouv.fr", ".gov.lt",
    ]
    .iter()
    .any(|tail| host.ends_with(tail))
    {
        return (!host.contains("ookla")
            && !host.contains("speedtest")
            && host != "fmcoprc.gov.mo")
            .then_some(region);
    }
    // A brand label in an unrelated or privately hosted namespace is not a storefront.
    let (brand, zone) = site.split_once('.')?;
    if zone.contains('.')
        && !matches!(
            zone,
            "co.uk"
                | "co.jp"
                | "ne.jp"
                | "co.kr"
                | "com.hk"
                | "com.tw"
                | "com.sg"
                | "com.my"
                | "co.in"
        )
    {
        return None;
    }
    let media = matches!(
        brand,
        "disney"
            | "disneytickets"
            | "disneymagicmoments"
            | "discoveryplus"
            | "hbogoasia"
            | "20thcenturystudios"
    ) || matches!(
        host,
        "happyon.jp" | "hjholdings.jp" | "streaks.jp" | "espn.co.uk" | "nowe.hk" | "now.com.hk"
    );
    if media && !matches!(region.as_str(), "HK" | "MO" | "TW") {
        return Some(format!("Stream{region}"));
    }
    (media
        || matches!(
            brand,
            "pinterest"
                | "amazon"
                | "aboutamazon"
                | "ebay"
                | "yahoo"
                | "rakuten"
                | "shopee"
                | "lazada"
                | "qoo10"
        )
        || matches!(
            host,
            "mstdn.jp"
                | "mercari.jp"
                | "news1.kr"
                | "yahoo-news.com.hk"
                | "rakuten-bank.co.jp"
                | "ebaycbt.co.kr"
                | "amazonpay.in"
                | "linetv.tw"
                | "linefriends.com.tw"
                | "linegame.jp"
        ))
    .then_some(region)
}

pub(super) fn project(content: &str) -> Result<String, String> {
    let mut output = String::new();
    for rule in content
        .lines()
        .filter_map(|s| crate::rulesets::clean_rule(s, "RegionalServices", &[], false))
    {
        if destination(&rule).is_some() {
            output.push_str(&rule);
            output.push('\n');
        }
    }
    if output.is_empty() {
        return Err("no reviewed regional services in shared feed".into());
    }
    Ok(output)
}

pub(super) fn groups(root: &Path) -> Result<BTreeMap<String, BTreeSet<String>>, String> {
    let snapshot = root.join("rulesets/Sources/compiled/RegionalServices.list");
    if !snapshot.is_file()
        && !root
            .join("rulesets/Sources/Links/RegionalServices_sources.list")
            .exists()
    {
        return Ok(BTreeMap::new());
    }
    let inputs = read_rules(&snapshot)?;
    if inputs.is_empty() {
        return Err("empty RegionalServices snapshot".into());
    }
    let mut groups: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for rule in inputs {
        let owner =
            destination(&rule).ok_or_else(|| format!("unreviewed regional service: {rule}"))?;
        groups.entry(owner).or_default().insert(rule);
    }
    Ok(groups)
}

pub(super) fn plan(
    root: &Path,
    unions: &mut [(String, BTreeSet<String>)],
) -> Result<BTreeMap<String, BTreeSet<String>>, String> {
    let groups = groups(root)?;
    let mut changes = BTreeMap::new();
    if groups.is_empty() {
        return Ok(changes);
    }
    let boundary = RuleBoundary::from_rules(groups.values().flatten());
    let directory = root.join("rulesets/RULE-SET");
    for (name, additions) in groups {
        if let Some((_, rules)) = unions.iter_mut().find(|(target, _)| *target == name) {
            rules.extend(additions);
            continue;
        }
        let path = directory.join(format!("{name}.list"));
        let mut rules = read_rules(&path)?;
        if !additions.is_subset(&rules) {
            rules.extend(additions);
            compact_domains(&mut rules);
            changes.insert(name, rules);
        }
    }
    for name in ["StreamUS", "SocialMedia", "Direct"] {
        let path = directory.join(format!("{name}.list"));
        let mut rules = read_rules(&path)?;
        if remove_covered(&mut rules, &boundary) > 0 {
            if rules.is_empty() {
                return Err(format!("regional projection would empty {name}"));
            }
            changes.insert(name.to_owned(), rules);
        }
    }
    Ok(changes)
}

#[cfg(test)]
mod tests {
    use super::super::{CONSOLIDATED_REGIONS, REGIONAL_SERVICES, read_rules};
    use std::path::Path;

    #[test]
    fn regional_projection_preserves_host_scope_and_excludes_shared_services() {
        let data = concat!(
            "api.amazon.co.jp\n+.ebay.co.uk\n+.apple.jp\n+.youtube.kr\n+.yimg.jp\n",
            "+.gov.uk\n+.flic.kr\n+.amazon.co.jp.invalid\n+.ookla.lancashire.gov.uk\n",
            "+.amazon.org.uk\n+.pinterest.me.uk\n+.disney.org.uk\nDOMAIN-KEYWORD,amazon\n",
        );
        assert_eq!(
            super::project(data).unwrap(),
            "DOMAIN,api.amazon.co.jp\nDOMAIN-SUFFIX,ebay.co.uk\n"
        );
        assert!(super::project("DOMAIN-SUFFIX,jp\n+.co.uk\n+.example.net").is_err());
    }

    #[test]
    fn reviewed_inputs_are_specific_and_can_be_published() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../rulesets/Sources/custom");
        for name in ["RegionalServices_manual", "PublicServices_manual"] {
            let mut rejected = Vec::new();
            for rule in read_rules(&dir.join(format!("{name}.list"))).unwrap() {
                let (_, host) = rule.split_once(',').unwrap();
                if psl::domain_str(host).is_none()
                    || crate::normalize_rule(&rule).is_none()
                    || (name == "RegionalServices_manual" && super::destination(&rule).is_none())
                {
                    rejected.push(rule);
                }
            }
            assert!(rejected.is_empty(), "{rejected:?}");
        }
    }

    #[test]
    fn shared_sources_are_visible_without_granting_cross_region_edits() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for name in ["JP", "KR", "StreamGB"] {
            let info = super::super::template_contributors(&root, name).unwrap();
            assert!(
                info.warnings
                    .iter()
                    .any(|w| w.contains("RegionalServices_manual.list"))
            );
            assert!(
                info.contributors
                    .iter()
                    .all(|c| c.category != "RegionalServices")
            );
        }
    }

    #[test]
    fn published_regional_services_do_not_fall_back_to_the_us() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../rulesets/RULE-SET");
        let proxy = read_rules(&dir.join("GlobalProxy.list")).unwrap();
        let keywords: Vec<_> = proxy
            .iter()
            .filter_map(|r| r.strip_prefix("DOMAIN-KEYWORD,"))
            .collect();
        let fallback = super::RuleBoundary::from_rules(&proxy);
        for file in REGIONAL_SERVICES.iter().chain(CONSOLIDATED_REGIONS) {
            let path = dir.join("../Sources/custom").join(format!("Region_{file}"));
            let output = read_rules(&dir.join(file)).unwrap();
            for rule in read_rules(&path).unwrap() {
                let host = rule.split_once(',').unwrap().1;
                assert!(
                    output.contains(&rule),
                    "missing or broadened {rule} in {file}"
                );
                assert!(!fallback.intersects(&rule), "fallback overlaps {rule}");
                assert!(
                    !keywords.iter().any(|kw| host.contains(kw)),
                    "proxy keyword shadows {host}"
                );
            }
        }
        for rules in super::groups(&dir.join("../..")).unwrap().values() {
            for rule in rules {
                let host = rule.split_once(',').unwrap().1;
                assert!(
                    !keywords.iter().any(|kw| host.contains(kw)),
                    "proxy keyword shadows {host}"
                );
            }
        }
        for (region, host) in [
            ("JP", "amazon.co.jp"),
            ("KR", "pinterest.co.kr"),
            ("KR", "koreaherald.com"),
            ("KR", "heraldcorp.com"),
            ("KR", "yna.co.kr"),
            ("KR", "kakao.com"),
            ("JP", "asahi.com"),
            ("HK", "i-scmp.com"),
            ("SG", "zaobao.com.sg"),
            ("GB", "guim.co.uk"),
            ("TW", "pinterest.tw"),
            ("HK", "hongkongpost.gov.hk"),
            ("MO", "www.gov.mo"),
            ("SG", "lazada.sg"),
            ("MY", "lazada.com.my"),
            ("GB", "ebay.co.uk"),
            ("DE", "pinterest.de"),
            ("FR", "pinterest.fr"),
            ("IN", "ebay.in"),
            ("NL", "pinterest.nl"),
            ("LT", "ebay.lt"),
            ("StreamJP", "happyon.jp"),
            ("StreamKR", "disney.co.kr"),
            ("StreamGB", "discoveryplus.co.uk"),
            ("Direct", "12306.cn"),
            ("Google", "gvt1.com"),
            ("Direct", "digicert.com"),
        ] {
            let output = read_rules(&dir.join(format!("{region}.list"))).unwrap();
            let rule = format!("DOMAIN-SUFFIX,{host}");
            assert!(output.contains(&rule), "missing {host} from {region}");
            assert!(!proxy.contains(&rule), "duplicate {rule}");
        }
        assert!(!proxy.contains("DOMAIN,http"));
        for host in [
            "ocsp.digicert.com",
            "crl.verisign.com",
            "crt.sectigo.com",
            "ocsp.comodoca.com",
        ] {
            assert!(!proxy.contains(&format!("DOMAIN,{host}")));
        }
    }
}
