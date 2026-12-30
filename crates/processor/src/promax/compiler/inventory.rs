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
            // A maintenance release can stop using a retired URL while older
            // downloaded snapshots still need its immutable compatibility copy.
            let line = line.strip_prefix("# HubLegacyRuleSet: ").unwrap_or(line);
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
    Ok(classify(root, &catalog)?.frozen)
}

pub(super) struct Inventory<'a> {
    pub(super) frozen: HashSet<PathBuf>,
    series: std::collections::BTreeMap<&'a str, usize>,
}

pub(super) fn classify<'a>(root: &Path, catalog: &'a CatalogJson) -> Result<Inventory<'a>, String> {
    let dir = root.join("rulesets/AdBlock");
    let mut active = HashSet::new();
    let mut series = std::collections::BTreeMap::<&str, usize>::new();
    for shard in &catalog.shards {
        let name = shard
            .file
            .strip_prefix("rulesets/AdBlock/")
            .ok_or("invalid PROMAX path")?;
        if !AdBlockManager::is_known_shard_filename(name) || !active.insert(name) {
            return Err(format!("invalid or duplicate PROMAX shard: {name}"));
        }
        let index = super::SHARD_INDEX_RE
            .captures(name)
            .map_or(Some(1), |caps| {
                let prefix = &name[..caps.get(0).unwrap().start()];
                *series.entry(prefix).or_default() += 1;
                caps[1].parse::<usize>().ok()
            });
        if AdBlockManager::category_from_filename(name) != shard.category
            || index != Some(shard.shard_index)
            || shard.shard_index == 0
            || shard.rule_count == 0
            || shard.rule_count > catalog.rules_per_shard_max
        {
            return Err(format!(
                "PROMAX catalog metadata mismatch: {name} (category={}, index={}, rules={})",
                shard.category, shard.shard_index, shard.rule_count
            ));
        }
        let path = dir.join(name);
        if !present(&path)? || !path.is_file() {
            return Err(format!("missing active PROMAX shard: {name}"));
        }
    }
    if active.is_empty() {
        return Err("empty PROMAX catalog".into());
    }
    // Frozen URLs can account for a retired tail, never a hole in the active series.
    for (prefix, &count) in &series {
        if active.contains(format!("{prefix}.list").as_str()) {
            return Err(format!("mixed split and unsplit PROMAX shards: {prefix}"));
        }
        for i in 1..=count {
            let expected = format!("{prefix}_{i:02}.list");
            if !active.contains(expected.as_str()) {
                return Err(format!(
                    "missing active PROMAX shard in catalog: {expected}"
                ));
            }
        }
    }
    let mut frozen = frozen_shards(root)?;
    for name in &active {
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
    Ok(Inventory { frozen, series })
}

impl Inventory<'_> {
    pub(super) fn check_header(&self, shard: &super::ShardItem, text: &str) -> Result<(), String> {
        let name = shard.file.rsplit('/').next().unwrap();
        for line in text.lines().take_while(|line| line.starts_with('#')) {
            if let Some(label) = line.strip_prefix("# Shard: ") {
                let key = super::SHARD_INDEX_RE.replace(name, "");
                let count = self.series.get(key.as_ref()).copied().unwrap_or(1);
                let expected = format!("{}/{count}", shard.shard_index);
                if label != expected {
                    return Err(format!(
                        "PROMAX shard header mismatch: {} (catalog {expected}, file {label})",
                        shard.file
                    ));
                }
            }
        }
        Ok(())
    }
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
