//! A bounded YAML template subset, with subscriptions bound only at HTTP proxy-provider URLs.
//! Comments are deliberately discarded rather than copied into a public template.

use super::{
    Client, MAX_SUBSCRIPTION_BYTES, MAX_TEMPLATE_BYTES, MAX_TEMPLATES, Template, VaultError,
};
use crate::pipeline::firewall_sync::PUBLIC_DOH_BOOTSTRAPS;
use serde::de::{self, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::fmt;
use url::Url;
use zeroize::{Zeroize, Zeroizing};

const DNS_RESOLVERS: &[&str] = &[
    "default-nameserver",
    "proxy-server-nameserver",
    "nameserver",
    "fallback",
    "direct-nameserver",
];
pub(super) const ALI_V4: [&str; 2] = [
    "https://223.5.5.5/dns-query#DIRECT",
    "https://223.6.6.6/dns-query#DIRECT",
];
// Only for validating explicit legacy imports. Never emit these mixed sets.
const LEGACY_V4: [&str; 4] = [
    ALI_V4[0],
    ALI_V4[1],
    "https://1.1.1.1/dns-query#DIRECT",
    "https://94.140.14.14/dns-query#DIRECT&name-cert-verify=dns.adguard-dns.com",
];
// Bind literal IPv6 bootstrap connections to the published TLS identity.
pub(super) const ALI_V6: [&str; 2] = [
    "https://[2400:3200::1]/dns-query#DIRECT&name-cert-verify=dns.alidns.com",
    "https://[2400:3200:baba::1]/dns-query#DIRECT&name-cert-verify=dns.alidns.com",
];
const LEGACY_V6: [&str; 4] = [
    ALI_V6[0],
    ALI_V6[1],
    "https://[2606:4700:4700::1111]/dns-query#DIRECT&name-cert-verify=cloudflare-dns.com",
    "https://[2a10:50c0::ad1:ff]/dns-query#DIRECT&name-cert-verify=dns.adguard-dns.com",
];

#[derive(Clone, Copy)]
enum UrlMode {
    Import,
    Slots,
}

// Keep an owned parsed copy out of preferences/logs, and erase its string buffers on drop.
struct PrivateYaml(Value);

fn erase(value: &mut Value) {
    match value {
        Value::String(value) => value.zeroize(),
        Value::Array(values) => values.iter_mut().for_each(erase),
        Value::Object(values) => {
            for (mut key, mut value) in std::mem::take(values) {
                key.zeroize();
                erase(&mut value);
            }
        }
        _ => {}
    }
}

impl Drop for PrivateYaml {
    fn drop(&mut self) {
        erase(&mut self.0);
    }
}

// As in relay/model/mihomo.rs: reject duplicate mappings before converting them to JSON.
struct UniqueValue(Value);

impl<'de> Deserialize<'de> for UniqueValue {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct UniqueVisitor;
        impl<'de> Visitor<'de> for UniqueVisitor {
            type Value = UniqueValue;
            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("an unambiguous YAML value")
            }
            fn visit_bool<E: de::Error>(self, value: bool) -> Result<Self::Value, E> {
                Ok(UniqueValue(value.into()))
            }
            fn visit_i64<E: de::Error>(self, value: i64) -> Result<Self::Value, E> {
                Ok(UniqueValue(value.into()))
            }
            fn visit_u64<E: de::Error>(self, value: u64) -> Result<Self::Value, E> {
                Ok(UniqueValue(value.into()))
            }
            fn visit_f64<E: de::Error>(self, value: f64) -> Result<Self::Value, E> {
                serde_json::Number::from_f64(value)
                    .map(|number| UniqueValue(Value::Number(number)))
                    .ok_or_else(|| E::custom("non-finite YAML number"))
            }
            fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
                Ok(UniqueValue(value.into()))
            }
            fn visit_string<E: de::Error>(self, value: String) -> Result<Self::Value, E> {
                Ok(UniqueValue(value.into()))
            }
            fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(UniqueValue(Value::Null))
            }
            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(UniqueValue(Value::Null))
            }
            fn visit_seq<A: SeqAccess<'de>>(
                self,
                mut sequence: A,
            ) -> Result<Self::Value, A::Error> {
                let mut values = Vec::new();
                while let Some(UniqueValue(value)) = sequence.next_element()? {
                    values.push(value);
                }
                Ok(UniqueValue(Value::Array(values)))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut mapping: A) -> Result<Self::Value, A::Error> {
                let mut values = Map::new();
                while let Some((key, UniqueValue(value))) =
                    mapping.next_entry::<String, UniqueValue>()?
                {
                    if values.insert(key, value).is_some() {
                        return Err(de::Error::custom("duplicate YAML mapping key"));
                    }
                }
                Ok(UniqueValue(Value::Object(values)))
            }
        }
        deserializer.deserialize_any(UniqueVisitor)
    }
}

fn parse(content: &str) -> Result<PrivateYaml, VaultError> {
    if content.len() > MAX_TEMPLATE_BYTES {
        return Err(VaultError::TooLarge);
    }
    if content.is_empty() || content.contains('\0') {
        return Err(VaultError::Format);
    }
    let options = serde_saphyr::options! {
        budget: serde_saphyr::budget! {
            max_documents: 1,
            max_depth: 32,
            flow_nesting_limit: 32,
            max_nodes: 100_000,
            max_events: 200_000,
            max_aliases: 0,
            max_anchors: 0,
            max_recorded_anchor_events: 0,
            max_recorded_anchor_bytes: 0,
            max_total_scalar_bytes: MAX_TEMPLATE_BYTES,
        },
        duplicate_keys: serde_saphyr::DuplicateKeyPolicy::Error,
        merge_keys: serde_saphyr::MergeKeyPolicy::Error,
        reject_unsupported_tags: true,
        strict_booleans: true,
        no_schema: true,
        with_snippet: false,
    };
    let UniqueValue(value) =
        serde_saphyr::from_str_with_options(content, options).map_err(|_| VaultError::Format)?;
    Ok(PrivateYaml(value))
}

fn object(value: &Value) -> Result<&Map<String, Value>, VaultError> {
    value.as_object().ok_or(VaultError::Format)
}

fn fields(map: &Map<String, Value>, allowed: &[&str]) -> Result<(), VaultError> {
    if map.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(VaultError::Format);
    }
    Ok(())
}

fn text(value: &Value) -> Result<&str, VaultError> {
    let text = value.as_str().ok_or(VaultError::Format)?;
    if text.is_empty() || text.chars().any(char::is_control) {
        return Err(VaultError::Format);
    }
    Ok(text)
}

fn public_text(value: &Value) -> Result<&str, VaultError> {
    public_str(text(value)?)
}

fn public_str(value: &str) -> Result<&str, VaultError> {
    if value.is_empty() || value.chars().any(char::is_control) {
        return Err(VaultError::Format);
    }
    let lower = value.to_ascii_lowercase();
    if value.contains(super::SLOT_PREFIX)
        || super::contains_credentials(value)
        // Public YAML scalars can contain quotes and commas inside a URL. Inspect the
        // complete parsed scalar as well as the legacy INI-oriented text scanner.
        || Url::parse(value).is_ok_and(|parsed| url_has_credentials(&parsed))
        || [
            "ss://",
            "ssr://",
            "vmess://",
            "vless://",
            "trojan://",
            "hysteria://",
            "hysteria2://",
            "tuic://",
        ]
        .iter()
        .any(|scheme| lower.contains(scheme))
    {
        return Err(VaultError::Format);
    }
    Ok(value)
}

fn url_has_credentials(parsed: &Url) -> bool {
    !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query_pairs().any(|(name, _)| {
            super::credential_key(&name)
                || ["key", "auth", "access_token"]
                    .iter()
                    .any(|candidate| name.eq_ignore_ascii_case(candidate))
        })
}

fn strings(value: &Value) -> Result<(), VaultError> {
    for value in value.as_array().ok_or(VaultError::Format)? {
        public_text(value)?;
    }
    Ok(())
}

fn flag(value: &Value) -> Result<(), VaultError> {
    value.as_bool().map(|_| ()).ok_or(VaultError::Format)
}

fn integer(value: &Value) -> Result<(), VaultError> {
    value.as_u64().map(|_| ()).ok_or(VaultError::Format)
}

fn public_url(value: &Value) -> Result<(), VaultError> {
    let value = public_text(value)?;
    let parsed = Url::parse(value).map_err(|_| VaultError::Format)?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host_str().is_none()
        || url_has_credentials(&parsed)
        || parsed.fragment().is_some()
    {
        return Err(VaultError::Format);
    }
    Ok(())
}

fn cache_path(value: &Value) -> Result<(), VaultError> {
    let value = public_text(value)?;
    if value.starts_with('/')
        || value.contains(['\\', ':'])
        || value.split('/').any(|part| part == "..")
    {
        return Err(VaultError::Format);
    }
    Ok(())
}

fn slot(value: &str) -> Option<String> {
    let digits = value.strip_prefix(super::SLOT_PREFIX)?.strip_suffix("}}")?;
    if digits.is_empty() || digits.starts_with('0') || !digits.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let number: usize = digits.parse().ok()?;
    (1..=MAX_TEMPLATES)
        .contains(&number)
        .then(|| format!("SUBSCRIPTION_{number}"))
}

fn subscription_url(input: &str, https_only: bool) -> Result<(), VaultError> {
    // YAML serialization handles quotes and delimiters; line breaks and userinfo stay forbidden.
    if input.is_empty()
        || input.len() > MAX_SUBSCRIPTION_BYTES
        || input
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '\\' | '{' | '}'))
    {
        return Err(VaultError::Format);
    }
    let parsed = Url::parse(input).map_err(|_| VaultError::Format)?;
    if !(parsed.scheme() == "https" || !https_only && parsed.scheme() == "http")
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.fragment().is_some()
    {
        return Err(VaultError::Format);
    }
    Ok(())
}

fn health_check(value: &Value) -> Result<(), VaultError> {
    let map = object(value)?;
    fields(
        map,
        &[
            "enable",
            "url",
            "interval",
            "timeout",
            "lazy",
            "expected-status",
        ],
    )?;
    for (key, value) in map {
        match key.as_str() {
            "enable" | "lazy" => flag(value)?,
            "interval" | "timeout" => integer(value)?,
            "url" => public_url(value)?,
            _ => {
                public_text(value)?;
            }
        }
    }
    Ok(())
}

fn validate(value: &Value, mode: UrlMode) -> Result<(), VaultError> {
    let root = object(value)?;
    fields(
        root,
        &[
            "mode",
            "log-level",
            "ipv6",
            "allow-lan",
            "unified-delay",
            "tcp-concurrent",
            "geodata-mode",
            "geodata-loader",
            "geo-auto-update",
            "geo-update-interval",
            "geox-url",
            "dns",
            "hosts",
            "tun",
            "proxies",
            "proxy-providers",
            "proxy-groups",
            "rule-providers",
            "rules",
            "sub-rules",
        ],
    )?;
    for (key, value) in root {
        match key.as_str() {
            "ipv6" | "allow-lan" | "unified-delay" | "tcp-concurrent" | "geodata-mode"
            | "geo-auto-update" => flag(value)?,
            "geodata-loader" => {
                if !matches!(value.as_str(), Some("memconservative" | "standard")) {
                    return Err(VaultError::Format);
                }
            }
            "geo-update-interval" => {
                // Mihomo multiplies hours by time.Hour in a signed 64-bit
                // time.Duration. Reject zero and overflow before export.
                value
                    .as_u64()
                    .filter(|hours| (1..=2_562_047).contains(hours))
                    .ok_or(VaultError::Format)?;
            }
            "mode" | "log-level" => {
                public_text(value)?;
            }
            "proxies" if value.as_array().is_some_and(Vec::is_empty) => {}
            "proxies" => return Err(VaultError::Format),
            "hosts" => {
                // Only publish the documented public resolver addresses. Hosts
                // from the user's network belong to the client, not the template.
                for (host, addresses) in object(value)? {
                    let (_, known) = PUBLIC_DOH_BOOTSTRAPS
                        .iter()
                        .find(|&&(name, _)| name == host)
                        .ok_or(VaultError::Format)?;
                    let known = known.split(", ").collect::<Vec<_>>();
                    let addresses = addresses.as_array().ok_or(VaultError::Format)?;
                    if addresses.is_empty()
                        || addresses.len() > known.len()
                        || !addresses
                            .iter()
                            .all(|addr| addr.as_str().is_some_and(|addr| known.contains(&addr)))
                    {
                        return Err(VaultError::Format);
                    }
                }
            }
            "geox-url" => {
                let map = object(value)?;
                fields(map, &["mmdb", "asn", "geoip", "geosite"])?;
                for value in map.values() {
                    public_url(value)?;
                }
            }
            "tun" => {
                let map = object(value)?;
                fields(
                    map,
                    &[
                        "enable",
                        "stack",
                        "auto-route",
                        "auto-detect-interface",
                        "strict-route",
                        "dns-hijack",
                        "mtu",
                    ],
                )?;
                for (key, value) in map {
                    match key.as_str() {
                        "stack" => {
                            if !matches!(value.as_str(), Some("system" | "gvisor" | "mixed")) {
                                return Err(VaultError::Format);
                            }
                        }
                        "dns-hijack" => {
                            strings(value)?;
                        }
                        "mtu" => integer(value)?,
                        _ => flag(value)?,
                    }
                }
            }
            "dns" => {
                let map = object(value)?;
                fields(
                    map,
                    &[
                        "enable",
                        "ipv6",
                        "enhanced-mode",
                        "use-hosts",
                        "use-system-hosts",
                        "respect-rules",
                        "default-nameserver",
                        "proxy-server-nameserver",
                        "nameserver",
                        "fallback",
                        "direct-nameserver",
                        "direct-nameserver-follow-policy",
                        "nameserver-policy",
                        "fake-ip-filter",
                        "fake-ip-range",
                        "fake-ip-range6",
                    ],
                )?;
                for (key, value) in map {
                    match key.as_str() {
                        "enable"
                        | "ipv6"
                        | "use-hosts"
                        | "use-system-hosts"
                        | "respect-rules"
                        | "direct-nameserver-follow-policy" => flag(value)?,
                        "enhanced-mode" | "fake-ip-range" => {
                            public_text(value)?;
                        }
                        "fake-ip-range6" => {
                            public_text(value)?
                                .parse::<ipnet::Ipv6Net>()
                                .map_err(|_| VaultError::Format)?;
                        }
                        "nameserver-policy" => {
                            for (selector, upstreams) in object(value)? {
                                public_str(selector)?;
                                if upstreams.is_array() {
                                    strings(upstreams)?;
                                } else {
                                    public_text(upstreams)?;
                                }
                            }
                        }
                        _ => strings(value)?,
                    }
                }
            }
            _ => {}
        }
    }
    let providers = object(root.get("proxy-providers").ok_or(VaultError::Format)?)?;
    if providers.len() > MAX_TEMPLATES {
        return Err(VaultError::TooLarge);
    }
    for (name, value) in providers {
        public_str(name)?;
        let map = object(value)?;
        fields(
            map,
            &[
                "type",
                "url",
                "path",
                "interval",
                "proxy",
                "size-limit",
                "health-check",
                "filter",
                "exclude-filter",
                "exclude-type",
            ],
        )?;
        if map.get("type").and_then(Value::as_str) != Some("http") {
            return Err(VaultError::Format);
        }
        let url = text(map.get("url").ok_or(VaultError::Format)?)?;
        if slot(url).is_none() {
            if matches!(mode, UrlMode::Slots) {
                return Err(VaultError::Format);
            }
            subscription_url(url, false)?;
        }
        for (key, value) in map {
            match key.as_str() {
                "type" | "url" => {}
                "path" => cache_path(value)?,
                "interval" | "size-limit" => integer(value)?,
                "health-check" => health_check(value)?,
                _ => {
                    public_text(value)?;
                }
            }
        }
    }
    let groups = root
        .get("proxy-groups")
        .and_then(Value::as_array)
        .ok_or(VaultError::Format)?;
    if groups.is_empty() {
        return Err(VaultError::Format);
    }
    let mut names = Vec::new();
    for value in groups {
        let map = object(value)?;
        fields(
            map,
            &[
                "name",
                "type",
                "use",
                "proxies",
                "hidden",
                "icon",
                "url",
                "interval",
                "timeout",
                "tolerance",
                "lazy",
                "strategy",
                "filter",
                "exclude-filter",
                "exclude-type",
                "disable-udp",
                "expected-status",
                "max-failed-times",
                "empty-fallback",
                "default-selected",
                "include-all",
                "include-all-providers",
                "include-all-proxies",
            ],
        )?;
        let name = public_text(map.get("name").ok_or(VaultError::Format)?)?;
        if names.contains(&name) {
            return Err(VaultError::Format);
        }
        names.push(name);
        if !matches!(
            map.get("type").and_then(Value::as_str),
            Some("select" | "url-test" | "fallback" | "load-balance")
        ) {
            return Err(VaultError::Format);
        }
        for (key, value) in map {
            match key.as_str() {
                "use" | "proxies" => strings(value)?,
                "hidden"
                | "lazy"
                | "disable-udp"
                | "include-all"
                | "include-all-providers"
                | "include-all-proxies" => flag(value)?,
                "interval" | "timeout" | "tolerance" | "max-failed-times" => integer(value)?,
                "url" | "icon" => public_url(value)?,
                _ => {
                    public_text(value)?;
                }
            }
        }
    }
    let rules = root.get("rules").ok_or(VaultError::Format)?;
    strings(rules)?;
    if rules.as_array().is_none_or(Vec::is_empty) {
        return Err(VaultError::Format);
    }
    if let Some(value) = root.get("sub-rules") {
        for (name, rules) in object(value)? {
            public_str(name)?;
            strings(rules)?;
        }
    }
    if let Some(value) = root.get("rule-providers") {
        for (name, value) in object(value)? {
            public_str(name)?;
            let map = object(value)?;
            fields(
                map,
                &[
                    "type",
                    "behavior",
                    "format",
                    "url",
                    "path",
                    "interval",
                    "proxy",
                    "size-limit",
                    "payload",
                ],
            )?;
            match map.get("type").and_then(Value::as_str) {
                Some("http") if !map.contains_key("payload") => {
                    public_url(map.get("url").ok_or(VaultError::Format)?)?
                }
                Some("inline") if !map.contains_key("url") && !map.contains_key("path") => {
                    strings(map.get("payload").ok_or(VaultError::Format)?)?
                }
                _ => return Err(VaultError::Format),
            }
            for (key, value) in map {
                match key.as_str() {
                    "url" | "payload" => {}
                    "path" => cache_path(value)?,
                    "interval" | "size-limit" => integer(value)?,
                    _ => {
                        public_text(value)?;
                    }
                }
            }
        }
    }
    Ok(())
}

fn encrypted_resolver(value: &Value, bootstrap: bool) -> Result<(), VaultError> {
    let address = public_text(value)?;
    let url = Url::parse(address).map_err(|_| VaultError::Format)?;
    if url.scheme() != "https"
        || url.host().is_none()
        || (bootstrap && !matches!(url.host(), Some(url::Host::Ipv4(_) | url::Host::Ipv6(_))))
        || !(matches!(url.fragment(), None | Some("DIRECT"))
            || bootstrap && (LEGACY_V4.contains(&address) || LEGACY_V6.contains(&address)))
    {
        return Err(VaultError::Format);
    }
    Ok(())
}

fn guard_windows_dns(root: &mut Value) -> Result<(), VaultError> {
    let root = root.as_object_mut().ok_or(VaultError::Format)?;
    let dns = root
        .get_mut("dns")
        .and_then(Value::as_object_mut)
        .ok_or(VaultError::Format)?;
    for key in DNS_RESOLVERS {
        let required = matches!(*key, "nameserver" | "default-nameserver")
            || (*key == "proxy-server-nameserver"
                && dns.get("respect-rules") == Some(&Value::Bool(true)));
        let resolvers = dns
            .get(*key)
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice);
        if required && resolvers.is_empty() {
            return Err(VaultError::Format);
        }
        for resolver in resolvers {
            encrypted_resolver(resolver, *key == "default-nameserver")?;
        }
    }
    // Concord appends module policies. Inserting geosite:cn here would
    // shadow later exact names. Preserve explicit selectors and their order.
    if let Some(value) = dns.get("nameserver-policy") {
        let policies = value.as_object().ok_or(VaultError::Format)?;
        for upstreams in policies.values() {
            if let Some(upstreams) = upstreams.as_array() {
                if upstreams.is_empty() {
                    return Err(VaultError::Format);
                }
                for upstream in upstreams {
                    encrypted_resolver(upstream, false)?;
                }
            } else {
                encrypted_resolver(upstreams, false)?;
            }
        }
    }
    dns.insert("enable".into(), true.into());

    let tun = root
        .entry("tun")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .ok_or(VaultError::Format)?;
    let hijack = tun
        .entry("dns-hijack")
        .or_insert_with(|| Value::Array(Vec::new()))
        .as_array_mut()
        .ok_or(VaultError::Format)?;
    if !hijack
        .iter()
        .any(|value| matches!(value.as_str(), Some("any:53" | "udp://any:53")))
    {
        hijack.push("any:53".into());
    }
    if !hijack
        .iter()
        .any(|value| value.as_str() == Some("tcp://any:53"))
    {
        hijack.push("tcp://any:53".into());
    }
    for flag in ["enable", "auto-route", "strict-route"] {
        tun.insert(flag.into(), true.into());
    }
    // Native encrypted DNS bypasses the port 53 hijack. Match only the reviewed
    // direct services, after explicit policy decisions and before the catch-all.
    let rules = root
        .get_mut("rules")
        .and_then(Value::as_array_mut)
        .ok_or(VaultError::Format)?;
    let mut at = rules
        .iter()
        .position(|v| {
            v.as_str().is_some_and(|s| {
                let kind = s.split(',').next().unwrap_or_default().trim();
                kind.eq_ignore_ascii_case("MATCH") || kind.eq_ignore_ascii_case("FINAL")
            })
        })
        .unwrap_or(rules.len());
    let mut insert = |port, matcher: String| {
        let rule = Value::String(format!("AND,((DST-PORT,{port}),({matcher})),DIRECT"));
        if !rules[..at].contains(&rule) {
            rules.insert(at, rule);
            at += 1;
        }
    };
    // https://cloud.tencent.com/document/product/302/110786
    // Keep doh.pub and dot.pub dynamically resolved.
    for address in crate::pipeline::firewall_sync::ALIDNS_DOH_BOOTSTRAP
        .split(", ")
        .chain(["119.29.29.29", "2402:4e00::", "2402:4e00:1::"])
        .chain(["101.226.4.6", "218.30.118.6"])
    {
        let (kind, bits) = if address.contains(':') {
            ("IP-CIDR6", 128)
        } else {
            ("IP-CIDR", 32)
        };
        for port in [853, 443] {
            insert(port, format!("{kind},{address}/{bits},no-resolve"));
        }
    }
    for (host, port) in [
        ("dns.alidns.com", 443),
        ("dns.alidns.com", 853),
        ("doh.pub", 443),
        ("dot.pub", 853),
        ("doh.360.cn", 443),
        ("dot.360.cn", 853),
    ] {
        insert(port, format!("DOMAIN,{host}"));
    }
    Ok(())
}

pub(super) const OVERRIDE_HINT: &str = "# FlClash RS: attach as a URL override for new manual groups: https://raw.githubusercontent.com/nowaytouse/script_hub/master/rulesets/FlClash/ManualRouting.js";

fn serialize(value: &Value, source: &str) -> Result<Zeroizing<String>, VaultError> {
    let mut output =
        Zeroizing::new(serde_saphyr::to_string(value).map_err(|_| VaultError::Format)?);
    // Preserve just the public override hint. Arbitrary comments may contain secrets.
    if source.lines().any(|line| line == OVERRIDE_HINT) {
        output.insert_str(0, &format!("{OVERRIDE_HINT}\n"));
    }
    if output.len() > MAX_TEMPLATE_BYTES {
        return Err(VaultError::TooLarge);
    }
    Ok(output)
}

pub(super) fn is_config(content: &str) -> bool {
    parse(content).is_ok_and(|value| validate(&value.0, UrlMode::Import).is_ok())
}

fn contains_subscription(value: &Value, urls: &[&str]) -> bool {
    let matches = |text: &str| urls.iter().any(|url| text.contains(*url));
    match value {
        Value::String(text) => matches(text),
        Value::Array(values) => values
            .iter()
            .any(|value| contains_subscription(value, urls)),
        Value::Object(values) => values
            .iter()
            .any(|(key, value)| matches(key) || contains_subscription(value, urls)),
        _ => false,
    }
}

pub(super) fn sanitize(template: &Template) -> Result<Template, VaultError> {
    let mut value = parse(&template.content)?;
    validate(&value.0, UrlMode::Import)?;
    let providers = value
        .0
        .get_mut("proxy-providers")
        .and_then(Value::as_object_mut)
        .ok_or(VaultError::Format)?;
    let mut replaced = Vec::new();
    for (index, provider) in providers.values_mut().enumerate() {
        let Value::String(url) = provider.get_mut("url").ok_or(VaultError::Format)? else {
            return Err(VaultError::Format);
        };
        let original = Zeroizing::new(std::mem::replace(
            url,
            format!("{{{{SUBSCRIPTION_{}}}}}", index + 1),
        ));
        if slot(&original).is_none() {
            replaced.push(original);
        }
    }
    // An otherwise public-looking field can repeat a path-authenticated subscription.
    let originals = replaced.iter().map(|url| url.as_str()).collect::<Vec<_>>();
    if !originals.is_empty()
        && (originals.iter().any(|url| template.name.contains(*url))
            || contains_subscription(&value.0, &originals))
    {
        return Err(VaultError::Format);
    }
    let mut content = serialize(&value.0, &template.content)?;
    Ok(Template {
        name: template.name.clone(),
        client: Client::FlClash,
        content: std::mem::take(&mut *content),
    })
}

pub(super) fn group_names(template: &Template) -> Result<BTreeMap<String, String>, VaultError> {
    let doc = parse(&template.content)?;
    validate(&doc.0, UrlMode::Slots)?;
    let mut names = BTreeMap::new();
    let providers = object(&doc.0["proxy-providers"])?;
    let groups = doc.0["proxy-groups"].as_array().ok_or(VaultError::Format)?;
    for group in groups {
        let Some([provider]) = group["use"].as_array().map(Vec::as_slice) else {
            continue;
        };
        let Some(value) = providers.get(text(provider)?) else {
            continue;
        };
        let key = slot(text(&value["url"])?).ok_or(VaultError::Format)?;
        names
            .entry(key)
            .or_insert(text(&group["name"])?.to_string());
    }
    Ok(names)
}

pub(super) fn extend_group(
    template: &Template,
    source: &str,
    base: &str,
    name: &str,
    new_slot: &str,
) -> Result<String, VaultError> {
    let mut doc = parse(&template.content)?;
    validate(&doc.0, UrlMode::Slots)?;
    let key = new_slot.trim_matches(['{', '}']).to_ascii_lowercase();
    let groups = doc.0["proxy-groups"]
        .as_array_mut()
        .ok_or(VaultError::Format)?;
    if groups.iter().any(|g| {
        g["name"]
            .as_str()
            .is_some_and(|n| n.eq_ignore_ascii_case(name))
    }) {
        return Err(VaultError::Format);
    }
    let mut added = groups
        .iter()
        .find(|g| g["name"] == base)
        .ok_or(VaultError::Format)?
        .clone();
    let old = text(&added["use"][0])?.to_owned();
    let mut linked = false;
    for group in groups.iter_mut() {
        if group["name"] == base {
            continue;
        }
        if let Some(uses) = group.get_mut("use").and_then(Value::as_array_mut)
            && uses.iter().any(|p| p == &old)
        {
            uses.push(Value::String(key.clone()));
            linked = true;
        }
    }
    if !linked {
        return Err(VaultError::Format);
    }
    added["name"] = name.into();
    added["hidden"] = true.into();
    added["use"] = serde_json::json!([key]);
    groups.push(added);
    let providers = doc.0["proxy-providers"]
        .as_object_mut()
        .ok_or(VaultError::Format)?;
    if providers.contains_key(&key) {
        return Err(VaultError::Format);
    }
    let mut provider = object(providers.get(&old).ok_or(VaultError::Format)?)?.clone();
    if slot(text(&provider["url"])?).as_deref() != Some(source) {
        return Err(VaultError::Format);
    }
    provider.remove("path");
    provider.insert("url".into(), new_slot.into());
    providers.insert(key, Value::Object(provider));
    validate(&doc.0, UrlMode::Slots)?;
    Ok(std::mem::take(&mut *serialize(&doc.0, &template.content)?))
}

pub(super) fn subscription_slots(template: &Template) -> Result<Vec<String>, VaultError> {
    let value = parse(&template.content)?;
    validate(&value.0, UrlMode::Slots)?;
    slots(&value.0)
}

fn slots(value: &Value) -> Result<Vec<String>, VaultError> {
    let mut names = Vec::new();
    for provider in object(value.get("proxy-providers").ok_or(VaultError::Format)?)?.values() {
        let name = slot(
            provider
                .get("url")
                .and_then(Value::as_str)
                .ok_or(VaultError::Format)?,
        )
        .ok_or(VaultError::Format)?;
        if !names.contains(&name) {
            names.push(name);
        }
    }
    Ok(names)
}

pub(super) fn render(
    template: &Template,
    subscriptions: &BTreeMap<String, String>,
    windows_dns_guard: bool,
) -> Result<Zeroizing<String>, VaultError> {
    let mut value = parse(&template.content)?;
    validate(&value.0, UrlMode::Slots)?;
    if windows_dns_guard {
        guard_windows_dns(&mut value.0)?;
    }
    let names = slots(&value.0)?;
    if subscriptions.len() != names.len()
        || names.iter().any(|name| !subscriptions.contains_key(name))
    {
        return Err(VaultError::Format);
    }
    for url in subscriptions.values() {
        subscription_url(url, true)?;
    }
    let urls = subscriptions
        .values()
        .map(String::as_str)
        .collect::<Vec<_>>();
    if !urls.is_empty() && contains_subscription(&value.0, &urls) {
        return Err(VaultError::Format);
    }
    for provider in value
        .0
        .get_mut("proxy-providers")
        .and_then(Value::as_object_mut)
        .ok_or(VaultError::Format)?
        .values_mut()
    {
        let map = provider.as_object_mut().ok_or(VaultError::Format)?;
        let name = slot(
            map.get("url")
                .and_then(Value::as_str)
                .ok_or(VaultError::Format)?,
        )
        .ok_or(VaultError::Format)?;
        map.insert(
            "url".to_owned(),
            subscriptions
                .get(&name)
                .ok_or(VaultError::Format)?
                .clone()
                .into(),
        );
    }
    serialize(&value.0, &template.content)
}

#[cfg(test)]
mod tests;
