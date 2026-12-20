use std::{collections::BTreeMap, fs, path::Path};

// Compare publisher identities without changing download priority or provenance.
fn identity(url: &str) -> String {
    let url = url.split('#').next().unwrap_or_default();
    let candidates = crate::promax::source::download_candidates(url);
    for candidate in candidates {
        if let Some(rest) = candidate.strip_prefix("https://raw.githubusercontent.com/") {
            let mut parts = rest.splitn(3, '/');
            if let (Some(owner), Some(repo), Some(path)) =
                (parts.next(), parts.next(), parts.next())
            {
                return format!(
                    "https://raw.githubusercontent.com/{}/{}/{}",
                    owner.to_ascii_lowercase(),
                    repo.to_ascii_lowercase(),
                    path.strip_prefix("refs/heads/").unwrap_or(path)
                );
            }
        }
    }
    url.to_owned()
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Vendor {
    pub source: &'static str,
    pub file: &'static str,
    pub doh: &'static str,
    pub minimum: usize,
    pub core: &'static [&'static str],
}

// Local exceptions are inputs, not the previous output: obsolete feed rows can expire.
pub(crate) const VENDORS: &[Vendor] = &[
    Vendor {
        source: "alibaba.list",
        file: "AlibabaDNS.list",
        doh: super::firewall_sync::ALIDNS_DOH_HOST,
        minimum: 150,
        core: &[
            "alibaba.com",
            "alicdn.com",
            "alidns.com",
            "alipay.com",
            "alipayobjects.com",
            "aliyun.com",
            "taobao.com",
            "tmall.com",
            "ele.me",
        ],
    },
    Vendor {
        source: "tencent.list",
        file: "TencentDNS.list",
        doh: "doh.pub",
        minimum: 250,
        core: &[
            "gtimg.com",
            "qlogo.cn",
            "qpic.cn",
            "qq.com",
            "tencent.com",
            "tenpay.com",
            "wechat.com",
            "weixin.com",
        ],
    },
    Vendor {
        source: "qihoo360.list",
        file: "360DNS.list",
        doh: "doh.360.cn",
        minimum: 45,
        core: &["360.cn", "360safe.com", "qihu.com", "qihoo.com"],
    },
];

/// Only reviewed feeds can affect DNS. An unannotated source is never a DNS input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FeedUse {
    Routing,
    Apple,
    Mainland,
    MainlandOnly,
    Dnsmasq,
    Vendor(&'static Vendor),
}

impl FeedUse {
    pub(crate) fn parse(category: &str, line: &str) -> Result<Self, &'static str> {
        let Some((url, tag)) = line.split_once('|') else {
            return Ok(Self::Routing);
        };
        if category.starts_with("AdBlock") {
            return Ok(Self::Routing); // PROMAX has its own filter options.
        }
        match (category, tag.trim()) {
            ("Apple", "dns") if url.starts_with("https://") => Ok(Self::Apple),
            ("Direct", "dns") if url.starts_with("https://") => Ok(Self::Mainland),
            ("Direct", "dns-only") if url.starts_with("https://") => {
                if let Some(name) = url
                    .trim()
                    .strip_prefix(super::general_update::CLASSICAL_GEOSITE)
                {
                    // No verified public vendor resolver: keep domestic names on the common DoH.
                    if matches!(
                        name,
                        "baidu.list" | "bytedance.list" | "huawei.list" | "jd.list"
                    ) {
                        return Ok(Self::MainlandOnly);
                    }
                    return VENDORS
                        .iter()
                        .find(|v| v.source == name)
                        .map(Self::Vendor)
                        .ok_or("unreviewed DNS vendor feed");
                }
                if !url.trim().ends_with(".conf") {
                    return Err("expected a dnsmasq .conf or reviewed DNS vendor feed");
                }
                Ok(Self::Dnsmasq)
            }
            (_, tag) if tag.starts_with("dns") || matches!(category, "Apple" | "Direct") => {
                Err("invalid DNS source annotation or non-HTTPS input")
            }
            _ => Ok(Self::Routing),
        }
    }

    pub(crate) fn routes(self) -> bool {
        !matches!(self, Self::Dnsmasq | Self::MainlandOnly | Self::Vendor(_))
    }

    pub(crate) fn label(self) -> String {
        match self {
            Self::Routing => String::new(),
            Self::Apple => " + AppleDNS".into(),
            Self::Mainland => " + ChinaDNS".into(),
            Self::Dnsmasq | Self::MainlandOnly => " → ChinaDNS".into(),
            Self::Vendor(v) => format!(" → {}", v.file.trim_end_matches(".list")),
        }
    }
}

pub(super) fn manifest_lines(content: &str) -> impl Iterator<Item = (usize, String)> + '_ {
    content.lines().enumerate().filter_map(|(i, line)| {
        if line.trim_start().starts_with('#') {
            return None;
        }
        let line = crate::strip_inline_comment(line);
        (!line.is_empty()).then_some((i + 1, line))
    })
}

pub(super) fn location(row: &str) -> &str {
    row.split_once('|').map_or(row, |(url, _)| url.trim())
}

pub(super) fn registered_line(content: &str, url: &str) -> Option<usize> {
    let key = identity(url);
    manifest_lines(content)
        .find_map(|(line, row)| (identity(location(&row)) == key).then_some(line))
}

pub struct Registration {
    pub category: String,
    pub(crate) usage: FeedUse,
    pub line: usize,
    pub url: String,
    pub redacted: bool,
    search: String,
}

pub fn search_key(query: &str) -> String {
    identity(query.trim()).to_lowercase()
}

impl Registration {
    pub fn matches(&self, key: &str) -> bool {
        self.search.contains(key)
    }
}

// Sharing a feed across categories (e.g. IPTV regions) is intentional. Within a
// manifest a second policy for the same feed is ambiguous even if the URL differs.
pub fn load(root: &Path) -> Result<Vec<Registration>, String> {
    let dir = root.join("rulesets/Sources/Links");
    let mut files = fs::read_dir(&dir)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    files.sort_by_key(|e| e.file_name());
    let mut entries = Vec::new();
    for file in files {
        let name = file.file_name().to_string_lossy().into_owned();
        if !name.ends_with("_sources.list") {
            continue;
        }
        if !file.file_type().map_err(|e| e.to_string())?.is_file() {
            return Err(format!("expected a regular source manifest: {name}"));
        }
        let content = fs::read_to_string(file.path()).map_err(|e| format!("{name}: {e}"))?;
        append(&mut entries, &name, &content)?;
    }
    Ok(entries)
}

#[cfg(feature = "gui")]
pub fn bundled() -> Result<Vec<Registration>, String> {
    let manifests: BTreeMap<String, String> =
        serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/feeds.json")))
            .map_err(|e| e.to_string())?;
    let mut entries = Vec::new();
    for (name, content) in manifests {
        append(&mut entries, &name, &content)?;
    }
    Ok(entries)
}

fn append(entries: &mut Vec<Registration>, name: &str, content: &str) -> Result<(), String> {
    let category = name.trim_end_matches("_sources.list");
    let mut seen = BTreeMap::new();
    for (line, row) in manifest_lines(content) {
        let url = location(&row);
        let usage = FeedUse::parse(category, &row).map_err(|e| format!("{name}:{line}: {e}"))?;
        if !url.starts_with("https://") && !url.starts_with("http://") {
            continue;
        }
        let key = identity(url);
        if let Some(first) = seen.insert(key.clone(), line) {
            return Err(format!(
                "{name}:{line}: upstream already registered at {name}:{first}"
            ));
        }
        let label = crate::redact_url(url);
        entries.push(Registration {
            category: category.to_owned(),
            usage,
            line,
            search: format!(
                "{name}:{line}{}\n{label}\n{}",
                usage.label(),
                crate::redact_url(&key)
            )
            .to_lowercase(),
            redacted: label != url,
            url: label,
        });
    }
    Ok(())
}

pub fn check(root: &Path, search: Option<&str>) -> Result<(), String> {
    let entries = load(root)?;
    if let Some(query) = search {
        let key = search_key(query);
        let mut hits = 0;
        for entry in entries.iter().filter(|row| row.matches(&key)) {
            println!(
                "[REGISTERED] {}_sources.list:{}{}  {}",
                entry.category,
                entry.line,
                entry.usage.label(),
                entry.url
            );
            hits += 1;
        }
        println!(
            "[INFO] {hits} match(es) in {} remote registrations",
            entries.len()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vendor_feeds_are_registered_once_and_never_route() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let entries = load(&root).unwrap();
        for vendor in VENDORS {
            let usage = FeedUse::Vendor(vendor);
            assert!(!usage.routes());
            assert_eq!(entries.iter().filter(|row| row.usage == usage).count(), 1);
        }
        assert!(FeedUse::parse("Direct", "https://example.org/unreviewed.list|dns-only").is_err());
    }

    #[cfg(feature = "gui")]
    #[test]
    fn offline_registry_matches_public_workspace_feeds() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let public = |rows: Vec<Registration>| {
            rows.into_iter()
                .filter(|row| !row.redacted)
                .map(|row| (row.category, row.line, row.url, row.usage))
                .collect::<Vec<_>>()
        };
        let snapshot = bundled().unwrap();
        assert!(!snapshot.is_empty() && snapshot.iter().all(|row| !row.redacted));
        assert_eq!(public(snapshot), public(load(&root).unwrap()));
    }

    #[test]
    fn registry_preserves_locations_and_searches_mirrors_without_credentials() {
        let root = std::env::temp_dir().join(format!(
            "hub-registry-{}-{}",
            std::process::id(),
            jiff::Timestamp::now().as_nanosecond()
        ));
        let dir = root.join("rulesets/Sources/Links");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Demo_sources.list");
        let rows = "# Comment\nhttps://cdn.jsdelivr.net/gh/Org/Repo@main/A.list|REJECT\nhttps://user:secret@host.test/path?private=1\n";
        fs::write(&path, rows).unwrap();
        let data = load(&root).unwrap();
        assert_eq!(data.len(), 2);
        let raw = "https://raw.githubusercontent.com/Org/Repo/main/A.list";
        assert!(data[0].matches(&search_key(raw)));
        assert!(data[0].matches("demo_sources.list:2"));
        assert!(data[0].url.starts_with("https://cdn.jsdelivr.net/"));
        assert!(data[1].redacted);
        assert_eq!(data[1].url, "https://host.test/path");
        assert!(!data[1].matches("secret") && !data[1].matches("private"));
        fs::write(&path, format!("{rows}{raw}\n")).unwrap();
        assert!(
            load(&root)
                .err()
                .unwrap()
                .contains("already registered at Demo_sources.list:2")
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn registrations_are_mirror_aware_but_keep_path_and_branch() {
        let rows = "# ignored\n https://cdn.jsdelivr.net/gh/Org/Repo@main/A.list|REJECT|auto\n";
        let raw = "https://raw.githubusercontent.com/org/repo/refs/heads/main/A.list";
        assert_eq!(registered_line(rows, raw), Some(2));
        assert_eq!(registered_line(rows, &raw.replace("main", "meta")), None);
        assert_eq!(
            registered_line(rows, &raw.replace("A.list", "a.list")),
            None
        );
        assert_eq!(registered_line(rows, &format!("{raw}?v=1")), None);
    }
}
