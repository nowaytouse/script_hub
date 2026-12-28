//! Read-only signals from Potterli20/hosts. Only local Hub names can become DNS candidates.
use super::*;
use std::io::{BufRead, BufReader, Read};
use ureq::ResponseExt;

// Resume the byte stream, not the parser: a disconnect can split a domain or UTF-8 sequence.
struct Resumable<R, F> {
    body: R,
    total: u64,
    pos: u64,
    remaining: u8,
    resume: F,
}

impl<R: Read, F: FnMut(u64) -> std::io::Result<R>> Read for Resumable<R, F> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if buf.is_empty() || self.pos == self.total {
            return Ok(0);
        }
        let len = buf.len().min((self.total - self.pos) as usize);
        loop {
            match self.body.read(&mut buf[..len]) {
                Ok(n) if n > 0 => {
                    self.pos += n as u64;
                    return Ok(n);
                }
                _ if self.pos > 0 && self.remaining > 0 => {
                    self.remaining -= 1;
                    self.body = (self.resume)(self.pos)?;
                }
                Err(e) => return Err(e),
                _ => return Err(std::io::ErrorKind::UnexpectedEof.into()),
            }
        }
    }
}

fn matches_range(headers: &ureq::http::HeaderMap, etag: &str, offset: u64, total: u64) -> bool {
    headers.get("etag").is_some_and(|h| h == etag)
        && headers
            .get("content-range")
            .is_some_and(|h| h == &format!("bytes {offset}-{}/{total}", total - 1))
        && headers
            .get("content-length")
            .is_some_and(|h| h == &(total - offset).to_string())
        && !headers.contains_key("content-encoding")
}

const FEEDS: [(&str, &str, u64); 7] = [
    ("pro", "ad-hosts-pro/ad-domains.txt", 300),
    (
        "domestic",
        "dns-hosts-all/dnshosts-all-domain-whitelist_full.txt",
        8,
    ),
    ("allow", "github-hosts/allow.txt", 96),
    ("lite", "ad-hosts-lite/ad-domains.txt", 300),
    (
        "foreign",
        "dns-hosts-all/dnshosts-all-domain-blacklist_full.txt",
        32,
    ),
    ("youtube", "ad-youtube-hosts/ad-youtube-domains.txt", 16),
    (
        "curated",
        "https://raw.githubusercontent.com/Potterli20/file/main/file-hosts/allow/Domains",
        1,
    ),
];

pub(super) fn daily(day: usize) -> &'static str {
    FEEDS[day % FEEDS.len()].0
}

fn compare<'a>(
    mut reader: impl BufRead,
    key: &str,
    names: &'a BTreeSet<String>,
) -> Result<(usize, BTreeSet<&'a str>), &'static str> {
    let mut matches = BTreeSet::new();
    let mut rows = 0usize;
    let mut declared = None;
    let mut buf = Vec::new();
    loop {
        buf.clear();
        let size = reader
            .by_ref()
            .take(16 * 1024)
            .read_until(b'\n', &mut buf)
            .map_err(|err| {
                eprintln!(
                    "Potterli20 {key}: stream stopped after {rows} rows ({:?})",
                    err.kind()
                );
                "read error"
            })?;
        if size == 0 {
            break;
        }
        if size == 16 * 1024 {
            if key == "allow" {
                if !buf.ends_with(b"\n") {
                    reader.skip_until(b'\n').map_err(|_| "read error")?;
                }
                continue;
            }
            return Err("oversized row");
        }
        buf.make_ascii_lowercase();
        let line = std::str::from_utf8(&buf)
            .map_err(|_| "invalid encoding")?
            .trim();
        if let Some(count) = line.strip_prefix("! total: ") {
            if declared.is_some() {
                return Err("duplicate count");
            }
            declared = Some(count.parse::<usize>().map_err(|_| "invalid count")?);
        }
        if line.is_empty() || line.starts_with(['!', '#']) {
            continue;
        }
        let host = line
            .strip_prefix("@@||")
            .and_then(|s| s.strip_suffix('^'))
            .filter(|_| key == "allow")
            .unwrap_or(line);
        if matches!(key, "allow" | "curated") && !crate::dns_name::is_dotted_ascii_host(host) {
            continue;
        }
        rows += 1;
        if let Some(local) = names.get(host) {
            matches.insert(local.as_str());
        }
    }
    if rows == 0 || (matches!(key, "pro" | "lite" | "youtube") && declared != Some(rows)) {
        return Err("invalid or incomplete feed");
    }
    Ok((rows, matches))
}

pub(super) fn audit<'a>(
    req: &mut Requests,
    key: &str,
    names: &'a BTreeSet<String>,
) -> Result<(usize, BTreeSet<&'a str>), &'static str> {
    let &(_, path, limit) = FEEDS.iter().find(|f| f.0 == key).ok_or("unknown feed")?;
    let url = if path.starts_with("https://") {
        path.to_owned()
    } else {
        format!("https://github.com/Potterli20/file/releases/download/{path}")
    };
    let mut response = req.open(&url, false, if limit >= 300 { 180 } else { 60 }, None)?;
    if limit >= 300 {
        let target = response.get_uri().to_string();
        let total = response
            .headers()
            .get("content-length")
            .and_then(|h| h.to_str().ok()?.parse::<u64>().ok())
            .filter(|&n| n > 0 && n <= limit * 1024 * 1024)
            .ok_or("invalid asset size")?;
        let etag = response
            .headers()
            .get("etag")
            .and_then(|h| h.to_str().ok())
            .filter(|s| s.starts_with('"') && s.ends_with('"'))
            .ok_or("missing strong ETag")?
            .to_owned();
        if response.headers().contains_key("content-encoding") {
            return Err("encoded asset");
        }
        let reader = Resumable {
            body: response.into_body().into_reader(),
            total,
            pos: 0,
            remaining: 2,
            resume: |offset| {
                let resumed = req
                    .open(&target, false, 120, Some((offset, &etag)))
                    .map_err(std::io::Error::other)?;
                if !matches_range(resumed.headers(), &etag, offset, total) {
                    return Err(std::io::Error::other("asset changed"));
                }
                Ok(resumed.into_body().into_reader())
            },
        };
        return compare(BufReader::with_capacity(64 * 1024, reader), key, names);
    }
    let reader = response
        .body_mut()
        .with_config()
        .limit(limit * 1024 * 1024)
        .reader();
    compare(BufReader::with_capacity(64 * 1024, reader), key, names)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resume_requires_the_same_file_and_contiguous_range() {
        let mut headers = ureq::http::HeaderMap::new();
        headers.insert("content-range", "bytes 20-99/100".parse().unwrap());
        headers.insert("content-length", "80".parse().unwrap());
        headers.insert("etag", "\"version\"".parse().unwrap());
        assert!(matches_range(&headers, "\"version\"", 20, 100));
        assert!(!matches_range(&headers, "\"new\"", 20, 100));
        assert!(!matches_range(&headers, "\"version\"", 21, 100));
        assert!(!matches_range(&headers, "\"version\"", 20, 101));
        headers.insert("content-length", "50".parse().unwrap());
        assert!(!matches_range(&headers, "\"version\"", 20, 100));
    }

    #[test]
    fn interrupted_download_preserves_partial_line() {
        let data = b"! Total: 2\na.example.org\nb.example.org\n";
        let names = BTreeSet::from(["a.example.org".into(), "b.example.org".into()]);
        let reader = Resumable {
            body: &data[..16],
            total: data.len() as u64,
            pos: 0,
            remaining: 1,
            resume: |offset| {
                assert_eq!(offset, 16);
                Ok(&data[16..])
            },
        };
        assert_eq!(
            compare(BufReader::new(reader), "lite", &names)
                .unwrap()
                .1
                .len(),
            2
        );
    }

    #[test]
    fn matches_only_known_exact_names_and_checks_full_count() {
        let names = BTreeSet::from(["img.example.org".into(), "example.org".into()]);
        let mixed = format!("{}example.org\nimg.example.org\n", "a".repeat(16384));
        assert_eq!(
            compare(mixed.as_bytes(), "allow", &names).unwrap().1,
            BTreeSet::from(["img.example.org"])
        );
        let feed = b"*.example.org\r\n@@||IMG.example.org^\n@@||example.org^$script\nother.org\n";
        assert_eq!(
            compare(&feed[..], "allow", &names).unwrap().1,
            BTreeSet::from(["img.example.org"])
        );
        assert!(compare(&b"! Total: 2\nexample.org\n"[..], "pro", &names).is_err());
        assert_eq!(
            compare(&b"! Total: 1\nexample.org\n"[..], "pro", &names)
                .unwrap()
                .1,
            BTreeSet::from(["example.org"])
        );
    }
}
