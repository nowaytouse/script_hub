use anyhow::{Context, Result};
use flate2::read::GzDecoder;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use tar::Archive;
use tokio::fs;
use walkdir::WalkDir;

use crate::types::{Config, MihomoCoreUpdate, SingboxCoreUpdate};

/// Core Updater (Pure CLI Mode) - Direct Download via RSS/HTML, No API
pub struct CoreUpdater;

impl CoreUpdater {
    pub fn new() -> Self {
        Self
    }

    /// Get latest version tag by parsing RSS feed (bypass API limits)
    async fn get_latest_version(&self, check_prerelease: bool) -> Result<String> {
        let client = reqwest::Client::builder()
            .user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36")
            .build()?;

        if check_prerelease {
            println!("🔍 Fetching latest prerelease from RSS feed...");
            let response = client
                .get("https://github.com/SagerNet/sing-box/releases.atom")
                .send()
                .await
                .context("Failed to get RSS feed")?;

            let content = response.text().await?;

            let parsed_tags = self.parse_atom_release_tags(&content);
            if let Some(tag) = parsed_tags.iter().find(|tag| self.is_prerelease_tag(tag)) {
                println!("✅ Found latest prerelease tag from RSS: {}", tag);
                return Ok(tag.clone());
            }
            if let Some(tag) = parsed_tags.first() {
                println!("✅ Found latest RSS tag (no prerelease found): {}", tag);
                return Ok(tag.clone());
            }
            println!("⚠ RSS prerelease parse failed, fallback to stable latest redirect");
        }

        // Stable version via redirect (still works without API)
        let client_no_redir = reqwest::Client::builder()
            .user_agent("Mozilla/5.0")
            .redirect(reqwest::redirect::Policy::none())
            .build()?;

        let response = client_no_redir
            .get("https://github.com/SagerNet/sing-box/releases/latest")
            .send()
            .await?;

        if let Some(location) = response.headers().get("location") {
            let location_str = location.to_str()?;
            if let Some(version) = location_str.split('/').last() {
                let version = self.normalize_version_tag(version);
                println!("✅ Found latest stable version: {}", version);
                return Ok(version);
            }
        }

        anyhow::bail!("Failed to extract version")
    }

    fn normalize_version_tag(&self, value: &str) -> String {
        if let Some(version_like) = self.extract_version_like(value) {
            let cleaned = version_like.trim();
            if cleaned.starts_with('v') {
                return cleaned.to_string();
            }
            return format!("v{cleaned}");
        }

        let cleaned = value.trim().trim_matches('"').trim_matches('\'');
        if cleaned.starts_with('v') {
            cleaned.to_string()
        } else {
            format!("v{cleaned}")
        }
    }

    fn extract_version_like(&self, value: &str) -> Option<String> {
        let bytes = value.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            let current = bytes[i] as char;
            if current == 'v' {
                if i + 1 < bytes.len() && (bytes[i + 1] as char).is_ascii_digit() {
                    let mut end = i + 2;
                    while end < bytes.len() {
                        let c = bytes[end] as char;
                        if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+' | '_') {
                            end += 1;
                        } else {
                            break;
                        }
                    }
                    return Some(value[i..end].to_string());
                }
            } else if current.is_ascii_digit() {
                let mut end = i + 1;
                while end < bytes.len() {
                    let c = bytes[end] as char;
                    if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+' | '_') {
                        end += 1;
                    } else {
                        break;
                    }
                }
                return Some(value[i..end].to_string());
            }
            i += 1;
        }
        None
    }

    fn is_prerelease_tag(&self, tag: &str) -> bool {
        let stripped = tag.trim().trim_start_matches('v');
        stripped.contains('-')
    }

    fn parse_atom_release_tags(&self, xml: &str) -> Vec<String> {
        let mut result = Vec::new();
        let mut seen = HashSet::new();

        for entry in xml.split("<entry>").skip(1) {
            if let Some(link_idx) = entry.find("/releases/tag/") {
                let start = link_idx + "/releases/tag/".len();
                let remaining = &entry[start..];
                let end = remaining
                    .find(|c: char| c == '"' || c == '<' || c.is_whitespace())
                    .unwrap_or(remaining.len());
                let candidate = &remaining[..end];
                if !candidate.is_empty() {
                    let tag = self.normalize_version_tag(candidate);
                    if seen.insert(tag.clone()) {
                        result.push(tag);
                    }
                    continue;
                }
            }

            if let Some(title_start) = entry.find("<title>") {
                if let Some(title_end_rel) = entry[title_start + 7..].find("</title>") {
                    let title = &entry[title_start + 7..title_start + 7 + title_end_rel];
                    let tag = self.normalize_version_tag(title);
                    if seen.insert(tag.clone()) {
                        result.push(tag);
                    }
                }
            }
        }

        result
    }

    fn default_v2rayn_root_dir(&self) -> Option<PathBuf> {
        if cfg!(target_os = "macos") {
            std::env::var_os("HOME").map(|home| {
                PathBuf::from(home)
                    .join("Library")
                    .join("Application Support")
                    .join("v2rayN")
            })
        } else if cfg!(windows) {
            std::env::var_os("APPDATA").map(|app_data| {
                PathBuf::from(app_data)
                    .join("v2rayN")
            })
        } else {
            None
        }
    }

    fn default_v2rayn_singbox_candidates(&self) -> Vec<PathBuf> {
        if let Some(root) = self.default_v2rayn_root_dir() {
            if cfg!(windows) {
                vec![root.join("bin").join("sing-box.exe")]
            } else {
                vec![
                    root.join("bin").join("sing_box").join("sing-box"),
                    root.join("bin").join("sing-box"),
                ]
            }
        } else {
            Vec::new()
        }
    }

    fn expand_home_path(&self, path: &Path) -> PathBuf {
        let raw = path.to_string_lossy();
        if raw == "~" {
            if let Some(home) = std::env::var_os("HOME") {
                return PathBuf::from(home);
            }
        } else if let Some(stripped) = raw.strip_prefix("~/") {
            if let Some(home) = std::env::var_os("HOME") {
                return PathBuf::from(home).join(stripped);
            }
        }
        path.to_path_buf()
    }

    fn is_singbox_binary_path(&self, path: &Path) -> bool {
        path.file_name()
            .and_then(|name| name.to_str())
            .map(|name| {
                if cfg!(windows) {
                    name.eq_ignore_ascii_case("sing-box.exe")
                } else {
                    name == "sing-box"
                }
            })
            .unwrap_or(false)
    }

    fn discover_singbox_binaries_under(&self, root: &Path) -> Vec<PathBuf> {
        if !root.exists() {
            return Vec::new();
        }

        WalkDir::new(root)
            .max_depth(6)
            .follow_links(false)
            .into_iter()
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_type().is_file())
            .map(|entry| entry.path().to_path_buf())
            .filter(|path| self.is_singbox_binary_path(path))
            .collect()
    }

    fn collect_targets_from_config_path(
        &self,
        path: &Path,
        v2rayn_root: Option<&PathBuf>,
        v2rayn_only: bool,
    ) -> Vec<PathBuf> {
        let expanded = self.expand_home_path(path);

        if v2rayn_only {
            if let Some(root) = v2rayn_root {
                if !expanded.starts_with(root) {
                    println!(
                        "⚠ Skipping non-v2rayN path (v2rayn_only=true): {}",
                        expanded.display()
                    );
                    return Vec::new();
                }
            } else {
                println!(
                    "⚠ Current platform has no default v2rayN root, skipping path: {}",
                    expanded.display()
                );
                return Vec::new();
            }
        }

        if expanded.is_dir() {
            let discovered = self.discover_singbox_binaries_under(&expanded);
            if discovered.is_empty() {
                println!(
                    "⚠ No sing-box binary found under directory: {}",
                    expanded.display()
                );
            }
            return discovered;
        }

        if self.is_singbox_binary_path(&expanded) {
            return vec![expanded];
        }

        println!(
            "⚠ Skipping invalid sing-box target path: {}",
            expanded.display()
        );
        Vec::new()
    }

    fn resolve_singbox_install_paths(&self, config: &SingboxCoreUpdate) -> Vec<PathBuf> {
        let mut unique = HashSet::new();
        let mut result = Vec::new();
        let v2rayn_root = self.default_v2rayn_root_dir();

        if config.v2rayn_only {
            for path in &config.install_paths {
                for target in self.collect_targets_from_config_path(path, v2rayn_root.as_ref(), true) {
                    if unique.insert(target.clone()) {
                        result.push(target);
                    }
                }
            }

            // Only auto-discover under v2rayN root when install_paths didn't already cover it.
            // This avoids redundant scanning when install_paths includes the v2rayN root directory.
            if result.is_empty() {
                if let Some(root) = &v2rayn_root {
                    println!("🔍 Auto-discovering sing-box binaries under v2rayN: {}", root.display());
                    let auto_discovered = self.discover_singbox_binaries_under(root);
                    for target in auto_discovered {
                        if unique.insert(target.clone()) {
                            result.push(target);
                        }
                    }
                }
            }

            if result.is_empty() {
                for default_path in self.default_v2rayn_singbox_candidates() {
                    println!(
                        "ℹ No existing sing-box found, using fallback v2rayN target: {}",
                        default_path.display()
                    );
                    if unique.insert(default_path.clone()) {
                        result.push(default_path);
                    }
                }
            }

            if !result.is_empty() {
                println!("🎯 Will update {} sing-box location(s) inside v2rayN:", result.len());
                for p in &result {
                    println!("   → {}", p.display());
                }
            }
        } else {
            for path in &config.install_paths {
                for target in self.collect_targets_from_config_path(path, v2rayn_root.as_ref(), false) {
                    if unique.insert(target.clone()) {
                        result.push(target);
                    }
                }
            }
        }

        result
    }

    fn get_download_url(&self, version: &str) -> String {
        let os = match std::env::consts::OS {
            "macos" => "darwin",
            other => other,
        };
        let arch = match std::env::consts::ARCH {
            "x86_64" => "amd64",
            "aarch64" => "arm64",
            "x86" => "386",
            other => other,
        };

        format!(
            "https://github.com/SagerNet/sing-box/releases/download/{}/sing-box-{}-{}-{}.tar.gz",
            version,
            version.trim_start_matches('v'),
            os,
            arch
        )
    }

    pub async fn download_and_extract(&self, version: &str) -> Result<PathBuf> {
        let download_url = self.get_download_url(&version);
        println!("📥 Downloading sing-box from: {}", download_url);

        let client = reqwest::Client::builder()
            .user_agent("Mozilla/5.0")
            .build()?;

        let response = client.get(&download_url).send().await?;
        if !response.status().is_success() {
            anyhow::bail!("Download failed: {}", response.status());
        }

        let bytes = response.bytes().await?;
        let temp_dir = std::env::temp_dir().join(format!("singbox-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&temp_dir).await?;

        let data = bytes.to_vec();
        let dest_dir = temp_dir.clone();
        let result = tokio::task::spawn_blocking(move || {
            let decoder = GzDecoder::new(&data[..]);
            let mut archive = Archive::new(decoder);
            let exe_name = if cfg!(windows) { "sing-box.exe" } else { "sing-box" };

            for entry in archive.entries()? {
                let mut entry = entry?;
                let path = entry.path()?;
                if path.file_name().and_then(|n| n.to_str()) == Some(exe_name) || path.to_str().unwrap_or("").ends_with(exe_name) {
                    let extract_path = dest_dir.join(exe_name);
                    entry.unpack(&extract_path)?;
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        let perms = std::fs::Permissions::from_mode(0o755);
                        std::fs::set_permissions(&extract_path, perms)?;
                    }
                    return Ok(extract_path);
                }
            }
            anyhow::bail!("Executable not found")
        }).await??;

        Ok(result)
    }

    fn build_backup_path(&self, dest: &Path) -> Result<PathBuf> {
        let parent = dest.parent().context("Invalid destination path")?;
        let file_name = dest
            .file_name()
            .and_then(|n| n.to_str())
            .context("Invalid destination filename")?;
        let stamp = chrono::Local::now().format("%Y%m%d%H%M%S");
        Ok(parent.join(format!("{file_name}.{stamp}.bak")))
    }

    pub async fn install_file(&self, source: &Path, dest: &Path) -> Result<()> {
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).await?;
        }

        if dest.exists() {
            let backup = self.build_backup_path(dest)?;
            fs::copy(dest, &backup).await?;
            println!("🗂️ Backed up old binary to {}", backup.display());
        }

        let staging_name = format!(
            "{}.new-{}",
            dest.file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("sing-box"),
            uuid::Uuid::new_v4()
        );
        let staging_path = dest
            .parent()
            .context("Invalid destination path")?
            .join(staging_name);
        fs::copy(source, &staging_path).await?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&staging_path, std::fs::Permissions::from_mode(0o755)).await?;
        }
        fs::rename(&staging_path, dest).await?;
        println!("✅ Installed to {}", dest.display());
        Ok(())
    }

    pub async fn run_all(&self, config: &Config) -> Result<()> {
        if !config.singbox_core_update.enabled { return Ok(()); }
        let version = if let Some(version) = &config.singbox_core_update.target_version {
            self.normalize_version_tag(version)
        } else {
            self.get_latest_version(config.singbox_core_update.check_prerelease)
                .await?
        };
        println!("🎯 Selected sing-box version: {}", version);

        let install_paths = self.resolve_singbox_install_paths(&config.singbox_core_update);
        if install_paths.is_empty() {
            anyhow::bail!("No sing-box install path available");
        }

        let temp_binary = self.download_and_extract(&version).await?;
        for path in &install_paths {
            self.install_file(&temp_binary, path).await?;
        }
        if let Some(parent) = temp_binary.parent() {
            let _ = fs::remove_dir_all(parent).await;
        }
        Ok(())
    }
}

pub struct MihomoUpdater;

impl MihomoUpdater {
    pub fn new() -> Self { Self }

    async fn get_download_url(&self, check_prerelease: bool) -> Result<String> {
        let client = reqwest::Client::builder()
            .user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36")
            .build()?;

        let os = if cfg!(target_os = "macos") { "darwin" } else { "linux" };
        let arch = if cfg!(target_arch = "aarch64") { "arm64" } else { "amd64" };

        if check_prerelease {
            println!("🔍 Parsing GitHub HTML to find latest mihomo alpha...");
            let response = client
                .get("https://github.com/MetaCubeX/mihomo/releases/expanded_assets/Prerelease-Alpha")
                .send()
                .await
                .context("Failed to get mihomo alpha page")?;
            
            let html = response.text().await?;
            let pattern = format!("mihomo-{}-{}-alpha-", os, arch);
            
            // Search for the asset link in HTML
            if let Some(idx) = html.find(&pattern) {
                let start = html[..idx].rfind("href=\"").context("Found pattern but no href")? + 6;
                let end = html[idx..].find('\"').context("No end quote")? + idx;
                let asset_path = &html[start..end];
                let url = if asset_path.starts_with("http") { asset_path.to_string() } else { format!("https://github.com{}", asset_path) };
                println!("✅ Found latest mihomo alpha URL: {}", url);
                return Ok(url);
            }
            anyhow::bail!("Could not find mihomo alpha asset for {}-{}", os, arch);
        }

        // Stable logic
        let client_no_redir = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build()?;
        let resp = client_no_redir.get("https://github.com/MetaCubeX/mihomo/releases/latest").send().await?;
        let tag = if let Some(loc) = resp.headers().get("location") {
            loc.to_str()?.split('/').last().unwrap_or("latest").to_string()
        } else { "latest".to_string() };

        Ok(format!("https://github.com/MetaCubeX/mihomo/releases/download/{}/mihomo-{}-{}-{}.gz", tag, os, arch, tag))
    }

    pub async fn download_and_extract(&self) -> Result<PathBuf> {
        let url = self.get_download_url(true).await?;
        println!("📥 Downloading mihomo from: {}", url);
        let resp = reqwest::get(&url).await?;
        if !resp.status().is_success() { anyhow::bail!("Download failed: {}", resp.status()); }
        
        let bytes = resp.bytes().await?;
        let temp_dir = std::env::temp_dir().join(format!("mihomo-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&temp_dir).await?;

        let data = bytes.to_vec();
        let dest_dir = temp_dir.clone();
        let result = tokio::task::spawn_blocking(move || -> Result<PathBuf> {
            let mut decoder = GzDecoder::new(&data[..]);
            let mut buffer = Vec::new();
            use std::io::Read;
            decoder.read_to_end(&mut buffer)?;
            let exe_name = if cfg!(windows) { "mihomo.exe" } else { "mihomo" };
            let path = dest_dir.join(exe_name);
            std::fs::write(&path, buffer)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
            }
            Ok(path)
        }).await??;

        Ok(result)
    }

    pub async fn run_all(&self, config: &MihomoCoreUpdate) -> Result<()> {
        if !config.enabled { return Ok(()); }
        let temp = self.download_and_extract().await?;
        for path in &config.install_paths {
            if let Some(parent) = path.parent() { fs::create_dir_all(parent).await?; }
            if path.exists() {
                let _ = fs::rename(path, path.with_extension("bak")).await;
            }
            fs::copy(&temp, path).await?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).await;
            }
            println!("✅ Installed mihomo to {}", path.display());
        }
        let _ = fs::remove_dir_all(temp.parent().unwrap()).await;
        Ok(())
    }
}
