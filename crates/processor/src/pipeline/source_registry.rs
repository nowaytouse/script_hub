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
        (url.starts_with("https://") || url.starts_with("http://")).then(|| (i + 1, identity(url)))
    })
}

pub(super) fn registered_line(content: &str, url: &str) -> Option<usize> {
    let key = identity(url);
    registrations(content).find_map(|(line, source)| (source == key).then_some(line))
}

// Sharing a feed across categories (e.g. IPTV regions) is intentional. Within a
// manifest a second policy for the same feed is ambiguous even if the URL differs.
pub fn check(root: &Path, search: Option<&str>) -> Result<(), String> {
    let dir = root.join("rulesets/Sources/Links");
    let mut files = fs::read_dir(&dir)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    files.sort_by_key(|e| e.file_name());
    let query = search.map(|s| identity(s.trim()).to_lowercase());
    let mut hits = 0;
    let mut total = 0;
    for file in files {
        let name = file.file_name().to_string_lossy().into_owned();
        if !name.ends_with("_sources.list") {
            continue;
        }
        if !file.file_type().map_err(|e| e.to_string())?.is_file() {
            return Err(format!("expected a regular source manifest: {name}"));
        }
        let content = fs::read_to_string(file.path()).map_err(|e| format!("{name}: {e}"))?;
        let mut seen = BTreeMap::new();
        for (line, url) in registrations(&content) {
            if let Some(first) = seen.insert(url.clone(), line) {
                return Err(format!(
                    "{name}:{line}: upstream already registered at {name}:{first}"
                ));
            }
            total += 1;
            if let Some(q) = &query {
                let label = crate::redact_url(&url);
                if label.to_lowercase().contains(q) {
                    println!("[REGISTERED] {name}:{line}  {label}");
                    hits += 1;
                }
            }
        }
    }
    if search.is_some() {
        println!("[INFO] {hits} match(es) in {total} remote registrations");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
