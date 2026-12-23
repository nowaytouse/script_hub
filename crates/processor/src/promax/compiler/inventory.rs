//! Frozen subscribers still fetch these URLs, but new exports must never inherit them.
use super::{AdBlockManager, CatalogJson};
use crate::filesystem::read_public_bounded;
use crate::promax::{ProductKind, published_products};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

const RAW: &str =
    "https://raw.githubusercontent.com/nowaytouse/script_hub/master/rulesets/AdBlock/";
const CDN: &str = "https://cdn.jsdelivr.net/gh/nowaytouse/script_hub@master/rulesets/AdBlock/";

fn present(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            Err(format!("symlink in PROMAX inventory: {}", path.display()))
        }
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("cannot inspect {}: {e}", path.display())),
    }
}

pub(super) fn frozen_shards(root: &Path) -> Result<HashSet<PathBuf>, String> {
    let mut files = HashSet::new();
    for product in published_products()
        .iter()
        .filter(|p| p.kind == ProductKind::Shadowrocket)
    {
        let path = root.join(product.path);
        if !present(&path)? {
            continue;
        }
        let text = read_public_bounded(root, &path, 32 * 1024 * 1024)?;
        let mut rules = false;
        for line in text.lines().map(str::trim) {
            if line.starts_with('[') {
                rules = line.eq_ignore_ascii_case("[Rule]");
                continue;
            }
            if !rules {
                continue;
            }
            let mut fields = line.split(',').map(str::trim);
            if fields.next() != Some("RULE-SET") {
                continue;
            }
            let url = fields.next().unwrap_or_default();
            let Some(name) = url.strip_prefix(RAW).or_else(|| url.strip_prefix(CDN)) else {
                continue;
            };
            if fields.next() == Some("REJECT") && AdBlockManager::is_known_shard_filename(name) {
                files.insert(root.join("rulesets/AdBlock").join(name));
            }
        }
    }
    Ok(files)
}

// Independent inputs (e.g. HTTPDNS) and pre-catalog fixtures keep their previous semantics.
pub(crate) fn compatibility_shards(root: &Path) -> Result<HashSet<PathBuf>, String> {
    let path = root.join("rulesets/AdBlock/catalog.json");
    if !present(&path)? {
        if !frozen_shards(root)?.is_empty() {
            return Err(
                "cannot distinguish frozen PROMAX shards without the active catalog".into(),
            );
        }
        return Ok(HashSet::new());
    }
    let catalog: CatalogJson =
        serde_json::from_str(&read_public_bounded(root, &path, 4 * 1024 * 1024)?)
            .map_err(|e| format!("invalid PROMAX catalog: {e}"))?;
    let mut active = HashSet::new();
    for shard in &catalog.shards {
        let name = shard
            .file
            .strip_prefix("rulesets/AdBlock/")
            .ok_or("invalid PROMAX path")?;
        if !AdBlockManager::is_known_shard_filename(name) || !active.insert(name) {
            return Err(format!("invalid or duplicate PROMAX shard: {name}"));
        }
    }
    classify(root, &active)
}

pub(super) fn classify(root: &Path, active: &HashSet<&str>) -> Result<HashSet<PathBuf>, String> {
    if active.is_empty() {
        return Err("empty PROMAX catalog".into());
    }
    let dir = root.join("rulesets/AdBlock");
    let mut frozen = frozen_shards(root)?;
    for name in active {
        frozen.remove(&dir.join(name));
    }
    for file in &frozen {
        // Reject broken URLs, symlinks, non-files and empty placeholders.
        let body = read_public_bounded(root, file, 64 * 1024 * 1024)?;
        if !body
            .lines()
            .map(str::trim)
            .any(|r| !r.is_empty() && !r.starts_with('#'))
        {
            return Err(format!("empty frozen PROMAX shard: {}", file.display()));
        }
    }
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if AdBlockManager::is_known_shard_filename(&name)
            && !active.contains(name.as_ref())
            && !frozen.contains(&entry.path())
        {
            return Err(format!("unlisted PROMAX shard: {name}"));
        }
    }
    Ok(frozen)
}

// A retired shard can also have Studio projections. Frozen clients use the
// original URL only. Never remove a hand-written list sharing the basename.
pub(super) fn prune_projections<'a>(
    root: &Path,
    retired: impl IntoIterator<Item = &'a PathBuf>,
) -> Result<(), String> {
    let studio = root.join("rulesets/Studio");
    for file in retired {
        let name = file
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| AdBlockManager::is_known_shard_filename(n))
            .ok_or("invalid retired PROMAX shard")?;
        let stem = name.trim_end_matches(".list");
        for (suffix, marker) in [
            (".list", "# PROMAX Studio · "),
            ("_Exceptions.list", "# Studio: explicit owners outside "),
        ] {
            let path = studio.join(format!("{stem}{suffix}"));
            if !present(&path)? {
                continue;
            }
            let text = read_public_bounded(root, &path, 64 * 1024 * 1024)?;
            if text.starts_with(marker)
                && text
                    .lines()
                    .nth(1)
                    .is_some_and(|line| line.starts_with("# Total Rules: "))
            {
                fs::remove_file(&path)
                    .map_err(|e| format!("cannot retire {}: {e}", path.display()))?;
            }
        }
    }
    Ok(())
}
