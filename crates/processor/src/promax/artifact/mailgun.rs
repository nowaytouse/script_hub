//! One transition only: AdguardTeam/cname-trackers#13 removed Mailgun.
//! Remove this review after the four replacement shards have shipped.
use super::{ArtifactKind, GeneratedArtifact};
use crate::filesystem::read_public_bounded;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::Path;

const CATEGORY: &str = "Privacy_CNAME";
const OLD: u64 = 385_958;
const RETIRED: u64 = 357_889;
const REMAINING: u64 = 27_953;
const SHARDS: [&str; 4] = [
    "6dae01af5665ab915c061b6767e21ecb4ba0c89d70e6dfa0ae0ef57bcd12aa6c",
    "1e68462410763c36543bc6df4f3073ebdf95c09a2f15158e14c7a4d184d8b77a",
    "7c222f16ec36649cddeb4ee5165a0135ab1a0c81821fbb9efa95ab75bb16b037",
    "560c6bba6e1766e38a6a2867df762e86b4bdbf644c5a73ba23edfca1f0cee16f",
];
// AdguardTeam/cname-trackers@b5e15b90ebbe4f3fcfb8a8e384dbe61369537d54
const INPUTS: [(&str, &str); 2] = [
    (
        "https://raw.githubusercontent.com/AdguardTeam/cname-trackers/master/data/combined_disguised_trackers_justdomains.txt",
        "dfc09ab6e39e87c5ab7354fd0137ddf6abc74acf8b7dd37e0e1a486ab8632488",
    ),
    (
        "https://raw.githubusercontent.com/AdguardTeam/cname-trackers/master/data/combined_disguised_mail_trackers_justdomains.txt",
        "a1a2561f7a86104298396578ce6bd5bf5f7dffb7db87fdaedd52420c6efcaa02",
    ),
];

// Reproduce from data/combined_disguised_mail_trackers.json at bf41e00d1496cf39c0ccd9897afd1135cf474efd.
// Old catalog minus both new inputs, sorted ASCII hostnames with final LF. Of these, only
// targets equal to mailgun.org or ending in .mailgun.org receive credit (SHA256 of those hosts:
// bcc50e8a8a584e1b3c2513aa0dc8897d25357bef58f3cf43d87b0bad6ce7b309). The other 116 stay charged.
const DELTA: &str = "2e746c3303b15e6a871c3c80f20b07d6a57157f8fde9323426bcce0e8971bb15";

fn verify(data: &str, expected: &str) -> Result<(), String> {
    use std::fmt::Write;
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(data.as_bytes()) {
        write!(hex, "{byte:02x}").expect("writing to a string cannot fail");
    }
    if hex != expected {
        return Err("unreviewed CNAME migration input, refusing the Mailgun adjustment".into());
    }
    Ok(())
}

fn rows(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .map(str::trim)
        .filter(|row| !row.is_empty() && !row.starts_with(['#', ';']))
}

fn shard_name(index: usize) -> String {
    format!("rulesets/AdBlock/AdBlock_Privacy_CNAME_{index:02}.list")
}

fn current_hosts(inputs: &HashMap<String, String>) -> Result<HashSet<&str>, String> {
    let mut domains = HashSet::new();
    for (key, checksum) in INPUTS {
        let body = inputs
            .get(key)
            .ok_or("missing official CNAME migration input")?;
        verify(body, checksum)?;
        domains.extend(rows(body));
    }
    Ok(domains)
}

#[derive(Default)]
struct Coverage<'a> {
    ordinary: HashSet<&'a str>,
    cname: HashSet<&'a str>,
    suffixes: HashSet<&'a str>,
}

impl<'a> Coverage<'a> {
    fn staged(
        root: &Path,
        artifacts: &'a [GeneratedArtifact],
        hosts: &HashSet<&str>,
    ) -> Result<Self, String> {
        let mut covered = Self::default();
        let mut seen = HashSet::new();
        let mut cname_paths: HashSet<_> = (1..=4).map(|i| root.join(shard_name(i))).collect();
        let dir = root.join("rulesets/AdBlock");
        for a in artifacts
            .iter()
            .filter(|a| a.kind == ArtifactKind::ExternalRuleset)
        {
            let Some(file) = a.target.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if a.target.parent() != Some(dir.as_path())
                || !file.starts_with("AdBlock_")
                || !file.ends_with(".list")
            {
                continue;
            }
            if !seen.insert(&a.target) {
                return Err("duplicate staged PROMAX shard in CNAME migration".into());
            }
            let category = a
                .content
                .lines()
                .find_map(|l| l.strip_prefix("# Category-Key: "))
                .ok_or("missing staged PROMAX category")?;
            if category == CATEGORY || file.starts_with("AdBlock_Privacy_CNAME") {
                if category != CATEGORY
                    || !cname_paths.remove(&a.target)
                    || rows(&a.content).next().is_none()
                {
                    return Err("unexpected or empty CNAME migration shard".into());
                }
                for row in rows(&a.content) {
                    let host = row
                        .strip_prefix("DOMAIN,")
                        .ok_or("expected exact CNAME rule")?;
                    if !hosts.contains(host) || !covered.cname.insert(host) {
                        return Err("unknown or duplicate staged CNAME host".into());
                    }
                }
            } else {
                for row in rows(&a.content) {
                    if category != "ThreatIntel_TIF" {
                        covered.ordinary.insert(row);
                    }
                    if let Some(suffix) = row.strip_prefix("DOMAIN-SUFFIX,")
                        && !suffix.contains(',')
                        && psl::domain_str(suffix).is_some()
                    {
                        covered.suffixes.insert(suffix);
                    }
                }
            }
        }
        if !cname_paths.is_empty() {
            return Err("missing staged CNAME subscription".into());
        }
        Ok(covered)
    }

    fn covers(&self, row: &str) -> bool {
        self.ordinary.contains(row)
            || row.strip_prefix("DOMAIN,").is_some_and(|host| {
                self.cname.contains(host)
                    || crate::dns_name::ancestors(host).any(|s| self.suffixes.contains(s))
            })
    }
}

fn require_coverage(label: &str, kept: u64, prior: u64) -> Result<(), String> {
    if u128::from(kept) * 10 < u128::from(prior) * 9 {
        return Err(format!(
            "insufficient {label} coverage during Mailgun retirement: {kept}/{prior}"
        ));
    }
    Ok(())
}

pub(super) fn reviewed_baseline(
    root: &Path,
    shards: &[serde_json::Value],
    previous: u64,
    artifacts: &[GeneratedArtifact],
    inputs: &HashMap<String, String>,
) -> Result<u64, String> {
    // previous has already been overflow-checked and excludes the independently verified TIF feed.
    let cname = shards.iter().filter(|s| s["category"] == CATEGORY);
    if previous != 1_107_113
        || cname
            .clone()
            .map(|s| s["rule_count"].as_u64().unwrap_or_default())
            .sum::<u64>()
            != OLD
    {
        return Ok(previous);
    }
    let hosts = current_hosts(inputs)?;
    let mut staged = Coverage::staged(root, artifacts, &hosts)?;
    let mut delta = String::new();
    let mut kept = 0;
    let mut expected = 0;
    if cname.clone().count() != 4 {
        return Err("unexpected previous CNAME shard count".into());
    }
    for (i, (shard, checksum)) in cname.zip(SHARDS).enumerate() {
        let name = shard_name(i + 1);
        if shard["file"] != name
            || shard["shard_index"] != i + 1
            || shard["rule_count"] != [100_000_u64, 100_000, 100_000, 85_958][i]
        {
            return Err("unexpected previous CNAME shard path, index or count".into());
        }
        let body = read_public_bounded(root, &root.join(name), 8 * 1024 * 1024)?;
        verify(&body, checksum)?;
        for row in rows(&body) {
            let host = row
                .strip_prefix("DOMAIN,")
                .ok_or("expected prior CNAME host")?;
            if hosts.contains(host) {
                expected += 1;
                kept += u64::from(staged.covers(row));
            } else {
                delta.push_str(host);
                delta.push('\n');
            }
        }
    }
    verify(&delta, DELTA)?;
    if expected != REMAINING {
        return Err("unexpected CNAME retirement size".into());
    }
    require_coverage("retained CNAME", kept, REMAINING)?;
    let mut ordinary_kept = 0;
    let mut seen = HashSet::new();
    for shard in shards
        .iter()
        .filter(|s| s["category"] != CATEGORY && s["category"] != "ThreatIntel_TIF")
    {
        let path = Path::new(
            shard["file"]
                .as_str()
                .ok_or("missing PROMAX shard filename")?,
        );
        if path.parent() != Some(Path::new("rulesets/AdBlock")) || !seen.insert(path) {
            return Err("unexpected previous PROMAX shard path".into());
        }
        let text = read_public_bounded(root, &root.join(path), 64 * 1024 * 1024)?;
        ordinary_kept += rows(&text)
            .filter(|row| staged.ordinary.remove(*row))
            .count() as u64;
    }
    require_coverage("other regular rules", ordinary_kept, previous - OLD)?;
    println!(
        "[INFO] Verified {RETIRED} Mailgun retirements; retained CNAME {kept}/{REMAINING}, other regular rules {ordinary_kept}/{}",
        previous - OLD
    );
    Ok(previous - RETIRED)
}

#[cfg(test)]
#[path = "mailgun_tests.rs"]
mod tests;
