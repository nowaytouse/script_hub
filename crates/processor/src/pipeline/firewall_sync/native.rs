//! Native DNS fragments: no traffic rules, default resolver or route overrides.
use super::{
    ALIDNS_DOH_BOOTSTRAP, ALIDNS_DOH_HOST, DNS_RAW, DnsMode, VENDORS, portable::mihomo_doh,
};
use crate::filesystem::{read_public, replace_file};
use serde_json::{Value, json};
#[cfg(test)]
use std::collections::HashMap;
use std::{fs, path::Path};

fn feeds(mode: DnsMode) -> impl Iterator<Item = (&'static str, &'static str)> {
    [("AppleDNS.list", ALIDNS_DOH_HOST)]
        .into_iter()
        .chain(VENDORS.iter().map(move |v| (v.file, mode.resolver(v.doh))))
        .chain([("ChinaDNS.list", ALIDNS_DOH_HOST)])
}

#[cfg(test)]
fn render(mut value: Value) -> Result<String, serde_json::Error> {
    // The desktop feature unifies serde_json with preserve_order; keep array priority intact.
    value.sort_all_objects();
    serde_json::to_string_pretty(&value)
}

#[cfg(test)]
fn source(text: &str) -> Result<String, String> {
    let mut groups = HashMap::<String, Vec<String>>::new();
    for line in text
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let (key, host) = match line.split_once(',') {
            Some(("DOMAIN", host)) => ("domain", host),
            Some(("DOMAIN-SUFFIX", host)) => ("domain_suffix", host),
            _ => return Err("non-domain Helper input".into()),
        };
        if !crate::pipeline::helper_hosts::valid_name(host)
            || host.parse::<std::net::IpAddr>().is_ok()
        {
            return Err("invalid Helper domain".into());
        }
        groups.entry(key.into()).or_default().push(host.into());
    }
    if groups.is_empty() {
        return Err("empty Helper source".into());
    }
    crate::pipeline::srs_generator::render_source(groups)
        .and_then(|s| serde_json::from_str::<Value>(&s))
        .and_then(render)
        .map_err(|e| e.to_string())
}

fn profiles(mode: DnsMode) -> (String, Value) {
    let base = DNS_RAW.trim_start_matches("RULE-SET:");
    let mut providers = String::from("rule-providers:\n");
    let ali = mihomo_doh(ALIDNS_DOH_HOST);
    let mut policy = format!(
        "dns:\n  nameserver-policy:\n    '+.{}': '{ali}'\n",
        super::BILI_MCDN
    );
    for (host, resolver) in super::exact_dns_bindings() {
        policy.push_str(&format!("    '{host}': '{}'\n", mihomo_doh(resolver)));
    }
    let mut sets = Vec::new();
    let mut rules = Vec::new();
    let mut servers = vec![json!({
        "type":"hosts", "tag":"hub-bootstrap",
        "predefined":{(ALIDNS_DOH_HOST):ALIDNS_DOH_BOOTSTRAP.split(", ").collect::<Vec<_>>()}
    })];
    for (file, host) in feeds(mode) {
        let name = file.trim_end_matches(".list");
        let tag = format!("hub-{name}");
        let resolver = format!("hub-{host}");
        providers.push_str(&format!("  {tag}:\n    type: http\n    behavior: classical\n    format: text\n    url: {base}{file}\n    interval: 86400\n"));
        policy.push_str(&format!("    'rule-set:{tag}': '{}'\n", mihomo_doh(host)));
        if !servers.iter().any(|s| s["tag"] == resolver) {
            let bootstrap = if host == ALIDNS_DOH_HOST {
                "hub-bootstrap".into()
            } else {
                format!("hub-{ALIDNS_DOH_HOST}")
            };
            servers.push(json!({"type":"https","tag":resolver,"server":host,"path":"/dns-query","domain_resolver":bootstrap}));
        }
        sets.push(json!({"type":"remote","tag":tag,"format":"source","url":format!("{base}SingBox/{name}.json"),"update_interval":"1d"}));
        rules.push(json!({"rule_set":[tag],"action":"route","server":resolver}));
    }
    (
        providers + policy.as_str(),
        json!({"dns":{"servers":servers,"rules":rules},"route":{"rule_set":sets}}),
    )
}

pub(super) fn sync(root: &Path, write: bool) -> Result<(), String> {
    let dir = root.join("rulesets/AdBlockHelper");
    // A partial module export may have only LocalDNS, but never a subset of the five feeds.
    #[cfg(test)]
    if feeds(DnsMode::Unified).all(|(file, _)| !dir.join(file).exists()) {
        return Ok(());
    }
    let mut files = Vec::new();
    if !write {
        for name in [
            "AppleDNS",
            "AlibabaDNS",
            "TencentDNS",
            "360DNS",
            "ChinaDNS",
            "Unified",
            "Vendor",
        ] {
            let path = dir.join("SingBox").join(format!("{name}.json"));
            let content = read_public(root, &path)?;
            let value: Value = serde_json::from_str(&content)
                .map_err(|e| format!("invalid {}: {e}", path.display()))?;
            if !value.is_object()
                || (matches!(name, "Unified" | "Vendor")
                    && (!value["dns"].is_object() || !value["route"].is_object()))
                || (!matches!(name, "Unified" | "Vendor") && !value["rules"].is_array())
            {
                return Err(format!(
                    "invalid native Helper structure: {}",
                    path.display()
                ));
            }
        }
    }
    for mode in DnsMode::ALL {
        let name = mode.label();
        let (yaml, _) = profiles(mode);
        if mode == DnsMode::Unified {
            files.push(("Mihomo/18bit.yaml".into(),format!("# Retired address. Use Unified.yaml instead. DNS filtering is disabled.\n{yaml}")));
        }
        files.push((format!("Mihomo/{name}.yaml"), yaml));
    }
    for (file, mut content) in files {
        let path = dir.join(file);
        if !content.ends_with('\n') {
            content.push('\n');
        }
        if !write || path.symlink_metadata().is_ok() {
            if read_public(root, &path)? == content {
                continue;
            }
            if !write {
                return Err(format!("stale native Helper output: {}", path.display()));
            }
        }
        let parent = path.parent().unwrap();
        if !parent.exists() {
            fs::create_dir(parent).map_err(|e| e.to_string())?;
        }
        if !parent.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return Err(format!(
                "invalid Helper output directory: {}",
                parent.display()
            ));
        }
        replace_file(&path, content.as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn published_dns_fragments_are_identical_with_desktop_features() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .unwrap();
        sync(&root, false).unwrap();
    }

    #[test]
    fn native_dns_preserves_scope_and_never_sets_a_fallback() {
        for mode in DnsMode::ALL {
            let vendor = mode == DnsMode::Vendor;
            let (yaml, config) = profiles(mode);
            assert!(config["route"]["rules"].is_null() && config["dns"]["final"].is_null());
            assert!(!yaml.contains("\n  nameserver:") && !yaml.contains("\nrules:"));
            let media = yaml
                .find("'+.mcdn.bilivideo.cn': 'https://dns.alidns.com/dns-query#DIRECT'")
                .unwrap();
            assert!(media < yaml.find("'rule-set:hub-ChinaDNS'").unwrap());
            for image in ["i0.hdslb.com", "i1.hdslb.com", "i2.hdslb.com"] {
                let binding = format!("'{image}': 'https://dns.alidns.com/dns-query#DIRECT'");
                assert!(
                    yaml.find(&binding).unwrap() < yaml.find("'rule-set:hub-ChinaDNS'").unwrap()
                );
            }
            for (endpoint, doh) in super::super::sensitive_bindings() {
                let address = if doh == ALIDNS_DOH_HOST {
                    "https://dns.alidns.com/dns-query#DIRECT"
                } else {
                    "https://cloudflare-dns.com/dns-query"
                };
                let entry = format!("'{endpoint}': '{address}'");
                assert!(yaml.find(&entry).unwrap() < yaml.find("'rule-set:").unwrap());
                assert!(!config.to_string().contains(endpoint));
            }
            for host in super::super::BIT18_COMPAT_HOSTS {
                assert!(yaml.contains(&format!(
                    "'{host}': 'https://dns.alidns.com/dns-query#DIRECT'"
                )));
            }
            assert!(
                !yaml.contains("adguard") && !yaml.contains("18bit") && !yaml.contains("nextdns")
            );
            for (i, (file, host)) in feeds(mode).enumerate() {
                let tag = format!("hub-{}", file.trim_end_matches(".list"));
                assert!(yaml.contains(&format!(
                    "'rule-set:{tag}': 'https://{host}/dns-query#DIRECT'"
                )));
                assert_eq!(config["route"]["rule_set"][i]["tag"], tag);
                assert_eq!(config["dns"]["rules"][i]["rule_set"][0], tag);
                assert_eq!(config["dns"]["rules"][i]["server"], format!("hub-{host}"));
            }
            assert_eq!(yaml.contains("https://doh.pub/"), vendor);
            assert!(!yaml.contains("https://doh.360.cn/"));
            assert_eq!(
                config["dns"]["servers"][1]["domain_resolver"],
                "hub-bootstrap"
            );
        }
        let input = "DOMAIN,one.example.com\nDOMAIN-SUFFIX,suffix.example.com";
        let result: Value = serde_json::from_str(&source(input).unwrap()).unwrap();
        assert_eq!(
            result["rules"],
            json!([{"domain":["one.example.com"]},{"domain_suffix":["suffix.example.com"]}])
        );
        for invalid in [
            "# empty",
            "DOMAIN,bad,REJECT",
            "DOMAIN,192.0.2.1",
            "IP-CIDR,192.0.2.0/24",
        ] {
            assert!(source(invalid).is_err());
        }
    }
}
