//! Keep licensed IP intelligence separate from mixed ad shards and IP Rewrite.
use super::artifact::{ArtifactKind, GeneratedArtifact};
use super::drop_feed::{self, DROP_V4, DROP_V6, DropFeed};
use super::rule::SurgeRule;
use super::safety::{SafetyDecision, SafetyPolicy};
use super::source::{DownloadConfig, Downloader};
use crate::filesystem::{read_public_bounded, replace_file};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

pub const DROP_PATH: &str = "rulesets/ThreatIntel/Spamhaus_DROP_ip.list";
const CACHE: &str = ".cache/spamhaus-drop";
pub(super) const BASES: [&str; 2] = [
    super::compiler::CDN_BASE_URL,
    super::compiler::GITHUB_RAW_URL,
];

pub(crate) fn binding(base: &str) -> String {
    format!("RULE-SET,{base}{DROP_PATH},REJECT,no-resolve,update-interval=86400")
}

#[derive(Serialize, Deserialize)]
struct Snapshot {
    retrieved: i64,
    bodies: [String; 2],
}

fn parse_pair(snapshot: &Snapshot, now: DateTime<Utc>) -> Result<[DropFeed; 2], String> {
    Ok([
        drop_feed::parse(DROP_V4, &snapshot.bodies[0], now)?,
        drop_feed::parse(DROP_V6, &snapshot.bodies[1], now)?,
    ])
}

fn daily_pair(root: &Path, now: DateTime<Utc>) -> Result<[DropFeed; 2], String> {
    let dir = root.join(CACHE);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    if dir.canonicalize().map_err(|e| e.to_string())? != dir {
        return Err("unexpected redirect in DROP cache directory".into());
    }
    let lock = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("refresh.lock"))
        .map_err(|e| e.to_string())?;
    lock.try_lock()
        .map_err(|_| "another DROP refresh holds the cache lock")?;
    let cache = dir.join("snapshot.json");
    if cache.try_exists().map_err(|e| e.to_string())? {
        let raw = read_public_bounded(root, &cache, 12 * 1024 * 1024)?;
        if let Ok(snapshot) = serde_json::from_str::<Snapshot>(&raw)
            && let Some(retrieved) = DateTime::from_timestamp(snapshot.retrieved, 0)
            && retrieved <= now
            && (retrieved.date_naive() == now.date_naive()
                || (now - retrieved).num_seconds() < 3600)
        {
            match parse_pair(&snapshot, now) {
                Ok(pair) => {
                    println!("[INFO] DROP: rechecked the cached official pair; no origin requests");
                    return Ok(pair);
                }
                Err(error) => eprintln!("[WARN] DROP cache failed verification: {error}"),
            }
        }
    }
    let attempt = dir.join("last-attempt");
    if attempt.try_exists().map_err(|e| e.to_string())? {
        let last: i64 = read_public_bounded(root, &attempt, 32)?
            .trim()
            .parse()
            .map_err(|_| "invalid DROP refresh receipt")?;
        if now.timestamp().saturating_sub(last) < 3600 {
            return Err(
                "DROP origin cooldown: wait at least one hour after the last attempt".into(),
            );
        }
    }
    replace_file(&attempt, now.timestamp().to_string().as_bytes()).map_err(|e| e.to_string())?;
    let client = Downloader::new(DownloadConfig {
        attempts: 1,
        max_bytes: 2 * 1024 * 1024,
        timeout: std::time::Duration::from_secs(25),
        ..Default::default()
    });
    let get = |url| client.get_without_redirects(url).map_err(|e| e.to_string());
    let snapshot = Snapshot {
        retrieved: now.timestamp(),
        bodies: [get(DROP_V4)?, get(DROP_V6)?],
    };
    let feeds = parse_pair(&snapshot, now)?;
    replace_file(
        &cache,
        &serde_json::to_vec(&snapshot).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    Ok(feeds)
}

fn render(
    feeds: [DropFeed; 2],
    policy: &SafetyPolicy,
    previous: Option<&str>,
) -> Result<String, String> {
    let mut header = String::from("# Spamhaus DROP · destination networks\n");
    let mut rows = String::new();
    let mut total = 0;
    for ((family, kind), feed) in [("v4", "IP-CIDR"), ("v6", "IP-CIDR6")]
        .into_iter()
        .zip(feeds)
    {
        let prefix = format!("# Upstream-{family}: ");
        if let Some(old) = previous {
            let timestamp = old
                .lines()
                .find_map(|line| line.strip_prefix(&prefix))
                .and_then(|s| s.split_ascii_whitespace().next()?.parse::<i64>().ok())
                .ok_or("published DROP data is missing upstream timestamps")?;
            if feed.timestamp < timestamp {
                return Err(format!("refusing older DROP {family} snapshot"));
            }
        }
        let mut kept = 0;
        for net in &feed.networks {
            let rule = format!("{kind},{net},no-resolve");
            let parsed = SurgeRule::parse(&rule).map_err(|e| e.to_string())?;
            if policy.decision(&parsed) == SafetyDecision::Keep {
                writeln!(rows, "{rule}").unwrap();
                kept += 1;
            }
        }
        if kept == 0 {
            return Err(format!("DROP {family} has no publishable networks"));
        }
        total += kept;
        writeln!(header, "# Source-{family}: {}\n{prefix}{} ({})\n# Copyright-{family}: {}\n# Terms-{family}: {}",
            feed.source, feed.timestamp, feed.date, feed.copyright, feed.terms).unwrap();
        println!(
            "[INFO] DROP {family}: {kept} published, {} protected overlaps excluded, source {}",
            feed.networks.len() - kept,
            feed.date
        );
    }
    Ok(format!("{header}# Rules: {total}\n\n{rows}"))
}

pub(crate) fn stage(root: &Path, safety: &SafetyPolicy) -> Result<GeneratedArtifact, String> {
    let target = root.join(DROP_PATH);
    let previous = target
        .try_exists()
        .map_err(|e| e.to_string())?
        .then(|| read_public_bounded(root, &target, 2 * 1024 * 1024))
        .transpose()?;
    let content = render(daily_pair(root, Utc::now())?, safety, previous.as_deref())?;
    Ok(GeneratedArtifact {
        target,
        content,
        kind: ArtifactKind::ExternalRuleset,
    })
}

pub fn refresh(root: &Path) -> Result<(), String> {
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let next = stage(&root, &super::repository_safety(&root)?)?;
    super::artifact::publish_generated_artifacts(&root, &[next])
}

/// Offline release gate: check credits, counts and policy as well as the four live references.
pub fn validate_publication(root: &Path) -> Result<(), String> {
    let text = read_public_bounded(root, &root.join(DROP_PATH), 2 * 1024 * 1024)?;
    let safety = super::repository_safety(root)?;
    let field = |key: &str| -> Result<&str, String> {
        let mut hits = text.lines().filter_map(|l| l.strip_prefix(key));
        let value = hits.next().filter(|_| hits.next().is_none());
        value.ok_or_else(|| format!("missing or duplicated DROP metadata: {key}"))
    };
    for (family, url) in [("v4", DROP_V4), ("v6", DROP_V6)] {
        if field(&format!("# Source-{family}: "))? != url
            || field(&format!("# Terms-{family}: "))? != drop_feed::TERMS
            || !drop_feed::valid_notice(field(&format!("# Copyright-{family}: "))?)
        {
            return Err(format!("invalid DROP {family} attribution"));
        }
        let (epoch, iso) = field(&format!("# Upstream-{family}: "))?
            .split_once(" (")
            .ok_or("invalid DROP timestamp")?;
        let date = iso
            .strip_suffix(')')
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .ok_or("invalid DROP UTC time")?;
        if epoch.parse::<i64>().ok() != Some(date.timestamp())
            || date.timestamp() > Utc::now().timestamp() + 900
        {
            return Err("inconsistent DROP timestamp".into());
        }
    }
    let mut counts = [0_usize; 2];
    let mut seen = std::collections::HashSet::new();
    for line in text
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let (kind, net) = line
            .strip_suffix(",no-resolve")
            .and_then(|s| s.split_once(','))
            .ok_or("invalid DROP rule")?;
        let v4 = kind == "IP-CIDR";
        let net = net
            .parse::<ipnet::IpNet>()
            .map_err(|_| "invalid DROP prefix")?;
        if !(v4 || kind == "IP-CIDR6")
            || !drop_feed::allowed_network(&net, v4)
            || !seen.insert(net)
            || safety.decision(&SurgeRule::parse(line).map_err(|e| e.to_string())?)
                != SafetyDecision::Keep
        {
            return Err("unsafe or duplicate DROP destination rule".into());
        }
        counts[usize::from(!v4)] += 1;
    }
    if counts.contains(&0) || field("# Rules: ")?.parse::<usize>().ok() != Some(seen.len()) {
        return Err("DROP family or rule count mismatch".into());
    }
    for product in super::published_products() {
        let module = crate::filesystem::read_public(root, &root.join(product.path))?;
        let base = BASES[usize::from(product.path.contains("/github/"))];
        let expected = match product.kind {
            super::ProductKind::Surge => binding(base),
            super::ProductKind::Shadowrocket => {
                format!("RULE-SET,{base}{DROP_PATH},REJECT,no-resolve")
            }
        };
        let mut refs = module
            .lines()
            .filter(|line| line.starts_with("RULE-SET,") && line.contains(DROP_PATH));
        if refs.next() != Some(expected.as_str()) || refs.next().is_some() {
            return Err(format!(
                "missing or incorrect DROP binding: {}",
                product.path
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn body(nets: &[&str], changed: i64) -> String {
        let mut rows = String::new();
        for net in nets {
            writeln!(
                &mut rows,
                "{}",
                json!({"cidr":net,"sblid":"SBL1","rir":"arin"})
            )
            .unwrap();
        }
        format!(
            "{rows}{}\n",
            json!({"type":"metadata","timestamp":changed,"size":rows.len(),"records":nets.len(),
            "terms":drop_feed::TERMS,"copyright":"(c) 2026 The Spamhaus Project SLU"})
        )
    }

    #[test]
    fn cached_pair_removes_delistings_but_never_publishes_a_partial_or_older_snapshot() {
        let now = Utc::now();
        let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "hub-drop-check-{}-{}",
            std::process::id(),
            now.timestamp_nanos_opt().unwrap()
        ));
        let cache = root.join(CACHE);
        fs::create_dir_all(&cache).unwrap();
        // A failed cache validation must not make a real request in this fixture.
        fs::write(cache.join("last-attempt"), now.timestamp().to_string()).unwrap();
        let store = |v4: &[&str], v6: String, changed: i64| {
            let pair = Snapshot {
                retrieved: now.timestamp(),
                bodies: [body(v4, changed), v6],
            };
            fs::write(
                cache.join("snapshot.json"),
                serde_json::to_vec(&pair).unwrap(),
            )
            .unwrap();
        };
        let safety = SafetyPolicy::from_lines(["IP-CIDR,8.8.8.8/32,no-resolve"]);
        let t = now.timestamp() - 60;
        let v6 = body(&["2606:4700::/48"], t);
        store(
            &["8.8.8.0/24", "9.9.9.9/32", "9.9.9.10/32", "9.9.9.9/32"],
            v6.clone(),
            t,
        );
        let publish = || {
            let next = stage(&root, &safety)?;
            super::super::artifact::publish_generated_artifacts(&root, &[next])
        };
        publish().unwrap();
        let snapshot = || fs::read_to_string(root.join(DROP_PATH)).unwrap();
        let original = snapshot();
        assert!(original.contains("# Rules: 3\n"));
        assert!(!original.contains("8.8.8.0/24"));
        store(&["9.9.9.9/32", "9.9.9.10/32"], v6.clone(), t + 1);
        publish().unwrap();
        assert_eq!(
            original,
            snapshot(),
            "timestamp-only change must not republish"
        );
        store(&["9.9.9.10/32"], v6.clone(), t + 2);
        publish().unwrap();
        let latest = snapshot();
        assert!(latest.contains("# Rules: 2\n") && !latest.contains("9.9.9.9/32"));
        store(&["9.9.9.9/32"], v6, t);
        assert!(publish().unwrap_err().contains("older"));
        store(&["9.9.9.9/32"], String::from("{"), t + 3);
        assert!(publish().unwrap_err().contains("cooldown"));
        assert_eq!(latest, snapshot());
        fs::remove_dir_all(root).unwrap();
    }
}
