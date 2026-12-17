use chrono::{DateTime, SecondsFormat, Utc};
use ipnet::IpNet;
use serde::Deserialize;
use std::collections::BTreeSet;
use std::sync::LazyLock;

pub const DROP_V4: &str = "https://www.spamhaus.org/drop/drop_v4.json";
pub const DROP_V6: &str = "https://www.spamhaus.org/drop/drop_v6.json";
pub(super) const TERMS: &str = "https://www.spamhaus.org/drop/terms/";

pub struct DropFeed {
    pub networks: Vec<IpNet>,
    pub source: &'static str,
    pub timestamp: i64,
    pub date: String,
    pub copyright: String,
    pub terms: &'static str,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Record<'a> {
    cidr: &'a str,
    // Spamhaus sometimes publishes an explicit null. A missing key is still schema drift.
    #[serde(borrow, deserialize_with = "Deserialize::deserialize")]
    rir: Option<&'a str>,
    sblid: &'a str,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Footer<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    records: usize,
    size: usize,
    timestamp: i64,
    copyright: &'a str,
    terms: &'a str,
}

// IANA special-purpose registries, including publicly reachable shared protocol services.
static SPECIAL: LazyLock<Vec<IpNet>> = LazyLock::new(|| {
    "0.0.0.0/8 10.0.0.0/8 100.64.0.0/10 127.0.0.0/8 169.254.0.0/16 172.16.0.0/12 \
     192.0.0.0/24 192.0.2.0/24 192.31.196.0/24 192.52.193.0/24 192.88.99.0/24 \
     192.168.0.0/16 192.175.48.0/24 198.18.0.0/15 198.51.100.0/24 203.0.113.0/24 \
     224.0.0.0/4 240.0.0.0/4 2001::/23 2001:db8::/32 2002::/16 2620:4f:8000::/48 3fff::/20"
        .split_ascii_whitespace()
        .map(|network| network.parse().expect("static special-use network"))
        .collect()
});

pub(super) fn allowed_network(network: &IpNet, v4: bool) -> bool {
    let allowed = match network {
        IpNet::V4(n) => v4 && n.prefix_len() >= 12,
        IpNet::V6(n) => !v4 && n.prefix_len() >= 29 && n.addr().segments()[0] & 0xe000 == 0x2000,
    };
    allowed
        && network.addr() == network.network()
        && !SPECIAL
            .iter()
            .any(|s| s.contains(network) || network.contains(s))
}

pub(super) fn valid_notice(notice: &str) -> bool {
    notice
        .strip_prefix("(c) ")
        .and_then(|s| s.strip_suffix(" The Spamhaus Project SLU"))
        .is_some_and(|year| year.len() == 4 && year.bytes().all(|b| b.is_ascii_digit()))
}

pub fn parse(source: &str, text: &str, now: DateTime<Utc>) -> Result<DropFeed, String> {
    let (source, v4) = match source {
        DROP_V4 => (DROP_V4, true),
        DROP_V6 => (DROP_V6, false),
        _ => return Err("unrecognized DROP feed URL".into()),
    };
    if text.len() > 2 * 1024 * 1024 {
        return Err("oversized DROP feed".into());
    }
    let (data, footer) = text
        .strip_suffix('\n')
        .and_then(|s| s.rsplit_once('\n'))
        .ok_or("missing final DROP metadata record")?;
    let footer: Footer = serde_json::from_str(footer).map_err(|_| "invalid DROP footer")?;
    if footer.kind != "metadata"
        || footer.terms != TERMS
        || footer.size != data.len() + 1
        || !(1..=16_384).contains(&footer.records)
        || data.lines().count() != footer.records
    {
        return Err("invalid DROP type, terms, byte count or record count".into());
    }
    let date = DateTime::<Utc>::from_timestamp(footer.timestamp, 0)
        .filter(|_| (946_684_800..=now.timestamp() + 900).contains(&footer.timestamp))
        .ok_or("invalid DROP last-change timestamp")?;
    if !valid_notice(footer.copyright) {
        return Err("unrecognized DROP copyright notice".into());
    }

    let mut networks = BTreeSet::new();
    let mut addresses = 0u128;
    for (index, line) in data.lines().enumerate() {
        let error = |reason: &str| {
            format!(
                "invalid or unsafe DROP record at line {}: {reason}",
                index + 1
            )
        };
        let row: Record = serde_json::from_str(line).map_err(|_| error("schema"))?;
        if let Some(rir) = row.rir
            && !["arin", "ripencc", "apnic", "lacnic", "afrinic"]
                .iter()
                .any(|r| r.eq_ignore_ascii_case(rir))
        {
            return Err(error("unknown RIR"));
        }
        if !row.sblid.strip_prefix("SBL").is_some_and(|n| {
            !n.is_empty() && n.len() <= 12 && n.bytes().all(|b| b.is_ascii_digit())
        }) {
            return Err(error("SBL identifier"));
        }
        let network = row
            .cidr
            .parse::<IpNet>()
            .map_err(|_| error("CIDR syntax"))?;
        // Reject broader future allocations for review rather than widening current DROP scope.
        if !allowed_network(&network, v4) {
            return Err(error("network policy"));
        }
        if networks.insert(network) {
            addresses += 1u128 << (if v4 { 32 } else { 128 } - network.prefix_len());
            // Bound the family as a whole too, not just an individual prefix.
            if addresses > (1u128 << if v4 { 26 } else { 104 }) {
                return Err("DROP total address coverage exceeds the review limit".into());
            }
        }
    }
    Ok(DropFeed {
        source,
        timestamp: footer.timestamp,
        date: date.to_rfc3339_opts(SecondsFormat::Secs, true),
        copyright: footer.copyright.into(),
        terms: TERMS,
        networks: networks.into_iter().collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const NOW: i64 = 1_798_000_000;
    fn now() -> DateTime<Utc> {
        DateTime::from_timestamp(NOW, 0).unwrap()
    }
    fn row(cidr: &str) -> String {
        json!({"cidr":cidr, "rir":"arin", "sblid":"SBL123"}).to_string()
    }
    fn fixture(rows: &[String], timestamp: i64) -> String {
        let mut data = String::new();
        for item in rows {
            data.push_str(item);
            data.push('\n');
        }
        let footer = json!({"type":"metadata","timestamp":timestamp,"records":rows.len(),"size":data.len(),
            "copyright":"(c) 2026 The Spamhaus Project SLU","terms":TERMS});
        format!("{data}{footer}\n")
    }

    #[test]
    fn preserves_exact_networks_and_metadata_after_counting_raw_duplicates() {
        let v4 = fixture(&[row("8.8.8.8/32"), row("8.8.8.8/32")], NOW);
        let feed = parse(DROP_V4, &v4, now()).unwrap();
        assert_eq!(feed.networks, vec!["8.8.8.8/32".parse::<IpNet>().unwrap()]);
        assert_eq!(feed.source, DROP_V4);
        assert_eq!(feed.timestamp, NOW);
        assert_eq!(feed.date, now().to_rfc3339_opts(SecondsFormat::Secs, true));
        assert_eq!(feed.copyright, "(c) 2026 The Spamhaus Project SLU");
        assert_eq!(feed.terms, TERMS);
        // Last change is not last retrieval; unchanged v6 data can be older than a daily poll.
        let v6 = fixture(&[row("2606:4700:0000:0000::/48")], NOW - 10 * 86_400);
        assert_eq!(
            parse(DROP_V6, &v6, now()).unwrap().networks[0].to_string(),
            "2606:4700::/48"
        );
    }

    #[test]
    fn explicit_null_rir_does_not_bypass_drop_record_checks() {
        let valid = r#"{"cidr":"45.125.65.0/24","sblid":"SBL701760","rir":null}"#;
        let parse_row = |s: &str| parse(DROP_V4, &fixture(&[s.into()], NOW), now());
        assert_eq!(
            parse_row(valid).unwrap().networks[0].to_string(),
            "45.125.65.0/24"
        );
        for bad in [
            valid.replace(r#","rir":null"#, ""),
            valid.replace("null", "123"),
            valid.replace("null", r#""unknown""#),
            valid.replace("SBL701760", "bad"),
            valid.replace("45.125.65.0/24", "127.0.0.0/24"),
        ] {
            assert!(parse_row(&bad).is_err());
        }
    }

    #[test]
    fn refuses_special_wrong_family_and_non_network_prefixes() {
        for cidr in [
            "0.0.0.0/0",
            "8.0.0.0/8",
            "10.0.0.0/12",
            "203.0.112.0/23",
            "224.0.0.0/24",
            "8.8.8.8/24",
            "8.8.8.8",
            "2606:4700::/48",
        ] {
            assert!(
                parse(DROP_V4, &fixture(&[row(cidr)], NOW), now()).is_err(),
                "{cidr}"
            );
        }
        for cidr in [
            "::/0",
            "fc00::/48",
            "::ffff:808:808/128",
            "2001:db8::/32",
            "3fff::/32",
            "2002::/48",
            "2606::/20",
            "2606:4700::1/48",
            "8.8.8.8/32",
        ] {
            assert!(
                parse(DROP_V6, &fixture(&[row(cidr)], NOW), now()).is_err(),
                "{cidr}"
            );
        }
    }

    #[test]
    fn individually_allowed_prefixes_cannot_assemble_an_oversized_block() {
        let prefixes: Vec<_> = (0..65)
            .map(|i| row(&format!("{}.{}.0.0/12", 11 + i / 16, i % 16 * 16)))
            .collect();
        assert!(parse(DROP_V4, &fixture(&prefixes[..64], NOW), now()).is_ok());
        assert_eq!(
            parse(DROP_V4, &fixture(&prefixes, NOW), now())
                .err()
                .as_deref(),
            Some("DROP total address coverage exceeds the review limit")
        );
    }

    #[test]
    fn rejects_partial_wrong_schema_and_untrusted_header_data() {
        let line = row("8.8.8.8/32");
        let valid = fixture(std::slice::from_ref(&line), NOW);
        for bad in [
            line.clone(),
            valid.trim_end().to_string(),
            fixture(&[], NOW),
            valid.replacen(&line, "", 1),
            valid.replacen("SBL123", "SBL1234", 1),
            valid.replace("\"records\":1", "\"records\":2"),
            valid.replace(TERMS, "https://unreviewed.invalid/"),
            valid.replace("2026 The", "2026\\n# The"),
            valid.replace(&line, &format!("{line}\n{line}")),
            fixture(
                &[r#"{"asn":64500,"rir":"arin","sblid":"SBL1"}"#.into()],
                NOW,
            ),
            fixture(&[line.replace("SBL123", "123")], NOW),
            fixture(&[line.replace("arin", "unknown")], NOW),
            fixture(std::slice::from_ref(&line), NOW + 901),
            fixture(&[line], 0),
        ] {
            assert!(parse(DROP_V4, &bad, now()).is_err());
        }
        assert!(parse("https://other.invalid/drop_v4.json", &valid, now()).is_err());
    }
}
