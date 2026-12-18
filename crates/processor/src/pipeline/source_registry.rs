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

fn registrations(content: &str) -> impl Iterator<Item = (usize, String)> + '_ {
    content.lines().enumerate().filter_map(|(i, line)| {
        let line = crate::strip_inline_comment(line);
        let url = line.split('|').next()?.trim();
        (url.starts_with("https://") || url.starts_with("http://")).then(|| (i + 1, url.to_owned()))
    })
}

pub(super) fn registered_line(content: &str, url: &str) -> Option<usize> {
    let key = identity(url);
    registrations(content).find_map(|(line, source)| (identity(&source) == key).then_some(line))
}

pub struct Registration {
    pub category: String,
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
    for (line, url) in registrations(content) {
        let key = identity(&url);
        if let Some(first) = seen.insert(key.clone(), line) {
            return Err(format!(
                "{name}:{line}: upstream already registered at {name}:{first}"
            ));
        }
        let label = crate::redact_url(&url);
        entries.push(Registration {
            category: category.to_owned(),
            line,
            search: format!("{name}:{line}\n{label}\n{}", crate::redact_url(&key)).to_lowercase(),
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
                "[REGISTERED] {}_sources.list:{}  {}",
                entry.category, entry.line, entry.url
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

    #[cfg(feature = "gui")]
    #[test]
    fn offline_registry_matches_public_workspace_feeds() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let public = |rows: Vec<Registration>| {
            rows.into_iter()
                .filter(|row| !row.redacted)
                .map(|row| (row.category, row.line, row.url))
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
            crate::publication_now().timestamp_nanos_opt().unwrap()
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
