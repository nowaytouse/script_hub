//! Keep licensed IP intelligence separate from mixed ad shards and IP Rewrite.
use super::artifact::{ArtifactKind, GeneratedArtifact};
use super::drop_feed::{self, DROP_V4, DROP_V6, DropFeed};
use super::rule::SurgeRule;
use super::safety::{SafetyDecision, SafetyPolicy};
use super::source::{DownloadConfig, Downloader};
use crate::filesystem::{read_public_bounded, replace_file};
use jiff::Timestamp;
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

fn parse_pair(snapshot: &Snapshot, now: Timestamp) -> Result<[DropFeed; 2], String> {
    Ok([
        drop_feed::parse(DROP_V4, &snapshot.bodies[0], now).map_err(|e| format!("IPv4: {e}"))?,
        drop_feed::parse(DROP_V6, &snapshot.bodies[1], now).map_err(|e| format!("IPv6: {e}"))?,
    ])
}

fn version_floor(previous: Option<&str>) -> Result<[i64; 2], String> {
    let Some(old) = previous else {
        return Ok([0; 2]);
    };
    let read = |key| {
        old.lines()
            .find_map(|l| l.strip_prefix(key))
            .and_then(|s: &str| s.split_ascii_whitespace().next()?.parse::<i64>().ok())
            .ok_or_else(|| "published DROP data is missing upstream timestamps".to_owned())
    };
    Ok([read("# Upstream-v4: ")?, read("# Upstream-v6: ")?])
}

enum Refresh {
    Current(Box<[DropFeed; 2]>),
    Retain(String),
}

fn regression(pair: &[DropFeed; 2], floor: [i64; 2]) -> Option<String> {
    pair.iter()
        .zip(floor)
        .zip(["v4", "v6"])
        .find_map(|((feed, oldest), family)| {
            (feed.timestamp < oldest).then(|| {
                format!(
                    "refusing an older DROP {family} snapshot (received {}, minimum {oldest})",
                    feed.timestamp
                )
            })
        })
}

fn daily_pair(root: &Path, now: Timestamp, floor: [i64; 2]) -> Result<Refresh, String> {
    let dir = root.join(CACHE);
    for parent in [root.join(".cache"), dir.clone()] {
        match fs::create_dir(&parent) {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(e.to_string()),
            _ => {}
        }
        if parent.canonicalize().map_err(|e| e.to_string())? != parent {
            return Err("unexpected redirect in DROP cache directory".into());
        }
    }
    let mut open = fs::OpenOptions::new();
    open.write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        open.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        open.custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let lock = open
        .open(dir.join("refresh.lock"))
        .map_err(|e| e.to_string())?;
    if !lock.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("invalid DROP cache lock".into());
    }
    lock.try_lock().map_err(|error| match error {
        fs::TryLockError::WouldBlock => "another DROP refresh holds the cache lock".to_owned(),
        fs::TryLockError::Error(e) => format!("cannot acquire DROP cache lock: {e}"),
    })?;
    // A concurrently spawned child can briefly keep a duplicate descriptor open on Unix.
    let result = refresh_locked(root, &dir, now, floor);
    lock.unlock()
        .map_err(|e| format!("cannot release DROP cache lock: {e}"))?;
    result
}

fn refresh_locked(
    root: &Path,
    dir: &Path,
    now: Timestamp,
    mut floor: [i64; 2],
) -> Result<Refresh, String> {
    let cache = dir.join("snapshot.json");
    let has_cache = cache.try_exists().map_err(|e| e.to_string())?;
    if has_cache {
        let raw = read_public_bounded(root, &cache, 12 * 1024 * 1024)?;
        if let Ok(snapshot) = serde_json::from_str::<Snapshot>(&raw)
            && let Ok(retrieved) = Timestamp::from_second(snapshot.retrieved)
            && retrieved <= now
        {
            match parse_pair(&snapshot, now) {
                Ok(pair) => {
                    let cooldown = (now - retrieved).as_secs() < 3600;
                    if let Some(reason) = regression(&pair, floor) {
                        if cooldown {
                            return Ok(Refresh::Retain(reason));
                        }
                        eprintln!("[WARN] DROP cache: {reason}. Checking the publisher.");
                    } else if retrieved.as_second().div_euclid(86400)
                        == now.as_second().div_euclid(86400)
                        || cooldown
                    {
                        println!(
                            "[INFO] DROP: rechecked the cached official pair; no origin requests"
                        );
                        return Ok(Refresh::Current(Box::new(pair)));
                    }
                    for (oldest, feed) in floor.iter_mut().zip(pair) {
                        *oldest = (*oldest).max(feed.timestamp);
                    }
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
        if now.as_second().saturating_sub(last) < 3600 {
            // A rejected lagging replica leaves a receipt but no cached pair.
            // Never hide a corrupt cache or extend retention using a future receipt.
            if !has_cache
                && last <= now.as_second()
                && floor
                    .iter()
                    .all(|stamp| (now.as_second() - 86400..=now.as_second()).contains(stamp))
            {
                return Ok(Refresh::Retain(
                    "DROP origin cooldown; no origin requests".into(),
                ));
            }
            return Err(
                "DROP origin cooldown: wait at least one hour after the last attempt".into(),
            );
        }
    }
    replace_file(&attempt, now.as_second().to_string().as_bytes()).map_err(|e| e.to_string())?;
    let client = Downloader::new(DownloadConfig {
        attempts: 1,
        max_bytes: 2 * 1024 * 1024,
        timeout: std::time::Duration::from_secs(25),
        ..Default::default()
    });
    let get = |url| client.get_without_redirects(url).map_err(|e| e.to_string());
    let snapshot = Snapshot {
        retrieved: now.as_second(),
        bodies: [get(DROP_V4)?, get(DROP_V6)?],
    };
    cache_download(&cache, &snapshot, now, floor)
}

fn cache_download(
    cache: &Path,
    snapshot: &Snapshot,
    now: Timestamp,
    floor: [i64; 2],
) -> Result<Refresh, String> {
    let feeds = parse_pair(snapshot, now)?;
    if let Some(reason) = regression(&feeds, floor) {
        return Ok(Refresh::Retain(reason));
    }
    replace_file(
        cache,
        &serde_json::to_vec(snapshot).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    Ok(Refresh::Current(Box::new(feeds)))
}

fn render(feeds: [DropFeed; 2], policy: &SafetyPolicy) -> Result<String, String> {
    let mut header = String::from("# Spamhaus DROP · destination networks\n");
    let mut rows = String::new();
    let mut total = 0;
    for ((family, kind), feed) in [("v4", "IP-CIDR"), ("v6", "IP-CIDR6")]
        .into_iter()
        .zip(feeds)
    {
        let prefix = format!("# Upstream-{family}: ");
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

pub(super) fn stage_for_build(
    root: &Path,
    safety: &SafetyPolicy,
) -> Result<GeneratedArtifact, String> {
    stage(root, safety, true)
}

fn stage(
    root: &Path,
    safety: &SafetyPolicy,
    allow_retention: bool,
) -> Result<GeneratedArtifact, String> {
    let target = root.join(DROP_PATH);
    let previous = target
        .try_exists()
        .map_err(|e| e.to_string())?
        .then(|| read_public_bounded(root, &target, 2 * 1024 * 1024))
        .transpose()?;
    let content = match daily_pair(root, Timestamp::now(), version_floor(previous.as_deref())?)? {
        Refresh::Current(pair) => render(*pair, safety)?,
        // A lagging replica must not roll back either family or block unrelated updates.
        // Keep explicit refresh strict. Invalid or incomplete inputs still fail the build.
        Refresh::Retain(reason) if allow_retention => {
            let existing = previous.ok_or_else(|| reason.clone())?;
            validate_listing(&existing, safety)?;
            let warning = format!("{reason}. Retained the verified published IPv4/IPv6 pair.");
            eprintln!("[WARN] {warning}");
            crate::runtime::progress::report_incomplete_refresh(&warning);
            existing
        }
        Refresh::Retain(reason) => return Err(reason),
    };
    Ok(GeneratedArtifact {
        target,
        content,
        kind: ArtifactKind::ExternalRuleset,
    })
}

pub fn refresh(root: &Path) -> Result<(), String> {
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let next = stage(&root, &super::repository_safety(&root)?, false)?;
    super::artifact::publish_generated_artifacts(&root, &[next])
}

/// Offline release gate: check credits, counts and policy as well as the four live references.
pub fn validate_publication(root: &Path) -> Result<(), String> {
    let text = read_public_bounded(root, &root.join(DROP_PATH), 2 * 1024 * 1024)?;
    let safety = super::repository_safety(root)?;
    validate_listing(&text, &safety)?;
    for product in super::published_products() {
        let module = crate::filesystem::read_public(root, &root.join(product.path))?;
        let module = crate::url_rewriter::surge_options::project(
            &module,
            !product.path.contains("/github/"),
            false,
        );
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

fn validate_listing(text: &str, safety: &SafetyPolicy) -> Result<(), String> {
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
            .and_then(|s| s.parse::<Timestamp>().ok())
            .ok_or("invalid DROP UTC time")?;
        if epoch.parse::<i64>().ok() != Some(date.as_second())
            || date.as_second() > Timestamp::now().as_second() + 900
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
    fn published_gate_rejects_lost_credit_protected_overlap_and_missing_client_binding() {
        let now = Timestamp::now();
        let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "hub-drop-gate-{}-{}",
            std::process::id(),
            now.as_nanosecond()
        ));
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for relative in [
            super::super::safety::WHITELIST_PATH,
            "rulesets/RULE-SET/Apple.list",
            "rulesets/RULE-SET/Apple_ip.list",
        ] {
            let file = root.join(relative);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::copy(repo.join(relative), file).unwrap();
        }
        let pair = Snapshot {
            retrieved: now.as_second(),
            bodies: [
                body(&["80.123.254.192/28"], now.as_second()),
                body(&["2003:1234:1234::/48"], now.as_second()),
            ],
        };
        let valid = render(
            parse_pair(&pair, now).unwrap(),
            &super::super::repository_safety(&root).unwrap(),
        )
        .unwrap();
        let file = root.join(DROP_PATH);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, &valid).unwrap();
        for product in super::super::published_products() {
            let path = root.join(product.path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let mut line = binding(BASES[usize::from(product.path.contains("/github/"))]);
            if product.kind == super::super::ProductKind::Shadowrocket {
                line = line.replace(",update-interval=86400", "");
            }
            fs::write(path, format!("[Rule]\n{line}\n")).unwrap();
        }
        validate_publication(&root).unwrap();
        for corrupted in [
            valid.replace("The Spamhaus Project SLU", "unknown"),
            valid.replace("80.123.254.192/28", "17.0.0.0/12"),
            valid.replace("# Rules: 2", "# Rules: 3"),
        ] {
            fs::write(&file, corrupted).unwrap();
            assert!(validate_publication(&root).is_err());
        }
        fs::write(&file, valid).unwrap();
        fs::write(root.join(super::super::SURGE_PROMAX_PATH), "[Rule]\n").unwrap();
        assert!(validate_publication(&root).unwrap_err().contains("binding"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn lagging_origin_cannot_overwrite_either_family_in_the_cache() {
        let now = Timestamp::now();
        let t = now.as_second() - 3600;
        let cache = std::env::temp_dir().join(format!(
            "hub-drop-pair-{}-{}.json",
            std::process::id(),
            now.as_nanosecond()
        ));
        let download = |v4, v6| {
            cache_download(
                &cache,
                &Snapshot {
                    retrieved: now.as_second(),
                    bodies: [body(&["9.9.9.10/32"], v4), body(&["2606:4700::/48"], v6)],
                },
                now,
                [t, t],
            )
            .unwrap()
        };
        assert!(matches!(download(t, t), Refresh::Current(_)));
        let good = fs::read(&cache).unwrap();
        for (v4, v6) in [(t - 1, t + 1), (t + 1, t - 1)] {
            assert!(matches!(download(v4, v6), Refresh::Retain(_)));
            assert_eq!(fs::read(&cache).unwrap(), good);
        }
        assert!(matches!(download(t + 1, t), Refresh::Current(_)));
        assert_ne!(fs::read(&cache).unwrap(), good);
        fs::remove_file(cache).unwrap();
    }

    #[test]
    fn cached_pair_removes_delistings_but_never_publishes_a_partial_or_older_snapshot() {
        let now = Timestamp::now();
        let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "hub-drop-check-{}-{}",
            std::process::id(),
            now.as_nanosecond()
        ));
        let cache = root.join(CACHE);
        fs::create_dir_all(&cache).unwrap();
        // A failed cache validation must not make a real request in this fixture.
        fs::write(cache.join("last-attempt"), now.as_second().to_string()).unwrap();
        let other = fs::File::create(cache.join("refresh.lock")).unwrap();
        other.try_lock().unwrap();
        assert!(
            matches!(daily_pair(&root, now, [0; 2]), Err(e) if e.contains("another DROP refresh"))
        );
        other.unlock().unwrap();
        let store = |v4: &[&str], v6: String, changed: i64| {
            let pair = Snapshot {
                retrieved: now.as_second(),
                bodies: [body(v4, changed), v6],
            };
            fs::write(
                cache.join("snapshot.json"),
                serde_json::to_vec(&pair).unwrap(),
            )
            .unwrap();
        };
        let safety = SafetyPolicy::from_lines(["IP-CIDR,8.8.8.8/32,no-resolve"]);
        let t = now.as_second() - 60;
        let v6 = body(&["2606:4700::/48"], t);
        store(
            &["8.8.8.0/24", "9.9.9.9/32", "9.9.9.10/32", "9.9.9.9/32"],
            v6.clone(),
            t,
        );
        let publish = || {
            let next = stage(&root, &safety, false)?;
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
        assert!(publish().unwrap_err().contains("older DROP v4"));
        assert_eq!(stage_for_build(&root, &safety).unwrap().content, latest);
        // A v6 rollback cannot be hidden behind a newer v4 or a policy change.
        store(&["9.9.9.9/32"], body(&["2606:4700::/48"], t - 1), t + 3);
        assert!(publish().unwrap_err().contains("older DROP v6"));
        assert_eq!(stage_for_build(&root, &safety).unwrap().content, latest);
        let stricter = SafetyPolicy::from_lines(["IP-CIDR,9.9.9.10/32,no-resolve"]);
        assert!(stage_for_build(&root, &stricter).is_err());
        fs::write(
            root.join(DROP_PATH),
            latest.replace("# Rules: 2", "# Rules: 4"),
        )
        .unwrap();
        assert!(stage_for_build(&root, &safety).is_err());
        fs::write(root.join(DROP_PATH), &latest).unwrap();
        fs::remove_file(cache.join("snapshot.json")).unwrap();
        assert!(publish().unwrap_err().contains("cooldown"));
        assert_eq!(stage_for_build(&root, &safety).unwrap().content, latest);
        assert!(stage_for_build(&root, &stricter).is_err());
        assert!(daily_pair(&root, now, [t, t - 86400]).is_err());
        store(&["9.9.9.9/32"], String::from("{"), t + 3);
        assert!(publish().unwrap_err().contains("cooldown"));
        assert!(stage_for_build(&root, &safety).is_err());
        assert_eq!(latest, snapshot());
        fs::remove_dir_all(root).unwrap();
    }
}
