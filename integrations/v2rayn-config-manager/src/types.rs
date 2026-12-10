use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// 配置文件主结构
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// 订阅源列表
    pub subscriptions: Vec<Subscription>,
    /// 更新间隔（小时）
    pub update_interval_hours: u64,
    /// Sing-box 核心更新配置
    pub singbox_core_update: SingboxCoreUpdate,
    /// Mihomo 核心更新配置（可选）
    #[serde(default)]
    pub mihomo_core_update: Option<MihomoCoreUpdate>,
}

/// 单个订阅源
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Subscription {
    /// 订阅名称
    pub name: String,
    /// 订阅 URL
    pub url: String,
    /// 保存路径
    pub save_path: PathBuf,
}

/// Sing-box 核心更新配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SingboxCoreUpdate {
    /// 是否启用自动更新
    pub enabled: bool,
    /// 是否检查预发布版本
    pub check_prerelease: bool,
    /// 安装路径列表
    #[serde(alias = "install_path", deserialize_with = "install_paths")]
    pub install_paths: Vec<PathBuf>,
    #[serde(default)]
    pub v2rayn_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_version: Option<String>,
}

fn install_paths<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Vec<PathBuf>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Paths {
        Single(PathBuf),
        Multiple(Vec<PathBuf>),
    }
    Ok(match Paths::deserialize(input)? {
        Paths::Single(path) => vec![path],
        Paths::Multiple(paths) => paths,
    })
}

/// Mihomo 核心更新配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MihomoCoreUpdate {
    /// 是否启用自动更新
    pub enabled: bool,
    /// 是否检查预发布版本
    pub check_prerelease: bool,
    /// 安装路径列表（支持多个路径同时更新）
    pub install_paths: Vec<PathBuf>,
}

// GitHub API types removed - using direct download instead

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn existing_examples_keep_their_install_location() {
        for source in [include_str!("../config.example.json"), include_str!("../config.template.json")] {
            let config: Config = serde_json::from_str(source).unwrap();
            assert_eq!(config.singbox_core_update.install_paths.len(), 1);
            assert!(config.singbox_core_update.target_version.is_none());
        }
    }

    #[test]
    fn explicit_update_policy_survives_a_round_trip() {
        let settings = r#"{"enabled":true,"check_prerelease":true,"install_paths":["bin/a","bin/b"],"target_version":"v1.2.3","v2rayn_only":true}"#;
        let policy: SingboxCoreUpdate = serde_json::from_str(settings).unwrap();
        let saved = serde_json::to_value(policy).unwrap();
        assert_eq!(saved, serde_json::from_str::<serde_json::Value>(settings).unwrap());
    }
}

impl Config {
    /// 创建默认配置
    pub fn default() -> Self {
        let singbox_install_paths = if cfg!(windows) {
            vec![PathBuf::from("C:\\Program Files\\sing-box\\sing-box.exe")]
        } else {
            vec![PathBuf::from("/usr/local/bin/sing-box")]
        };

        let mihomo_install_paths = if cfg!(windows) {
            vec![PathBuf::from("C:\\Program Files\\mihomo\\mihomo.exe")]
        } else {
            vec![
                PathBuf::from("/usr/local/bin/mihomo"),
                // 可以添加更多路径
            ]
        };

        Self {
            subscriptions: vec![Subscription {
                name: "默认订阅".to_string(),
                url: "https://example.com/your-singbox-config.json".to_string(),
                save_path: PathBuf::from("./singbox_config.json"),
            }],
            update_interval_hours: 24,
            singbox_core_update: SingboxCoreUpdate {
                enabled: true,
                check_prerelease: false,
                install_paths: singbox_install_paths,
                v2rayn_only: false,
                target_version: None,
            },
            mihomo_core_update: Some(MihomoCoreUpdate {
                enabled: false, // 默认禁用，用户需要手动启用
                check_prerelease: false,
                install_paths: mihomo_install_paths,
            }),
        }
    }
}
