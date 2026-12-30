//! Public data only. The source is the fixed project path over authenticated
//! HTTPS, not a URL from the manifest. SHA-256 binds the two responses; it
//! is not a publisher signature. No account, token, app settings or draft
//! fields are sent. An update must also pass the normal manual unlock gate.
use crate::vault::{self, Client, Template, UnlockedVault, VaultError};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use std::time::Duration;

const ORIGIN: &str =
    "https://raw.githubusercontent.com/nowaytouse/script_hub/master/crates/processor/assets/";
const MANIFEST: &str = "templates.release.json";
const PAYLOAD: &str = "templates.vault";
const BUILTIN: &[u8] = include_bytes!("../../../assets/templates.vault");
const INDEX: &[u8] = include_bytes!("../../../assets/templates.release.json");
const MAX_INDEX: usize = 1024;
const MAX_BUNDLE: usize = 2 * 1024 * 1024;
const PREFIX: &[u8] = b"HubPublicTemplates/1\n";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Issue {
    Network,
    Format,
    Integrity,
    Rollback,
    Storage,
    Busy,
    Incompatible,
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Manifest {
    schema: u8,
    pub revision: u32,
    pub published: String,
    bytes: usize,
    sha256: String,
}

fn sha(data: &[u8]) -> String {
    use std::fmt::Write;
    let mut output = String::with_capacity(64);
    for byte in Sha256::digest(data) {
        write!(output, "{byte:02x}").expect("writing to a string");
    }
    output
}

impl Manifest {
    fn parse(bytes: &[u8]) -> Result<Self, Issue> {
        if bytes.len() > MAX_INDEX {
            return Err(Issue::Format);
        }
        let m: Self = serde_json::from_slice(bytes).map_err(|_| Issue::Format)?;
        if m.schema != 1
            || m.revision == 0
            || !(65..=MAX_BUNDLE).contains(&m.bytes)
            || m.sha256.len() != 64
            || !m
                .sha256
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            || !jiff::civil::Date::strptime("%Y-%m-%d", &m.published)
                .is_ok_and(|d| d.to_string() == m.published)
        {
            return Err(Issue::Format);
        }
        Ok(m)
    }

    fn verify(&self, data: &[u8]) -> Result<(), Issue> {
        if self.bytes != data.len() || sha(data) != self.sha256 {
            return Err(Issue::Integrity);
        }
        Ok(())
    }

    fn newer(&self, current: &Self) -> Result<bool, Issue> {
        if self == current {
            return Ok(false);
        }
        if self.revision <= current.revision || self.published < current.published {
            return Err(Issue::Rollback);
        }
        Ok(true)
    }
}

pub(crate) struct Release {
    pub manifest: Manifest,
    pub library: UnlockedVault,
    pub installed: Option<String>,
    pub warning: Option<Issue>,
}

fn date(path: &Path) -> Option<String> {
    let at = fs::metadata(path).ok()?.modified().ok()?;
    let at = jiff::Timestamp::try_from(at).ok()?;
    Some(
        at.to_zoned_datetime(jiff::tz::TimeZone::system())
            .strftime("%Y-%m-%d %H:%M")
            .to_string(),
    )
}

// The remote package is data, never a script/plugin or an arbitrary profile.
// v1 allows updated lists in existing Surge rulesets. Keep the frozen clients,
// provider slots, DNS, listener, rewrite, MITM and controller surfaces pinned.
fn permitted(current: &Template, incoming: &Template) -> bool {
    if current.client != incoming.client {
        return false;
    }
    if incoming.client != Client::Surge {
        return incoming.content == current.content && incoming.name == current.name;
    }
    fn fixed_lines(s: &str) -> impl Iterator<Item = &str> {
        let mut rules = false;
        s.lines().filter(move |raw| {
            let line = raw.trim();
            if line.starts_with('[') { rules = line.starts_with("[Ruleset "); }
            let list = line.strip_prefix("RULE-SET,https://raw.githubusercontent.com/nowaytouse/script_hub/master/rulesets/RULE-SET/");
            !(rules && list.is_some_and(|path| path.ends_with(".list")
                && path.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))))
        })
    }
    fixed_lines(&current.content).eq(fixed_lines(&incoming.content))
}

fn validate(data: &[u8], password: &str, base: &UnlockedVault) -> Result<UnlockedVault, Issue> {
    let mut incoming = vault::unlock(data, password).map_err(|_| Issue::Integrity)?;
    super::prepare_public(&mut incoming).map_err(|_| Issue::Incompatible)?;
    let list = &incoming.library().templates;
    let old = &base.library().templates;
    if list.len() != old.len()
        || !old.iter().zip(list).all(|(a,b)|
        // The FlClash companion is generated locally from the checked Surge source.
        (a.client == Client::FlClash && b.client == Client::FlClash) || permitted(a,b))
    {
        return Err(Issue::Incompatible);
    }
    Ok(incoming)
}

fn cache_envelope(path: &Path) -> Result<Option<(Manifest, Vec<u8>)>, Issue> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Ok(meta) if meta.len() <= (MAX_BUNDLE + MAX_INDEX + PREFIX.len() + 1) as u64 => (),
        _ => return Err(Issue::Storage),
    }
    let file = vault::read_bounded(path).map_err(|_| Issue::Storage)?;
    let data = file.strip_prefix(PREFIX).ok_or(Issue::Format)?;
    let split = data.iter().position(|&b| b == b'\n').ok_or(Issue::Format)?;
    let m = Manifest::parse(&data[..split])?;
    let bytes = &data[split + 1..];
    Ok(Some((m, bytes.to_vec())))
}

fn cached(path: &Path) -> Result<Option<(Manifest, Vec<u8>)>, Issue> {
    let entry = cache_envelope(path)?;
    if let Some((manifest, bytes)) = &entry {
        manifest.verify(bytes)?;
    }
    Ok(entry)
}

// Authenticate the bundled sample before considering *any* cache. A file in
// the cache cannot substitute a different password or relax the manual gate.
pub(crate) fn open(path: Option<&Path>, password: &str) -> Result<Release, VaultError> {
    let manifest = Manifest::parse(INDEX).map_err(|_| VaultError::Format)?;
    manifest.verify(BUILTIN).map_err(|_| VaultError::Format)?;
    let library = super::unlock_for_display(BUILTIN, password)?;
    let mut release = Release {
        manifest,
        library,
        installed: None,
        warning: None,
    };
    let Some(path) = path else {
        release.warning = Some(Issue::Storage);
        return Ok(release);
    };
    release.warning = (|| -> Result<(), Issue> {
        if let Some((m, data)) = cached(path)? {
            // A newer app can ship ahead of its own cache. Ignore the older
            // copy without installing it or relaxing download rollback checks.
            if m.revision < release.manifest.revision && m.published <= release.manifest.published {
                return Ok(());
            }
            if m.newer(&release.manifest)? {
                release.library = validate(&data, password, &release.library)?;
                release.manifest = m;
                release.installed = date(path);
            }
        }
        Ok(())
    })()
    .err();
    Ok(release)
}

pub(crate) fn refresh(
    path: &Path,
    current: &Manifest,
    password: &str,
) -> Result<Option<Release>, Issue> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .proxy(None)
        .max_redirects(0)
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_global(Some(Duration::from_secs(15)))
        .build()
        .into();
    update(path, current, password, |file, limit| {
        let mut response = agent
            .get(format!("{ORIGIN}{file}"))
            .call()
            .map_err(|_| Issue::Network)?;
        if response.status() != 200 {
            return Err(Issue::Network);
        }
        response
            .body_mut()
            .with_config()
            .limit(limit as u64)
            .read_to_vec()
            .map_err(|_| Issue::Network)
    })
}

fn update(
    path: &Path,
    current: &Manifest,
    password: &str,
    mut get: impl FnMut(&'static str, usize) -> Result<Vec<u8>, Issue>,
) -> Result<Option<Release>, Issue> {
    let next = Manifest::parse(&get(MANIFEST, MAX_INDEX)?)?;
    if !next.newer(current)? {
        match cached(path) {
            // Re-fetch a damaged payload even if the open window has a valid copy.
            Err(Issue::Integrity) => {}
            Err(e) => return Err(e),
            Ok(Some((disk, _))) => {
                next.newer(&disk)?;
                return Ok(None);
            }
            Ok(None) => return Ok(None),
        }
    }
    let bytes = get(PAYLOAD, next.bytes)?;
    next.verify(&bytes)?;
    let base = super::unlock_for_display(BUILTIN, password).map_err(|_| Issue::Integrity)?;
    let library = validate(&bytes, password, &base)?;
    let mut bundle = PREFIX.to_vec();
    serde_json::to_writer(&mut bundle, &next).map_err(|_| Issue::Format)?;
    bundle.push(b'\n');
    bundle.extend_from_slice(&bytes);
    // Serialize only the commit. Never hold the lock during network or KDF work.
    vault::create_private_parent(path).map_err(|_| Issue::Storage)?;
    let lock = path.with_extension("lock");
    if let Err(e) = vault::write_private(&lock, b"", false)
        && e != VaultError::AlreadyExists
    {
        return Err(Issue::Storage);
    }
    let meta = fs::symlink_metadata(&lock).map_err(|_| Issue::Storage)?;
    if !meta.is_file() || vault::is_link(&meta) || meta.len() != 0 {
        return Err(Issue::Storage);
    }
    let guard = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(lock)
        .map_err(|_| Issue::Storage)?;
    guard.try_lock().map_err(|_| Issue::Busy)?;
    // Reject foreign files and compare against the on-disk revision even
    // when its payload was damaged. Only the fully verified download may heal it.
    let write = match cache_envelope(path)? {
        Some((disk, prior)) => next.newer(&disk)? || prior != bytes,
        None => true,
    };
    if write {
        vault::write_private(path, &bundle, true).map_err(|_| Issue::Storage)?;
    }
    Ok(Some(Release {
        manifest: next,
        library,
        installed: date(path),
        warning: None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::tests::{TestDirectory, documented_sample_password};

    fn password() -> &'static str {
        documented_sample_password(include_str!("../../../../../docs/TEMPLATES.md"))
    }

    fn publish(
        path: &Path,
        old: &Manifest,
        rev: u32,
        bytes: &[u8],
    ) -> Result<Option<Release>, Issue> {
        let mut m = old.clone();
        m.revision = rev;
        m.bytes = bytes.len();
        m.sha256 = sha(bytes);
        update(path, old, password(), |name, _| match name {
            MANIFEST => Ok(serde_json::to_vec(&m).unwrap()),
            PAYLOAD => Ok(bytes.to_vec()),
            _ => unreachable!(),
        })
    }

    #[test]
    fn newer_builtin_supersedes_an_older_cache_but_rejects_an_old_download() {
        let d = TestDirectory::new();
        let file = d.0.join("cached.hubt");
        let m = Manifest::parse(INDEX).unwrap();
        let mut old = m.clone();
        old.revision -= 1;
        let mut data = PREFIX.to_vec();
        serde_json::to_writer(&mut data, &old).unwrap();
        data.push(b'\n');
        data.extend_from_slice(BUILTIN);
        fs::write(&file, &data).unwrap();
        let opened = open(Some(&file), password()).unwrap();
        assert!(opened.manifest == m && opened.warning.is_none() && opened.installed.is_none());
        assert!(matches!(
            publish(&file, &m, old.revision, BUILTIN),
            Err(Issue::Rollback)
        ));
        assert!(fs::read(file).unwrap() == data);
    }

    #[test]
    fn public_cache_requires_unlock_and_cannot_overwrite_another_library() {
        let d = TestDirectory::new();
        let file = d.0.join("official/catalog.hubt");
        let private = d.0.join("templates.vault");
        vault::write_private(&private, b"unrelated private fixture", false).unwrap();
        let mut sample = vault::unlock(BUILTIN, password()).unwrap();
        let m = Manifest::parse(INDEX).unwrap();
        let before = open(Some(&file), password()).unwrap();
        assert!(before.manifest == m && before.warning.is_none());
        let surge = sample
            .library_mut()
            .templates
            .iter_mut()
            .find(|t| t.client == Client::Surge)
            .unwrap();
        super::super::apply_public_network_defaults(&mut surge.content).unwrap();
        let next = sample.seal().unwrap();
        let v = m.revision + 1;
        let published = publish(&file, &m, v, &next).unwrap().unwrap();
        assert!(published.installed.is_some());
        assert!(open(Some(&file), "synthetic bad password").is_err());
        let after = open(Some(&file), password()).unwrap();
        assert!(after.manifest == published.manifest && after.warning.is_none());
        let original = fs::read(&file).unwrap();
        assert!(
            !original
                .windows(password().len())
                .any(|s| s == password().as_bytes())
        );
        assert!(matches!(
            update(&file, &after.manifest, password(), |_, _| Err(
                Issue::Network
            )),
            Err(Issue::Network)
        ));
        let mut count = 0;
        assert!(
            update(&file, &after.manifest, password(), |name, _| {
                count += 1;
                assert_eq!(name, MANIFEST);
                Ok(serde_json::to_vec(&after.manifest).unwrap())
            })
            .unwrap()
            .is_none()
        );
        assert_eq!(count, 1);
        assert!(matches!(
            publish(&file, &after.manifest, v - 1, &next),
            Err(Issue::Rollback)
        ));
        assert!(matches!(
            publish(&file, &after.manifest, v, BUILTIN),
            Err(Issue::Rollback)
        ));
        let mut damaged = next.clone();
        damaged[40] ^= 1;
        assert!(matches!(
            publish(&file, &after.manifest, v + 1, &damaged),
            Err(Issue::Integrity)
        ));
        assert!(matches!(
            update(&file, &m, password(), |name, _| if name == MANIFEST {
                Ok(serde_json::to_vec(&after.manifest).unwrap())
            } else {
                Ok(damaged.clone())
            }),
            Err(Issue::Integrity)
        ));
        let surge = sample
            .library_mut()
            .templates
            .iter_mut()
            .find(|t| t.client == Client::Surge)
            .unwrap();
        surge.content.push_str(
            "\n[Script]\nunsafe = type=cron,script-path=https://fixture.invalid/example.js\n",
        );
        assert!(matches!(
            publish(&file, &m, v + 2, &sample.seal().unwrap()),
            Err(Issue::Incompatible)
        ));
        assert!(matches!(
            publish(&file, &m, v, BUILTIN),
            Err(Issue::Rollback)
        ));
        assert!(fs::read(&file).unwrap() == original);
        // A torn payload must not permanently prevent an authenticated retry.
        let mut torn = original.clone();
        *torn.last_mut().unwrap() ^= 1;
        fs::write(&file, &torn).unwrap();
        let fallback = open(Some(&file), password()).unwrap();
        assert!(fallback.manifest == m && fallback.warning == Some(Issue::Integrity));
        // A stale reader may not replace a newer cached revision, even with damaged data.
        let conflict = publish(&file, &m, v, BUILTIN);
        assert!(fs::read(&file).unwrap() == torn);
        let repaired = publish(&file, &fallback.manifest, v, &next).unwrap();
        assert!(matches!(conflict, Err(Issue::Rollback)));
        assert!(repaired.is_some() && fs::read(&file).unwrap() == original);
        // A running window already using this revision must not report a damaged file as current.
        fs::write(&file, &torn).unwrap();
        assert!(publish(&file, &after.manifest, v, &next).unwrap().is_some());
        assert!(fs::read(&file).unwrap() == original);
        let held = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(file.with_extension("lock"))
            .unwrap();
        held.try_lock().unwrap();
        assert!(matches!(publish(&file, &m, v + 1, &next), Err(Issue::Busy)));
        assert!(fs::read(&file).unwrap() == original);
        fs::write(&file, b"corrupt cache").unwrap();
        let fallback = open(Some(&file), password()).unwrap();
        assert!(fallback.manifest == m && fallback.warning == Some(Issue::Format));
        assert!(matches!(
            publish(&private, &m, v + 1, &next),
            Err(Issue::Format)
        ));
        assert!(fs::read(&private).unwrap() == b"unrelated private fixture");
    }

    #[test]
    fn release_format_is_closed_and_never_selects_a_remote_location() {
        let json: serde_json::Value = serde_json::from_slice(INDEX).unwrap();
        for (key, value) in [
            ("url", serde_json::json!("https://elsewhere.invalid")),
            ("schema", serde_json::json!(2)),
            ("revision", serde_json::json!(0)),
            ("published", serde_json::json!("2026-02-31")),
            ("sha256", serde_json::json!("a".repeat(65))),
            ("bytes", serde_json::json!(MAX_BUNDLE + 1)),
        ] {
            let mut bad = json.clone();
            bad[key] = value;
            assert!(Manifest::parse(&serde_json::to_vec(&bad).unwrap()).is_err());
        }
        assert!(Manifest::parse(&vec![0; MAX_INDEX + 1]).is_err());
    }
}
