//! Review only edits to public template source manifests before recording them locally.
use super::*;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

pub struct SourceReview {
    pub id: String,
    pub diff: String,
}
fn output(root: &Path, args: &[&str]) -> Result<String, String> {
    String::from_utf8(run_git(root, &os_args(args), MAX_COMMAND_BYTES)?.checked("source review")?)
        .map_err(|_| "non-UTF-8 source review".into())
}
fn candidate(root: &Path, allowed: &[PathBuf]) -> Result<(Vec<String>, String), String> {
    let status = snapshot(root)?;
    if status.branch != "master" {
        return Err("Select master first.".into());
    }
    ensure_no_staged_changes(&status.changes)?;
    let allow: BTreeSet<_> = allowed
        .iter()
        .map(|p| p.strip_prefix(root).unwrap_or(p))
        .collect();
    let mut selected = Vec::new();
    for c in status.changes {
        let p = Path::new(&c.path);
        if !allow.contains(p) {
            continue;
        }
        let stem = p
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_suffix("_sources.list"));
        if c.status != " M"
            || p.parent() != Some(Path::new("rulesets/Sources/Links"))
            || !stem.is_some_and(|s| {
                !s.is_empty()
                    && s != "AdBlock"
                    && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            })
            || !root.join(p).symlink_metadata().is_ok_and(|m| m.is_file())
        {
            return Err("Only edits to existing template manifests can be recorded.".into());
        }
        selected.push(c.path);
    }
    if selected.is_empty() {
        return Err("No eligible source edits.".into());
    }
    Ok((
        selected,
        output(root, &["rev-parse", "HEAD"])?.trim().into(),
    ))
}
fn patch(
    root: &Path,
    base: &str,
    tree: Option<&str>,
    paths: &[String],
) -> Result<SourceReview, String> {
    let mut args = vec![
        "--literal-pathspecs",
        "diff",
        "--no-textconv",
        "--no-ext-diff",
        "--no-renames",
        "--no-color",
        "--full-index",
        "--unified=0",
        base,
    ];
    if let Some(tree) = tree {
        args.push(tree)
    }
    args.push("--");
    args.extend(paths.iter().map(String::as_str));
    let diff = output(root, &args)?;
    let mut edits = 0;
    for line in diff.lines() {
        if line.starts_with("+++") || line.starts_with("---") {
            continue;
        }
        if let Some(value) = line.strip_prefix(['+', '-']) {
            edits += 1;
            let url = url::Url::parse(value.trim())
                .map_err(|_| "Unrecognized edit; review this manifest in Git.")?;
            if url.scheme() != "https"
                || url.host_str().is_none()
                || !url.username().is_empty()
                || url.password().is_some()
                || url.query().is_some()
                || url.fragment().is_some()
                || value.contains(char::is_whitespace)
            {
                return Err("Only public HTTPS URL lines may be recorded here.".into());
            }
        }
    }
    if edits == 0 {
        return Err("No public URL changes.".into());
    }
    let mut h = Sha256::new();
    h.update(base);
    h.update([0]);
    h.update(diff.as_bytes());
    Ok(SourceReview {
        id: h
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
        diff,
    })
}
pub fn review(root: &Path, allowed: &[PathBuf]) -> Result<SourceReview, String> {
    let (paths, base) = candidate(root, allowed)?;
    patch(root, &base, None, &paths)
}
pub fn record(root: &Path, allowed: &[PathBuf], reviewed_id: &str) -> Result<String, String> {
    let (paths, base) = candidate(root, allowed)?;
    if patch(root, &base, None, &paths)?.id != reviewed_id {
        return Err("Source edits changed; review again.".into());
    }
    let mut args = vec!["--literal-pathspecs", "add", "--"];
    args.extend(paths.iter().map(String::as_str));
    output(root, &args)?;
    let tree = output(root, &["write-tree"])?;
    // Diff the immutable tree, not the live index: even concurrent staging cannot enter the commit.
    if patch(root, &base, Some(tree.trim()), &[])?.id != reviewed_id {
        return Err("Index changed. No commit was made; inspect staged files.".into());
    }
    let commit = output(
        root,
        &[
            "commit-tree",
            tree.trim(),
            "-p",
            &base,
            "-m",
            "Update reviewed template ruleset sources",
        ],
    )?;
    output(
        root,
        &[
            "update-ref",
            "-m",
            "Record reviewed template sources",
            "refs/heads/master",
            commit.trim(),
            &base,
        ],
    )?;
    Ok(commit.trim().into())
}
