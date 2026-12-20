//! Upstream bundle merge — local-only processing for Rust-provided sources.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use once_cell::sync::Lazy;
use regex::Regex;
use serde::Deserialize;

use crate::smart_cleanup::{
    ModuleSectionPub, format_header_pub, format_module_pub, merge_mitm_hosts_pub,
};

static META_LINE_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)^#!\s*([A-Za-z0-9_-]+)\s*[=:]\s*(.*)$").unwrap());
static SCRIPT_LABEL_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^(.+?)\s*=\s*type=").unwrap());
static HOSTNAME_PREFIX_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^hostname\s*=\s*").unwrap());
static HOSTNAME_APPEND_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)^(%APPEND%|%INSERT%)\s*").unwrap());

pub(crate) fn hostname_tokens(line: &str) -> Vec<String> {
    let value = HOSTNAME_PREFIX_RE.replace(line.trim(), "");
    let value = HOSTNAME_APPEND_RE.replace(&value, "");
    value
        .split(',')
        .map(str::trim)
        .filter(|host| !host.is_empty())
        .map(str::to_string)
        .collect()
}

const WEIBO_SECTION_ORDER: &[&str] = &[
    "Rule",
    "URL Rewrite",
    "Body Rewrite",
    "Map Local",
    "Script",
    "MITM",
];

const DEVTOOLS_MITM_EXCLUSIONS: &[&str] =
    &["-github.com", "-api.github.com", "-*.githubusercontent.com"];

#[derive(Debug, Deserialize)]
pub struct SourceInput {
    pub label: String,
    pub url: String,
    pub content: String,
}

#[derive(Debug, Default, Deserialize)]
pub struct MergeBundleRequest {
    pub op: String,
    pub output_path: String,
    pub header_meta: HashMap<String, String>,
    pub provenance_comment: Option<String>,
    pub sources: Vec<SourceInput>,
    #[serde(default)]
    pub content_replacements: Vec<[String; 2]>,
    #[serde(default)]
    pub extra_header_lines: Vec<String>,
    pub youtube_adblock_output: Option<String>,
    #[serde(default)]
    pub section_order: Vec<String>,
    #[serde(default)]
    pub script_path_suffix_map: HashMap<String, String>,
    pub script_raw_prefix: Option<String>,
    pub scripts_dir: Option<String>,
    pub script_hub_local: Option<String>,
}

fn parse_module(text: &str) -> (HashMap<String, String>, Vec<ModuleSectionPub>) {
    let mut header_meta = HashMap::new();
    let mut sections = Vec::new();
    let mut current_name = String::new();
    let mut current_lines: Vec<String> = Vec::new();
    let mut in_body = false;

    for raw in text.lines() {
        let stripped = raw.trim();
        if stripped.starts_with('[') && stripped.ends_with(']') && !stripped.starts_with('#') {
            if !current_name.is_empty() {
                sections.push(ModuleSectionPub {
                    name: current_name.clone(),
                    lines: current_lines.clone(),
                });
            }
            current_name = stripped[1..stripped.len() - 1].to_string();
            current_lines.clear();
            in_body = true;
            continue;
        }
        if !in_body {
            if let Some(caps) = META_LINE_RE.captures(stripped) {
                header_meta.insert(caps[1].to_lowercase(), caps[2].trim().to_string());
            }
            continue;
        }
        if !current_name.is_empty() {
            current_lines.push(raw.trim_end_matches('\r').to_string());
        }
    }
    if !current_name.is_empty() {
        sections.push(ModuleSectionPub {
            name: current_name,
            lines: current_lines,
        });
    }
    (header_meta, sections)
}

pub fn module_metadata_pub(text: &str) -> HashMap<String, String> {
    parse_module(text).0
}

fn apply_replacements(mut text: String, replacements: &[[String; 2]]) -> String {
    for pair in replacements {
        if pair.len() == 2 {
            text = text.replace(&pair[0], &pair[1]);
        }
    }
    text
}

fn combine_metadata(parts: &[(String, HashMap<String, String>)]) -> (String, String, String) {
    let mut arg_tokens: Vec<String> = Vec::new();
    let mut args_desc_blocks: Vec<String> = Vec::new();
    let mut desc_blocks: Vec<String> = Vec::new();
    let nl_re = Regex::new(r"\n+").unwrap();

    for (label, meta) in parts {
        let mod_name = meta.get("name").map(|s| s.as_str()).unwrap_or(label);

        if let Some(raw_args) = meta.get("arguments") {
            for token in crate::smart_cleanup::split_script_parameters(raw_args) {
                let token = token.trim();
                if !token.is_empty() && !arg_tokens.iter().any(|t| t == token) {
                    arg_tokens.push(token.to_string());
                }
            }
        }
        if let Some(raw) = meta.get("arguments-desc") {
            let clean = nl_re.replace_all(raw.trim(), r"\n");
            args_desc_blocks.push(format!("[{}]\\n{}", mod_name, clean));
        }
        if let Some(raw) = meta.get("desc") {
            let clean = nl_re.replace_all(raw.trim(), r"\n");
            desc_blocks.push(format!("✦ {}: {}", mod_name, clean));
        }
    }

    let beautify = |blocks: &[String], max_len: usize, prefix: &str| -> String {
        if blocks.is_empty() {
            return String::new();
        }
        let combined = format!("{}{}", prefix, blocks.join("\\n\\n"));
        if combined.len() > max_len {
            let mut end = max_len;
            while !combined.is_char_boundary(end) {
                end -= 1;
            }
            format!(
                "{}…\\n(see upstream docs for full details)",
                &combined[..end]
            )
        } else {
            combined
        }
    };

    (
        arg_tokens.join(","),
        beautify(&args_desc_blocks, 3800, ""),
        beautify(&desc_blocks, 3800, "【Bundled Modules】\\n"),
    )
}

const VIDEO_DEFAULTS: &[(&str, &str)] = &[
    ("屏蔽Shorts按钮", "false"),
    ("屏蔽上传按钮", "false"),
    ("屏蔽选段按钮", "false"),
    ("字幕翻译语言", "off"),
    ("启用调试模式", "false"),
];
// Retain HTTPS media URLs without adding CDN MITM hosts.
pub(crate) const BILIBILI_GLOBAL_DEFAULTS: &[(&str, &str)] = &[
    ("ForceHost", r#""2""#),
    ("Storage", r#""Argument""#),
    ("Locales", r#""CHN,HKG,MAC,TWN""#),
    ("Proxies.CHN", r#""DIRECT""#),
    ("Proxies.HKG", r#""⛵ HK-MO-TW""#),
    ("Proxies.MAC", r#""⛵ HK-MO-TW""#),
    ("Proxies.TWN", r#""⛵ HK-MO-TW""#),
];

pub(crate) const ENHANCED_DEFAULTS: &[(&str, &str)] = &[("Enhanced.Storage", r#""Argument""#)];

pub(crate) fn subtitle_defaults(content: &str) -> Result<String, String> {
    let defaults = &[("Storage", r#""Argument""#), ("LogLevel", r#""WARN""#)];
    let output = apply_module_argument_defaults(content, defaults)?;
    verify_script_bindings(&parse_module(&output).1, defaults)?;
    Ok(crate::mitm_manager::cleaned_mitm_content(&output).unwrap_or(output))
}

const TOOL_DEFAULTS: &[(&str, &str)] = &[
    (
        "cors",
        r#""https://sub-store.vercel.app,http://substore.stash,https://substore.stash,https://sub.xream.eu.org""#,
    ),
    ("sync", "\"# Sub-Store Sync\""),
    ("produce", "\"# Sub-Store Produce\""),
    ("sync_success_notify", "false"),
    ("EVENT_SCRIPT_NAME", "\"# 网络信息变化\""),
    ("UPDATE-INTERVAL", "-1"),
    // net-lsp-x uses plaintext HTTP for "ali", HTTPS for the template's other resolver.
    ("DNS", "cf"),
    ("MASK", "1"),
    ("IPv6", "1"),
    ("SSID", "0"),
    ("LAN", "0"),
    ("DOMESTIC_IPv4_KEY", "\"\""),
    ("LANDING_IPv4_KEY", "\"\""),
    ("面板刷新时间", "-1"),
    ("订阅链接", "\"\""),
    ("套餐到期日子", "false"),
];

fn set_argument_defaults(args: &str, defaults: &[(&str, &str)]) -> String {
    crate::smart_cleanup::split_script_parameters(args)
        .into_iter()
        .map(|arg| {
            let arg = arg.trim();
            let key = arg.split_once(':').map_or(arg, |(key, _)| key.trim());
            defaults
                .iter()
                .find(|(name, _)| *name == key)
                .map_or_else(|| arg.to_owned(), |(_, value)| format!("{key}:{value}"))
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn verify_argument_defaults(args: &str, defaults: &[(&str, &str)]) -> Result<(), String> {
    let args = crate::smart_cleanup::split_script_parameters(args);
    for &(name, expected) in defaults {
        let mut values = args.iter().filter_map(|arg| {
            let arg = arg.trim();
            let (key, value) = arg.split_once(':').unwrap_or((arg, ""));
            (key.trim() == name).then(|| value.trim())
        });
        if values.next() != Some(expected) || values.next().is_some() {
            return Err(format!(
                "module argument {name} is missing, duplicated or has an unexpected default"
            ));
        }
    }
    Ok(())
}

pub(crate) fn apply_module_argument_defaults(
    content: &str,
    defaults: &[(&str, &str)],
) -> Result<String, String> {
    let mut output = String::with_capacity(content.len());
    let mut found = false;
    for line in content.lines() {
        if let Some((key, value)) = line.split_once('=')
            && key.trim() == "#!arguments"
        {
            if found {
                return Err("module declares multiple arguments directives".into());
            }
            let args = set_argument_defaults(value, defaults);
            verify_argument_defaults(&args, defaults)?;
            output.push_str("#!arguments=");
            output.push_str(&args);
            found = true;
        } else if line
            .split_once('=')
            .is_some_and(|(key, _)| key.trim() == "#!arguments-desc")
            && defaults
                .iter()
                .any(|(key, v)| key.ends_with("Storage") && *v == r#""Argument""#)
        {
            output.push_str(&line
                    .replace("默认优先使用设置面板或 BoxJS 保存的配置，其次使用插件配置，最后使用脚本默认配置。", "默认优先使用模块参数。")
                    .replace("默认使用 PersistentStore，配置优先级为 database -> $argument -> PersistentStore (BoxJs)；选择 Argument 时为 database -> PersistentStore (BoxJs) -> $argument。", "默认优先使用模块参数。"));
        } else {
            output.push_str(line);
        }
        output.push('\n');
    }
    if !found {
        return Err("upstream no longer declares module arguments".into());
    }
    Ok(output)
}

pub(crate) fn verify_video_defaults(content: &str) -> Result<(), String> {
    let (meta, sections) = parse_module(&crate::url_rewriter::surge_options::project(
        content, false, false,
    ));
    let args = meta
        .get("arguments")
        .ok_or("video bundle has no argument defaults")?;
    for defaults in [VIDEO_DEFAULTS, BILIBILI_GLOBAL_DEFAULTS, ENHANCED_DEFAULTS] {
        verify_argument_defaults(args, defaults)?;
        verify_script_bindings(&sections, defaults)?;
    }
    Ok(())
}

fn verify_script_bindings(
    sections: &[ModuleSectionPub],
    defaults: &[(&str, &str)],
) -> Result<(), String> {
    for &(name, _) in defaults {
        let placeholder = format!("{{{{{{{name}}}}}}}");
        if !sections
            .iter()
            .filter(|section| section.name == "Script")
            .any(|section| {
                section
                    .lines
                    .iter()
                    .any(|line| !line.trim_start().starts_with('#') && line.contains(&placeholder))
            })
        {
            return Err(format!(
                "upstream no longer uses module argument {name} in a script"
            ));
        }
    }
    Ok(())
}

// Only the network event and generic panel consume these options. The HTTP
// handler and unrelated scripts must not inherit a panel's query parameters.
fn bind_panel_dns(line: &str) -> String {
    if line.contains("/net-lsp-x.js")
        && (line.contains("type=generic") || line.contains("type=event"))
        && !line.contains("DNS=")
    {
        return line.replacen("IPv6={{{IPv6}}}", "IPv6={{{IPv6}}}&DNS={{{DNS}}}", 1);
    }
    line.to_owned()
}

pub(crate) fn verify_tool_defaults(content: &str) -> Result<(), String> {
    let (meta, sections) = parse_module(&crate::url_rewriter::surge_options::project(
        content, false, false,
    ));
    let args = meta
        .get("arguments")
        .ok_or("tools bundle has no argument defaults")?;
    verify_argument_defaults(args, TOOL_DEFAULTS)?;
    for kind in ["type=event", "type=generic"] {
        let mut hooks = sections
            .iter()
            .filter(|section| section.name == "Script")
            .flat_map(|section| &section.lines)
            .filter(|line| {
                !line.trim_start().starts_with('#')
                    && line.contains("/net-lsp-x.js")
                    && line.contains(kind)
            });
        let hook = hooks.next().ok_or("missing network panel script")?;
        if hooks.next().is_some()
            || ["DNS", "MASK", "IPv6", "LAN", "SSID"].iter().any(|key| {
                let expected = format!("{key}={{{{{{{key}}}}}}}");
                hook.matches(&expected).count() != 1
            })
        {
            return Err("unexpected DNS or privacy bindings in the network panel".into());
        }
    }
    for (name, script_type) in [
        ("sync", "cron"),
        ("produce", "cron"),
        ("EVENT_SCRIPT_NAME", "event"),
    ] {
        let placeholder = format!("{{{{{{{name}}}}}}}");
        let mut matches = sections
            .iter()
            .filter(|section| section.name == "Script")
            .flat_map(|section| &section.lines)
            .filter_map(|line| line.split_once('='))
            .filter(|(label, _)| label.trim() == placeholder);
        let correct_type = matches.next().is_some_and(|(_, params)| {
            crate::smart_cleanup::split_script_parameters(params)
                .iter()
                .any(|param| {
                    param.split_once('=').is_some_and(|(key, value)| {
                        key.trim() == "type" && value.trim() == script_type
                    })
                })
        });
        if !correct_type || matches.next().is_some() {
            return Err(format!(
                "upstream no longer uses {name} as a unique {script_type} script label"
            ));
        }
    }
    let sync = sections
        .iter()
        .filter(|section| section.name == "Script")
        .flat_map(|section| &section.lines)
        .find(|line| {
            line.split_once('=')
                .is_some_and(|(label, _)| label.trim() == "{{{sync}}}")
        });
    if !sync.is_some_and(|line| line.contains("sync_success_notify={{{sync_success_notify}}}")) {
        return Err("upstream no longer uses sync_success_notify in the sync script".into());
    }
    let mut panels = sections
        .iter()
        .filter(|section| section.name == "Panel")
        .flat_map(|section| &section.lines)
        .filter_map(|line| line.split_once('='))
        .filter(|(label, _)| label.trim() == "{{{PANEL_NAME}}}");
    let binding = panels.next().is_some_and(|(_, params)| {
        crate::smart_cleanup::split_script_parameters(params)
            .iter()
            .any(|param| {
                param.split_once('=').is_some_and(|(key, value)| {
                    key.trim() == "update-interval" && value.trim() == "{{{UPDATE-INTERVAL}}}"
                })
            })
    });
    if !binding || panels.next().is_some() {
        return Err("network panel no longer uses UPDATE-INTERVAL for manual refresh".into());
    }
    Ok(())
}

fn order_sections(merged: &HashMap<String, Vec<String>>, order: &[&str]) -> Vec<ModuleSectionPub> {
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    for &name in order {
        if let Some(lines) = merged.get(name)
            && !lines.is_empty()
        {
            result.push(ModuleSectionPub {
                name: name.to_string(),
                lines: lines.clone(),
            });
            seen.insert(name.to_string());
        }
    }
    let mut extra: Vec<String> = merged
        .keys()
        .filter(|k| !seen.contains(*k) && !merged[*k].is_empty())
        .cloned()
        .collect();
    extra.sort();
    for name in extra {
        result.push(ModuleSectionPub {
            name: name.clone(),
            lines: merged[&name].clone(),
        });
    }
    result
}

fn load_preserved_rules(path: &Path) -> HashMap<String, Vec<String>> {
    if !path.is_file() {
        return HashMap::new();
    }
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let (_, sections) = parse_module(&text);
    let mut preserved = HashMap::new();
    for sec in sections {
        if sec.name == "Rule" && !sec.lines.is_empty() {
            preserved.insert(sec.name.clone(), sec.lines);
        }
    }
    preserved
}

fn filter_invalid_lines(
    sections: &[ModuleSectionPub],
) -> (Vec<ModuleSectionPub>, usize, Vec<String>) {
    let mut dropped = 0;
    let mut diagnostics = Vec::new();
    let sections: Vec<ModuleSectionPub> = sections
        .iter()
        .cloned()
        .map(|mut section| {
            let section_name = section.name.clone();
            let mut line_number = 0;
            section.lines.retain(|line| {
                line_number += 1;
                let line = line.trim();
                let errors = if line.is_empty() || line.starts_with('#') {
                    Vec::new()
                } else {
                    crate::promax::validation::validate_surge_section_line(&section_name, line)
                };
                if let Some(error) = errors.first() {
                    dropped += 1;
                    if diagnostics.len() < 3 {
                        diagnostics
                            .push(format!("{}:{} ({})", section_name, line_number, error.code));
                    }
                    false
                } else {
                    true
                }
            });
            section
        })
        .collect();

    (sections, dropped, diagnostics)
}

fn write_module(
    path: &Path,
    header_lines: &[String],
    sections: &[ModuleSectionPub],
    dedupe: bool,
) -> bool {
    let (sections, dropped, diagnostics) = filter_invalid_lines(sections);
    if dropped > 0 {
        let omitted = dropped - diagnostics.len();
        let locations = if omitted == 0 {
            diagnostics.join(", ")
        } else {
            format!("{}, +{omitted} more", diagnostics.join(", "))
        };
        eprintln!(
            "\x1b[0;33m[WARN]\x1b[0m dropped {dropped} invalid module line(s) while writing {:?}; section-relative location(s) and validator code: {locations}",
            path
        );
    }
    let content = crate::url_rewriter::normalize_force_http_engine_hosts(&format_module_pub(
        header_lines,
        &sections,
        dedupe,
    ));
    if content.contains("%INSERT%") {
        eprintln!(
            "\x1b[0;31m[ERROR]\x1b[0m merged module contains %%INSERT%%: {:?}",
            path
        );
        return false;
    }
    let validation = crate::promax::validation::validate_surge_module(&content);
    if !validation.is_empty() {
        let summary = validation
            .iter()
            .take(5)
            .map(|error| format!("line {} {}", error.line, error.code))
            .collect::<Vec<_>>()
            .join(", ");
        eprintln!(
            "\x1b[0;31m[ERROR]\x1b[0m refusing invalid merged module {:?}: {}",
            path, summary
        );
        return false;
    }
    crate::safe_write_file_internal(path, &content, true)
}

fn merge_upstream(req: &MergeBundleRequest) -> bool {
    let mut parsed_parts: Vec<(String, HashMap<String, String>)> = Vec::new();
    let mut merged_sections: HashMap<String, Vec<String>> = HashMap::new();
    let mut used_sources: Vec<(String, String)> = Vec::new();

    for src in &req.sources {
        let text = apply_replacements(src.content.clone(), &req.content_replacements);
        let (meta, sections) = parse_module(&text);
        parsed_parts.push((src.label.clone(), meta));
        used_sources.push((src.label.clone(), src.url.clone()));

        for sec in sections {
            let filtered: Vec<String> = sec
                .lines
                .iter()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty())
                .collect();
            if let Some(existing) = merged_sections.get_mut(&sec.name) {
                if !existing.is_empty()
                    && !filtered.is_empty()
                    && existing.last() != Some(&String::new())
                {
                    existing.push(String::new());
                }
                existing.extend(filtered);
            } else {
                merged_sections.insert(sec.name, filtered);
            }
        }
    }

    if parsed_parts.is_empty() {
        eprintln!(
            "\x1b[0;31m[ERROR]\x1b[0m no upstream modules for {:?}",
            req.output_path
        );
        return false;
    }

    let (combined_args, combined_args_desc, combined_desc) = combine_metadata(&parsed_parts);
    let mut out_meta = req.header_meta.clone();
    out_meta.insert(
        "date".to_string(),
        crate::publication_now()
            .strftime("%Y-%m-%d %H:%M:%S")
            .to_string(),
    );
    if !combined_args.is_empty() {
        out_meta.insert("arguments".to_string(), combined_args);
    }
    if !combined_args_desc.is_empty() {
        out_meta.insert("arguments-desc".to_string(), combined_args_desc);
    }
    if !combined_desc.is_empty() {
        let existing = out_meta.get("desc").cloned().unwrap_or_default();
        let desc = if existing.trim().is_empty() {
            combined_desc
        } else {
            format!("{}\\n\\n{}", existing, combined_desc)
        };
        out_meta.insert("desc".to_string(), desc);
    }

    let mut section_list: Vec<ModuleSectionPub> = merged_sections
        .into_iter()
        .map(|(name, lines)| ModuleSectionPub { name, lines })
        .collect();
    section_list = merge_mitm_hosts_pub(&section_list);

    let mut extra = req.extra_header_lines.clone();
    if let Some(ref c) = req.provenance_comment {
        extra.push(c.clone());
    }
    extra.push("# Upstream modules merged by Script Hub (Rust)".to_string());
    for (label, url) in &used_sources {
        extra.push(format!("# - {}: {}", label, url));
    }

    let header_lines = format_header_with_extra(&out_meta, &extra);
    if let Some(parent) = Path::new(&req.output_path).parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    write_module(
        Path::new(&req.output_path),
        &header_lines,
        &section_list,
        true,
    )
}

fn format_header_with_extra(meta: &HashMap<String, String>, extra: &[String]) -> Vec<String> {
    let mut lines = format_header_pub(meta);
    lines.extend(extra.iter().cloned());
    lines
}

fn promax_source_merge(req: &MergeBundleRequest) -> bool {
    let out = Path::new(&req.output_path);
    let preserved = load_preserved_rules(out);
    if !merge_upstream(req) {
        return false;
    }
    if preserved.is_empty() {
        return true;
    }
    rewrite_preserved_internal(out, &preserved, WEIBO_SECTION_ORDER)
}

fn rewrite_preserved_internal(
    path: &Path,
    preserved: &HashMap<String, Vec<String>>,
    section_order: &[&str],
) -> bool {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let (meta, sections) = parse_module(&text);
    let mut merged: HashMap<String, Vec<String>> = HashMap::new();
    for sec in sections {
        merged.insert(sec.name, sec.lines);
    }
    for (name, lines) in preserved {
        merged.insert(name.clone(), lines.clone());
    }
    let ordered = order_sections(&merged, section_order);
    let ordered = merge_mitm_hosts_pub(&ordered);
    let extra = vec!["# PROMAX build source — install head_expanse/PROMAX only".to_string()];
    let header = format_header_with_extra(&meta, &extra);
    write_module(path, &header, &ordered, true)
}

fn merge_youtube(req: &MergeBundleRequest) -> bool {
    if req.sources.is_empty() {
        return false;
    }
    let text = req.sources[0].content.clone();
    let (meta, sections) = parse_module(&text);

    let mut cleaned_sections: Vec<ModuleSectionPub> = Vec::new();
    let mut mitm_hosts: HashSet<String> = HashSet::new();
    let mut adblock_rules: Vec<String> = Vec::new();
    let mut adblock_map_locals: Vec<String> = Vec::new();
    let mut adblock_mitm_hosts: HashSet<String> = HashSet::new();

    for sec in sections {
        if sec.name == "Rule" {
            adblock_rules.extend(sec.lines);
            continue;
        }
        if sec.name == "Map Local" {
            adblock_map_locals.extend(sec.lines);
            continue;
        }
        cleaned_sections.push(sec.clone());
        if sec.name == "MITM" {
            for line in &sec.lines {
                let trimmed = line.trim();
                if trimmed.to_lowercase().starts_with("hostname") {
                    for h_clean in hostname_tokens(trimmed) {
                        if h_clean == "*.googlevideo.com" {
                            adblock_mitm_hosts.insert(h_clean);
                        } else {
                            mitm_hosts.insert(h_clean.clone());
                            if h_clean.contains("youtubei") {
                                adblock_mitm_hosts.insert(h_clean);
                            }
                        }
                    }
                }
            }
        }
    }

    let mut final_sections: Vec<ModuleSectionPub> = Vec::new();
    let mut mitm_merged = false;
    for sec in cleaned_sections {
        if sec.name == "MITM" {
            if !mitm_merged && !mitm_hosts.is_empty() {
                let mut sorted: Vec<String> = mitm_hosts.iter().cloned().collect();
                sorted.sort();
                final_sections.push(ModuleSectionPub {
                    name: "MITM".to_string(),
                    lines: vec![format!("hostname = %APPEND% {}", sorted.join(", "))],
                });
                mitm_merged = true;
            }
        } else {
            final_sections.push(sec);
        }
    }

    let mut header = req.header_meta.clone();
    if let Some(args) = meta.get("arguments") {
        header.insert(
            "arguments".to_string(),
            set_argument_defaults(args, VIDEO_DEFAULTS),
        );
    }
    if let Some(v) = meta.get("arguments-desc") {
        header.insert("arguments-desc".to_string(), v.clone());
    }

    let extra = vec![
        "# Upstream module processed by Script Hub (Rust)".to_string(),
        "# - Moved: [Rule], [Map Local] and *.googlevideo.com ad handling to PROMAX".to_string(),
    ];
    let header_lines = format_header_with_extra(&header, &extra);
    if let Some(parent) = Path::new(&req.output_path).parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let content = format_module_pub(&header_lines, &final_sections, true);
    if content.trim().len() < 100 {
        eprintln!("\x1b[0;31m[ERROR]\x1b[0m YouTube bundle too small");
        return false;
    }
    if !crate::safe_write_file_internal(Path::new(&req.output_path), &content, true) {
        return false;
    }

    if let Some(ref adblock_out) = req.youtube_adblock_output {
        let mut adblock_lines: Vec<String> = vec![
            "#!name=YouTube 去广告".to_string(),
            "#!desc=YouTube 广告过滤 (自动从 Maasea 上游提取并合并进入 PROMAX)".to_string(),
            "#!category=🪐 local".to_string(),
            String::new(),
        ];
        if !adblock_rules.is_empty() {
            adblock_lines.push("[Rule]".to_string());
            adblock_lines.extend(adblock_rules);
            adblock_lines.push(String::new());
        }
        if !adblock_map_locals.is_empty() {
            adblock_lines.push("[Map Local]".to_string());
            adblock_lines.extend(adblock_map_locals);
            adblock_lines.push(String::new());
        }
        if !adblock_mitm_hosts.is_empty() {
            let mut sorted: Vec<String> = adblock_mitm_hosts.into_iter().collect();
            sorted.sort_by(|left, right| {
                (!left.starts_with('-'), left).cmp(&(!right.starts_with('-'), right))
            });
            adblock_lines.push("[MITM]".to_string());
            adblock_lines.push(format!(
                "hostname = %APPEND% -github.com, -api.github.com, -*.githubusercontent.com, {}",
                sorted.join(", ")
            ));
            adblock_lines.push(String::new());
        }
        let adblock_content = adblock_lines.join("\n").trim().to_string() + "\n";
        if let Some(parent) = Path::new(adblock_out).parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if !crate::safe_write_file_internal(Path::new(adblock_out), &adblock_content, true) {
            return false;
        }
    }
    true
}

fn pin_script_paths_in_text(
    text: &str,
    suffix_map: &HashMap<String, String>,
    raw_prefix: &str,
    scripts_dir: &str,
) -> String {
    let mut result = text.to_string();
    for (upstream_suffix, local_name) in suffix_map {
        let local_path = Path::new(scripts_dir).join(local_name);
        if !local_path.is_file() {
            continue;
        }
        let canonical = format!("{}{}", raw_prefix, local_name);
        let re_str = format!(
            r"script-path=https?://[^\s,]*{}",
            regex::escape(upstream_suffix)
        );
        if let Ok(re) = Regex::new(&re_str) {
            result = re
                .replace_all(&result, format!("script-path={}", canonical))
                .to_string();
        }
        let re_str2 = format!(r"script-path=https?://[^\s,]*{}", regex::escape(local_name));
        if let Ok(re) = Regex::new(&re_str2) {
            result = re
                .replace_all(&result, format!("script-path={}", canonical))
                .to_string();
        }
    }
    result
}

fn finalize_devtools(path: &Path) -> bool {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let (mut meta, sections) = parse_module(&text);
    if let Some(args) = meta.get_mut("arguments") {
        *args = set_argument_defaults(args, TOOL_DEFAULTS);
        let description = meta.entry("arguments-desc".to_string()).or_default();
        description.insert_str(
            0,
            "网络面板默认使用 Cloudflare 加密解析，显示打码的 IPv4 和 IPv6，隐藏局域网地址与 Wi-Fi 名称。网络与流量面板手动刷新。定时同步、预处理和网络变化查询默认关闭，启用时移除对应脚本名称开头的 #。\\n\\n",
        );
    }
    let mut merged: HashMap<String, Vec<String>> = HashMap::new();
    for sec in sections {
        merged.insert(sec.name, sec.lines);
    }

    if let Some(scripts) = merged.get_mut("Script") {
        for script in scripts {
            *script = bind_panel_dns(script);
        }
    }
    let script_lines = merged.get("Script").cloned().unwrap_or_default();
    let mut script_labels = HashSet::new();
    for line in &script_lines {
        if let Some(caps) = SCRIPT_LABEL_RE.captures(line.trim()) {
            script_labels.insert(caps[1].trim().to_string());
        }
    }
    for required in [
        "Sub-Store Core",
        "Sub-Store Simple",
        "{{{sync}}}",
        "{{{produce}}}",
    ] {
        if !script_labels.contains(required) {
            eprintln!(
                "\x1b[0;33m[WARN]\x1b[0m Sub-Store scripts incomplete (missing: {})",
                required
            );
        }
    }

    let mut hosts: HashSet<String> = HashSet::new();
    if let Some(mitm) = merged.get("MITM") {
        for line in mitm {
            let trimmed = line.trim();
            if trimmed.to_lowercase().starts_with("hostname") {
                let stripped = HOSTNAME_PREFIX_RE.replace(trimmed, "");
                let part = HOSTNAME_APPEND_RE.replace_all(&stripped, "");
                for token in part.split(',') {
                    let token = token.trim();
                    if !token.is_empty() && token != "%INSERT%" && token != "%APPEND%" {
                        hosts.insert(token.to_string());
                    }
                }
            }
        }
    }
    for h in DEVTOOLS_MITM_EXCLUSIONS {
        hosts.insert(h.to_string());
    }
    let mut inclusions: Vec<String> = hosts
        .iter()
        .filter(|h| !h.starts_with('-'))
        .cloned()
        .collect();
    let mut exclusions: Vec<String> = hosts
        .iter()
        .filter(|h| h.starts_with('-'))
        .cloned()
        .collect();
    inclusions.sort();
    exclusions.sort();
    exclusions.extend(inclusions);
    merged.insert(
        "MITM".to_string(),
        vec![format!("hostname = %APPEND% {}", exclusions.join(", "))],
    );

    let order = &[
        "General",
        "Host",
        "Rule",
        "URL Rewrite",
        "Map Local",
        "Script",
        "Body Rewrite",
        "Header Rewrite",
        "Panel",
        "MITM",
    ];
    let section_list = order_sections(&merged, order);
    let mut header = format_header_pub(&meta);
    header.extend(
        text.lines()
            .take_while(|line| !line.starts_with('['))
            .filter(|line| line.starts_with("# "))
            .map(str::to_owned),
    );
    write_module(path, &header, &section_list, false)
}

fn devtools_merge(req: &MergeBundleRequest) -> bool {
    if let Some(ref local) = req.script_hub_local {
        let path = Path::new(local);
        if path.is_file() {
            let raw_prefix = req.script_raw_prefix.as_deref().unwrap_or("");
            let scripts_dir = req.scripts_dir.as_deref().unwrap_or("");
            if !req.script_path_suffix_map.is_empty()
                && !raw_prefix.is_empty()
                && !scripts_dir.is_empty()
            {
                let text = std::fs::read_to_string(path).unwrap_or_default();
                let pinned = pin_script_paths_in_text(
                    &text,
                    &req.script_path_suffix_map,
                    raw_prefix,
                    scripts_dir,
                );
                let _ = crate::safe_write_file_internal(path, &pinned, true);
            }
        }
    }
    if !merge_upstream(req) {
        return false;
    }
    let path = Path::new(&req.output_path);
    let raw_prefix = req.script_raw_prefix.as_deref().unwrap_or("");
    let scripts_dir = req.scripts_dir.as_deref().unwrap_or("");
    if !req.script_path_suffix_map.is_empty() && !raw_prefix.is_empty() && !scripts_dir.is_empty() {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let pinned =
            pin_script_paths_in_text(&text, &req.script_path_suffix_map, raw_prefix, scripts_dir);
        if !crate::safe_write_file_internal(path, &pinned, true) {
            return false;
        }
    }
    finalize_devtools(path)
}

pub fn process_merge_bundle(req: &MergeBundleRequest) -> bool {
    match req.op.as_str() {
        "upstream_merge" => merge_upstream(req),
        "promax_source_merge" => promax_source_merge(req),
        "youtube_merge" => merge_youtube(req),
        "devtools_merge" => devtools_merge(req),
        other => {
            eprintln!(
                "\x1b[0;31m[ERROR]\x1b[0m unknown merge_bundles op: {}",
                other
            );
            false
        }
    }
}

pub fn run_merge_bundle_json(json: &str) -> bool {
    match serde_json::from_str::<MergeBundleRequest>(json) {
        Ok(req) => process_merge_bundle(&req),
        Err(e) => {
            eprintln!("\x1b[0;31m[ERROR]\x1b[0m merge_bundles JSON: {}", e);
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ModuleSectionPub, combine_metadata, filter_invalid_lines, hostname_tokens, write_module,
    };
    use std::collections::HashMap;

    #[test]
    fn metadata_truncation_does_not_split_utf8_characters() {
        for character in ["地", "🇰"] {
            let mut meta = HashMap::new();
            meta.insert(
                "arguments-desc".to_string(),
                format!("{}{}", "a".repeat(3799 - "[fixture]\\n".len()), character),
            );
            let (_, args_desc, _) = combine_metadata(&[("fixture".to_string(), meta)]);
            assert!(args_desc.ends_with("…\\n(see upstream docs for full details)"));
            assert!(!args_desc.contains(character));
        }
    }

    #[test]
    fn hostname_tokens_remove_module_merge_directives() {
        assert_eq!(
            hostname_tokens("hostname = %APPEND% *.googlevideo.com, youtubei.googleapis.com"),
            [
                "*.googlevideo.com".to_string(),
                "youtubei.googleapis.com".to_string()
            ]
        );
    }

    #[test]
    fn write_module_drops_only_invalid_upstream_rule_lines() {
        let path = std::env::temp_dir().join(format!(
            "script-hub-merge-invalid-rule-{}.sgmodule",
            std::process::id()
        ));
        let sections = [ModuleSectionPub {
            name: "Rule".to_string(),
            lines: vec![
                "DOMAIN,10.10.34.34,REJECT".to_string(),
                "DOMAIN,ads.example,REJECT".to_string(),
            ],
        }];

        assert!(write_module(
            &path,
            &["#!name=fixture".to_string()],
            &sections,
            true
        ));
        let output = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(path).unwrap();

        assert!(!output.contains("DOMAIN,10.10.34.34,REJECT"));
        assert!(output.contains("DOMAIN,ads.example,REJECT"));
    }

    #[test]
    fn invalid_upstream_diagnostics_include_section_line_and_error_code() {
        let sections = [ModuleSectionPub {
            name: "Rule".to_string(),
            lines: vec![
                "NOT_A_SURGE_RULE".to_string(),
                "DOMAIN,ads.example,REJECT".to_string(),
            ],
        }];

        let (filtered, dropped, diagnostics) = filter_invalid_lines(&sections);

        assert_eq!(dropped, 1);
        assert_eq!(diagnostics, ["Rule:1 (invalid-rule)"]);
        assert_eq!(filtered[0].lines, ["DOMAIN,ads.example,REJECT"]);
    }

    #[test]
    fn invalid_upstream_diagnostics_keep_only_three_samples() {
        let sections = [ModuleSectionPub {
            name: "Rule".to_string(),
            lines: vec!["NOT_A_SURGE_RULE".to_string(); 4],
        }];

        let (_, dropped, diagnostics) = filter_invalid_lines(&sections);

        assert_eq!(dropped, 4);
        assert_eq!(diagnostics.len(), 3);
        assert_eq!(diagnostics[2], "Rule:3 (invalid-rule)");
    }
}
