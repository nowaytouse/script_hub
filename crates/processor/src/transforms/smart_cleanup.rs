use crate::rulesets::{REGIONAL_INPUTS, REGIONAL_SERVICES};
use once_cell::sync::Lazy;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

static PRIORITY_ORDER: &[&str] = &[
    "AdBlock_",
    "AdBlock.list",
    "reject-drop.list",
    "reject-no-drop.list",
    "HTTPDNS_Hijack.list",
    "Microsoft_direct.list",
    "AI_direct.list",
    "AI_proxy.list",
    "AI_proxy_ip.list",
    "SocialMedia.list",
    "SocialMedia_ip.list",
    "substore.list",
    "substore_ip.list",
    "AppleNews.list",
    "AppleNews_ip.list",
    "Netflix.list",
    "Netflix_ip.list",
    "StreamUS.list",
    "StreamUS_ip.list",
    "StreamJP.list",
    "StreamJP_ip.list",
    "StreamKR.list",
    "StreamKR_ip.list",
    "StreamDE.list",
    "StreamDE_ip.list",
    "StreamFR.list",
    "StreamFR_ip.list",
    "StreamGB.list",
    "StreamGB_ip.list",
    "StreamNL.list",
    "StreamNL_ip.list",
    "StreamLT.list",
    "StreamLT_ip.list",
    "StreamIN.list",
    "StreamIN_ip.list",
    "StreamSG.list",
    "StreamSG_ip.list",
    "StreamMY.list",
    "StreamMY_ip.list",
    "StreamHK.list",
    "StreamHK_ip.list",
    "StreamMO.list",
    "StreamMO_ip.list",
    "StreamTW.list",
    "StreamTW_ip.list",
    "Spotify.list",
    "Spotify_ip.list",
    // Package hosts are routed before the broader publisher rules in the templates.
    "Gaming_Download.list",
    "Gaming.list",
    "Gaming_ip.list",
    "Google.list",
    "Google_ip.list",
    "Apple.list",
    "Apple_ip.list",
    "Microsoft_proxy.list",
    "PayPal.list",
    "PayPal_ip.list",
    "Binance.list",
    "Binance_ip.list",
    "Cloudflare.list",
    "Cloudflare_ip.list",
    "Bilibili.list",
    "Bilibili_ip.list",
];

// Named services and regional lists own their hosts before the broad feeds.
static BROAD_FEEDS: &[&str] = &[
    "NSFW.list",
    "NSFW_ip.list",
    "CDN.list",
    "CDN_ip.list",
    "Direct.list",
    "Direct_ip.list",
    "GlobalProxy.list",
    "GlobalProxy_ip.list",
];

static MANDATORY_PROXY_KEYWORDS: &[&str] = &[
    "google",
    "gstatic",
    "gmail",
    "ggpht",
    "youtube",
    "ytimg",
    "facebook",
    "fbcdn",
    "instagram",
    "twitter",
    "twimg",
    "t.co",
    "telegram",
    "netflix",
    "nflxvideo",
    "nflxext",
    "disney",
    "github",
    "akamai",
    "fastly",
    "cloudflare",
    "browserleaks",
    "byteoversea",
    "tiktok",
    "tiktokv",
    "tiktokcdn",
    "tiktokeu",
    "tiktokw",
    "muscdn",
    "tiktokrow",
    "lark.com",
];

static ADBLOCK_ONLY_PREFIXES: &[&str] = &["AdBlock_", "AdBlock.list"];

static NSFW_CONTAMINATION_KEYWORDS: &[&str] = &[
    "porn",
    "hentai",
    "nsfw",
    "xxx",
    "adult",
    "sex",
    "erotic",
    "nude",
    "naked",
    "fetish",
    "bdsm",
    "onlyfans",
    "facebookporn",
    "facebookofsex",
    "facboox",
    "faceboox",
    "faseboox",
    "feceboox",
];

static SEMANTIC_COVERAGE_RULESETS: &[&str] = &[
    "AdBlock_",
    "AdBlock.list",
    "AI_direct.list",
    "AI_proxy.list",
    "SocialMedia.list",
    "NSFW.list",
    "StreamUS.list",
    "StreamJP.list",
    "StreamKR.list",
    "StreamDE.list",
    "StreamFR.list",
    "StreamGB.list",
    "StreamNL.list",
    "StreamLT.list",
    "StreamIN.list",
    "StreamSG.list",
    "StreamMY.list",
    "StreamHK.list",
    "StreamMO.list",
    "StreamTW.list",
    "Spotify.list",
    "Gaming.list",
    "Google.list",
    "Apple.list",
    "AppleNews.list",
    "Microsoft_proxy.list",
    "PayPal.list",
    "Binance.list",
    "Cloudflare.list",
    "Bilibili.list",
];

static HEADER_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)^#\s*(Rules|Total|Total Rules):\s*").unwrap());

fn get_rank(rule_type: &str) -> i32 {
    match rule_type {
        "DOMAIN" => 0,
        "DOMAIN-SUFFIX" => 1,
        "DOMAIN-KEYWORD" => 2,
        "DOMAIN-WILDCARD" => 3,
        "DOMAIN-REGEX" => 4,
        "IP-CIDR" | "IP-CIDR6" => 5,
        "GEOIP" => 6,
        "PROCESS-NAME" => 7,
        "USER-AGENT" => 8,
        "URL-REGEX" => 9,
        _ => 999,
    }
}
fn is_semantic_type(rule_type: &str) -> bool {
    rule_type == "DOMAIN" || rule_type == "DOMAIN-SUFFIX"
}

fn is_valid_rule(line: &str) -> bool {
    if line.starts_with("RULE-SET") {
        return false;
    }
    if line.starts_with("DOMAIN") && line.contains(",no-resolve") {
        return false;
    }
    line.contains(',')
}

fn clean_rule(line: &str) -> String {
    let stripped = crate::strip_inline_comment(line);
    if stripped.is_empty() || stripped.starts_with('#') || stripped.starts_with("//") {
        return String::new();
    }
    if crate::is_ruleset_watermark(extract_payload(&stripped).as_str()) {
        return String::new();
    }
    if stripped.to_ascii_uppercase().starts_with("URL-REGEX,") {
        return normalize_url_regex_rule(&stripped).unwrap_or_default();
    }
    if stripped.starts_with("DOMAIN") && stripped.contains(",no-resolve") {
        stripped.replace(",no-resolve", "")
    } else {
        stripped
    }
}

fn normalize_url_regex_rule(line: &str) -> Option<String> {
    let raw = line.split_once(',')?.1.trim();
    if let Some(value) = raw.strip_prefix("\"\"") {
        let body = value.split_once("\",").map_or(value, |(body, _)| body);
        return Some(format!("URL-REGEX,{}", body));
    }
    if let Some(quoted) = raw.strip_prefix('"') {
        let end = quoted.find('"')?;
        return Some(format!("URL-REGEX,{}", &quoted[..end]));
    }
    Some(format!("URL-REGEX,{}", raw.split(',').next()?.trim()))
}

fn collect_ruleset_dirs(root: &Path) -> Result<Vec<PathBuf>, String> {
    let mut dirs = vec![root.to_path_buf()];
    let entries =
        fs::read_dir(root).map_err(|error| format!("cannot list {}: {error}", root.display()))?;
    for entry in entries {
        let entry =
            entry.map_err(|error| format!("cannot read {} entry: {error}", root.display()))?;
        let file_type = entry
            .file_type()
            .map_err(|error| format!("cannot inspect {}: {error}", entry.path().display()))?;
        if file_type.is_dir() && entry.file_name() != "github" {
            dirs.extend(collect_ruleset_dirs(&entry.path())?);
        }
    }
    Ok(dirs)
}

fn extract_payload(rule: &str) -> String {
    if !rule.contains(',') {
        return String::new();
    }
    let parts: Vec<&str> = rule.splitn(3, ',').collect();
    if parts.len() >= 2 {
        parts[1].trim().to_lowercase()
    } else {
        String::new()
    }
}

fn extract_type(rule: &str) -> String {
    let parts: Vec<&str> = rule.splitn(2, ',').collect();
    parts[0].trim().to_uppercase()
}

fn prefer_rule(current: &str, candidate: &str) -> String {
    // Equal payloads are not equal coverage: retain the union of domain scopes.
    let coverage_rank = |kind: &str| match kind {
        "DOMAIN-KEYWORD" => -3,
        "DOMAIN-SUFFIX" => -2,
        "DOMAIN" => -1,
        _ => get_rank(kind),
    };
    let current_rank = coverage_rank(&extract_type(current));
    let candidate_rank = coverage_rank(&extract_type(candidate));
    if candidate_rank < current_rank || candidate_rank == current_rank && candidate < current {
        candidate.to_string()
    } else {
        current.to_string()
    }
}

fn is_proxyish_domain(rule: &str) -> bool {
    let payload = extract_payload(rule);
    if payload.is_empty() {
        return false;
    }
    let rtype = extract_type(rule);
    let valid_types = [
        "DOMAIN",
        "DOMAIN-SUFFIX",
        "DOMAIN-KEYWORD",
        "DOMAIN-WILDCARD",
        "DOMAIN-REGEX",
    ];
    if !valid_types.contains(&rtype.as_str()) {
        return false;
    }
    MANDATORY_PROXY_KEYWORDS.iter().any(|&kw| {
        // A domain such as t.co is not a substring hint (e.g. 800best.com.cn).
        if kw.contains('.') {
            payload == kw || payload.strip_suffix(kw).is_some_and(|p| p.ends_with('.'))
        } else {
            payload.contains(kw)
        }
    })
}

fn is_cn_tld(rule: &str) -> bool {
    let payload = extract_payload(rule);
    if payload.is_empty() {
        return false;
    }
    let rtype = extract_type(rule);
    if rtype != "DOMAIN" && rtype != "DOMAIN-SUFFIX" {
        return false;
    }
    payload == "cn" || payload.ends_with(".cn")
}

fn iter_domain_parents(payload: &str) -> Vec<String> {
    let parts: Vec<&str> = payload.split('.').collect();
    if parts.len() < 2 {
        return vec![payload.to_string()];
    }
    let mut res = Vec::new();
    for i in 0..(parts.len() - 1) {
        res.push(parts[i..].join("."));
    }
    res
}

#[derive(Eq, PartialEq)]
struct SortedRuleItem {
    payload: String,
    rule: String,
    sort_key_0: i32,
    sort_key_1: usize,
    sort_key_2: usize,
    sort_key_3: i32,
}

impl Ord for SortedRuleItem {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.sort_key_0
            .cmp(&other.sort_key_0)
            .then_with(|| self.sort_key_1.cmp(&other.sort_key_1))
            .then_with(|| self.sort_key_2.cmp(&other.sort_key_2))
            .then_with(|| self.sort_key_3.cmp(&other.sort_key_3))
            .then_with(|| self.payload.cmp(&other.payload))
            .then_with(|| self.rule.cmp(&other.rule))
    }
}

impl PartialOrd for SortedRuleItem {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

fn get_sorted_rules(rules: &HashMap<String, String>) -> Vec<String> {
    let mut items = Vec::new();
    for (payload, rule) in rules {
        let rule_type = extract_type(rule);
        let rank = get_rank(&rule_type);
        if is_semantic_type(&rule_type) {
            items.push(SortedRuleItem {
                payload: payload.clone(),
                rule: rule.clone(),
                sort_key_0: 0,
                sort_key_1: payload.matches('.').count(),
                sort_key_2: payload.len(),
                sort_key_3: rank,
            });
        } else {
            items.push(SortedRuleItem {
                payload: payload.clone(),
                rule: rule.clone(),
                sort_key_0: 1,
                sort_key_1: rank as usize,
                sort_key_2: 0,
                sort_key_3: 0,
            });
        }
    }
    items.sort();
    items.into_iter().map(|item| item.rule).collect()
}

fn load_list(filepath: &Path) -> Result<HashMap<String, String>, String> {
    let mut rules: HashMap<String, String> = HashMap::new();
    let content = fs::read_to_string(filepath)
        .map_err(|error| format!("cannot read {}: {error}", filepath.display()))?;
    for raw_line in content.lines() {
        let line = clean_rule(raw_line);
        if line.is_empty() || !is_valid_rule(&line) {
            continue;
        }
        let payload = extract_payload(&line);
        if payload.is_empty() {
            continue;
        }
        rules
            .entry(payload)
            .and_modify(|existing| *existing = prefer_rule(existing, &line))
            .or_insert(line);
    }
    Ok(rules)
}

fn write_list(filepath: &Path, rules: &HashMap<String, String>) -> Result<(), String> {
    if rules.is_empty() {
        return match fs::remove_file(filepath) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(format!(
                "cannot remove empty cleaned ruleset {}: {error}",
                filepath.display()
            )),
        };
    }
    let sorted_rules = get_sorted_rules(rules);
    let mut existing_header = Vec::new();

    let content = match fs::read_to_string(filepath) {
        Ok(content) => content,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(format!("cannot read {}: {error}", filepath.display())),
    };
    for line in content.lines() {
        if line.trim().starts_with('#') || line.trim().is_empty() {
            existing_header.push(line.to_string());
        } else {
            break;
        }
    }

    let mut out_lines = Vec::new();
    if !existing_header.is_empty() {
        for line in existing_header {
            if HEADER_RE.is_match(&line) {
                let key = line.split(':').next().unwrap_or(&line);
                out_lines.push(format!("{}: {}\n", key, sorted_rules.len()));
            } else {
                out_lines.push(format!("{}\n", line));
            }
        }
        if let Some(last) = out_lines.last()
            && !last.trim().is_empty()
        {
            out_lines.push("\n".to_string());
        }
    } else {
        let file_name = filepath.file_name().unwrap_or_default().to_string_lossy();
        out_lines.push(format!("# Ruleset: {}\n", file_name));
        out_lines.push("# Cleaned by smart_cleanup.rs via Rust FFI\n\n".to_string());
    }

    for rule in sorted_rules {
        out_lines.push(format!("{}\n", rule));
    }

    let final_content = out_lines.join("");
    if crate::safe_write_file_internal(filepath, &final_content, true) {
        Ok(())
    } else {
        Err(format!(
            "cannot write cleaned ruleset {}",
            filepath.display()
        ))
    }
}

pub fn run_cleanup(root_dir: &str) -> Result<HashMap<String, i32>, String> {
    let root = Path::new(root_dir);
    let ruleset_dirs = collect_ruleset_dirs(&root.join("rulesets").join("RULE-SET"))?;

    let exempt_filenames: HashSet<&str> = [
        "HTTPDNS_Hijack.list",
        "reject-drop.list",
        "reject-no-drop.list",
        "AdBlock.list",
        // Subscription unions are rebuilt from cleaned leaf categories later.
        "JP.list",
        "JP_ip.list",
        "HK.list",
        "HK_ip.list",
        "MO.list",
        "MO_ip.list",
        "TW.list",
        "TW_ip.list",
        "Crypto.list",
        "Crypto_ip.list",
        "Profile_Exceptions.list",
        "Profile_Exceptions_ip.list",
        "Pixiv.list",
        "Pixiv_ip.list",
        // Retired owners are discarded by the ownership pass, not deduplication inputs.
        "Microsoft.list",
        "Microsoft_ip.list",
        "GitHub.list",
        "GitHub_ip.list",
    ]
    .iter()
    .cloned()
    .collect();

    let mut file_content = HashMap::new();
    let mut file_paths = HashMap::new();
    let mut adblock_matchers = HashSet::new();
    let adblock_dir = root.join("rulesets").join("AdBlock");
    let frozen = crate::promax::compatibility_shards(root)?;
    let mut reject_lists = Vec::new();
    let entries = fs::read_dir(&adblock_dir)
        .map_err(|error| format!("cannot list {}: {error}", adblock_dir.display()))?;
    for entry in entries {
        let entry = entry
            .map_err(|error| format!("cannot read {} entry: {error}", adblock_dir.display()))?;
        let file_type = entry
            .file_type()
            .map_err(|error| format!("cannot inspect {}: {error}", entry.path().display()))?;
        let path = entry.path();
        if frozen.contains(&path) {
            continue;
        }
        let filename = entry.file_name();
        let filename = filename.to_string_lossy();
        if file_type.is_file()
            && matches!(
                filename.as_ref(),
                "reject-drop.list" | "reject-no-drop.list"
            )
        {
            let rules = load_list(&path)?;
            reject_lists.push((path, rules));
        } else if file_type.is_file()
            && filename.ends_with(".list")
            && ADBLOCK_ONLY_PREFIXES
                .iter()
                .any(|prefix| filename.starts_with(prefix))
        {
            adblock_matchers.extend(
                load_list(&path)?
                    .into_iter()
                    .map(|(payload, rule)| (extract_type(&rule), payload)),
            );
        }
    }
    let mut stats = HashMap::new();

    stats.insert("files".to_string(), 0);
    stats.insert("within_file_dedup".to_string(), 0);
    stats.insert("moved_direct_to_proxy".to_string(), 0);
    stats.insert("moved_proxy_to_direct".to_string(), 0);
    stats.insert("nsfw_purged_from_social".to_string(), 0);
    stats.insert("cross_file_removed".to_string(), 0);
    stats.insert("semantic_cover_removed".to_string(), 0);
    stats.insert("direct_proxyish_remaining".to_string(), 0);
    stats.insert("globalproxy_cn_remaining".to_string(), 0);

    // 1. Load lists
    for dir in &ruleset_dirs {
        let entries =
            fs::read_dir(dir).map_err(|error| format!("cannot list {}: {error}", dir.display()))?;
        let mut filenames = Vec::new();
        for entry in entries {
            let entry =
                entry.map_err(|error| format!("cannot read {} entry: {error}", dir.display()))?;
            let file_type = entry
                .file_type()
                .map_err(|error| format!("cannot inspect {}: {error}", entry.path().display()))?;
            if file_type.is_file() {
                let name = entry.file_name();
                let name_str = name.to_string_lossy();
                if name_str.ends_with(".list") {
                    filenames.push(name_str.into_owned());
                }
            }
        }
        filenames.sort();

        for filename in filenames {
            if exempt_filenames.contains(filename.as_str()) || filename.ends_with("_extra.list") {
                continue;
            }
            let filepath = dir.join(&filename);
            let raw_unique = load_list(&filepath)?;
            file_content.insert(filename.clone(), raw_unique);
            file_paths.insert(filename.clone(), filepath);
        }
    }
    stats.insert("files".to_string(), file_content.len() as i32);

    // 2. Rebalance generic rules
    let mut direct = file_content.remove("Direct.list").unwrap_or_default();
    let mut proxy = file_content.remove("GlobalProxy.list").unwrap_or_default();

    let mut moved_direct_to_proxy = 0;
    let direct_keys: Vec<String> = direct.keys().cloned().collect();
    for payload in direct_keys {
        if let Some(rule) = direct.get(&payload)
            && is_proxyish_domain(rule)
        {
            proxy.insert(payload.clone(), rule.clone());
            direct.remove(&payload);
            moved_direct_to_proxy += 1;
        }
    }
    stats.insert("moved_direct_to_proxy".to_string(), moved_direct_to_proxy);

    let mut moved_proxy_to_direct = 0;
    let proxy_keys: Vec<String> = proxy.keys().cloned().collect();
    for payload in proxy_keys {
        if let Some(rule) = proxy.get(&payload)
            && is_cn_tld(rule)
            && !is_proxyish_domain(rule)
        {
            direct.insert(payload.clone(), rule.clone());
            proxy.remove(&payload);
            moved_proxy_to_direct += 1;
        }
    }
    stats.insert("moved_proxy_to_direct".to_string(), moved_proxy_to_direct);

    file_content.insert("Direct.list".to_string(), direct);
    file_content.insert("GlobalProxy.list".to_string(), proxy);

    // 3. Purge NSFW from social
    let mut nsfw_purged = 0;
    if let Some(social) = file_content.get_mut("SocialMedia.list") {
        let social_keys: Vec<String> = social.keys().cloned().collect();
        for payload in social_keys {
            for kw in NSFW_CONTAMINATION_KEYWORDS {
                if payload.contains(kw) {
                    social.remove(&payload);
                    nsfw_purged += 1;
                    break;
                }
            }
        }
    }
    stats.insert("nsfw_purged_from_social".to_string(), nsfw_purged);

    // 4. Deduplicate by priority
    let mut all_lists: Vec<String> = file_content.keys().cloned().collect();
    all_lists.sort();

    let fallback_rulesets: HashSet<&str> = [
        "Direct.list",
        "Direct_ip.list",
        "GlobalProxy.list",
        "GlobalProxy_ip.list",
    ]
    .iter()
    .cloned()
    .collect();

    let mut fallback_files = Vec::new();
    let mut specific_files = Vec::new();
    for f in &all_lists {
        if fallback_rulesets.contains(f.as_str()) {
            fallback_files.push(f.clone());
        } else {
            specific_files.push(f.clone());
        }
    }

    let mut expanded_specific = Vec::new();
    let mut seen_specific = HashSet::new();
    let order = PRIORITY_ORDER
        .iter()
        .chain(REGIONAL_SERVICES)
        .chain(REGIONAL_INPUTS)
        .chain(BROAD_FEEDS);
    for p in order.clone() {
        let is_fb_prefix = fallback_rulesets.iter().any(|fb| fb.starts_with(p));
        if is_fb_prefix {
            continue;
        }
        for filename in &specific_files {
            if filename.starts_with(p) && !seen_specific.contains(filename) {
                expanded_specific.push(filename.clone());
                seen_specific.insert(filename.clone());
            }
        }
    }
    let mut remaining_specific = Vec::new();
    for f in &specific_files {
        if !seen_specific.contains(f) {
            remaining_specific.push(f.clone());
        }
    }
    let mut final_specific = expanded_specific;
    final_specific.extend(remaining_specific);

    let mut expanded_fallback = Vec::new();
    let mut seen_fallback = HashSet::new();
    for p in order {
        for filename in &fallback_files {
            if filename.starts_with(p) && !seen_fallback.contains(filename) {
                expanded_fallback.push(filename.clone());
                seen_fallback.insert(filename.clone());
            }
        }
    }
    let mut remaining_fallback = Vec::new();
    for f in &fallback_files {
        if !seen_fallback.contains(f) {
            remaining_fallback.push(f.clone());
        }
    }
    let mut final_fallback = expanded_fallback;
    final_fallback.extend(remaining_fallback);

    let mut priority = final_specific;
    priority.extend(final_fallback);

    let mut effective_semantic_coverage = HashSet::new();
    for p in SEMANTIC_COVERAGE_RULESETS
        .iter()
        .chain(REGIONAL_SERVICES)
        .chain(REGIONAL_INPUTS)
    {
        for filename in &all_lists {
            if filename.starts_with(p) {
                effective_semantic_coverage.insert(filename.clone());
            }
        }
    }

    let mut seen_payloads = HashSet::new();
    let mut seen_covering_suffixes = HashSet::new();
    let mut cross_file_removed = 0;
    let mut semantic_cover_removed = 0;

    for filename in &priority {
        if let Some(rules) = file_content.get_mut(filename) {
            let mut kept = HashMap::new();
            let mut sorted_keys: Vec<String> = rules.keys().cloned().collect();
            sorted_keys.sort();

            for payload in sorted_keys {
                if let Some(rule) = rules.get(&payload) {
                    let is_adblock_prefix = ADBLOCK_ONLY_PREFIXES
                        .iter()
                        .any(|pfx| filename.starts_with(pfx));
                    let rule_type = extract_type(rule);
                    if !is_adblock_prefix
                        && (adblock_matchers.contains(&(rule_type.clone(), payload.clone()))
                            || rule_type == "DOMAIN"
                                && adblock_matchers
                                    .contains(&("DOMAIN-SUFFIX".to_string(), payload.clone())))
                    {
                        semantic_cover_removed += 1;
                        continue;
                    }

                    if seen_payloads.contains(&(rule_type.clone(), payload.clone())) {
                        cross_file_removed += 1;
                        continue;
                    }

                    if is_semantic_type(&rule_type) {
                        let mut covered = false;
                        for parent in iter_domain_parents(&payload) {
                            if seen_covering_suffixes.contains(&parent) {
                                covered = true;
                                break;
                            }
                        }
                        if covered {
                            semantic_cover_removed += 1;
                            continue;
                        }
                    }

                    seen_payloads.insert((rule_type.clone(), payload.clone()));
                    kept.insert(payload.clone(), rule.clone());
                    if effective_semantic_coverage.contains(filename)
                        && rule_type == "DOMAIN-SUFFIX"
                    {
                        seen_covering_suffixes.insert(payload);
                    }
                }
            }
            *rules = kept;
        }
    }

    stats.insert("cross_file_removed".to_string(), cross_file_removed);
    stats.insert("semantic_cover_removed".to_string(), semantic_cover_removed);

    // 5. Audit
    let mut direct_proxyish_remaining = 0;
    if let Some(direct) = file_content.get("Direct.list") {
        for rule in direct.values() {
            if is_proxyish_domain(rule) {
                direct_proxyish_remaining += 1;
            }
        }
    }
    stats.insert(
        "direct_proxyish_remaining".to_string(),
        direct_proxyish_remaining,
    );

    let mut globalproxy_cn_remaining = 0;
    if let Some(proxy) = file_content.get("GlobalProxy.list") {
        for rule in proxy.values() {
            if is_cn_tld(rule) && !is_proxyish_domain(rule) {
                globalproxy_cn_remaining += 1;
            }
        }
    }
    stats.insert(
        "globalproxy_cn_remaining".to_string(),
        globalproxy_cn_remaining,
    );

    // 6. Save
    for (path, rules) in &reject_lists {
        write_list(path, rules)?;
    }
    for (filename, rules) in &file_content {
        if let Some(filepath) = file_paths.get(filename) {
            write_list(filepath, rules)?;
        }
    }

    Ok(stats)
}

#[derive(Clone, Debug)]
pub struct ModuleSectionPub {
    pub name: String,
    pub lines: Vec<String>,
}

static AD_SCRIPT_MARKERS: &[&str] = &[
    "adblock",
    "/adblock/",
    ".adblock.",
    "anti-ad",
    "blockad",
    "remove_ads",
    "remove-ads",
    "_remove_",
    "/remove",
    "去广告",
    "/ads/",
    "advertising",
    "reject",
    "spam",
    "tracking",
    "xwebads",
    "adultraplus",
    "allinone",
    "mock",
    "bilibili.helper",
    "helper.v2.js",
    "camoufox",
    "rednote",
    "redpaper",
    "weibo_ads",
    "weibo_main",
    "wool_scripts",
    "kelee.one/resource/javascript",
    "proxyrules/main/script",
    "ithome_remove",
    "zhihu_remove",
    "amap_remove",
    "cainiao_remove",
    "taobao_remove",
    "jd_remove",
    "spotify_remove",
    "bilicomic_remove",
];

static AD_ENTRY_NAME_MARKERS: &[&str] = &[
    "去广告",
    "adblock",
    "anti-ad",
    "xwebads",
    "移除",
    "精简",
    "推广",
    "开屏",
    "净化",
    "广告",
    "killad",
    "mock",
];

static ENHANCE_SCRIPT_MARKERS: &[&str] = &[
    "/enhanced/",
    ".enhanced.",
    "/enhance/",
    "biliuniverse/enhanced",
    "/global/",
    ".global.",
    "biliuniverse/global",
    "/redirect/",
    ".redirect.",
    "unlock",
    "解锁",
    "unblock",
    "vip",
    "premium",
    "crack",
    "破解",
    "camscanner.js",
    "external_links_unlock",
    "weixin_external",
    "1080p",
    "bilibili_json.js",
    "dualsubs",
    "iringo",
    "weatherkit",
    "zheye",
    "哲也",
    "translation",
    "翻译",
    "nsfw",
    "region",
    "intl",
    "bypass",
    "绕过",
    "pip",
    "画中画",
    "optimize",
    "功能增强",
];

static ENHANCE_NAME_PREFIXES: &[&str] = &[
    "bilibili.enhanced",
    "bilibili.global",
    "bilibili.redirect",
    "youtube.enhance",
    "wechat_enhance",
    "iringo.",
    "dualsubs",
];

static AD_NAME_PREFIXES: &[&str] = &[
    "bilibili.adblock",
    "adblock",
    "去广告",
    "xwebads",
    "anti-ad",
];

static REJECT_POLICIES: Lazy<HashSet<&'static str>> = Lazy::new(|| {
    let mut s = HashSet::new();
    s.insert("REJECT");
    s.insert("REJECT-DROP");
    s.insert("REJECT-NO-DROP");
    s.insert("REJECT-TINYGIF");
    s.insert("REJECT-IMG");
    s
});

static PURE_AD_MODULE_NAME_TOKENS: &[&str] = &[
    "去广告",
    "adblock",
    "anti-ad",
    "xwebads",
    "adultraplus",
    "allinone",
    "all-in-one",
    "rednote",
    "redpaper",
    "微博去广告",
    "remove_ads",
];

static SCRIPT_PATH_RE_STR: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)script-path\s*=\s*([^,\s]+)").unwrap());
static SCRIPT_NAME_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)\bname\s*=\s*([^,\s]+)").unwrap());
static SCRIPT_LABEL_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^(.+?)\s*=\s*type=").unwrap());
static SCRIPT_PATH_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)\bscript-path\s*=\s*([^,\s]+)").unwrap());
static SCRIPT_PATTERN_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)\bpattern\s*=\s*([^,]+)").unwrap());
static SECTION_HEADER_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\[([^\]]+)\]\s*$").unwrap());
static BODY_REWRITE_JQ_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^(http-(?:request|response)-jq)\s+(\S+)\s+'([^']+)'$").unwrap());

fn script_path(line: &str) -> String {
    if let Some(m) = SCRIPT_PATH_RE_STR.captures(line) {
        return m[1].to_lowercase();
    }
    String::new()
}

fn entry_name(line: &str) -> String {
    if !line.contains('=') {
        return String::new();
    }
    let parts: Vec<&str> = line.splitn(2, '=').collect();
    parts[0].trim().to_lowercase()
}

fn contains_any(s: &str, markers: &[&str]) -> bool {
    for &m in markers {
        if s.contains(m) {
            return true;
        }
    }
    false
}

pub fn source_is_pure_ad_module_pub(source_path: &str) -> bool {
    if source_path.is_empty() {
        return false;
    }
    let filename = Path::new(source_path)
        .file_name()
        .map(|f| f.to_string_lossy().to_string())
        .unwrap_or_default();
    let low = filename.to_lowercase();
    contains_any(&low, PURE_AD_MODULE_NAME_TOKENS)
}

fn script_is_ad(name: &str, spath: &str) -> bool {
    if contains_any(name, AD_NAME_PREFIXES) || contains_any(name, AD_ENTRY_NAME_MARKERS) {
        if contains_any(name, &["解锁", "unlock", "vip", "premium", "破解", "crack"]) {
            return false;
        }
        return true;
    }
    if contains_any(spath, AD_SCRIPT_MARKERS) {
        return true;
    }
    if name.contains("helper") && name.contains("bili") {
        return true;
    }
    false
}

fn script_is_enhance(name: &str, spath: &str) -> bool {
    if contains_any(name, ENHANCE_NAME_PREFIXES) || contains_any(spath, ENHANCE_SCRIPT_MARKERS) {
        return true;
    }
    if contains_any(name, &["解锁", "unlock", "vip", "premium", "破解", "crack"]) {
        return true;
    }
    false
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LineVerdict {
    Ad,
    Enhance,
    Neutral,
}

pub fn classify_promax_line_pub(line: &str, section: &str, source_path: &str) -> LineVerdict {
    let stripped = line.trim();
    if stripped.is_empty() || stripped.starts_with('#') {
        return LineVerdict::Neutral;
    }

    let low = stripped.to_lowercase();
    let sec = section.trim().to_lowercase();
    let pure_ad_source = source_is_pure_ad_module_pub(source_path);

    if sec == "mitm" {
        if !low.contains("hostname") {
            return LineVerdict::Neutral;
        }
        if contains_any(&low, &["unlock", "解锁", "camscanner", "intsig.net"]) {
            return LineVerdict::Enhance;
        }
        return LineVerdict::Neutral;
    }

    if sec == "general" || sec == "header rewrite" {
        return LineVerdict::Enhance;
    }

    let name = entry_name(stripped);
    let spath = script_path(stripped);

    if sec == "script" || low.contains("script-path=") {
        if script_is_enhance(&name, &spath) {
            return LineVerdict::Enhance;
        }
        if script_is_ad(&name, &spath) {
            return LineVerdict::Ad;
        }
        if pure_ad_source {
            return LineVerdict::Ad;
        }
        return LineVerdict::Enhance;
    }

    if sec == "url rewrite"
        || (stripped.starts_with('^') && (low.contains(" reject") || low.contains(" _ reject")))
    {
        if low.contains(" reject") || low.contains(" _ reject") {
            return LineVerdict::Ad;
        }
        return LineVerdict::Enhance;
    }

    if sec == "map local" || sec == "body rewrite" || sec == "maplocal" {
        if low.contains("http-response-jq") || low.contains("http-request-jq") {
            if contains_any(&low, ENHANCE_SCRIPT_MARKERS) {
                return LineVerdict::Enhance;
            }
            return LineVerdict::Ad;
        }
        if stripped.starts_with("http-response ") || stripped.starts_with("http-request ") {
            return LineVerdict::Ad;
        }
        if stripped.starts_with('^')
            && (low.contains("data-type=")
                || low.contains("data=\"{}\"")
                || low.contains("data='{}'"))
        {
            return LineVerdict::Ad;
        }
        if contains_any(
            &low,
            &["广告", "adcard", "splash", "deliver", "flash", "e-commerce"],
        ) {
            return LineVerdict::Ad;
        }
        if low.contains("data=\"{}\"") || low.contains("data='{}'") {
            return LineVerdict::Ad;
        }
        if low.contains("del(.data.payment)") || (low.contains("payment") && low.contains("del(")) {
            return LineVerdict::Ad;
        }
        if pure_ad_source && stripped.starts_with('^') {
            return LineVerdict::Ad;
        }
        return LineVerdict::Neutral;
    }

    let first = stripped.split(',').next().unwrap_or_default().trim();
    let is_rule_type = [
        "DOMAIN",
        "DOMAIN-SUFFIX",
        "DOMAIN-KEYWORD",
        "DOMAIN-REGEX",
        "DOMAIN-WILDCARD",
        "URL-REGEX",
        "IP-CIDR",
        "IP-CIDR6",
        "USER-AGENT",
        "PROCESS-NAME",
        "DEST-PORT",
    ]
    .iter()
    .any(|rule_type| first.eq_ignore_ascii_case(rule_type));
    if sec == "rule" || is_rule_type {
        let policy = stripped.rsplit(',').next().unwrap_or_default().trim();
        if REJECT_POLICIES
            .iter()
            .any(|reject_policy| policy.eq_ignore_ascii_case(reject_policy))
        {
            if contains_any(&low, &["unlock", "解锁", "vip", "premium", "crack"]) {
                return LineVerdict::Enhance;
            }
            return LineVerdict::Ad;
        }
        if is_rule_type {
            if contains_any(&low, &["unlock", "解锁", "vip", "premium", "crack"]) {
                return LineVerdict::Enhance;
            }
            return LineVerdict::Ad;
        }
        return LineVerdict::Enhance;
    }

    if contains_any(&low, ENHANCE_SCRIPT_MARKERS) {
        return LineVerdict::Enhance;
    }
    if contains_any(&low, AD_SCRIPT_MARKERS) {
        return LineVerdict::Ad;
    }
    LineVerdict::Neutral
}

pub fn should_keep_promax_line_pub(line: &str, section: &str, source_path: &str) -> bool {
    let verdict = classify_promax_line_pub(line, section, source_path);
    if verdict == LineVerdict::Ad {
        return true;
    }
    if verdict == LineVerdict::Enhance {
        return false;
    }
    let sec = section.trim().to_lowercase();
    sec == "mitm" && line.to_lowercase().contains("hostname")
}

pub fn module_ingest_mode_pub(path: &str, text: &str) -> &'static str {
    let filename = Path::new(path)
        .file_name()
        .map(|f| f.to_string_lossy().to_string())
        .unwrap_or_default();
    let name = filename.to_lowercase();
    if (name.contains("解锁") || name.contains("unlock"))
        && !contains_any(&name, &["去广告", "adblock", "anti-ad"])
    {
        return "skip";
    }

    let mut ad_lines = 0;
    let mut enhance_lines = 0;
    let mut current_section = String::new();

    for line in text.lines() {
        let stripped = line.trim();
        if stripped.starts_with('[') && stripped.ends_with(']') {
            current_section = stripped[1..stripped.len() - 1].to_string();
            continue;
        }
        if stripped.is_empty() || stripped.starts_with('#') {
            continue;
        }
        let v = classify_promax_line_pub(stripped, &current_section, path);
        if v == LineVerdict::Ad {
            ad_lines += 1;
        } else if v == LineVerdict::Enhance {
            enhance_lines += 1;
        }
    }

    if ad_lines == 0 {
        return "skip";
    }
    if enhance_lines > 0 {
        return "split";
    }
    "full"
}

pub fn dedupe_key_pub(section: &str, line: &str) -> String {
    let stripped = line.trim();
    if stripped.is_empty() || stripped.starts_with('#') {
        return String::new();
    }
    if section == "Script" {
        if let Some(caps) = SCRIPT_LABEL_RE.captures(stripped) {
            return format!("script:label:{}", caps[1].trim().to_ascii_lowercase());
        }
        if let Some(caps) = SCRIPT_NAME_RE.captures(stripped) {
            return format!("script:name:{}", &caps[1]);
        }
        let path_opt = SCRIPT_PATH_RE.captures(stripped).map(|c| c[1].to_string());
        let pattern_opt = SCRIPT_PATTERN_RE
            .captures(stripped)
            .map(|c| c[1].trim().to_string());
        if let (Some(path), Some(pattern)) = (path_opt, pattern_opt) {
            return format!("script:{}:{}", path, pattern);
        }
        if let Some(caps) = SCRIPT_PATH_RE.captures(stripped) {
            return format!("script:{}", &caps[1]);
        }
        return format!("script:{}", stripped);
    }
    if section == "URL Rewrite" {
        return format!(
            "rewrite:{}",
            functional_matcher_key_pub(section, stripped).unwrap_or_else(|| stripped.to_owned())
        );
    }
    if section == "Map Local" {
        return format!(
            "maplocal:{}",
            functional_matcher_key_pub(section, stripped).unwrap_or_else(|| stripped.to_owned())
        );
    }
    if section == "Body Rewrite" {
        return format!("body:{}", stripped);
    }
    if section == "Rewrite"
        && let Some(matcher) = functional_matcher_key_pub(section, stripped)
    {
        return format!("rewrite:{matcher}");
    }
    if section == "Header Rewrite" {
        return format!("header:{}", stripped);
    }
    if section == "Rule" {
        return format!("rule:{}", stripped);
    }
    if section == "MITM" {
        let re = Regex::new(r"(?i)^hostname\s*=\s*(%APPEND%\s*)?").unwrap();
        let hosts = re.replace_all(stripped, "");
        return format!("mitm:{}", hosts.trim());
    }
    format!("{}:{}", section, stripped)
}

pub fn functional_matcher_key_pub(section: &str, line: &str) -> Option<String> {
    if section == "Map Local" {
        return crate::rewrite_syntax::map_local::fields(line)
            .ok()
            .and_then(|fields| fields.into_iter().next());
    }
    if section == "Body Rewrite" {
        return crate::rewrite_syntax::BodyRewrite::parse_source(line)
            .ok()
            .map(|entry| entry.pattern().to_owned());
    }
    if matches!(section, "Header Rewrite" | "URL Rewrite") {
        let fields = crate::rewrite_syntax::parse_source(line).ok()?;
        let index = usize::from(
            section == "Header Rewrite"
                && fields.first().is_some_and(|field| {
                    matches!(field.as_str(), "http-request" | "http-response")
                }),
        );
        return fields.get(index).cloned();
    }
    let mut fields = line.split_whitespace();
    let first = fields.next()?;
    let matcher = match section {
        "Rewrite"
            if first.eq_ignore_ascii_case("http-request")
                || first.eq_ignore_ascii_case("http-response") =>
        {
            return fields.next().map(|matcher| format!("{first}:{matcher}"));
        }
        "Rewrite" => first,
        _ => return None,
    };
    Some(matcher.trim_matches(['\'', '"']).to_string())
}

fn merge_body_rewrite_jq(lines: &[String]) -> Vec<String> {
    let mut output = Vec::new();
    let mut groups: HashMap<String, (usize, Vec<String>)> = HashMap::new();
    for line in lines {
        let stripped = line.trim();
        let Some(captures) = BODY_REWRITE_JQ_RE.captures(stripped) else {
            output.push(line.clone());
            continue;
        };
        let operation = captures[1].to_string();
        let matcher = captures[2].to_string();
        let expression = captures[3].to_string();
        let key = format!("{}:{}", operation.to_ascii_lowercase(), matcher);
        if let Some((index, expressions)) = groups.get_mut(&key) {
            expressions.push(expression);
            output[*index] = format!(
                "{operation} {matcher} '{}'",
                expressions
                    .iter()
                    .map(|expression| format!("({expression})"))
                    .collect::<Vec<_>>()
                    .join(" | ")
            );
        } else {
            let index = output.len();
            output.push(stripped.to_string());
            groups.insert(key, (index, vec![expression]));
        }
    }
    output
}

pub fn script_matcher_key_pub(line: &str) -> Option<String> {
    let (label, parameters) = line.split_once('=')?;
    if label.trim().is_empty() || label.trim_start().starts_with('#') {
        return None;
    }
    let fields = split_script_parameters(parameters);
    let parameter = |name: &str| {
        fields.iter().find_map(|field| {
            let (key, value) = field.split_once('=')?;
            key.trim().eq_ignore_ascii_case(name).then(|| value.trim())
        })
    };
    let script_type = parameter("type")?.to_ascii_lowercase();
    if !matches!(script_type.as_str(), "http-request" | "http-response") {
        return None;
    }
    let pattern = parameter("pattern")?;
    let pattern = pattern
        .strip_prefix('"')
        .and_then(|pattern| pattern.strip_suffix('"'))
        .or_else(|| {
            pattern
                .strip_prefix('\'')
                .and_then(|pattern| pattern.strip_suffix('\''))
        })
        .unwrap_or(pattern);
    (!pattern.is_empty()).then(|| format!("script:matcher:{script_type}:{pattern}"))
}

pub fn dedupe_section_lines_pub(section: &str, lines: &[String]) -> Vec<String> {
    let normalized: Vec<String> = lines
        .iter()
        .map(|line| {
            if line.trim().is_empty() || line.trim_start().starts_with('#') {
                line.clone()
            } else {
                crate::rewrite_syntax::normalize_section_line(section, line)
                    .unwrap_or_else(|_| line.clone())
            }
        })
        .collect();
    let lines = &normalized;
    let merged_body_lines = (section == "Body Rewrite").then(|| merge_body_rewrite_jq(lines));
    let lines = merged_body_lines.as_deref().unwrap_or(lines);
    let mut seen = HashSet::new();
    let mut seen_script_matchers = HashSet::new();
    let mut result: Vec<String> = Vec::new();
    for line in lines {
        let stripped = line.trim();
        if stripped.is_empty() {
            if !result.is_empty() && !result.last().unwrap().is_empty() {
                result.push(String::new());
            }
            continue;
        }
        if stripped.starts_with('#') {
            result.push(stripped.to_string());
            continue;
        }
        if section == "Script"
            && let Some(key) = script_matcher_key_pub(stripped)
            && !seen_script_matchers.insert(key)
        {
            continue;
        }
        let key = dedupe_key_pub(section, line);
        if key.is_empty() || !seen.insert(key) {
            continue;
        }
        result.push(stripped.to_string());
    }

    if ["Script", "Host", "MITM", "General"].contains(&section) {
        #[derive(Clone)]
        struct ParsedLine {
            raw: String,
            left: String,
            right: String,
        }
        let mut parsed = Vec::new();
        let mut max_len = 0;
        for r in &result {
            if r.starts_with('#') {
                parsed.push(ParsedLine {
                    raw: r.clone(),
                    left: String::new(),
                    right: String::new(),
                });
                continue;
            }
            let parts: Vec<&str> = r.splitn(2, '=').collect();
            if parts.len() == 2 {
                let left = parts[0].trim().to_string();
                let right = parts[1].trim().to_string();
                if left.len() < 60 && left.len() > max_len {
                    max_len = left.len();
                }
                parsed.push(ParsedLine {
                    raw: r.clone(),
                    left,
                    right,
                });
            } else {
                parsed.push(ParsedLine {
                    raw: r.clone(),
                    left: String::new(),
                    right: String::new(),
                });
            }
        }
        let mut aligned_result = Vec::new();
        for p in parsed {
            if !p.left.is_empty() && !p.right.is_empty() && p.left.len() <= 60 {
                aligned_result.push(format!("{:<width$} = {}", p.left, p.right, width = max_len));
            } else {
                aligned_result.push(p.raw);
            }
        }
        return aligned_result;
    }
    result
}

static HEADER_KEYS_ORDER: &[&str] = &[
    "name",
    "desc",
    "author",
    "icon",
    "category",
    "tag",
    "date",
    "arguments",
    "arguments-desc",
    "system-proxy",
    "ability",
    "update-interval",
];

pub fn format_header_pub(meta: &HashMap<String, String>) -> Vec<String> {
    let mut lines = Vec::new();
    let mut used = HashSet::new();
    for &key in HEADER_KEYS_ORDER {
        if let Some(val) = meta.get(key) {
            lines.push(format!("#!{}={}", key, val));
            used.insert(key);
        }
    }

    let mut remaining = Vec::new();
    for key in meta.keys() {
        if !used.contains(key.as_str()) {
            remaining.push(key.clone());
        }
    }
    remaining.sort();
    for key in remaining {
        lines.push(format!("#!{}={}", key, meta.get(&key).unwrap()));
    }
    lines
}

static SECTION_ORDER: &[&str] = &[
    "General",
    "Host",
    "IP Rewrite",
    "Rule",
    "URL Rewrite",
    "Map Local",
    "Script",
    "Body Rewrite",
    "Header Rewrite",
    "Panel",
    "MITM",
];

pub fn format_module_pub(
    header_lines: &[String],
    sections: &[ModuleSectionPub],
    dedupe: bool,
) -> String {
    let mut section_map = HashMap::new();
    for sec in sections {
        section_map.insert(sec.name.clone(), sec.lines.clone());
    }

    let mut out = header_lines.to_vec();
    while !out.is_empty() && out.last().unwrap().trim().is_empty() {
        out.pop();
    }
    if !out.is_empty() {
        out.push(String::new());
    }

    for &section_name in SECTION_ORDER {
        if let Some(lines) = section_map.get(section_name) {
            if lines.is_empty() {
                continue;
            }
            let lines = if dedupe {
                dedupe_section_lines_pub(section_name, lines)
            } else {
                lines
                    .iter()
                    .map(|line| {
                        crate::rewrite_syntax::normalize_section_line(section_name, line)
                            .unwrap_or_else(|_| line.clone())
                    })
                    .collect()
            };
            if lines.iter().all(|line| {
                let line = line.trim();
                line.is_empty() || line.starts_with('#')
            }) {
                continue;
            }
            out.push(format!("[{}]", section_name));
            out.extend(lines);
            out.push(String::new());
        }
    }

    let mut res = out.join("\n");
    while res.ends_with('\n') {
        res.pop();
    }
    res.push('\n');
    res
}

pub fn split_module_sections_pub(
    path: &str,
    text: &str,
) -> (HashMap<String, Vec<String>>, HashMap<String, usize>) {
    let mut ad_sections = HashMap::new();
    let mut current_section = String::new();
    let mut total = 0;
    let mut kept = 0;
    let mut skipped = 0;

    for line in text.lines() {
        let stripped = line.trim();
        if let Some(m) = SECTION_HEADER_RE.captures(stripped)
            && !stripped.starts_with('#')
        {
            current_section = m[1].to_string();
            continue;
        }
        if stripped.is_empty() || stripped.starts_with('#') {
            continue;
        }
        if current_section.is_empty() {
            continue;
        }
        let sec_lower = current_section.to_lowercase();
        if sec_lower == "general" || sec_lower == "ponte" {
            skipped += 1;
            total += 1;
            continue;
        }
        total += 1;
        if should_keep_promax_line_pub(stripped, &current_section, path) {
            ad_sections
                .entry(current_section.clone())
                .or_insert_with(Vec::new)
                .push(stripped.to_string());
            kept += 1;
        } else {
            skipped += 1;
        }
    }

    let mut stats = HashMap::new();
    stats.insert("total_lines".to_string(), total);
    stats.insert("kept_lines".to_string(), kept);
    stats.insert("skipped_lines".to_string(), skipped);

    (ad_sections, stats)
}

pub fn format_split_module_pub(
    source_path: &str,
    ad_sections: &HashMap<String, Vec<String>>,
    note: &str,
) -> String {
    let source_path = source_path.replace('\\', "/");
    let base = Path::new(&source_path)
        .file_name()
        .map(|f| f.to_string_lossy().to_string())
        .unwrap_or_default();
    let mut lines = vec![
        format!("#!name=PROMAX split · {}", base),
        format!("#!desc={}", note),
        "#!author=ScriptHub-Automated".to_string(),
        format!("#!split-source={source_path}"),
    ];

    let order = &[
        "Rule",
        "URL Rewrite",
        "Map Local",
        "Script",
        "Body Rewrite",
        "Header Rewrite",
        "MITM",
    ];

    for &sec in order {
        if let Some(body) = ad_sections.get(sec) {
            if body.is_empty() {
                continue;
            }
            lines.push(String::new());
            lines.push(format!("[{}]", sec));
            lines.extend(body.clone());
        }
    }

    let mut remaining = Vec::new();
    for sec in ad_sections.keys() {
        if !order.contains(&sec.as_str()) {
            remaining.push(sec.clone());
        }
    }
    remaining.sort();

    for sec in remaining {
        if let Some(body) = ad_sections.get(&sec) {
            lines.push(String::new());
            lines.push(format!("[{}]", sec));
            lines.extend(body.clone());
        }
    }
    lines.push(String::new());

    lines.join("\n")
}

pub(crate) fn split_script_parameters(input: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut quote = None;
    let mut escaped = false;
    let mut braces = 0_u32;
    let mut brackets = 0_u32;
    let mut parentheses = 0_u32;

    for (index, character) in input.char_indices() {
        if let Some(delimiter) = quote {
            if character == delimiter && !escaped {
                quote = None;
            }
            escaped = character == '\\' && !escaped;
            if character != '\\' {
                escaped = false;
            }
            continue;
        }
        match character {
            '\'' | '"' => quote = Some(character),
            '{' => braces += 1,
            '}' => braces = braces.saturating_sub(1),
            '[' => brackets += 1,
            ']' => brackets = brackets.saturating_sub(1),
            '(' => parentheses += 1,
            ')' => parentheses = parentheses.saturating_sub(1),
            ',' if braces == 0 && brackets == 0 && parentheses == 0 => {
                parts.push(input[start..index].trim());
                start = index + character.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(input[start..].trim());
    parts
}

pub fn merge_mitm_hosts_pub(sections: &[ModuleSectionPub]) -> Vec<ModuleSectionPub> {
    let mut hosts = HashSet::new();
    let mut other = Vec::new();

    for sec in sections {
        if sec.name != "MITM" {
            other.push(sec.clone());
            continue;
        }
        for line in &sec.lines {
            let stripped = line.trim();
            if let Some((key, value)) = stripped.split_once('=')
                && key.trim().eq_ignore_ascii_case("hostname")
            {
                hosts.extend(crate::mitm_manager::mergeable_hosts(value).map(str::to_owned));
            }
        }
    }

    if !hosts.is_empty() {
        let mut inclusions = Vec::new();
        let mut exclusions = Vec::new();
        for h in hosts {
            if h.starts_with('-') {
                exclusions.push(h);
            } else {
                inclusions.push(h);
            }
        }
        inclusions.sort();
        exclusions.sort();
        let wildcard_suffixes: Vec<String> = inclusions
            .iter()
            .filter_map(|host| host.strip_prefix("*."))
            .filter(|host| !host.contains(['*', '?', ':']))
            .map(str::to_ascii_lowercase)
            .collect();
        inclusions.retain(|host| {
            if host.contains(['*', '?', ':']) {
                return true;
            }
            let host = host.to_ascii_lowercase();
            !wildcard_suffixes
                .iter()
                .any(|suffix| host.ends_with(&format!(".{suffix}")))
        });
        inclusions.retain(|host| {
            let Some(suffix) = host.strip_prefix("*.") else {
                return true;
            };
            !wildcard_suffixes
                .iter()
                .any(|parent| suffix != parent && suffix.ends_with(&format!(".{parent}")))
        });
        // Host List exclusions are order-sensitive and must precede inclusions.
        let mut merged = exclusions;
        merged.extend(inclusions);

        other.push(ModuleSectionPub {
            name: "MITM".to_string(),
            lines: vec![format!("hostname = %APPEND% {}", merged.join(", "))],
        });
    }
    other
}

#[cfg(test)]
mod ruleset_cleanup_tests {
    use super::{
        LineVerdict, ModuleSectionPub, classify_promax_line_pub, dedupe_key_pub,
        dedupe_section_lines_pub, format_module_pub, format_split_module_pub, merge_mitm_hosts_pub,
        normalize_url_regex_rule, run_cleanup, script_matcher_key_pub, write_list,
    };
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn cleanup_fixture(label: &str) -> PathBuf {
        let id = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("ruleset-cleanup-{label}-{id}"));
        fs::create_dir_all(root.join("rulesets").join("AdBlock")).unwrap();
        fs::create_dir_all(root.join("rulesets").join("RULE-SET")).unwrap();
        root
    }

    #[test]
    fn proxy_domain_hints_require_dns_boundaries() {
        use super::is_proxyish_domain;

        for name in ["800best.com.cn", "drcnet.com.cn", "lark.com.cn", "not.co"] {
            assert!(!is_proxyish_domain(&format!("DOMAIN-SUFFIX,{name}")));
        }
        for name in ["t.co", "www.t.co", "api.lark.com", "google.com"] {
            assert!(is_proxyish_domain(&format!("DOMAIN,{name}")));
        }
    }

    #[test]
    fn invalid_utf8_preserves_all_inputs_before_cleanup_writes() {
        for (directory, filename) in [
            ("AdBlock", "reject-drop.list"),
            ("AdBlock", "reject-no-drop.list"),
            ("RULE-SET", "Broken.list"),
        ] {
            let root = cleanup_fixture("invalid-utf8");
            let reject = root
                .join("rulesets")
                .join("AdBlock")
                .join("reject-drop.list");
            let original = "# Existing\nDOMAIN,7h15.ru1353t.1s.m4d3.by.5ukk4w.skk.moe\n";
            fs::write(&reject, original).unwrap();
            let bad = root.join("rulesets").join(directory).join(filename);
            fs::write(&bad, [0xff]).unwrap();

            let error = run_cleanup(root.to_str().unwrap()).unwrap_err();

            assert!(
                error.contains(&bad.display().to_string()),
                "diagnostic did not identify {bad:?}: {error}"
            );
            assert_eq!(fs::read(&bad).unwrap(), [0xff]);
            if bad != reject {
                assert_eq!(fs::read_to_string(reject).unwrap(), original);
            }
            fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn equal_domain_payloads_preserve_broader_upstream_coverage() {
        let root = cleanup_fixture("domain-scope");
        let path = root.join("rulesets/RULE-SET/Example.list");
        fs::write(&path, "DOMAIN,service.example\nDOMAIN-SUFFIX,service.example\nDOMAIN-KEYWORD,other.example\nDOMAIN,other.example\n").unwrap();
        run_cleanup(root.to_str().unwrap()).unwrap();
        let output = fs::read_to_string(path).unwrap();
        assert!(output.contains("DOMAIN-SUFFIX,service.example\n"));
        assert!(output.contains("DOMAIN-KEYWORD,other.example\n"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn game_downloads_keep_reviewed_patch_hosts_under_publisher_suffixes() {
        let root = cleanup_fixture("game-patch-owner");
        let dir = root.join("rulesets/RULE-SET");
        fs::write(
            dir.join("Gaming.list"),
            "DOMAIN-SUFFIX,publisher.example\nDOMAIN,patch.publisher.example\n",
        )
        .unwrap();
        fs::write(
            dir.join("Gaming_Download.list"),
            "DOMAIN,patch.publisher.example\nDOMAIN,blocked.publisher.example\n",
        )
        .unwrap();
        fs::write(
            root.join("rulesets/AdBlock/AdBlock_Tracking_01.list"),
            "DOMAIN,blocked.publisher.example\n",
        )
        .unwrap();

        run_cleanup(root.to_str().unwrap()).unwrap();

        let downloads = fs::read_to_string(dir.join("Gaming_Download.list")).unwrap();
        let publisher = fs::read_to_string(dir.join("Gaming.list")).unwrap();
        assert!(
            downloads
                .lines()
                .any(|line| line == "DOMAIN,patch.publisher.example")
        );
        assert!(!downloads.contains("blocked.publisher.example"));
        assert!(
            publisher
                .lines()
                .any(|line| line == "DOMAIN-SUFFIX,publisher.example")
        );
        assert!(!publisher.contains("DOMAIN,patch.publisher.example"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn stale_github_mirrors_cannot_replace_canonical_rules() {
        let root = cleanup_fixture("stale-mirror");
        let rulesets = root.join("rulesets/RULE-SET");
        fs::create_dir(rulesets.join("github")).unwrap();
        let canonical = rulesets.join("Example.list");
        let mirror = rulesets.join("github/Example.list");
        fs::write(&canonical, "DOMAIN,current.example\n").unwrap();
        let stale = "DOMAIN,stale.example\n";
        fs::write(&mirror, stale).unwrap();

        run_cleanup(root.to_str().unwrap()).unwrap();

        let output = fs::read_to_string(canonical).unwrap();
        assert!(output.contains("DOMAIN,current.example"));
        assert!(!output.contains("stale.example"));
        assert_eq!(fs::read_to_string(mirror).unwrap(), stale);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn streaming_wins_before_the_adult_content_feed() {
        let root = cleanup_fixture("streaming-priority");
        let dir = root.join("rulesets/RULE-SET");
        fs::write(dir.join("Netflix.list"), "DOMAIN-SUFFIX,netflix.com\n").unwrap();
        fs::write(
            dir.join("NSFW.list"),
            "DOMAIN-SUFFIX,netflix.com\nDOMAIN-SUFFIX,adult.example\n",
        )
        .unwrap();
        run_cleanup(root.to_str().unwrap()).unwrap();
        assert!(
            fs::read_to_string(dir.join("Netflix.list"))
                .unwrap()
                .contains("netflix.com")
        );
        let nsfw = fs::read_to_string(dir.join("NSFW.list")).unwrap();
        assert!(nsfw.contains("adult.example") && !nsfw.contains("netflix.com"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn fully_deduplicated_ruleset_is_removed_without_touching_readme() {
        let root = cleanup_fixture("empty-publication");
        let rulesets = root.join("rulesets/RULE-SET");
        fs::write(rulesets.join("AI_proxy.list"), "DOMAIN,shared.example\n").unwrap();
        let fallback = rulesets.join("Direct.list");
        fs::write(&fallback, "DOMAIN,shared.example\n").unwrap();
        let readme = rulesets.join("README.md");
        fs::write(&readme, "Documentation retained\n").unwrap();

        run_cleanup(root.to_str().unwrap()).unwrap();

        assert!(!fallback.exists());
        assert_eq!(
            fs::read_to_string(readme).unwrap(),
            "Documentation retained\n"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn microsoft_sign_in_survives_the_broader_proxy_suffix() {
        let root = cleanup_fixture("microsoft-split");
        let rulesets = root.join("rulesets/RULE-SET");
        let direct = rulesets.join("Microsoft_direct.list");
        let proxy = rulesets.join("Microsoft_proxy.list");
        let legacy = rulesets.join("GitHub.list");
        fs::write(&direct, "DOMAIN,login.live.com\n").unwrap();
        fs::write(
            &proxy,
            "DOMAIN,login.live.com\nDOMAIN-SUFFIX,live.com\nDOMAIN-SUFFIX,github.com\n",
        )
        .unwrap();
        fs::write(&legacy, "DOMAIN-SUFFIX,github.com\n").unwrap();

        run_cleanup(root.to_str().unwrap()).unwrap();

        assert!(
            fs::read_to_string(direct)
                .unwrap()
                .contains("DOMAIN,login.live.com")
        );
        let proxy = fs::read_to_string(proxy).unwrap();
        assert!(!proxy.contains("DOMAIN,login.live.com"));
        assert!(proxy.contains("DOMAIN-SUFFIX,live.com"));
        assert!(proxy.contains("DOMAIN-SUFFIX,github.com"));
        assert_eq!(
            fs::read_to_string(legacy).unwrap(),
            "DOMAIN-SUFFIX,github.com\n"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cleanup_reports_directory_inventory_failure() {
        let root = cleanup_fixture("inventory-error");
        let rulesets = root.join("rulesets/RULE-SET");
        fs::remove_dir(&rulesets).unwrap();
        fs::write(&rulesets, "not a directory").unwrap();

        let error = run_cleanup(root.to_str().unwrap()).unwrap_err();

        assert!(error.contains("cannot list"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cleaned_ruleset_write_failure_is_returned() {
        let root = cleanup_fixture("write-error");
        let output = root.join("missing-parent/Example.list");

        let rules = std::collections::HashMap::from([(
            "example.test".to_string(),
            "DOMAIN,example.test".to_string(),
        )]);
        let error = write_list(&output, &rules).unwrap_err();

        assert!(error.contains("cannot write cleaned ruleset"));
        assert!(!output.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn normalizes_legacy_quoted_url_regex_policy() {
        assert_eq!(
            normalize_url_regex_rule(r#"URL-REGEX,""^https:\/\/ads\.example\/",REJECT-DROP"#,),
            Some(r#"URL-REGEX,^https:\/\/ads\.example\/"#.to_string())
        );
    }

    #[test]
    fn promax_rule_classification_is_case_insensitive_without_changing_verdicts() {
        assert_eq!(
            classify_promax_line_pub(
                "domain-suffix,ads.example,reject-drop",
                "Rule",
                "fixture.sgmodule"
            ),
            LineVerdict::Ad
        );
        assert_eq!(
            classify_promax_line_pub(
                "DOMAIN-SUFFIX,ads.example,DIRECT",
                "Rule",
                "fixture.sgmodule"
            ),
            LineVerdict::Ad
        );
    }

    #[test]
    fn functional_dedupe_uses_request_pattern_and_case_folded_script_label() {
        assert_eq!(
            dedupe_key_pub("URL Rewrite", r#"^https://ads\.example _ reject"#),
            dedupe_key_pub(
                "URL Rewrite",
                r#"^https://ads\.example https://origin.example 302"#
            )
        );
        assert_eq!(
            dedupe_key_pub(
                "Script",
                "Remove_Ads = type=http-response,pattern=^https://ads.example"
            ),
            dedupe_key_pub(
                "Script",
                "remove_ads = type=http-response,pattern=^https://ads.example/v2"
            )
        );
        assert_eq!(
            script_matcher_key_pub(
                "first = type=http-response,pattern=^https://ads.example,script-path=a.js"
            ),
            script_matcher_key_pub(
                "second = type=http-response,pattern=^https://ads.example,script-path=b.js"
            )
        );
        assert_ne!(
            script_matcher_key_pub(
                "request = type=http-request,pattern=^https://ads.example,script-path=a.js"
            ),
            script_matcher_key_pub(
                "response = type=http-response,pattern=^https://ads.example,script-path=a.js"
            )
        );
        assert_eq!(
            dedupe_key_pub("Rewrite", r"^https://ads\.example reject"),
            dedupe_key_pub(
                "Rewrite",
                r#"^https://ads\.example mock-response-body data=\"{}\""#
            )
        );
    }

    #[test]
    fn script_dedupe_uses_full_top_level_matcher() {
        let narrow = r#"narrow = type=http-response, argument="pattern=bogus,type=http-request", Pattern = ^https://ads\.example/[a-z]{1,4}$, script-path=a.js"#;
        let wide =
            r"wide = type=http-response,pattern=^https://ads\.example/[a-z]{1,8}$,script-path=b.js";
        let duplicate = r#"dupe = type=http-response,pattern="^https://ads\.example/[a-z]{1,4}$",script-path=c.js"#;
        assert_eq!(
            script_matcher_key_pub(narrow).as_deref(),
            Some(r"script:matcher:http-response:^https://ads\.example/[a-z]{1,4}$")
        );
        assert_ne!(script_matcher_key_pub(narrow), script_matcher_key_pub(wide));
        assert_eq!(
            script_matcher_key_pub(narrow),
            script_matcher_key_pub(duplicate)
        );
        let lines = [narrow, wide, duplicate].map(str::to_string);
        let deduped = dedupe_section_lines_pub("Script", &lines);
        assert_eq!(deduped.len(), 2);
        assert!(deduped[0].starts_with("narrow"));
        assert!(deduped[1].starts_with("wide"));
    }

    #[test]
    fn body_rewrite_jq_filters_are_chained_in_source_order() {
        let lines = vec![
            r#"http-response-jq ^https://api\.example/feed 'del(.first)'"#.to_string(),
            r#"http-response-jq ^https://api\.example/feed 'del(.second)'"#.to_string(),
        ];

        assert_eq!(
            dedupe_section_lines_pub("Body Rewrite", &lines),
            vec![
                r#"http-response-jq ^https://api\.example/feed '(del(.first)) | (del(.second))'"#
                    .to_string()
            ]
        );
    }

    #[test]
    fn sensitive_services_survive_later_insertion_and_replacement() {
        for op in ["%INSERT%", "%APPEND%", "%SET%", "%insert%", ""] {
            let sections = [
                ModuleSectionPub {
                    name: "MITM".into(),
                    lines: vec!["hostname = %INSERT% -secure.login.gov:0".into()],
                },
                ModuleSectionPub {
                    name: "MITM".into(),
                    lines: vec![format!(
                        "hostname = {op} *.login.gov:0, profile.login.gov, secure.login.gov, unrelated.test"
                    )],
                },
            ];
            let merged = merge_mitm_hosts_pub(&sections);
            assert_eq!(
                merged[0].lines[0],
                "hostname = %APPEND% -secure.login.gov:0, profile.login.gov, unrelated.test",
                "{op}"
            );
        }
    }

    #[test]
    fn mitm_merge_puts_exclusions_first_and_removes_covered_hosts() {
        let sections = vec![ModuleSectionPub {
            name: "MITM".to_string(),
            lines: vec![
                "hostname = %APPEND% api.example.com, *.example.com, *.sub.example.com, example.com, -account.apple.com"
                    .to_string(),
            ],
        }];

        let merged = merge_mitm_hosts_pub(&sections);
        assert_eq!(
            merged[0].lines[0],
            "hostname = %APPEND% -account.apple.com, *.example.com, example.com"
        );
    }

    #[test]
    fn module_formatter_omits_comment_only_sections() {
        let sections = [
            ModuleSectionPub {
                name: "General".to_string(),
                lines: vec!["# removed unsafe global interception".to_string()],
            },
            ModuleSectionPub {
                name: "Script".to_string(),
                lines: vec!["remove_ads = type=http-response".to_string()],
            },
        ];
        let output = format_module_pub(&["#!name=fixture".to_string()], &sections, true);

        assert!(!output.contains("[General]"));
        assert!(output.contains("[Script]"));
    }

    #[test]
    fn module_formatter_keeps_ip_rewrite_section() {
        let sections = [ModuleSectionPub {
            name: "IP Rewrite".to_string(),
            lines: vec!["180.76.76.200 = drop".to_string()],
        }];
        let output = format_module_pub(&["#!name=PROMAX fixture".to_string()], &sections, false);
        assert!(output.contains("[IP Rewrite]\n180.76.76.200 = drop\n"));
    }

    #[test]
    fn split_module_metadata_uses_portable_forward_slashes() {
        let output = format_split_module_pub(
            r"rulesets\Sources\mixed-adblock.sgmodule",
            &std::collections::HashMap::new(),
            "fixture",
        );

        assert!(output.contains("#!name=PROMAX split · mixed-adblock.sgmodule"));
        assert!(output.contains("#!split-source=rulesets/Sources/mixed-adblock.sgmodule"));
        assert!(!output.contains('\\'));
    }

    #[test]
    fn cleanup_keeps_compiler_owned_adblock_files_while_using_their_coverage() {
        let id = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("promax-urlregex-cleanup-{id}"));
        let adblock_dir = root.join("rulesets/AdBlock");
        let general_dir = root.join("rulesets/RULE-SET");
        fs::create_dir_all(&adblock_dir).unwrap();
        fs::create_dir_all(&general_dir).unwrap();
        let generated = "# compiler-owned\nDOMAIN-SUFFIX,ads.example\nDOMAIN,lookup.example\n";
        fs::write(adblock_dir.join("AdBlock_Local.list"), generated).unwrap();
        fs::write(
            adblock_dir.join("reject-drop.list"),
            "# Ruleset: reject-drop.list\nDOMAIN,7h15.ru1353t.1s.m4d3.by.5ukk4w.skk.moe\nDOMAIN,ads.example\n",
        )
        .unwrap();
        fs::write(
            general_dir.join("Example.list"),
            "DOMAIN-SUFFIX,ads.example\nDOMAIN,host.ads.example\nDOMAIN-SUFFIX,keep.example\nDOMAIN-SUFFIX,lookup.example\n",
        )
        .unwrap();

        run_cleanup(root.to_str().unwrap()).unwrap();

        assert_eq!(
            fs::read_to_string(adblock_dir.join("AdBlock_Local.list")).unwrap(),
            generated
        );
        let output = fs::read_to_string(general_dir.join("Example.list")).unwrap();
        assert!(!output.contains("DOMAIN-SUFFIX,ads.example"));
        assert!(output.contains("keep.example"));
        assert!(output.contains("DOMAIN-SUFFIX,lookup.example"));
        let reject = fs::read_to_string(adblock_dir.join("reject-drop.list")).unwrap();
        assert!(!reject.contains("ru1353t"));
        assert!(reject.contains("DOMAIN,ads.example"));
        fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod rewrite_field_tests {
    use super::*;

    #[test]
    fn quoted_patterns_keep_their_full_matcher_during_deduplication() {
        for (section, rows) in [
            (
                "URL Rewrite",
                vec![
                    r#""^https://example\.test/a b" https://next.example.test/one 302"#.to_owned(),
                    r#""^https://example\.test/a c" https://next.example.test/two 302"#.to_owned(),
                ],
            ),
            (
                "Map Local",
                vec![
                    r#""^https://example\.test/a b" data-type=text data="one""#.to_owned(),
                    r#""^https://example\.test/a c" data-type=text data="two""#.to_owned(),
                ],
            ),
        ] {
            let mut repeated = rows.clone();
            repeated.push(rows[0].clone());
            let result = dedupe_section_lines_pub(section, &repeated);
            assert_eq!(result.len(), 2);
            assert_eq!(
                functional_matcher_key_pub(section, &result[0]).as_deref(),
                Some(r"^https://example\.test/a b")
            );
            assert_eq!(
                functional_matcher_key_pub(section, &result[1]).as_deref(),
                Some(r"^https://example\.test/a c")
            );
        }
    }
}
