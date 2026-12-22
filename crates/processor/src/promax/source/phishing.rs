use super::DownloadError;
use crate::promax::browser_filter::PHISHING_DATABASE;
use sha2::{Digest, Sha256};

const CHECKSUM: &str = "https://raw.githubusercontent.com/Phishing-Database/checksums/master/phishing-domains-ACTIVE.adblock.sha256";
const PREFIX: &str = "https://raw.githubusercontent.com/Phishing-Database/Phishing.Database/master/phishing-domains-ACTIVE/phishing-domains-ACTIVE";

fn sha256(body: &str) -> String {
    use std::fmt::Write;
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(body.as_bytes()) {
        write!(hex, "{byte:02x}").expect("writing to a string cannot fail");
    }
    hex
}

fn verified(body: String, expected: &str) -> Result<String, DownloadError> {
    if sha256(&body) != expected {
        return Err(DownloadError("Phishing.Database SHA-256 mismatch".into()));
    }
    Ok(body)
}

pub(super) fn snapshot(
    max_bytes: u64,
    mut fetch: impl FnMut(&str) -> Result<String, DownloadError>,
) -> Result<String, DownloadError> {
    let checksum = fetch(CHECKSUM)?;
    let expected = checksum
        .trim()
        .strip_suffix(" *phishing-domains-ACTIVE.adblock")
        .filter(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))
        .ok_or_else(|| DownloadError("invalid active phishing checksum".into()))?;
    match fetch(PHISHING_DATABASE).and_then(|body| verified(body, expected)) {
        Ok(body) => return Ok(body),
        Err(error) => eprintln!(
            "[WARN] Phishing.Database full file unavailable ({error}); trying verified GitHub shards"
        ),
    }

    let manifest = fetch(&format!("{PREFIX}.manifest.adblock"))?;
    let mut parts = std::collections::BTreeSet::new();
    for line in manifest.lines() {
        // The publisher can list the first part twice. Never fetch URLs from the manifest.
        let index = line
            .strip_prefix("phishing-domains-ACTIVE")
            .and_then(|s| s.strip_suffix(".adblock"))
            .and_then(|s| s.parse::<u8>().ok())
            .filter(|i| (1..=16).contains(i))
            .ok_or_else(|| DownloadError("invalid active phishing shard name".into()))?;
        parts.insert(index);
    }
    if parts.is_empty() || parts.iter().copied().ne(1..=parts.len() as u8) {
        return Err(DownloadError("incomplete active phishing manifest".into()));
    }
    let mut body = String::new();
    for index in parts {
        let part = fetch(&format!("{PREFIX}{index}.adblock"))?;
        if body.len().saturating_add(part.len()) as u64 > max_bytes {
            return Err(DownloadError(
                "active phishing shards exceed source limit".into(),
            ));
        }
        body.push_str(&part);
    }
    verified(body, expected)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "downloads the public Phishing.Database shards"]
    fn live_phishing_shards_without_full_file() {
        let downloader = super::super::Downloader::new(Default::default());
        let body = snapshot(downloader.config.max_bytes, |url| {
            if url == PHISHING_DATABASE {
                Err(DownloadError("simulated HTTP 404".into()))
            } else {
                downloader.get(url)
            }
        })
        .unwrap();
        assert!(body.starts_with("! Title: Phishing.Database Blocklist"));
    }

    #[test]
    fn phishing_snapshot_fallback_checks_the_complete_file() {
        let sum = format!("{} *phishing-domains-ACTIVE.adblock\n", sha256("ab"));
        let first = "phishing-domains-ACTIVE1.adblock";
        let second = "phishing-domains-ACTIVE2.adblock";
        let list = format!("{first}\n{first}\n{second}\n");
        let run = |manifest: &str, last: &str, limit| {
            snapshot(limit, |url| match url {
                CHECKSUM => Ok(sum.clone()),
                PHISHING_DATABASE => Ok("truncated".into()),
                u if u.ends_with(".manifest.adblock") => Ok(manifest.into()),
                u if u.ends_with(first) => Ok("a".into()),
                u if u.ends_with(second) => Ok(last.into()),
                _ => panic!("unexpected fetch: {url}"),
            })
        };
        assert_eq!(run(&list, "b", 2).unwrap(), "ab");
        assert!(run(&list, "c", 2).is_err());
        assert!(run(&list, "b", 1).is_err());
        assert!(run(second, "b", 2).is_err());
        assert!(run("https://example.org/", "b", 2).is_err());
    }
}
