//! Commit a user-confirmed change only to the exact file they opened.
//! Stage on the same volume. An exchange keeps the displaced file available
//! until both the new output and the previous version have been read back.
use crate::vault::{self, destination::safe_export_destination};
use rustix::fs::{CWD, RenameFlags, renameat_with};
use std::fs::{self, File};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use zeroize::Zeroizing;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Problem {
    Changed,
    Unsafe,
    Io,
    Inspect,
}

fn matches(path: &Path, value: &str) -> bool {
    vault::read_bounded(path)
        .ok()
        .map(Zeroizing::new)
        .is_some_and(|raw| raw.as_slice() == value.as_bytes())
}
fn swap(a: &Path, b: &Path) -> Result<(), Problem> {
    renameat_with(CWD, a, CWD, b, RenameFlags::EXCHANGE).map_err(|_| Problem::Io)
}
fn random() -> Result<String, Problem> {
    let mut id = [0u8; 16];
    getrandom::fill(&mut id).map_err(|_| Problem::Io)?;
    Ok(id.iter().map(|b| format!("{b:02x}")).collect())
}
fn guarded(path: &Path) -> Result<File, Problem> {
    let file = File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| Problem::Unsafe)?;
    let info = file.metadata().map_err(|_| Problem::Io)?;
    if !info.is_file()
        || info.nlink() != 1
        || info.permissions().readonly()
        || info.uid() != rustix::process::geteuid().as_raw()
    {
        return Err(Problem::Unsafe);
    }
    file.try_lock().map_err(|_| Problem::Changed)?;
    Ok(file)
}

pub(crate) fn replace(
    path: &Path,
    expected: &str,
    output: &str,
    recovery: Option<&Path>,
) -> Result<(), Problem> {
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("conf"))
        || !safe_export_destination(path, None)
        || output.is_empty()
        || expected == output
        || output.len() > super::MAX
        || expected.len() > super::MAX
    {
        return Err(Problem::Unsafe);
    }
    let parent = vault::checked_parent(path).map_err(|_| Problem::Unsafe)?;
    let old = guarded(path)?;
    if !matches(path, expected) {
        return Err(Problem::Changed);
    }
    let tag = random()?;
    let stage = parent.join(format!(".hub-{tag}.writing"));
    vault::write_private(&stage, output.as_bytes(), false).map_err(|_| Problem::Io)?;
    let before = (|| {
        let staged = guarded(&stage)?;
        if !matches(&stage, output) {
            return Err(Problem::Io);
        }
        if let Some(folder) = recovery {
            let backup = folder.join(format!(
                "{}-{tag}.conf",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_err(|_| Problem::Io)?
                    .as_secs()
            ));
            vault::create_private_parent(&backup).map_err(|_| Problem::Io)?;
            if !safe_export_destination(&backup, None) {
                return Err(Problem::Unsafe);
            }
            vault::write_private(&backup, expected.as_bytes(), false).map_err(|_| Problem::Io)?;
            if !matches(&backup, expected) {
                return Err(Problem::Io);
            }
        }
        let current = fs::symlink_metadata(path).map_err(|_| Problem::Changed)?;
        let opened = old.metadata().map_err(|_| Problem::Io)?;
        if (current.dev(), current.ino()) != (opened.dev(), opened.ino())
            || !matches(path, expected)
        {
            return Err(Problem::Changed);
        }
        swap(path, &stage)?;
        Ok(staged)
    })();
    let _new = match before {
        Ok(file) => file,
        Err(e) => {
            if matches(&stage, output) {
                let _ = fs::remove_file(stage);
            }
            return Err(e);
        }
    };
    if !matches(path, output) {
        return Err(Problem::Inspect);
    }
    if !matches(&stage, expected) {
        if swap(path, &stage).is_err() || !matches(&stage, output) {
            return Err(Problem::Inspect);
        }
        fs::remove_file(stage).map_err(|_| Problem::Inspect)?;
        return Err(Problem::Changed);
    }
    fs::remove_file(stage).map_err(|_| Problem::Inspect)?;
    File::open(parent)
        .and_then(|d| d.sync_all())
        .map_err(|_| Problem::Inspect)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};
    #[test]
    fn require_current_origin_keep_private_recovery_and_guard_undo() {
        let root = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(random().unwrap());
        fs::create_dir(&root).unwrap();
        let file = root.join("fixture.conf.conf");
        let backup = root.join("recovery");
        let before = "[General]\r\n[Rule]\r\nFINAL,DIRECT\r\n";
        let after = "[General]\r\nipv6 = true\r\n[Rule]\r\nFINAL,DIRECT\r\n";
        vault::write_private(&file, before.as_bytes(), false).unwrap();
        let blocked = guarded(&file).unwrap();
        assert_eq!(
            replace(&file, before, after, Some(&backup)),
            Err(Problem::Changed)
        );
        drop(blocked);
        assert_eq!(
            replace(&file, "stale", after, Some(&backup)),
            Err(Problem::Changed)
        );
        assert!(matches(&file, before) && !backup.exists());
        let alias = root.join("alias.conf");
        symlink(&file, &alias).unwrap();
        assert!(replace(&alias, before, after, Some(&backup)).is_err());
        let hard = root.join("another.conf");
        fs::hard_link(&file, &hard).unwrap();
        assert!(replace(&file, before, after, Some(&backup)).is_err());
        fs::remove_file(hard).unwrap();
        replace(&file, before, after, Some(&backup)).unwrap();
        assert!(matches(&file, after));
        let saved = fs::read_dir(&backup)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert!(matches(&saved, before));
        for p in [&saved, &file] {
            assert_eq!(fs::metadata(p).unwrap().permissions().mode() & 0o777, 0o600);
        }
        fs::write(&file, "independent edit").unwrap();
        assert_eq!(replace(&file, after, before, None), Err(Problem::Changed));
        assert!(matches(&file, "independent edit"));
        fs::write(&file, after).unwrap();
        replace(&file, after, before, None).unwrap();
        assert!(matches(&file, before));
        fs::remove_dir_all(root).unwrap();
    }
}
