//! Cross-check exact destinations before admitting them to the existing IP pipeline.
use super::{AdBlockManager, SourceEntry};
use crate::filesystem::read_public_bounded;
use crate::promax::drop_feed::allowed_network;
use ipnet::Ipv4Net;
use std::collections::{BTreeMap, HashMap};
use std::net::Ipv4Addr;

const TIF: &str = "https://raw.githubusercontent.com/hagezi/dns-blocklists/main/ips/tif.txt";
const IPSUM: &str = "https://raw.githubusercontent.com/stamparm/ipsum/master/levels/7.txt";

pub(super) fn configured(entries: &[SourceEntry]) -> Result<bool, String> {
    let pair: Vec<_> = entries
        .iter()
        .filter(|e| e.kind == "ip-consensus" || matches!(e.source.as_str(), TIF | IPSUM))
        .collect();
    if pair.is_empty() {
        return Ok(false);
    }
    if pair.len() != 2
        || ![TIF, IPSUM].iter().all(|url| {
            pair.iter().any(|e| {
                e.source == *url
                    && e.kind == "ip-consensus"
                    && e.policy == "REJECT"
                    && e.category.as_deref() == Some("Security")
            })
        })
    {
        return Err(
            "IP consensus requires both reviewed Security sources with REJECT fallback".into(),
        );
    }
    Ok(true)
}

fn parse_feed(body: &str) -> Result<BTreeMap<Ipv4Addr, Option<&'static str>>, String> {
    let mut rows = BTreeMap::new();
    for (index, line) in body.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let invalid = || format!("invalid or duplicate IPv4 entry at line {}", index + 1);
        let (address, policy) = match line.split_once('=') {
            Some((ip, action)) => (
                ip.trim(),
                Some(action_policy(action.trim()).ok_or_else(invalid)?),
            ),
            None => (line, None),
        };
        let address = address.parse::<Ipv4Addr>().map_err(|_| invalid())?;
        if rows.insert(address, policy).is_some() {
            return Err(invalid());
        }
    }
    Ok(rows)
}

pub(super) fn action_policy(action: &str) -> Option<&'static str> {
    match action {
        "drop" => Some("REJECT-DROP"),
        "reject" => Some("REJECT"),
        _ => None,
    }
}

fn exclude(
    rows: &mut BTreeMap<Ipv4Addr, &'static str>,
    lines: impl Iterator<Item = impl AsRef<str>>,
) -> Result<(), String> {
    for line in lines {
        let Some(rest) = line.as_ref().strip_prefix("IP-CIDR,") else {
            continue;
        };
        let net = rest
            .split(',')
            .next()
            .unwrap_or_default()
            .parse::<Ipv4Net>()
            .map_err(|_| "invalid IP exclusion")?;
        while let Some((&addr, _)) = rows.range(net.network()..=net.broadcast()).next() {
            rows.remove(&addr);
        }
    }
    Ok(())
}

impl AdBlockManager {
    pub(super) fn add_consensus_ips(
        &mut self,
        downloads: &HashMap<String, String>,
        drop_list: &str,
    ) -> Result<(), String> {
        let feed = |url: &str| parse_feed(downloads.get(url).ok_or("missing paired IP feed")?);
        let tif = feed(TIF)?;
        let scores = feed(IPSUM)?;
        if tif.len() < 10000 || scores.len() < 50 {
            return Err("suspected truncated IP feed".into());
        }
        let mut rows = BTreeMap::new();
        for (ip, policy) in scores {
            let Some(&other) = tif.get(&ip) else { continue };
            if !allowed_network(&std::net::IpAddr::V4(ip).into(), true) {
                continue;
            }
            if matches!((policy,other), (Some(a),Some(b)) if a!=b) {
                return Err("conflicting explicit IP actions".into());
            }
            rows.insert(ip, policy.or(other).unwrap_or("REJECT"));
        }
        // Reject anomalous snapshots as a unit, never publish a truncated prefix.
        if rows.is_empty() || rows.len() > 4096 {
            return Err("unexpected IP consensus size".into());
        }
        let count = rows.len();
        exclude(&mut rows, drop_list.lines())?;
        exclude(
            &mut rows,
            self.rules
                .values()
                .flat_map(|categories| categories.values().flatten()),
        )?;
        for entry in
            std::fs::read_dir(self.root_dir.join("rulesets/RULE-SET")).map_err(|e| e.to_string())?
        {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path
                .file_name()
                .is_some_and(|n| n.to_string_lossy().ends_with("_ip.list"))
            {
                let text = read_public_bounded(&self.root_dir, &path, 8 * 1024 * 1024)?;
                exclude(&mut rows, text.lines())?;
            }
        }
        println!(
            "[INFO] IP consensus: {count} shared public IPv4, {} new candidates before safety checks",
            rows.len()
        );
        self.current_source = "HaGeZi TIF + IPsum 7".into();
        self.current_line = 0;
        for (ip, policy) in rows {
            self.add_rule_line(&format!("IP-CIDR,{ip}/32,no-resolve"), policy, "Security");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paired_feeds_require_exact_public_overlap_and_preserve_actions() {
        let root = std::env::temp_dir().join(format!("promax-pair-{}", std::process::id()));
        let dir = root.join("rulesets/RULE-SET");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("Service_ip.list"),
            "IP-CIDR,93.184.216.8/29,no-resolve\n",
        )
        .unwrap();
        let mut manager = AdBlockManager::new(root.clone());
        let feed = |size, drop_ip| {
            (1..=size)
                .map(|n| {
                    let ip = Ipv4Addr::from(0x5db8d800_u32 + n);
                    if n == drop_ip {
                        format!("{ip} = drop\n")
                    } else {
                        format!("{ip}\n")
                    }
                })
                .collect::<String>()
        };
        let mut downloads = HashMap::from([
            (TIF.into(), feed(10000_u32, 1)),
            (IPSUM.into(), feed(50_u32, 2)),
        ]);
        manager
            .add_consensus_ips(&downloads, "IP-CIDR,93.184.216.4/32,no-resolve")
            .unwrap();
        let module = manager.generate_module(&[], "cdn").content;
        let lines = super::super::tests::compiled_ip_rewrite_lines(&module);
        assert_eq!(lines.len(), 41);
        assert!(lines.contains(&"93.184.216.1 = drop"));
        assert!(lines.contains(&"93.184.216.2 = drop"));
        assert!(lines.contains(&"93.184.216.3 = reject"));
        assert!(!lines.contains(&"93.184.216.8 = reject"));
        downloads.insert(
            IPSUM.into(),
            downloads[IPSUM].replacen(".1\n", ".1 = reject\n", 1),
        );
        assert!(
            manager
                .add_consensus_ips(&downloads, "")
                .unwrap_err()
                .contains("conflicting")
        );
        downloads.remove(TIF);
        assert!(manager.add_consensus_ips(&downloads, "").is_err());
        assert!(parse_feed("93.184.216.1\n93.184.216.1 = drop").is_err());
        assert!(parse_feed("93.184.216.1 = reflect").is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
}
