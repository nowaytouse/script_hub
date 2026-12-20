//! Reviewed local generation and explicit publication.
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn git_command(root: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .args([
            "-c",
            if cfg!(windows) {
                "core.hooksPath=NUL"
            } else {
                "core.hooksPath=/dev/null"
            },
            "-c",
            "core.fsmonitor=false",
            "-c",
            "credential.interactive=false",
        ])
        .env("GIT_TERMINAL_PROMPT", "0")
        .current_dir(root);
    command
}

fn git_bounded(root: &Path, args: &[&str], limit: usize) -> Result<(String, bool), String> {
    let mut child = git_command(root)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot start git: {e}"))?;
    let mut bytes = Vec::new();
    child
        .stdout
        .take()
        .ok_or("git output unavailable")?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("cannot read git output: {e}"))?;
    let truncated = bytes.len() > limit;
    let status = child
        .wait()
        .map_err(|e| format!("cannot wait for git: {e}"))?;
    if !status.success() && !truncated {
        return Err(format!(
            "git {} failed; no changes were discarded",
            args.first().unwrap_or(&"")
        ));
    }
    if truncated {
        bytes.truncate(limit);
    }
    Ok((
        String::from_utf8_lossy(&bytes).trim_end().to_owned(),
        truncated,
    ))
}

fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let (text, truncated) = git_bounded(root, args, 8 * 1024 * 1024)?;
    if truncated {
        return Err("git output exceeded the safety limit".into());
    }
    Ok(text)
}

fn clean(root: &Path) -> Result<(), String> {
    if !git(root, &["status", "--porcelain=v1", "--untracked-files=all"])?.is_empty() {
        return Err(
            "working tree or index is not clean; preserve and review existing edits first".into(),
        );
    }
    Ok(())
}

fn fetch(root: &Path) -> Result<String, String> {
    git(
        root,
        &[
            "fetch",
            "origin",
            "refs/heads/master:refs/remotes/origin/master",
        ],
    )?;
    git(root, &["rev-parse", "refs/remotes/origin/master"])
}

fn branch(root: &Path) -> Result<(), String> {
    let gitdir = root.join(".git");
    if !std::fs::symlink_metadata(&gitdir).is_ok_and(|m| m.is_dir())
        || !std::fs::symlink_metadata(gitdir.join("config")).is_ok_and(|m| m.is_file())
    {
        return Err(
            "repository Git directory and config must be regular, non-symlink paths".into(),
        );
    }
    let top = git(root, &["rev-parse", "--show-toplevel"])?;
    if std::fs::canonicalize(root).ok() != std::fs::canonicalize(top).ok()
        || git(root, &["branch", "--show-current"])? != "master"
    {
        return Err("select the repository root on master".into());
    }
    if !cfg!(test) {
        for args in [
            &["remote", "get-url", "--all", "origin"][..],
            &["remote", "get-url", "--push", "--all", "origin"][..],
        ] {
            let url = git(root, args)?;
            if !matches!(
                url.as_str(),
                "https://github.com/nowaytouse/script_hub.git"
                    | "https://github.com/nowaytouse/script_hub"
                    | "git@github.com:nowaytouse/script_hub.git"
            ) {
                return Err(
                    "origin fetch and push must both point to the official Script Hub repository"
                        .into(),
                );
            }
        }
    }
    Ok(())
}

fn source_commits(root: &Path, remote: &str, allowed: &[String]) -> Result<(), String> {
    git(root, &["merge-base", "--is-ancestor", remote, "HEAD"]).map_err(|_| {
        "master is behind or has diverged from origin/master; synchronize first".to_string()
    })?;
    let commits = git(root, &["rev-list", "--reverse", &format!("{remote}..HEAD")])?;
    for commit in commits.lines() {
        let parents = git(root, &["rev-list", "--parents", "-n", "1", commit])?;
        if parents.split_whitespace().count() != 2 {
            return Err("unpushed merge commits are not allowed".into());
        }
        let names = git(
            root,
            &[
                "diff-tree",
                "--no-commit-id",
                "--name-only",
                "-r",
                "-z",
                commit,
            ],
        )?;
        if names
            .split('\0')
            .filter(|s| !s.is_empty())
            .any(|s| !allowed.iter().any(|path| path == s))
        {
            return Err("unpushed commits contain changes outside source manifests".into());
        }
    }
    Ok(())
}

fn receipt(root: &Path) -> Result<PathBuf, String> {
    let path = root.join(git(
        root,
        &["rev-parse", "--git-path", "script-hub-reviewed-refresh"],
    )?);
    match std::fs::symlink_metadata(&path) {
        Ok(metadata) if !metadata.is_file() => return Err("invalid refresh receipt path".into()),
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            return Err(format!("cannot inspect refresh receipt: {error}"));
        }
        _ => {}
    }
    Ok(path)
}

fn cargo(root: &Path, binary: &str, args: &[&str]) -> Result<(), String> {
    let executable =
        std::env::current_exe().map_err(|e| format!("cannot find trusted executable: {e}"))?;
    let mut child = Command::new(executable)
        .arg(format!("--internal-template-{binary}"))
        .args(args)
        .current_dir(root)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot start {binary}: {e}"))?;
    fn warning(mut stream: impl Read) -> Result<bool, String> {
        let mut buffer = [0; 8192];
        let mut tail = Vec::new();
        let mut found = false;
        loop {
            let n = stream
                .read(&mut buffer)
                .map_err(|e| format!("cannot read updater output: {e}"))?;
            if n == 0 {
                break;
            }
            tail.extend_from_slice(&buffer[..n]);
            found |= tail.windows(6).any(|part| part == b"[WARN]");
            let keep = tail.len().saturating_sub(5);
            tail.drain(..keep);
        }
        Ok(found)
    }
    let stdout = child.stdout.take().ok_or("updater stdout unavailable")?;
    let stderr = child.stderr.take().ok_or("updater stderr unavailable")?;
    let a = std::thread::spawn(move || warning(stdout));
    let b = std::thread::spawn(move || warning(stderr));
    let status = child
        .wait()
        .map_err(|e| format!("cannot wait for {binary}: {e}"))?;
    let warnings = a.join().map_err(|_| "cannot monitor updater stdout")??
        | b.join().map_err(|_| "cannot monitor updater stderr")??;
    if !status.success() || (binary == "update" && warnings) {
        return Err(format!(
            "{binary} failed or reported an incomplete refresh; the original worktree was not modified"
        ));
    }
    Ok(())
}

/// Private child-process entry point; never executes code from the selected checkout.
pub fn internal_command() -> Option<std::process::ExitCode> {
    let mut args = std::env::args().skip(1);
    match args.next()?.as_str() {
        "--internal-template-update" => Some(crate::update_cli::run_cli(args)),
        "--internal-template-validate" => Some(crate::validate_cli::run_cli(args)),
        _ => None,
    }
}

/// Refresh locally and return the exact staged Git tree to review.
#[cfg(feature = "gui")]
pub(crate) fn refresh_dns(root: &Path) -> Result<String, String> {
    refresh_with(root, &[], |work| {
        super::source_registry::check(work, None)?;
        super::general_update::refresh_helper_dns(work)
    })
}

pub fn refresh(root: &Path, singbox: &Path, allowed: &[String]) -> Result<String, String> {
    let singbox = &std::fs::canonicalize(singbox).map_err(|e| format!("invalid sing-box: {e}"))?;
    if !singbox.is_file() {
        return Err("sing-box executable is required for a full refresh".into());
    }
    refresh_with(root, allowed, |work| {
        let root_arg = work.to_str().ok_or("repository path is not UTF-8")?;
        let singbox_arg = singbox.to_str().ok_or("sing-box path is not UTF-8")?;
        cargo(work, "validate", &["--root", root_arg])?;
        cargo(
            work,
            "update",
            &[
                "--root",
                root_arg,
                "--unattended",
                "--strict-upstream",
                "--singbox",
                singbox_arg,
            ],
        )?;
        cargo(work, "validate", &["--root", root_arg])
    })
}

fn apply_patch_stream(work: &Path, root: &Path, check: bool) -> Result<(), String> {
    let mut diff = git_command(work)
        .args([
            "diff",
            "--cached",
            "--binary",
            "--full-index",
            "--no-ext-diff",
            "--no-textconv",
            "HEAD",
            "--",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot prepare generated patch: {e}"))?;
    let stdout = diff.stdout.take().ok_or("generated patch unavailable")?;
    let mut apply = git_command(root);
    apply.args(["apply", "--index", "--binary"]);
    if check {
        apply.arg("--check");
    }
    let result = apply
        .arg("-")
        .stdin(Stdio::from(stdout))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let status = diff
        .wait()
        .map_err(|e| format!("cannot finish generated patch: {e}"))?;
    if !status.success()
        || !result
            .map_err(|e| format!("cannot apply generated patch: {e}"))?
            .success()
    {
        return Err("generated patch could not be safely applied; inspect the worktree and index before retrying".into());
    }
    Ok(())
}

fn refresh_with(
    root: &Path,
    allowed: &[String],
    generate: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<String, String> {
    let root = &std::fs::canonicalize(root).map_err(|e| format!("invalid repository: {e}"))?;
    branch(root)?;
    clean(root)?;
    let remote = fetch(root)?;
    if allowed.iter().any(|p| {
        !p.starts_with("rulesets/Sources/Links/")
            || !p.ends_with("_sources.list")
            || p.contains(['\n', '\r'])
            || p.contains("..")
    }) {
        return Err("invalid source manifest allowlist".into());
    }
    if git(root, &["merge-base", "--is-ancestor", "HEAD", &remote]).is_ok() {
        clean(root)?;
        git(
            root,
            &["merge", "--ff-only", "--no-overwrite-ignore", &remote],
        )?;
    }
    source_commits(root, &remote, allowed)?;
    let head = git(root, &["rev-parse", "HEAD"])?;
    let receipt = receipt(root)?;
    std::fs::write(&receipt, "incomplete\n")
        .map_err(|e| format!("cannot mark refresh incomplete: {e}"))?;
    let unique = format!(
        "script-hub-refresh-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos()
    );
    let temporary = std::env::temp_dir().join(unique);
    #[cfg(unix)]
    let created = {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new().mode(0o700).create(&temporary)
    };
    #[cfg(not(unix))]
    let created = std::fs::create_dir(&temporary);
    created.map_err(|e| format!("cannot create temporary directory: {e}"))?;
    let work = temporary.join("worktree");
    let work_arg = work.to_str().ok_or("temporary path is not UTF-8")?;
    if let Err(error) = git(root, &["worktree", "add", "--detach", work_arg, &head]) {
        let _ = std::fs::remove_dir(&temporary);
        return Err(error);
    }
    let result = (|| {
        generate(&work)?;
        let changed = git(
            &work,
            &["status", "--porcelain=v1", "-z", "--untracked-files=all"],
        )?;
        for item in changed.split('\0').filter(|s| !s.is_empty()) {
            let name = item.get(3..).ok_or("invalid git status")?;
            if !["modules/", "rulesets/", "dns/"]
                .iter()
                .any(|prefix| name.starts_with(prefix))
            {
                return Err(format!("unexpected changed path: {name}"));
            }
        }
        let mut paths = vec!["add", "-A", "--", "modules", "rulesets"];
        if work.join("dns").exists() || !git(&work, &["ls-files", "--", "dns"])?.is_empty() {
            paths.push("dns");
        }
        git(&work, &paths)?;
        let tree = git(&work, &["write-tree"])?;
        if git(root, &["rev-parse", "HEAD"])? != head {
            return Err("HEAD changed during refresh".into());
        }
        clean(root)?;
        if tree != git(root, &["rev-parse", "HEAD^{tree}"])? {
            apply_patch_stream(&work, root, true)?;
            if git(root, &["rev-parse", "HEAD"])? != head {
                return Err("HEAD changed before applying refresh".into());
            }
            clean(root)?;
            apply_patch_stream(&work, root, false)?;
        }
        if git(root, &["write-tree"])? != tree {
            return Err("applied tree differs from generated tree; inspect the index".into());
        }
        std::fs::write(
            &receipt,
            format!("{head}\n{remote}\n{tree}\n{}", allowed.join("\n")),
        )
        .map_err(|e| format!("cannot record reviewed tree: {e}"))?;
        Ok(tree)
    })();
    let cleanup = git(root, &["worktree", "remove", "--force", work_arg]);
    if cleanup.is_ok() {
        let _ = std::fs::remove_dir(&temporary);
    }
    match cleanup {
        Ok(_) => result,
        Err(_) => {
            let _ = std::fs::write(&receipt, "incomplete\n");
            Err(format!(
                "temporary worktree cleanup failed at {}; inspect it before removal",
                work.display()
            ))
        }
    }
}

/// Return the staged patch only while it still matches the requested review ID.
pub fn review(root: &Path, reviewed_tree: &str) -> Result<String, String> {
    branch(root)?;
    let saved = std::fs::read_to_string(receipt(root)?)
        .map_err(|e| format!("no successful refresh receipt: {e}"))?;
    let fields: Vec<_> = saved.lines().collect();
    if fields.len() < 3
        || fields[2] != reviewed_tree
        || git(root, &["rev-parse", "HEAD"])? != fields[0]
        || git(root, &["write-tree"])? != reviewed_tree
    {
        return Err("review ID or staged tree changed".into());
    }
    let (mut diff, truncated) = git_bounded(
        root,
        &["diff", "--cached", "--no-ext-diff", "--no-textconv", "--"],
        256 * 1024,
    )?;
    if truncated {
        diff.push_str(
            "\n[Diff truncated. Review the complete staged diff in Git before publishing.]\n",
        );
    }
    Ok(diff)
}

/// Publish only the exact tree reviewed after a successful refresh.
pub fn publish(root: &Path, reviewed_tree: &str) -> Result<String, String> {
    branch(root)?;
    let saved = std::fs::read_to_string(receipt(root)?)
        .map_err(|e| format!("no successful refresh receipt: {e}"))?;
    let fields: Vec<_> = saved.lines().collect();
    if fields.len() < 3 || fields[2] != reviewed_tree {
        return Err("review ID does not match a complete refresh".into());
    }
    if git(root, &["rev-parse", "HEAD"])? != fields[0] || git(root, &["write-tree"])? != fields[2] {
        return Err("HEAD or staged tree changed since review".into());
    }
    if !git(root, &["diff", "--name-only"])?.is_empty()
        || !git(root, &["ls-files", "--others", "--exclude-standard"])?.is_empty()
    {
        return Err("unstaged or untracked changes prevent publication".into());
    }
    let remote = fetch(root)?;
    if remote != fields[1] {
        return Err("origin/master changed since refresh; review a new refresh".into());
    }
    source_commits(
        root,
        &remote,
        &fields[3..]
            .iter()
            .map(|s| (*s).to_owned())
            .collect::<Vec<_>>(),
    )?;
    let outcome = if git(root, &["rev-parse", "HEAD^{tree}"])? == reviewed_tree {
        "unchanged"
    } else {
        "changed"
    };
    git(
        root,
        &[
            "commit",
            "--allow-empty",
            "-m",
            &format!(
                "chore(generation): Modules, rulesets and DNS | {outcome} | reviewed local refresh"
            ),
        ],
    )?;
    let commit = git(root, &["rev-parse", "HEAD"])?;
    if git(root, &["rev-parse", "HEAD^{tree}"])? != reviewed_tree {
        return Err("commit hooks changed the reviewed tree; not published".into());
    }
    git(root, &["merge-base", "--is-ancestor", &remote, &commit])
        .map_err(|_| "refusing a non-fast-forward publication".to_string())?;
    git(
        root,
        &[
            "push",
            &format!("--force-with-lease=refs/heads/master:{remote}"),
            "origin",
            &format!("{commit}:refs/heads/master"),
        ],
    )?;
    Ok(commit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn publication_requires_exact_review_and_rejects_remote_drift() {
        let dir = std::env::temp_dir().join(format!(
            "script-hub-review-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(
            Command::new("git")
                .args(["init", "--bare", "--initial-branch=master", "remote.git"])
                .current_dir(&dir)
                .status()
                .unwrap()
                .success()
        );
        assert!(
            Command::new("git")
                .args(["clone", "remote.git", "work"])
                .current_dir(&dir)
                .status()
                .unwrap()
                .success()
        );
        let root = dir.join("work");
        git(&root, &["config", "user.email", "fixture@example.invalid"]).unwrap();
        git(&root, &["config", "user.name", "Fixture"]).unwrap();
        std::fs::create_dir_all(root.join("rulesets")).unwrap();
        std::fs::create_dir_all(root.join("modules")).unwrap();
        std::fs::write(root.join("rulesets/example"), "baseline\n").unwrap();
        std::fs::write(root.join("modules/example"), "baseline\n").unwrap();
        git(&root, &["add", "rulesets", "modules"]).unwrap();
        git(&root, &["commit", "-m", "initial"]).unwrap();
        git(&root, &["push", "origin", "master"]).unwrap();
        let failure = refresh_with(&root, &[], |work| {
            std::fs::write(work.join("rulesets/example"), "partial\n").unwrap();
            Err("simulated updater failure".into())
        });
        assert!(failure.is_err());
        assert_eq!(
            git(&root, &["worktree", "list", "--porcelain"])
                .unwrap()
                .lines()
                .filter(|line| line.starts_with("worktree "))
                .count(),
            1
        );
        assert_eq!(
            std::fs::read_to_string(root.join("rulesets/example")).unwrap(),
            "baseline\n"
        );
        clean(&root).unwrap();
        let concurrent = refresh_with(&root, &[], |work| {
            std::fs::write(work.join("rulesets/example"), "generated\n").unwrap();
            std::fs::write(root.join("rulesets/private"), "local change\n").unwrap();
            Ok(())
        });
        assert!(concurrent.is_err());
        assert_eq!(
            std::fs::read_to_string(root.join("rulesets/private")).unwrap(),
            "local change\n"
        );
        assert_eq!(
            std::fs::read_to_string(root.join("rulesets/example")).unwrap(),
            "baseline\n"
        );
        std::fs::remove_file(root.join("rulesets/private")).unwrap();
        let tree = refresh_with(&root, &[], |work| {
            std::fs::write(work.join("rulesets/example"), "generated\n").unwrap();
            Ok(())
        })
        .unwrap();
        assert_eq!(
            git(&root, &["worktree", "list", "--porcelain"])
                .unwrap()
                .lines()
                .filter(|line| line.starts_with("worktree "))
                .count(),
            1
        );
        assert!(review(&root, &tree).unwrap().contains("+generated"));
        assert!(publish(&root, "wrong").is_err());
        let reviewed_bytes = std::fs::read(root.join("rulesets/example")).unwrap();
        std::fs::write(root.join("rulesets/example"), "drift\n").unwrap();
        assert!(publish(&root, &tree).is_err());
        std::fs::write(root.join("rulesets/example"), reviewed_bytes).unwrap();
        let commit = publish(&root, &tree).unwrap();
        assert_eq!(git(&root, &["rev-parse", "origin/master"]).unwrap(), commit);
        assert!(publish(&root, &tree).is_err());
        let unchanged = refresh_with(&root, &[], |_| Ok(())).unwrap();
        assert_eq!(unchanged, tree);
        let noop = publish(&root, &unchanged).unwrap();
        assert_ne!(noop, commit);
        assert!(
            git(&root, &["log", "-1", "--format=%s"])
                .unwrap()
                .contains("unchanged")
        );
        std::fs::write(root.join("rulesets/example"), "next\n").unwrap();
        git(&root, &["add", "rulesets"]).unwrap();
        let next_tree = git(&root, &["write-tree"]).unwrap();
        std::fs::write(
            receipt(&root).unwrap(),
            format!("{noop}\n{noop}\n{next_tree}\n"),
        )
        .unwrap();
        assert!(
            Command::new("git")
                .args(["clone", "remote.git", "other"])
                .current_dir(&dir)
                .status()
                .unwrap()
                .success()
        );
        assert!(
            Command::new("git")
                .args(["clone", "remote.git", "behind"])
                .current_dir(&dir)
                .status()
                .unwrap()
                .success()
        );
        let behind = dir.join("behind");
        let other = dir.join("other");
        git(&other, &["config", "user.email", "fixture@example.invalid"]).unwrap();
        git(&other, &["config", "user.name", "Fixture"]).unwrap();
        std::fs::write(other.join("rulesets/example"), "remote\n").unwrap();
        git(&other, &["add", "rulesets"]).unwrap();
        git(&other, &["commit", "-m", "remote update"]).unwrap();
        git(&other, &["push", "origin", "master"]).unwrap();
        assert!(
            refresh_with(&behind, &[], |work| {
                std::fs::write(work.join("rulesets/example"), "partial\n").unwrap();
                Err("simulated validation failure".into())
            })
            .is_err()
        );
        assert_eq!(
            std::fs::read_to_string(behind.join("rulesets/example"))
                .unwrap()
                .replace("\r\n", "\n"),
            "remote\n"
        );
        clean(&behind).unwrap();
        assert!(
            publish(&root, &next_tree)
                .unwrap_err()
                .contains("changed since refresh")
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
