use anyhow::{Context, Result};
use flate2::read::GzDecoder;
use std::path::{Path, PathBuf};
use tar::Archive;
use tokio::fs;

use crate::types::{Config, MihomoCoreUpdate};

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
            
            // Simple string parsing for Atom feed to find the first <title> inside <entry>
            if let Some(entry_start) = content.find("<entry>") {
                let entry_content = &content[entry_start..];
                if let Some(title_start) = entry_content.find("<title>") {
                    if let Some(title_end) = entry_content[title_start..].find("</title>") {
                        let tag = &entry_content[title_start + 7..title_start + title_end];
                        let tag = if tag.starts_with('v') { tag.to_string() } else { format!("v{}", tag) };
                        println!("✅ Found latest tag from RSS: {}", tag);
                        return Ok(tag);
                    }
                }
            }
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
                println!("✅ Found latest stable version: {}", version);
                return Ok(version.to_string());
            }
        }

        anyhow::bail!("Failed to extract version")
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

    pub async fn download_and_extract(&self, check_prerelease: bool) -> Result<PathBuf> {
        let version = self.get_latest_version(check_prerelease).await?;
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

    pub async fn install_file(&self, source: &Path, dest: &Path) -> Result<()> {
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).await?;
        }
        fs::copy(source, dest).await?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dest, std::fs::Permissions::from_mode(0o755)).await?;
        }
        println!("✅ Installed to {}", dest.display());
        Ok(())
    }

    pub async fn run_all(&self, config: &Config) -> Result<()> {
        if !config.singbox_core_update.enabled { return Ok(()); }
        let temp_binary = self.download_and_extract(config.singbox_core_update.check_prerelease).await?;
        for path in &config.singbox_core_update.install_paths {
            self.install_file(&temp_binary, path).await?;
        }
        let _ = fs::remove_dir_all(temp_binary.parent().unwrap()).await;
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

    pub async fn download_and_extract(&self, check_prerelease: bool) -> Result<PathBuf> {
        let url = self.get_download_url(check_prerelease).await?;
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
        let temp = self.download_and_extract(config.check_prerelease).await?;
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