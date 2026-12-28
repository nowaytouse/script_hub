use once_cell::sync::Lazy;
use regex::Regex;
use std::net::IpAddr;

pub(crate) const X_WEB_SOURCE: &str = "https://raw.githubusercontent.com/fmz200/wool_scripts/main/Shadowrocket/module/split/partX/XWebAds.srmodule";
pub(crate) const X_WEB_HOST: &str = "x.com";
const X_WEB_RUNTIME: &str = "https://raw.githubusercontent.com/nowaytouse/script_hub/master/modules/source/scripts/x-web-ads-safe.js";
const X_WEB_PATTERN_PREFIX: &str = r"^https://x\.com/i/api/graphql/[A-Za-z0-9_-]+/(";
const X_WEB_PATTERN_END: &str = r")(?:\?|$)";
const X_WEB_LIMIT: &str = "1048576";

/// A title and a section header are not proof that a response contains a usable module.
pub(crate) fn has_active_payload(content: &str) -> bool {
    let mut section = "";
    for line in content.lines().map(str::trim) {
        if line.is_empty() || line.starts_with(['#', ';']) || line.starts_with("//") {
            continue;
        }
        if let Some(header) = line
            .strip_prefix('[')
            .and_then(|line| line.strip_suffix(']'))
        {
            section = header;
            continue;
        }
        let projected = if section == "Script" {
            // Native sources can declare arguments that are resolved after fetching.
            // Validate the matcher and resource, not the unresolved argument value.
            line.split_once('=').map(|(name, parameters)| {
                let mut fields = crate::smart_cleanup::split_script_parameters(parameters);
                fields.retain(|field| !field.starts_with("argument="));
                format!("{name}={}", fields.join(","))
            })
        } else {
            None
        };
        let candidate = projected.as_deref().unwrap_or(line);
        if matches!(
            section,
            "Script" | "URL Rewrite" | "Body Rewrite" | "Header Rewrite" | "Map Local"
        ) && super::validation::validate_surge_section_line(section, candidate).is_empty()
        {
            return true;
        }
        if matches!(section, "Rule" | "Adblock Plus")
            && (super::rule::SurgeRule::parse(candidate).is_ok()
                || (candidate.starts_with("RULE-SET,")
                    && super::validation::validate_surge_section_line("Rule", candidate)
                        .is_empty())
                || (section == "Adblock Plus" && normalize_domain_source_line(candidate).is_some()))
        {
            return true;
        }
    }
    false
}

fn reviewed_x_operations(operations: &str) -> bool {
    let mut seen = std::collections::HashSet::new();
    operations.split('|').all(|name| {
        matches!(name, "HomeTimeline" | "HomeLatestTimeline" | "TweetDetail") && seen.insert(name)
    })
}

pub(crate) fn project_x_web_source(content: &str) -> Result<String, &'static str> {
    let error = "unreviewed XWebAds module shape; keeping last validated source";
    let mut lines = content
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'));
    if lines.next() != Some("[Script]") {
        return Err(error);
    }
    let (_, script) = lines
        .next()
        .and_then(|line| line.split_once('='))
        .ok_or(error)?;
    let mut fields = crate::smart_cleanup::split_script_parameters(script);
    let index = fields
        .iter()
        .position(|field| field.starts_with("pattern="))
        .ok_or(error)?;
    let pattern = fields
        .swap_remove(index)
        .trim_start_matches("pattern=")
        .replace(r"\/", "/");
    fields.sort_unstable();
    if fields
        != [
            "requires-body=true",
            "script-path=https://raw.githubusercontent.com/fmz200/wool_scripts/main/Scripts/X/X_ads.js",
            "type=http-response",
        ]
        || lines.next() != Some("[MITM]")
        || lines
            .next()
            .and_then(|line| line.split_once('='))
            .is_none_or(|(key, value)| key.trim() != "hostname" || value.trim() != "%APPEND% x.com")
        || lines.next().is_some()
    {
        return Err(error);
    }
    let operations = pattern
        .strip_prefix(r"^https?://x\.com/i/api/graphql/[^/]+/(")
        .and_then(|tail| tail.strip_suffix(')'))
        .filter(|operations| reviewed_x_operations(operations))
        .ok_or(error)?;
    Ok(format!(
        "#!name=X Web Ads\n#!author=fmz200[https://github.com/fmz200]\n# Reviewed projection of {X_WEB_SOURCE}\n\n[Script]\nX Web Ads = type=http-response, pattern={X_WEB_PATTERN_PREFIX}{operations}{X_WEB_PATTERN_END}, script-path={X_WEB_RUNTIME}, requires-body=true, max-size={X_WEB_LIMIT}\n\n[MITM]\nhostname = %APPEND% {X_WEB_HOST}\n"
    ))
}

pub(crate) fn is_reviewed_x_web_script(line: &str) -> bool {
    let Some(("X Web Ads", parameters)) = line
        .split_once('=')
        .map(|(name, value)| (name.trim(), value))
    else {
        return false;
    };
    let fields = crate::smart_cleanup::split_script_parameters(parameters);
    let [kind, pattern, path, body, cap] = fields.as_slice() else {
        return false;
    };
    *kind == "type=http-response"
        && *body == "requires-body=true"
        && cap.strip_prefix("max-size=") == Some(X_WEB_LIMIT)
        && path.strip_prefix("script-path=") == Some(X_WEB_RUNTIME)
        && pattern
            .strip_prefix("pattern=")
            .and_then(|value| value.strip_prefix(X_WEB_PATTERN_PREFIX))
            .and_then(|value| value.strip_suffix(X_WEB_PATTERN_END))
            .is_some_and(reviewed_x_operations)
}

static DOMAIN: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)^[a-z0-9_*?](?:[a-z0-9._*?-]*[a-z0-9_*?])?$")
        .expect("domain source regex must compile")
});

pub(crate) fn prepare_functional_source<'a>(
    source: &str,
    content: &'a str,
) -> std::borrow::Cow<'a, str> {
    // PROMAX does not expose the child module's template arguments; keep ordinary video posts.
    if source == "https://raw.githubusercontent.com/app2smile/rules/master/module/tieba.sgmodule" {
        content
            .replace("{{{per_filter_video}}}", "0")
            // Keep full alternative hosts visible to safety checks, not a spurious baidu.com parent.
            .replace(
                r"(tiebac|c\.tieba)\.baidu\.com",
                r"(tiebac\.baidu\.com|c\.tieba\.baidu\.com)",
            )
            .into()
    } else {
        content.into()
    }
}

pub(crate) fn resolve_bili_adblock_arguments(content: &str) -> Result<String, String> {
    let arguments = content
        .lines()
        .find_map(|line| {
            let (key, value) = line.split_once('=')?;
            (key.trim() == "#!arguments").then_some(value)
        })
        .ok_or("Bilibili ADBlock has no argument defaults")?;
    let mut defaults = std::collections::HashMap::new();
    for pair in arguments.split(',') {
        let (key, value) = pair
            .trim()
            .split_once(':')
            .ok_or("malformed Bilibili ADBlock argument")?;
        let value = match value.trim() {
            value @ ("true" | "false") => value,
            value => value
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .filter(|v| {
                    v.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
                })
                .ok_or("unsupported Bilibili ADBlock default value")?,
        };
        if key.is_empty()
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.'))
            || defaults.insert(key, value).is_some()
        {
            return Err("invalid or duplicate Bilibili ADBlock argument name".into());
        }
    }
    if defaults.get("Storage") != Some(&"PersistentStore") {
        return Err("Bilibili ADBlock must keep preference-panel storage enabled".into());
    }
    let mut output = String::with_capacity(content.len());
    for line in content.lines() {
        if !line.contains("{{{") {
            output.push_str(line);
        } else {
            let (prefix, mut rest) = line
                .split_once(", argument=")
                .ok_or("Bilibili ADBlock placeholder outside script arguments")?;
            if prefix.contains("{{{") || !prefix.contains("script-path=") {
                return Err("Bilibili ADBlock placeholder outside script arguments".into());
            }
            if let Some((name, options)) = prefix.split_once(" = ")
                && name.ends_with("BiliBili.ADBlock.response.json")
                && options.contains(r"api\.bili")
            {
                // Keep both upstream JSON response matchers when scripts are deduplicated by ID.
                output.push_str(name);
                output.push_str(".web = ");
                output.push_str(options);
            } else {
                output.push_str(prefix);
            }
            output.push_str(", argument=");
            while let Some((before, placeholder)) = rest.split_once("{{{") {
                let (key, after) = placeholder
                    .split_once("}}}")
                    .ok_or("unclosed Bilibili ADBlock placeholder")?;
                output.push_str(before);
                output.push_str(
                    defaults
                        .get(key)
                        .ok_or("Bilibili ADBlock placeholder has no default")?,
                );
                rest = after;
            }
            output.push_str(rest);
        }
        output.push('\n');
    }
    Ok(output)
}

pub(crate) fn resolve_ithome_adblock_arguments(content: &str) -> Result<String, String> {
    const ARGUMENT: &str = r#"argument="[{{{removeAllBanners}}},{{{removePinnedArticles}}}]""#;
    const SCRIPT: &str = "https://cdn.jsdelivr.net/gh/nowaytouse/script_hub@master/modules/source/scripts/kelee_one_e31609_IThome_remove_ads.js";
    let mut output = String::with_capacity(content.len());
    let mut in_script = false;
    let mut matched = false;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_script = trimmed == "[Script]";
        }
        if in_script && super::script_resources::script_resource_url(line) == Some(SCRIPT) {
            let (_, parameters) = line.split_once('=').ok_or("IT Home script has no label")?;
            if matched
                || crate::smart_cleanup::split_script_parameters(parameters)
                    .iter()
                    .filter(|field| {
                        field
                            .split_once('=')
                            .is_some_and(|(key, _)| key.trim().eq_ignore_ascii_case("argument"))
                    })
                    .copied()
                    .collect::<Vec<_>>()
                    != [ARGUMENT]
            {
                return Err("IT Home script has an unreviewed argument shape".into());
            }
            matched = true;
            output.push_str(&line.replace(ARGUMENT, r#"argument="[false,false]""#));
        } else {
            output.push_str(line);
        }
        output.push('\n');
    }
    if !matched || output.contains("{{{") {
        return Err("IT Home script defaults could not be resolved".into());
    }
    Ok(output)
}

pub(crate) fn narrow_http_authority_pattern(pattern: &str) -> String {
    let Some(prefix) = [
        r"^https?:\/\/",
        r"^https:\/\/",
        r"^http:\/\/",
        "^https?://",
        "^https://",
        "^http://",
    ]
    .into_iter()
    .find(|prefix| pattern.starts_with(prefix)) else {
        return pattern.to_string();
    };
    let rest = &pattern[prefix.len()..];
    let end = super::safety::regex_authority_end(rest);
    if end == rest.len() {
        return pattern.to_string();
    }
    let authority = &rest[..end];
    // Complex host assertions may intentionally inspect the path; leave them unchanged.
    if authority.contains(['(', ')', '[', ']', '|']) {
        return pattern.to_string();
    }
    let mut narrowed = String::new();
    let mut chars = authority.chars().peekable();
    while let Some(character) = chars.next() {
        if character == '\\' {
            narrowed.push(character);
            if let Some(escaped) = chars.next() {
                narrowed.push(escaped);
            }
        } else if character == '.' && chars.peek().is_some_and(|next| matches!(next, '*' | '+')) {
            // Hex delimiters preserve the existing source-admission tokenizer's decisions.
            narrowed.push_str(r"[^\x2f\x3f\x23]");
            narrowed.push(chars.next().unwrap_or('*'));
        } else {
            narrowed.push(character);
        }
    }
    format!("{prefix}{narrowed}{}", &rest[end..])
}

// Only plain DNS labels followed by a path. A wildcard, port or assertion
// may be intentional, and alternatives may span different authorities.
static FIXED_HTTP_HOST: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"^\^?(http(?:s\??)?:(?://|\\/\\/))((?:[a-zA-Z0-9-]+\\?\.)+[A-Za-z]{2,63})(?:/|\\/)")
        .expect("fixed HTTP authority regex")
});

pub(crate) fn narrow_functional_authority(section: &str, line: &str) -> String {
    if !matches!(
        section,
        "Script" | "Rewrite" | "URL Rewrite" | "Map Local" | "Body Rewrite" | "Header Rewrite"
    ) {
        return line.to_string();
    }
    let pattern = super::safety::functional_request_pattern(line);
    // Keep existing anchored rewrite matchers distinct: identical keys can
    // select different response payloads in Map Local and URL Rewrite.
    let narrowed = if (section == "Script" || !pattern.starts_with('^'))
        && !pattern.contains('|')
        && let Some(caps) = FIXED_HTTP_HOST.captures(pattern)
    {
        let host = caps.get(2).unwrap();
        let literal = host.as_str().replace(r"\.", ".").replace('.', r"\.");
        format!("^{}{literal}{}", &caps[1], &pattern[host.end()..])
    } else {
        narrow_http_authority_pattern(pattern)
    };
    if narrowed == pattern {
        return line.to_string();
    }
    // Parameter slices borrow this line, including when argument text resembles a pattern.
    let start = pattern.as_ptr().addr() - line.as_ptr().addr();
    format!(
        "{}{narrowed}{}",
        &line[..start],
        &line[start + pattern.len()..]
    )
}

pub fn normalize_hosts_source_line(line: &str) -> Option<Vec<String>> {
    let mut fields = line.split('#').next()?.split_whitespace();
    let address = fields.next()?.parse::<IpAddr>().ok()?;
    if !address.is_unspecified()
        && address != IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)
        && address != IpAddr::V6(std::net::Ipv6Addr::LOCALHOST)
    {
        return Some(Vec::new());
    }
    let mut rules = Vec::new();
    for host in fields {
        if !host.contains('.') {
            continue;
        }
        let rule = format!("DOMAIN,{}", host.to_ascii_lowercase());
        if crate::promax::rule::SurgeRule::parse(&rule).is_err() {
            return Some(Vec::new());
        }
        rules.push(rule);
    }
    Some(rules)
}

pub fn normalize_domain_source_line(line: &str) -> Option<String> {
    let mut candidate = line.trim();
    if candidate.is_empty()
        || candidate.starts_with('#')
        || candidate.starts_with(';')
        || candidate.starts_with('!')
    {
        return None;
    }
    candidate = candidate.strip_prefix("- ").unwrap_or(candidate).trim();
    if let Some(stripped) = candidate.strip_prefix("||") {
        candidate = stripped
            .strip_suffix("^|")
            .or_else(|| stripped.strip_suffix('^'))
            .unwrap_or(stripped);
    } else if candidate.split_whitespace().count() >= 2 {
        let mut rules = normalize_hosts_source_line(candidate)?;
        return (rules.len() == 1).then(|| rules.remove(0));
    }

    candidate = candidate
        .trim_matches(['\'', '"'])
        .trim_start_matches("+.")
        .trim_start_matches('.')
        .trim_end_matches('^');
    let subdomain_wildcard = candidate.starts_with("*.");
    if subdomain_wildcard {
        candidate = &candidate[2..];
    }
    if !candidate.contains('.')
        || candidate.contains('/')
        || candidate.contains(':')
        || candidate.parse::<IpAddr>().is_ok()
        || !DOMAIN.is_match(candidate)
    {
        return None;
    }

    let kind = if subdomain_wildcard || candidate.contains('*') || candidate.contains('?') {
        "DOMAIN-WILDCARD"
    } else {
        "DOMAIN-SUFFIX"
    };
    let domain = candidate.to_ascii_lowercase();
    let domain = if subdomain_wildcard {
        format!("*.{domain}")
    } else {
        domain
    };
    Some(format!("{kind},{domain}"))
}

#[cfg(test)]
mod tests {
    use super::normalize_domain_source_line;

    #[test]
    fn bilibili_defaults_keep_native_settings_and_remove_template_placeholders() {
        let source = include_str!("../../../../modules/source/local/BiliBili.ADBlock.sgmodule");
        let rendered = super::resolve_bili_adblock_arguments(source).unwrap();
        assert!(!rendered.contains("{{{"));
        assert!(rendered.contains("Storage=\"PersistentStore\""));
        assert!(rendered.contains("Privacy.Strict=\"false\""));
        assert!(rendered.contains("Feed.BlockUpLiveList=\"\""));
        assert!(rendered.contains("BiliBili.ADBlock.response.json.web = "));
    }

    #[test]
    fn bilibili_defaults_reject_unknown_arguments_and_non_argument_placeholders() {
        let source = "#!arguments = Storage:\"PersistentStore\",Feed.AD:true\n";
        for line in [
            "script = script-path=https://example.test/a.js, argument=\"{{{unknown}}}\"",
            "script = script-path=https://example.test/{{{Feed.AD}}}.js, argument=\"\"",
        ] {
            assert!(super::resolve_bili_adblock_arguments(&format!("{source}{line}\n")).is_err());
        }
    }

    #[test]
    fn ithome_defaults_keep_normal_banners_and_pinned_articles() {
        let source =
            include_str!("../../../../rulesets/Sources/LocalModules/IT之家去广告.beta.sgmodule");
        let output = super::resolve_ithome_adblock_arguments(source).unwrap();
        assert!(output.contains(r#"argument="[false,false]""#));
        assert!(!output.contains("{{{"));
        assert!(
            super::resolve_ithome_adblock_arguments(
                &source.replace("removePinnedArticles}}}", "removeOtherContent}}}",)
            )
            .is_err()
        );
    }

    #[test]
    fn tieba_merge_keeps_video_posts_and_does_not_change_unrelated_templates() {
        let template = "argument=per_filter_video_thread={{{per_filter_video}}}";
        assert_eq!(
            super::prepare_functional_source(
                "https://raw.githubusercontent.com/app2smile/rules/master/module/tieba.sgmodule",
                template
            ),
            "argument=per_filter_video_thread=0"
        );
        assert_eq!(
            super::prepare_functional_source("https://example.test/other.sgmodule", template),
            template
        );
    }

    #[test]
    fn tieba_host_expansion_preserves_matching_without_touching_image_hosts() {
        let pattern = r"^https?:\/\/(tiebac|c\.tieba)\.baidu\.com/c/f/ad/getFeedAd";
        let prepared = super::prepare_functional_source(
            "https://raw.githubusercontent.com/app2smile/rules/master/module/tieba.sgmodule",
            pattern,
        );
        let original = regex::Regex::new(pattern).unwrap();
        let expanded = regex::Regex::new(&prepared).unwrap();
        for (url, expected) in [
            ("https://tiebac.baidu.com/c/f/ad/getFeedAd", true),
            ("http://c.tieba.baidu.com/c/f/ad/getFeedAd?x=1", true),
            ("https://t10.baidu.com/c/f/ad/getFeedAd", false),
            (
                "https://unrelated.test/c.tieba.baidu.com/c/f/ad/getFeedAd",
                false,
            ),
        ] {
            assert_eq!(original.is_match(url), expected, "{url}");
            assert_eq!(expanded.is_match(url), expected, "{url}");
        }
    }

    #[test]
    fn host_wildcards_do_not_trigger_body_scripts_for_domains_in_url_paths() {
        for (pattern, target, unrelated) in [
            (
                r"^https?:\/\/.*cupid\.iqiyi\.com\/mixer\?",
                "https://api.cupid.iqiyi.com/mixer?ad=1",
                "https://unrelated.example/path/cupid.iqiyi.com/mixer?ad=1",
            ),
            (
                r"^https?:\/\/.*\.xima.*\.com\/mobile-user\/v\d\/homePage",
                "https://mobile.ximalaya.com/mobile-user/v1/homePage",
                "https://unrelated.example/path/.ximaevil.com/mobile-user/v1/homePage",
            ),
            (
                r"^https?://.+\.example\.test/feed/.*",
                "https://api.example.test/feed/a/b",
                "https://unrelated.test/path/api.example.test/feed/a/b",
            ),
        ] {
            let old = regex::Regex::new(&pattern.replace(r"\/", "/")).unwrap();
            assert!(old.is_match(target));
            assert!(old.is_match(unrelated));
            let optimized = super::narrow_http_authority_pattern(pattern);
            let new = regex::Regex::new(&optimized.replace(r"\/", "/")).unwrap();
            assert!(new.is_match(target), "lost target: {optimized}");
            assert!(
                !new.is_match(unrelated),
                "cross-authority match: {optimized}"
            );
        }
    }

    #[test]
    fn fixed_hosts_only_trigger_on_the_actual_request_authority() {
        let input = r"feed = type=http-response,pattern=https://api.rr.tv/watch/v4,requires-body=1,script-path=https://scripts.test/rr.js";
        let output = super::narrow_functional_authority("Script", input);
        assert_eq!(
            output,
            input.replacen("https://api.rr.tv", r"^https://api\.rr\.tv", 1)
        );
        let matcher =
            regex::Regex::new(crate::promax::safety::functional_request_pattern(&output)).unwrap();
        assert!(matcher.is_match("https://api.rr.tv/watch/v4?page=1"));
        assert!(!matcher.is_match("https://other.test/?url=https://api.rr.tv/watch/v4"));
        assert!(!matcher.is_match("https://apiXrrYtv/watch/v4"));
        let script = r"feed = type=http-request,pattern=^https?:\/\/s-api.smzdm\.com\/sou\/search_default_keyword,script-path=https://scripts.test/a.js";
        assert_eq!(
            super::narrow_functional_authority("Script", script),
            script.replace("s-api.", r"s-api\.")
        );
    }

    #[test]
    fn fixed_host_rewrites_are_idempotent_and_preserve_payloads() {
        for (section, line) in [
            ("URL Rewrite", r"https://tg.feidee.com/api/show _ reject"),
            (
                "Map Local",
                r#"https://tg.feidee.com/api/show data="https://tg.feidee.com/mock""#,
            ),
            (
                "Body Rewrite",
                r#"http-response-jq https://tg.feidee.com/api/show 'del(.ad)'"#,
            ),
        ] {
            let narrowed = super::narrow_functional_authority(section, line);
            assert_eq!(
                narrowed,
                line.replacen("https://tg.feidee.com", r"^https://tg\.feidee\.com", 1)
            );
            assert_eq!(
                super::narrow_functional_authority(section, &narrowed),
                narrowed
            );
        }
        for pattern in [
            r"^https://app.example.com/banner",
            r"https://app.example.com/banner|https://other.test/popup",
            r"https://.*\.example\.test/banner",
            r"https://(?!internal)app.example.com/banner",
            r"https://app.example.com:443/banner",
            r"https://app.example.com",
            r"https://192.0.2.1/banner",
        ] {
            assert_eq!(
                super::narrow_functional_authority("Map Local", pattern),
                pattern
            );
        }
    }

    #[test]
    fn authority_optimization_preserves_payloads_and_complex_patterns() {
        let line = r#"fixture = type=http-response,pattern=^https://.*\.example\.test/feed/.*,requires-body=1,script-path=https://scripts.test/a.js,argument="https://.*example.test""#;
        let narrowed = super::narrow_functional_authority("Script", line);
        assert_eq!(
            narrowed,
            line.replacen("https://.*", r"https://[^\x2f\x3f\x23]*", 1)
        );
        for pattern in [
            r"^https://(?!.*forbidden)api\.example\.test/.*",
            r"^https://[a-z.]*\.example\.test/.*",
            r"^https://api\.*example\.test/feed/.*",
            r"https://.*\.example\.test/feed",
        ] {
            assert_eq!(super::narrow_http_authority_pattern(pattern), pattern);
        }
    }

    #[test]
    fn authority_optimization_also_bounds_query_only_urls() {
        let pattern = r"^https://.*\.example\.test\?api=1";
        let narrowed = super::narrow_http_authority_pattern(pattern);
        let matcher = regex::Regex::new(&narrowed).unwrap();
        assert!(matcher.is_match("https://api.example.test?api=1"));
        assert!(!matcher.is_match("https://unrelated.test/path/api.example.test?api=1"));
    }

    #[test]
    fn authority_optimization_never_edits_argument_text_that_looks_like_a_pattern() {
        let line = r#"fixture = type=http-response,argument="pattern=^https://.*\.payload\.test/feed",pattern=^https://.*\.api\.test/ads,requires-body=1,script-path=https://scripts.test/a.js"#;
        let narrowed = super::narrow_functional_authority("Script", line);
        assert!(narrowed.contains(r#"argument="pattern=^https://.*\.payload\.test/feed""#));
        assert!(narrowed.contains(r"pattern=^https://[^\x2f\x3f\x23]*\.api\.test/ads"));
    }

    #[test]
    fn preserves_subdomain_only_wildcards() {
        assert_eq!(
            normalize_domain_source_line("*.example.test").as_deref(),
            Some("DOMAIN-WILDCARD,*.example.test")
        );
        assert_eq!(
            normalize_domain_source_line("||*.example.test^").as_deref(),
            Some("DOMAIN-WILDCARD,*.example.test")
        );
        assert_eq!(
            normalize_domain_source_line("+.example.test").as_deref(),
            Some("DOMAIN-SUFFIX,example.test")
        );
        assert_eq!(
            normalize_domain_source_line(".example.test").as_deref(),
            Some("DOMAIN-SUFFIX,example.test")
        );
    }

    #[test]
    fn recognizes_plain_hosts_and_adblock_domain_lines() {
        assert_eq!(
            normalize_domain_source_line("ads.example.com").as_deref(),
            Some("DOMAIN-SUFFIX,ads.example.com")
        );
        assert_eq!(
            normalize_domain_source_line("0.0.0.0 tracker.example.net").as_deref(),
            Some("DOMAIN,tracker.example.net")
        );
        assert_eq!(
            normalize_domain_source_line("||telemetry.example.org^").as_deref(),
            Some("DOMAIN-SUFFIX,telemetry.example.org")
        );
        assert_eq!(
            normalize_domain_source_line("- '+.sponsor.example.dev'").as_deref(),
            Some("DOMAIN-SUFFIX,sponsor.example.dev")
        );
    }

    #[test]
    fn hosts_sources_keep_exact_aliases_and_ignore_real_ip_mappings() {
        assert_eq!(
            super::normalize_hosts_source_line(
                "0.0.0.0 ads.example.test TRACK.example.test # sinkhole"
            ),
            Some(vec![
                "DOMAIN,ads.example.test".into(),
                "DOMAIN,track.example.test".into()
            ])
        );
        for line in [
            "127.0.0.1 localhost",
            "::1 localhost ip6-localhost",
            "192.0.2.1 real.example.test",
            "0.0.0.0 *.example.test",
            "0.0.0.0 bad..example.test",
        ] {
            assert_eq!(
                super::normalize_hosts_source_line(line),
                Some(vec![]),
                "{line}"
            );
        }
        assert!(normalize_domain_source_line("203.0.113.1 service.example.test").is_none());
        assert_eq!(
            super::normalize_hosts_source_line(":: tracker.example.test"),
            Some(vec!["DOMAIN,tracker.example.test".into()])
        );
    }
}
