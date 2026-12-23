use once_cell::sync::Lazy;
use regex::Regex;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::Path;
use walkdir::WalkDir;

pub(crate) mod surge_options;

static EXPLICIT_CDN_REF_REGEX: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?i)https://cdn\.jsdelivr\.net/gh/([^/]+)/([^/@]+)@refs/(?:heads|tags)/([^/]+)/"#)
        .unwrap()
});

static MOCK_REPLACEMENTS: Lazy<Vec<(Regex, &'static str)>> = Lazy::new(|| {
    vec![
        (Regex::new(r#"(?i)https://(?:raw\.githubusercontent\.com|cdn\.jsdelivr\.net/gh)/[^"'\s]+/reject-200\.txt"#).unwrap(), "https://cdn.jsdelivr.net/gh/nowaytouse/script_hub@master/modules/source/mocks/reject-200.txt"),
        (Regex::new(r#"(?i)https://(?:raw\.githubusercontent\.com|cdn\.jsdelivr\.net/gh)/[^"'\s]+/blank\.txt"#).unwrap(), "https://cdn.jsdelivr.net/gh/nowaytouse/script_hub@master/modules/source/mocks/blank.txt"),
        (Regex::new(r#"(?i)https://(?:raw\.githubusercontent\.com|cdn\.jsdelivr\.net/gh)/[^"'\s]+/reject-dict\.json"#).unwrap(), "https://cdn.jsdelivr.net/gh/nowaytouse/script_hub@master/modules/source/mocks/reject-dict.json"),
        (Regex::new(r#"(?i)https://(?:raw\.githubusercontent\.com|cdn\.jsdelivr\.net/gh)/[^"'\s]+/reject-img\.gif"#).unwrap(), "https://cdn.jsdelivr.net/gh/nowaytouse/script_hub@master/modules/source/mocks/reject-img.gif"),
        (Regex::new(r#"(?i)https://(?:raw\.githubusercontent\.com|cdn\.jsdelivr\.net/gh)/[^"'\s]+/blank_dict\.json\.js"#).unwrap(), "https://cdn.jsdelivr.net/gh/nowaytouse/script_hub@master/modules/source/mocks/blank_dict.json.js"),
        (Regex::new(r#"(?i)https://(?:raw\.githubusercontent\.com|cdn\.jsdelivr\.net/gh)/[^"'\s]+/blank\.gif"#).unwrap(), "https://cdn.jsdelivr.net/gh/nowaytouse/script_hub@master/modules/source/mocks/blank.gif"),
        (Regex::new(r#"(?i)https://(?:raw\.githubusercontent\.com|cdn\.jsdelivr\.net/gh)/[^"'\s]+/blank_dict\.json"#).unwrap(), "https://cdn.jsdelivr.net/gh/nowaytouse/script_hub@master/modules/source/mocks/blank_dict.json"),
        (Regex::new(r#"(?i)https://ghproxy\.net/https://github\.com/([^/]+)/([^/]+)/releases/download/([^/]+)/([^"'\s]+\.[a-zA-Z0-9]+)"#).unwrap(), "https://github.com/${1}/${2}/releases/download/${3}/${4}"),
        (EXPLICIT_CDN_REF_REGEX.clone(), "https://cdn.jsdelivr.net/gh/${1}/${2}@${3}/"),
        (Regex::new(r#"(?i)https://raw\.githubusercontent\.com/([^/]+)/([^/]+)/(?:refs/(?:heads|tags)/)?([^/]+)/([^"'\s]+\.[a-zA-Z0-9]+)"#).unwrap(), "https://cdn.jsdelivr.net/gh/${1}/${2}@${3}/${4}"),
        (Regex::new(r#"(?i)(^|[^/])https://github\.com/([^/]+)/([^/]+)/raw/(?:refs/(?:heads|tags)/)?([^/]+)/([^"'\s]+\.[a-zA-Z0-9]+)"#).unwrap(), "${1}https://cdn.jsdelivr.net/gh/${2}/${3}@${4}/${5}"),
    ]
});

static RESOURCE_URL: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?i)(^|[^/a-z0-9])https?://(?:(?:[a-z0-9-]+\.)*jsdelivr\.net/gh|raw\.githubusercontent\.com|github\.com/[^/\s]+/[^/\s]+/raw)/[^\s"',\\]+"#).unwrap()
});
static GENERATED_DATE_SUFFIX: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\s*-\s*\[\d{4}-\d{2}-\d{2}(?:[ T]\d{2}:\d{2}:\d{2})?\]").unwrap());
static MODULE_NAME_KEY: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^#!name\s*=").unwrap());
static GENERATED_README_DATE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)(自动生成于\s*`|generated\s+(?:at|on)\s+`)[^`]+`|^> Generated `\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}`").unwrap()
});

fn is_volatile_metadata(line: &str) -> bool {
    let lower = line.trim().to_ascii_lowercase().replace(' ', "");
    [
        "#!date=",
        "#!version=20",
        "#!updated=",
        "#!last-updated=",
        "#!generated-at=",
    ]
    .iter()
    .any(|prefix| lower.starts_with(prefix))
}

fn strip_trailing_comment(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut quoted = None;
    let mut escaped = false;
    for index in 0..bytes.len() {
        let byte = bytes[index];
        if escaped {
            escaped = false;
            continue;
        }
        if byte == b'\\' && quoted.is_some() {
            escaped = true;
            continue;
        }
        if byte == b'"' || byte == b'\'' {
            if quoted == Some(byte) {
                quoted = None;
            } else if quoted.is_none() {
                quoted = Some(byte);
            }
            continue;
        }
        if quoted.is_none()
            && (byte == b'#' || (byte == b'/' && bytes.get(index + 1) == Some(&b'/')))
        {
            let preceded_by_space = index == 0 || bytes[index - 1].is_ascii_whitespace();
            if preceded_by_space {
                return line[..index].trim_end().to_string();
            }
        }
    }
    line.trim().to_string()
}

fn normalize_rule_spacing(line: &str) -> String {
    let mut output = String::with_capacity(line.len());
    let mut quoted = None;
    let mut pending_space = false;
    for character in line.chars() {
        if character == '"' || character == '\'' {
            if quoted == Some(character) {
                quoted = None;
            } else if quoted.is_none() {
                quoted = Some(character);
            }
            if pending_space {
                output.push(' ');
                pending_space = false;
            }
            output.push(character);
        } else if quoted.is_none() && character.is_whitespace() {
            pending_space = !output.ends_with(',');
        } else if quoted.is_none() && character == ',' {
            while output.ends_with(' ') {
                output.pop();
            }
            output.push(',');
            pending_space = false;
        } else {
            if pending_space {
                output.push(' ');
                pending_space = false;
            }
            output.push(character);
        }
    }
    output.trim().to_string()
}

fn normalize_assignment_key(line: &str) -> String {
    line.split_once('=').map_or_else(
        || line.trim().to_string(),
        |(key, value)| format!("{}={}", key.trim(), value.trim()),
    )
}

fn flush_force_http_engine_hosts(output: &mut Vec<String>, hosts: &mut Vec<String>) {
    if !hosts.is_empty() {
        output.push(format!(
            "force-http-engine-hosts = %APPEND% {}",
            hosts.join(", ")
        ));
        hosts.clear();
    }
}

pub(crate) fn normalize_force_http_engine_hosts(content: &str) -> String {
    let mut output = Vec::new();
    let mut in_general = false;
    let mut hosts = Vec::new();
    let mut seen = HashSet::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if in_general {
                flush_force_http_engine_hosts(&mut output, &mut hosts);
            }
            in_general = trimmed.eq_ignore_ascii_case("[General]");
            output.push(line.to_string());
            continue;
        }
        if in_general
            && let Some((key, value)) = trimmed.split_once('=')
            && key.trim().eq_ignore_ascii_case("force-http-engine-hosts")
            && let Some(value) = value.trim().strip_prefix("%APPEND%")
        {
            for host in value
                .split(',')
                .map(str::trim)
                .filter(|host| !host.is_empty())
            {
                if !host.starts_with("*:") && seen.insert(host.to_ascii_lowercase()) {
                    hosts.push(host.to_string());
                }
            }
            continue;
        }
        output.push(line.to_string());
    }
    if in_general {
        flush_force_http_engine_hosts(&mut output, &mut hosts);
    }
    let mut normalized = output.join("\n");
    if content.ends_with('\n') {
        normalized.push('\n');
    }
    normalized
}

fn canonical_json(value: serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Object(object) => {
            let mut sorted = BTreeMap::new();
            for (key, value) in object {
                let normalized = key.to_ascii_lowercase().replace(['-', '_'], "");
                if [
                    "updated",
                    "updatedat",
                    "generatedat",
                    "lastupdated",
                    "timestamp",
                ]
                .contains(&normalized.as_str())
                {
                    continue;
                }
                sorted.insert(key, canonical_json(value));
            }
            serde_json::Value::Object(sorted.into_iter().collect())
        }
        serde_json::Value::Array(values) => {
            serde_json::Value::Array(values.into_iter().map(canonical_json).collect())
        }
        value => value,
    }
}

fn canonical_adblock_catalog_json(value: serde_json::Value) -> serde_json::Value {
    let mut value = canonical_json(value);
    if let Some(feeds) = value
        .as_object_mut()
        .and_then(|object| object.get_mut("verified_rolling_feeds"))
        .and_then(serde_json::Value::as_object_mut)
    {
        for feed in feeds.values_mut() {
            if let Some(feed) = feed.as_object_mut() {
                feed.remove("version");
            }
        }
    }
    value
}

pub fn semantic_content_for_path_pub(path: &Path, text: &str) -> String {
    // The Helper publication guard also verifies upstream attribution and rule order.
    if path
        .parent()
        .is_some_and(|p| p.ends_with("rulesets/AdBlockHelper"))
    {
        return text.replace("\r\n", "\n");
    }
    if path.ends_with(crate::promax::threat_intel::DROP_PATH) {
        // Source and copyright changes must reach consumers even when all CIDRs are unchanged.
        return text
            .lines()
            .filter(|line| !line.starts_with("# Upstream-"))
            .collect::<Vec<_>>()
            .join("\n");
    }
    if path
        .extension()
        .is_some_and(|extension| extension == "json")
        && let Ok(value) = serde_json::from_str::<serde_json::Value>(text)
    {
        let canonical_value = if path.ends_with(Path::new("rulesets/AdBlock/catalog.json")) {
            canonical_adblock_catalog_json(value)
        } else {
            canonical_json(value)
        };
        if let Ok(canonical) = serde_json::to_string(&canonical_value) {
            return canonical;
        }
    }

    let is_module = path
        .extension()
        .is_some_and(|extension| matches!(extension.to_str(), Some("sgmodule" | "module")));
    let mut current_section = String::new();
    let mut lines = Vec::new();
    for line in text.lines() {
        let stripped = line.trim();
        // Attribution links are part of the published channel, unlike ordinary prose.
        if stripped.contains("://")
            && (is_module || path.extension().is_some_and(|ext| ext == "list"))
        {
            lines.extend(
                RESOURCE_URL
                    .captures_iter(stripped)
                    .map(|m| m[0][m[1].len()..].to_owned()),
            );
        }
        if stripped.is_empty() || stripped.starts_with("//") || is_volatile_metadata(stripped) {
            continue;
        }
        if is_module {
            if is_volatile_metadata(stripped) {
                continue;
            }
            if stripped.starts_with("#!") || (stripped.starts_with('[') && stripped.ends_with(']'))
            {
                if stripped.starts_with('[') {
                    current_section = stripped[1..stripped.len() - 1].to_ascii_lowercase();
                }
                let metadata = if MODULE_NAME_KEY.is_match(stripped) {
                    let normalized = GENERATED_DATE_SUFFIX.replace(stripped, "");
                    normalized.split_once('=').map_or_else(
                        || normalized.to_string(),
                        |(key, value)| format!("{}={}", key.trim(), value.trim()),
                    )
                } else {
                    stripped.split_once('=').map_or_else(
                        || stripped.to_string(),
                        |(key, value)| format!("{}={}", key.trim(), value.trim()),
                    )
                };
                lines.push(metadata);
                continue;
            }
            if stripped.starts_with('#') {
                continue;
            }
        } else if stripped.starts_with('#') {
            // Routing metadata and real rule counts must not be hidden as cosmetic changes.
            if path
                .extension()
                .is_some_and(|extension| extension == "list")
                && let Some((key, value)) = stripped.trim_start_matches('#').trim().split_once(':')
                && matches!(key.trim(), "Policy" | "Node" | "Rules" | "Total Rules")
            {
                lines.push(format!("# {}: {}", key.trim(), value.trim()));
            }
            continue;
        }
        let canonical = if path.extension().is_some_and(|extension| extension == "md") {
            GENERATED_README_DATE
                .replace(stripped, "generated-at `<volatile>`")
                .to_string()
        } else if is_module && current_section == "rule" {
            normalize_rule_spacing(&strip_trailing_comment(stripped))
        } else if is_module && matches!(current_section.as_str(), "general" | "host" | "mitm") {
            normalize_assignment_key(&normalize_rule_spacing(&strip_trailing_comment(stripped)))
        } else if is_module && current_section == "script" {
            normalize_assignment_key(&strip_trailing_comment(stripped))
        } else {
            strip_trailing_comment(stripped)
        };
        if !canonical.is_empty() {
            lines.push(canonical);
        }
    }

    if path
        .extension()
        .is_some_and(|extension| extension == "list")
    {
        let mut unique = BTreeSet::new();
        unique.extend(lines);
        return unique.into_iter().collect::<Vec<_>>().join("\n");
    }
    lines.join("\n")
}

pub fn get_semantic_content_pub(text: &str) -> String {
    semantic_content_for_path_pub(Path::new("ruleset.list"), text)
}

pub fn is_pipeline_source_path_pub(path: &Path) -> bool {
    let path = path.to_string_lossy().replace('\\', "/");
    path.contains("/rulesets/Sources/") || path.contains("/modules/source/")
}

fn safe_write_file(path: &Path, content: &str) -> std::io::Result<()> {
    if path.exists()
        && let Ok(old_content) = fs::read_to_string(path)
    {
        let old_stripped = semantic_content_for_path_pub(path, &old_content);
        let new_stripped = semantic_content_for_path_pub(path, content);
        if old_stripped == new_stripped {
            return Ok(());
        }
    }
    if crate::safe_write_file_internal(path, content, true) {
        Ok(())
    } else {
        Err(std::io::Error::other(format!(
            "atomic URL rewrite failed for {}",
            path.display()
        )))
    }
}

fn is_github_source(path: &Path) -> bool {
    path.parent().is_some_and(|dir| dir.ends_with("github"))
}

pub(crate) fn github_variant(content: &str) -> std::borrow::Cow<'_, str> {
    module_variant(&surge_options::project(content, false, false), false).into()
}

pub(crate) fn module_variant(content: &str, cdn: bool) -> String {
    rewrite_module(content, cdn, false)
}

fn github_file(url: &str) -> Option<(&str, &str, &str, &str)> {
    let (host, rest) = url.strip_prefix("https://")?.split_once('/')?;
    let parts = if host.to_ascii_lowercase().ends_with(".jsdelivr.net") {
        let rest = rest.strip_prefix("gh/")?;
        let (owner, rest) = rest.split_once('/')?;
        let (project, path) = rest.split_once('/')?;
        let (repo, reference) = project.split_once('@')?;
        let (reference, path) = if reference == "refs" {
            path.strip_prefix("heads/")
                .or_else(|| path.strip_prefix("tags/"))?
                .split_once('/')?
        } else {
            (reference, path)
        };
        (owner, repo, reference, path)
    } else {
        let (owner, rest) = rest.split_once('/')?;
        let (repo, rest) = rest.split_once('/')?;
        let rest = if host.eq_ignore_ascii_case("github.com") {
            rest.strip_prefix("raw/")?
        } else if host.eq_ignore_ascii_case("raw.githubusercontent.com") {
            rest
        } else {
            return None;
        };
        let rest = rest
            .strip_prefix("refs/heads/")
            .or_else(|| rest.strip_prefix("refs/tags/"))
            .unwrap_or(rest);
        let (reference, path) = rest.split_once('/')?;
        (owner, repo, reference, path)
    };
    let (owner, repo, reference, path) = parts;
    // CDN version ranges and aliases are not necessarily Git refs.
    if [owner, repo, reference]
        .into_iter()
        .chain(path.split('/'))
        .any(|s| {
            matches!(s, "" | "." | "..")
                || !s.chars().all(|c| {
                    c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | '%' | '~' | '(' | ')')
                })
        })
        || reference == "latest"
        || reference.contains(['%', '~'])
        || reference
            .trim_start_matches('v')
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_digit)
            && reference.split('.').count() < 3
            && !(reference.len() == 40 && reference.bytes().all(|byte| byte.is_ascii_hexdigit()))
    {
        return None;
    }
    Some(parts)
}

// Keep the match expression intact; only a literal redirect target is a resource.
fn resource_part<'a>(line: &'a str, in_url_rewrite: &mut bool) -> &'a str {
    let trimmed = line.trim();
    if trimmed.starts_with('[') && trimmed.ends_with(']') {
        *in_url_rewrite = trimmed.eq_ignore_ascii_case("[URL Rewrite]");
    }
    if *in_url_rewrite && !trimmed.starts_with(['#', ';']) && !trimmed.starts_with("//") {
        return line
            .trim_start()
            .split_once(char::is_whitespace)
            .map_or("", |(_, target)| target);
    }
    line
}

fn resources(content: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut in_url_rewrite = false;
    content
        .lines()
        .enumerate()
        .map(move |(i, line)| (i + 1, resource_part(line, &mut in_url_rewrite)))
        .filter(|(_, line)| line.contains("://"))
        .flat_map(|(i, line)| {
            RESOURCE_URL.captures_iter(line).map(move |m| {
                let whole = m.get(0).unwrap().as_str();
                (i, &whole[m[1].len()..])
            })
        })
}

pub(crate) fn validate_channel(path: &Path, content: &str) -> Result<(), String> {
    if surge_options::applies(path) {
        let plain = surge_options::canonical(content, !is_github_source(path));
        if publication_variant(path, &plain)? != content {
            return Err("missing or inconsistent Surge resource options".into());
        }
        return Ok(());
    }
    check_origin(path, content)
}

fn check_origin(path: &Path, content: &str) -> Result<(), String> {
    let origin = if is_github_source(path) {
        "https://raw.githubusercontent.com/"
    } else {
        "https://cdn.jsdelivr.net/gh/"
    };
    if let Some((line, _)) = resources(content).find(|(_, url)| !url.starts_with(origin)) {
        return Err(format!(
            "wrong GitHub resource channel at line {line}; expected {origin}"
        ));
    }
    Ok(())
}

pub(crate) fn same_module_resources(cdn: &str, raw: &str) -> bool {
    let raw = surge_options::project(raw, false, false);
    resources(&github_variant(cdn))
        .map(|(_, url)| url)
        .eq(resources(&raw).map(|(_, url)| url))
}

pub(crate) fn publication_variant(path: &Path, content: &str) -> Result<String, String> {
    let plain = surge_options::canonical(content, false);
    let body = module_variant(&plain, !is_github_source(path));
    check_origin(path, &body).map_err(|error| format!("{}: {error}", path.display()))?;
    if surge_options::applies(path) {
        return surge_options::render(path, &body);
    }
    Ok(body)
}

fn rewrite_module(content: &str, cdn: bool, normalize_mocks: bool) -> String {
    let mut in_url_rewrite = false;
    let mut output = String::with_capacity(content.len());
    for line in content.split_inclusive('\n') {
        let resources = resource_part(line, &mut in_url_rewrite);
        if !resources.contains("https://") {
            output.push_str(line);
            continue;
        }
        output.push_str(&line[..line.len() - resources.len()]);
        let mocks = normalize_mocks
            && !line.trim_start().starts_with(['#', ';'])
            && !line.trim_start().starts_with("//");
        let rewritten = RESOURCE_URL.replace_all(resources, |caps: &regex::Captures<'_>| {
            let prefix = &caps[1];
            let original = &caps[0][prefix.len()..];
            // Only preserve generated content stamps, never forward arbitrary query parameters.
            let original = original.split_once("?v=").filter(|(_, v)| {
                v.len() == 16 && v.bytes().all(|b| b.is_ascii_hexdigit())
            }).map_or(original, |(base, _)| base);
            let stamp = &caps[0][prefix.len() + original.len()..];
            if original.contains(['?', '#', '[', ']', '{', '}', '$', '^', '*', '|']) {
                return caps[0].to_owned();
            }
            let url = if mocks {
                MOCK_REPLACEMENTS[..7]
                    .iter()
                    .find_map(|(re, target)| re.is_match(original).then_some(*target))
                    .unwrap_or(original)
            } else {
                original
            };
            let Some((owner, repo, reference, path)) = github_file(url) else {
                return caps[0].to_owned();
            };
            if cdn {
                format!("{prefix}https://cdn.jsdelivr.net/gh/{owner}/{repo}@{reference}/{path}{stamp}")
            } else {
                format!(
                    "{prefix}https://raw.githubusercontent.com/{owner}/{repo}/{reference}/{path}{stamp}"
                )
            }
        });
        output.push_str(&rewritten);
    }
    output
}

pub fn copy_github_variants(root_dir: &str) -> Result<(), String> {
    let root = Path::new(root_dir);
    let modules_dir = root.join("modules");
    let rulesets_dir = root.join("rulesets");

    let frozen = crate::promax::compatibility_shards(root)?;
    let dirs_to_copy = vec![
        modules_dir.join("surge").join("amplify_nexus"),
        modules_dir.join("surge").join("head_expanse"),
        modules_dir.join("surge").join("narrow_pierce"),
        rulesets_dir.join("RULE-SET"),
        rulesets_dir.join("AdBlock"),
    ];

    let skip_copy: HashSet<&str> = [
        "🚫 Universal Ad-Blocking Rules Dependency Component PROMAX (Kali-style).sgmodule",
        "🚫 Universal Ad-Blocking Rules Dependency Component PROMAX (Kali-style).module",
    ]
    .iter()
    .cloned()
    .collect();

    for dir in dirs_to_copy {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries.collect::<Result<Vec<_>, _>>(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("cannot scan {}: {error}", dir.display())),
        }
        .map_err(|error| format!("cannot enumerate {}: {error}", dir.display()))?;
        let github_dir = dir.join("github");
        let mut expected = HashSet::new();
        fs::create_dir_all(&github_dir)
            .map_err(|error| format!("cannot create {}: {error}", github_dir.display()))?;

        for entry in entries {
            let file_type = entry
                .file_type()
                .map_err(|error| format!("cannot inspect {}: {error}", entry.path().display()))?;
            let file_name_os = entry.file_name();
            let file_name = file_name_os.to_string_lossy();

            if file_type.is_dir() || file_name == "github" || frozen.contains(&entry.path()) {
                continue;
            }

            if file_name.ends_with(".sgmodule")
                || file_name.ends_with(".module")
                || file_name.ends_with(".list")
            {
                expected.insert(file_name.into_owned());
                if skip_copy.contains(file_name_os.to_string_lossy().as_ref()) {
                    continue;
                }
                let src_path = entry.path();
                let dest_path = github_dir.join(file_name_os);

                let content = fs::read_to_string(&src_path).map_err(|error| {
                    format!("cannot read mirror source {}: {error}", src_path.display())
                })?;
                if !content.contains("://") {
                    safe_write_file(&dest_path, &content).map_err(|error| {
                        format!("cannot write {}: {error}", dest_path.display())
                    })?;
                    continue;
                }
                let cdn = publication_variant(&src_path, &content)?;
                let new_content = publication_variant(&dest_path, &cdn)?;
                if cdn != content {
                    safe_write_file(&src_path, &cdn)
                        .map_err(|error| format!("cannot write {}: {error}", src_path.display()))?;
                }
                safe_write_file(&dest_path, &new_content)
                    .map_err(|error| format!("cannot write {}: {error}", dest_path.display()))?;
            }
        }

        let entries = fs::read_dir(&github_dir)
            .map_err(|error| format!("cannot scan {}: {error}", github_dir.display()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| format!("cannot enumerate {}: {error}", github_dir.display()))?;
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            if entry.path().is_file()
                && (name.ends_with(".sgmodule")
                    || name.ends_with(".module")
                    || name.ends_with(".list"))
                && !expected.contains(&name)
            {
                fs::remove_file(entry.path()).map_err(|error| {
                    format!(
                        "cannot remove stale mirror {}: {error}",
                        entry.path().display()
                    )
                })?;
            }
        }
    }
    Ok(())
}

pub(crate) fn normalize_cdn_urls(content: String) -> String {
    rewrite_module(&content, true, true)
}

pub fn run_url_rewrites(directory: &str) -> i32 {
    let path = Path::new(directory);
    if !path.exists() {
        return 0;
    }

    let frozen = if let Some(root) = path.parent().filter(|_| path.ends_with("rulesets")) {
        match crate::promax::compatibility_shards(root) {
            Ok(paths) => paths,
            Err(error) => {
                eprintln!("[ERROR] Cannot check frozen PROMAX inputs: {error}");
                return -1;
            }
        }
    } else {
        HashSet::new()
    };
    let valid_exts: HashSet<&str> = ["sgmodule", "module", "list", "conf", "json", "md"]
        .iter()
        .cloned()
        .collect();
    let mut modified_count = 0;

    for entry in WalkDir::new(directory) {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                eprintln!("[ERROR] URL rewrite traversal failed: {error}");
                return -1;
            }
        };
        let entry_path = entry.path();
        if frozen.contains(entry_path) {
            continue;
        }
        if entry_path
            .components()
            .any(|part| part.as_os_str() == "shadowrocket")
        {
            continue;
        }

        if entry.file_type().is_dir() {
            continue;
        }

        if entry_path.to_string_lossy().contains(".git") {
            continue;
        }
        if is_pipeline_source_path_pub(entry_path) {
            continue;
        }

        if let Some(ext) = entry_path.extension().and_then(|e| e.to_str()) {
            if !valid_exts.contains(ext) {
                continue;
            }
        } else {
            continue;
        }

        let content = match fs::read_to_string(entry_path) {
            Ok(content) => content,
            Err(error) => {
                eprintln!(
                    "[ERROR] cannot read {} for URL rewriting: {error}",
                    entry_path.display()
                );
                return -1;
            }
        };
        let orig_content = content.clone();
        let mut new_content = if entry_path
            .extension()
            .is_some_and(|extension| matches!(extension.to_str(), Some("sgmodule" | "module")))
        {
            normalize_force_http_engine_hosts(&content)
        } else {
            content
        };

        if entry_path
            .extension()
            .is_some_and(|ext| ext == "sgmodule" || ext == "module")
        {
            let github = is_github_source(entry_path);
            let plain = surge_options::canonical(&new_content, !github);
            new_content = rewrite_module(&plain, !github, !github);
            if surge_options::applies(entry_path) {
                new_content = match publication_variant(entry_path, &new_content) {
                    Ok(body) => body,
                    Err(error) => {
                        eprintln!("[ERROR] {error}");
                        return -1;
                    }
                };
            }
        } else if entry_path.extension().is_some_and(|ext| ext == "list")
            || is_github_source(entry_path)
        {
            if new_content.contains("://") {
                new_content = module_variant(&new_content, !is_github_source(entry_path));
            }
        } else if entry_path.ends_with("AdBlock/catalog.json")
            || entry_path.ends_with("AdBlock/README.md")
        {
            // These indexes intentionally advertise both channels.
            continue;
        } else {
            for (pattern, replacement) in MOCK_REPLACEMENTS.iter() {
                new_content = pattern.replace_all(&new_content, *replacement).into_owned();
            }
        }

        if new_content != orig_content {
            if let Err(error) = safe_write_file(entry_path, &new_content) {
                eprintln!("[ERROR] cannot rewrite {}: {error}", entry_path.display());
                return -1;
            }
            modified_count += 1;
        }
    }
    modified_count
}

#[cfg(test)]
mod tests {
    use super::{
        MOCK_REPLACEMENTS, copy_github_variants, is_pipeline_source_path_pub,
        normalize_force_http_engine_hosts, run_url_rewrites, semantic_content_for_path_pub,
    };
    use std::fs;
    use std::path::Path;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn semantic_compare_ignores_dates_comments_and_list_order() {
        let old = "#!name=Rules - [2026-08-11]\n#!date=2026-08-11 10:00:00\nDOMAIN,b.example # source\nDOMAIN,a.example\n";
        let new = "#!name=Rules - [2026-08-12]\n#!date = 2026-08-12 10:00:00\n// generated\nDOMAIN,a.example\nDOMAIN,b.example # refreshed\n";
        assert_eq!(
            semantic_content_for_path_pub(Path::new("rules.list"), old),
            semantic_content_for_path_pub(Path::new("rules.list"), new)
        );
    }

    #[test]
    fn semantic_compare_keeps_real_module_rule_changes() {
        let old =
            "#!name=Rules - [2026-08-11]\n#!date=2026-08-11\n[Rule]\nDOMAIN,a.example,REJECT\n";
        let new =
            "#!name=Rules - [2026-08-12]\n#!date=2026-08-12\n[Rule]\nDOMAIN,b.example,REJECT\n";
        assert_ne!(
            semantic_content_for_path_pub(Path::new("rules.sgmodule"), old),
            semantic_content_for_path_pub(Path::new("rules.sgmodule"), new)
        );
    }

    #[test]
    fn semantic_compare_ignores_module_rule_formatting() {
        let old = "#!name=Rules\n[Rule]\nDOMAIN-SUFFIX,alpha.example,REJECT\n";
        let new =
            "#!name = Rules\n[Rule]\n  DOMAIN-SUFFIX , alpha.example , REJECT  # reformatted\n";
        assert_eq!(
            semantic_content_for_path_pub(Path::new("rules.sgmodule"), old),
            semantic_content_for_path_pub(Path::new("rules.sgmodule"), new)
        );
    }

    #[test]
    fn semantic_compare_ignores_safe_module_section_alignment() {
        let old = "#!name=Module\n[General]\ndns-server = %APPEND% 1.1.1.1, 8.8.8.8\n[Script]\njob = type=http-request,pattern=^https://example.test\n[MITM]\nhostname = %APPEND% api.example.test, www.example.test\n";
        let new = "#!name = Module\n[General]\n dns-server=%APPEND% 1.1.1.1,8.8.8.8 \n[Script]\njob        =    type=http-request,pattern=^https://example.test\n[MITM]\nhostname=%APPEND% api.example.test,www.example.test\n";
        assert_eq!(
            semantic_content_for_path_pub(Path::new("module.sgmodule"), old),
            semantic_content_for_path_pub(Path::new("module.sgmodule"), new)
        );
    }

    #[test]
    fn force_http_engine_hosts_are_merged_and_global_port_wildcards_removed() {
        let input = "#!name=tools\n[General]\nforce-http-engine-hosts = %APPEND% boxjs.com, *.boxjs.com\nforce-http-engine-hosts = %APPEND% *.boxjs.com, script.hub, *:8082\n[MITM]\nhostname = script.hub\n";
        let normalized = normalize_force_http_engine_hosts(input);
        assert_eq!(normalized.matches("force-http-engine-hosts").count(), 1);
        assert!(
            normalized
                .contains("force-http-engine-hosts = %APPEND% boxjs.com, *.boxjs.com, script.hub")
        );
        assert!(!normalized.contains("*:8082"));
    }

    #[test]
    fn generated_catalog_readme_ignores_only_its_timestamp() {
        let path = Path::new("rulesets/AdBlock/README.md");
        let old = "> Generated `2026-11-01 22:33:07` · [`catalog.json`](catalog.json)\n| Ads | ads.list | 10 |\n";
        let date_only = old.replace("2026-11-01 22:33:07", "2026-11-02 01:02:03");
        assert_eq!(
            semantic_content_for_path_pub(path, old),
            semantic_content_for_path_pub(path, &date_only)
        );
        assert_ne!(
            semantic_content_for_path_pub(path, old),
            semantic_content_for_path_pub(path, &date_only.replace("| 10 |", "| 11 |"))
        );
        assert_ne!(
            semantic_content_for_path_pub(path, old),
            semantic_content_for_path_pub(
                path,
                &date_only.replace("(catalog.json)", "(other.json)")
            )
        );
        assert_ne!(
            semantic_content_for_path_pub(path, "Generated `v1`"),
            semantic_content_for_path_pub(path, "Generated `v2`")
        );
        let target = std::env::temp_dir().join(format!(
            "script-hub-readme-noop-{}-{}.md",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(&target, old).unwrap();
        super::safe_write_file(&target, &date_only).unwrap();
        let retained = std::fs::read_to_string(&target).unwrap();
        std::fs::remove_file(&target).unwrap();
        assert_eq!(retained, old);
    }

    #[test]
    fn semantic_compare_ignores_catalog_timestamps_but_keeps_counts() {
        let old = r#"{"updated":"2026-08-11","rule_count":10}"#;
        let date_only = r#"{"updated":"2026-08-12","rule_count":10}"#;
        let changed = r#"{"updated":"2026-08-12","rule_count":11}"#;
        let path = Path::new("rulesets/AdBlock/catalog.json");
        assert_eq!(
            semantic_content_for_path_pub(path, old),
            semantic_content_for_path_pub(path, date_only)
        );
        assert_ne!(
            semantic_content_for_path_pub(path, old),
            semantic_content_for_path_pub(path, changed)
        );
    }

    #[test]
    fn adblock_catalog_compare_ignores_only_rolling_feed_versions() {
        let old = r#"{"version":1,"verified_rolling_feeds":{"ThreatIntel_TIF":{"version":"2026-10-20T00:00:00Z","source":"https://feed.example/tif","declared_entries":100}}}"#;
        let version_only = r#"{"version":1,"verified_rolling_feeds":{"ThreatIntel_TIF":{"version":"2026-10-21T00:00:00Z","source":"https://feed.example/tif","declared_entries":100}}}"#;
        let changed_count = r#"{"version":1,"verified_rolling_feeds":{"ThreatIntel_TIF":{"version":"2026-10-21T00:00:00Z","source":"https://feed.example/tif","declared_entries":101}}}"#;
        let changed_source = r#"{"version":1,"verified_rolling_feeds":{"ThreatIntel_TIF":{"version":"2026-10-21T00:00:00Z","source":"https://other.example/tif","declared_entries":100}}}"#;
        let changed_membership = r#"{"version":1,"verified_rolling_feeds":{"ThreatIntel_Ultimate":{"version":"2026-10-21T00:00:00Z","source":"https://feed.example/tif","declared_entries":100}}}"#;
        let changed_catalog_version = r#"{"version":2,"verified_rolling_feeds":{"ThreatIntel_TIF":{"version":"2026-10-21T00:00:00Z","source":"https://feed.example/tif","declared_entries":100}}}"#;
        let path = Path::new("rulesets/AdBlock/catalog.json");
        let semantic = |json| semantic_content_for_path_pub(path, json);

        assert_eq!(semantic(old), semantic(version_only));
        assert_ne!(semantic(old), semantic(changed_count));
        assert_ne!(semantic(old), semantic(changed_source));
        assert_ne!(semantic(old), semantic(changed_membership));
        assert_ne!(semantic(old), semantic(changed_catalog_version));
        assert_ne!(
            semantic_content_for_path_pub(Path::new("other.json"), r#"{"version":1}"#),
            semantic_content_for_path_pub(Path::new("other.json"), r#"{"version":2}"#)
        );
    }

    #[test]
    fn source_inputs_are_not_rewritten_as_published_artifacts() {
        assert!(is_pipeline_source_path_pub(Path::new(
            "/repo/rulesets/Sources/Links/AdBlock_sources.list"
        )));
        assert!(is_pipeline_source_path_pub(Path::new(
            "/repo/modules/source/local/YouTube.ADBlock.sgmodule"
        )));
        assert!(!is_pipeline_source_path_pub(Path::new(
            "/repo/modules/surge/head_expanse/PROMAX.sgmodule"
        )));
    }

    #[test]
    fn published_release_urls_are_official_and_stale_mirrors_are_pruned() {
        let proxied =
            "https://ghproxy.net/https://github.com/example/tool/releases/download/v1/a.js";
        let official = MOCK_REPLACEMENTS
            .iter()
            .fold(proxied.to_string(), |value, (re, replacement)| {
                re.replace_all(&value, *replacement).to_string()
            });
        assert_eq!(
            official,
            "https://github.com/example/tool/releases/download/v1/a.js"
        );

        let id = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("github-mirror-prune-{id}"));
        let dir = root.join("rulesets/AdBlock");
        let github = dir.join("github");
        fs::create_dir_all(&github).unwrap();
        fs::write(dir.join("Current.list"), "DOMAIN,current.example\n").unwrap();
        fs::write(github.join("Stale.list"), "DOMAIN,stale.example\n").unwrap();
        let promax =
            "🚫 Universal Ad-Blocking Rules Dependency Component PROMAX (Kali-style).sgmodule";
        fs::write(dir.join(promax), "#!name=PROMAX\n").unwrap();
        fs::write(github.join(promax), "#!name=PROMAX GitHub\n").unwrap();

        copy_github_variants(root.to_str().unwrap()).unwrap();

        assert!(github.join("Current.list").is_file());
        assert!(github.join(promax).is_file());
        assert!(!github.join("Stale.list").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn explicit_github_refs_do_not_become_a_branch_named_refs() {
        for input in [
            "https://raw.githubusercontent.com/owner/repo/refs/heads/main/a.list",
            "https://github.com/owner/repo/raw/refs/heads/main/a.list",
            "https://cdn.jsdelivr.net/gh/owner/repo@refs/heads/main/a.list",
        ] {
            let rewritten = MOCK_REPLACEMENTS
                .iter()
                .fold(input.to_string(), |value, (re, replacement)| {
                    re.replace_all(&value, *replacement).to_string()
                });
            assert_eq!(
                rewritten,
                "https://cdn.jsdelivr.net/gh/owner/repo@main/a.list"
            );
        }
    }

    #[test]
    fn failed_mirror_source_read_preserves_existing_mirrors() {
        let id = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("github-mirror-read-failure-{id}"));
        let dir = root.join("rulesets/RULE-SET");
        let github = dir.join("github");
        fs::create_dir_all(&github).unwrap();
        fs::write(dir.join("Invalid.list"), [0xff]).unwrap();
        fs::write(github.join("Existing.list"), "DOMAIN,existing.test\n").unwrap();

        assert!(copy_github_variants(root.to_str().unwrap()).is_err());
        assert_eq!(
            fs::read_to_string(github.join("Existing.list")).unwrap(),
            "DOMAIN,existing.test\n"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn mirror_write_failure_is_not_reported_as_success() {
        let id = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("github-mirror-write-failure-{id}"));
        let dir = root.join("rulesets/RULE-SET");
        fs::create_dir_all(dir.join("github/Current.list")).unwrap();
        fs::write(dir.join("Current.list"), "DOMAIN,current.test\n").unwrap();

        assert!(copy_github_variants(root.to_str().unwrap()).is_err());
        assert!(dir.join("github/Current.list").is_dir());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn unreadable_rewrite_input_returns_failure() {
        let id = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("url-rewrite-read-failure-{id}"));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("Invalid.list"), [0xff]).unwrap();

        assert_eq!(run_url_rewrites(root.to_str().unwrap()), -1);
        assert_eq!(fs::read(root.join("Invalid.list")).unwrap(), [0xff]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn github_outputs_normalize_refs_without_replacing_raw_mirrors() {
        let id = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("url-rewrite-github-refs-{id}"));
        fs::create_dir_all(root.join("github")).unwrap();
        let raw = "https://raw.githubusercontent.com/owner/repo/main/a.js";
        let cdn = "https://cdn.jsdelivr.net/gh/owner/repo@refs/heads/main/b.js";
        let mirror = root.join("github/Example.sgmodule");
        let canonical = root.join("Example.sgmodule");
        fs::write(&mirror, format!("{raw}\n{cdn}\n")).unwrap();
        fs::write(&canonical, format!("{cdn}\n")).unwrap();

        assert_eq!(run_url_rewrites(root.to_str().unwrap()), 2);
        let content = fs::read_to_string(mirror).unwrap();
        assert!(content.contains(raw));
        assert!(content.contains("https://raw.githubusercontent.com/owner/repo/main/b.js"));
        assert!(!fs::read_to_string(canonical).unwrap().contains("@refs/"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn exports_follow_upstream_in_both_channels_without_changing_match_patterns() {
        let root = std::env::temp_dir().join(format!("module-channels-{}", std::process::id()));
        let dir = root.join("modules/surge/narrow_pierce");
        fs::create_dir_all(&dir).unwrap();
        let cdn = dir.join("Example.sgmodule");
        let raw = dir.join("github/Example.sgmodule");
        for name in ["old", "new"] {
            let source = format!(
                "# Source: https://github.com/a/b/raw/refs/heads/main/{name}.sgmodule\n#!arguments-desc=https://fastly.jsdelivr.net/gh/a/b@main/{name}.js\\n说明\n[URL Rewrite]\n  ^https://example.org/   https://raw.githubusercontent.com/a/b/main/{name}.html 302\n"
            );
            fs::write(&cdn, &source).unwrap();
            copy_github_variants(root.to_str().unwrap()).unwrap();
            for (path, prefix) in [
                (&cdn, "https://cdn.jsdelivr.net/gh/a/b@main/"),
                (&raw, "https://raw.githubusercontent.com/a/b/main/"),
            ] {
                let body = fs::read_to_string(path).unwrap();
                assert_eq!(body.matches(prefix).count(), 3);
                assert!(body.contains(&format!("{name}.js\\n说明")));
                assert!(body.contains(&format!(
                    "  ^https://example.org/   {prefix}{name}.html 302\n"
                )));
                assert_eq!(super::publication_variant(path, &body).unwrap(), body);
                super::validate_channel(path, &body).unwrap();
            }
        }
        let previous = fs::read(&raw).unwrap();
        let source = fs::read_to_string(&cdn).unwrap();
        let body = fs::read_to_string(&raw).unwrap();
        assert!(super::same_module_resources(&source, &body));
        assert!(!super::same_module_resources(
            &source,
            &body.replace("new.js", "old.js")
        ));
        fs::write(
            &cdn,
            "x = script-path=https://cdn.jsdelivr.net/gh/a/b@latest/file.js?token=secret\n",
        )
        .unwrap();
        let error = copy_github_variants(root.to_str().unwrap()).unwrap_err();
        assert!(error.contains("line 1") && !error.contains("secret"));
        assert_eq!(fs::read(&raw).unwrap(), previous);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn shadowrocket_mirrors_and_sources_are_left_untouched() {
        let root = std::env::temp_dir().join(format!("frozen-shadowrocket-{}", std::process::id()));
        let dir = root.join("modules/shadowrocket/head_expanse");
        fs::create_dir_all(dir.join("github")).unwrap();
        let source = dir.join("Example.module");
        let mirror = dir.join("github/Example.module");
        let content = "https://raw.githubusercontent.com/owner/repo/main/a.js\n";
        fs::write(&source, content).unwrap();
        fs::write(&mirror, "frozen mirror\n").unwrap();
        copy_github_variants(root.to_str().unwrap()).unwrap();
        assert_eq!(run_url_rewrites(root.join("modules").to_str().unwrap()), 0);
        assert_eq!(fs::read_to_string(source).unwrap(), content);
        assert_eq!(fs::read_to_string(mirror).unwrap(), "frozen mirror\n");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn module_mirrors_preserve_sensitive_and_non_resource_urls() {
        let input = "#!icon=https://cdn.jsdelivr.net/gh/owner/repo@main/icon.png\n[Script]\nx = script-path=https://raw.githubusercontent.com/owner/repo/refs/heads/main/a.js\ny = script-path=https://cdn.jsdelivr.net/gh/owner/repo@main/a.js?token=secret\nz = script-path=https://github.com/owner/repo/releases/download/v1/a.js\n[URL Rewrite]\n^https://cdn.jsdelivr.net/gh/owner/repo@main/a.js reject\n";
        let raw = super::module_variant(input, false);
        assert!(raw.contains("#!icon=https://raw.githubusercontent.com/owner/repo/main/icon.png"));
        assert!(raw.contains("?token=secret"));
        assert!(raw.contains("https://github.com/owner/repo/releases/download/v1/a.js"));
        assert!(raw.contains("^https://cdn.jsdelivr.net/gh/owner/repo@main/a.js reject"));
        let cdn = super::module_variant(&raw, true);
        assert!(cdn.contains("script-path=https://cdn.jsdelivr.net/gh/owner/repo@main/a.js"));
        assert_eq!(super::module_variant(&cdn, true), cdn);
        let patterns =
            "[URL Rewrite]\n^https://raw.githubusercontent.com/owner/repo/main/blank.txt reject\n";
        assert_eq!(super::normalize_cdn_urls(patterns.into()), patterns);
        let signed_raw = "https://raw.githubusercontent.com/owner/repo/main/a.js?token=secret";
        assert_eq!(super::normalize_cdn_urls(signed_raw.into()), signed_raw);
        let signed_mock =
            "https://raw.githubusercontent.com/owner/repo/main/blank.txt?token=secret";
        assert_eq!(super::normalize_cdn_urls(signed_mock.into()), signed_mock);
        assert_eq!(
            super::normalize_cdn_urls(
                "https://raw.githubusercontent.com/owner/repo/main/blank.txt".into()
            ),
            "https://cdn.jsdelivr.net/gh/nowaytouse/script_hub@master/modules/source/mocks/blank.txt"
        );
    }
}
