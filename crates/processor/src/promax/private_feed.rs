//! Offline, private exact-host projection. Never fetch an indicator or interpret a URL as a host.
use super::safety::SafetyPolicy;
use jiff::{SignedDuration as Duration, Timestamp};
use serde::Deserialize;
use std::collections::BTreeSet;
use std::fmt::Write;
use std::fs;
use std::io::{Read, Write as _};
use std::path::{Path, PathBuf};

pub const MAX_INPUT_BYTES: usize = 16 * 1024 * 1024;
const MAX_RECORDS: usize = 100_000;

#[derive(Clone, Copy)]
pub enum PrivateFeed {
    UrlhausHosts,
    ThreatFoxRecent,
}

fn public_host(input: &str, policy: &SafetyPolicy) -> Result<Option<String>, String> {
    let host = input
        .strip_suffix('.')
        .unwrap_or(input)
        .to_ascii_lowercase();
    if host.len() > 253
        || host.parse::<std::net::IpAddr>().is_ok()
        || !host.split('.').all(|s| {
            !s.is_empty()
                && s.len() <= 63
                && !s.starts_with('-')
                && !s.ends_with('-')
                && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
    {
        return Err("expected a single DNS hostname, not a URL, IP or rule".into());
    }
    if host.ends_with(".arpa")
        || host.ends_with(".onion")
        || policy.hostname_is_protected(&host)
        || !psl::suffix(host.as_bytes()).is_some_and(|s| s.typ() == Some(psl::Type::Icann))
        || psl::domain_str(&host).is_none()
    {
        return Ok(None);
    }
    Ok(Some(host))
}

fn utc(value: &str, format: &str) -> Result<Timestamp, String> {
    jiff::civil::DateTime::strptime(format, value)
        .and_then(|ts| jiff::tz::Offset::UTC.to_timestamp(ts))
        .map_err(|_| "invalid UTC timestamp".into())
}

fn urlhaus(input: &str, policy: &SafetyPolicy, now: Timestamp) -> Result<BTreeSet<String>, String> {
    let (mut title, mut stamp, mut rows) = (false, false, 0);
    let mut declared = None;
    let mut hosts = BTreeSet::new();
    for line in input.lines().map(str::trim).filter(|s| !s.is_empty()) {
        if line.starts_with('#') {
            let header = line.trim_matches('#').trim();
            if header.eq_ignore_ascii_case("abuse.ch URLhaus Host file") {
                if title || rows != 0 {
                    return Err("duplicate or misplaced URLhaus title".into());
                }
                title = true;
            } else if let Some(date) = header.strip_prefix("Last updated:") {
                if stamp || rows != 0 {
                    return Err("duplicate or misplaced URLhaus timestamp".into());
                }
                let age = now - utc(date.trim(), "%Y-%m-%d %H:%M:%S (UTC)")?;
                if !(Duration::ZERO..=Duration::from_hours(48)).contains(&age) {
                    return Err("URLhaus hostfile is stale or future-dated".into());
                }
                stamp = true;
            } else if let Some(count) = header.strip_prefix("Number of entries:") {
                if declared.is_some() {
                    return Err("duplicate URLhaus entry count".into());
                }
                declared = Some(
                    count
                        .trim()
                        .parse::<usize>()
                        .map_err(|_| "invalid URLhaus entry count")?,
                );
            }
            continue;
        }
        if !title || !stamp {
            return Err("expected the dated abuse.ch URLhaus hostfile header".into());
        }
        rows += 1;
        if rows > MAX_RECORDS {
            return Err("too many URLhaus host records".into());
        }
        let mut fields = line.split_ascii_whitespace();
        let (Some("127.0.0.1" | "0.0.0.0"), Some(host), None) =
            (fields.next(), fields.next(), fields.next())
        else {
            return Err(format!("invalid URLhaus sinkhole record {rows}"));
        };
        if let Some(host) = public_host(host, policy)? {
            hosts.insert(host);
        }
    }
    if !title || !stamp {
        return Err("missing URLhaus hostfile header or timestamp".into());
    }
    if declared.is_some_and(|count| count != rows) {
        return Err("URLhaus entry count mismatch".into());
    }
    Ok(hosts)
}

#[derive(Deserialize)]
struct Recent {
    query_status: String,
    data: Vec<Record>,
}

#[derive(Deserialize)]
struct Record {
    ioc: String,
    ioc_type: String,
    threat_type: String,
    confidence_level: u8,
    first_seen: String,
    is_compromised: Option<serde_json::Value>,
}

fn threatfox(
    input: &str,
    policy: &SafetyPolicy,
    now: Timestamp,
) -> Result<BTreeSet<String>, String> {
    let recent: Recent =
        serde_json::from_str(input).map_err(|_| "expected a ThreatFox get_iocs JSON response")?;
    if recent.query_status != "ok" || recent.data.len() > MAX_RECORDS {
        return Err("unsuccessful or oversized ThreatFox result".into());
    }
    let mut hosts = BTreeSet::new();
    let mut excluded = BTreeSet::new();
    for row in recent.data {
        if row.ioc_type != "domain" {
            continue;
        }
        let Some(host) = public_host(&row.ioc, policy)? else {
            continue;
        };
        let flag = row.is_compromised.as_ref();
        if !flag.is_some_and(|v| {
            v.as_bool() == Some(false)
                || v.as_u64() == Some(0)
                || v.as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case("false") || s == "0")
        }) {
            // An omitted flag is not evidence of dedicated infrastructure. Conflicting reports veto it too.
            excluded.insert(host);
            continue;
        }
        if row.confidence_level > 100 {
            return Err("invalid ThreatFox confidence level".into());
        }
        if row.threat_type == "botnet_cc" && row.confidence_level >= 90 {
            let age = now - utc(&row.first_seen, "%Y-%m-%d %H:%M:%S UTC")?;
            if age < Duration::ZERO {
                return Err("future-dated ThreatFox record".into());
            }
            if age <= Duration::from_hours(7 * 24) {
                hosts.insert(host);
            }
        }
    }
    hosts.retain(|h| !excluded.contains(h));
    Ok(hosts)
}

pub fn convert(
    feed: PrivateFeed,
    input: &str,
    policy: &SafetyPolicy,
    now: Timestamp,
) -> Result<String, String> {
    if input.len() > MAX_INPUT_BYTES || input.contains('\0') {
        return Err("private feed exceeds the byte limit or contains binary data".into());
    }
    let hosts = match feed {
        PrivateFeed::UrlhausHosts => urlhaus(input, policy, now)?,
        PrivateFeed::ThreatFoxRecent => threatfox(input, policy, now)?,
    };
    if hosts.is_empty() {
        return Err("private feed contains no eligible public, unprotected exact domains".into());
    }
    let mut out = format!("# Rules: {}\n", hosts.len());
    for host in hosts {
        writeln!(out, "DOMAIN,{host}").expect("write to String");
    }
    Ok(out)
}

fn is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

fn local_path(root: &Path, path: &Path) -> Result<PathBuf, String> {
    let name = path.file_name().ok_or("choose a local filename")?;
    let parent = std::path::absolute(path).map_err(|_| "cannot resolve local path")?;
    let parent = parent
        .parent()
        .ok_or("choose an existing local directory")?;
    if parent
        .components()
        .any(|part| part == std::path::Component::ParentDir)
    {
        return Err("choose a direct local path without parent traversal".into());
    }
    for ancestor in parent.ancestors() {
        let m = fs::symlink_metadata(ancestor).map_err(|_| "local directory does not exist")?;
        if !m.is_dir() || is_link(&m) {
            return Err("local directory must not be redirected".into());
        }
    }
    let parent = parent
        .canonicalize()
        .map_err(|_| "invalid local directory")?;
    if parent.starts_with(root)
        || parent
            .ancestors()
            .any(|p| fs::symlink_metadata(p.join(".git")).is_ok())
    {
        return Err("keep private feed inputs and outputs outside Git repositories".into());
    }
    Ok(parent.join(name))
}

/// Publish a new file in the user's chosen private directory. Never overwrite a previous export.
pub fn convert_file(
    feed: PrivateFeed,
    root: &Path,
    input: &Path,
    output: &Path,
) -> Result<(), String> {
    let root = root
        .canonicalize()
        .map_err(|_| "cannot resolve repository")?;
    let output = local_path(&root, output)?;
    if fs::symlink_metadata(&output).is_ok() {
        return Err("private output already exists".into());
    }
    let input = local_path(&root, input)?;
    let regular =
        |m: &fs::Metadata| m.is_file() && !is_link(m) && m.len() <= MAX_INPUT_BYTES as u64;
    if !fs::symlink_metadata(&input).is_ok_and(|m| regular(&m)) {
        return Err("expected a bounded local regular feed file".into());
    }
    let mut open = fs::OpenOptions::new();
    open.read(true);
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
    let mut file = open
        .open(input)
        .map_err(|_| "cannot safely open private feed")?;
    let before = file.metadata().map_err(|_| "cannot inspect private feed")?;
    if !regular(&before) {
        return Err("invalid private input file".into());
    }
    let mut text = String::new();
    (&mut file)
        .take(MAX_INPUT_BYTES as u64 + 1)
        .read_to_string(&mut text)
        .map_err(|_| "cannot read private UTF-8 feed")?;
    let after = file.metadata().map_err(|_| "cannot inspect private feed")?;
    if text.len() as u64 != before.len()
        || before.len() != after.len()
        || before.modified().ok() != after.modified().ok()
    {
        return Err("private feed changed during import".into());
    }
    let policy =
        super::repository_safety(&root).map_err(|_| "cannot load repository protections")?;
    let content = convert(feed, &text, &policy, Timestamp::now())?;
    let parent = output.parent().ok_or("invalid output directory")?;
    #[cfg(unix)]
    let directory_owner = {
        use std::os::unix::fs::MetadataExt;
        let owner = fs::metadata(parent)
            .map_err(|_| "cannot inspect destination directory")?
            .uid();
        for path in parent.ancestors() {
            let m =
                fs::symlink_metadata(path).map_err(|_| "cannot inspect destination directory")?;
            let sticky_ancestor = path != parent && m.mode() & 0o1000 != 0;
            if !m.is_dir()
                || (m.uid() != owner && m.uid() != 0)
                || (m.mode() & 0o022 != 0 && !sticky_ancestor)
            {
                return Err(
                    "choose an existing user-owned directory that other users cannot modify".into(),
                );
            }
        }
        owner
    };
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let temporary = parent.join(format!(
        ".feed-{}-{}.writing",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    if temporary == output {
        return Err("choose a non-staging output filename".into());
    }
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut staging = options
        .open(&temporary)
        .map_err(|_| "cannot create private staging file")?;
    let result = (|| -> Result<(), String> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if staging
                .metadata()
                .map_err(|_| "cannot inspect staging file")?
                .uid()
                != directory_owner
            {
                return Err("choose a private output directory owned by the current user".into());
            }
        }
        staging
            .write_all(content.as_bytes())
            .and_then(|_| staging.sync_all())
            .map_err(|_| "cannot stage private rules")?;
        drop(staging);
        fs::hard_link(&temporary, &output)
            .map_err(|_| "cannot create new private output without replacing an existing file")?;
        Ok(())
    })();
    fs::remove_file(temporary)
        .map_err(|_| "could not clean up private staging file; check the selected directory")?;
    result?;
    #[cfg(unix)]
    fs::File::open(parent)
        .and_then(|dir| dir.sync_all())
        .map_err(|_| "private output was created, but its directory could not be synced")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const HEADER: &str =
        "# abuse.ch URLhaus Host file    #\n# Last updated: 2026-12-10 10:00:00 (UTC)    #\n";
    fn run(feed: PrivateFeed, input: &str) -> Result<String, String> {
        convert(
            feed,
            input,
            &SafetyPolicy::from_lines([
                "DOMAIN-SUFFIX,keep.example.org",
                "DOMAIN-KEYWORD,protectedfixture",
            ]),
            "2026-12-11T10:00:00Z".parse().unwrap(),
        )
    }

    #[test]
    fn hostfile_checks_provenance_freshness_and_emits_only_exact_public_hosts() {
        let data = format!(
            "{HEADER}127.0.0.1 b.example.org\n0.0.0.0 A.example.org\n127.0.0.1 a.example.org\n127.0.0.1 x.keep.example.org\n127.0.0.1 localhost\n127.0.0.1 x.local\n127.0.0.1 co.uk\n127.0.0.1 x.github.io\n127.0.0.1 protectedfixture.example.org\n"
        );
        assert_eq!(
            run(PrivateFeed::UrlhausHosts, &data).unwrap(),
            "# Rules: 2\nDOMAIN,a.example.org\nDOMAIN,b.example.org\n"
        );
        for bad in [
            data.replace("URLhaus", "generic"),
            data.replace("12-10", "12-01"),
            data.replace("12-10", "12-12"),
            format!("{data}127.0.0.1 one.example.org two.example.org"),
            format!("{data}https://example.org/a?token=private_fixture"),
            format!("{data}192.0.2.1 b.example.org"),
            format!("{data}127.0.0.1 *.example.org"),
            format!("{data}# Number of entries: 10"),
        ] {
            assert!(
                !run(PrivateFeed::UrlhausHosts, &bad)
                    .unwrap_err()
                    .contains("private_fixture")
            );
        }
    }

    #[test]
    fn threatfox_does_not_expand_indicators_or_infer_dedication_or_freshness() {
        let row = json!({"ioc":"c2.example.org","ioc_type":"domain","threat_type":"botnet_cc","is_compromised":false,
            "confidence_level":90,"first_seen":"2026-12-04 10:00:00 UTC","reference":"https://example.org/a?token=private_fixture"});
        let mut rows = vec![row.clone()];
        for (key, value) in [
            ("is_compromised", json!(true)),
            ("is_compromised", json!(null)),
            ("confidence_level", json!(89)),
            ("threat_type", json!("payload_delivery")),
            ("first_seen", json!("2026-12-04 09:59:59 UTC")),
        ] {
            let mut other = row.clone();
            other["ioc"] = json!(format!("other{}.example.org", rows.len()));
            other[key] = value;
            rows.push(other);
        }
        for (ty, ioc) in [
            ("url", "https://example.org/a?token=secret"),
            ("ip:port", "192.0.2.1:443"),
            ("md5_hash", "example-hash"),
        ] {
            let mut other = row.clone();
            other["ioc"] = json!(ioc);
            other["ioc_type"] = json!(ty);
            rows.push(other);
        }
        let render =
            |data: &[serde_json::Value]| json!({"query_status":"ok","data":data}).to_string();
        let mut absent = row.clone();
        absent.as_object_mut().unwrap().remove("is_compromised");
        assert!(run(PrivateFeed::ThreatFoxRecent, &render(&[absent])).is_err());
        let mut future = row.clone();
        future["first_seen"] = json!("2026-12-11 10:00:01 UTC");
        assert!(run(PrivateFeed::ThreatFoxRecent, &render(&[future])).is_err());
        assert_eq!(
            run(PrivateFeed::ThreatFoxRecent, &render(&rows)).unwrap(),
            "# Rules: 1\nDOMAIN,c2.example.org\n"
        );
        let mut conflict = row;
        conflict["is_compromised"] = json!(true);
        rows.push(conflict);
        assert!(run(PrivateFeed::ThreatFoxRecent, &render(&rows)).is_err());
        assert!(
            run(
                PrivateFeed::ThreatFoxRecent,
                "{\"query_status\":\"no_result\"}"
            )
            .is_err()
        );
    }

    #[test]
    fn file_import_is_private_no_clobber_and_never_publishes_a_bad_source() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .unwrap();
        let dir = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "sh-local-feed-{}-{}",
            std::process::id(),
            Timestamp::now().as_nanosecond()
        ));
        fs::create_dir(&dir).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let input = dir.join("synthetic-hosts.txt");
        let output = dir.join("synthetic.list");
        let header = format!(
            "# abuse.ch URLhaus Host file\n# Last updated: {} (UTC)\n",
            Timestamp::now().strftime("%Y-%m-%d %H:%M:%S")
        );
        fs::write(
            &input,
            format!("{header}127.0.0.1 synthetic-a.example.org\n"),
        )
        .unwrap();
        let import =
            |src: &Path, dst: &Path| convert_file(PrivateFeed::UrlhausHosts, &root, src, dst);
        assert!(local_path(&dir, &output).is_err());
        import(&input, &output).unwrap();
        assert!(import(&input, &output).is_err());
        assert_eq!(
            fs::read_to_string(&output).unwrap(),
            "# Rules: 1\nDOMAIN,synthetic-a.example.org\n"
        );
        let next = dir.join("bad.list");
        #[cfg(unix)]
        {
            use std::os::unix::fs::{PermissionsExt, symlink};
            assert_eq!(
                fs::metadata(&output).unwrap().permissions().mode() & 0o777,
                0o600
            );
            let link = dir.join("alias");
            symlink(&input, &link).unwrap();
            assert!(import(&link, &next).is_err());
            let shared = dir.join("shared");
            fs::create_dir(&shared).unwrap();
            fs::set_permissions(&shared, fs::Permissions::from_mode(0o777)).unwrap();
            assert!(import(&input, &shared.join("new.list")).is_err());
            assert_eq!(fs::read_dir(shared).unwrap().count(), 0);
        }
        fs::write(&input, "not a feed").unwrap();
        assert!(import(&input, &next).is_err());
        assert!(!next.exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
