//! Public data only. The source is the fixed project path over authenticated
//! HTTPS, not a URL from the manifest. SHA-256 binds the two responses; it
//! is not a publisher signature. No account, token, app settings or draft
//! fields are sent. An update must also pass the normal manual unlock gate.
use crate::vault::{self, Client, Template, UnlockedVault, VaultError};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const ORIGIN: &str =
    "https://raw.githubusercontent.com/nowaytouse/script_hub/master/crates/processor/assets/";
const MANIFEST: &str = "templates.release.json";
const PAYLOAD: &str = "templates.vault";
const CODE: &str = "templates.code.json";
const BUILTIN_CODE: &[u8] = include_bytes!("../../../assets/templates.code.json");
const BUILTIN: &[u8] = include_bytes!("../../../assets/templates.vault");
const INDEX: &[u8] = include_bytes!("../../../assets/templates.release.json");
// A rotated public code can unlock only content pinned by this app build.
const CONTENT_PIN: &str = include_str!("../../../assets/templates.public-content.sha256");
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

fn validate_rotated(data: &[u8], password: &str) -> Result<UnlockedVault, VaultError> {
    let mut incoming = vault::unlock(data, password)?;
    let encoded = zeroize::Zeroizing::new(
        serde_json::to_vec(incoming.library()).map_err(|_| VaultError::Format)?,
    );
    if sha(&encoded) != CONTENT_PIN.trim() {
        return Err(VaultError::Format);
    }
    super::prepare_public(&mut incoming)?;
    Ok(incoming)
}

fn validate_download(data: &[u8], password: &str) -> Result<UnlockedVault, VaultError> {
    match super::unlock_for_display(BUILTIN, password) {
        Ok(base) => validate(data, password, &base).map_err(|issue| match issue {
            Issue::Integrity => VaultError::Authentication,
            _ => VaultError::Format,
        }),
        Err(VaultError::Authentication | VaultError::Password) => validate_rotated(data, password),
        Err(e) => Err(e),
    }
}

pub(crate) struct Candidate {
    pub manifest: Manifest,
    bytes: Vec<u8>,
}

fn get_public(file: &'static str, limit: usize) -> Result<Vec<u8>, Issue> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .proxy(None)
        .max_redirects(0)
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_global(Some(Duration::from_secs(15)))
        .build()
        .into();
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
}

// Fetch only fixed public HTTPS artifacts, never a supplied password or user profile.
// Nothing is installed until manual decryption and the existing or pinned-content guard.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PublicCode {
    schema: u8,
    revision: u32,
    published: String,
    sha256: String,
    code: String,
}

impl PublicCode {
    fn parse(bytes: &[u8], manifest: &Manifest) -> Result<Self, Issue> {
        if bytes.len() > MAX_INDEX {
            return Err(Issue::Format);
        }
        let code: Self = serde_json::from_slice(bytes).map_err(|_| Issue::Format)?;
        if code.schema != 1
            || code.code.len() != 64
            || !code
                .code
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err(Issue::Format);
        }
        if code.revision != manifest.revision
            || code.published != manifest.published
            || code.sha256 != manifest.sha256
        {
            return Err(Issue::Integrity);
        }
        Ok(code)
    }
}

pub(crate) fn local_code(
    path: Option<&Path>,
    candidate: Option<&Candidate>,
) -> Result<(PathBuf, Manifest), Issue> {
    save_code(path, candidate, get_public)
}

fn save_code(
    path: Option<&Path>,
    candidate: Option<&Candidate>,
    mut get: impl FnMut(&'static str, usize) -> Result<Vec<u8>, Issue>,
) -> Result<(PathBuf, Manifest), Issue> {
    let path = path.ok_or(Issue::Storage)?;
    let builtin = Manifest::parse(INDEX)?;
    builtin.verify(BUILTIN)?;
    let manifest = if let Some(candidate) = candidate {
        candidate.manifest.verify(&candidate.bytes)?;
        candidate.manifest.clone()
    } else if let Some((disk, _)) = cached(path)?
        && disk.newer(&builtin).unwrap_or(false)
    {
        disk
    } else {
        builtin.clone()
    };
    // Each file identifies exactly one release. Never overwrite any existing local
    // file, or substitute the bundled code for a newer encrypted package.
    let destination = path.with_file_name(format!(
        "CODE-v{}-{}.json",
        manifest.revision, manifest.sha256
    ));
    match fs::symlink_metadata(&destination) {
        Ok(_) => {
            let bytes =
                vault::io::read_limited(&destination, MAX_INDEX).map_err(|_| Issue::Storage)?;
            PublicCode::parse(&bytes, &manifest)?;
            return Ok((destination, manifest));
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err(Issue::Storage),
    }
    let data = if manifest == builtin {
        BUILTIN_CODE.to_vec()
    } else {
        get(CODE, MAX_INDEX)?
    };
    PublicCode::parse(&data, &manifest)?;
    vault::create_private_parent(&destination).map_err(|_| Issue::Storage)?;
    match vault::write_private(&destination, &data, false) {
        Ok(()) => {}
        Err(VaultError::AlreadyExists) => {
            let prior =
                vault::io::read_limited(&destination, MAX_INDEX).map_err(|_| Issue::Storage)?;
            if prior != data {
                return Err(Issue::Integrity);
            }
        }
        Err(_) => return Err(Issue::Storage),
    }
    Ok((destination, manifest))
}

pub(crate) fn fetch_locked(path: Option<&Path>) -> Result<Option<Candidate>, Issue> {
    fetch_candidate(path, get_public)
}

fn fetch_candidate(
    path: Option<&Path>,
    mut get: impl FnMut(&'static str, usize) -> Result<Vec<u8>, Issue>,
) -> Result<Option<Candidate>, Issue> {
    let builtin = Manifest::parse(INDEX)?;
    let manifest = Manifest::parse(&get(MANIFEST, MAX_INDEX)?)?;
    if !manifest.newer(&builtin)? {
        return Ok(None);
    }
    if let Some(path) = path
        && let Ok(Some((disk, _))) = cache_envelope(path)
    {
        manifest.newer(&disk)?;
    }
    let bytes = get(PAYLOAD, manifest.bytes)?;
    manifest.verify(&bytes)?;
    Ok(Some(Candidate { manifest, bytes }))
}

pub(crate) fn open_downloaded(
    path: Option<&Path>,
    candidate: &Candidate,
    password: &str,
) -> Result<Release, VaultError> {
    let builtin = Manifest::parse(INDEX).map_err(|_| VaultError::Format)?;
    if !candidate
        .manifest
        .newer(&builtin)
        .map_err(|_| VaultError::Format)?
    {
        return Err(VaultError::Format);
    }
    candidate
        .manifest
        .verify(&candidate.bytes)
        .map_err(|_| VaultError::Format)?;
    let library = validate_download(&candidate.bytes, password)?;
    let manifest = candidate.manifest.clone();
    // A new download can be used in memory even when its cache is unavailable.
    // Rollback conflicts, malformed/foreign cache files remain fail closed.
    let (installed, warning) = if let Some(path) = path {
        match save_verified(path, &manifest, &candidate.bytes) {
            Ok(at) => (at, None),
            Err(Issue::Storage | Issue::Busy) => (None, Some(Issue::Storage)),
            Err(_) => return Err(VaultError::Format),
        }
    } else {
        (None, Some(Issue::Storage))
    };
    Ok(Release {
        manifest,
        library,
        installed,
        warning,
    })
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

// A cached rekey may use a new public code only when its decrypted source
// equals the content pinned in this app. Neither path skips manual unlock.
pub(crate) fn open(path: Option<&Path>, password: &str) -> Result<Release, VaultError> {
    let manifest = Manifest::parse(INDEX).map_err(|_| VaultError::Format)?;
    manifest.verify(BUILTIN).map_err(|_| VaultError::Format)?;
    let library = match super::unlock_for_display(BUILTIN, password) {
        Ok(library) => library,
        Err(error @ (VaultError::Authentication | VaultError::Password)) => {
            if let Some(path) = path
                && let Ok(Some((m, bytes))) = cached(path)
                && m.newer(&manifest).unwrap_or(false)
                && let Ok(library) = validate_rotated(&bytes, password)
            {
                return Ok(Release {
                    manifest: m,
                    library,
                    installed: date(path),
                    warning: None,
                });
            }
            return Err(error);
        }
        Err(error) => return Err(error),
    };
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
    update(path, current, password, get_public)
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
    let library = validate_download(&bytes, password).map_err(|e| match e {
        VaultError::Authentication | VaultError::Password => Issue::Integrity,
        _ => Issue::Incompatible,
    })?;
    let installed = save_verified(path, &next, &bytes)?;
    Ok(Some(Release {
        manifest: next,
        library,
        installed,
        warning: None,
    }))
}

fn save_verified(path: &Path, next: &Manifest, bytes: &[u8]) -> Result<Option<String>, Issue> {
    let mut bundle = PREFIX.to_vec();
    serde_json::to_writer(&mut bundle, next).map_err(|_| Issue::Format)?;
    bundle.push(b'\n');
    bundle.extend_from_slice(bytes);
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
        Some((disk, prior)) => next.newer(&disk)? || prior.as_slice() != bytes,
        None => true,
    };
    if write {
        vault::write_private(path, &bundle, true).map_err(|_| Issue::Storage)?;
    }
    Ok(date(path))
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
    fn public_rekey_fetches_ciphertext_before_manual_unlock_and_preserves_pin() {
        let directory = TestDirectory::new();
        let path = directory.0.join("rotation.hubt");
        let original = vault::unlock(BUILTIN, password()).unwrap();
        let raw = serde_json::to_vec(original.library()).unwrap();
        assert_eq!(sha(&raw), CONTENT_PIN.trim());
        let new_code = "synthetic monthly public code";
        let library: vault::Library = serde_json::from_slice(&raw).unwrap();
        let next = vault::create(library, new_code).unwrap().seal().unwrap();
        let mut manifest = Manifest::parse(INDEX).unwrap();
        manifest.revision += 1;
        manifest.bytes = next.len();
        manifest.sha256 = sha(&next);
        let candidate = fetch_candidate(Some(&path), |file, _| match file {
            MANIFEST => Ok(serde_json::to_vec(&manifest).unwrap()),
            PAYLOAD => Ok(next.clone()),
            _ => unreachable!(),
        })
        .unwrap()
        .unwrap();
        assert!(!path.exists());
        assert!(open_downloaded(Some(&path), &candidate, password()).is_err());
        assert!(!path.exists());
        assert!(open_downloaded(Some(&path), &candidate, new_code).is_ok());
        assert_eq!(
            open(Some(&path), new_code).unwrap().manifest.revision,
            manifest.revision
        );
        let mut malicious: vault::Library = serde_json::from_slice(&raw).unwrap();
        malicious.templates[0]
            .content
            .push_str("\n# changed payload\n");
        let wrong = vault::create(malicious, new_code).unwrap().seal().unwrap();
        assert!(matches!(
            validate_rotated(&wrong, new_code),
            Err(VaultError::Format)
        ));
        // Old embedded password remains usable offline, never updates a new cache.
        assert!(open(None, password()).is_ok());
    }

    #[test]
    fn local_public_code_matches_selected_release_and_never_unlocks() {
        let d = TestDirectory::new();
        let path = d.0.join("public/verified.hubt");
        let builtin = Manifest::parse(INDEX).unwrap();
        let sidecar = PublicCode::parse(BUILTIN_CODE, &builtin).unwrap();
        assert_eq!(sidecar.code, password());
        assert_eq!(
            sidecar.code,
            documented_sample_password(include_str!("../../../../../docs/TEMPLATES.zh-CN.md"))
        );
        assert!(vault::unlock(BUILTIN, &sidecar.code).is_ok());
        let (local, selected) =
            save_code(Some(&path), None, |_, _| panic!("builtin is offline")).unwrap();
        assert!(selected == builtin);
        assert_eq!(fs::read(&local).unwrap(), BUILTIN_CODE);
        assert!(open(None, "wrong manually entered code").is_err());
        let mut next = builtin.clone();
        next.revision += 1;
        let candidate = Candidate {
            manifest: next.clone(),
            bytes: BUILTIN.to_vec(),
        };
        assert!(matches!(
            save_code(Some(&path), Some(&candidate), |_, _| Ok(
                BUILTIN_CODE.to_vec()
            )),
            Err(Issue::Integrity)
        ));
        let mut code: serde_json::Value = serde_json::from_slice(BUILTIN_CODE).unwrap();
        code["revision"] = next.revision.into();
        for (field, value) in [
            ("sha256", serde_json::json!("0".repeat(64))),
            ("published", serde_json::json!("2020-01-01")),
            ("code", serde_json::json!("short")),
            ("url", serde_json::json!("https://elsewhere.invalid")),
        ] {
            let mut wrong = code.clone();
            wrong[field] = value;
            assert!(
                save_code(Some(&path), Some(&candidate), |_, _| Ok(
                    serde_json::to_vec(&wrong).unwrap()
                ))
                .is_err()
            );
        }
        let remote = serde_json::to_vec(&code).unwrap();
        let (downloaded, selected) = save_code(Some(&path), Some(&candidate), |file, _| {
            assert_eq!(file, CODE);
            Ok(remote.clone())
        })
        .unwrap();
        assert!(selected == next);
        assert_ne!(downloaded, local);
        assert_eq!(fs::read(&downloaded).unwrap(), remote);
        assert_eq!(
            save_code(Some(&path), Some(&candidate), |_, _| Err(Issue::Network))
                .unwrap()
                .0,
            downloaded
        );
        // Simulate the verified encrypted cache from a prior manual unlock.
        save_verified(&path, &next, BUILTIN).unwrap();
        let (offline, selected) = save_code(Some(&path), None, |_, _| Err(Issue::Network)).unwrap();
        assert_eq!(offline, downloaded);
        assert!(selected == next);
        fs::write(&downloaded, b"corrupt").unwrap();
        assert!(save_code(Some(&path), Some(&candidate), |_, _| Err(Issue::Network)).is_err());
        assert_eq!(fs::read(&downloaded).unwrap(), b"corrupt");
        assert_eq!(fs::read(&local).unwrap(), BUILTIN_CODE);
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
