use crate::promax::script_resources::{script_resource_url, validate_script_body};
use crate::promax::source::{DownloadConfig, Downloader, public_script_url};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::path::Path;
use std::time::{Duration, Instant};

fn collect(content: &str, resources: &mut BTreeSet<String>) {
    let mut in_scripts = false;
    for line in content.lines().map(str::trim) {
        if line.starts_with('[') {
            in_scripts = line.eq_ignore_ascii_case("[script]");
        } else if in_scripts
            && !line.starts_with([';', '/'])
            && let Some(url) = script_resource_url(
                crate::url_rewriter::surge_options::conditional(line)
                    .map_or(line, |(_, body)| body),
            )
        {
            resources.insert(url.to_owned());
        }
    }
}

fn baseline(root: &Path) -> Result<BTreeSet<String>, String> {
    // Include section headers so commented rules, arguments, and other sections do not count.
    let result = std::process::Command::new("git")
        .current_dir(root)
        .args([
            "grep",
            "--no-color",
            "-I",
            "-h",
            "-i",
            "-E",
            "-e",
            "^[[:space:]]*\\[|script-path",
            "HEAD",
            "--",
            "modules/surge/*.sgmodule",
            "modules/shadowrocket/*.module",
        ])
        .output()
        .map_err(|error| format!("cannot inspect published script baseline: {error}"))?;
    if !matches!(result.status.code(), Some(0 | 1)) {
        return Err("cannot inspect published script baseline in Git".into());
    }
    let mut resources = BTreeSet::new();
    collect(
        std::str::from_utf8(&result.stdout).map_err(|error| error.to_string())?,
        &mut resources,
    );
    Ok(resources)
}

fn in_rotation(url: &str, run: u64) -> bool {
    u64::from(Sha256::digest(url.as_bytes())[0]) % 7 == run % 7
}

fn pending_assets(root: &Path) -> Result<BTreeSet<String>, String> {
    // The publication step rejects a dirty index, then stages nonignored modules with git add -A.
    let result = std::process::Command::new("git")
        .current_dir(root)
        .args([
            "ls-files",
            "--others",
            "--exclude-standard",
            "-z",
            "--",
            "modules/source/scripts/*.js",
        ])
        .output()
        .map_err(|error| error.to_string())?;
    if !result.status.success() {
        return Err("cannot inspect pending publication assets".into());
    }
    Ok(result
        .stdout
        .split(|&byte| byte == 0)
        .filter_map(|path| std::str::from_utf8(path).ok())
        .filter(|path| !path.is_empty())
        .map(str::to_owned)
        .collect())
}

fn check_pending_asset(root: &Path, url: &str, pending: &BTreeSet<String>) -> Result<bool, String> {
    let Some(path) = [
        "https://raw.githubusercontent.com/nowaytouse/script_hub/master/",
        "https://cdn.jsdelivr.net/gh/nowaytouse/script_hub@master/",
    ]
    .iter()
    .find_map(|base| url.strip_prefix(base)) else {
        return Ok(false);
    };
    let Some(file) = path.strip_prefix("modules/source/scripts/") else {
        return Ok(false);
    };
    let name = file.strip_prefix("lite/").unwrap_or(file);
    if !pending.contains(path) || name.contains(['/', '\\']) || !name.ends_with(".js") {
        return Ok(false);
    }
    let target = root.join(path);
    super::require_publication_directory(root, &root.join("modules/source/scripts"))?;
    if file.starts_with("lite/") {
        super::require_publication_directory(root, &root.join("modules/source/scripts/lite"))?;
    }
    validate_script_body(&super::read_artifact(&target)?)
        .map_err(|error| format!("{path}: {error}"))?;
    Ok(true)
}

fn reachable(mut probe: impl FnMut() -> Option<u16>) -> Result<bool, Option<u16>> {
    let mut status = probe();
    if matches!(status, Some(404 | 410)) {
        status = probe();
        if matches!(status, Some(404 | 410)) {
            return Ok(false);
        }
    }
    if matches!(status, Some(200..=299)) {
        Ok(true)
    } else {
        Err(status)
    }
}

pub(super) fn check(root: &Path, rotation: Option<u64>) -> Result<(), String> {
    let mut resources = BTreeSet::new();
    for platform in ["surge", "shadowrocket"] {
        let dir = root.join("modules").join(platform);
        super::require_publication_directory(root, &dir)?;
        for entry in walkdir::WalkDir::new(dir) {
            let entry = entry.map_err(|err| err.to_string())?;
            if entry.file_type().is_symlink() {
                return Err("unexpected symlink in published modules".into());
            }
            if matches!(
                entry.path().extension().and_then(|ext| ext.to_str()),
                Some("sgmodule" | "module")
            ) {
                collect(&super::read_artifact(entry.path())?, &mut resources);
            }
        }
    }
    if resources.is_empty() {
        return Err("no active published script resources found".into());
    }
    let previous = rotation
        .map(|_| baseline(root))
        .transpose()?
        .unwrap_or_default();
    let pending = rotation
        .map(|_| pending_assets(root))
        .transpose()?
        .unwrap_or_default();
    let config = DownloadConfig {
        timeout: Duration::from_secs(8),
        batch_timeout: Duration::from_secs(180),
        ..Default::default()
    };
    let deadline = Instant::now() + config.batch_timeout;
    let downloader = Downloader::new(config);
    let (mut ok, mut missing, mut uncertain, mut new_unverified, mut skipped, mut bundled) =
        (0, 0, 0, 0, 0, 0);
    for url in &resources {
        if !public_script_url(url) {
            skipped += 1;
            continue;
        }
        let introduced = rotation.is_some() && !previous.contains(url);
        if !introduced && rotation.is_some_and(|run| !in_rotation(url, run)) {
            continue;
        }
        if check_pending_asset(root, url, &pending)? {
            bundled += 1;
            continue;
        }
        match reachable(|| downloader.public_script_status(url, deadline)) {
            Ok(true) => ok += 1,
            Ok(false) => {
                missing += 1;
                eprintln!("[ERROR] confirmed HTTP 404/410 for {url}");
            }
            Err(status) => {
                uncertain += 1;
                new_unverified += usize::from(introduced);
                eprintln!(
                    "[WARN] script resource not verified ({}): {url}",
                    status
                        .map_or_else(|| "network, redirect or deadline".into(), |n| n.to_string())
                );
            }
        }
    }
    println!(
        "[INFO] script resources: {} unique, {ok} reachable, {bundled} bundled for first publication, {missing} missing, {uncertain} inconclusive, {skipped} outside public probe policy",
        resources.len()
    );
    if missing != 0 || new_unverified != 0 {
        Err(format!(
            "script publication held: {missing} confirmed missing, {new_unverified} unverified new resources"
        ))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_paths_only_and_rotations_cover_every_public_url() {
        let url = "https://cdn.jsdelivr.net/gh/example/rules@main/ok.js";
        let mut resources = BTreeSet::new();
        collect(
            &format!(
                "[Rule]\nx = script-path=ignored.js\n[Script]\n; x = script-path=comment.js\n# x = script-path=comment.js\nx = argument=\"script-path=not-a-url\", script-path={url}\n[Panel]\np = script-path=ignored.js\n"
            ),
            &mut resources,
        );
        assert_eq!(resources, BTreeSet::from([url.into()]));
        assert_eq!((1..=7).filter(|&run| in_rotation(url, run)).count(), 1);
        assert!(public_script_url(url));
        for invalid in [
            "https://raw.githubusercontent.com.evil/o/r/main/a.js",
            "https://raw.githubusercontent.com/o/r/main/a.js?token=x",
            "https://raw.githubusercontent.com/o/r/main/github_pat_fixture/a.js",
            "https://user@github.com/o/r/releases/latest/download/a.js",
            "https://github.com/o/r/evil/redirect.js",
            "http://raw.githubusercontent.com/o/r/main/a.js",
            "https://cdn.jsdelivr.net/gh/o/r@main/../a.js",
        ] {
            assert!(!public_script_url(invalid));
        }
    }

    #[test]
    fn confirms_missing_but_never_promotes_transient_failure_to_missing() {
        for (responses, expected) in [
            (vec![Some(404), Some(410)], Ok(false)),
            (vec![Some(404), Some(200)], Ok(true)),
            (vec![Some(404), Some(429)], Err(Some(429))),
            (vec![Some(403)], Err(Some(403))),
            (vec![None], Err(None)),
        ] {
            let mut results = responses.into_iter();
            assert_eq!(reachable(|| results.next().unwrap()), expected);
        }
    }

    #[test]
    fn accepts_only_new_deliverable_mirror_bytes_without_masking_an_existing_404() {
        let root =
            std::env::temp_dir().join(format!("script-health-assets-{}", std::process::id()));
        std::fs::create_dir_all(root.join("modules/source/scripts")).unwrap();
        let path = "modules/source/scripts/test.js";
        let url = format!("https://raw.githubusercontent.com/nowaytouse/script_hub/master/{path}");
        let pending = BTreeSet::from([path.into()]);
        std::fs::write(root.join(path), "function handler() { $done({}); }").unwrap();
        assert!(check_pending_asset(&root, &url, &pending).unwrap());
        assert!(!check_pending_asset(&root, &url, &BTreeSet::new()).unwrap());
        assert!(
            !check_pending_asset(&root, &url.replace("/master/", "/other/"), &pending).unwrap()
        );
        std::fs::write(root.join(path), "<html>not a script</html>").unwrap();
        assert!(check_pending_asset(&root, &url, &pending).is_err());
        let lite = "modules/source/scripts/lite/test.js";
        std::fs::create_dir_all(root.join("modules/source/scripts/lite")).unwrap();
        std::fs::write(root.join(lite), "function handler() { $done({}); }").unwrap();
        assert!(
            check_pending_asset(
                &root,
                &url.replace(path, lite),
                &BTreeSet::from([lite.into()])
            )
            .unwrap()
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
