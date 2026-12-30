//! Build one private Surge result. Shared templates, public previews,
//! subscriptions and companion profiles never receive a listener.
use super::{MAX_TEMPLATE_BYTES, VaultError, inline_comment};
use zeroize::Zeroizing;

pub(crate) const DEFAULT_TLS: bool = true;
pub(super) const FIELDS: [&str; 4] = [
    "http-api",
    "http-api-tls",
    "http-api-web-dashboard",
    "http-api-mcp",
];

pub(super) fn options(tls: bool, mcp: bool) -> [(&'static str, bool); 3] {
    [(FIELDS[1], tls), (FIELDS[2], false), (FIELDS[3], mcp)]
}

pub(crate) fn generate() -> Result<Zeroizing<String>, VaultError> {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};

    // 48 bytes give exactly 64 URL-safe characters, with no padding.
    let mut random = Zeroizing::new([0_u8; 48]);
    getrandom::fill(&mut *random).map_err(|_| VaultError::Randomness)?;
    Ok(Zeroizing::new(URL_SAFE_NO_PAD.encode(random.as_slice())))
}

// This is Hub's input limit, not a documented maximum in Surge. Keep the
// listener a single unambiguous value in the profile and an ASCII header.
pub(crate) fn valid(key: &str) -> bool {
    (1..=64).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!$%&*+-.^_~?=".contains(&b))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    Clean,
    Existing { tls: bool },
    Unsupported,
}

pub(crate) fn contains_api(text: &str) -> bool {
    text.lines().any(api_directive)
}

// A host or subscription path containing "http-api" is not a listener.
// Treat commented or conditional assignments conservatively: the value
// may still be private, and a condition can contain its own equals signs.
fn api_directive(raw: &str) -> bool {
    let line = raw.trim_start_matches('\u{feff}').trim_start();
    let Some((key, _)) = line.split_once('=') else {
        return false;
    };
    let prefix = if line.starts_with(['#', ';', '/']) {
        line
    } else {
        key
    };
    prefix
        .as_bytes()
        .windows(8)
        .any(|w| w.eq_ignore_ascii_case(b"http-api"))
}

fn field(line: &str) -> Option<usize> {
    let key = line.split_once('=')?.0.trim();
    FIELDS.iter().position(|k| k.eq_ignore_ascii_case(key))
}

pub(crate) fn inspect(text: &str) -> Source {
    let mut general = false;
    let mut found = false;
    let mut seen = [false; FIELDS.len()];
    let mut tls = false;
    for raw in text.trim_start_matches('\u{feff}').lines() {
        let line = raw.trim();
        if line.starts_with('[') {
            general = line.eq_ignore_ascii_case("[General]");
            if general && std::mem::replace(&mut found, true) {
                return Source::Unsupported;
            }
        } else if line
            .get(..16)
            .is_some_and(|s| s.eq_ignore_ascii_case("#!managed-config"))
            || (general
                && line
                    .get(..9)
                    .is_some_and(|s| s.eq_ignore_ascii_case("#!include")))
            || (general
                && line.split_once('=').is_some_and(|(k, _)| {
                    k.trim().eq_ignore_ascii_case("external-controller-access")
                }))
        {
            return Source::Unsupported;
        } else if api_directive(line) {
            let Some(index) = field(line) else {
                return Source::Unsupported;
            };
            if !general || std::mem::replace(&mut seen[index], true) || line.contains("#!") {
                return Source::Unsupported;
            }
            if index == 1 {
                let Some((_, value)) = inline_comment(line).0.split_once('=') else {
                    return Source::Unsupported;
                };
                if value.trim().eq_ignore_ascii_case("true") {
                    tls = true;
                } else if !value.trim().eq_ignore_ascii_case("false") {
                    return Source::Unsupported;
                }
            }
        }
    }
    if !found {
        Source::Unsupported
    } else if seen.contains(&true) {
        Source::Existing { tls }
    } else {
        Source::Clean
    }
}

/// Only called for an explicit private export or to prepare a key-free draft.
/// Reject ambiguous layouts before changing anything. Never copy old secrets
/// into the result or allow unreviewed TLS downgrades.
pub(crate) fn render(
    text: &str,
    key: Option<&str>,
    tls: bool,
) -> Result<Zeroizing<String>, VaultError> {
    render_with_mcp(text, key, tls, false)
}

pub(super) fn render_with_mcp(
    text: &str,
    key: Option<&str>,
    tls: bool,
    mcp: bool,
) -> Result<Zeroizing<String>, VaultError> {
    let source = inspect(text);
    if source == Source::Unsupported
        || (mcp && source != Source::Clean)
        || key.is_some_and(|k| !valid(k))
        || (source == Source::Existing { tls: true } && key.is_some() && !tls)
    {
        return Err(VaultError::Format);
    }
    let mut output = Zeroizing::new(String::with_capacity(text.len() + 200));
    for raw in text.split_inclusive('\n') {
        if field(raw).is_some() {
            continue;
        }
        output.push_str(raw);
        if raw
            .trim_start_matches('\u{feff}')
            .trim()
            .eq_ignore_ascii_case("[General]")
            && let Some(key) = key
        {
            use std::fmt::Write;
            let nl = if raw.ends_with("\r\n") { "\r\n" } else { "\n" };
            if !raw.ends_with('\n') {
                output.push_str(nl);
            }
            write!(output, "http-api = {key}@127.0.0.1:6171{nl}").expect("writing to a String");
            for (field, value) in options(tls, mcp) {
                write!(output, "{field} = {value}{nl}").expect("writing to a String");
            }
        }
    }
    if output.len() > MAX_TEMPLATE_BYTES {
        return Err(VaultError::TooLarge);
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    const BASE: &str = "\u{feff}[General]\r\ndns-server = system\r\n[Rule]\r\n#!include ManualRouting.dconf\r\nFINAL,DIRECT\r\n";

    #[test]
    fn fresh_per_device_stable_for_reexport_and_scoped_to_one_listener() {
        let one = generate().unwrap();
        let two = generate().unwrap();
        assert!(one.len() == 64 && two.len() == 64 && valid(&one) && valid(&two) && one != two);
        let result = render(BASE, Some(&one), false).unwrap();
        assert!(result == render(BASE, Some(&one), false).unwrap());
        assert_eq!(result.matches("@127.0.0.1:6171\r\n").count(), 1);
        assert!(
            result.contains("http-api-mcp = false\r\n")
                && result.contains("http-api-web-dashboard = false\r\n")
        );
        assert!(!result.contains("external-controller"));
        let rotated = render(&result, Some(&two), false).unwrap();
        assert!(!rotated.contains(one.as_str()) && rotated.contains(two.as_str()));
        assert!(render(&rotated, None, false).unwrap().as_str() == BASE);
        assert!(!BASE.contains(one.as_str()));
    }

    #[test]
    fn custom_boundaries_preserve_legacy_keys_without_shortening() {
        let alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        for len in 1..=64 {
            let key = &alphabet[64 - len..];
            let file = render(BASE, Some(key), false).unwrap();
            assert!(file.contains(&format!("http-api = {key}@127.0.0.1:6171")));
        }
        assert!(render(BASE, Some("A!$%&*+-.^_~?="), false).is_ok());
        assert!(render(BASE, Some(&format!("{alphabet}9")), false).is_err());

        let legacy = concat!(
            "e374d1a6f9028cb5a3765e18c04b2d9f",
            "0e683a1bf395d4725f1a709bce26d834"
        );
        let file = render(BASE, Some(legacy), true).unwrap();
        assert!(inspect(&file) == Source::Existing { tls: true });
        assert!(render(&file, Some(legacy), true).unwrap() == file);
        assert!(file.contains(legacy));
    }

    #[test]
    fn unrelated_subscription_urls_are_not_credentials_or_configuration() {
        let text = "[General]\nloglevel = notify\n[Proxy Group]\nNodes = select, policy-path=https://example.invalid/http-api/sample\n[Rule]\nDOMAIN,http-api.example.invalid,DIRECT\n";
        assert!(!contains_api(text) && inspect(text) == Source::Clean);
        let key = generate().unwrap();
        let exported = render(text, Some(&key), false).unwrap();
        assert!(render(&exported, None, false).unwrap().as_str() == text);
        assert!(contains_api(
            "#!REQUIREMENT SYSTEM=='iOS' HTTP-API = retired@127.0.0.1:6171"
        ));
        assert!(contains_api("# http-api = retired@127.0.0.1:6171"));
    }

    #[test]
    fn old_listener_is_replaced_without_weakening_tls_or_editing_its_source() {
        let old = "[general]\nHTTP-API=fixture@0.0.0.0:80\nhttp-api-TLS=true\nhttp-api-mcp=true\nhttp-api-web-dashboard=true\n[Rule]\nFINAL,DIRECT";
        assert!(inspect(old) == Source::Existing { tls: true });
        let key = generate().unwrap();
        assert!(render(old, Some(&key), false).is_err());
        let updated = render(old, Some(&key), true).unwrap();
        assert!(updated.contains("http-api-tls = true\n"));
        assert!(
            !updated.contains("fixture")
                && !updated.contains("0.0.0.0")
                && !updated.contains("mcp=true")
        );
        assert!(render(old, None, false).unwrap().as_str() == "[general]\n[Rule]\nFINAL,DIRECT");
        assert!(old.contains("fixture@0.0.0.0"));
    }

    #[test]
    fn unsafe_layouts_and_injection_fail_without_echoing_the_key() {
        let key = generate().unwrap();
        for bad in [
            "[General]\n[GENERAL]\n",
            "[General]\n#!include x.conf",
            "[Rule]\nFINAL,DIRECT",
            "#!MANAGED-CONFIG https://example.invalid\n[General]",
            "[General]\nhttp-api=x\nHttp-API=y",
            "[General]\nhttp-api-tls=maybe",
            "[General]\nexternal-controller-access=x",
            "[General]\nhttp-api-key=x",
            "[General]\n[Rule]\nhttp-api=x",
            "[General]\n#!REQUIREMENT SYSTEM=='iOS' http-api=x",
        ] {
            assert!(render(bad, Some(&key), false).is_err());
            assert!(render(bad, None, false).is_err());
        }
        for suffix in [
            "\n",
            "@",
            " ",
            "://",
            ":",
            ",",
            "\r[General]",
            "•",
            "#",
            "/",
            ";",
            "\"",
            "\0",
        ] {
            let input = Zeroizing::new(format!("{}{suffix}", &key[..32]));
            let Err(err) = render(BASE, Some(&input), false) else {
                panic!("unsafe key accepted")
            };
            assert!(!err.to_string().contains(input.as_str()));
        }
        assert!(!valid("") && !valid(&"x".repeat(65)));
        for custom in [
            "a".repeat(40),
            "0123456789abcdef".repeat(3),
            key[..31].to_owned(),
        ] {
            assert!(valid(&custom));
        }
        assert!(valid("Fixture-Z9_5B1xk4uW2aP7L0vQ8nC6g"));
    }
}
