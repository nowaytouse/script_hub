//! Normalize, deduplicate and publish policy-neutral typed ruleset families.

#[cfg(test)]
use crate::redact_url;
use crate::safe_write_file_internal;
use once_cell::sync::Lazy;
use regex::Regex;
use std::collections::HashSet;
use std::fs;
use std::net::IpAddr;
use std::path::{Path, PathBuf};

// These regional sites are combined with existing subscription inputs after cleanup.
pub(crate) const REGIONAL_INPUTS: &[&str] = &[
    "RegionJP.list",
    "RegionHK.list",
    "RegionMO.list",
    "RegionTW.list",
];

// Optional regions share stable domain-only entry points across all clients.
pub(crate) const REGIONAL_SERVICES: &[&str] = &[
    "KR.list", "SG.list", "MY.list", "IN.list", "DE.list", "FR.list", "GB.list", "NL.list",
    "LT.list",
];

static VALID_IPV4_CIDR: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^(\d{1,3}\.){3}\d{1,3}(/\d{1,2})?$").unwrap());
static VALID_IPV6_CIDR: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^([0-9a-fA-F:]+)(/\d{1,3})?$").unwrap());

// Existing service-owned brand zones must not be confused with open registration
// suffixes such as com/co.uk. Ownership stays with their dedicated categories.
const SERVICE_BRAND_SUFFIXES: &[&str] = &[
    "apple",
    "goog",
    "gle",
    "android",
    "chrome",
    "bing",
    "azure",
    "office",
    "windows",
    "skype",
    "youtube",
    "playstation",
    "xbox",
];

fn is_invalid_domain_regex(payload: &str) -> bool {
    let val = payload.trim();
    val.len() < 2 || ["$", ",", "-", ".", "2", "6", "]", "["].contains(&val)
}

fn is_invalid_url_regex(payload: &str) -> bool {
    let val = payload.trim().to_lowercase();
    val.len() < 3
        || [
            "https:",
            "http:",
            "https",
            "http",
            "^https?:",
            "^https?://",
            "^https?:\\/\\/",
        ]
        .contains(&val.as_str())
}

fn convert_domain_regex_for_surge(rule: &str) -> Option<String> {
    let payload = rule.strip_prefix("DOMAIN-REGEX,")?.strip_suffix('$')?;
    let (kind, domain) = if let Some(domain) = payload.strip_prefix(r"(^|\.)") {
        ("DOMAIN-SUFFIX", domain)
    } else {
        ("DOMAIN", payload.strip_prefix('^')?)
    };
    let labels: Vec<_> = domain.split(r"\.").collect();
    if labels.len() < 2
        || labels.iter().any(|label| {
            label.is_empty()
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
    {
        return None;
    }
    Some(format!("{kind},{}", labels.join(".")))
}

fn unrepresentable_domain_regex(line: &str) -> bool {
    let line = line.trim();
    let line = line
        .strip_prefix('-')
        .map_or(line, |line| line.trim().trim_matches(['\'', '"']));
    if !line
        .get(.."DOMAIN-REGEX,".len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("DOMAIN-REGEX,"))
    {
        return false;
    }
    normalize_rule(line).is_none_or(|rule| convert_domain_regex_for_surge(&rule).is_none())
}

fn validate_rule_value(rule_type: &str, value: &str) -> bool {
    if value.is_empty() {
        return false;
    }
    match rule_type {
        "DOMAIN" | "DOMAIN-SUFFIX" => {
            let val = value.trim_start_matches('.');
            !val.eq_ignore_ascii_case("http")
                && !val.eq_ignore_ascii_case("https")
                && val.parse::<IpAddr>().is_err()
                && (val.contains('.') || val.len() > 2)
        }
        "DOMAIN-KEYWORD" => {
            if value.len() < 2 {
                return false;
            }
            for c in ['<', '>', '{', '}', '(', ')'] {
                if value.contains(c) {
                    return false;
                }
            }
            true
        }
        "IP-CIDR" => VALID_IPV4_CIDR.is_match(value),
        "IP-CIDR6" => VALID_IPV6_CIDR.is_match(value),
        "DOMAIN-REGEX" => {
            if is_invalid_domain_regex(value) {
                return false;
            }
            Regex::new(value).is_ok()
        }
        "URL-REGEX" => {
            if is_invalid_url_regex(value) {
                return false;
            }
            Regex::new(value).is_ok()
        }
        _ => true,
    }
}

pub fn strip_inline_comment(line: &str) -> String {
    let line = line.trim();
    if line.is_empty() || line.starts_with("//") {
        return String::new();
    }
    // Extract head
    let head = if !line.contains(',') {
        line.to_uppercase()
    } else {
        line.split(',').next().unwrap().to_uppercase()
    };

    let payload_safe = ["DOMAIN-REGEX", "URL-REGEX", "USER-AGENT", "PROCESS-NAME"];
    if payload_safe.contains(&head.as_str()) {
        return line.to_string();
    }

    let comment_start = [" //", "\t//", " #", "\t#"]
        .iter()
        .filter_map(|marker| line.find(marker))
        .min();
    let cleaned = comment_start.map_or(line, |index| &line[..index]);
    cleaned.trim().to_string()
}

pub fn is_ruleset_watermark(value: &str) -> bool {
    let value = value.to_ascii_lowercase();
    value.ends_with(".skk.moe")
        && (value.contains("ru1353t.1s.m4d3.by.5ukk4w")
            || value.contains("rul353t.1s.m4d3.by.sukk4w")
            || value.contains("ru1353t_1s_m4d3_by_5ukk4w")
            || value.contains("rul35et_i5_mad3_by_5ukk4w")
            || value.contains("rule5et_1s_m4d3_by_5ukk4w")
            || value.contains("ruleset_is_made_by_sukkaw"))
}

pub(crate) fn normalize_rule(line: &str) -> Option<String> {
    let line = strip_inline_comment(line);
    if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
        return None;
    }
    let rule = crate::promax::rule::SurgeRule::parse(&line).ok()?;
    let rule_type = rule.kind.as_str();

    let valid_types = [
        "DOMAIN",
        "DOMAIN-SUFFIX",
        "DOMAIN-KEYWORD",
        "DOMAIN-WILDCARD",
        "IP-CIDR",
        "IP-CIDR6",
        "IP-ASN",
        "DOMAIN-REGEX",
        "GEOIP",
        "USER-AGENT",
        "URL-REGEX",
        "PROCESS-NAME",
    ];
    if !valid_types.contains(&rule_type) {
        return None;
    }

    if is_ruleset_watermark(&rule.payload) {
        return None;
    }

    if rule_type == "DOMAIN-SUFFIX" {
        let domain = rule.payload.trim_end_matches('.').to_ascii_lowercase();
        // RFC 8375 reserves this zone for local home-network names, not registrants.
        if domain != "home.arpa"
            && !SERVICE_BRAND_SUFFIXES.contains(&domain.as_str())
            && psl::suffix(domain.as_bytes()).is_some_and(|suffix| {
                suffix.typ() == Some(psl::Type::Icann) && suffix.as_bytes() == domain.as_bytes()
            })
        {
            return None;
        }
    }

    if !validate_rule_value(rule_type, &rule.payload) {
        return None;
    }

    Some(rule.render_external())
}

// The reviewed ModelScope routing policy covers exact pages, not the whole
// service namespace. A later upstream suffix must not erase these exact rows
// during redundancy cleanup.
pub(crate) fn widened_modelscope_rule(rule: &str) -> bool {
    let mut fields = rule.split(',');
    let (Some(kind), Some(value)) = (fields.next(), fields.next()) else {
        return false;
    };
    match kind {
        "DOMAIN-SUFFIX" => value == "modelscope.cn" || value.ends_with(".modelscope.cn"),
        "DOMAIN-WILDCARD" => value == "*modelscope.cn" || value.ends_with(".modelscope.cn"),
        _ => false,
    }
}

pub(crate) fn clean_rule(
    rule: &str,
    ruleset_name: &str,
    conflict_domains: &[String],
    skip_conflict: bool,
) -> Option<String> {
    let mut r = rule.trim().to_string();
    if r.is_empty() || r.starts_with('#') {
        return None;
    }
    if r == "payload:" || r == "payload" {
        return None;
    }
    if r.starts_with('-') {
        r = r[1..]
            .trim()
            .trim_matches(|c| c == '\'' || c == '"')
            .to_string();
        if r.is_empty() {
            return None;
        }
    }

    if !r.contains(',') {
        if r.contains(':')
            || (r.split('.').count() == 4
                && r.split('.')
                    .next()
                    .unwrap()
                    .chars()
                    .all(|c| c.is_ascii_digit()))
        {
            if r.contains('/') {
                if r.contains(':') {
                    r = format!("IP-CIDR6,{}", r);
                } else {
                    r = format!("IP-CIDR,{}", r);
                }
            } else {
                if r.contains(':') {
                    r = format!("IP-CIDR6,{}/128", r);
                } else {
                    r = format!("IP-CIDR,{}/32", r);
                }
            }
        } else {
            if r.starts_with('.') {
                r = format!("DOMAIN-SUFFIX,{}", &r[1..]);
            } else if r.starts_with("+.") {
                r = format!("DOMAIN-SUFFIX,{}", &r[2..]);
            } else if r.starts_with('+') {
                r = format!("DOMAIN-SUFFIX,{}", &r[1..]);
            } else {
                r = format!("DOMAIN,{}", r);
            }
        }
    }

    let mut normalized = normalize_rule(&r)?;

    if normalized.starts_with("DOMAIN-REGEX,") {
        normalized = normalize_rule(&convert_domain_regex_for_surge(&normalized)?)?;
    }

    if !skip_conflict {
        if ruleset_name == "AI_direct" && widened_modelscope_rule(&normalized) {
            return None;
        }
        if matches!(ruleset_name, "AI_direct" | "AI_proxy") {
            // Broad keywords and shared hosting networks do not identify an AI service.
            let mut fields = normalized.split(',');
            let kind = fields.next()?;
            let value = fields.next()?;
            if matches!(kind, "DOMAIN-KEYWORD" | "IP-ASN" | "GEOIP")
                || (kind == "IP-CIDR" && !value.ends_with("/32"))
                || (kind == "IP-CIDR6" && !value.ends_with("/128"))
                || [
                    "zijieapi.com",
                    "bytednsdoc.com",
                    "bytedance.com",
                    "tiktok.com",
                    "tiktokcdn.com",
                ]
                .iter()
                .any(|root| {
                    value == *root
                        || value
                            .strip_suffix(root)
                            .is_some_and(|prefix| prefix.ends_with('.'))
                })
            {
                return None;
            }
        }
        let payload = normalized.split(',').nth(1);
        for dom in conflict_domains {
            if payload == Some(dom.as_str()) {
                return None;
            }
        }
    }

    Some(normalized)
}

pub(crate) fn generate_header(name: &str, desc: &str, count: usize) -> String {
    let mut header = vec![
        format!("# Ruleset: {}", name),
        "# Policy: USER-DEFINED".to_string(),
    ];
    header.push(format!("# Description: {}", desc));
    header.push(format!("# Rules: {}", count));

    header.join("\n") + "\n"
}

fn semantic_rules_match(path: &Path, sorted_new_rules: &[String]) -> bool {
    if let Ok(content) = fs::read_to_string(path) {
        if !content
            .lines()
            .any(|line| line.trim() == "# Policy: USER-DEFINED")
            || content
                .lines()
                .any(|line| line.trim_start().starts_with("# Node:"))
        {
            return false;
        }
        let expected_count = format!("# Rules: {}", sorted_new_rules.len());
        let mut rule_count_headers = content
            .lines()
            .map(str::trim)
            .filter(|line| line.starts_with("# Rules:"));
        if rule_count_headers.next() != Some(expected_count.as_str())
            || rule_count_headers.next().is_some()
        {
            return false;
        }
        let mut old_rules = Vec::new();
        for line in content.lines() {
            let stripped = line.trim();
            if stripped.is_empty() || stripped.starts_with('#') || stripped.starts_with("//") {
                continue;
            }
            old_rules.push(stripped.to_string());
        }
        old_rules.sort();
        return old_rules.as_slice() == sorted_new_rules;
    }
    false
}

/// Inputs for one classification, published as nonempty domain, IP and extra families.
pub struct RulesetInput<'a> {
    pub name: &'a str,
    pub target_dir: &'a Path,
    pub conflict_domains: &'a [String],
    pub skip_conflict: bool,
    pub description: &'a str,
    pub local_paths: &'a [PathBuf],
    pub remote_content: &'a str,
}

/// Merge, normalize and stably publish a classification without choosing its policy.
///
/// Returns an error for unreadable local inputs, an all-invalid input, or a failed
/// output removal/write. Invalid individual rules are omitted; an all-invalid input
/// leaves existing outputs untouched.
pub fn process_ruleset(input: RulesetInput<'_>) -> Result<(), String> {
    let RulesetInput {
        name,
        target_dir,
        conflict_domains,
        skip_conflict,
        description,
        local_paths,
        remote_content,
    } = input;

    let mut all_rules = HashSet::new();
    let mut unrepresentable_regex_count = 0usize;

    for path in local_paths {
        let content = fs::read_to_string(path)
            .map_err(|error| format!("failed to read {}: {error}", path.display()))?;
        for line in content.lines() {
            unrepresentable_regex_count += usize::from(unrepresentable_domain_regex(line));
            if let Some(cleaned) = clean_rule(line, name, conflict_domains, skip_conflict) {
                all_rules.insert(cleaned);
            }
        }
    }

    for line in remote_content.lines() {
        unrepresentable_regex_count += usize::from(unrepresentable_domain_regex(line));
        if let Some(cleaned) = clean_rule(line, name, conflict_domains, skip_conflict) {
            all_rules.insert(cleaned);
        }
    }

    if unrepresentable_regex_count > 0 {
        eprintln!(
            "[WARN] Ruleset {name}: {unrepresentable_regex_count} domain regex rule(s) cannot be represented exactly in Surge and were omitted; sources were not modified"
        );
    }

    if all_rules.is_empty() {
        return Err(format!(
            "ruleset {name} contains no valid rules; preserving existing outputs"
        ));
    }

    let mut domain_rules = Vec::new();
    let mut ip_rules = Vec::new();
    let mut extra_rules = Vec::new();

    for rule in all_rules {
        let rule_type = rule.split(',').next().unwrap_or_default();
        if matches!(
            rule_type,
            "DOMAIN" | "DOMAIN-SUFFIX" | "DOMAIN-KEYWORD" | "DOMAIN-WILDCARD" | "DOMAIN-REGEX"
        ) {
            domain_rules.push(rule);
        } else if matches!(rule_type, "IP-CIDR" | "IP-CIDR6" | "IP-ASN" | "GEOIP") {
            ip_rules.push(rule);
        } else {
            extra_rules.push(rule);
        }
    }

    domain_rules.sort();
    ip_rules.sort();
    extra_rules.sort();

    let target_file_path = target_dir.join(format!("{name}.list"));
    let target_ip_file_path = target_dir.join(format!("{name}_ip.list"));
    let target_extra_file_path = target_dir.join(format!("{name}_extra.list"));

    for (path, output_name, rules) in [
        (&target_file_path, name.to_string(), &domain_rules),
        (&target_ip_file_path, format!("{name}_ip"), &ip_rules),
        (
            &target_extra_file_path,
            format!("{name}_extra"),
            &extra_rules,
        ),
    ] {
        if rules.is_empty() {
            match fs::remove_file(path) {
                Ok(()) => (),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
                Err(error) => {
                    return Err(format!(
                        "failed to remove empty ruleset {}: {error}",
                        path.display()
                    ));
                }
            }
            continue;
        }
        if semantic_rules_match(path, rules) {
            continue;
        }
        let content = format!(
            "{}{}",
            generate_header(&output_name, description, rules.len()),
            if rules.is_empty() {
                String::new()
            } else {
                rules.join("\n") + "\n"
            }
        );
        if !safe_write_file_internal(path, &content, true) {
            return Err(format!("failed to atomically publish {}", path.display()));
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{is_ruleset_watermark, normalize_rule, strip_inline_comment};
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    #[test]
    fn rejects_only_icann_public_suffix_domain_suffix_rules() {
        for suffix in ["com", "cn", "co.uk", "COM.CN"] {
            assert!(
                normalize_rule(&format!("DOMAIN-SUFFIX,{suffix}")).is_none(),
                "{suffix}"
            );
        }
        for suffix in [
            "example.co.uk",
            "cloudfront.net",
            "github.io",
            "localdomain",
            "home.arpa",
            "apple",
            "goog",
            "azure",
        ] {
            assert!(
                normalize_rule(&format!("DOMAIN-SUFFIX,{suffix}")).is_some(),
                "{suffix}"
            );
        }
        assert_eq!(
            normalize_rule("DOMAIN-KEYWORD,com").as_deref(),
            Some("DOMAIN-KEYWORD,com")
        );
        assert!(super::clean_rule(r"DOMAIN-REGEX,(^|\.)co\.uk$", "fixture", &[], false).is_none());
    }

    #[test]
    fn domain_regex_conversion_never_broadens_or_guesses() {
        for (source, expected) in [
            (r"DOMAIN-REGEX,^example\.com$", "DOMAIN,example.com"),
            (
                r"DOMAIN-REGEX,(^|\.)example\.com$",
                "DOMAIN-SUFFIX,example.com",
            ),
        ] {
            assert_eq!(
                super::clean_rule(source, "fixture", &[], false).as_deref(),
                Some(expected)
            );
            assert!(
                !"notexample.com".ends_with(&format!(".{}", expected.split_once(',').unwrap().1))
            );
        }
        let complex = r"DOMAIN-REGEX,^ads[0-9]+\.example\.com$";
        assert!(super::clean_rule(complex, "fixture", &[], false).is_none());
        assert!(super::unrepresentable_domain_regex(complex));
    }

    #[test]
    fn regex_diagnostic_prefix_matches_ascii_case_without_splitting_unicode() {
        for line in [
            r"domain-regex,^ads[0-9]+\.example\.com$",
            r#" - 'Domain-Regex,^ads[0-9]+\.example\.com$'"#,
        ] {
            assert!(super::unrepresentable_domain_regex(line), "{line}");
        }
        for line in ["DOMAIN,example.com", "ééééééé", "DOMAIN-REGEX"] {
            assert!(!super::unrepresentable_domain_regex(line), "{line}");
        }
    }

    #[test]
    fn only_unrepresentable_regex_preserves_existing_ruleset() {
        let dir = output_dir();
        let path = dir.join("Fixture.list");
        fs::write(&path, "existing output\n").unwrap();
        let result = process("Fixture", &dir, r"DOMAIN-REGEX,^ads[0-9]+\.example\.com$");
        assert!(result.is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "existing output\n");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn mixed_regex_rules_publish_only_exact_conversions() {
        let dir = output_dir();
        process(
            "Fixture",
            &dir,
            "DOMAIN-REGEX,^example\\.com$\nDOMAIN-REGEX,(^|\\.)example\\.org$\nDOMAIN-REGEX,^ads[0-9]+\\.example\\.com$\n",
        )
        .unwrap();
        let output = fs::read_to_string(dir.join("Fixture.list")).unwrap();
        assert!(output.lines().any(|line| line == "DOMAIN,example.com"));
        assert!(
            output
                .lines()
                .any(|line| line == "DOMAIN-SUFFIX,example.org")
        );
        assert!(!output.contains("DOMAIN-REGEX"));
        assert!(!output.contains("DOMAIN-KEYWORD"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn url_diagnostics_remove_credentials_queries_and_fragments() {
        assert_eq!(
            super::redact_url("https://user:secret@example.test/rules.list?token=private#hidden"),
            "https://example.test/rules.list"
        );
        assert_eq!(
            super::redact_url("https://user:secret@example.test?token=private"),
            "https://example.test"
        );
        assert_eq!(
            super::redact_url("https://cdn.jsdelivr.net/gh/owner/repo@master/list"),
            "https://cdn.jsdelivr.net/gh/owner/repo@master/list"
        );
    }

    fn output_dir() -> PathBuf {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        loop {
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "script-hub-ruleset-test-{}-{id}",
                std::process::id()
            ));
            match fs::create_dir(&path) {
                Ok(()) => return path,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("failed to create test directory: {error}"),
            }
        }
    }

    fn process(
        name: &str,
        target_dir: &std::path::Path,
        remote_content: &str,
    ) -> Result<(), String> {
        crate::process_ruleset(crate::RulesetInput {
            name,
            target_dir,
            conflict_domains: &[],
            skip_conflict: true,
            description: "test",
            local_paths: &[],
            remote_content,
        })
    }

    #[test]
    fn all_invalid_input_preserves_existing_outputs() {
        let dir = output_dir();
        let domain = dir.join("test.list");
        let ip = dir.join("test_ip.list");
        let extra = dir.join("test_extra.list");
        fs::write(
            &domain,
            "# Ruleset: test\n# Policy: USER-DEFINED\n# Rules: 1\nDOMAIN,old.example\n",
        )
        .unwrap();
        fs::write(
            &ip,
            "# Ruleset: test_ip\n# Policy: USER-DEFINED\n# Rules: 1\nIP-CIDR,10.0.0.0/8\n",
        )
        .unwrap();
        fs::write(&extra, "# Ruleset: test_extra\n# Policy: USER-DEFINED\n# Rules: 1\nURL-REGEX,^https://old\\.example\n").unwrap();

        assert!(process("test", &dir, "DOMAIN,").is_err());
        assert!(
            fs::read_to_string(domain)
                .unwrap()
                .contains("DOMAIN,old.example\n")
        );
        assert!(
            fs::read_to_string(ip)
                .unwrap()
                .contains("IP-CIDR,10.0.0.0/8\n")
        );
        assert!(
            fs::read_to_string(extra)
                .unwrap()
                .contains("URL-REGEX,^https://old\\.example\n")
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn empty_ip_family_is_removed_without_writing_an_empty_file() {
        let dir = output_dir();
        let ip = dir.join("test_ip.list");
        fs::write(&ip, "IP-CIDR,10.0.0.0/8\n").unwrap();

        process("test", &dir, "DOMAIN,example.test").unwrap();
        assert!(!ip.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failed_empty_family_removal_is_returned() {
        let dir = output_dir();
        fs::create_dir(dir.join("test_ip.list")).unwrap();

        let error = process("test", &dir, "DOMAIN,example.test").unwrap_err();
        assert!(error.contains("failed to remove empty ruleset"));
        assert!(dir.join("test_ip.list").is_dir());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn direct_and_mixed_rulesets_split_domain_ip_and_extra_rules() {
        let dir = output_dir();
        let input = "DOMAIN,example.test\nDOMAIN-WILDCARD,api-*.example.test\nIP-CIDR,10.0.0.0/8\nIP-ASN,123\nGEOIP,CN\nURL-REGEX,^https://example\\.test\n";
        for name in ["Direct", "mixed"] {
            process(name, &dir, input).unwrap();
            let domain = fs::read_to_string(dir.join(format!("{name}.list"))).unwrap();
            let ip = fs::read_to_string(dir.join(format!("{name}_ip.list"))).unwrap();
            let extra = fs::read_to_string(dir.join(format!("{name}_extra.list"))).unwrap();
            assert!(domain.contains("DOMAIN,example.test\n"));
            assert!(domain.contains("DOMAIN-WILDCARD,api-*.example.test\n"));
            assert!(domain.contains("# Rules: 2\n"));
            assert!(!domain.contains("IP-CIDR"));
            assert!(ip.contains("IP-CIDR,10.0.0.0/8\n"));
            assert!(ip.contains("IP-ASN,123\n"));
            assert!(ip.contains("GEOIP,CN\n"));
            assert!(ip.contains("# Rules: 3\n"));
            assert!(extra.contains("URL-REGEX,^https://example\\.test\n"));
            assert!(extra.contains("# Rules: 1\n"));
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn empty_groups_are_not_published_and_stale_extra_is_removed() {
        let dir = output_dir();
        let extra = dir.join("test_extra.list");
        fs::write(&extra, "# old extra\n").unwrap();

        process("test", &dir, "IP-CIDR,10.0.0.0/8").unwrap();
        assert!(!dir.join("test.list").exists());
        assert!(
            fs::read_to_string(dir.join("test_ip.list"))
                .unwrap()
                .contains("IP-CIDR,10.0.0.0/8\n")
        );
        assert!(!extra.exists());
        process("test", &dir, "IP-CIDR,10.0.0.0/8").unwrap();
        assert!(!dir.join("test.list").exists());
        assert!(!extra.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn generated_ruleset_metadata_never_recommends_routing() {
        for name in ["NSFW", "Apple", "Direct", "GlobalProxy"] {
            let header = super::generate_header(name, "classification only", 1);
            assert!(header.lines().any(|line| line == "# Policy: USER-DEFINED"));
            for route in ["DIRECT", "PROXY", "REJECT"] {
                assert!(!header.contains(&format!("# Policy: {route}")));
            }
            assert!(!header.contains("# Node:"));
        }
    }

    #[test]
    fn exported_classification_rules_have_no_inline_routing_policy() {
        let dir = output_dir();
        process("NSFW", &dir, "DOMAIN,example.test,PROXY").unwrap();
        let output = fs::read_to_string(dir.join("NSFW.list")).unwrap();
        assert!(output.contains("# Policy: USER-DEFINED\n"));
        assert!(output.contains("DOMAIN,example.test\n"));
        assert!(!output.contains("# Policy: PROXY"));
        assert!(!output.contains("DOMAIN,example.test,PROXY"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn neutral_metadata_migrates_once_without_reordering_unchanged_rules() {
        let dir = output_dir();
        let path = dir.join("test.list");
        fs::write(
            &path,
            "# Ruleset: test\n# Policy: PROXY\n# Node: Any\nDOMAIN,a.example\nDOMAIN,b.example\n",
        )
        .unwrap();
        process("test", &dir, "DOMAIN,b.example\nDOMAIN,a.example").unwrap();
        let neutral = fs::read_to_string(&path).unwrap();
        assert!(neutral.contains("# Policy: USER-DEFINED\n"));
        assert!(!neutral.contains("# Node:"));
        process(
            "test",
            &dir,
            "DOMAIN,a.example\nDOMAIN,b.example\n# different input order/comment",
        )
        .unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), neutral);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn incorrect_rules_header_count_is_repaired_to_the_actual_count() {
        let dir = output_dir();
        let path = dir.join("test.list");
        fs::write(
            &path,
            "# Ruleset: test\n# Policy: USER-DEFINED\n# Rules: 999999\nDOMAIN,a.example\nDOMAIN,b.example\n",
        )
        .unwrap();

        process("test", &dir, "DOMAIN,a.example\nDOMAIN,b.example").unwrap();
        let output = fs::read_to_string(&path).unwrap();
        assert!(output.contains("# Rules: 2\n"));
        assert!(!output.contains("# Rules: 999999\n"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn correct_rules_count_does_not_rewrite_other_header_formatting() {
        let dir = output_dir();
        let path = dir.join("test.list");
        let existing = "# Ruleset: test\n# Policy: USER-DEFINED\n# Updated: 2026-01-02\n# Rules: 2\nDOMAIN,a.example\nDOMAIN,b.example\n";
        fs::write(&path, existing).unwrap();

        process("test", &dir, "DOMAIN,a.example\nDOMAIN,b.example").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), existing);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn category_names_do_not_impose_hidden_proxy_decisions() {
        for domain in ["project.com", "google.example", "github.example"] {
            let line = format!("DOMAIN,{domain}");
            assert_eq!(super::clean_rule(&line, "Direct", &[], false), Some(line));
        }
    }

    #[test]
    fn publication_failure_is_returned() {
        let dir = output_dir();
        fs::create_dir(dir.join("test.list")).unwrap();
        assert!(
            process("test", &dir, "DOMAIN,example.test")
                .unwrap_err()
                .contains("failed to atomically publish")
        );
        assert!(dir.join("test.list").is_dir());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn inline_comment_stripping_preserves_urls() {
        assert_eq!(
            strip_inline_comment(
                "RULE-SET,https://example.test/rules.list,REJECT # refreshed upstream"
            ),
            "RULE-SET,https://example.test/rules.list,REJECT"
        );
        assert_eq!(
            strip_inline_comment("DEST-PORT,3306,REJECT // database"),
            "DEST-PORT,3306,REJECT"
        );
    }

    #[test]
    fn ai_services_do_not_claim_shared_networks_or_broad_keywords() {
        for name in ["AI_direct", "AI_proxy"] {
            for rule in [
                "IP-ASN,14061",
                "IP-CIDR,23.41.4.0/22",
                "DOMAIN-KEYWORD,colab",
                "DOMAIN-SUFFIX,bytednsdoc.com",
            ] {
                assert!(super::clean_rule(rule, name, &[], false).is_none());
            }
            for rule in ["IP-CIDR,192.0.2.1/32,no-resolve", "DOMAIN,notzijieapi.com"] {
                assert_eq!(
                    super::clean_rule(rule, name, &[], false).as_deref(),
                    Some(rule)
                );
            }
        }
    }

    #[test]
    fn identifies_upstream_ruleset_watermarks_without_matching_normal_hosts() {
        assert!(is_ruleset_watermark(
            "7h15.rul353t.1s.m4d3.by.sukk4w.skk.moe"
        ));
        assert!(is_ruleset_watermark(
            "7h15.ru1353t.1s.m4d3.by.5ukk4w.skk.moe"
        ));
        assert!(is_ruleset_watermark(
            "this_ruleset_is_made_by_sukkaw.ruleset.skk.moe"
        ));
        assert!(!is_ruleset_watermark("cdn.skk.moe"));
    }

    #[test]
    fn domain_rules_reject_ip_literals_instead_of_retyping_them() {
        assert_eq!(normalize_rule("DOMAIN,10.10.34.34"), None);
        assert_eq!(normalize_rule("DOMAIN-SUFFIX,180.76.76.200"), None);
        assert_eq!(
            normalize_rule("IP-CIDR,180.76.76.200/32"),
            Some("IP-CIDR,180.76.76.200/32".to_string())
        );
    }

    #[test]
    fn modelscope_exact_manual_routes_survive_rolling_ai_feed_widening() {
        assert!(!super::widened_modelscope_rule(
            "DOMAIN-WILDCARD,*.notmodelscope.cn"
        ));
        for broad in [
            "DOMAIN-SUFFIX,modelscope.cn",
            "+.modelscope.cn",
            "DOMAIN-SUFFIX,www.modelscope.cn",
            "DOMAIN-WILDCARD,*.modelscope.cn",
        ] {
            assert!(
                super::clean_rule(broad, "AI_direct", &[], false).is_none(),
                "{broad}"
            );
        }
        for exact in [
            "DOMAIN,modelscope.cn",
            "DOMAIN,www.modelscope.cn",
            "DOMAIN-SUFFIX,other.example",
        ] {
            assert_eq!(
                super::clean_rule(exact, "AI_direct", &[], false).as_deref(),
                Some(exact)
            );
        }
        assert_eq!(
            super::clean_rule("DOMAIN-SUFFIX,modelscope.cn", "GlobalProxy", &[], false).as_deref(),
            Some("DOMAIN-SUFFIX,modelscope.cn")
        );
    }

    #[test]
    fn conflict_domains_match_the_payload_even_with_rule_options() {
        let conflicts = vec!["sentry.io".to_string()];
        assert_eq!(
            super::clean_rule(
                "DOMAIN-SUFFIX,sentry.io,extended-matching",
                "AI",
                &conflicts,
                false
            ),
            None,
        );
        assert_eq!(
            super::clean_rule(
                "DOMAIN,o33249.ingest.sentry.io,extended-matching",
                "AI",
                &conflicts,
                false
            ),
            Some("DOMAIN,o33249.ingest.sentry.io,extended-matching".to_string()),
        );
    }

    #[test]
    fn external_rules_drop_inline_policy_but_keep_supported_options() {
        assert_eq!(
            normalize_rule("DOMAIN,dns.alidns.com,DIRECT"),
            Some("DOMAIN,dns.alidns.com".to_string())
        );
        assert_eq!(
            normalize_rule("IP-CIDR,223.5.5.5/32,DIRECT,no-resolve"),
            Some("IP-CIDR,223.5.5.5/32,no-resolve".to_string())
        );
    }
}
