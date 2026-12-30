use regex::escape;
use serde::Serialize;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Serialize)]
struct SingboxRuleset {
    version: i32,
    rules: Vec<HashMap<String, Vec<String>>>,
}

impl SingboxRuleset {
    fn new(rules: HashMap<String, Vec<String>>) -> Self {
        let mut groups: Vec<_> = rules.into_iter().collect();
        groups.sort_by(|left, right| left.0.cmp(&right.0));
        Self {
            version: 5,
            // Independent list entries are alternatives. Combining process and
            // destination fields in one headless rule would require BOTH.
            rules: groups
                .into_iter()
                .map(|(kind, values)| HashMap::from([(kind, values)]))
                .collect(),
        }
    }
}

pub(crate) fn render_source(
    groups: HashMap<String, Vec<String>>,
) -> Result<String, serde_json::Error> {
    serde_json::to_string(&SingboxRuleset::new(groups))
}

fn wildcard_to_regex(value: &str) -> String {
    let escaped = escape(value);
    let r = escaped.replace(r"\*", ".*").replace(r"\?", ".");
    format!("^{}$", r)
}

pub(crate) fn is_input_manifest(path: &Path) -> bool {
    path.file_stem()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.ends_with("_sources") || name.ends_with("_manual"))
}

fn rule_fields(line: &str) -> Option<(&str, Cow<'_, str>)> {
    let rule = crate::promax::rule::SurgeRule::parse(line).ok()?;
    if rule.policy.is_some() || !rule.has_valid_provider_options() {
        return None;
    }
    Some((rule.kind.as_str(), Cow::Owned(rule.payload)))
}

fn files_equal(left: &Path, right: &Path) -> std::io::Result<bool> {
    let mut left = fs::File::open(left)?;
    let mut right = fs::File::open(right)?;
    let left_len = left.metadata()?.len();
    if left_len != right.metadata()?.len() {
        return Ok(false);
    }

    let mut remaining = left_len;
    let mut left_buffer = [0_u8; 32 * 1024];
    let mut right_buffer = [0_u8; 32 * 1024];
    while remaining > 0 {
        let chunk_len = remaining.min(left_buffer.len() as u64) as usize;
        left.read_exact(&mut left_buffer[..chunk_len])?;
        right.read_exact(&mut right_buffer[..chunk_len])?;
        if left_buffer[..chunk_len] != right_buffer[..chunk_len] {
            return Ok(false);
        }
        remaining -= chunk_len as u64;
    }
    Ok(true)
}

fn srs_output_dir(list_file: &Path, root_dir: &Path) -> PathBuf {
    if list_file.starts_with(root_dir.join("rulesets/Sources/dns/mapping")) {
        root_dir.join("rulesets/Sources/dns/mapping")
    } else if list_file.starts_with(root_dir.join("rulesets/AdBlock")) {
        root_dir.join("rulesets/AdBlock")
    } else {
        root_dir.join("rulesets/SingBox")
    }
}

pub(crate) fn compiler_command(singbox_path: &str, input: &Path, output: &Path) -> Command {
    let mut command = crate::process::background_command(singbox_path);
    command
        .env_remove("GITHUB_TOKEN")
        .env_remove("GH_TOKEN")
        .arg("rule-set")
        .arg("compile")
        .arg(input)
        .arg("-o")
        .arg(output);
    command
}

pub(super) fn compile_srs(
    list_file: &Path,
    root_dir: &Path,
    singbox_path: &str,
    supported_only: bool,
) -> bool {
    let file_name = match list_file.file_name().and_then(|f| f.to_str()) {
        Some(f) => f,
        None => return false,
    };
    let base = file_name.trim_end_matches(".list");
    let name = if supported_only {
        format!("{base}_supported")
    } else {
        base.to_string()
    };

    let out_dir = srs_output_dir(list_file, root_dir);

    if !out_dir.exists() && fs::create_dir_all(&out_dir).is_err() {
        return false;
    }

    let srs_file = out_dir.join(format!("{}_Singbox.srs", name));
    let cache_dir = root_dir.join("rulesets/Sources/Links/.cache");
    if !cache_dir.exists() && fs::create_dir_all(&cache_dir).is_err() {
        return false;
    }

    let json_tmp = cache_dir.join(format!("{}.json", name));
    let json_tmp_write = cache_dir.join(format!("{}.json.write", name));

    let content = match fs::read_to_string(list_file) {
        Ok(c) => c,
        Err(_) => return false,
    };

    let mut merged_rules: HashMap<String, HashSet<String>> = HashMap::with_capacity(6);
    merged_rules.insert("domain".to_string(), HashSet::new());
    merged_rules.insert("domain_suffix".to_string(), HashSet::new());
    merged_rules.insert("domain_keyword".to_string(), HashSet::new());
    merged_rules.insert("domain_regex".to_string(), HashSet::new());
    merged_rules.insert("ip_cidr".to_string(), HashSet::new());
    merged_rules.insert("process_name".to_string(), HashSet::new());

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if supported_only && !supports_srs_matchers(trimmed) {
            continue;
        }
        let Some((rtype, val)) = rule_fields(trimmed) else {
            eprintln!(
                "[ERROR] Invalid SRS input rule in {}: {trimmed}",
                list_file.display()
            );
            return false;
        };

        match rtype {
            "DOMAIN" => {
                if let Some(set) = merged_rules.get_mut("domain") {
                    set.insert(val.to_string());
                }
            }
            "DOMAIN-SUFFIX" => {
                if let Some(set) = merged_rules.get_mut("domain_suffix") {
                    set.insert(val.to_string());
                }
            }
            "DOMAIN-KEYWORD" => {
                if let Some(set) = merged_rules.get_mut("domain_keyword") {
                    set.insert(val.to_string());
                }
            }
            "DOMAIN-REGEX" => {
                if let Some(set) = merged_rules.get_mut("domain_regex") {
                    set.insert(val.to_string());
                }
            }
            "DOMAIN-WILDCARD" => {
                if let Some(set) = merged_rules.get_mut("domain_regex") {
                    set.insert(wildcard_to_regex(&val));
                }
            }
            "IP-CIDR" | "IP-CIDR6" => {
                if let Some(set) = merged_rules.get_mut("ip_cidr") {
                    set.insert(val.to_string());
                }
            }
            "PROCESS-NAME" => {
                let field = if val.contains('/') || val.contains('\\') {
                    "process_path"
                } else {
                    "process_name"
                };
                merged_rules
                    .entry(field.to_string())
                    .or_default()
                    .insert(val.to_string());
            }
            _ => {}
        }
    }

    if merged_rules.values().all(HashSet::is_empty) {
        eprintln!(
            "[ERROR] Refusing to compile an SRS with no supported rules: {}",
            list_file.display()
        );
        return false;
    }

    let mut final_rules: HashMap<String, Vec<String>> = HashMap::with_capacity(6);
    for (k, v) in merged_rules {
        if !v.is_empty() {
            let mut list: Vec<String> = v.into_iter().collect();
            list.sort();
            final_rules.insert(k, list);
        }
    }

    let data = match render_source(final_rules) {
        Ok(d) => d,
        Err(_) => return false,
    };

    if fs::write(&json_tmp_write, data).is_err() {
        return false;
    }
    if fs::rename(&json_tmp_write, &json_tmp).is_err() {
        let _ = fs::remove_file(&json_tmp_write);
        return false;
    }

    let srs_tmp = srs_file.with_extension("write.srs");
    let output = compiler_command(singbox_path, &json_tmp, &srs_tmp).output();

    let _ = fs::remove_file(&json_tmp);

    match output {
        Ok(out) => {
            if out.status.success() {
                let changed = !files_equal(&srs_tmp, &srs_file).unwrap_or(false);
                if changed {
                    if fs::rename(&srs_tmp, &srs_file).is_err() {
                        let _ = fs::remove_file(&srs_tmp);
                        return false;
                    }
                } else {
                    let _ = fs::remove_file(&srs_tmp);
                    println!("[INFO] SRS unchanged; publication skipped: {}", name);
                }
                println!("\x1b[0;32m[SUCCESS]\x1b[0m Compiled SRS: {}", name);
                true
            } else {
                let _ = fs::remove_file(&srs_tmp);
                eprintln!(
                    "\x1b[0;31m[ERROR]\x1b[0m Failed to compile {}: {}",
                    name,
                    String::from_utf8_lossy(&out.stderr)
                );
                false
            }
        }
        Err(e) => {
            let _ = fs::remove_file(&srs_tmp);
            eprintln!(
                "\x1b[0;31m[ERROR]\x1b[0m Failed to execute sing-box: {:?}",
                e
            );
            false
        }
    }
}

fn collect_srs_outputs(directory: &Path, outputs: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return crate::verify_missing_directory(directory);
        }
        Err(error) => return Err(format!("cannot list {}: {error}", directory.display())),
    };

    for entry in entries {
        let entry =
            entry.map_err(|error| format!("cannot read {} entry: {error}", directory.display()))?;
        let file_type = entry
            .file_type()
            .map_err(|error| format!("cannot inspect {}: {error}", entry.path().display()))?;
        if file_type.is_file() {
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "srs") {
                outputs.push(path);
            }
        }
    }
    Ok(())
}

fn prune_stale_srs(list_files: &[PathBuf], root_dir: &Path, frozen: &HashSet<PathBuf>) -> bool {
    let mut expected_srs: HashSet<PathBuf> = HashSet::with_capacity(list_files.len());
    for lf in list_files {
        if let Some(file_name) = lf.file_name().and_then(|f| f.to_str()) {
            let name = file_name.trim_end_matches(".list");
            expected_srs.insert(srs_output_dir(lf, root_dir).join(format!("{}_Singbox.srs", name)));
        }
    }

    // Old encrypted sing-box snapshots can still reference a binary for a
    // retired Shadowrocket shard. Keep the exact existing compatibility URLs;
    // neither an unrelated stale output nor a new legacy binary is created.
    for path in frozen {
        if let Some(stem) = path.file_stem().and_then(|name| name.to_str()) {
            let directory = srs_output_dir(path, root_dir);
            expected_srs.insert(directory.join(format!("{stem}_Singbox.srs")));
            expected_srs.insert(directory.join(format!("{stem}_supported_Singbox.srs")));
        }
    }

    let singbox_dir = root_dir.join("rulesets/SingBox");
    let dns_dir = root_dir.join("rulesets/Sources/dns/mapping");
    let adblock_dir = root_dir.join("rulesets/AdBlock");
    let mut outputs = Vec::new();
    for directory in [&singbox_dir, &dns_dir, &adblock_dir] {
        if let Err(error) = collect_srs_outputs(directory, &mut outputs) {
            eprintln!("\x1b[0;31m[ERROR]\x1b[0m Skipping stale SRS pruning: {error}");
            return false;
        }
    }

    let mut success = true;
    for path in outputs {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy())
            .unwrap_or_default();
        let is_geoip = path.parent() == Some(singbox_dir.as_path())
            && name.starts_with("GeoIP_")
            && name.ends_with(".srs");
        if !expected_srs.contains(&path) && !is_geoip {
            match fs::remove_file(&path) {
                Ok(()) => println!("\x1b[0;33m[WARN]\x1b[0m Pruned stale SRS: {name}"),
                Err(error) => {
                    eprintln!(
                        "\x1b[0;31m[ERROR]\x1b[0m Failed to prune stale SRS {}: {error}",
                        path.display()
                    );
                    success = false;
                }
            }
        }
    }
    success
}

pub fn run_srs_generator(root_path: &str, singbox_path: &str) -> bool {
    let root_dir = Path::new(root_path);
    if singbox_path.is_empty() {
        eprintln!(
            "\x1b[0;31m[ERROR]\x1b[0m sing-box binary path is empty. Skipping SRS generation."
        );
        return false;
    }

    let source_dirs = [
        (root_dir.join("rulesets/RULE-SET"), true),
        (root_dir.join("rulesets/Sources/dns/mapping"), false),
        (root_dir.join(super::geo_rulesets::COUNTRY_INPUTS), false),
        (root_dir.join("rulesets/AdBlock"), true),
    ];

    let frozen = match crate::promax::compatibility_shards(root_dir) {
        Ok(files) => files,
        Err(error) => {
            eprintln!("[ERROR] Cannot check PROMAX sources: {error}");
            return false;
        }
    };
    let mut list_files: Vec<PathBuf> = Vec::new();

    for (dir, required) in source_dirs {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if !required && error.kind() == std::io::ErrorKind::NotFound => {
                if let Err(error) = crate::verify_missing_directory(&dir) {
                    eprintln!("[ERROR] Cannot enumerate optional SRS sources: {error}");
                    return false;
                }
                continue;
            }
            Err(error) => {
                eprintln!(
                    "\x1b[0;31m[ERROR]\x1b[0m Cannot enumerate SRS sources in {}: {error}",
                    dir.display()
                );
                return false;
            }
        };
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    eprintln!(
                        "\x1b[0;31m[ERROR]\x1b[0m Cannot read SRS source entry in {}: {error}",
                        dir.display()
                    );
                    return false;
                }
            };
            let file_type = match entry.file_type() {
                Ok(file_type) => file_type,
                Err(error) => {
                    eprintln!(
                        "\x1b[0;31m[ERROR]\x1b[0m Cannot inspect SRS source {}: {error}",
                        entry.path().display()
                    );
                    return false;
                }
            };
            if file_type.is_file() {
                let path = entry.path();
                if path
                    .extension()
                    .is_some_and(|extension| extension == "list")
                    && !frozen.contains(&path)
                    && !is_input_manifest(&path)
                {
                    list_files.push(path);
                }
            }
        }
    }

    list_files.sort();
    list_files.dedup();
    let mut exportable = Vec::with_capacity(list_files.len());
    for path in list_files {
        let content = match fs::read_to_string(&path) {
            Ok(content) => content,
            Err(error) => {
                eprintln!("[ERROR] Cannot read SRS input {}: {error}", path.display());
                return false;
            }
        };
        let has_rules = content
            .lines()
            .map(str::trim)
            .any(|line| !line.is_empty() && !line.starts_with('#'));
        if !has_rules {
            println!("[INFO] Skipping zero-rule SRS input: {}", path.display());
            continue;
        }
        if content
            .lines()
            .map(str::trim)
            .any(|line| !line.is_empty() && !line.starts_with('#') && rule_fields(line).is_none())
        {
            eprintln!(
                "[ERROR] Invalid SRS source input; preserving published outputs: {}",
                path.display()
            );
            return false;
        }
        if supports_complete_srs(&content) {
            exportable.push((path, false));
        } else {
            let supported = supported_srs_lines(&content);
            if !supported.is_empty() {
                println!(
                    "[INFO] SRS retains {} base matchers from {}; adapted options or unsupported matchers require the explicit _supported suffix",
                    supported.len(),
                    path.display()
                );
                exportable.push((path, true));
                continue;
            }
            println!(
                "[INFO] Surge-only matchers are not exported as a partial SRS: {}",
                path.display()
            );
        }
    }
    let list_files = exportable;
    if list_files.is_empty() {
        eprintln!(
            "\x1b[0;31m[ERROR]\x1b[0m No non-empty SRS sources found; preserving published outputs and skipping pruning."
        );
        return false;
    }

    let mut success = true;
    for (lf, supported_only) in &list_files {
        success &= compile_srs(lf, root_dir, singbox_path, *supported_only);
    }

    if !success {
        eprintln!(
            "\x1b[0;31m[ERROR]\x1b[0m Skipping stale SRS pruning after a compilation failure."
        );
        return false;
    }
    let published: Vec<PathBuf> = list_files
        .into_iter()
        .map(|(path, supported_only)| {
            if supported_only {
                let name = path.file_stem().unwrap().to_string_lossy();
                path.with_file_name(format!("{name}_supported.list"))
            } else {
                path
            }
        })
        .collect();
    prune_stale_srs(&published, root_dir, &frozen)
}

fn supported_srs_lines(content: &str) -> Vec<&str> {
    content
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#') && supports_srs_matchers(line))
        .collect()
}

fn supports_complete_srs(content: &str) -> bool {
    supports_srs_matchers(content)
        && content
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .all(|line| {
                crate::promax::rule::SurgeRule::parse(line)
                    .is_ok_and(|rule| rule.options.is_empty())
            })
}

fn supports_srs_matchers(content: &str) -> bool {
    content
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .all(|line| {
            rule_fields(line).is_some_and(|(kind, payload)| {
                if kind == "DOMAIN-WILDCARD" && payload.contains(['[', ']']) {
                    return false;
                }
                if kind == "PROCESS-NAME"
                    && (payload.contains(['*', '?']) || payload.ends_with(['/', '\\']))
                {
                    return false;
                }
                matches!(
                    kind,
                    "DOMAIN"
                        | "DOMAIN-SUFFIX"
                        | "DOMAIN-KEYWORD"
                        | "DOMAIN-REGEX"
                        | "DOMAIN-WILDCARD"
                        | "IP-CIDR"
                        | "IP-CIDR6"
                        | "PROCESS-NAME"
                )
            })
        })
}

#[cfg(test)]
mod tests {
    use super::{SingboxRuleset, files_equal, prune_stale_srs, rule_fields, run_srs_generator};
    use std::collections::HashMap;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn external_srs_compiler_cannot_inherit_github_credentials() {
        use std::collections::BTreeSet;
        use std::ffi::OsStr;
        use std::path::Path;

        let command =
            super::compiler_command("sing-box", Path::new("input.json"), Path::new("output.srs"));
        assert_eq!(
            command
                .get_envs()
                .filter_map(|(key, value)| value.is_none().then_some(key))
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([OsStr::new("GITHUB_TOKEN"), OsStr::new("GH_TOKEN")])
        );
    }

    #[test]
    fn source_manifests_and_manual_fragments_are_not_published_rulesets() {
        for name in ["DNS_China_114_sources.list", "DNS_China_114_manual.list"] {
            assert!(super::is_input_manifest(std::path::Path::new(name)));
        }
        assert!(!super::is_input_manifest(std::path::Path::new(
            "DNS_China_114.list"
        )));
    }

    #[test]
    fn unsupported_surge_matchers_cannot_be_published_as_partial_srs() {
        assert!(!super::supports_complete_srs(
            "DOMAIN,example.test\nUSER-AGENT,Example*\n"
        ));
        assert!(!super::supports_complete_srs(
            "IP-CIDR,192.0.2.0/24\nGEOIP,US\n"
        ));
        assert!(super::supports_complete_srs(
            "DOMAIN,example.test\nPROCESS-NAME,Example\n"
        ));
        assert_eq!(
            super::supported_srs_lines("IP-CIDR,192.0.2.0/24\nGEOIP,US\nPROCESS-NAME,Example\n"),
            vec!["IP-CIDR,192.0.2.0/24", "PROCESS-NAME,Example"]
        );
    }

    fn fixture_root(name: &str) -> std::path::PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("script-hub-srs-{name}-{unique}"))
    }

    #[test]
    fn empty_rules_serialize_as_no_matchers_instead_of_an_empty_matcher() {
        let ruleset = SingboxRuleset::new(HashMap::new());

        assert_eq!(
            serde_json::to_value(ruleset).unwrap(),
            serde_json::json!({"version": 5, "rules": []})
        );
    }

    #[test]
    fn nonempty_rules_keep_their_single_matcher() {
        let ruleset = SingboxRuleset::new(HashMap::from([(
            "domain".to_string(),
            vec!["example.com".to_string()],
        )]));

        assert_eq!(
            serde_json::to_value(ruleset).unwrap(),
            serde_json::json!({"version": 5, "rules": [{"domain": ["example.com"]}]})
        );
    }

    #[test]
    fn rule_fields_rejects_policy_and_option_loss_before_extracting_payload() {
        assert_eq!(rule_fields(" DOMAIN-SUFFIX , example.com , REJECT "), None);
        assert!(rule_fields("DOMAIN,example.com,extended-matching").is_some());
        assert!(rule_fields("IP-CIDR,300.0.0.0/8").is_none());
        assert!(rule_fields("IP-CIDR,192.0.2.0/24,no-resolve").is_some());
        assert_eq!(
            rule_fields("DOMAIN,\"example.com\"").unwrap().1,
            "example.com"
        );
        assert_eq!(rule_fields("DOMAIN-SUFFIX"), None);
        assert_eq!(
            rule_fields("DOMAIN-REGEX,\"^a{1,3}\\.test$\""),
            Some((
                "DOMAIN-REGEX",
                std::borrow::Cow::Owned("^a{1,3}\\.test$".to_string())
            ))
        );
    }

    #[test]
    fn independent_process_and_destination_matchers_remain_alternatives() {
        let ruleset = SingboxRuleset::new(HashMap::from([
            ("domain".to_string(), vec!["example.test".to_string()]),
            ("process_name".to_string(), vec!["browser".to_string()]),
        ]));
        assert_eq!(
            serde_json::to_value(ruleset).unwrap(),
            serde_json::json!({"version": 5, "rules": [
                {"domain": ["example.test"]}, {"process_name": ["browser"]}
            ]})
        );
    }

    #[test]
    fn non_equivalent_wildcards_and_bundle_prefixes_are_not_compiled_in_subsets() {
        let source = "DOMAIN,safe.example\nDOMAIN-WILDCARD,ad[0-9].example\nPROCESS-NAME,/Applications/DDNet.app/\nPROCESS-NAME,browser*\n";
        assert!(source.lines().all(|line| rule_fields(line).is_some()));
        assert!(!super::supports_complete_srs(source));
        assert_eq!(
            super::supported_srs_lines(source),
            vec!["DOMAIN,safe.example"]
        );
        assert!(super::supports_complete_srs(
            "PROCESS-NAME,browser\nPROCESS-NAME,/usr/bin/browser"
        ));
    }

    #[test]
    fn adapted_options_keep_base_matches_but_never_claim_complete_equivalence() {
        for line in [
            "DOMAIN,example.com,extended-matching",
            "IP-CIDR,192.0.2.0/24,no-resolve",
        ] {
            assert!(!super::supports_complete_srs(line));
            assert!(super::supports_srs_matchers(line));
            assert_eq!(super::supported_srs_lines(line), vec![line]);
        }
    }

    #[test]
    fn files_equal_compares_content_with_equal_and_different_sizes() {
        let root = fixture_root("file-compare");
        fs::create_dir_all(&root).unwrap();
        let left = root.join("left.srs");
        let right = root.join("right.srs");
        fs::write(&left, b"stable output").unwrap();
        fs::write(&right, b"stable output").unwrap();
        assert!(files_equal(&left, &right).unwrap());

        fs::write(&right, b"stable outpuX").unwrap();
        assert!(!files_equal(&left, &right).unwrap());

        fs::write(&right, b"changed").unwrap();
        assert!(!files_equal(&left, &right).unwrap());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn empty_srs_inventory_preserves_existing_outputs() {
        let root = fixture_root("empty-inventory");
        let output = root.join("rulesets/SingBox/Old_Singbox.srs");
        fs::create_dir_all(output.parent().unwrap()).unwrap();
        fs::write(&output, b"last known good").unwrap();

        assert!(!run_srs_generator(
            root.to_str().unwrap(),
            "unused-sing-box"
        ));
        assert!(output.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failed_source_inventory_preserves_existing_outputs() {
        let root = fixture_root("source-error");
        fs::create_dir_all(root.join("rulesets")).unwrap();
        fs::write(root.join("rulesets/RULE-SET"), "not a directory").unwrap();
        let output = root.join("rulesets/SingBox/Old_Singbox.srs");
        fs::create_dir_all(output.parent().unwrap()).unwrap();
        fs::write(&output, b"last known good").unwrap();

        assert!(!run_srs_generator(
            root.to_str().unwrap(),
            "unused-sing-box"
        ));
        assert!(output.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn zero_rule_sources_preserve_existing_outputs_and_are_not_published() {
        let root = fixture_root("zero-rules");
        let source_dir = root.join("rulesets/RULE-SET");
        fs::create_dir_all(&source_dir).unwrap();
        fs::create_dir_all(root.join("rulesets/AdBlock")).unwrap();
        fs::write(source_dir.join("Empty.list"), "# no rules\n\n").unwrap();
        let output = root.join("rulesets/SingBox/Empty_Singbox.srs");
        fs::create_dir_all(output.parent().unwrap()).unwrap();
        fs::write(&output, b"last known good").unwrap();

        assert!(!run_srs_generator(
            root.to_str().unwrap(),
            "unused-sing-box"
        ));
        assert!(output.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn malformed_nonempty_source_preserves_existing_outputs() {
        let root = fixture_root("malformed-source");
        let source_dir = root.join("rulesets/RULE-SET");
        fs::create_dir_all(&source_dir).unwrap();
        fs::create_dir_all(root.join("rulesets/AdBlock")).unwrap();
        fs::write(source_dir.join("Malformed.list"), "not-a-rule\n").unwrap();
        let output = root.join("rulesets/SingBox/Old_Singbox.srs");
        fs::create_dir_all(output.parent().unwrap()).unwrap();
        fs::write(&output, b"last known good").unwrap();

        assert!(!run_srs_generator(
            root.to_str().unwrap(),
            "unused-sing-box"
        ));
        assert!(output.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failed_compilation_does_not_prune_existing_outputs() {
        let root = fixture_root("compile-error");
        let sources = root.join("rulesets/RULE-SET");
        fs::create_dir_all(&sources).unwrap();
        fs::create_dir_all(root.join("rulesets/AdBlock")).unwrap();
        fs::write(sources.join("Current.list"), "DOMAIN,current.example\n").unwrap();
        let output = root.join("rulesets/SingBox/Old_Singbox.srs");
        fs::create_dir_all(output.parent().unwrap()).unwrap();
        fs::write(&output, b"last known good").unwrap();

        assert!(!run_srs_generator(
            root.to_str().unwrap(),
            root.join("missing-sing-box").to_str().unwrap()
        ));
        assert!(output.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn stale_pruning_waits_for_both_directory_inventories() {
        let root = fixture_root("prune-error");
        let singbox_dir = root.join("rulesets/SingBox");
        fs::create_dir_all(&singbox_dir).unwrap();
        let stale_output = singbox_dir.join("Old_Singbox.srs");
        fs::write(&stale_output, b"last known good").unwrap();
        let dns_directory = root.join("rulesets/Sources/dns");
        fs::create_dir_all(dns_directory.parent().unwrap()).unwrap();
        fs::write(&dns_directory, "not a directory").unwrap();

        assert!(!prune_stale_srs(&[], &root, &Default::default()));
        assert!(stale_output.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn stale_pruning_keeps_current_and_geoip_outputs() {
        let root = fixture_root("prune-success");
        let singbox_dir = root.join("rulesets/SingBox");
        let dns_dir = root.join("rulesets/Sources/dns/mapping");
        fs::create_dir_all(&singbox_dir).unwrap();
        fs::create_dir_all(&dns_dir).unwrap();
        let current = singbox_dir.join("Current_Singbox.srs");
        let stale = singbox_dir.join("Old_Singbox.srs");
        let geoip = singbox_dir.join("GeoIP_CN.srs");
        let stale_dns = dns_dir.join("Old_Singbox.srs");
        for path in [&current, &stale, &geoip, &stale_dns] {
            fs::write(path, b"fixture").unwrap();
        }
        let list_files = [root.join("rulesets/RULE-SET/Current.list")];

        assert!(prune_stale_srs(&list_files, &root, &Default::default()));
        assert!(current.exists());
        assert!(geoip.exists());
        assert!(!stale.exists());
        assert!(!stale_dns.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn stale_pruning_matches_output_paths_and_cleans_adblock_outputs() {
        let root = fixture_root("prune-output-paths");
        let singbox_dir = root.join("rulesets/SingBox");
        let dns_dir = root.join("rulesets/Sources/dns/mapping");
        let adblock_dir = root.join("rulesets/AdBlock");
        for directory in [&singbox_dir, &dns_dir, &adblock_dir] {
            fs::create_dir_all(directory).unwrap();
        }

        let current = singbox_dir.join("Shared_Singbox.srs");
        let stale_dns = dns_dir.join("Shared_Singbox.srs");
        let stale_adblock = adblock_dir.join("Shared_Singbox.srs");
        let stale_adblock_source = adblock_dir.join("Old_Singbox.srs");
        let geoip = singbox_dir.join("GeoIP_CN.srs");
        for path in [
            &current,
            &stale_dns,
            &stale_adblock,
            &stale_adblock_source,
            &geoip,
        ] {
            fs::write(path, b"fixture").unwrap();
        }
        let frozen_source = adblock_dir.join("AdBlock_Privacy.list");
        let frozen_binary = adblock_dir.join("AdBlock_Privacy_Singbox.srs");
        let frozen_supported = adblock_dir.join("AdBlock_Privacy_supported_Singbox.srs");
        let wrong_directory = singbox_dir.join("AdBlock_Privacy_Singbox.srs");
        for path in [&frozen_binary, &frozen_supported, &wrong_directory] {
            fs::write(path, b"compatibility fixture").unwrap();
        }
        let frozen = std::collections::HashSet::from([frozen_source]);
        let list_files = [root.join("rulesets/RULE-SET/Shared.list")];

        assert!(prune_stale_srs(&list_files, &root, &frozen));
        assert_eq!(fs::read(&frozen_binary).unwrap(), b"compatibility fixture");
        assert_eq!(
            fs::read(&frozen_supported).unwrap(),
            b"compatibility fixture"
        );
        assert!(!wrong_directory.exists());
        assert!(current.exists());
        assert!(geoip.exists());
        assert!(!stale_dns.exists());
        assert!(!stale_adblock.exists());
        assert!(!stale_adblock_source.exists());
        fs::remove_dir_all(root).unwrap();
    }
}
