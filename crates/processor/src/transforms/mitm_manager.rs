use std::fs;
use std::path::Path;
use walkdir::WalkDir;

const RESTRICTED_SUFFIXES: &[&str] = &[
    // Script supply-chain and credential-bearing endpoints.
    "github.com",
    "githubusercontent.com",
    "github.io",
    // Financial services are not required by any supported enhancement bundle.
    "bankofchina.com",
    "icbc.com.cn",
    "ccb.com",
    "cmbchina.com",
    "abchina.com",
    "boc.cn",
    "psbc.com",
    "spdb.com.cn",
    "cebbank.com",
    "cmbc.com.cn",
    "cib.com.cn",
    "hxb.com.cn",
    "pingan.com",
    "bankcomm.com",
    "cgbchina.com.cn",
    "ghbank.com.cn",
    "czbank.com",
    "ebank.com",
    // Keep narrower YouTube/Google API hosts usable while excluding accounts.
    "accounts.google.com",
    "gmail.com",
];

const RESTRICTED_EXACT: &[&str] = &[
    crate::firewall_sync::BIT18_DOH_HOST,
    "dns.alidns.com",
    "doh.pub",
    "dot.pub",
    "doh.360.cn",
    "dot.360.cn",
    "dns.baidu.com",
    "dns.volcengine.com",
    "alidns.com",
];

pub(crate) fn is_restricted(domain: &str) -> bool {
    if crate::promax::safety::sensitive_mitm_target(domain)
        || crate::promax::safety::apple_host_pattern_is_critical(domain)
    {
        return true;
    }

    let domain = domain
        .trim()
        .trim_start_matches("*.")
        .split(':')
        .next()
        .unwrap_or("")
        .trim_end_matches('.')
        .to_ascii_lowercase();
    RESTRICTED_EXACT.contains(&domain.as_str())
        || RESTRICTED_SUFFIXES
            .iter()
            .any(|suffix| domain == *suffix || domain.ends_with(&format!(".{suffix}")))
}

const LIST_OPERATORS: [&str; 3] = ["%INSERT%", "%APPEND%", "%SET%"];

fn split_operator(value: &str) -> (&'static str, &str) {
    let value = value.trim();
    for op in LIST_OPERATORS {
        if value
            .get(..op.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(op))
        {
            return (op, &value[op.len()..]);
        }
    }
    ("", value)
}

pub(crate) fn host_list(value: &str) -> impl Iterator<Item = &str> {
    split_operator(value)
        .1
        .split(',')
        .map(str::trim)
        .filter(|host| !host.is_empty())
}

// Filter before deduplication. An unsafe wildcard must not hide a safe exact
// sibling and then disappear during cleanup, taking that sibling with it.
pub(crate) fn mergeable_hosts(value: &str) -> impl Iterator<Item = &str> {
    host_list(value).filter(|host| {
        !LIST_OPERATORS.contains(host)
            && (host.starts_with('-') || !crate::promax::safety::sensitive_mitm_target(host))
    })
}

pub(crate) fn cleaned_mitm_content(content: &str) -> Option<String> {
    let mut in_mitm = false;
    let mut output = String::with_capacity(content.len());
    let mut modified = false;
    for line in content.split_inclusive('\n') {
        let text = line.trim();
        if text.starts_with('[') && text.ends_with(']') {
            in_mitm = text.eq_ignore_ascii_case("[MITM]");
        }
        let rule =
            super::url_rewriter::surge_options::conditional(text).map_or(text, |(_, rule)| rule);
        if in_mitm
            && let Some((key, value)) = rule.split_once('=')
            && key.trim().eq_ignore_ascii_case("hostname")
        {
            let mut changed = false;
            let keep = host_list(value)
                .filter(|h| {
                    let allowed = h.starts_with('-') || !is_restricted(h);
                    changed |= !allowed;
                    allowed
                })
                .collect::<Vec<_>>();
            if changed {
                modified = true;
                if !keep.is_empty() {
                    output.push_str(&text[..text.len() - value.len()]);
                    let (operator, _) = split_operator(value);
                    if !operator.is_empty() {
                        output.push(' ');
                        output.push_str(operator);
                    }
                    output.push(' ');
                    output.push_str(&keep.join(", "));
                    output.push_str(&line[line.trim_end().len()..]);
                }
                continue;
            }
        }
        output.push_str(line);
    }
    modified.then_some(output)
}

fn process_file(path: &Path, dry_run: bool) -> bool {
    if !path.is_file() {
        return false;
    }
    let Ok(content) = fs::read_to_string(path) else {
        return false;
    };
    let Some(cleaned) = cleaned_mitm_content(&content) else {
        return false;
    };
    if dry_run {
        println!("[DRY RUN] Would modify: {:?}", path);
        true
    } else {
        crate::safe_write_file_internal(path, &cleaned, true)
    }
}

pub fn run_mitm_cleanup(directory: &str, dry_run: bool) -> i32 {
    let path = Path::new(directory);
    if !path.exists() {
        return 0;
    }

    let mut modified_count = 0;
    for entry in WalkDir::new(path).into_iter().filter_map(|e| e.ok()) {
        let entry_path = entry.path();
        if entry.file_type().is_dir() {
            continue;
        }

        let name = entry.file_name().to_string_lossy();
        if (name.ends_with(".sgmodule") || name.ends_with(".module"))
            && process_file(entry_path, dry_run)
        {
            if !dry_run {
                println!("\x1b[0;32m[✓]\x1b[0m MITM Cleaned: {:?}", entry_path);
            }
            modified_count += 1;
        }
    }
    modified_count
}

#[cfg(test)]
mod tests {
    use super::process_file;
    use std::fs;

    #[test]
    fn sensitive_services_cleanup_preserves_conditions_and_unrelated_settings() {
        let original = concat!(
            "#!name=Control\n[MITM]\n",
            "#!REQUIREMENT \"SYSTEM=='iOS'\" Hostname = %insert% -api.ibkr.com:0, *.ibkr.com, alerts.ibkr.com\n",
            "hostname-disabled = api.ibkr.com\n",
            "hostname = %SET% identity.bitwarden.com:8443\n",
            "hostname = %APPEND% other.test\n",
        );
        assert_eq!(
            super::cleaned_mitm_content(original).unwrap(),
            concat!(
                "#!name=Control\n[MITM]\n",
                "#!REQUIREMENT \"SYSTEM=='iOS'\" Hostname = %INSERT% -api.ibkr.com:0, alerts.ibkr.com\n",
                "hostname-disabled = api.ibkr.com\n",
                "hostname = %APPEND% other.test\n",
            )
        );
    }

    #[test]
    fn cleanup_removes_restricted_mitm_but_keeps_safety_exclusions() {
        let directory =
            std::env::temp_dir().join(format!("script-hub-mitm-cleanup-{}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).unwrap();
        let module = directory.join("test.sgmodule");
        fs::write(
            &module,
            "#!name=test\n[MITM]\nhostname = %INSERT% gsa.apple.com, gateway.icloud.com, api.github.com, accounts.google.com, online.bankofchina.com, -account.apple.com, -*.apple.com, weatherkit.apple.com, uts-api.itunes.apple.com, youtubei.googleapis.com, *.googlevideo.com, api.example.com\n",
        )
        .unwrap();

        assert!(process_file(&module, false));
        let content = fs::read_to_string(&module).unwrap();
        assert!(!content.contains("%INSERT% gsa.apple.com"));
        assert!(!content.contains("gateway.icloud.com"));
        assert!(!content.contains("api.github.com"));
        assert!(!content.contains("accounts.google.com"));
        assert!(!content.contains("online.bankofchina.com"));
        assert!(content.contains("-account.apple.com"));
        assert!(content.contains("-*.apple.com"));
        assert!(content.contains("weatherkit.apple.com"));
        assert!(content.contains("uts-api.itunes.apple.com"));
        assert!(content.contains("youtubei.googleapis.com"));
        assert!(content.contains("*.googlevideo.com"));
        assert!(content.contains("api.example.com"));
        fs::remove_dir_all(directory).unwrap();
    }
}
