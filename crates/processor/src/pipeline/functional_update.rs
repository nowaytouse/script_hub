//! Rust-owned upstream refresh for functional modules and PROMAX build inputs.
mod core_tools;
mod response_scripts;

pub fn refresh_response_scripts(root: &Path) -> Result<(), String> {
    response_scripts::refresh(root)
}

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::{apple_shadowrocket, apple_surge::harden as harden_apple_content};
use crate::merge_bundles::{MergeBundleRequest, SourceInput, process_merge_bundle};
use crate::pipeline::custom_sources::{self, CustomSource, SourceCategory};
use crate::promax::artifact::{ArtifactKind, GeneratedArtifact, publish_generated_artifacts};
use crate::promax::source::{DownloadBatch, DownloadConfig, Downloader};

#[derive(Clone, Copy)]
struct RemoteSource {
    label: &'static str,
    url: &'static str,
    required: bool,
}

const BILI_ADBLOCK_FILE: &str = "BiliBili.ADBlock.sgmodule";
const BILI_ADBLOCK_SURGE_URL: &str =
    "https://github.com/Biliverse/ADBlock/releases/latest/download/BiliBili.ADBlock.sgmodule";
const BILI_ADBLOCK_SHADOWROCKET: RemoteSource = RemoteSource {
    label: "ADBlock settings (Shadowrocket)",
    url: "https://github.com/Biliverse/ADBlock/releases/latest/download/BiliBili.ADBlock.srmodule",
    required: true,
};

const LOCAL_SOURCES: &[(&str, &str)] = &[
    ("XWebAds.sgmodule", crate::promax::functional::X_WEB_SOURCE),
    (
        "Wool.ADBlock.sgmodule",
        "https://raw.githubusercontent.com/fmz200/wool_scripts/refs/heads/main/Surge/module/blockAds.module",
    ),
    (BILI_ADBLOCK_FILE, BILI_ADBLOCK_SURGE_URL),
    (
        "[Sukka] Enhance Better ADBlock for Surge.sgmodule",
        "https://ruleset.skk.moe/Modules/sukka_enhance_adblock.sgmodule",
    ),
    (
        "sukka_url_redirect.sgmodule",
        "https://ruleset.skk.moe/Modules/sukka_url_redirect.sgmodule",
    ),
    core_tools::HUB,
    core_tools::STORE,
];

const APPLE_OUTPUT: &str = "modules/surge/amplify_nexus/🍎 Apple服务增强合集.sgmodule";
const APPLE_HEADER: &[(&str, &str)] = &[
    ("name", "🍎 Apple服务增强合集"),
    (
        "arguments-desc",
        concat!(
            r"News: CountryCode 默认 AUTO，可填 US、GB、JP。\n",
            r"TV: Locale.Default 默认 AUTO，可填 en-US、ja-JP。\n",
            r"天气：DataSets 用英文逗号分隔，未选项不处理。\n",
            r"天气源默认 WeatherKit，可选 ColorfulClouds 或 QWeather。\n",
            r"WeatherAlerts.Provider 还可选 QWeatherWeb。\n",
            r"空气质量：加 airQuality，按需填彩云或和风 API。\n",
            r"NewsPlusUser、ThirdParty、isWorkaroundSSLPinning 均关闭。\n",
            r"LumenKey 可空；Storage 选 Argument，LogLevel 默认 WARN。",
        ),
    ),
    (
        "desc",
        "整合 WeatherKit · News · TV；默认使用 Apple 原生天气数据，路由由外部规则集与用户策略决定",
    ),
    ("author", "VirgilClyne[https://github.com/VirgilClyne]"),
    ("homepage", "https://NSRingo.github.io"),
    (
        "icon",
        "https://developer.apple.com/assets/elements/icons/sf-symbols/sf-symbols-128x128.png",
    ),
    ("category", "『 🛠️ Amplify Nexus › 增幅枢纽 』"),
];
const APPLE: &[RemoteSource] = &[
    RemoteSource {
        label: "iRingo.WeatherKit",
        url: "https://github.com/NSRingo/WeatherKit/releases/latest/download/iRingo.WeatherKit.sgmodule",
        required: true,
    },
    RemoteSource {
        label: "iRingo.News",
        url: "https://github.com/NSRingo/News/releases/latest/download/iRingo.News.sgmodule",
        required: true,
    },
    RemoteSource {
        label: "iRingo.TVKit",
        url: super::apple_surge::TV_SOURCE,
        required: true,
    },
];

const APPLE_SHADOWROCKET: &[RemoteSource] = &[
    RemoteSource {
        label: "iRingo.TVKit (Shadowrocket)",
        url: apple_shadowrocket::TV_SOURCE,
        required: true,
    },
    RemoteSource {
        label: "iRingo.WeatherKit Rewrite (Shadowrocket)",
        url: apple_shadowrocket::WEATHER_SOURCE,
        required: true,
    },
];

const DUALSUBS: &[RemoteSource] = &[RemoteSource {
    label: "DualSubs.Universal",
    url: "https://github.com/DualSubs/Universal/releases/latest/download/DualSubs.Universal.sgmodule",
    required: true,
}];

const BILIBILI: &[RemoteSource] = &[
    RemoteSource {
        label: "Enhanced",
        url: "https://github.com/Biliverse/Enhanced/releases/latest/download/Biliverse.Enhanced.sgmodule",
        required: true,
    },
    RemoteSource {
        label: "Global",
        url: "https://github.com/Biliverse/Global/releases/latest/download/BiliBili.Global.sgmodule",
        required: true,
    },
    RemoteSource {
        label: "Redirect",
        url: "https://github.com/Biliverse/Redirect/releases/latest/download/BiliBili.Redirect.sgmodule",
        required: true,
    },
    RemoteSource {
        label: "Helper",
        url: "https://raw.githubusercontent.com/Maasea/sgmodule/master/Bilibili.Helper.sgmodule",
        required: false,
    },
];

const YOUTUBE: RemoteSource = RemoteSource {
    label: "YouTube.Enhance",
    url: "https://raw.githubusercontent.com/Maasea/sgmodule/master/YouTube.Enhance.sgmodule",
    required: true,
};
pub(crate) const VIDEO_OUTPUT: &str =
    "modules/surge/amplify_nexus/📺 BiliBili + YouTube 增强合集.sgmodule";
const VIDEO_SHADOWROCKET_OUTPUT: &str =
    "modules/shadowrocket/amplify_nexus/📺 BiliBili + YouTube 增强合集.module";
const BILIBILI_BUILD_SOURCE: &str = "rulesets/Sources/LocalModules/BiliBili.Functional.sgmodule";
const YOUTUBE_BUILD_SOURCE: &str = "modules/source/local/YouTube.ADBlock.sgmodule";

const WEIBO: &[RemoteSource] = &[
    RemoteSource {
        label: "Weibo",
        url: "https://raw.githubusercontent.com/fmz200/wool_scripts/main/Surge/module/split/partW/WeiBo.sgmodule",
        required: true,
    },
    RemoteSource {
        label: "Intl",
        url: "https://raw.githubusercontent.com/iab0x00/ProxyRules/main/Rewrite/WeiboIntl.sgmodule",
        required: true,
    },
];

const WOOL: &[RemoteSource] = &[
    RemoteSource {
        label: "Xiaohongshu",
        url: "https://raw.githubusercontent.com/fmz200/wool_scripts/main/Surge/module/split/partX/Xiaohongshu.sgmodule",
        required: true,
    },
    RemoteSource {
        label: "Baidu",
        url: "https://raw.githubusercontent.com/fmz200/wool_scripts/main/Surge/module/split/partB/Baidu.sgmodule",
        required: true,
    },
    RemoteSource {
        label: "BaiduTieba",
        url: "https://raw.githubusercontent.com/fmz200/wool_scripts/main/Surge/module/split/partB/BaiduTieba.sgmodule",
        required: true,
    },
    RemoteSource {
        label: "NetEaseCloudMusic",
        url: "https://raw.githubusercontent.com/fmz200/wool_scripts/main/Surge/module/split/partW/NetEaseCloudMusic.sgmodule",
        required: true,
    },
    RemoteSource {
        label: "AutoNavi",
        url: "https://raw.githubusercontent.com/fmz200/wool_scripts/main/Surge/module/split/partG/AutoNavi.sgmodule",
        required: true,
    },
    RemoteSource {
        label: "Douban",
        url: "https://raw.githubusercontent.com/fmz200/wool_scripts/main/Surge/module/split/partD/Douban.sgmodule",
        required: true,
    },
    RemoteSource {
        label: "WeChatOfficial",
        url: "https://raw.githubusercontent.com/fmz200/wool_scripts/main/Surge/module/split/partW/WeChatOfficialAccount.sgmodule",
        required: true,
    },
];

const UTILITIES: &[RemoteSource] = &[
    RemoteSource {
        label: "Timecard",
        url: "https://raw.githubusercontent.com/Rabbit-Spec/Surge/Master/Module/Panel/Timecard/Moore/Timecard.sgmodule",
        required: true,
    },
    RemoteSource {
        label: "net-lsp-x",
        url: "https://raw.githubusercontent.com/xream/scripts/main/surge/modules/network-info/net-lsp-x.sgmodule",
        required: true,
    },
    RemoteSource {
        label: "Sub_Info",
        url: "https://raw.githubusercontent.com/Coldvvater/Mononoke/refs/heads/master/Surge/Module/Tool/Sub_Info.sgmodule",
        required: true,
    },
];

fn downloader() -> Downloader {
    Downloader::new(DownloadConfig {
        attempts: 3,
        timeout: Duration::from_secs(75),
        batch_timeout: Duration::from_secs(5 * 60),
        backoff: Duration::from_secs(1),
        concurrency: 4,
        max_bytes: 16 * 1024 * 1024,
        max_total_bytes: 128 * 1024 * 1024,
    })
}

fn valid_module(content: &str) -> bool {
    let content = content.trim_start();
    if ["<!doctype html", "<html"].iter().any(|prefix| {
        content
            .get(..prefix.len())
            .is_some_and(|candidate| candidate.eq_ignore_ascii_case(prefix))
    }) {
        return false;
    }

    let (mut has_name, mut has_section, mut has_body) = (false, false, false);
    for line in content.lines() {
        let line = line.trim();
        if !has_section && let Some((key, value)) = line.split_once('=') {
            has_name |= key.trim() == "#!name" && !value.trim().is_empty();
        }
        if line.starts_with('[') && line.ends_with(']') && line.len() > 2 {
            has_section = true;
        } else if has_section
            && !line.is_empty()
            && !line.starts_with(['#', ';'])
            && !line.starts_with("//")
        {
            has_body = true;
        }
        if has_name && has_body {
            return true;
        }
    }
    false
}

fn fetch_sources(
    downloader: &Downloader,
    specs: &[RemoteSource],
) -> Result<Vec<SourceInput>, String> {
    let batch = downloader.download_many(specs.iter().map(|spec| spec.url));
    sources_from_batch(specs, batch)
}

fn fetch_custom_sources(
    downloader: &Downloader,
    specs: &[CustomSource],
) -> Result<Vec<SourceInput>, String> {
    if specs.is_empty() {
        return Ok(Vec::new());
    }
    let batch = downloader.download_many(specs.iter().map(|spec| spec.url.as_str()));
    custom_sources_from_batch(specs, batch)
}

fn custom_sources_from_batch(
    specs: &[CustomSource],
    batch: DownloadBatch,
) -> Result<Vec<SourceInput>, String> {
    let DownloadBatch { contents, failures } = batch;
    let failure_by_url: HashMap<&str, &str> = failures
        .iter()
        .map(|failure| (failure.url.as_str(), failure.error.as_str()))
        .collect();
    let mut sources = Vec::with_capacity(specs.len());
    let mut errors = Vec::new();
    for spec in specs {
        match contents.get(spec.url.as_str()) {
            Some(content) if valid_module(content) => sources.push(SourceInput {
                label: spec.name.clone(),
                url: spec.url.clone(),
                content: content.clone(),
            }),
            Some(_) => errors.push(format!("{} returned non-module content", spec.name)),
            None => errors.push(format!(
                "{} ({})",
                spec.name,
                failure_by_url
                    .get(spec.url.as_str())
                    .copied()
                    .unwrap_or("missing download result")
            )),
        }
    }
    if errors.is_empty() {
        Ok(sources)
    } else {
        Err(errors.join("; "))
    }
}

fn sources_from_batch(
    specs: &[RemoteSource],
    batch: DownloadBatch,
) -> Result<Vec<SourceInput>, String> {
    let DownloadBatch {
        mut contents,
        failures,
    } = batch;
    let failure_by_url: HashMap<&str, &str> = failures
        .iter()
        .map(|failure| (failure.url.as_str(), failure.error.as_str()))
        .collect();
    let mut remaining_uses = HashMap::with_capacity(specs.len());
    for spec in specs {
        *remaining_uses.entry(spec.url).or_insert(0usize) += 1;
    }

    let mut sources = Vec::with_capacity(specs.len());
    let mut missing = Vec::new();
    for spec in specs {
        let is_last_use = remaining_uses.get_mut(spec.url).is_none_or(|remaining| {
            *remaining -= 1;
            *remaining == 0
        });
        if contents
            .get(spec.url)
            .is_some_and(|content| valid_module(content))
        {
            let content = if is_last_use {
                contents.remove(spec.url)
            } else {
                contents.get(spec.url).cloned()
            };
            if let Some(content) = content {
                sources.push(SourceInput {
                    label: spec.label.to_string(),
                    url: spec.url.to_string(),
                    content,
                });
                continue;
            }
        }

        let message = if contents.contains_key(spec.url) {
            format!("{} returned non-module content", spec.label)
        } else {
            let error = failure_by_url
                .get(spec.url)
                .copied()
                .unwrap_or("missing download result");
            format!("{} ({error})", spec.label)
        };
        if spec.required {
            missing.push(message);
        } else {
            eprintln!("[WARN] optional functional source skipped: {message}");
        }
    }
    if missing.is_empty() {
        Ok(sources)
    } else {
        Err(missing.join("; "))
    }
}

fn metadata(values: &[(&str, &str)]) -> HashMap<String, String> {
    values
        .iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

type BundlePostprocessor = fn(&str) -> Result<String, String>;

struct MergeJob<'a> {
    op: &'a str,
    output: &'a str,
    header: &'a [(&'a str, &'a str)],
    specs: &'a [RemoteSource],
    custom_sources: Option<&'a [CustomSource]>,
    replacements: &'a [(&'a str, &'a str)],
    youtube_adblock_output: Option<&'a str>,
    postprocess: Option<BundlePostprocessor>,
}

fn merge(root: &Path, downloader: &Downloader, job: MergeJob<'_>) -> Result<(), String> {
    let mut sources = fetch_sources(downloader, job.specs)?;
    if let Some(custom_sources) = job.custom_sources {
        sources.extend(fetch_custom_sources(downloader, custom_sources)?);
    }
    publish_merge_job(root, job, sources)
}

fn publish_merge_job(
    root: &Path,
    job: MergeJob<'_>,
    sources: Vec<SourceInput>,
) -> Result<(), String> {
    let MergeJob {
        op,
        output,
        header,
        replacements,
        youtube_adblock_output,
        postprocess,
        ..
    } = job;
    let request = MergeBundleRequest {
        op: op.to_string(),
        output_path: root.join(output).to_string_lossy().to_string(),
        header_meta: metadata(header),
        provenance_comment: None,
        sources,
        content_replacements: replacements
            .iter()
            .map(|(from, to)| [from.to_string(), to.to_string()])
            .collect(),
        extra_header_lines: Vec::new(),
        youtube_adblock_output: youtube_adblock_output
            .map(|path| root.join(path).to_string_lossy().to_string()),
        section_order: Vec::new(),
        script_path_suffix_map: HashMap::new(),
        script_raw_prefix: None,
        scripts_dir: None,
        script_hub_local: None,
    };
    publish_bundle(root, request, postprocess)
}

fn publish_bundle(
    root: &Path,
    mut request: MergeBundleRequest,
    postprocess: Option<BundlePostprocessor>,
) -> Result<(), String> {
    let target = std::path::PathBuf::from(&request.output_path);
    let adblock_target = request
        .youtube_adblock_output
        .as_ref()
        .map(std::path::PathBuf::from);
    with_bundle_staging(root, |staging| {
        let staged_output = staging.join("bundle.sgmodule");
        if request.op == "promax_source_merge" && target.exists() {
            fs::copy(&target, &staged_output)
                .map_err(|error| format!("cannot stage preserved {}: {error}", target.display()))?;
        }
        request.output_path = staged_output.to_string_lossy().to_string();
        let staged_adblock = staging.join("youtube-adblock.sgmodule");
        request.youtube_adblock_output = adblock_target
            .as_ref()
            .map(|_| staged_adblock.to_string_lossy().to_string());
        if !process_merge_bundle(&request) {
            return Err(format!("merge failed for {}", target.display()));
        }
        let content = read_staged_bundle(&staged_output)?;
        let content = match postprocess {
            Some(transform) => transform(&content)?,
            None => content,
        };
        let mut artifacts = vec![GeneratedArtifact {
            target,
            content,
            kind: ArtifactKind::Surge,
        }];
        if request.op == "devtools_merge" {
            let mirrors: Vec<_> = artifacts
                .iter()
                .map(|artifact| GeneratedArtifact {
                    target: artifact
                        .target
                        .with_file_name("github")
                        .join(artifact.target.file_name().expect("constant module name")),
                    content: crate::url_rewriter::github_variant(&artifact.content).into_owned(),
                    kind: artifact.kind,
                })
                .collect();
            artifacts.extend(mirrors);
        }
        if let Some(target) = adblock_target {
            artifacts.push(GeneratedArtifact {
                target,
                content: read_staged_bundle(&staged_adblock)?,
                kind: ArtifactKind::Surge,
            });
        }
        publish_generated_artifacts(root, &artifacts)
    })
}

fn read_staged_bundle(path: &Path) -> Result<String, String> {
    fs::read_to_string(path)
        .map_err(|error| format!("cannot read staged bundle {}: {error}", path.display()))
}

fn with_bundle_staging(
    root: &Path,
    build: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let cache = root.join(".cache");
    fs::create_dir_all(&cache)
        .map_err(|error| format!("cannot create functional cache: {error}"))?;
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("cannot name functional staging directory: {error}"))?
        .as_nanos();
    let staging = cache.join(format!(
        "functional-bundle-{}-{timestamp}",
        std::process::id()
    ));
    fs::create_dir(&staging)
        .map_err(|error| format!("cannot create functional staging: {error}"))?;
    let result = build(&staging);
    if let Err(error) = fs::remove_dir_all(&staging) {
        eprintln!(
            "[WARN] cannot clean functional staging {}: {error}",
            staging.display()
        );
    }
    result
}

fn refresh_local_source(
    target: &Path,
    url: &str,
    downloaded: Result<&str, &str>,
) -> Result<(), String> {
    if (url == core_tools::HUB.1 || url == core_tools::STORE.1)
        && let Ok(body) = downloaded
    {
        core_tools::project(url, body)?;
    }
    let candidate = downloaded.and_then(|body| {
        if url == crate::promax::functional::X_WEB_SOURCE {
            crate::promax::functional::project_x_web_source(body).map(std::borrow::Cow::Owned)
        } else if valid_module(body) && crate::promax::functional::has_active_payload(body) {
            Ok(std::borrow::Cow::Borrowed(body))
        } else {
            Err("upstream supplied no usable module content")
        }
    });
    let failure = match candidate {
        Ok(content) if crate::safe_write_file_internal(target, &content, true) => return Ok(()),
        Ok(_) => "cannot write refreshed source",
        Err(error) => error,
    };
    let fallback = fs::read_to_string(target).is_ok_and(|content| {
        valid_module(&content) && crate::promax::functional::has_active_payload(&content)
    });
    let disposition = if fallback {
        "using the existing functional snapshot"
    } else {
        "no usable local snapshot"
    };
    Err(format!("{failure}; {disposition}"))
}

fn sync_local_sources(root: &Path, downloader: &Downloader) -> Vec<String> {
    let directory = root.join("modules/source/local");
    if let Err(error) = std::fs::create_dir_all(&directory) {
        eprintln!("[WARN] cannot create local functional source directory: {error}");
        return vec!["local functional source directory".into()];
    }
    let batch = downloader.download_many(LOCAL_SOURCES.iter().map(|(_, url)| *url));
    let mut failures = Vec::new();
    for (name, url) in LOCAL_SOURCES {
        let downloaded = batch.contents.get(*url).map(String::as_str).ok_or_else(|| {
            batch
                .failures
                .iter()
                .find(|failure| failure.url == *url)
                .map(|failure| failure.error.as_str())
                .unwrap_or("missing download result")
        });
        if let Err(error) = refresh_local_source(&directory.join(name), url, downloaded) {
            eprintln!("[WARN] {name}: {error}");
            failures.push((*name).to_owned());
        }
    }
    failures
}

fn run_step(label: &str, result: Result<(), String>, failures: &mut Vec<String>) {
    match result {
        Ok(()) => println!("[SUCCESS] functional bundle refreshed: {label}"),
        Err(error) => {
            eprintln!("[WARN] functional bundle kept unchanged: {label} ({error})");
            failures.push(label.to_string());
        }
    }
}

fn require_valid_custom_sources<T>(
    source_error: &Option<String>,
    action: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    if let Some(error) = source_error {
        Err(format!("invalid custom source configuration: {error}"))
    } else {
        action()
    }
}

fn strip_rule_section(content: &str) -> String {
    strip_section(content, "[Rule]")
}

fn strip_section(content: &str, section: &str) -> String {
    let mut skip = false;
    let mut output = String::with_capacity(content.len().saturating_add(1));
    let mut first_line = true;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            skip = trimmed.eq_ignore_ascii_case(section);
        }
        if !skip {
            push_output_line(&mut output, &mut first_line, line);
        }
    }
    output.push('\n');
    output
}

fn push_output_line(output: &mut String, first_line: &mut bool, line: &str) {
    if !*first_line {
        output.push('\n');
    }
    output.push_str(line);
    *first_line = false;
}

fn harden_youtube_content(content: &str) -> Result<String, String> {
    let mut in_script = false;
    let mut in_mitm = false;
    let mut output = String::with_capacity(
        content
            .len()
            .saturating_add("hostname = %APPEND% youtubei.googleapis.com".len()),
    );
    let mut first_line = true;
    let mut replaced_hostname = false;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            let section = &trimmed[1..trimmed.len() - 1];
            in_script = section == "Script";
            in_mitm = section == "MITM";
        }
        if in_script && trimmed.contains("googlevideo\\.com") {
            continue;
        }
        if in_mitm && trimmed.starts_with("hostname =") {
            if !replaced_hostname {
                push_output_line(
                    &mut output,
                    &mut first_line,
                    "hostname = %APPEND% youtubei.googleapis.com",
                );
                replaced_hostname = true;
            }
            continue;
        }
        push_output_line(&mut output, &mut first_line, line);
    }
    if !replaced_hostname {
        return Err("YouTube bundle has no MITM hostname entry".to_string());
    }
    output.push('\n');
    Ok(output)
}

fn scope_biliverse_enhanced_storage(content: &str) -> String {
    content
        .lines()
        .map(|line| {
            let directive = line
                .strip_prefix("#!")
                .and_then(|line| line.split_once('='))
                .map(|(key, value)| (key.trim(), value.trim()));
            if let Some(("arguments", args)) = directive {
                let args = crate::smart_cleanup::split_script_parameters(args)
                    .into_iter()
                    .map(|arg| {
                        let arg = arg.trim();
                        match arg.split_once(':') {
                            Some((key, value)) if key.trim() == "Storage" => {
                                format!("Enhanced.Storage:{value}")
                            }
                            _ if arg == "Storage" => "Enhanced.Storage".to_string(),
                            _ => arg.to_string(),
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                format!("#!arguments={args}")
            } else if matches!(directive, Some(("arguments-desc", _))) {
                line.replace("\\nStorage:", "\\nEnhanced.Storage:")
            } else {
                line.replace("{{{Storage}}}", "{{{Enhanced.Storage}}}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

const BILI_PANE_UPSTREAM_HOSTS: &str = r"(?:biliverse\.github\.io|app\.bilibili\.com)";
const BILI_PANE_UPSTREAM_PATTERN: &str =
    r"^https:\/\/(?:biliverse\.github\.io|app\.bilibili\.com)\/api\/ADBlock(?:\?.*)?$";

fn bilibili_adblock_panes(
    surge: &str,
    shadowrocket: Option<&str>,
) -> Result<(SourceInput, Option<SourceInput>), String> {
    let surge_meta = crate::merge_bundles::module_metadata_pub(surge);
    let version = surge_meta
        .get("version")
        .filter(|version| {
            version.len() <= 24
                && version.split('.').count() == 3
                && version
                    .split('.')
                    .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
        })
        .ok_or_else(|| "ADBlock source has no recognized release version".to_string())?;
    if let Some(shadowrocket) = shadowrocket {
        let rocket_meta = crate::merge_bundles::module_metadata_pub(shadowrocket);
        if rocket_meta.get("version") != Some(version) {
            return Err("Biliverse ADBlock client releases do not match".into());
        }
    }

    let asset = format!("https://github.com/Biliverse/ADBlock/releases/download/v{version}");
    let surge_pane = format!(
        r#"{BILI_PANE_UPSTREAM_PATTERN} data-type=file data="{asset}/BiliBili.ADBlock.boxjs.json" status-code=200 header="Content-Type:application/json; charset=utf-8|Cache-Control:no-store|X-PreferencePanes-Version:{version}""#
    );
    let rocket_pane = format!(
        "PreferencePanes.Config.ADBlock = type=http-request, pattern={BILI_PANE_UPSTREAM_PATTERN}, script-path={asset}/config.bundle.js"
    );

    let pane = |content: &str, section: &str, expected: &str, url: &str| {
        let mut current = "";
        let mut matches = 0;
        for line in content.lines().map(str::trim) {
            if line.starts_with('[') && line.ends_with(']') {
                current = line;
            } else if current == section && line == expected {
                matches += 1;
            }
        }
        if matches != 1 {
            return Err(format!(
                "missing or changed official ADBlock pane in {section}"
            ));
        }
        // The in-app origin is enough; GitHub Pages remains outside the MITM scope.
        let line = expected.replace(BILI_PANE_UPSTREAM_HOSTS, r"app\.bilibili\.com");
        Ok(SourceInput {
            label: "ADBlock settings".into(),
            url: url.into(),
            content: format!("{section}\n{line}\n[MITM]\nhostname = %APPEND% app.bilibili.com\n"),
        })
    };
    Ok((
        pane(surge, "[Map Local]", &surge_pane, BILI_ADBLOCK_SURGE_URL)?,
        shadowrocket
            .map(|content| {
                pane(
                    content,
                    "[Script]",
                    &rocket_pane,
                    BILI_ADBLOCK_SHADOWROCKET.url,
                )
            })
            .transpose()?,
    ))
}

// Biliverse Redirect v0.2.25 selects peers by port and can rewrite the
// destination. Do not dispatch on unrelated authorities or embedded URLs.
fn scope_video_redirects(content: &str) -> String {
    content
        .replace(
            r"pattern=^https?:\/\/(.+):4480\/upgcxcode\/,",
            r"pattern=^https?:\/\/(?:[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+|\[[0-9a-fA-F:.]+\]|(?:[a-zA-Z0-9-]+\.)+(?:bilivideo\.(?:com|cn|net)|szbdyd\.com|mountaintoys\.cn)):4480\/upgcxcode\/,",
        )
        .replace(
            r"pattern=^https?:\/\/.+\.bilivideo\.com(?::(?:80|443|4483))?\/upgcxcode\/,",
            r"pattern=^https?:\/\/(?:[a-zA-Z0-9-]+\.)+bilivideo\.com(?::(?:80|443|4483))?\/upgcxcode\/,",
        )
}

fn publish_video_sources(
    root: &Path,
    mut bilibili: Vec<SourceInput>,
    youtube: SourceInput,
    (surge_pane, rocket_pane): (SourceInput, Option<SourceInput>),
) -> Result<(), String> {
    for source in &mut bilibili {
        if source.label == "Enhanced" {
            source.content = crate::merge_bundles::apply_module_argument_defaults(
                &scope_biliverse_enhanced_storage(&source.content),
                crate::merge_bundles::ENHANCED_DEFAULTS,
            )?;
        } else if source.label == "Redirect" {
            source.content = scope_video_redirects(&source.content);
        } else if source.label == "Global" {
            source.content = crate::merge_bundles::apply_module_argument_defaults(
                &source.content,
                crate::merge_bundles::BILIBILI_GLOBAL_DEFAULTS,
            )?;
        }
        source.content = crate::url_rewriter::normalize_force_http_engine_hosts(&source.content);
    }
    with_bundle_staging(root, |staging| {
        let bili_path = staging.join("bilibili.sgmodule");
        let youtube_path = staging.join("youtube.sgmodule");
        let ads_path = staging.join("youtube-ads.sgmodule");
        let combined_path = staging.join("video.sgmodule");
        let rocket_path = staging.join("video-shadowrocket.sgmodule");
        let mut feature = MergeBundleRequest {
            op: "upstream_merge".into(),
            output_path: bili_path.to_string_lossy().into_owned(),
            header_meta: metadata(&[
                ("name", "📺 BiliBili增强合集"),
                (
                    "desc",
                    "合并 Biliverse 与 Maasea 官方源的增强、全球、重定向和广告辅助能力",
                ),
                ("author", "Biliverse, Maasea"),
            ]),
            sources: bilibili,
            ..MergeBundleRequest::default()
        };
        if !process_merge_bundle(&feature) {
            return Err("cannot build the BiliBili-only extraction input".into());
        }
        let youtube_url = youtube.url.clone();
        let split = MergeBundleRequest {
            op: "youtube_merge".into(),
            output_path: youtube_path.to_string_lossy().into_owned(),
            header_meta: metadata(&[("name", "YouTube.Enhance")]),
            sources: vec![youtube],
            youtube_adblock_output: Some(ads_path.to_string_lossy().into_owned()),
            ..MergeBundleRequest::default()
        };
        if !process_merge_bundle(&split) {
            return Err("cannot separate YouTube features from its PROMAX input".into());
        }
        feature.sources.push(SourceInput {
            label: YOUTUBE.label.into(),
            url: youtube_url,
            content: harden_youtube_content(&read_staged_bundle(&youtube_path)?)?,
        });
        feature.header_meta = metadata(&[
            ("name", "📺 BiliBili + YouTube 增强合集"),
            (
                "arguments-desc",
                concat!(
                    r"BiliBili: 各 Switch 填 true 开启或 false 关闭。多选用英文逗号。\n",
                    r"Home.Tab: 2036 直播、2037 推荐、780 热门、545 番剧、151 影视。\n",
                    r"Home.Tab_default 必须在 Home.Tab 中，默认 2037。\n",
                    r"Locales: CHN,HKG,MAC,TWN。Proxies 各项要与配置中的策略名一致。\n",
                    r"ForceHost: 2 为 HTTPS（默认），1 为 HTTP，0 为 IP。\n",
                    r"YouTube: 屏蔽按钮填 true 隐藏、false 保留。字幕翻译语言默认 off。",
                ),
            ),
            (
                "desc",
                "BiliBili 与 YouTube 功能增强；ADBlock 去广告脚本由 PROMAX 提供，需同时启用",
            ),
            ("author", "Biliverse, Maasea"),
            ("icon", "https://www.bilibili.com/favicon.ico"),
            ("category", "『 🛠️ Amplify Nexus › 增幅枢纽 』"),
            ("tag", "BiliBili, YouTube, 增强"),
        ]);
        if let Some(rocket_pane) = rocket_pane {
            feature.sources.push(rocket_pane);
            feature.output_path = rocket_path.to_string_lossy().into_owned();
            if !process_merge_bundle(&feature) {
                return Err("cannot build the Shadowrocket video module".into());
            }
            feature.sources.pop();
        }
        feature.sources.push(surge_pane);
        feature.output_path = combined_path.to_string_lossy().into_owned();
        if !process_merge_bundle(&feature) {
            return Err("cannot build the combined video module".into());
        }
        // Reuse the same downloads and host merger, including hosts shared by multiple sources.
        let eco_path = staging.join("eco.sgmodule");
        feature.sources.retain(|source| source.label != "Redirect");
        for source in &mut feature.sources {
            if source.label == "Helper" {
                source.content = strip_section(&source.content, "[Script]");
            }
        }
        feature.output_path = eco_path.to_string_lossy().into_owned();
        if !process_merge_bundle(&feature) {
            return Err("cannot build the Eco video module".into());
        }
        let functional = |path: &Path| {
            read_staged_bundle(path).map(|content| {
                let content = crate::url_rewriter::normalize_cdn_urls(strip_rule_section(&content));
                crate::mitm_manager::cleaned_mitm_content(&content).unwrap_or(content)
            })
        };
        let combined = functional(&combined_path)?;
        crate::merge_bundles::verify_video_defaults(&combined)?;
        if !combined.contains(r"\/api\/ADBlock") {
            return Err("ADBlock pane was lost while generating the video modules".into());
        }
        let combined =
            crate::url_rewriter::surge_options::video_modes(&combined, &functional(&eco_path)?)?;
        // Global v0.9.3 probes every configured locale on a cold play ID.
        // Require a complete path segment before starting those requests.
        let combined = combined.replace(
            r"pattern=^https?:\/\/www\.bilibili\.com\/bangumi\/play\/(ss|ep)\d+\/?,",
            r"pattern=^https?:\/\/www\.bilibili\.com\/bangumi\/play\/(ss|ep)\d+(?:[\/?#]|$),",
        );
        // The Classic helper handles one unary RPC. Keep unrelated methods out
        // and let Surge skip oversized decompressed replies at its native limit.
        let combined = combined.replace(
            r"pattern=^https:\/\/grpc\.biliapi\.net\/bilibili\.main\.community\.reply\.v1\.Reply\/MainList,requires-body=1,binary-body-mode=1,max-size=-1,",
            r"pattern=^https:\/\/grpc\.biliapi\.net\/bilibili\.main\.community\.reply\.v1\.Reply\/MainList(?:[?#]|$),requires-body=1,binary-body-mode=1,",
        );
        let mut artifacts = vec![
            GeneratedArtifact {
                target: root.join(VIDEO_OUTPUT),
                content: combined,
                kind: ArtifactKind::Surge,
            },
            GeneratedArtifact {
                target: root.join(BILIBILI_BUILD_SOURCE),
                content: functional(&bili_path)?,
                kind: ArtifactKind::Surge,
            },
            GeneratedArtifact {
                target: root.join(YOUTUBE_BUILD_SOURCE),
                content: read_staged_bundle(&ads_path)?,
                kind: ArtifactKind::Surge,
            },
        ];
        if rocket_path.exists() {
            let rocket =
                crate::promax::artifact::convert_surge_to_shadowrocket(&functional(&rocket_path)?);
            crate::merge_bundles::verify_video_defaults(&rocket)?;
            if !rocket.contains("PreferencePanes.Config.ADBlock") {
                return Err("Shadowrocket ADBlock pane was lost".into());
            }
            artifacts.push(GeneratedArtifact {
                target: root.join(VIDEO_SHADOWROCKET_OUTPUT),
                content: rocket,
                kind: ArtifactKind::Shadowrocket,
            });
        }
        publish_generated_artifacts(root, &artifacts)
    })
}

fn merge_video(root: &Path, downloader: &Downloader) -> Result<(), String> {
    let bilibili = fetch_sources(downloader, BILIBILI)?;
    let youtube = fetch_sources(downloader, &[YOUTUBE])?
        .pop()
        .ok_or_else(|| "YouTube feature source unavailable".to_string())?;
    let surge_adblock = fs::read_to_string(
        root.join("modules/source/local").join(BILI_ADBLOCK_FILE),
    )
    .map_err(|error| format!("cannot read the Biliverse ADBlock source snapshot: {error}"))?;
    let panes = bilibili_adblock_panes(&surge_adblock, None)?;
    publish_video_sources(root, bilibili, youtube, panes)
}

const DEVTOOLS_OUTPUT: &str = "modules/surge/amplify_nexus/🧰 Script Hub 配套工具合集.sgmodule";
fn verify_substore_resources(content: &str) -> Result<(), String> {
    use crate::promax::script_resources::script_resource_url;

    const RELEASE: &str = "https://github.com/sub-store-org/Sub-Store/releases/latest/download/";
    let script_lines = content
        .lines()
        .map(str::trim)
        .skip_while(|line| *line != "[Script]")
        .skip(1)
        .take_while(|line| !line.starts_with('['));
    for (expected_label, asset) in [
        ("Sub-Store Core", "sub-store-1.min.js"),
        ("Sub-Store Simple", "sub-store-0.min.js"),
        ("{{{sync}}}", "cron-sync-artifacts.min.js"),
        ("{{{produce}}}", "cron-sync-artifacts.min.js"),
    ] {
        let mut matches = script_lines.clone().filter(|line| {
            line.split_once('=')
                .is_some_and(|(label, _)| label.trim() == expected_label)
        });
        let found = matches.next().and_then(script_resource_url);
        if found.and_then(|url| url.strip_prefix(RELEASE)) != Some(asset)
            || matches.next().is_some()
        {
            return Err(format!(
                "{expected_label} must reference exactly one official rolling Sub-Store asset: {asset}"
            ));
        }
    }
    Ok(())
}

fn publish_devtools_sources(
    root: &Path,
    panel_sources: Vec<SourceInput>,
    custom_sources: Vec<SourceInput>,
) -> Result<(), String> {
    const BASE: &str = include_str!("../../assets/DevTools.Base.sgmodule");
    let has_custom_sources = !custom_sources.is_empty();
    let mut sources = vec![SourceInput {
        label: "Script Hub curated base".to_string(),
        url: "local:crates/processor/assets/DevTools.Base.sgmodule".to_string(),
        content: BASE.to_string(),
    }];
    sources.extend(core_tools::load(root)?);
    sources.extend(panel_sources);
    sources.extend(custom_sources);
    let mut header_meta = crate::merge_bundles::module_metadata_pub(BASE);
    header_meta.remove("date");
    header_meta.extend(metadata(&[
        (
            "arguments-desc",
            concat!(
                r"Sub-Store: sync 同步、produce 预处理，默认关闭。去掉名称开头的 # 启用。\n",
                r"cronexp 与 produce_cronexp：每天 8 点填 0 8 * * *。\n",
                r"produce_sub 填订阅名，produce_col 填集合名，多项用英文逗号。\n",
                r"网络变化查询：移除 EVENT_SCRIPT_NAME 开头的 # 启用。\n",
                r"MASK、LAN、SSID、IPv6 用 1 开 0 关。默认打码并隐藏内网与 Wi-Fi。\n",
                r"UPDATE-INTERVAL 和面板刷新时间填 -1 手动刷新，正数为间隔秒数。\n",
                r"流量面板：订阅链接填私人订阅地址，请勿分享填好后的参数。",
            ),
        ),
        (
            "desc",
            "Script Hub 转换 · BoxJs · Sub-Store(β) · 节假日、网络与订阅流量面板",
        ),
        (
            "author",
            "@小白脸 @xream @keywos @ckyb, ChavyLeung, sub-store-org, Rabbit-Spec, Coldvvater",
        ),
        ("tag", "ScriptHub, BoxJs, Sub-Store, 面板, 工具"),
    ]));
    if has_custom_sources {
        header_meta.insert(
            "script-hub-custom-sources".to_string(),
            "merged".to_string(),
        );
    }
    let request = MergeBundleRequest {
        op: "devtools_merge".to_string(),
        output_path: root.join(DEVTOOLS_OUTPUT).to_string_lossy().to_string(),
        header_meta,
        provenance_comment: None,
        sources,
        content_replacements: Vec::new(),
        extra_header_lines: Vec::new(),
        youtube_adblock_output: None,
        section_order: Vec::new(),
        script_path_suffix_map: HashMap::new(),
        script_raw_prefix: None,
        scripts_dir: None,
        script_hub_local: None,
    };
    // Functional modules must not take over routing policies from the user's
    // rulesets, including when an added upstream source contains [Rule].
    publish_bundle(
        root,
        request,
        Some(|content| {
            crate::merge_bundles::verify_tool_defaults(content)?;
            verify_substore_resources(content)?;
            Ok(crate::url_rewriter::normalize_cdn_urls(strip_rule_section(
                content,
            )))
        }),
    )
}

fn merge_devtools(
    root: &Path,
    downloader: &Downloader,
    custom_sources: &[CustomSource],
) -> Result<(), String> {
    publish_devtools_sources(
        root,
        fetch_sources(downloader, UTILITIES)?,
        fetch_custom_sources(downloader, custom_sources)?,
    )
}

/// Refresh only the two operator definitions, subscribed panels and their four publications.
pub fn refresh_tools_only(root: &Path) -> Result<(), String> {
    let custom: Vec<_> = custom_sources::load(root)?
        .into_iter()
        .filter(|source| source.category == SourceCategory::Devtools)
        .collect();
    let downloader = downloader();
    for (file, url) in [core_tools::STORE, core_tools::HUB] {
        let body = downloader.get(url).map_err(|e| format!("{file}: {e}"))?;
        refresh_local_source(
            &root.join("modules/source/local").join(file),
            url,
            Ok(&body),
        )?;
    }
    merge_devtools(root, &downloader, &custom)
}

fn publish_apple_surge(root: &Path, mut sources: Vec<SourceInput>) -> Result<(), String> {
    // The shared merge validates its intermediate output before Apple-specific hardening.
    for source in &mut sources {
        if source.url == super::apple_surge::TV_SOURCE {
            source.content = super::apple_surge::without_tv_preferences(&source.content);
        }
        source.content = super::apple_defaults::prepare(&strip_rule_section(&source.content))?;
    }
    publish_merge_job(
        root,
        MergeJob {
            op: "upstream_merge",
            output: APPLE_OUTPUT,
            header: APPLE_HEADER,
            specs: APPLE,
            custom_sources: None,
            replacements: &[],
            youtube_adblock_output: None,
            postprocess: Some(harden_apple_content),
        },
        sources,
    )
}

fn publish_apple_shadowrocket(root: &Path, sources: &[SourceInput]) -> Result<(), String> {
    let [tv, weather] = sources else {
        return Err("missing official Shadowrocket Apple sources".into());
    };
    publish_generated_artifacts(
        root,
        &[
            GeneratedArtifact {
                target: root.join(apple_shadowrocket::TV_OUTPUT),
                content: apple_shadowrocket::render_tv(&tv.content)?,
                kind: ArtifactKind::Shadowrocket,
            },
            GeneratedArtifact {
                target: root.join(apple_shadowrocket::WEATHER_OUTPUT),
                content: apple_shadowrocket::render_weather(&weather.content)?,
                kind: ArtifactKind::Shadowrocket,
            },
        ],
    )
}

/// Explicitly refresh the legacy Shadowrocket Apple modules.
pub fn refresh_shadowrocket_apple(root: &Path) -> Result<(), String> {
    fetch_sources(&downloader(), APPLE_SHADOWROCKET)
        .and_then(|sources| publish_apple_shadowrocket(root, &sources))
}

fn merge_subtitles(root: &Path, downloader: &Downloader) -> Result<(), String> {
    merge(
        root,
        downloader,
        MergeJob {
            op: "upstream_merge",
            output: "modules/surge/amplify_nexus/🌐 DualSubs字幕增强合集.sgmodule",
            header: &[
                ("name", "🌐 DualSubs字幕增强合集"),
                (
                    "arguments-desc",
                    concat!(
                        r"Types: Official 合成双语，Translate 自动翻译。两项可用英文逗号连接。\n",
                        r"Languages[0] 原文默认 AUTO；Languages[1] 译文默认 ZH。\n",
                        r"语言示例：ZH-HANS 简中、ZH-HANT 繁中、EN 英语、JA 日语。\n",
                        r"Position: Reverse 原文在下（默认），Forward 原文在上。\n",
                        r"ShowOnly: false 显示双语（默认），true 仅显示译文。\n",
                        r"Vendor: Google（默认）或 Microsoft（需另配 API）。\n",
                        r"Storage 用 Argument 读取本页设置；LogLevel 默认 WARN。",
                    ),
                ),
                (
                    "desc",
                    "全平台字幕增强与双语翻译；MITM/脚本覆盖面较大，请按需独立安装，不再混入 Apple 合集",
                ),
                ("author", "DualSubs"),
                ("homepage", "https://github.com/DualSubs/Universal"),
                ("category", "『 🛠️ Amplify Nexus › 增幅枢纽 』"),
                ("tag", "Subtitles, Translation, Advanced"),
            ],
            specs: DUALSUBS,
            custom_sources: None,
            replacements: &[],
            youtube_adblock_output: None,
            postprocess: Some(crate::merge_bundles::subtitle_defaults),
        },
    )
}

pub fn run_functional_updates(root: &Path) -> Vec<String> {
    let downloader = downloader();
    let mut failures = sync_local_sources(root, &downloader);
    if let Err(error) = refresh_response_scripts(root) {
        eprintln!("[WARN] Response scripts kept at their last validated version: {error}");
        failures.push("Upstream response scripts".to_string());
    }
    run_step(
        "Helper local DNS sources",
        super::helper_hosts::refresh(root),
        &mut failures,
    );
    let configured_sources = custom_sources::load(root);
    let (custom_wool, custom_weibo, custom_devtools, custom_source_error) = match configured_sources
    {
        Ok(sources) => (
            sources
                .iter()
                .filter(|source| source.category == SourceCategory::Wool)
                .cloned()
                .collect::<Vec<_>>(),
            sources
                .iter()
                .filter(|source| source.category == SourceCategory::Weibo)
                .cloned()
                .collect::<Vec<_>>(),
            sources
                .into_iter()
                .filter(|source| source.category == SourceCategory::Devtools)
                .collect::<Vec<_>>(),
            None,
        ),
        Err(error) => (Vec::new(), Vec::new(), Vec::new(), Some(error)),
    };

    run_step(
        "Apple",
        fetch_sources(&downloader, APPLE).and_then(|sources| publish_apple_surge(root, sources)),
        &mut failures,
    );
    run_step(
        "DualSubs",
        merge_subtitles(root, &downloader),
        &mut failures,
    );
    run_step(
        "BiliBili + YouTube",
        merge_video(root, &downloader),
        &mut failures,
    );
    run_step(
        "Weibo PROMAX source",
        require_valid_custom_sources(&custom_source_error, || {
            merge(
                root,
                &downloader,
                MergeJob {
                    op: "promax_source_merge",
                    output: "rulesets/Sources/LocalModules/Weibo.ADBlock.sgmodule",
                    header: &[
                        ("name", "🐦 微博去广告"),
                        ("desc", "微博与国际版去广告 · PROMAX 构建源"),
                        ("author", "fmz200, iab0x00, ScriptHub"),
                        ("tag", "去广告, 微博, PROMAX-build"),
                    ],
                    specs: WEIBO,
                    custom_sources: Some(&custom_weibo),
                    replacements: &[],
                    youtube_adblock_output: None,
                    postprocess: None,
                },
            )
        }),
        &mut failures,
    );
    run_step(
        "Script Hub utilities and panels",
        require_valid_custom_sources(&custom_source_error, || {
            merge_devtools(root, &downloader, &custom_devtools)
        }),
        &mut failures,
    );
    run_step(
        "Wool PROMAX source",
        require_valid_custom_sources(&custom_source_error, || {
            merge(
                root,
                &downloader,
                MergeJob {
                    op: "promax_source_merge",
                    output: "rulesets/Sources/LocalModules/Wool.ADBlock.sgmodule",
                    header: &[
                        ("name", "🐑 综合去广告"),
                        ("desc", "国内常用 App 去广告集合 · PROMAX 构建源"),
                        ("author", "fmz200, ScriptHub"),
                        ("tag", "去广告, 综合, PROMAX-build"),
                    ],
                    specs: WOOL,
                    custom_sources: Some(&custom_wool),
                    replacements: &[],
                    youtube_adblock_output: None,
                    postprocess: None,
                },
            )
        }),
        &mut failures,
    );
    failures
}

pub fn validate_shadowrocket_conversions(root: &Path) -> Result<usize, String> {
    visit_shadowrocket_conversions(root, |_, _| Ok(()))
}

fn mitm_hosts(line: &str) -> Option<impl Iterator<Item = &str>> {
    let (key, value) = line.split_once('=')?;
    if !key.trim().eq_ignore_ascii_case("hostname") {
        return None;
    }
    Some(crate::mitm_manager::host_list(value))
}

// A client that ignores the exclusion sign must never receive a protected host,
// including via a wildcard in another module. Compare the fixed ends of both globs.
fn host_tail(host: &str) -> String {
    host.split(':')
        .next()
        .unwrap_or_default()
        .trim_end_matches('.')
        .rsplit(['*', '?'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
}

// Exact protected endpoints are matched against each complete glob below.
// Comparing their tails would also remove unrelated siblings or the parent.
fn exclusion_tail(host: &str) -> Option<String> {
    let exclusion = host.strip_prefix('-')?;
    (exclusion.contains(['*', '?']) || !crate::promax::safety::sensitive_mitm_target(exclusion))
        .then(|| host_tail(exclusion))
}

fn flclash_module(content: &str, excluded: &std::collections::BTreeSet<String>) -> String {
    let mut output = String::new();
    let mut retained = 0;
    for line in content.split_inclusive('\n') {
        let Some(hosts) = mitm_hosts(line) else {
            output.push_str(line);
            continue;
        };
        let hosts = hosts
            .filter(|host| {
                let tail = host_tail(host);
                !host.starts_with('-')
                    && !tail.is_empty()
                    && !crate::promax::safety::sensitive_mitm_target(host)
                    && !excluded
                        .iter()
                        .any(|other| tail.ends_with(other) || other.ends_with(&tail))
            })
            .collect::<Vec<_>>();
        if !hosts.is_empty() {
            retained += hosts.len();
            output.push_str("hostname = %APPEND% ");
            output.push_str(&hosts.join(", "));
            output.push('\n');
        }
    }
    if let Some(position) = output.find("#!desc=")
        && let Some(header) = output[position..].lines().next()
        && let Some((prefix, suffix)) = header.split_once("MITM=")
    {
        let digits = suffix.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 {
            let start = position + prefix.len() + "MITM=".len();
            output.replace_range(start..start + digits, &retained.to_string());
        }
    }
    output
}

pub fn flclash_variants(root: &Path, write: bool) -> Result<(), String> {
    render_flclash(root, write, false)
}

pub(super) fn flclash_helpers_only(root: &Path) -> Result<(), String> {
    render_flclash(root, true, true)
}

fn render_flclash(root: &Path, write: bool, helpers_only: bool) -> Result<(), String> {
    let source = root.join("modules/surge");
    if !source.is_dir() {
        return Ok(());
    }
    let mut modules = Vec::new();
    // Also protect partial exports where the Helper isn't present.
    let mut excluded: std::collections::BTreeSet<_> = crate::promax::safety::game_mitm_exclusions()
        .chain(crate::promax::safety::login_mitm_exclusions())
        .filter_map(|host| exclusion_tail(&host))
        .collect();
    for entry in walkdir::WalkDir::new(&source) {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if !entry.file_type().is_file()
            || path.starts_with(source.join("studio"))
            || (helpers_only && !path.ends_with(super::firewall_sync::HELPER_SURGE_FILE))
            || path.extension().is_none_or(|ext| ext != "sgmodule")
            || path
                .parent()
                .and_then(Path::file_name)
                .is_none_or(|name| name != "github")
        {
            continue;
        }
        let content = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let eco = content.contains("{{{BiliMode}}}");
        let mut content =
            crate::url_rewriter::surge_options::project(&content, false, eco).into_owned();
        if eco && let Some(desc) = content.lines().find(|line| line.starts_with("#!desc=")) {
            content = content.replacen(desc, "#!desc=BiliBili 与 YouTube 增强 · Eco：视频分片直通，保留防 P2P 请求头；去广告需另启用 PROMAX。", 1);
        }
        if path.file_name() == Path::new(crate::promax::SURGE_PROMAX_PATH).file_name()
            && let Some(desc) = content.lines().find(|line| line.starts_with("#!desc="))
        {
            content = content.replacen(desc, &format!("{desc} · FlClash RS 保留域名 REJECT-DROP，忽略 Surge 预匹配和扩展匹配。NO-DROP 和 HTTP 拒绝按普通 REJECT 处理。"), 1);
        }
        let relative = path.strip_prefix(&source).map_err(|e| e.to_string())?;
        let target = root.join("modules/flclash-rs").join(relative);
        let content = if path.ends_with(super::firewall_sync::HELPER_SURGE_FILE)
            && content.contains("#!arguments=DNSMode:")
        {
            let [unified, vendor, retired] = super::firewall_sync::flclash_helpers(root, &content)?;
            modules.push((
                target.with_file_name(super::firewall_sync::VENDOR_RS),
                vendor,
            ));
            modules.push((
                target.with_file_name(super::firewall_sync::RETIRED_RS),
                retired,
            ));
            unified
        } else {
            content
        };
        excluded.extend(
            content
                .lines()
                .filter_map(mitm_hosts)
                .flatten()
                .filter_map(exclusion_tail),
        );
        modules.push((target, content));
    }
    let mut expected = std::collections::BTreeSet::new();
    for (target, content) in modules {
        let rendered = flclash_module(&content, &excluded);
        if target.file_name() == Path::new(VIDEO_OUTPUT).file_name() {
            crate::merge_bundles::verify_video_defaults(&rendered)?;
        }
        if !write {
            use crate::url_rewriter::semantic_content_for_path_pub as semantic;
            let published = crate::filesystem::read_public_bounded(root, &target, 8 * 1024 * 1024)?;
            if semantic(&target, &published) != semantic(&target, &rendered) {
                return Err(format!("stale FlClash RS module: {}", target.display()));
            }
            expected.insert(target);
            continue;
        }
        std::fs::create_dir_all(target.parent().ok_or("missing module directory")?)
            .map_err(|e| e.to_string())?;
        if !crate::safe_write_file_internal(&target, &rendered, true) {
            return Err(format!("cannot publish {}", target.display()));
        }
    }
    if !write && !expected.is_empty() {
        for entry in walkdir::WalkDir::new(root.join("modules/flclash-rs")) {
            let entry = entry.map_err(|e| e.to_string())?;
            if !entry.file_type().is_dir() && !expected.contains(entry.path()) {
                return Err(format!(
                    "unexpected FlClash RS output: {}",
                    entry.path().display()
                ));
            }
        }
    }
    Ok(())
}

#[test]
fn sensitive_services_are_protected_in_partial_rs_exports() {
    let hosts = "hostname = %APPEND% api.IBKR.com.:8443, *.mch.weixin.qq.com, va?lt.bitwarden.eu:0, api*.bitwarden.com, *.login.gov, login.gov, notsecure.login.gov, telemetry.bitwarden.eu, api.ibkr.com.test\n";
    assert_eq!(
        flclash_module(hosts, &Default::default()),
        "hostname = %APPEND% login.gov, notsecure.login.gov, telemetry.bitwarden.eu, api.ibkr.com.test\n"
    );
}

#[test]
fn bank_apps_stay_out_of_rs_mitm_with_or_without_helper() {
    let exclusions = crate::promax::safety::login_mitm_exclusions()
        .filter_map(|host| exclusion_tail(&host))
        .collect();
    let row = "hostname = %APPEND% -creditcardapp.bankcomm.cn:0, *.bankcomm.cn, creditcardapp.bankcomm.com, mobilepaas.abchina.com.cn:441, zjmbank.js96008.com:8090, ads.bankcomm.cn, bankcomm.cn, notzjmbank.js96008.com\n";
    for excluded in [&Default::default(), &exclusions] {
        assert_eq!(
            flclash_module(row, excluded),
            "hostname = %APPEND% ads.bankcomm.cn, bankcomm.cn, notzjmbank.js96008.com\n"
        );
    }
}

#[test]
fn turnstile_is_excluded_in_rs_even_without_helper_or_negative_host_support() {
    let exclusions = crate::promax::safety::login_mitm_exclusions()
        .filter_map(|host| exclusion_tail(&host))
        .collect();
    let row = "hostname = %APPEND% *.cloudflare.com:443, challenges.cloudflare.com, ch?llenges.cloudflare.com, cloudflare.com, telemetry.cloudflare.com, not-challenges.cloudflare.com, challenges.cloudflare.com.test\n";
    for excluded in [&Default::default(), &exclusions] {
        assert_eq!(
            flclash_module(row, excluded),
            "hostname = %APPEND% cloudflare.com, telemetry.cloudflare.com, not-challenges.cloudflare.com, challenges.cloudflare.com.test\n"
        );
    }
}

#[test]
fn flclash_never_intercepts_negative_hosts_or_overlapping_globs() {
    let exclusions = ["login.example.org", ".private.test"]
        .map(String::from)
        .into();
    let source = "#!desc=(MITM=4)\n[MITM]\nhostname = %INSERT% -login.example.org, *.example.org, api.private.test:443, allowed.test\n";
    assert_eq!(
        flclash_module(source, &exclusions),
        "#!desc=(MITM=1)\n[MITM]\nhostname = %APPEND% allowed.test\n"
    );
    assert_eq!(
        flclash_module("hostname = %insert% -dns.alidns.com\n", &exclusions),
        ""
    );
}

pub fn sync_shadowrocket_variants(root: &Path) -> Result<usize, String> {
    visit_shadowrocket_conversions(root, |target, converted| {
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|error| {
                format!(
                    "cannot create Shadowrocket output directory {}: {error}",
                    parent.display()
                )
            })?;
        }
        if !crate::safe_write_file_internal(target, converted, true) {
            return Err(format!("cannot publish {}", target.display()));
        }
        Ok(())
    })
}

fn visit_shadowrocket_conversions(
    root: &Path,
    mut visit: impl FnMut(&Path, &str) -> Result<(), String>,
) -> Result<usize, String> {
    let source = root.join("modules/surge");
    let mut count = 0;
    for entry in walkdir::WalkDir::new(&source) {
        let entry =
            entry.map_err(|error| format!("cannot traverse Surge module sources: {error}"))?;
        if !entry.file_type().is_file()
            || entry.path().extension().and_then(|value| value.to_str()) != Some("sgmodule")
        {
            continue;
        }
        let relative = entry
            .path()
            .strip_prefix(&source)
            .map_err(|error| error.to_string())?;
        if relative
            .components()
            .any(|part| part.as_os_str() == "github")
            || entry.path().ends_with(VIDEO_OUTPUT)
            || relative == Path::new("amplify_nexus/🍎 Apple服务增强合集.sgmodule")
            || relative.parent() == Some(Path::new("head_expanse"))
                && relative
                    .file_name()
                    .and_then(|file| file.to_str())
                    .is_some_and(|file| {
                        matches!(
                            file,
                            super::firewall_sync::ALIDNS_SURGE_FILE
                                | super::firewall_sync::HELPER_SURGE_FILE
                        )
                    })
        {
            continue;
        }
        let mut target = root.join("modules/shadowrocket").join(relative);
        target.set_extension("module");
        let content = std::fs::read_to_string(entry.path())
            .map_err(|error| format!("cannot read {}: {error}", entry.path().display()))?;
        let converted = crate::promax::artifact::convert_surge_to_shadowrocket(&content);
        let errors = crate::promax::validation::validate_shadowrocket_module(&converted);
        if !errors.is_empty() {
            let diagnostics = errors
                .iter()
                .take(3)
                .map(|error| format!("line {} {}", error.line, error.code))
                .collect::<Vec<_>>()
                .join("; ");
            return Err(format!(
                "Shadowrocket conversion failed validation for {}: {diagnostics}",
                entry.path().display(),
            ));
        }
        visit(&target, &converted)?;
        count += 1;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    const ADBLOCK_SURGE_FIXTURE: &str = concat!(
        "#!name = Biliverse ADBlock\n#!version = 0.7.5\n[Map Local]\n",
        r#"^https:\/\/(?:biliverse\.github\.io|app\.bilibili\.com)\/api\/ADBlock(?:\?.*)?$ data-type=file data="https://github.com/Biliverse/ADBlock/releases/download/v0.7.5/BiliBili.ADBlock.boxjs.json" status-code=200 header="Content-Type:application/json; charset=utf-8|Cache-Control:no-store|X-PreferencePanes-Version:0.7.5""#,
        "\n[Script]\nADBlock.handler = type=http-response, pattern=^https://app\\.bilibili\\.com/feed, script-path=https://example.test/ads.js\n",
    );
    const ADBLOCK_SHADOWROCKET_FIXTURE: &str = concat!(
        "#!name = Biliverse ADBlock\n#!version = 0.7.5\n[Script]\n",
        r#"PreferencePanes.Config.ADBlock = type=http-request, pattern=^https:\/\/(?:biliverse\.github\.io|app\.bilibili\.com)\/api\/ADBlock(?:\?.*)?$, script-path=https://github.com/Biliverse/ADBlock/releases/download/v0.7.5/config.bundle.js"#,
        "\nADBlock.handler = type=http-response, pattern=^https://app\\.bilibili\\.com/feed, script-path=https://example.test/ads.js\n",
    );

    #[test]
    fn video_pane_rejects_mismatched_versions_and_unreviewed_endpoints() {
        assert!(
            super::bilibili_adblock_panes(ADBLOCK_SURGE_FIXTURE, None)
                .unwrap()
                .1
                .is_none()
        );
        let broken_rocket = [
            ADBLOCK_SHADOWROCKET_FIXTURE.replacen("version = 0.7.5", "version = 0.7.6", 1),
            ADBLOCK_SHADOWROCKET_FIXTURE.replace("https://github.com/", "https://example.test/"),
            ADBLOCK_SHADOWROCKET_FIXTURE.replace(r"\/api\/ADBlock", r"\/api\/.*"),
            ADBLOCK_SHADOWROCKET_FIXTURE.replace("[Script]", "[Rule]"),
        ];
        for broken in broken_rocket {
            assert!(super::bilibili_adblock_panes(ADBLOCK_SURGE_FIXTURE, Some(&broken)).is_err());
        }
        let broken_surge = ADBLOCK_SURGE_FIXTURE.replace(
            "X-PreferencePanes-Version:0.7.5",
            "X-PreferencePanes-Version:0.7.4",
        );
        assert!(
            super::bilibili_adblock_panes(&broken_surge, Some(ADBLOCK_SHADOWROCKET_FIXTURE))
                .is_err()
        );
    }

    #[test]
    #[ignore = "downloads public video, subtitle and panel sources into a temporary directory"]
    fn live_template_module_defaults() {
        let root = temporary_root("public-defaults");
        let local = root.join("modules/source/local");
        std::fs::create_dir_all(&local).unwrap();
        for name in [
            super::core_tools::STORE.0,
            super::core_tools::HUB.0,
            super::BILI_ADBLOCK_FILE,
        ] {
            std::fs::copy(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../modules/source/local")
                    .join(name),
                local.join(name),
            )
            .unwrap();
        }
        let downloader = super::downloader();
        super::merge_subtitles(&root, &downloader).unwrap();
        super::merge_video(&root, &downloader).unwrap();
        let path = root.join(super::VIDEO_OUTPUT);
        let video = std::fs::read_to_string(&path).unwrap();
        crate::url_rewriter::validate_channel(&path, &video).unwrap();
        assert!(video.contains("HubSource:Raw,BiliMode:Eco,"));
        let eco = crate::url_rewriter::surge_options::project(&video, false, true);
        assert!(!eco.contains("/upgcxcode"));
        assert!(eco.contains("ADBlock.boxjs.json"));
        crate::url_rewriter::copy_github_variants(root.to_str().unwrap()).unwrap();
        super::flclash_variants(&root, true).unwrap();
        super::flclash_variants(&root, false).unwrap();
        let rs = std::fs::read_to_string(
            root.join("modules/flclash-rs/amplify_nexus/github")
                .join(path.file_name().unwrap()),
        )
        .unwrap();
        assert!(rs.contains("ADBlock.boxjs.json"));
        assert!(!rs.contains("BiliMode") && !rs.contains("/upgcxcode"));
        assert_eq!(
            rs.matches("script-path=").count(),
            eco.matches("script-path=").count()
        );
        super::merge_devtools(&root, &downloader, &[]).unwrap();
        super::sync_shadowrocket_variants(&root).unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    fn check_redirect_scope(module: &str) {
        let matcher = |name: &str| {
            let line = module.lines().find(|line| line.contains(name)).unwrap();
            let pattern = line
                .split_once("pattern=")
                .unwrap()
                .1
                .split(',')
                .next()
                .unwrap();
            regex::Regex::new(&pattern.replace(r"\/", "/")).unwrap()
        };
        let pcdn = matcher("Redirect.PCDN.upgcxcode.");
        let cdn = matcher("Redirect.CDN.upgcxcode.");
        for node in [
            "192.0.2.7",
            "[2001:db8::1]",
            "xy1.mcdn.bilivideo.cn",
            "edge.bilivideo.com",
            "node.szbdyd.com",
            "edge.mountaintoys.cn",
        ] {
            assert!(
                pcdn.is_match(&format!("http://{node}:4480/upgcxcode/test.m4s")),
                "{node}"
            );
        }
        assert!(cdn.is_match("https://upos-sz-mirror.bilivideo.com:4483/upgcxcode/test"));
        for other in [
            "https://api.mch.weixin.qq.com:4480/upgcxcode/test",
            "http://auth.bank.example:4480/upgcxcode/test",
            "http://192.0.2.1:4480/giftPanel/test",
            "https://edge.bilivideo.com.example:4480/upgcxcode/test",
            "https://secure.login.gov/?next=http://192.0.2.1:4480/upgcxcode/test",
            "https://secure.login.gov/edge.bilivideo.com/upgcxcode/test",
        ] {
            assert!(!pcdn.is_match(other) && !cdn.is_match(other), "{other}");
        }
    }

    fn check_bangumi_play_scope(module: &str) {
        let mut hooks = module
            .lines()
            .filter(|line| line.contains("BiliBili.Global.bangumi.play.html"));
        let hook = hooks.next().unwrap();
        assert!(hooks.next().is_none());
        let (_, pattern) = hook.split_once("pattern=").unwrap();
        let pattern = pattern.split(',').next().unwrap().replace(r"\/", "/");
        let re = regex::Regex::new(&pattern).unwrap();
        for (path, expected) in [
            ("ss1", true),
            ("ep123?from=fixture", true),
            ("ss1/", true),
            ("ep123/subpath", true),
            ("ep123garbage", false),
            ("ss1.json", false),
            ("ep", false),
            ("xep123", false),
        ] {
            assert_eq!(
                re.is_match(&format!("https://www.bilibili.com/bangumi/play/{path}")),
                expected,
                "{path}"
            );
        }
        assert!(
            !re.is_match("https://api.live.bilibili.com/xlive/web-room/v1/giftPanel/giftConfig")
        );
    }

    fn check_main_list_scope(module: &str, enabled: bool) {
        let mut hooks = module
            .lines()
            .filter(|line| line.contains("bilibili.helper.mainList "));
        if !enabled {
            assert!(hooks.next().is_none());
            return;
        }
        let hook = hooks.next().unwrap();
        assert!(hooks.next().is_none());
        assert!(hook.contains("requires-body=1,binary-body-mode=1,"));
        assert!(!hook.contains("max-size=-1"));
        let (_, pattern) = hook.split_once("pattern=").unwrap();
        let pattern = pattern.split(',').next().unwrap().replace(r"\/", "/");
        let re = regex::Regex::new(&pattern).unwrap();
        let rpc = "https://grpc.biliapi.net/bilibili.main.community.reply.v1.Reply/MainList";
        for tail in ["", "?page=2", "#fixture"] {
            assert!(re.is_match(&format!("{rpc}{tail}")));
        }
        for tail in ["Extra", "/DetailList", ".json"] {
            assert!(!re.is_match(&format!("{rpc}{tail}")));
        }
        assert!(!re.is_match(&rpc.replace("grpc.", "other.")));
        assert!(
            !re.is_match("https://api.live.bilibili.com/xlive/web-room/v1/giftPanel/giftConfig")
        );
    }

    #[test]
    fn published_video_leaves_segments_and_ad_responses_to_their_owners() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for client in ["surge", "surge-mirror", "flclash-rs"] {
            let original = root.join(super::VIDEO_OUTPUT);
            let path = match client {
                "surge" => original,
                "surge-mirror" => original
                    .with_file_name("github")
                    .join(original.file_name().unwrap()),
                _ => root
                    .join("modules/flclash-rs/amplify_nexus/github")
                    .join(original.file_name().unwrap()),
            };
            let published = std::fs::read_to_string(path).unwrap();
            let cdn = client == "surge";
            if client != "flclash-rs" {
                assert!(published.contains("HubSource:Raw,BiliMode:Eco,"));
                let classic = crate::url_rewriter::surge_options::project(&published, cdn, false);
                check_redirect_scope(&classic);
                let eco = crate::url_rewriter::surge_options::project(&published, cdn, true);
                assert!(
                    classic.matches("script-path=").count() > eco.matches("script-path=").count()
                );
            }
            let projected = crate::url_rewriter::surge_options::project(&published, cdn, true);
            for eco in [true, false] {
                let view = crate::url_rewriter::surge_options::project(&published, cdn, eco);
                check_bangumi_play_scope(&view);
                check_main_list_scope(&view, !eco && client != "flclash-rs");
            }
            let video = projected
                .lines()
                .filter(|l| !l.starts_with("# "))
                .collect::<String>();
            for fragment in [
                "bilivideo.",
                "mirrorakam",
                "BiliBili.Redirect.",
                "bilibili.helper.",
                "/upgcxcode",
            ] {
                assert!(!video.contains(fragment), "{client}: {fragment}");
            }
            for feature in [
                "BiliBili.Global.",
                "Biliverse.Enhanced.",
                "x-bili-network-bin",
                "ADBlock.boxjs.json",
                "youtube.response",
            ] {
                assert!(video.contains(feature), "{client}: {feature}");
            }
        }
    }

    #[test]
    fn published_module_controls_match_active_placeholders() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../modules");
        let tokens = regex::Regex::new(r"\{\{\{([^{}\r\n]+)\}\}\}").unwrap();
        for client in ["surge", "shadowrocket"] {
            for entry in walkdir::WalkDir::new(root.join(client)) {
                let entry = entry.unwrap();
                let path = entry.path();
                if !matches!(
                    path.extension().and_then(|ext| ext.to_str()),
                    Some("sgmodule" | "module")
                ) {
                    continue;
                }
                let content = std::fs::read_to_string(path).unwrap();
                if !content.contains("{{{") && !content.contains("#!arguments") {
                    continue;
                }
                let metadata = crate::merge_bundles::module_metadata_pub(&content);
                let mut declared = std::collections::BTreeSet::new();
                if let Some(args) = metadata.get("arguments") {
                    for arg in crate::smart_cleanup::split_script_parameters(args) {
                        let key = arg.split_once(':').unwrap().0.trim();
                        assert!(
                            declared.insert(key),
                            "duplicate {key} in {}",
                            path.display()
                        );
                    }
                }
                let used = content
                    .lines()
                    .map(str::trim_start)
                    .filter(|line| !line.starts_with('#') || line.starts_with("#!REQUIREMENT "))
                    .flat_map(|line| tokens.captures_iter(line))
                    .map(|captures| captures.get(1).unwrap().as_str())
                    .filter(|name| !(client == "surge" && *name == "GATEWAY_ADDRESS"))
                    .collect::<std::collections::BTreeSet<_>>();
                assert_eq!(declared, used, "{}", path.display());
            }
        }
    }

    #[test]
    fn published_video_and_tools_still_use_the_configured_defaults() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let video = std::fs::read_to_string(root.join(super::VIDEO_OUTPUT)).unwrap();
        for name in [super::VIDEO_OUTPUT, super::VIDEO_SHADOWROCKET_OUTPUT] {
            let path = root.join(name);
            let mirror = path
                .parent()
                .unwrap()
                .join("github")
                .join(path.file_name().unwrap());
            for artifact in [path, mirror] {
                crate::merge_bundles::verify_video_defaults(
                    &std::fs::read_to_string(artifact).unwrap(),
                )
                .unwrap();
            }
        }
        let flclash = root
            .join("modules/flclash-rs/amplify_nexus/github")
            .join(Path::new(super::VIDEO_OUTPUT).file_name().unwrap());
        crate::merge_bundles::verify_video_defaults(&std::fs::read_to_string(flclash).unwrap())
            .unwrap();
        let tools = std::fs::read_to_string(root.join(super::DEVTOOLS_OUTPUT)).unwrap();
        crate::merge_bundles::verify_tool_defaults(&tools).unwrap();
        assert!(
            crate::merge_bundles::verify_tool_defaults(&tools.replacen("&DNS={{{DNS}}}", "", 1))
                .is_err()
        );
        for alias in ["香港", "⛵️ HK-MO-TW", "⛵ HK-MO-TW · Auto", "⛵  HK-MO-TW"] {
            assert!(
                crate::merge_bundles::verify_video_defaults(&video.replace("⛵ HK-MO-TW", alias))
                    .is_err()
            );
        }
        let duplicated = tools.replace(
            "sync:\"# Sub-Store Sync\"",
            "sync:\"# Sub-Store Sync\",sync:\"# Sub-Store Sync\"",
        );
        assert!(crate::merge_bundles::verify_tool_defaults(&duplicated).is_err());
        let active_produce = tools.replace(
            "produce:\"# Sub-Store Produce\"",
            "produce:Sub-Store Produce",
        );
        assert!(crate::merge_bundles::verify_tool_defaults(&active_produce).is_err());
        let ignore_notify = tools.replace(
            "sync_success_notify={{{sync_success_notify}}}",
            "sync_success_notify=true",
        );
        assert!(crate::merge_bundles::verify_tool_defaults(&ignore_notify).is_err());
        let ignore_manual = tools.replace(
            "update-interval={{{UPDATE-INTERVAL}}}",
            "update-interval=30",
        );
        assert!(crate::merge_bundles::verify_tool_defaults(&ignore_manual).is_err());
        for key in ["屏蔽Shorts按钮", "字幕翻译语言", "启用调试模式"] {
            assert!(
                crate::merge_bundles::verify_video_defaults(&video.replace(key, "上游改名"))
                    .is_err()
            );
        }
    }

    #[test]
    fn video_bundle_keeps_media_features_separate_from_adblock_inputs() {
        let root = temporary_root("video-bundle");
        let source = |label: &str, content: &str| SourceInput {
            label: label.into(),
            url: "https://example.test/source.sgmodule".into(),
            content: content.into(),
        };
        super::publish_video_sources(
            &root,
            vec![
                source("Enhanced", concat!(
                    "#!name=Enhanced\n#!arguments = Storage:\"PersistentStore\"\n",
                    "[General]\nforce-http-engine-hosts = %APPEND% bili.example.test:80, *:8082\n",
                    "[Rule]\nDOMAIN,bili.example.test,DIRECT\n",
                    "[Script]\nBili = type=http-request,pattern=^https://bili.example.test/,script-path=https://example.test/bili.js,argument=Storage={{{Storage}}}\n",
                        "[MITM]\nhostname = %APPEND% bili.example.test, accounts.google.com\n",
                )),
                source("Redirect", concat!(
                    "#!name=Edge\n#!arguments=Edge:media.example.test\n",
                    "[General]\nforce-http-engine-hosts = %APPEND% media.example.test:80\n",
                    "[URL Rewrite]\n^https://media.example.test/new/ https://{{{Edge}}}/ 302\n",
                    "[Script]\nMoved = type=http-request,pattern=^https://media.example.test/,script-path=https://raw.githubusercontent.com/owner/repo/main/new.js\n",
                    "BiliBili.Redirect.PCDN.upgcxcode.m4s = type=http-request,pattern=^https?:\\/\\/(.+):4480\\/upgcxcode\\/,script-path=https://example.test/pcdn.js\n",
                    "BiliBili.Redirect.CDN.upgcxcode.m4s = type=http-request,pattern=^https?:\\/\\/.+\\.bilivideo\\.com(?::(?:80|443|4483))?\\/upgcxcode\\/,script-path=https://example.test/cdn.js\n",
                    "[MITM]\nhostname = %APPEND% media.example.test, bili.example.test\n",
                )),
                source("Helper", concat!(
                    "#!name=Helper\n[Header Rewrite]\nhttp-request ^https://bili.example.test/ header-del x-test\n",
                    "[Script]\nRenamed = type=http-response,pattern=^https://bili.example.test/,script-path=https://example.test/renamed.js\n",
                    "bilibili.helper.mainList = type=http-response,pattern=^https:\\/\\/grpc\\.biliapi\\.net\\/bilibili\\.main\\.community\\.reply\\.v1\\.Reply\\/MainList,requires-body=1,binary-body-mode=1,max-size=-1,script-path=https://example.test/reply.js\n",
                )),
                source("Global", "#!name=Global\n#!arguments = Storage:\"PersistentStore\", ForceHost : \"1\",Locales:\"CHN,HKG,TWN\",Proxies.CHN:old,Proxies.HKG:old,Proxies.MAC:old,Proxies.TWN:old\n[Script]\nBiliBili.Global.bangumi.play.html = type=http-request,pattern=^https?:\\/\\/www\\.bilibili\\.com\\/bangumi\\/play\\/(ss|ep)\\d+\\/?,script-path=https://example.test/request.js\nGlobal = type=http-request,pattern=^https://global.example.test/,script-path=https://example.test/global.js,argument=ForceHost={{{ForceHost}}}&Storage={{{Storage}}}&Locales={{{Locales}}}&Proxies.CHN={{{Proxies.CHN}}}&Proxies.HKG={{{Proxies.HKG}}}&Proxies.MAC={{{Proxies.MAC}}}&Proxies.TWN={{{Proxies.TWN}}}\n[MITM]\nhostname = %APPEND% global.example.test\n"),
            ],
            source("YouTube", concat!(
                "#!name=YouTube\n#!arguments=Language:off,屏蔽上传按钮:true,屏蔽选段按钮:true,屏蔽Shorts按钮:true,字幕翻译语言:\"ja\",启用调试模式:true\n",
                "[Rule]\nDOMAIN,yt-ads.example.test,REJECT\n",
                "[Script]\nYT = type=http-request,pattern=^https://youtubei.googleapis.com/,script-path=https://example.test/yt.js,argument=\"{{{屏蔽上传按钮}}},{{{屏蔽选段按钮}}},{{{屏蔽Shorts按钮}}},{{{字幕翻译语言}}},{{{启用调试模式}}}\"\n",
                "YT Video = type=http-request,pattern=^https://.+\\.googlevideo\\.com/,script-path=https://example.test/video.js\n",
                "[MITM]\nhostname = %APPEND% *.googlevideo.com, youtubei.googleapis.com\n",
            )),
            super::bilibili_adblock_panes(ADBLOCK_SURGE_FIXTURE, Some(ADBLOCK_SHADOWROCKET_FIXTURE))
                .unwrap(),
        ).unwrap();
        let combined = std::fs::read_to_string(root.join(super::VIDEO_OUTPUT)).unwrap();
        crate::url_rewriter::validate_channel(&root.join(super::VIDEO_OUTPUT), &combined).unwrap();
        for cdn in [false, true] {
            let project = |eco| crate::url_rewriter::surge_options::project(&combined, cdn, eco);
            let classic = project(false);
            let eco = project(true);
            check_main_list_scope(&classic, true);
            check_main_list_scope(&eco, false);
            for item in ["media.example.test", "Edge:", "/new.js", "/renamed.js"] {
                assert!(classic.contains(item), "Classic lost {item}");
                assert!(!eco.contains(item), "Eco leaked {item}");
            }
            assert!(eco.contains("bili.example.test:80") && eco.contains("header-del x-test"));
            assert!(
                eco.lines()
                    .any(|l| l.starts_with("hostname = ") && l.contains("bili.example.test"))
            );
            assert_eq!(classic.matches("/new.js").count(), 1);
            assert_eq!(classic.contains("cdn.jsdelivr.net/gh/owner/repo"), cdn);
        }
        let rocket_path = root.join(super::VIDEO_SHADOWROCKET_OUTPUT);
        let rocket = std::fs::read_to_string(&rocket_path).unwrap();
        let bili = std::fs::read_to_string(root.join(super::BILIBILI_BUILD_SOURCE)).unwrap();
        let ads = std::fs::read_to_string(root.join(super::YOUTUBE_BUILD_SOURCE)).unwrap();
        assert!(
            combined.contains("bili.example.test") && combined.contains("youtubei.googleapis.com")
        );
        check_redirect_scope(&combined);
        check_redirect_scope(&bili);
        check_bangumi_play_scope(&combined);
        assert!(combined.contains("Enhanced.Storage:\"Argument\""));
        assert!(combined.contains(",Storage:\"Argument\""));
        assert!(combined.contains("argument=Storage={{{Enhanced.Storage}}}"));
        assert!(combined.contains("屏蔽上传按钮:false,屏蔽选段按钮:false,屏蔽Shorts按钮:false"));
        for output in [&combined, &rocket, &bili] {
            assert!(output.contains("ForceHost:\"2\""));
            assert!(!output.contains("ForceHost:\"1\""));
        }
        assert!(combined.contains("字幕翻译语言:off,启用调试模式:false"));
        assert!(rocket.contains("字幕翻译语言:off,启用调试模式:false"));
        assert!(combined.contains("force-http-engine-hosts = %APPEND% bili.example.test:80"));
        assert!(!combined.contains("*:8082"));
        assert!(!combined.contains("accounts.google.com"));
        assert!(!combined.contains("[Rule]") && !combined.contains("googlevideo"));
        assert!(!bili.contains("youtubei.googleapis.com"));
        assert!(ads.contains("yt-ads.example.test") && ads.contains("*.googlevideo.com"));
        assert!(!ads.contains("bili.example.test"));
        let pane_pattern = r"^https:\/\/app\.bilibili\.com\/api\/ADBlock(?:\?.*)?$";
        assert_eq!(combined.matches(pane_pattern).count(), 1);
        assert_eq!(rocket.matches(pane_pattern).count(), 1);
        assert!(combined.contains("X-PreferencePanes-Version:0.7.5"));
        assert!(!combined.contains("PreferencePanes.Config.ADBlock"));
        assert!(
            rocket.contains("PreferencePanes.Config.ADBlock")
                && rocket.contains("/v0.7.5/config.bundle.js")
        );
        assert!(!rocket.contains("BiliBili.ADBlock.boxjs.json"));
        for output in [&combined, &rocket] {
            assert!(!output.contains("ADBlock.handler"));
            assert!(!output.contains("biliverse.github.io"));
        }
        assert!(!bili.contains("/api\\/ADBlock"));
        assert_eq!(sync_shadowrocket_variants(&root).unwrap(), 0);
        assert_eq!(std::fs::read_to_string(rocket_path).unwrap(), rocket);
        let _ = std::fs::remove_dir_all(root);
    }

    use super::{
        RemoteSource, custom_sources_from_batch, harden_apple_content, harden_youtube_content,
        publish_bundle, publish_devtools_sources, sources_from_batch, strip_rule_section,
        sync_shadowrocket_variants, valid_module,
    };
    use crate::merge_bundles::{MergeBundleRequest, SourceInput};
    use crate::pipeline::custom_sources::{CustomSource, SourceCategory};
    use crate::promax::source::{DownloadBatch, DownloadFailure};
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};

    #[test]
    fn flclash_never_requires_helper_to_protect_game_hosts() {
        let root = temporary_root("flclash-exclusions");
        let dir = root.join("modules/surge/test/github");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("test.sgmodule"), "[MITM]\nhostname = %APPEND% *.com, anticheatexpert.com, test.anticheatexpert.com:443, *.hypergryph.net, ok.test\n").unwrap();
        super::flclash_variants(&root, true).unwrap();
        let out = root.join("modules/flclash-rs/test/github/test.sgmodule");
        assert_eq!(
            std::fs::read_to_string(&out).unwrap(),
            "[MITM]\nhostname = %APPEND% ok.test\n"
        );
        std::fs::write(out, "[MITM]\nhostname = *.hypergryph.com\n").unwrap();
        assert!(super::flclash_variants(&root, false).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    fn temporary_root(label: &str) -> PathBuf {
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "script-hub-functional-{label}-{}-{timestamp}",
            std::process::id()
        ));
        std::fs::create_dir(&root).unwrap();
        root
    }

    fn request(root: &Path, op: &str, content: &str) -> MergeBundleRequest {
        serde_json::from_value(serde_json::json!({
            "op": op,
            "output_path": root.join("bundle.sgmodule"),
            "header_meta": {"name": "fixture"},
            "sources": [{"label": "fixture", "url": "https://example.test/source", "content": content}],
            "youtube_adblock_output": (op == "youtube_merge").then(|| root.join("adblock.sgmodule"))
        })).unwrap()
    }

    #[test]
    #[ignore = "downloads official Apple modules into a temporary test directory"]
    fn live_apple_sources_publish_only_reviewed_features() {
        let root = temporary_root("apple-live");
        let downloader = super::downloader();
        let surge = super::fetch_sources(&downloader, super::APPLE).unwrap();
        let rocket = super::fetch_sources(&downloader, super::APPLE_SHADOWROCKET).unwrap();
        super::publish_apple_surge(&root, surge).unwrap();
        super::publish_apple_shadowrocket(&root, &rocket).unwrap();
        for name in [super::APPLE_OUTPUT, super::apple_shadowrocket::TV_OUTPUT] {
            let content = std::fs::read_to_string(root.join(name)).unwrap();
            assert_eq!(
                content
                    .matches("script-path=https://github.com/NSRingo/TVKit/releases/download/")
                    .count(),
                3
            );
            assert!(!content.contains("[Rule]"));
            assert!(content.contains(r#"Storage:"Argument""#));
            assert!(content.contains(r#"Locale.Default:"AUTO""#));
            assert!(content.contains("isWorkaroundSSLPinning:false"));
            assert_eq!(
                content
                    .matches(&crate::pipeline::apple_defaults::tv_bindings())
                    .count(),
                3
            );
            if name == super::APPLE_OUTPUT {
                assert!(content.contains(r#"CountryCode:"AUTO",NewsPlusUser:false"#));
            }
            assert!(!content.contains("[Map Local]"));
            assert!(!content.contains("PreferencePanes"));
            assert!(!content.contains(", nsringo.github.io"));
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn apple_refresh_removes_upstream_routing_and_restores_native_weather_defaults() {
        let root = temporary_root("apple-refresh");
        let original =
            include_str!("../../../../modules/surge/amplify_nexus/🍎 Apple服务增强合集.sgmodule");
        let content = original
            .replace(r#"CountryCode:"AUTO""#, r#"CountryCode:"US""#)
            .replace("NewsPlusUser:false", "NewsPlusUser:true")
            .replace(r#"Storage:"Argument""#, r#"Storage:"PersistentStore""#)
            .replace(
                "isWorkaroundSSLPinning:false",
                "isWorkaroundSSLPinning:true",
            )
            .replace(
                "Weather.Provider:\"WeatherKit\"",
                "Weather.Provider:\"ColorfulClouds\"",
            );
        let content = format!("{content}\n[Rule]\nDOMAIN,account.apple.com,REJECT\n");
        super::publish_apple_surge(
            &root,
            vec![crate::merge_bundles::SourceInput {
                label: "fixture".into(),
                url: "https://example.test/apple.sgmodule".into(),
                content,
            }],
        )
        .unwrap();
        let refreshed = std::fs::read_to_string(root.join(super::APPLE_OUTPUT)).unwrap();
        assert!(!refreshed.contains("[Rule]"));
        assert!(refreshed.contains("Weather.Provider:\"WeatherKit\""));
        assert!(refreshed.contains("isWorkaroundSSLPinning:false"));
        assert!(refreshed.contains(r#"CountryCode:"AUTO""#));
        assert!(refreshed.contains("NewsPlusUser:false"));
        assert!(refreshed.contains(r#"Storage:"Argument""#));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn postprocessing_failure_preserves_published_bundles() {
        for op in ["upstream_merge", "youtube_merge"] {
            let root = temporary_root(op);
            let old = "#!name=previous validated publication\n";
            for name in ["bundle.sgmodule", "adblock.sgmodule"] {
                std::fs::write(root.join(name), old).unwrap();
            }
            let input = "#!name=upstream\n[Rule]\nDOMAIN,example.test,DIRECT\n";
            let transform = if op == "youtube_merge" {
                harden_youtube_content
            } else {
                harden_apple_content
            };
            let result = publish_bundle(&root, request(&root, op, input), Some(transform));
            assert!(result.is_err());
            for name in ["bundle.sgmodule", "adblock.sgmodule"] {
                assert_eq!(std::fs::read_to_string(root.join(name)).unwrap(), old);
            }
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn invalid_youtube_secondary_output_preserves_both_publications() {
        let root = temporary_root("invalid-youtube");
        let old = "#!name=previous validated publication\n";
        for name in ["bundle.sgmodule", "adblock.sgmodule"] {
            std::fs::write(root.join(name), old).unwrap();
        }
        let input = "#!name=upstream\n[Map Local]\nNOT_A_VALID_MAP_LOCAL\n[MITM]\nhostname = %APPEND% youtubei.googleapis.com\n";
        let result = publish_bundle(
            &root,
            request(&root, "youtube_merge", input),
            Some(harden_youtube_content),
        );
        assert!(result.is_err());
        for name in ["bundle.sgmodule", "adblock.sgmodule"] {
            assert_eq!(std::fs::read_to_string(root.join(name)).unwrap(), old);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn secondary_publication_io_failure_rolls_back_the_primary() {
        let root = temporary_root("youtube-rollback");
        let old = "#!name=previous validated publication\n";
        std::fs::write(root.join("bundle.sgmodule"), old).unwrap();
        std::fs::write(root.join("blocked"), "not a directory").unwrap();
        let input = "#!name=upstream\n[MITM]\nhostname = %APPEND% youtubei.googleapis.com\n";
        let mut request = request(&root, "youtube_merge", input);
        request.youtube_adblock_output = Some(
            root.join("blocked/adblock.sgmodule")
                .to_string_lossy()
                .to_string(),
        );
        assert!(publish_bundle(&root, request, Some(harden_youtube_content)).is_err());
        assert_eq!(
            std::fs::read_to_string(root.join("bundle.sgmodule")).unwrap(),
            old
        );
        assert_eq!(
            std::fs::read_to_string(root.join("blocked")).unwrap(),
            "not a directory"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn successful_bundle_staging_preserves_rules_and_quarantine() {
        let root = temporary_root("preserved-source");
        std::fs::write(
            root.join("bundle.sgmodule"),
            "#!name=old\n[Rule]\nDOMAIN,preserved.example,REJECT\n",
        )
        .unwrap();
        let quarantine = root.join("rulesets/AdBlock/quarantine.json");
        std::fs::create_dir_all(quarantine.parent().unwrap()).unwrap();
        std::fs::write(&quarantine, "existing quarantine report\n").unwrap();
        let input = "#!name=upstream\n[MITM]\nhostname = %APPEND% ads.example\n";
        publish_bundle(&root, request(&root, "promax_source_merge", input), None).unwrap();
        let content = std::fs::read_to_string(root.join("bundle.sgmodule")).unwrap();
        assert!(content.contains("DOMAIN,preserved.example,REJECT"));
        assert!(content.contains("#!name=fixture"));
        assert_eq!(
            std::fs::read_to_string(quarantine).unwrap(),
            "existing quarantine report\n"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn youtube_without_ads_clears_the_previous_adblock_source() {
        let root = temporary_root("empty-youtube-ads");
        std::fs::write(
            root.join("adblock.sgmodule"),
            "#!name=old ads\n[Rule]\nDOMAIN,old-ads.example,REJECT\n",
        )
        .unwrap();
        let input = "#!name=upstream\n[MITM]\nhostname = %APPEND% cdn.example\n";
        publish_bundle(
            &root,
            request(&root, "youtube_merge", input),
            Some(harden_youtube_content),
        )
        .unwrap();
        let adblock = std::fs::read_to_string(root.join("adblock.sgmodule")).unwrap();
        assert!(!adblock.contains("old-ads.example"));
        assert!(crate::promax::validation::validate_surge_module(&adblock).is_empty());
        let functional = std::fs::read_to_string(root.join("bundle.sgmodule")).unwrap();
        assert!(functional.contains("hostname = %APPEND% youtubei.googleapis.com"));
        assert!(!functional.contains("cdn.example"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn missing_surge_source_directory_is_not_a_successful_empty_sync() {
        let root = temporary_root("missing-surge");
        assert!(sync_shadowrocket_variants(&root).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn published_promax_round_trips_through_shadowrocket_sync_offline() {
        let root = temporary_root("published-promax-sync");
        let relative = Path::new(
            "modules/surge/head_expanse/🚫 Universal Ad-Blocking Rules Dependency Component PROMAX (Kali-style).sgmodule",
        );
        let published = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(relative);
        let content = std::fs::read_to_string(&published).unwrap();
        assert!(crate::promax::validation::validate_surge_module(&content).is_empty());
        let source = root.join(relative);
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, &content).unwrap();

        assert_eq!(sync_shadowrocket_variants(&root).unwrap(), 1);
        let converted = std::fs::read_to_string(root.join("modules/shadowrocket/head_expanse/🚫 Universal Ad-Blocking Rules Dependency Component PROMAX (Kali-style).module")).unwrap();
        assert_eq!(
            converted,
            crate::promax::artifact::convert_surge_to_shadowrocket(&content)
        );
        assert!(crate::promax::validation::validate_shadowrocket_module(&converted).is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn shadowrocket_sync_never_overwrites_native_publications() {
        let root = temporary_root("shadowrocket-native-apple");
        let surge = root.join(super::APPLE_OUTPUT);
        let native = root.join(super::apple_shadowrocket::TV_OUTPUT);
        for path in [&surge, &native] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        }
        std::fs::write(surge, "#!name=Surge-only Apple News\n").unwrap();
        std::fs::write(&native, "#!name=Native Apple TV\n").unwrap();
        let surge_doh = root
            .join("modules/surge/head_expanse")
            .join(super::super::firewall_sync::ALIDNS_SURGE_FILE);
        let native_doh =
            root.join("modules/shadowrocket/head_expanse/🔐 AliDNS DoH (Opt-In).module");
        for path in [&surge_doh, &native_doh] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        }
        std::fs::write(surge_doh, "#!name=Surge-only DNS override\n").unwrap();
        std::fs::write(&native_doh, "#!name=Native fallback DNS\n").unwrap();
        let surge_helper = root
            .join("modules/surge/head_expanse")
            .join(super::super::firewall_sync::HELPER_SURGE_FILE);
        let native_helper =
            root.join("modules/shadowrocket/head_expanse/🌟 AdBlock Helper .module");
        std::fs::write(&surge_helper, "[Host]\nRULE-SET:https://example.test/apple.list = server:https://dns.example.test/dns-query\n").unwrap();
        std::fs::write(&native_helper, "#!name=Native Helper\n").unwrap();
        assert_eq!(super::validate_shadowrocket_conversions(&root).unwrap(), 0);
        // The same Surge-only mapping must still fail in a generically converted module.
        let generic = surge_helper.with_file_name("Generic.sgmodule");
        std::fs::copy(&surge_helper, &generic).unwrap();
        let error = super::validate_shadowrocket_conversions(&root).unwrap_err();
        assert!(error.contains("Generic.sgmodule") && error.contains("invalid-host-mapping"));
        std::fs::remove_file(generic).unwrap();
        assert_eq!(sync_shadowrocket_variants(&root).unwrap(), 0);
        assert_eq!(
            std::fs::read_to_string(native_helper).unwrap(),
            "#!name=Native Helper\n"
        );
        assert_eq!(
            std::fs::read_to_string(native).unwrap(),
            "#!name=Native Apple TV\n"
        );
        assert_eq!(
            std::fs::read_to_string(native_doh).unwrap(),
            "#!name=Native fallback DNS\n"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn shadowrocket_sync_validates_converted_promax_with_target_rules() {
        let root = temporary_root("shadowrocket-sync-promax");
        let source_dir = root.join("modules/surge/head_expanse");
        std::fs::create_dir_all(&source_dir).unwrap();
        let source = source_dir.join("PROMAX.sgmodule");
        let valid = "#!name=PROMAX\n#!desc=fixture\n[Rule]\nIP-CIDR,192.0.2.0/24,REJECT,no-resolve\nRULE-SET,https://raw.githubusercontent.com/nowaytouse/script_hub/master/rulesets/AdBlock/AdBlock_Local.list,REJECT,no-resolve\n";
        std::fs::write(&source, valid).unwrap();

        assert_eq!(super::validate_shadowrocket_conversions(&root).unwrap(), 1);
        assert!(!root.join("modules/shadowrocket").exists());
        assert_eq!(sync_shadowrocket_variants(&root).unwrap(), 1);
        let target = root.join("modules/shadowrocket/head_expanse/PROMAX.module");
        let converted = std::fs::read_to_string(&target).unwrap();
        assert!(converted.contains("IP-CIDR,192.0.2.0/24,REJECT,no-resolve"));
        assert!(converted.contains("RULE-SET,https://raw.githubusercontent.com/nowaytouse/script_hub/master/rulesets/AdBlock/AdBlock_Local.list,REJECT,no-resolve"));
        assert!(crate::promax::validation::validate_shadowrocket_module(&converted).is_empty());

        for invalid in [
            "#!name=PROMAX\n[Rule]\nDOMAIN,ads.example,PROXY\n",
            "#!name=PROMAX\n[Rule]\nRULE-SET,https://external.example/ads.list,REJECT,no-resolve\n",
        ] {
            std::fs::write(&source, invalid).unwrap();
            let error = super::validate_shadowrocket_conversions(&root).unwrap_err();
            assert_eq!(error, sync_shadowrocket_variants(&root).unwrap_err());
            assert_eq!(std::fs::read_to_string(&target).unwrap(), converted);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn youtube_adblock_exclusions_precede_inclusions() {
        let root = temporary_root("youtube-mitm-order");
        let input = "#!name=upstream\n[MITM]\nhostname = %APPEND% *.googlevideo.com, youtubei.googleapis.com\n";
        publish_bundle(
            &root,
            request(&root, "youtube_merge", input),
            Some(harden_youtube_content),
        )
        .unwrap();
        let adblock = std::fs::read_to_string(root.join("adblock.sgmodule")).unwrap();
        assert!(adblock.contains("hostname = %APPEND% -github.com, -api.github.com, -*.githubusercontent.com, *.googlevideo.com"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rejects_html_and_accepts_real_module_shape() {
        assert!(!valid_module("<!doctype html><html>not a module</html>"));
        assert!(!valid_module("  <!DOCTYPE HTML><html>not a module</html>"));
        assert!(!valid_module("#!name=too short\n[Script]\n"));
        assert!(!valid_module(
            "#!namespace=looks similar\n[Host]\nlan = server:system"
        ));
        assert!(!valid_module(&format!(
            "#!name=empty\n[Script]\n# {}",
            "comment".repeat(24)
        )));
        assert!(valid_module("#!name=DNS\n[Host]\nlan = server:system"));
        assert!(valid_module(
            "#!name=Fixture functional module with enough bytes for validation\n#!desc=fixture\n[Script]\nfixture = type=generic,script-path=https://example.test/a.js\n"
        ));
    }

    #[test]
    fn local_functional_refresh_preserves_last_usable_snapshot() {
        let root = temporary_root("local-functional-refresh");
        let target = root.join("source.sgmodule");
        let url = "https://example.test/source.sgmodule";
        let previous = "#!name=Fixture adblock\n[Script]\nfixture = type=http-response,pattern=^https://ads\\.example/test,script-path=https://example.test/filter.js\n";
        let invalid = "#!name=Long enough module placeholder without any active entries\n[Script]\n# no payload\n[MITM]\nhostname = ads.example";
        assert!(
            super::refresh_local_source(&target, url, Err("HTTP 404"))
                .unwrap_err()
                .contains("no usable local snapshot")
        );
        super::refresh_local_source(&target, url, Ok(previous)).unwrap();
        for response in [Err("HTTP 404"), Ok(invalid)] {
            assert!(
                super::refresh_local_source(&target, url, response)
                    .unwrap_err()
                    .contains("using the existing functional snapshot")
            );
            assert_eq!(std::fs::read_to_string(&target).unwrap(), previous);
        }
        let updated = previous.replace("/test,", "/updated,");
        super::refresh_local_source(&target, url, Ok(&updated)).unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), updated);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn functional_bundle_does_not_publish_routing_rules() {
        let module = "#!name=Fixture\n[Rule]\nDOMAIN,apple.example,DIRECT\n[Script]\nfixture = type=generic,script-path=https://example.test/a.js\n";
        let stripped = strip_rule_section(module);
        assert!(!stripped.contains("[Rule]"));
        assert!(!stripped.contains("apple.example"));
        assert!(stripped.contains("[Script]"));
    }

    #[test]
    fn rule_section_removal_preserves_remaining_lines_and_final_newline() {
        assert_eq!(
            strip_rule_section(
                "#!name=Fixture\n[Rule]\nDOMAIN,ads.example,DIRECT\n[Script]\nscript = ok\n"
            ),
            "#!name=Fixture\n[Script]\nscript = ok\n"
        );
        assert_eq!(strip_rule_section(""), "\n");
    }

    #[test]
    fn repeated_remote_urls_keep_each_label_without_cloning_the_last_body() {
        let url = "https://example.test/shared.sgmodule";
        let specs = [
            RemoteSource {
                label: "first",
                url,
                required: true,
            },
            RemoteSource {
                label: "second",
                url,
                required: true,
            },
        ];
        let content = "#!name=Fixture functional module with enough bytes for validation\n[Script]\nscript = ok\n";
        let batch = crate::promax::source::DownloadBatch {
            contents: HashMap::from([(url.to_string(), content.to_string())]),
            failures: Vec::new(),
        };

        let sources = sources_from_batch(&specs, batch).unwrap();

        assert_eq!(sources.len(), 2);
        assert_eq!(sources[0].content, sources[1].content);
    }

    #[test]
    #[ignore = "release-only diagnostic benchmark; run with --release --ignored --nocapture"]
    fn benchmark_module_validation_hot_path() {
        use std::hint::black_box;
        use std::time::Instant;

        fn legacy_validation(content: &str) -> bool {
            let lowered = content.trim_start().to_ascii_lowercase();
            content.len() >= 80
                && !lowered.starts_with("<!doctype html")
                && !lowered.starts_with("<html")
                && content
                    .lines()
                    .any(|line| line.trim().starts_with("#!name"))
                && content
                    .lines()
                    .any(|line| line.trim().starts_with('[') && line.trim().ends_with(']'))
        }

        let filler = "x".repeat(8 * 1024 * 1024);
        let content = format!("#!name=Fixture\n{filler}\n[Script]\nscript = ok\n");
        let iterations = 20;
        assert_eq!(legacy_validation(&content), valid_module(&content));

        let start = Instant::now();
        for _ in 0..iterations {
            black_box(legacy_validation(black_box(&content)));
        }
        let legacy = start.elapsed();

        let start = Instant::now();
        for _ in 0..iterations {
            black_box(valid_module(black_box(&content)));
        }
        let optimized = start.elapsed();
        eprintln!(
            "validation of 8 MiB module x {iterations}: legacy={legacy:?}, optimized={optimized:?}"
        );
    }

    #[test]
    fn youtube_hardening_moves_googlevideo_work_out_of_feature_bundle() {
        let input = "#!name=YouTube\n[Script]\nyoutube = type=http-response,pattern=^https://youtubei\\.googleapis\\.com,script-path=https://example.test/a.js\ninit = type=http-request,pattern=^https://x\\.googlevideo\\.com/initplayback,script-path=https://example.test/b.js\n[MITM]\nhostname = %APPEND% *.googlevideo.com, youtubei.googleapis.com\n";
        let hardened = harden_youtube_content(input).unwrap();
        assert!(hardened.contains("youtubei.googleapis.com"));
        assert!(!hardened.contains("googlevideo\\.com"));
        assert!(!hardened.contains("*.googlevideo.com"));
        assert!(!hardened.contains("hostname = %APPEND%\n"));
    }

    #[test]
    fn custom_source_batch_requires_every_configured_source_to_be_a_module() {
        let good_url = "https://raw.githubusercontent.com/example/repo/main/good.sgmodule";
        let bad_url = "https://cdn.jsdelivr.net/gh/example/repo/bad.module";
        let sources = [
            CustomSource {
                category: SourceCategory::Wool,
                name: "Good".to_string(),
                url: good_url.to_string(),
            },
            CustomSource {
                category: SourceCategory::Wool,
                name: "Bad".to_string(),
                url: bad_url.to_string(),
            },
        ];
        let batch = DownloadBatch {
            contents: HashMap::from([
                (
                    good_url.to_string(),
                    "#!name=Fixture functional module with enough bytes for validation\n[Script]\nscript = ok\n".to_string(),
                ),
                (bad_url.to_string(), "<!doctype html><html>error</html>".to_string()),
            ]),
            failures: Vec::<DownloadFailure>::new(),
        };

        let error = custom_sources_from_batch(&sources, batch).unwrap_err();
        assert!(error.contains("Bad returned non-module content"));
    }

    #[test]
    fn tools_keep_panels_and_core_when_custom_sources_are_removed() {
        let root = temporary_root("devtools-custom-marker");
        let fixture_dir = root.join("modules/source/local");
        std::fs::create_dir_all(&fixture_dir).unwrap();
        let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../modules/source/local");
        for (file, _) in [super::core_tools::STORE, super::core_tools::HUB] {
            std::fs::copy(repository.join(file), fixture_dir.join(file)).unwrap();
        }
        let custom_rule = "^https://custom-devtools\\.example\\.test/ads - reject";
        let panels = || {
            vec![SourceInput {
            label: "Fixture panel".to_string(),
            url: "https://example.test/panel.sgmodule".to_string(),
            content: concat!(
                 "#!name=Fixture panel\n#!arguments=REFRESH:60,TITLE:\"One, two\",EVENT_SCRIPT_NAME:\"Active upstream event\",PANEL_NAME:Network,UPDATE-INTERVAL:30,DNS:ali,MASK:0,LAN:1,SSID:1,IPv6:0,DOMESTIC_IPv4_KEY:demo,LANDING_IPv4_KEY:demo,面板刷新时间:3600,订阅链接:demo,套餐到期日子:2024-01-01\n",
                "[Panel]\nFixture = script-name=Fixture Panel,update-interval={{{REFRESH}}}\n{{{PANEL_NAME}}} = script-name=Fixture Panel,update-interval={{{UPDATE-INTERVAL}}}\n",
                     "[Script]\nFixture Panel = type=generic,script-path=https://raw.githubusercontent.com/example/repo/main/panel.js\n",
                     "Network = type=generic,script-path=https://example.test/net-lsp-x.js,argument=LAN={{{LAN}}}&SSID={{{SSID}}}&IPv6={{{IPv6}}}&MASK={{{MASK}}}\n",
                     "{{{EVENT_SCRIPT_NAME}}} = type=event,event-name=network-changed,script-path=https://example.test/net-lsp-x.js,argument=LAN={{{LAN}}}&SSID={{{SSID}}}&IPv6={{{IPv6}}}&MASK={{{MASK}}}\n",
            )
            .to_string(),
        }]
        };
        publish_devtools_sources(
            &root,
            panels(),
            vec![SourceInput {
                label: "Fixture custom DevTools".to_string(),
                url: "https://raw.githubusercontent.com/example/repo/main/custom.sgmodule"
                    .to_string(),
                content: format!(
                    "#!name=Custom DevTools fixture\n[Rule]\nDOMAIN,custom-devtools.example.test,DIRECT\n[URL Rewrite]\n{custom_rule}\n[MITM]\nhostname = %APPEND% custom-devtools.example.test\n"
                ),
            }],
        )
        .unwrap();

        let output = root.join(super::DEVTOOLS_OUTPUT);
        let with_custom = std::fs::read_to_string(&output).unwrap();
        assert!(
            with_custom
                .lines()
                .any(|line| line == "#!script-hub-custom-sources=merged")
        );
        assert!(with_custom.contains(custom_rule));
        assert!(!with_custom.contains("[Rule]"));
        assert!(!with_custom.contains("DOMAIN,custom-devtools.example.test,DIRECT"));

        publish_devtools_sources(&root, panels(), Vec::new()).unwrap();

        let publication = std::fs::read_to_string(output).unwrap();
        let restored =
            crate::url_rewriter::surge_options::project(&publication, true, false).into_owned();
        assert!(!restored.contains("#!script-hub-custom-sources="));
        assert!(restored.contains("Sub-Store Core"));
        let shadowrocket = crate::promax::artifact::convert_surge_to_shadowrocket(&restored);
        assert!(crate::promax::validation::validate_shadowrocket_module(&shadowrocket).is_empty());
        for module in [&restored, &shadowrocket] {
            super::verify_substore_resources(module).unwrap();
            let wrong_section = module.replacen("[Script]", "[Host]", 1);
            assert!(super::verify_substore_resources(&wrong_section).is_err());
            let stale = module.replacen(
                "/releases/latest/download/",
                "/releases/download/2.36.37/",
                1,
            );
            let error = super::verify_substore_resources(&stale).unwrap_err();
            assert!(error.contains("Sub-Store Core"));
            let module_meta = crate::merge_bundles::module_metadata_pub(module);
            assert!(module_meta["arguments"].contains("https://sub.xream.eu.org\""));
            assert!(!module_meta["arguments"].contains("cors:\"*\""));
            assert!(!module.contains("github_com_sub-store-org_"));
            assert!(
                module
                    .contains("qx-rewrite|surge-module|shadowrocket-module|loon-plugin|all-module")
            );
            for script in [
                "script-hub.js",
                "Rewrite-Parser.js",
                "rule-parser.js",
                "script-converter.js",
            ] {
                let expected =
                    format!("https://cdn.jsdelivr.net/gh/Script-Hub-Org/Script-Hub@main/{script}");
                let mut matching = module
                    .lines()
                    .filter_map(crate::promax::script_resources::script_resource_url)
                    .filter(|url| *url == expected);
                assert!(matching.next().is_some());
                assert!(matching.next().is_none());
            }
        }
        let metadata = crate::merge_bundles::module_metadata_pub(&restored);
        assert!(metadata["arguments"].contains("ability:http-client-policy"));
        assert!(metadata["arguments"].contains("sync:\"# Sub-Store Sync\""));
        assert!(metadata["arguments"].contains("EVENT_SCRIPT_NAME:\"# 网络信息变化\""));
        assert!(metadata["arguments"].contains("REFRESH:60"));
        assert!(metadata["arguments"].contains("UPDATE-INTERVAL:-1"));
        assert!(metadata["arguments"].contains("TITLE:\"One, two\""));
        assert!(restored.contains("[Panel]\nFixture = script-name=Fixture Panel"));
        assert!(restored.lines().any(|line| {
            line.split_once('=').is_some_and(|(name, params)| {
                name.trim() == "Fixture Panel" && params.trim().starts_with("type=generic,")
            })
        }));
        assert!(!restored.contains(custom_rule));
        assert!(restored.contains("https://cdn.jsdelivr.net/gh/example/repo@main/panel.js"));
        let dated = publication
            .lines()
            .map(|line| {
                if line.starts_with("#!date=") {
                    "#!date=2000-01-01 00:00:00"
                } else {
                    line
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        let output = root.join(super::DEVTOOLS_OUTPUT);
        std::fs::write(&output, &dated).unwrap();
        publish_devtools_sources(&root, panels(), Vec::new()).unwrap();
        assert_eq!(std::fs::read_to_string(&output).unwrap(), dated);
        let mut changed_upstream = panels();
        changed_upstream[0].content = changed_upstream[0]
            .content
            .replace("{{{EVENT_SCRIPT_NAME}}} =", "Always-on event =");
        let error = publish_devtools_sources(&root, changed_upstream, Vec::new()).unwrap_err();
        assert!(error.contains("EVENT_SCRIPT_NAME"));
        assert_eq!(std::fs::read_to_string(output).unwrap(), dated);
        let hub = fixture_dir.join(super::core_tools::HUB.0);
        let before = std::fs::read_to_string(&hub).unwrap();
        let changed = before.replace("edit\\/", "upstream-edit\\/");
        assert_ne!(before, changed);
        super::refresh_local_source(&hub, super::core_tools::HUB.1, Ok(&changed)).unwrap();
        publish_devtools_sources(&root, panels(), Vec::new()).unwrap();
        for mirror in ["", "github/"] {
            let file = root.join(format!(
                "modules/surge/amplify_nexus/{mirror}🧰 Script Hub 配套工具合集.sgmodule"
            ));
            let content = std::fs::read_to_string(file).unwrap();
            let content =
                crate::url_rewriter::surge_options::project(&content, mirror.is_empty(), false);
            assert_eq!(content.matches("upstream-edit\\/").count(), 1);
            assert!(!content.contains("($|edit\\/"));
        }
        let wrong_origin = changed.replace("raw.githubusercontent.com/", "other.example/");
        assert!(
            super::refresh_local_source(&hub, super::core_tools::HUB.1, Ok(&wrong_origin)).is_err()
        );
        assert_eq!(std::fs::read_to_string(&hub).unwrap(), changed);
        let _ = std::fs::remove_dir_all(root);
    }
}
