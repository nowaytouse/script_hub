//! Subscription slots and conservative sanitization for encrypted public templates.

#[cfg(any(test, target_os = "macos", target_os = "windows"))]
pub(crate) mod delivery;
mod derived;
mod flclash;
mod groups;
pub(crate) use groups::{add_subscription_group, subscription_groups};
mod links;
#[cfg(any(test, target_os = "macos", target_os = "windows"))]
pub(crate) mod release;
mod source_refs;
#[cfg(any(test, target_os = "macos", target_os = "windows"))]
pub(crate) mod surge_api;
pub use source_refs::{TemplateRuleReferences, final_ruleset_references};

use super::{Client, MAX_TEMPLATE_BYTES, MAX_TEMPLATES, Template, UnlockedVault, VaultError};
use crate::general_update::manual_routing;
use regex::Regex;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::LazyLock;
use url::Url;
use zeroize::Zeroizing;

pub(crate) fn unlock_for_display(
    bytes: &[u8],
    password: &str,
) -> Result<UnlockedVault, VaultError> {
    let mut vault = super::unlock(bytes, password)?;
    if bytes == include_bytes!("../../assets/templates.vault") {
        prepare_public(&mut vault)?;
    }
    Ok(vault)
}

fn prepare_public(vault: &mut UnlockedVault) -> Result<(), VaultError> {
    for template in &vault.library().templates {
        links::validate_urls(&template.content)?;
        if template.client == Client::Shadowrocket {
            let (_, tail) = template
                .content
                .split_once("[Rule]\n")
                .ok_or(VaultError::Format)?;
            let rules = tail.split("\n[").next().ok_or(VaultError::Format)?;
            validate_shadowrocket_policies(&template.content, rules.trim())?;
        }
    }
    let surge = vault
        .library_mut()
        .templates
        .iter_mut()
        .find(|template| template.client == Client::Surge)
        .ok_or(VaultError::Format)?;
    apply_public_network_defaults(&mut surge.content)?;
    link_manual_routing(&mut surge.content)?;
    // Shadowrocket and sing-box are authenticated release snapshots, not live projections.
    let flclash = derived::bundled_flclash(&sanitized_surge(surge)?)?;
    vault.library_mut().templates.push(flclash);
    vault.validate_for_storage()?;
    Ok(())
}

const PROXY_PROBE: &str = "https://cp.cloudflare.com/generate_204";

// Only the authenticated public sample is migrated. Validate every old setting
// before touching it. Duplicate or unrecognised input must not select a fallback.
fn apply_public_network_defaults(profile: &mut String) -> Result<(), VaultError> {
    use crate::pipeline::firewall_sync::{
        ALIDNS_DOH, ALIDNS_DOH_BOOTSTRAP, ALIDNS_DOH_HOST, BIT18_DOH_HOST, CLOUDFLARE_DOH,
        exact_dns_bindings, regional_zones,
    };
    const MIXED: &str = concat!(
        "https://dns.alidns.com/dns-query, https://doh.18bit.cn/dns-query, ",
        "https://cloudflare-dns.com/dns-query, https://dns.adguard-dns.com/dns-query",
    );
    const OLD_BOOTSTRAP: &str =
        "223.5.5.5, 2400:3200::1, 1.1.1.1, 2606:4700:4700::1111, 94.140.14.14, 2a10:50c0::ad1:ff";
    let settings = [
        (
            "encrypted-dns-server",
            ALIDNS_DOH,
            &[MIXED, "https://dns.adguard-dns.com/dns-query"][..],
        ),
        ("dns-server", ALIDNS_DOH_BOOTSTRAP, &[OLD_BOOTSTRAP][..]),
        // Resolve proxy nodes before any proxy exists. Do not change the
        // destination's route or ask Surge to resolve proxied hostnames locally.
        ("encrypted-dns-follow-outbound-mode", "false", &["true"][..]),
        // The old HEAD endpoint closes each connection, invalidating reuse measurements.
        (
            "proxy-test-url",
            PROXY_PROBE,
            &["https://connectivitycheck.grapheneos.network/generate_204"][..],
        ),
    ];
    let mut seen = settings.map(|_| false);
    let mut guards = [
        "use-local-host-item-for-proxy",
        "encrypted-dns-skip-cert-verification",
    ]
    .map(|key| (key, false));
    let mut changes = Vec::new();
    let mut section = "";
    let mut has_general = false;
    let mut host_start = None;
    let mut offset = 0;
    for line in profile.split_inclusive('\n') {
        let body = inline_comment(line).0.trim();
        if body.starts_with('[') {
            section = body;
            if body.eq_ignore_ascii_case("[General]") {
                if has_general {
                    return Err(VaultError::Format);
                }
                has_general = true;
            } else if body.eq_ignore_ascii_case("[Host]")
                && host_start.replace(offset + line.len()).is_some()
            {
                return Err(VaultError::Format);
            }
        } else if section.eq_ignore_ascii_case("[SSID Setting]")
            && !body.starts_with(['#', ';', '/'])
            && body.to_ascii_lowercase().contains("dns-server")
        {
            return Err(VaultError::Format);
        } else if section.eq_ignore_ascii_case("[General]")
            && let Some((key, raw)) = body.split_once('=')
        {
            if key.trim().eq_ignore_ascii_case("fallback-dns-server") {
                return Err(VaultError::Format);
            }
            for (guard, found) in &mut guards {
                if key.trim().eq_ignore_ascii_case(guard)
                    && (std::mem::replace(found, true) || raw.trim() != "false")
                {
                    return Err(VaultError::Format);
                }
            }
            for (i, (name, target, legacy)) in settings.iter().enumerate() {
                if key.trim().eq_ignore_ascii_case(name) {
                    let value = raw.trim();
                    if seen[i] || (value != *target && !legacy.contains(&value)) {
                        return Err(VaultError::Format);
                    }
                    seen[i] = true;
                    let start = offset + line.find(value).ok_or(VaultError::Format)?;
                    changes.push((start..start + value.len(), *target));
                }
            }
        }
        offset += line.len();
    }
    if seen.contains(&false) {
        return Err(VaultError::Format);
    }
    let start = host_start.ok_or(VaultError::Format)?;
    // v2 repeated the global resolver and listed proxy destinations here.
    // Only migrate the complete old block, never part of a user override.
    let mut bindings = String::new();
    for (host, resolver) in exact_dns_bindings() {
        bindings.push_str(&format!("{host} = server:https://{resolver}/dns-query\n"));
    }
    for zone in regional_zones() {
        bindings.push_str(&format!(
            "{zone} = server:{ALIDNS_DOH}\n*.{zone} = server:{ALIDNS_DOH}\n"
        ));
    }
    let hosts = &profile[start..];
    // PayPal is DIRECT before GlobalProxy and the first IP rules. The
    // remaining international endpoints are forwarded as hostnames by default.
    let direct = format!("api-m.paypal.com = server:{CLOUDFLARE_DOH}\n");
    let remainder = hosts
        .strip_prefix(&bindings)
        .or_else(|| hosts.strip_prefix(&direct))
        .unwrap_or(hosts);
    changes.push((
        start..start + hosts.len() - remainder.len(),
        direct.as_str(),
    ));
    // The sample also has a literal AliDNS bootstrap and a legacy DNS alias.
    // Reject additional or conflicting resolvers instead of relying on order.
    let mut accepted = BTreeMap::from([
        (ALIDNS_DOH_HOST, ALIDNS_DOH_BOOTSTRAP),
        (BIT18_DOH_HOST, "server:https://dns.alidns.com/dns-query"),
    ]);
    for line in remainder
        .lines()
        .map(|line| inline_comment(line).0.trim())
        .take_while(|line| !line.starts_with('['))
    {
        if line.is_empty() || line.starts_with(['#', ';', '/']) {
            continue;
        }
        let (key, value) = line.split_once('=').ok_or(VaultError::Format)?;
        if accepted.remove(key.trim()) != Some(value.trim()) {
            return Err(VaultError::Format);
        }
    }
    if accepted.contains_key(ALIDNS_DOH_HOST) {
        return Err(VaultError::Format);
    }
    changes.sort_by_key(|(range, _)| range.start);
    for (range, value) in changes.into_iter().rev() {
        profile.replace_range(range, value);
    }
    Ok(())
}

fn append_groups(profile: &mut String, content: &str) -> Result<(), VaultError> {
    let (_, groups) = profile
        .split_once("[Proxy Group]\n")
        .ok_or(VaultError::Format)?;
    let end = groups.find("\n[").ok_or(VaultError::Format)?;
    profile.insert_str(profile.len() - groups.len() + end + 1, content);
    Ok(())
}

// Only the authenticated bundled Surge profile opts into the public linked sections.
fn link_manual_routing(profile: &mut String) -> Result<(), VaultError> {
    links::validate_url(manual_routing::URL)?;
    let include = format!("#!include {}\n", manual_routing::URL);
    if profile.contains("#!include") || profile.contains("[Ruleset *]") {
        return Err(VaultError::Format);
    }
    append_groups(profile, &include)?;
    let (_, rules) = profile.split_once("[Rule]\n").ok_or(VaultError::Format)?;
    let first = rules
        .split("\n[")
        .next()
        .unwrap_or_default()
        .find("RULE-SET,Direct,DIRECT,")
        .ok_or(VaultError::Format)?;
    profile.insert_str(profile.len() - rules.len() + first, &include);
    profile.push_str(&format!("\n[Ruleset *]\n{include}"));
    Ok(())
}

fn validate_shadowrocket_policies(profile: &str, rules: &str) -> Result<(), VaultError> {
    let groups = profile
        .split_once("[Proxy Group]")
        .ok_or(VaultError::Format)?
        .1
        .lines()
        .map(str::trim)
        .take_while(|line| !line.starts_with('['))
        .filter(|line| !line.starts_with(['#', ';']) && !line.starts_with("//"))
        .filter_map(|line| line.split_once('=').map(|(name, _)| name.trim()))
        .collect::<std::collections::BTreeSet<_>>();
    for line in rules.lines().filter(|line| !line.starts_with('#')) {
        let mut fields = line.split(',');
        let kind = fields.next().ok_or(VaultError::Format)?;
        let policy = fields
            .nth(usize::from(kind != "FINAL"))
            .ok_or(VaultError::Format)?;
        if !matches!(policy, "DIRECT" | "REJECT") && !groups.contains(policy) {
            return Err(VaultError::Format);
        }
    }
    Ok(())
}

/// Derives client profiles from a sanitized Surge template with explicit subscription slots.
/// Rejects content that still requires sanitization instead of silently changing slot bindings.
/// This does not unlock a library, fetch subscriptions, write files or activate a client.
pub fn project_surge_profiles(surge: &Template) -> Result<Vec<Template>, VaultError> {
    derived::derive(&sanitized_surge(surge)?)
}

fn sanitized_surge(surge: &Template) -> Result<Template, VaultError> {
    let sanitized = sanitize(surge)?;
    if sanitized.content != surge.content {
        return Err(VaultError::Format);
    }
    Ok(sanitized)
}

const SLOT_PREFIX: &str = "{{SUBSCRIPTION_";
const MAX_SUBSCRIPTION_BYTES: usize = 8192;
pub(crate) const GEOIP_MANUAL_NOTE: &str = "# GeoIP Country database (manual): https://raw.githubusercontent.com/nowaytouse/script_hub/master/rulesets/GeoData/Country.mmdb";
pub(crate) const ASN_MANUAL_NOTE: &str = "# ASN database (manual): https://raw.githubusercontent.com/nowaytouse/script_hub/master/rulesets/GeoData/ASN.mmdb";
static URLS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)https?://[^\s,<>"']+"#).expect("constant URL pattern"));
static FIELD_ASSIGNMENTS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)(?:^|[,\s{?&])\\?["']?([a-z][a-z0-9_-]*)\\?["']?\s*[:=]"#)
        .expect("constant field assignment pattern")
});

fn checked_push(output: &mut String, value: &str) -> Result<(), VaultError> {
    if output.len().saturating_add(value.len()) > MAX_TEMPLATE_BYTES {
        return Err(VaultError::TooLarge);
    }
    output.push_str(value);
    Ok(())
}

fn slot_ranges(content: &str) -> Result<Vec<(usize, usize, String)>, VaultError> {
    let mut slots = Vec::new();
    let mut offset = 0;
    while let Some(relative) = content[offset..].find(SLOT_PREFIX) {
        let start = offset + relative;
        let number_start = start + SLOT_PREFIX.len();
        let tail = &content[number_start..];
        let digits_len = tail.find("}}").ok_or(VaultError::Format)?;
        let digits = &tail[..digits_len];
        if digits.starts_with('0') || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(VaultError::Format);
        }
        let number: usize = digits.parse().map_err(|_| VaultError::Format)?;
        if !(1..=MAX_TEMPLATES).contains(&number) {
            return Err(VaultError::Format);
        }
        let end = number_start + digits_len + 2;
        slots.push((start, end, format!("SUBSCRIPTION_{number}")));
        offset = end;
    }
    Ok(slots)
}

fn credential_key(key: &str) -> bool {
    let key = key.trim();
    key.get(..8)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("http-api"))
        || [
            "ca-p12",
            "ca-passphrase",
            "passphrase",
            "password",
            "passwd",
            "token",
            "secret",
            "api-key",
            "api_key",
            "private-key",
            "private_key",
            "preshared-key",
            "preshared_key",
            "authorization",
            "external-controller",
            "external-controller-tls",
        ]
        .iter()
        .any(|candidate| key.eq_ignore_ascii_case(candidate))
}

fn contains_credentials(content: &str) -> bool {
    FIELD_ASSIGNMENTS.captures_iter(content).any(|capture| {
        capture
            .get(1)
            .is_some_and(|key| credential_key(key.as_str()))
    }) || URLS.find_iter(content).any(|matched| {
        let Ok(parsed) = Url::parse(matched.as_str()) else {
            return true;
        };
        !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.query_pairs().any(|(name, _)| {
                credential_key(&name)
                    || ["key", "auth", "access_token"]
                        .iter()
                        .any(|candidate| name.eq_ignore_ascii_case(candidate))
            })
    })
}

fn inline_comment(line: &str) -> (&str, &str) {
    let boundary = line.char_indices().find_map(|(index, character)| {
        if !matches!(character, ' ' | '\t') {
            return None;
        }
        let following = line[index..].trim_start_matches([' ', '\t']);
        (following.starts_with('#') || following.starts_with("//")).then_some(index)
    });
    boundary.map_or((line, ""), |index| (&line[..index], &line[index..]))
}

fn policy_paths(line: &str, counter: &mut usize) -> Result<Zeroizing<String>, VaultError> {
    let mut output = Zeroizing::new(String::new());
    let mut found = false;
    for segment in line.split_inclusive(',') {
        let (field, comma) = segment
            .strip_suffix(',')
            .map_or((segment, ""), |field| (field, ","));
        let Some((key, value)) = field.split_once('=') else {
            checked_push(&mut output, segment)?;
            continue;
        };
        if !key.trim().eq_ignore_ascii_case("policy-path") {
            checked_push(&mut output, segment)?;
            continue;
        }
        if found {
            return Err(VaultError::Format);
        }
        found = true;
        // Original values are discarded; validate user-supplied URLs when rendering.
        *counter += 1;
        if *counter > MAX_TEMPLATES {
            return Err(VaultError::TooLarge);
        }
        let prefix_len = field.len() - value.len();
        checked_push(&mut output, &field[..prefix_len])?;
        checked_push(
            &mut output,
            &value[..value.len() - value.trim_start().len()],
        )?;
        checked_push(&mut output, &format!("{{{{SUBSCRIPTION_{counter}}}}}"))?;
        if !value.trim().is_empty() {
            checked_push(&mut output, &value[value.trim_end().len()..])?;
        }
        checked_push(&mut output, comma)?;
    }
    Ok(output)
}

/// Removes supported private fields before a template is placed in a public vault.
pub fn sanitize(template: &Template) -> Result<Template, VaultError> {
    if template.client == Client::FlClash {
        return flclash::sanitize(template);
    }
    // Arbitrary sing-box JSON can embed credentials in protocol-specific fields.
    if matches!(template.client, Client::Other | Client::SingBox) || template.content.contains('\0')
    {
        return Err(VaultError::Format);
    }
    if template.content.len() > MAX_TEMPLATE_BYTES {
        return Err(VaultError::TooLarge);
    }
    let mut output = Zeroizing::new(String::new());
    let mut section = "";
    let mut counter = 0;
    for raw in template.content.split_inclusive('\n') {
        let (line, ending) = if let Some(line) = raw.strip_suffix("\r\n") {
            (line, "\r\n")
        } else if let Some(line) = raw.strip_suffix('\n') {
            (line, "\n")
        } else {
            (raw, "")
        };
        let trimmed = line.trim().trim_start_matches('\u{feff}');
        if trimmed.starts_with(['#', ';']) || trimmed.starts_with("//") {
            // Preserve this exact reviewed public resource note, while keeping
            // arbitrary URLs and possible subscriptions out of comments.
            if matches!(trimmed, GEOIP_MANUAL_NOTE | ASN_MANUAL_NOTE)
                || template.client == Client::Surge
                    && trimmed.strip_prefix("#!include ") == Some(manual_routing::URL)
                || !URLS.is_match(line) && !contains_credentials(line)
            {
                checked_push(&mut output, raw)?;
            }
            continue;
        }
        if let Some(header) = trimmed
            .strip_prefix('[')
            .and_then(|value| value.strip_suffix(']'))
        {
            section = header;
            checked_push(&mut output, raw)?;
            continue;
        }
        let (active, comment) = inline_comment(line);
        let policy_group = section.eq_ignore_ascii_case("Proxy Group");
        if !policy_group
            && active
                .split_once('=')
                .is_some_and(|(key, _)| credential_key(key))
        {
            continue;
        }
        if section.eq_ignore_ascii_case("Proxy") && !active.trim().is_empty() {
            return Err(VaultError::Format);
        }
        let replaced = if template.client == Client::Surge && policy_group {
            Some(policy_paths(active, &mut counter)?)
        } else {
            if active.split(',').any(|field| {
                field
                    .split_once('=')
                    .is_some_and(|(key, _)| key.trim().eq_ignore_ascii_case("policy-path"))
            }) {
                return Err(VaultError::Format);
            }
            None
        };
        let active = replaced.as_ref().map_or(active, |value| value.as_str());
        let parameters = if policy_group {
            active.split_once('=').map_or(active, |(_, value)| value)
        } else {
            active
        };
        if contains_credentials(parameters) {
            return Err(VaultError::Format);
        }
        checked_push(&mut output, active)?;
        if !URLS.is_match(comment) && !contains_credentials(comment) {
            checked_push(&mut output, comment)?;
        }
        checked_push(&mut output, ending)?;
    }
    Ok(Template {
        name: template.name.clone(),
        client: template.client,
        content: std::mem::take(&mut *output),
    })
}

/// Returns the unique subscription slot names in their first appearance order.
pub fn subscription_slots(template: &Template) -> Vec<String> {
    if template.client == Client::FlClash {
        return flclash::subscription_slots(template).unwrap_or_default();
    }
    let Ok(ranges) = slot_ranges(&template.content) else {
        return Vec::new();
    };
    let mut names = Vec::new();
    for (_, _, name) in ranges {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// Renders only explicit subscription slots, without fetching their URLs.
pub fn render(
    template: &Template,
    subscriptions: &BTreeMap<String, String>,
) -> Result<Zeroizing<String>, VaultError> {
    links::validate_urls(&template.content)?;
    if template.client == Client::FlClash {
        return flclash::render(template, subscriptions, false);
    }
    if template.content.len() > MAX_TEMPLATE_BYTES || template.content.contains('\0') {
        return Err(VaultError::TooLarge);
    }
    let ranges = slot_ranges(&template.content)?;
    let names = subscription_slots(template);
    if subscriptions.len() != names.len()
        || names.iter().any(|name| !subscriptions.contains_key(name))
    {
        return Err(VaultError::Format);
    }
    for value in subscriptions.values() {
        validate_subscription_url(value)?;
    }
    let mut output = Zeroizing::new(String::new());
    let mut offset = 0;
    for (start, end, name) in ranges {
        checked_push(&mut output, &template.content[offset..start])?;
        checked_push(
            &mut output,
            subscriptions.get(&name).ok_or(VaultError::Format)?,
        )?;
        offset = end;
    }
    checked_push(&mut output, &template.content[offset..])?;
    if template.client == Client::SingBox {
        let parsed: serde_json::Value =
            serde_json::from_str(&output).map_err(|_| VaultError::Format)?;
        if !parsed.is_object() {
            return Err(VaultError::Format);
        }
    }
    Ok(output)
}

pub(crate) fn render_flclash_windows_dns(
    template: &Template,
    subscriptions: &BTreeMap<String, String>,
) -> Result<Zeroizing<String>, VaultError> {
    if template.client != Client::FlClash {
        return Err(VaultError::Format);
    }
    links::validate_urls(&template.content)?;
    flclash::render(template, subscriptions, true)
}

/// Conservatively recognizes the supported FlClash YAML template shape.
/// This never fetches URLs or inspects the user's installed client configuration.
pub fn is_flclash_config(content: &str) -> bool {
    flclash::is_config(content)
}

/// Validates one HTTPS subscription URL for insertion into a configuration field.
pub fn validate_subscription_url(input: &str) -> Result<(), VaultError> {
    if input.is_empty()
        || input.len() > MAX_SUBSCRIPTION_BYTES
        || input.chars().any(|character| {
            character.is_control()
                || character.is_whitespace()
                || matches!(character, ',' | '#' | '\'' | '"' | '\\' | '{' | '}')
        })
    {
        return Err(VaultError::Format);
    }
    let parsed = Url::parse(input).map_err(|_| VaultError::Format)?;
    if parsed.scheme() != "https"
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.fragment().is_some()
    {
        return Err(VaultError::Format);
    }
    Ok(())
}

/// Imports a UTF-8 configuration without normalizing its bytes or logging its path.
pub fn import_template(path: &Path, client: Client) -> Result<Template, VaultError> {
    let bytes = Zeroizing::new(super::read_bounded(path)?);
    if bytes.len() > MAX_TEMPLATE_BYTES {
        return Err(VaultError::TooLarge);
    }
    let content = std::str::from_utf8(&bytes).map_err(|_| VaultError::Format)?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(VaultError::Format)?;
    if content.is_empty()
        || content.contains('\0')
        || name.len() > 256
        || name.contains(['\r', '\n'])
    {
        return Err(VaultError::Format);
    }
    Ok(Template {
        name: name.to_string(),
        client,
        content: content.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_network_defaults_only_replace_expected_settings_once() {
        use crate::pipeline::firewall_sync::{ALIDNS_DOH, ALIDNS_DOH_BOOTSTRAP};
        let mixed = "https://dns.alidns.com/dns-query, https://doh.18bit.cn/dns-query, https://cloudflare-dns.com/dns-query, https://dns.adguard-dns.com/dns-query";
        let sample = |value: &str| {
            format!(
                "[General]\n# retained {mixed}\ndns-server = {ALIDNS_DOH_BOOTSTRAP}\n  encrypted-dns-server = {value}   // preserve\nencrypted-dns-follow-outbound-mode = true\nproxy-test-url = https://connectivitycheck.grapheneos.network/generate_204\n[Host]\ndns.alidns.com = {ALIDNS_DOH_BOOTSTRAP}\ndoh.18bit.cn = server:https://dns.alidns.com/dns-query\n"
            )
        };
        for value in [mixed, "https://dns.adguard-dns.com/dns-query", ALIDNS_DOH] {
            let mut profile = sample(value);
            apply_public_network_defaults(&mut profile).unwrap();
            assert!(profile.starts_with(&format!("[General]\n# retained {mixed}\ndns-server = {ALIDNS_DOH_BOOTSTRAP}\n  encrypted-dns-server = {ALIDNS_DOH}   // preserve\nencrypted-dns-follow-outbound-mode = false\nproxy-test-url = {PROXY_PROBE}\n[Host]\n")));
            assert!(profile.ends_with(&format!("dns.alidns.com = {ALIDNS_DOH_BOOTSTRAP}\ndoh.18bit.cn = server:https://dns.alidns.com/dns-query\n")));
            assert_eq!(profile.matches(" = server:").count(), 2);
            assert!(
                profile
                    .contains("\napi-m.paypal.com = server:https://cloudflare-dns.com/dns-query\n")
            );
            let first = profile.clone();
            apply_public_network_defaults(&mut profile).unwrap();
            assert_eq!(profile, first);
        }
        for original in [
            "[General]\n[Host]\nencrypted-dns-server = bad\n".into(),
            sample("https://other.example/dns-query"),
            sample(&format!("{mixed}\nEncrypted-DNS-Server={ALIDNS_DOH}")),
            sample(mixed).replace(ALIDNS_DOH_BOOTSTRAP, "192.0.2.1"),
            sample(mixed).replace("[Host]", "[GENERAL]\n[Host]"),
            sample(mixed).replace("[Host]", "[Host]\n[Host]"),
            sample(mixed).replace("mode = true", "mode = typo"),
            sample(mixed).replace("proxy-test-url", "unrecognized-key"),
            sample(mixed).replace("grapheneos.network", "other.invalid"),
            sample(mixed).replace("[Host]", &format!("Proxy-Test-URL = {PROXY_PROBE}\n[Host]")),
            sample(mixed).replace("dns.alidns.com = ", "other.example = "),
            sample(mixed).replace("[Host]", "fallback-dns-server = system\n[Host]"),
            sample(mixed).replace("[Host]", "use-local-host-item-for-proxy = true\n[Host]"),
            sample(mixed).replace("[Host]", "use-local-host-item-for-proxy = false\nUse-Local-Host-Item-For-Proxy = false\n[Host]"),
            sample(mixed).replace("[Host]", "encrypted-dns-skip-cert-verification = true\n[Host]"),
            sample(mixed).replace("[Host]", "[Host]\napi-m.paypal.com = server:system"),
            sample(mixed).replace("[Host]", "[Host]\napi-m.paypal.com = server:https://cloudflare-dns.com/dns-query\napi-m.paypal.com = server:https://cloudflare-dns.com/dns-query"),
            sample(mixed).replace(
                "[Host]",
                "[SSID Setting]\nSSID:test encrypted-dns-server=off\n[Host]",
            ),
            sample(mixed).replace(
                "server:https://dns.alidns.com/dns-query",
                "server:https://filter.invalid/dns-query",
            ),
            sample(mixed).replace(
                "server:https://dns.alidns.com/dns-query",
                "server:system, server:https://filter.invalid/dns-query",
            ),
        ] {
            let mut profile = original.clone();
            assert!(apply_public_network_defaults(&mut profile).is_err());
            assert_eq!(profile, original);
        }
    }

    fn template(client: Client, content: &str) -> Template {
        Template {
            name: "fixture.conf".to_string(),
            client,
            content: content.to_string(),
        }
    }

    #[test]
    fn only_the_exact_reviewed_geoip_comment_survives_public_sanitization() {
        let source = format!(
            "[General]\n{GEOIP_MANUAL_NOTE}\n{GEOIP_MANUAL_NOTE}?token=fixture-only\n# Private resource: https://private.example.test/subscription\n"
        );
        let sanitized = sanitize(&template(Client::Shadowrocket, &source)).unwrap();
        assert_eq!(
            sanitized.content,
            format!("[General]\n{GEOIP_MANUAL_NOTE}\n")
        );
    }

    #[test]
    fn public_projection_preserves_sanitized_subscription_slots() {
        let source = template(
            Client::Surge,
            "# Ordinary public guidance\n[Proxy Group]\nBank = select, DIRECT, policy-path={{SUBSCRIPTION_1}}\nOther = select, Bank, policy-path={{SUBSCRIPTION_2}}\n[Rule]\nFINAL,Other\n",
        );
        let output = project_surge_profiles(&source).unwrap();
        let flclash = output
            .iter()
            .find(|profile| profile.client == Client::FlClash)
            .unwrap();
        assert_eq!(
            subscription_slots(flclash),
            ["SUBSCRIPTION_1", "SUBSCRIPTION_2"]
        );
        let yaml: serde_json::Value = serde_saphyr::from_str(&flclash.content).unwrap();
        assert!(yaml.get("proxies").is_none());
        assert_eq!(
            yaml["proxy-providers"]["subscription_1"]["url"],
            "{{SUBSCRIPTION_1}}"
        );
        assert_eq!(
            yaml["proxy-providers"]["subscription_2"]["url"],
            "{{SUBSCRIPTION_2}}"
        );
    }

    #[test]
    fn public_projection_rejects_unsanitized_private_content_without_disclosing_it() {
        let safe =
            "[Proxy Group]\nBank = select, policy-path={{SUBSCRIPTION_1}}\n[Rule]\nFINAL,Bank\n";
        for source in [
            safe.replace(
                "{{SUBSCRIPTION_1}}",
                "https://subscription.example.invalid/path?token=fixture-private-marker",
            ),
            safe.replace(
                "policy-path={{SUBSCRIPTION_1}}",
                "policy-path={{SUBSCRIPTION_1}}, policy-regex-filter=\"https://subscription.example.invalid/path?token=fixture-private-marker\"",
            ),
            format!(
                "[Proxy]\nNode = trojan, private.example.invalid, 443, password=fixture-private-marker\n{safe}"
            ),
            format!("[General]\nhttp-api=fixture-private-marker@127.0.0.1:6171\n{safe}"),
            format!("# https://subscription.example.invalid/fixture-private-marker\n{safe}"),
        ] {
            let error = project_surge_profiles(&template(Client::Surge, &source))
                .err()
                .expect("Private source content must not produce public projections");
            assert!(matches!(error, VaultError::Format));
            assert!(!error.to_string().contains("fixture-private-marker"));
        }
    }

    #[test]
    fn public_projection_does_not_silently_renumber_existing_slots() {
        let source = template(
            Client::Surge,
            "[Proxy Group]\nBank = select, policy-path={{SUBSCRIPTION_2}}\n[Rule]\nFINAL,Bank\n",
        );
        assert!(matches!(
            project_surge_profiles(&source),
            Err(VaultError::Format)
        ));
    }

    #[test]
    fn public_surge_template_replaces_only_policy_subscriptions() {
        let original = template(
            Client::Surge,
            "[Proxy Group]\r\nOne = select, policy-path=https://private.fixture/sub/one?token=secret, update-interval=3600\r\nTwo = url-test, policy-path=https://private.fixture/sub/two // keep\r\n[Rule]\r\nRULE-SET,https://rules.fixture/public.list,Example\r\n",
        );
        let sanitized = sanitize(&original).unwrap();
        assert_eq!(
            sanitized.content,
            "[Proxy Group]\r\nOne = select, policy-path={{SUBSCRIPTION_1}}, update-interval=3600\r\nTwo = url-test, policy-path={{SUBSCRIPTION_2}} // keep\r\n[Rule]\r\nRULE-SET,https://rules.fixture/public.list,Example\r\n"
        );
        assert_eq!(
            subscription_slots(&sanitized),
            ["SUBSCRIPTION_1", "SUBSCRIPTION_2"]
        );
        assert!(original.content.contains("token=secret"));
        assert_eq!(sanitize(&sanitized).unwrap().content, sanitized.content);
    }

    #[test]
    fn public_templates_remove_credentials_and_private_comment_urls() {
        let original = template(
            Client::Surge,
            "[General]\nhttp-api = local-secret@127.0.0.1:6171\n# Old subscription https://private.fixture/opaque-secret\n# ordinary guidance\n[MITM]\nca-p12 = private-certificate\nca-passphrase = private-passphrase\nhostname = example.test\n",
        );
        assert_eq!(
            sanitize(&original).unwrap().content,
            "[General]\n# ordinary guidance\n[MITM]\nhostname = example.test\n"
        );
    }

    #[test]
    fn unsupported_embedded_credentials_fail_without_disclosing_them() {
        for content in [
            "[Proxy]\nExample = trojan, private.fixture, 443, password=hidden-value\n",
            "[Script]\nexample = http-request, script-path=https://user:password@fixture.test/script.js\n",
            "[Script]\nexample = http-response, script-path=https://fixture.test/script.js?to%6ben=hidden-value\n",
            "[General]\nencrypted-dns-server = https://[::1]/dns?to%6ben=hidden-value\n",
            "[Script]\nexample = http-request, script-path=https://fixture.test/script.js?KEY=hidden-value\n",
            "[Script]\nexample = http-response, argument={\"secret\":\"hidden-value\"}\n",
        ] {
            let result = sanitize(&template(Client::Surge, content));
            assert!(result.is_err());
            assert!(!result.err().unwrap().to_string().contains("hidden-value"));
        }
    }

    #[test]
    fn shadowrocket_configuration_does_not_gain_surge_subscription_fields() {
        let original = template(
            Client::Shadowrocket,
            "[General]\ndns-server = system\n[Rule]\nDOMAIN,example.test,Example\n",
        );
        let sanitized = sanitize(&original).unwrap();
        assert_eq!(sanitized.content, original.content);
        assert!(subscription_slots(&sanitized).is_empty());
        assert_eq!(
            &*render(&sanitized, &BTreeMap::new()).unwrap(),
            &original.content
        );
    }

    #[test]
    fn rendering_requires_each_explicit_binding_and_preserves_other_urls() {
        let configured = template(
            Client::Surge,
            "[Proxy Group]\nExample = select, policy-path={{SUBSCRIPTION_1}}\n[Rule]\nRULE-SET,https://rules.fixture/public.list,Example\n",
        );
        assert!(render(&configured, &BTreeMap::new()).is_err());
        let bindings = BTreeMap::from([(
            "SUBSCRIPTION_1".to_string(),
            "https://subscription.fixture/path?token=new-value".to_string(),
        )]);
        assert_eq!(
            &*render(&configured, &bindings).unwrap(),
            "[Proxy Group]\nExample = select, policy-path=https://subscription.fixture/path?token=new-value\n[Rule]\nRULE-SET,https://rules.fixture/public.list,Example\n"
        );
        let mut extra = bindings;
        extra.insert(
            "SUBSCRIPTION_2".to_string(),
            "https://fixture.test/unused".to_string(),
        );
        assert!(render(&configured, &extra).is_err());
    }

    #[test]
    fn subscription_validation_rejects_configuration_injection_and_userinfo() {
        for value in [
            "http://fixture.test/sub",
            "https://fixture.test/sub\n[Rule]",
            "https://fixture.test/sub,REJECT",
            "https://fixture.test/sub#fragment",
            "https://fixture.test/sub\"",
            "https://fixture.test/sub'",
            "https://user:password@fixture.test/sub",
            "https://fixture.test\\sub",
            "https://fixture.test:99999/sub",
            "https://",
        ] {
            assert!(validate_subscription_url(value).is_err());
        }
        for value in [
            "https://fixture.test",
            "https://fixture.test/sub?token=value&format=surge",
            "https://[::1]:8443/sub",
        ] {
            assert!(validate_subscription_url(value).is_ok());
        }
    }

    #[test]
    fn malformed_or_out_of_range_slots_never_produce_an_export() {
        for value in [
            "{{SUBSCRIPTION_0}}",
            "{{SUBSCRIPTION_65}}",
            "{{SUBSCRIPTION_1}",
            "{{SUBSCRIPTION_01}}",
        ] {
            assert!(render(&template(Client::Surge, value), &BTreeMap::new()).is_err());
        }
    }

    #[test]
    fn public_templates_preserve_ipv6_dns_urls() {
        let original = template(
            Client::Surge,
            "[General]\nencrypted-dns-server = https://[2606:4700:4700::1111]/dns-query\n",
        );
        assert_eq!(sanitize(&original).unwrap().content, original.content);
    }

    #[test]
    fn a_policy_group_name_is_not_treated_as_a_credential_directive() {
        let original = template(
            Client::Surge,
            "[Proxy Group]\nToken = select, policy-path=https://subscription.fixture/list\n",
        );
        assert_eq!(
            sanitize(&original).unwrap().content,
            "[Proxy Group]\nToken = select, policy-path={{SUBSCRIPTION_1}}\n"
        );
    }

    #[test]
    fn public_template_preparation_replaces_unconfigured_subscription_values() {
        for value in [
            "",
            "YOUR_SUBSCRIPTION_URL",
            "填写订阅链接",
            "http://old.fixture/sub",
        ] {
            let original = template(
                Client::Surge,
                &format!(
                    "[Proxy Group]\nExample = select, policy-path={value}, update-interval=3600\n"
                ),
            );
            let prepared = sanitize(&original).unwrap();
            assert_eq!(
                prepared.content,
                "[Proxy Group]\nExample = select, policy-path={{SUBSCRIPTION_1}}, update-interval=3600\n"
            );
            assert!(render(&prepared, &BTreeMap::new()).is_err());
        }
    }

    #[test]
    fn large_slot_expansion_is_rejected_before_producing_a_large_export() {
        let original = template(Client::Surge, &"{{SUBSCRIPTION_1}}".repeat(200));
        let binding = BTreeMap::from([(
            "SUBSCRIPTION_1".to_string(),
            format!("https://subscription.fixture/{}", "x".repeat(8000)),
        )]);
        assert!(matches!(
            render(&original, &binding),
            Err(VaultError::TooLarge)
        ));
    }

    #[test]
    fn configuration_import_preserves_utf8_bom_and_crlf() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "script-hub-template-{}-{unique}",
            std::process::id()
        ));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("模板.conf");
        let contents = "\u{feff}[General]\r\ndns-server = system\r\n";
        std::fs::write(&path, contents).unwrap();
        let imported = import_template(&path, Client::Shadowrocket).unwrap();
        assert_eq!(imported.name, "模板.conf");
        assert_eq!(imported.content.as_bytes(), contents.as_bytes());
        std::fs::remove_dir_all(directory).unwrap();
    }
}
#[test]
fn public_templates_reject_embedded_certificate_and_passphrase_aliases() {
    for key in [
        "passphrase",
        "ca-passphrase",
        "ca-p12",
        "http-api-key",
        "external-controller",
    ] {
        let input = Template {
            name: "synthetic fixture".to_owned(),
            client: Client::Surge,
            content: format!(
                "[Script]\nfixture = http-request, script-path=https://example.test/a.js, argument={{\"{key}\":\"synthetic-private-value\"}}\n"
            ),
        };
        assert!(
            matches!(sanitize(&input), Err(VaultError::Format)),
            "embedded {key} was not rejected"
        );
    }
}
#[test]
fn shadowrocket_rejects_missing_native_policy_group() {
    let profile = "[Proxy Group]\nRegional = select,DIRECT\n[Rule]\n";
    assert!(
        validate_shadowrocket_policies(profile, "DOMAIN,example.test,Regional\nFINAL,DIRECT\n")
            .is_ok()
    );
    assert!(
        validate_shadowrocket_policies(profile, "DOMAIN,example.test,Missing\nFINAL,DIRECT\n")
            .is_err()
    );
}
