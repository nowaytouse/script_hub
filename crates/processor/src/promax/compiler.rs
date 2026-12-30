use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

static SHARD_INDEX_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"_(\d+)\.list$").unwrap());

static FUNCTIONAL_BLOCK_NAME_TOKENS: &[&str] = &[
    "解锁",
    "unlock",
    "unblock",
    "破解",
    "crack",
    "会员",
    "vip",
    "premium",
    "增强",
    "enhance",
    "enhanced",
    ".global",
    "global.sgmodule",
    "redirect",
    "翻译",
    "translation",
    "nsfw",
    "iringo",
    "weatherkit",
    "dualsubs",
    "sub_info",
    "boxjs",
    "timecard",
    "net-lsp",
    "surge-beta",
    "apple服务",
    "wechat_enhance",
    "reddit",
    "扫描全能",
    "camscanner",
    "nsringo",
    "geoservices",
    "boxjs",
    "maasea/sgmodule",
    "youtube.enhance",
    "增强合集",
    "bilibili.enhanced",
    "bilibili.global",
    "bilibili.redirect",
];

static ADBLOCK_MODULE_NAME_TOKENS: &[&str] = &[
    "去广告",
    "adblock",
    "anti-ad",
    "xwebads",
    "allinone",
    "all-in-one",
    "adultraplus",
    "微博去广告",
    "rednote",
    "redpaper",
];

static ADBLOCK_FILENAME_ALLOWLIST: &[&str] = &[
    "[Sukka] Enhance Better ADBlock for Surge.sgmodule",
    "AllInOne_Mock.sgmodule",
    "All-in-One-2.x.sgmodule",
    "XWebAds.sgmodule",
    "BiliBili.ADBlock.sgmodule",
    "YouTube.ADBlock.sgmodule",
    "WeChat.ADBlock.sgmodule",
];

static FUNCTIONAL_BLOCK_LOCAL_SOURCES: &[&str] = &[
    "Reddit.ADBlock.sgmodule",
    "script_hub.surge.sgmodule",
    "Sub-Store-Beta.sgmodule",
];

static CATEGORIES: &[&str] = &[
    "Local",
    "Advertising",
    "Privacy",
    "Privacy_CNAME",
    "Security",
    "AntiAD",
    "ThreatIntel_Ultimate",
    "ThreatIntel_TIF",
    "ThreatIntel",
    "Other",
];

mod studio;
mod studio_live;
pub use studio_live::refresh_studio_evidence;

// A plain REJECT provider also runs during DNS pre-matching. Keep the
// independent, audited action ahead of it in both passes. Provider contents
// remain policy-free for subscribers choosing their own action.
#[derive(Default)]
struct DomainActions(BTreeMap<(u8, std::cmp::Reverse<usize>, String), String>);

impl DomainActions {
    fn insert(&mut self, kind: &str, host: &str, policy: &str) -> Result<(), String> {
        let rank = match kind {
            "DOMAIN" => 0,
            "DOMAIN-SUFFIX" => 1,
            _ => 2,
        };
        let matcher = format!("{kind},{}", host.to_ascii_lowercase());
        let key = (rank, std::cmp::Reverse(host.len()), matcher.clone());
        let line = format!("{matcher},{policy},extended-matching,pre-matching");
        if let Some(previous) = self.0.insert(key, line.clone())
            && previous != line
        {
            return Err(format!("conflicting explicit reject actions for {matcher}"));
        }
        Ok(())
    }
}

struct CategoryMeta {
    label_zh: &'static str,
    desc: &'static str,
}

static CATEGORY_META: Lazy<HashMap<&'static str, CategoryMeta>> = Lazy::new(|| {
    let mut m = HashMap::new();
    m.insert(
        "Local",
        CategoryMeta {
            label_zh: "应用去广告",
            desc: "各 App 去广告域名规则（脚本/重写已并入 PROMAX，勿单独安装专项模块）",
        },
    );
    m.insert(
        "Advertising",
        CategoryMeta {
            label_zh: "通用广告",
            desc: "blackmatrix7 / ACL4SSR / geekdada / 广告联盟等通用域名",
        },
    );
    m.insert(
        "Privacy",
        CategoryMeta {
            label_zh: "隐私追踪",
            desc: "Privacy / tracking-protection / 防追踪列表",
        },
    );
    m.insert(
        "Privacy_CNAME",
        CategoryMeta {
            label_zh: "CNAME 伪装追踪",
            desc: "AdGuard CNAME 与邮件追踪域名",
        },
    );
    m.insert(
        "Security",
        CategoryMeta {
            label_zh: "安全威胁",
            desc: "劫持 / 钓鱼 / BanProgram / HTTPDNS / skk reject",
        },
    );
    m.insert(
        "AntiAD",
        CategoryMeta {
            label_zh: "Anti-AD",
            desc: "privacy-protection-tools anti-AD 主列表与 discretion",
        },
    );
    m.insert(
        "ThreatIntel_Ultimate",
        CategoryMeta {
            label_zh: "综合拦截·Ultimate",
            desc: "HaGeZi Multi ULTIMATE（广告、跟踪与安全混合源）",
        },
    );
    m.insert(
        "ThreatIntel_TIF",
        CategoryMeta {
            label_zh: "威胁情报·TIF",
            desc: "HaGeZi TIF medium 威胁情报",
        },
    );
    m.insert(
        "ThreatIntel",
        CategoryMeta {
            label_zh: "威胁情报·补充",
            desc: "恶意软件、诈骗网站与仿冒登录域名",
        },
    );
    m.insert(
        "Other",
        CategoryMeta {
            label_zh: "其他补充",
            desc: "社区 sgmodule / 未归类远程源",
        },
    );
    m
});
fn format_commas(n: usize) -> String {
    let s = n.to_string();
    let bytes = s.as_bytes();
    let mut res = String::new();
    let len = bytes.len();
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (len - i).is_multiple_of(3) {
            res.push(',');
        }
        res.push(b as char);
    }
    res
}

static SECTION_ORDER: &[&str] = &[
    "General",
    "Host",
    "Rule",
    "URL Rewrite",
    "Map Local",
    "Script",
    "Body Rewrite",
    "Header Rewrite",
    "MITM",
];

static GROUP_HEAD_EXPANSE: &str = "『 🔝 Head Expanse › 首端扩域 』";
pub(super) const CDN_BASE_URL: &str = "https://cdn.jsdelivr.net/gh/nowaytouse/script_hub@master/";
pub(super) const GITHUB_RAW_URL: &str =
    "https://raw.githubusercontent.com/nowaytouse/script_hub/master/";
static RULES_PER_SHARD: usize = 100_000;
const FUNCTIONAL_MANIFEST: &str = "rulesets/Sources/Links/AdBlock_functional_sources.list";
type FunctionalSources = (Vec<(PathBuf, &'static str)>, Vec<String>);

#[derive(Serialize, Deserialize)]
struct CatalogItem {
    path: String,
    install_url: String,
    url_source: String,
    note: String,
}

#[derive(Serialize, Deserialize)]
struct ShardItem {
    file: String,
    category: String,
    label_zh: String,
    purpose: String,
    shard_index: usize,
    rule_count: usize,
    cdn_url: String,
    github_url: String,
}

#[derive(Serialize, Deserialize)]
struct CatalogJson {
    updated: String,
    rules_per_shard_max: usize,
    modules: BTreeMap<String, CatalogItem>,
    manifest: String,
    functional_manifest: String,
    functional_sections: BTreeMap<String, usize>,
    #[serde(default)]
    verified_rolling_feeds: BTreeMap<String, super::feed::VerifiedFeed>,
    shards: Vec<ShardItem>,
}

fn render_catalog_readme(catalog: &CatalogJson) -> String {
    let mut readme = format!(
        "# AdBlock\n\n[English](README.md) · [简体中文](README.zh-CN.md)\n\n> Generated `{}` · [`catalog.json`](catalog.json)\n\n| Category | File | Rules | CDN | GitHub |\n| --- | --- | --- | --- | --- |\n",
        catalog.updated
    );
    for item in &catalog.shards {
        readme.push_str(&format!(
            "| {} | `{}` | {} | [CDN]({}) | [GitHub]({}) |\n",
            item.category,
            item.file,
            format_commas(item.rule_count),
            item.cdn_url,
            item.github_url
        ));
    }
    readme.push_str("\n## Modules\n\n");
    let mut links: Vec<_> = catalog.modules.iter().collect();
    links.sort_by_key(|(key, _)| key.as_str() != "surge_promax_github");
    for (key, item) in links {
        let note = if key == "surge_promax_github" {
            " — Recommended for Surge. If the CDN returns 403, use this link with HubSource set to Raw."
        } else {
            ""
        };
        readme.push_str(&format!("- [{key}]({}){note}\n", item.install_url));
    }
    readme
}

#[derive(Default)]
struct TextOptions {
    include_sections: bool,
    rules_only: bool,
    domain_set: bool,
}

#[derive(Clone)]
struct SourceEntry {
    manifest_path: PathBuf,
    source: String,
    policy: String,
    kind: String,
    category: Option<String>,
}

impl SourceEntry {
    fn is_remote(&self) -> bool {
        self.source.starts_with("http://") || self.source.starts_with("https://")
    }

    fn resolved_path(&self, root_dir: &Path) -> PathBuf {
        if self.is_remote() {
            return PathBuf::from(&self.source);
        }
        let decoded = percent_encoding::percent_decode_str(&self.source)
            .decode_utf8_lossy()
            .to_string();
        if decoded.starts_with('/') {
            root_dir.join(decoded.trim_start_matches('/'))
        } else {
            self.manifest_path.parent().unwrap().join(&decoded)
        }
    }

    fn display_name(&self, root_dir: &Path) -> String {
        if self.is_remote() {
            self.source
                .split('/')
                .next_back()
                .unwrap_or(&self.source)
                .to_string()
        } else {
            match self.resolved_path(root_dir).strip_prefix(root_dir) {
                Ok(rel) => rel
                    .components()
                    .map(|component| component.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/"),
                Err(_) => self
                    .resolved_path(root_dir)
                    .file_name()
                    .map(|f| f.to_string_lossy().to_string())
                    .unwrap_or_else(|| self.source.clone()),
            }
        }
    }
}

mod audit;
mod inventory;
mod lineage;
pub(crate) use inventory::compatibility_shards;
mod ip_consensus;
mod supplements;
pub(crate) use audit::reconcile_audit;

// Keep the original vendor snapshot intact. Apply the same review before
// deduplication to both direct imports and the separately published split.
fn reviewed_section_line(section: &str, line: &str) -> Option<String> {
    match (section, line.trim()) {
        ("Script", _) => Some(super::script_resources::normalize_script_line(line)),
        ("URL Rewrite", r"^https?:\/\/choicegw2.eastmoney.com\/ads\/userauth\/api\/Ad\/GetLaunchAd _ reject") => {
            Some(r"^https?:\/\/choicegw2\.eastmoney\.com\/ads\/userauth\/api\/Ad\/GetLaunchAd(?:[?]|$) _ reject".to_owned())
        }
        _ => None,
    }
}

pub struct AdBlockManager {
    evidence: audit::Evidence,
    root_dir: PathBuf,
    safety: crate::promax::safety::SafetyPolicy,
    content_service_roots: HashSet<String>,
    quarantine: Vec<crate::promax::safety::QuarantineRecord>,
    rules: HashMap<String, HashMap<String, HashSet<String>>>, // policy -> category -> rules
    lineage: lineage::Ledger,
    seen_rules: HashMap<String, HashMap<String, lineage::Seen>>,
    source_exceptions: HashSet<String>, // AdGuard/ABP @@ domain exceptions
    reviewed_ip_drops: HashSet<String>,
    ip_rewrite_candidates: HashMap<String, HashSet<String>>,
    verified_rolling_feeds: BTreeMap<String, super::feed::VerifiedFeed>,
    sections: HashMap<String, Vec<String>>, // section_name -> lines
    section_seen: HashMap<String, HashSet<String>>, // section_name -> seen keys
    functional_stats: HashMap<String, usize>,
    mitm_hosts: HashSet<String>,
    mitm_provenance: HashMap<String, (String, usize)>,
    hashes: HashMap<String, String>,
    split_artifacts: Vec<crate::promax::artifact::GeneratedArtifact>,
    current_source: String,
    current_line: usize,
}

pub fn repository_safety(root: &Path) -> Result<super::safety::SafetyPolicy, String> {
    let mut manager = AdBlockManager::new(root.to_owned());
    manager.load_whitelist()?;
    Ok(manager.safety)
}

impl AdBlockManager {
    pub fn new(root_dir: PathBuf) -> Self {
        let root_dir = root_dir.canonicalize().unwrap_or(root_dir);
        let mut rules = HashMap::new();
        let mut seen_rules = HashMap::new();

        for policy in &["REJECT", "REJECT-DROP", "REJECT-NO-DROP", "DIRECT"] {
            let mut cats = HashMap::new();
            for cat in CATEGORIES {
                cats.insert(cat.to_string(), HashSet::new());
            }
            rules.insert(policy.to_string(), cats);
            seen_rules.insert(policy.to_string(), HashMap::new());
        }

        let mut sections = HashMap::new();
        let mut section_seen = HashMap::new();
        for name in &[
            "URL Rewrite",
            "Map Local",
            "Script",
            "Body Rewrite",
            "Header Rewrite",
        ] {
            sections.insert(name.to_string(), Vec::new());
            section_seen.insert(name.to_string(), HashSet::new());
        }

        AdBlockManager {
            evidence: audit::Evidence::default(),
            root_dir,
            safety: crate::promax::safety::SafetyPolicy::default(),
            content_service_roots: HashSet::new(),
            quarantine: Vec::new(),
            rules,
            lineage: lineage::Ledger::default(),
            seen_rules,
            source_exceptions: HashSet::new(),
            reviewed_ip_drops: HashSet::new(),
            ip_rewrite_candidates: HashMap::new(),
            verified_rolling_feeds: BTreeMap::new(),
            sections,
            section_seen,
            functional_stats: HashMap::new(),
            mitm_hosts: HashSet::new(),
            mitm_provenance: HashMap::new(),
            hashes: HashMap::new(),
            split_artifacts: Vec::new(),
            current_source: "unknown".to_string(),
            current_line: 0,
        }
    }

    pub fn load_whitelist(&mut self) -> Result<(), String> {
        let path = self.root_dir.join(crate::promax::safety::WHITELIST_PATH);
        let content = fs::read_to_string(&path).map_err(|error| {
            format!(
                "required whitelist {} is unreadable: {error}",
                path.display()
            )
        })?;
        let apple_path = self.root_dir.join("rulesets/RULE-SET/Apple.list");
        let apple_content = fs::read_to_string(&apple_path).map_err(|error| {
            format!(
                "required Apple safety ruleset {} is unreadable: {error}",
                apple_path.display()
            )
        })?;
        let apple_network_rules = apple_content.lines().filter(|line| {
            crate::promax::rule::SurgeRule::parse(line).is_ok_and(|rule| {
                !crate::is_ruleset_watermark(&rule.payload)
                    && matches!(
                        rule.kind,
                        crate::promax::rule::RuleKind::Domain
                            | crate::promax::rule::RuleKind::DomainSuffix
                            | crate::promax::rule::RuleKind::DomainKeyword
                            | crate::promax::rule::RuleKind::IpCidr
                            | crate::promax::rule::RuleKind::IpCidr6
                    )
            })
        });
        // Apple.list is domain-only in the published layout; Apple_ip.list owns the networks.
        let apple_ips = crate::filesystem::read_public_bounded(
            &self.root_dir,
            &self.root_dir.join("rulesets/RULE-SET/Apple_ip.list"),
            2 * 1024 * 1024,
        )?;
        let mut ip_rules = Vec::new();
        for line in apple_ips
            .lines()
            .filter_map(super::validation::external_rule_line)
        {
            let rule = super::rule::SurgeRule::parse(line)
                .map_err(|e| format!("invalid Apple IP safety input: {e}"))?;
            if !matches!(
                rule.kind,
                super::rule::RuleKind::IpCidr | super::rule::RuleKind::IpCidr6
            ) || rule.policy.is_some()
                || rule.options.iter().any(|o| o != "NO-RESOLVE")
            {
                return Err("non-IP or policy-bearing entry in Apple IP safety input".into());
            }
            ip_rules.push(line);
        }
        if ip_rules.is_empty() {
            return Err("empty Apple IP safety input".into());
        }
        let (safety, stats) = crate::promax::safety::SafetyPolicy::from_lines_with_stats(
            content.lines().chain(apple_network_rules).chain(ip_rules),
        );
        if !stats.is_publish_ready() {
            return Err(format!(
                "whitelist safety floor failed: {} domain patterns, {} IP networks, {} invalid entries",
                stats.domain_patterns, stats.ip_networks, stats.invalid_entries
            ));
        }
        let mut content_service_roots = HashSet::new();
        for source in [
            "rulesets/RULE-SET/NSFW.list",
            "rulesets/Sources/custom/NSFW_manual.list",
        ] {
            let path = self.root_dir.join(source);
            let content_roots = match fs::read_to_string(&path) {
                Ok(content) => content,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => {
                    return Err(format!(
                        "cannot read content service roots {}: {error}",
                        path.display()
                    ));
                }
            };
            content_service_roots.extend(content_roots.lines().filter_map(|line| {
                let cleaned = crate::strip_inline_comment(line);
                let rule = crate::promax::rule::SurgeRule::parse(&cleaned).ok()?;
                if !matches!(
                    rule.kind,
                    crate::promax::rule::RuleKind::Domain
                        | crate::promax::rule::RuleKind::DomainSuffix
                ) || rule.policy.is_some()
                    || !rule.options.is_empty()
                {
                    return None;
                }
                let domain = rule.payload.to_ascii_lowercase();
                let domain = domain.strip_prefix("www.").unwrap_or(&domain);
                (domain.contains('.')
                    && domain.split('.').all(|label| {
                        !label.is_empty()
                            && label.len() <= 63
                            && !label.starts_with('-')
                            && !label.ends_with('-')
                            && label
                                .bytes()
                                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                    }))
                .then(|| domain.to_string())
            }));
        }
        self.content_service_roots = content_service_roots;
        self.safety = safety;
        println!(
            "\x1b[0;32m[INFO]\x1b[0m Loaded {} protected whitelist patterns ({} domain, {} IP)",
            stats.domain_patterns + stats.ip_networks,
            stats.domain_patterns,
            stats.ip_networks
        );
        Ok(())
    }

    pub fn load_hashes(&mut self) {
        let path = self.root_dir.join(".cache/adblock_hashes.list");
        if !path.exists() {
            return;
        }
        if let Ok(file) = File::open(path) {
            let reader = BufReader::new(file);
            for line in reader.lines().map_while(Result::ok) {
                let parts: Vec<&str> = line.trim().split('|').collect();
                if parts.len() == 2 {
                    self.hashes
                        .insert(parts[0].to_string(), parts[1].to_string());
                }
            }
        }
    }

    pub fn save_hashes(&self, hashes: &HashMap<String, String>) {
        let mut keys: Vec<&String> = hashes.keys().collect();
        keys.sort();
        let mut content = String::new();
        for k in keys {
            content.push_str(&format!("{}|{}\n", k, hashes.get(k).unwrap()));
        }
        let path = self.root_dir.join(".cache/adblock_hashes.list");
        let _ = crate::safe_write_file_internal(&path, &content, false);
    }

    fn load_source_entries(&self) -> Result<Vec<SourceEntry>, String> {
        let path = self
            .root_dir
            .join("rulesets/Sources/Links/AdBlock_sources.list");
        let file =
            File::open(&path).map_err(|e| format!("Cannot open AdBlock_sources.list: {e}"))?;
        let mut seen = HashSet::new();
        let mut entries = Vec::new();
        for (i, row) in BufReader::new(file).lines().enumerate() {
            // Skipping a malformed row can silently remove a higher-priority DROP.
            // Never include the source URL or local path in a validation error.
            let error = |reason: &str| format!("AdBlock_sources.list line {}: {reason}", i + 1);
            let row = row.map_err(|e| error(&e.to_string()))?;
            let line = row.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut fields = line.split('|').map(str::trim);
            let source = fields.next().unwrap_or_default();
            let policy = fields
                .next()
                .filter(|s| !s.is_empty())
                .unwrap_or("REJECT")
                .to_ascii_uppercase();
            let kind = fields
                .next()
                .filter(|s| !s.is_empty())
                .unwrap_or("auto")
                .to_ascii_lowercase();
            let category = fields.next().filter(|s| !s.is_empty());
            if source.is_empty() || fields.next().is_some() {
                return Err(error(
                    "expected SOURCE|POLICY|KIND|CATEGORY with 1 to 4 fields",
                ));
            }
            if !matches!(
                policy.as_str(),
                "REJECT"
                    | "REJECT-DROP"
                    | "REJECT-NO-DROP"
                    | "REJECT-TINYGIF"
                    | "REJECT-IMG"
                    | "DIRECT"
                    | "PROXY"
            ) {
                return Err(error("unsupported policy"));
            }
            if !matches!(
                kind.as_str(),
                "auto" | "domainset" | "browser-domains" | "spamhaus-drop" | "ip-consensus"
            ) {
                return Err(error("unsupported source kind"));
            }
            if kind == "browser-domains" && policy != "REJECT" {
                return Err(error("browser-domains requires REJECT"));
            }
            if super::browser_filter::category(source).is_some() && kind != "browser-domains" {
                return Err(error("reviewed browser feed requires browser-domains"));
            }
            if category.is_some_and(|value| !CATEGORIES.contains(&value)) {
                return Err(error("unknown category"));
            }
            let key = format!("{source}|{policy}|{kind}|{}", category.unwrap_or_default());
            if seen.insert(key) {
                entries.push(SourceEntry {
                    manifest_path: path.clone(),
                    source: source.to_owned(),
                    policy,
                    kind,
                    category: category.map(str::to_owned),
                });
            }
        }
        if entries.is_empty() {
            return Err("AdBlock_sources.list has no active sources".into());
        }
        println!(
            "\x1b[0;32m[INFO]\x1b[0m Loaded {} canonical AdBlock sources",
            entries.len()
        );
        Ok(entries)
    }

    fn download_remote_contents(
        &self,
        source_entries: &[SourceEntry],
    ) -> Result<HashMap<String, String>, Vec<crate::promax::source::DownloadFailure>> {
        let mut urls: Vec<String> = source_entries
            .iter()
            .filter(|entry| entry.is_remote() && entry.kind != "spamhaus-drop")
            .map(|entry| entry.source.clone())
            .collect();
        let (functional_paths, functional_urls) =
            self.load_functional_source_paths().map_err(|error| {
                vec![crate::promax::source::DownloadFailure {
                    url: FUNCTIONAL_MANIFEST.to_owned(),
                    error,
                }]
            })?;
        urls.extend(functional_urls.iter().cloned());

        println!(
            "\x1b[0;32m[INFO]\x1b[0m Rust downloader resolving {} remote PROMAX source(s)",
            urls.len()
        );
        let downloader = crate::promax::source::Downloader::new(
            crate::promax::source::DownloadConfig::default(),
        );
        let batch = downloader.download_many(urls);
        if !batch.failures.is_empty() {
            return Err(batch.failures);
        }
        let invalid: Vec<_> = functional_urls
            .into_iter()
            .filter_map(|url| {
                Self::functional_remote_payload(&batch.contents, &url)
                    .err()
                    .map(|error| crate::promax::source::DownloadFailure { url, error })
            })
            .collect();
        if !invalid.is_empty() {
            return Err(invalid);
        }
        // Probe maintained replacements and explicitly licensed app dependencies,
        // not every embedded script or any client-gated resource.
        let mut resources = std::collections::BTreeSet::new();
        for body in batch.contents.values() {
            if body.contains("[Script]") {
                resources.extend(super::script_resources::required_resources(body));
            }
        }
        for (path, _) in functional_paths {
            let body = fs::read_to_string(&path).map_err(|error| {
                vec![crate::promax::source::DownloadFailure {
                    url: path
                        .strip_prefix(&self.root_dir)
                        .unwrap_or(&path)
                        .display()
                        .to_string(),
                    error: format!("cannot inspect functional script dependencies: {error}"),
                }]
            })?;
            resources.extend(super::script_resources::required_resources(&body));
        }
        if !resources.is_empty() {
            println!(
                "[INFO] validating {} maintained script dependency resource(s)",
                resources.len()
            );
            let probe =
                crate::promax::source::Downloader::new(crate::promax::source::DownloadConfig {
                    attempts: 2,
                    timeout: std::time::Duration::from_secs(30),
                    batch_timeout: std::time::Duration::from_secs(65),
                    backoff: std::time::Duration::from_millis(250),
                    concurrency: 2,
                    max_bytes: 2 * 1024 * 1024,
                    max_total_bytes: 4 * 1024 * 1024,
                })
                .download_many(resources);
            let mut failures = probe.failures;
            for (url, body) in probe.contents {
                if let Err(error) = super::script_resources::validate_script_body(&body) {
                    failures.push(crate::promax::source::DownloadFailure { url, error });
                }
            }
            if !failures.is_empty() {
                return Err(failures);
            }
        }
        Ok(batch.contents)
    }

    fn determine_category(&self, source: &str) -> &'static str {
        let lowered = source.to_lowercase();
        if lowered.contains("/source/local") || lowered.contains("localmodules") {
            return "Local";
        }
        if lowered.contains("ultimate.list") || lowered.contains("/ultimate") {
            return "ThreatIntel_Ultimate";
        }
        if lowered.contains("tif.medium") || lowered.contains("/tif.") {
            return "ThreatIntel_TIF";
        }
        if lowered.contains("hagezi") || lowered.contains("reject_phishing") {
            return "ThreatIntel";
        }
        if lowered.contains("anti-ad") {
            return "AntiAD";
        }
        for kw in &["privacy", "tracking", "tracking-protection"] {
            if lowered.contains(kw) {
                return "Privacy";
            }
        }
        for kw in &[
            "hijacking",
            "phishing",
            "threat",
            "banprogram",
            "reject.list",
            "reject-url",
            "reject_extra",
            "blockhttpdns",
            "httpdns",
        ] {
            if lowered.contains(kw) {
                return "Security";
            }
        }
        for kw in &["advertising", "ads", "banad", "adblock", "adg.list"] {
            if lowered.contains(kw) {
                return "Advertising";
            }
        }
        "Other"
    }

    fn category_from_filename(filename: &str) -> &'static str {
        let stem = filename.replace(".list", "");
        if !stem.starts_with("AdBlock_") {
            return "Other";
        }
        let body = &stem[8..];

        let mut sorted_cats = CATEGORIES.to_vec();
        sorted_cats.sort_by_key(|c| std::cmp::Reverse(c.len()));

        for cat in sorted_cats {
            if body == cat || body.starts_with(&format!("{}_", cat)) {
                return cat;
            }
        }
        "Other"
    }

    fn resolve_module_ingest_mode(&self, path: &Path, from_manifest: bool) -> &'static str {
        if !path.is_file() {
            return "skip";
        }
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if FUNCTIONAL_BLOCK_LOCAL_SOURCES.contains(&name.as_str()) {
            return "skip";
        }
        if ADBLOCK_FILENAME_ALLOWLIST.contains(&name.as_str()) {
            return "full";
        }
        let low = name.to_lowercase();

        if !from_manifest {
            let parent = path.parent().unwrap();
            let nexus_dir = self.root_dir.join("modules/surge/amplify_nexus");
            if parent == nexus_dir {
                return "skip";
            }
        }

        if !from_manifest {
            for tok in FUNCTIONAL_BLOCK_NAME_TOKENS {
                if low.contains(tok) {
                    return "skip";
                }
            }
        }

        if let Ok(text) = fs::read_to_string(path) {
            let mode = crate::smart_cleanup::module_ingest_mode_pub(path.to_str().unwrap(), &text);
            if mode != "skip" {
                if mode == "full" {
                    return "full";
                } else if mode == "split" {
                    return "split";
                }
            }
        }

        let parent = path.parent().unwrap();
        let local_dir = self.root_dir.join("modules/source/local");
        if parent == local_dir {
            return "skip";
        }

        for tok in ADBLOCK_MODULE_NAME_TOKENS {
            if low.contains(tok) {
                return "full";
            }
        }
        "skip"
    }

    fn is_script_or_rewrite_line(&self, line: &str) -> bool {
        let stripped = line.trim();
        if stripped.is_empty() || stripped.starts_with('#') {
            return false;
        }
        let lowered = stripped.to_lowercase();
        for token in &[
            "script-path=",
            "requires-body=",
            "type=http-request",
            "type=http-response",
            "binary-body-mode=",
            "max-size=",
            "data-type=",
            "status-code=",
        ] {
            if lowered.contains(token) {
                return true;
            }
        }
        if stripped.starts_with('^') && (lowered.contains(" reject") || lowered.contains(" 302")) {
            return true;
        }
        if lowered.contains(" _ reject") || lowered.contains(" - reject") {
            return true;
        }
        false
    }

    fn infer_non_rule_section(&self, line: &str) -> Option<&'static str> {
        if line.is_empty() || line.starts_with("#!") {
            return None;
        }
        let stripped = line.trim();
        let lowered = stripped.to_lowercase();

        if stripped.starts_with("hostname") {
            return Some("MITM");
        }
        if lowered.contains("data-type=") || lowered.contains("status-code=") {
            return Some("Map Local");
        }
        if lowered.contains("script-path=")
            || lowered.contains("requires-body=")
            || lowered.contains("type=http-")
        {
            return Some("Script");
        }
        for prefix in &[
            "http-response",
            "http-request",
            "http-response-jq",
            "http-request-jq",
        ] {
            if lowered.starts_with(prefix) {
                return Some("Body Rewrite");
            }
        }
        if stripped.starts_with('^')
            || lowered.contains(" - reject")
            || lowered.contains(" _ reject")
            || lowered.ends_with(" 302")
        {
            return Some("URL Rewrite");
        }
        None
    }

    fn add_rule_line(&mut self, line: &str, default_policy: &str, category: &str) {
        let stripped = line.trim();
        if stripped.is_empty() || stripped.starts_with('#') {
            return;
        }
        if let Some(rules) = crate::promax::functional::normalize_hosts_source_line(stripped) {
            for rule in rules {
                self.add_rule_line(&rule, default_policy, category);
            }
            return;
        }
        if let Some(exception) = stripped.strip_prefix("@@") {
            if let Some(rule) = crate::promax::functional::normalize_domain_source_line(exception)
                && let Ok(parsed) = crate::promax::rule::SurgeRule::parse(&rule)
            {
                self.lineage
                    .exception(&self.current_source, &parsed.payload);
                self.source_exceptions.insert(parsed.payload);
            }
            return;
        }
        if self.is_script_or_rewrite_line(stripped) {
            return;
        }
        if stripped.starts_with("AND,")
            || stripped.starts_with("OR,")
            || stripped.starts_with("NOT,")
        {
            self.quarantine
                .push(crate::promax::safety::QuarantineRecord {
                    source: self.current_source.clone(),
                    line: self.current_line,
                    candidate: stripped.to_string(),
                    reason: "logical-rule-not-flattened".to_string(),
                    risk: crate::promax::safety::RiskClass::Invalid,
                });
            return;
        }
        let cleaned = crate::strip_inline_comment(stripped);
        let parse_candidate = if cleaned.contains(',') {
            Cow::Borrowed(cleaned.as_str())
        } else {
            let Some(normalized) =
                crate::promax::functional::normalize_domain_source_line(&cleaned)
            else {
                return;
            };
            Cow::Owned(normalized)
        };
        let parsed = match crate::promax::rule::SurgeRule::parse_source(&parse_candidate) {
            Ok(rule) => rule,
            Err(parse_error) => {
                self.quarantine
                    .push(crate::promax::safety::QuarantineRecord {
                        source: self.current_source.clone(),
                        line: self.current_line,
                        candidate: stripped.to_string(),
                        reason: parse_error.to_string(),
                        risk: crate::promax::safety::RiskClass::Invalid,
                    });
                return;
            }
        };
        if crate::is_ruleset_watermark(&parsed.payload) {
            self.quarantine
                .push(crate::promax::safety::QuarantineRecord {
                    source: self.current_source.clone(),
                    line: self.current_line,
                    candidate: stripped.to_string(),
                    reason: "upstream-ruleset-watermark".to_string(),
                    risk: crate::promax::safety::RiskClass::Invalid,
                });
            return;
        }
        let policy = parsed
            .policy
            .as_deref()
            .map(Cow::Borrowed)
            .unwrap_or_else(|| Cow::Owned(default_policy.to_ascii_uppercase()));
        let policy = match policy.as_ref() {
            "PROXY" => {
                self.quarantine
                    .push(crate::promax::safety::QuarantineRecord {
                        source: self.current_source.clone(),
                        line: self.current_line,
                        candidate: stripped.to_string(),
                        reason: "unsupported-proxy-policy".to_string(),
                        risk: crate::promax::safety::RiskClass::Invalid,
                    });
                return;
            }
            "REJECT-TINYGIF" | "REJECT-IMG" => "REJECT",
            policy => policy,
        };

        if policy != "DIRECT"
            && category != "Security"
            && !category.starts_with("ThreatIntel")
            && matches!(
                parsed.kind,
                crate::promax::rule::RuleKind::Domain | crate::promax::rule::RuleKind::DomainSuffix
            )
        {
            let domain = if parsed.payload.bytes().any(|byte| byte.is_ascii_uppercase()) {
                Cow::Owned(parsed.payload.to_ascii_lowercase())
            } else {
                Cow::Borrowed(parsed.payload.as_str())
            };
            if self
                .content_service_roots
                .contains(domain.strip_prefix("www.").unwrap_or(&domain))
            {
                self.quarantine
                    .push(crate::promax::safety::QuarantineRecord {
                        source: self.current_source.clone(),
                        line: self.current_line,
                        candidate: stripped.to_string(),
                        reason: "protected-content-service-root".to_string(),
                        risk: crate::promax::safety::RiskClass::ProtectedService,
                    });
                return;
            }
        }

        use crate::promax::safety::SafetyDecision;
        // A substring such as "adsdk" also catches downloadSDK and uploadSDK.
        // Quarantine the ambiguous ad keyword, not specific host evidence or
        // independent upstream DROP / NO-DROP decisions.
        let decision = if policy == "REJECT"
            && category == "Advertising"
            && parsed.kind == crate::promax::rule::RuleKind::DomainKeyword
            && parsed.payload.eq_ignore_ascii_case("adsdk")
        {
            SafetyDecision::Quarantine("ambiguous-sdk-keyword")
        } else {
            self.safety.source_decision(
                &parsed,
                if policy == "REJECT" && category == "ThreatIntel" {
                    &self.current_source
                } else {
                    ""
                },
            )
        };
        if let SafetyDecision::Quarantine(reason) = decision {
            self.quarantine
                .push(crate::promax::safety::QuarantineRecord {
                    source: self.current_source.clone(),
                    line: self.current_line,
                    candidate: stripped.to_string(),
                    reason: reason.to_string(),
                    risk: crate::promax::safety::RiskClass::ProtectedService,
                });
            return;
        }

        if !category.starts_with("ThreatIntel")
            && category != "Security"
            && !crate::promax::safety::is_reviewed_exact_privacy_domain(&parsed)
            && !crate::promax::safety::is_mainland_ad_or_telemetry_domain(&parsed)
            && matches!(
                parsed.kind,
                crate::promax::rule::RuleKind::Domain | crate::promax::rule::RuleKind::DomainSuffix
            )
            && let crate::promax::safety::SafetyDecision::Quarantine(reason) =
                crate::promax::safety::classify_domain_payload(&parsed.payload)
        {
            self.quarantine
                .push(crate::promax::safety::QuarantineRecord {
                    source: self.current_source.clone(),
                    line: self.current_line,
                    candidate: stripped.to_string(),
                    reason: reason.to_string(),
                    risk: crate::promax::safety::RiskClass::BroadMedia,
                });
            return;
        }

        let rendered = parsed.render_external();

        // External rulesets cannot retain module-only network requirements.
        let unconditional = parsed.options.iter().all(|option| option == "NO-RESOLVE");
        if unconditional
            && matches!(policy, "REJECT" | "REJECT-DROP")
            && let Some(target) = parsed.ip_rewrite_target()
        {
            self.ip_rewrite_candidates
                .entry(policy.to_string())
                .or_default()
                .insert(target);
        }

        if policy == "REJECT-DROP"
            && unconditional
            && category == "Local"
            && parsed.kind == crate::promax::rule::RuleKind::IpCidr
            && let Some((address, _)) =
                crate::promax::safety::REVIEWED_IP_DROPS
                    .iter()
                    .find(|(address, source)| {
                        self.current_source == *source && parsed.payload == format!("{address}/32")
                    })
        {
            self.reviewed_ip_drops.insert((*address).to_string());
        }

        self.evidence.observe(&parsed, policy, category);
        // Stable ownership for identical domain blocks without reordering scripts or policy rules.
        const OWNERS: &[&str] = &[
            "Security",
            "ThreatIntel_TIF",
            "ThreatIntel",
            "Local",
            "Privacy_CNAME",
            "Privacy",
            "Advertising",
            "AntiAD",
            "ThreatIntel_Ultimate",
            "Other",
        ];
        let rank = OWNERS
            .iter()
            .position(|&c| c == category)
            .expect("known source category");
        let seen = self.seen_rules.get_mut(policy).unwrap();
        let buckets = self.rules.get_mut(policy).unwrap();
        let (entry, prior) = match seen.entry(rendered.clone()) {
            std::collections::hash_map::Entry::Vacant(e) => {
                (e.insert(lineage::Seen::default()), None)
            }
            std::collections::hash_map::Entry::Occupied(e) => {
                let old = usize::from(e.get().rank);
                (e.into_mut(), Some(old))
            }
        };
        if policy == "REJECT" {
            self.lineage
                .observe(entry, &self.current_source, category, !unconditional);
        }
        if let Some(old) = prior {
            if policy != "REJECT"
                || rank >= old
                || !matches!(
                    parsed.kind,
                    crate::promax::rule::RuleKind::Domain
                        | crate::promax::rule::RuleKind::DomainSuffix
                )
            {
                return;
            }
            buckets.get_mut(OWNERS[old]).unwrap().remove(&rendered);
        }
        buckets.get_mut(category).unwrap().insert(rendered);
        entry.rank = rank as u8;
    }

    fn add_section_line(&mut self, section_name: &str, line: &str) {
        if !self.sections.contains_key(section_name) {
            return;
        }
        let reviewed = reviewed_section_line(section_name, line);
        let stripped = reviewed.as_deref().unwrap_or(line).trim();
        if stripped.is_empty() || stripped.starts_with('#') {
            return;
        }

        let syntax_errors =
            crate::promax::validation::validate_surge_section_line(section_name, stripped);
        if let Some(first_error) = syntax_errors.first() {
            self.quarantine
                .push(crate::promax::safety::QuarantineRecord {
                    source: self.current_source.clone(),
                    line: self.current_line,
                    candidate: stripped.to_string(),
                    reason: format!("invalid-functional-syntax:{}", first_error.code),
                    risk: crate::promax::safety::RiskClass::Invalid,
                });
            return;
        }

        if let crate::promax::safety::SafetyDecision::Quarantine(reason) =
            self.safety.functional_decision(stripped)
        {
            let risk = if matches!(
                reason,
                "protected-functional-intersection"
                    | "broad-commerce-handler"
                    | "sensitive-service-interception"
            ) {
                crate::promax::safety::RiskClass::ProtectedService
            } else {
                crate::promax::safety::RiskClass::BroadMedia
            };
            self.quarantine
                .push(crate::promax::safety::QuarantineRecord {
                    source: self.current_source.clone(),
                    line: self.current_line,
                    candidate: stripped.to_string(),
                    reason: reason.to_string(),
                    risk,
                });
            return;
        }

        // Surge URL Rewrite rejects reject-dict. Keep the empty JSON response via Map Local.
        if section_name == "URL Rewrite"
            && stripped.ends_with("reject-dict")
            && let Ok(fields) = crate::rewrite_syntax::parse_source(stripped)
            && let [pattern, target, action] = fields.as_slice()
            && target == "-"
            && action == "reject-dict"
            && let Ok(pattern) = crate::rewrite_syntax::quote_field(pattern)
        {
            self.add_section_line(
                "Map Local",
                &format!(r#"{pattern} data="{CDN_BASE_URL}modules/source/mocks/reject-dict.json""#),
            );
            return;
        }
        let key = crate::smart_cleanup::dedupe_key_pub(section_name, stripped);
        if key.is_empty() {
            return;
        }
        let seen = self.section_seen.get_mut(section_name).unwrap();
        let matcher_key = (section_name == "Script")
            .then(|| crate::smart_cleanup::script_matcher_key_pub(stripped))
            .flatten();
        if seen.contains(&key) || matcher_key.as_ref().is_some_and(|key| seen.contains(key)) {
            return;
        }
        seen.insert(key);
        seen.extend(matcher_key);
        self.sections
            .get_mut(section_name)
            .unwrap()
            .push(stripped.to_string());
    }

    fn add_mitm_host(&mut self, hostname: &str) {
        let hostname = hostname.trim();
        if hostname.is_empty() {
            return;
        }
        if self.safety.hostname_is_protected(hostname)
            && !self.safety.hostname_can_have_mainland_handler(hostname)
            // Retention still requires the surviving, exact reviewed X response handler.
            && hostname != super::functional::X_WEB_HOST
        {
            self.quarantine
                .push(crate::promax::safety::QuarantineRecord {
                    source: self.current_source.clone(),
                    line: self.current_line,
                    candidate: hostname.to_string(),
                    reason: "protected-mitm-host".to_string(),
                    risk: crate::promax::safety::RiskClass::ProtectedService,
                });
            return;
        }
        self.mitm_provenance
            .entry(hostname.to_string())
            .or_insert_with(|| (self.current_source.clone(), self.current_line));
        self.mitm_hosts.insert(hostname.to_string());
    }

    fn retain_referenced_mitm_hosts(&mut self) {
        use super::safety::BILI_PC_PROMOTION;

        let mut functional_lines: Vec<String> = self
            .sections
            .values()
            .flat_map(|lines| lines.iter().cloned())
            .collect();
        // This HTTPS predicate lives in the Apps shard. Only its admitted
        // native rule needs a TLS reference, never a second, always-on rewrite.
        if self.rules["REJECT"]["Local"].contains(&format!("URL-REGEX,{BILI_PC_PROMOTION}")) {
            functional_lines.push(BILI_PC_PROMOTION.to_owned());
        }
        let host_patterns =
            crate::promax::safety::SafetyPolicy::functional_host_patterns(&functional_lines);
        let removed: Vec<String> = self
            .mitm_hosts
            .iter()
            .filter(|hostname| {
                !self
                    .safety
                    .hostname_is_referenced_by_patterns(hostname, &host_patterns)
            })
            .cloned()
            .collect();
        for hostname in removed {
            self.mitm_hosts.remove(&hostname);
            let (source, line) = self
                .mitm_provenance
                .remove(&hostname)
                .unwrap_or_else(|| ("MITM".to_string(), 0));
            self.quarantine
                .push(crate::promax::safety::QuarantineRecord {
                    source,
                    line,
                    candidate: hostname,
                    reason: "unreferenced-mitm-host".to_string(),
                    risk: crate::promax::safety::RiskClass::BroadMedia,
                });
        }
        self.mitm_hosts = self
            .safety
            .refine_mitm_hosts(
                &self.mitm_hosts.iter().cloned().collect::<Vec<_>>(),
                &host_patterns,
            )
            .into_iter()
            .collect();
        self.mitm_hosts
            .extend(crate::promax::safety::apple_mitm_exclusions());
        self.mitm_hosts
            .extend(crate::promax::safety::game_mitm_exclusions());
        self.mitm_hosts
            .extend(crate::promax::safety::login_mitm_exclusions());
        self.mitm_hosts
            .retain(|host| host.starts_with('-') || !crate::mitm_manager::is_restricted(host));
        let normalized =
            crate::smart_cleanup::merge_mitm_hosts_pub(&[crate::smart_cleanup::ModuleSectionPub {
                name: "MITM".to_string(),
                lines: vec![format!(
                    "hostname = %APPEND% {}",
                    self.mitm_hosts
                        .iter()
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(", ")
                )],
            }]);
        if let Some(line) = normalized.first().and_then(|section| section.lines.first()) {
            self.mitm_hosts = line
                .split_once('=')
                .map(|(_, hosts)| hosts.trim().trim_start_matches("%APPEND%").trim())
                .unwrap_or("")
                .split(',')
                .map(str::trim)
                .filter(|host| !host.is_empty())
                .map(str::to_string)
                .collect();
        }
    }

    fn optimize_runtime_sections(&mut self) {
        for section in [
            "URL Rewrite",
            "Map Local",
            "Script",
            "Body Rewrite",
            "Header Rewrite",
        ] {
            let lines = self.sections.get_mut(section).unwrap();
            *lines = lines
                .iter()
                .map(|line| crate::promax::functional::narrow_functional_authority(section, line))
                .collect();
        }
        // Surge runs only the first matching script per HTTP event; retain that priority.
        let scripts = self.sections.get_mut("Script").unwrap();
        *scripts = crate::smart_cleanup::dedupe_section_lines_pub("Script", scripts);
        // The old sequential jq deletes shift array indices a second time.
        let handled: Vec<_> = scripts
            .iter()
            .filter_map(|s| super::script_resources::huifu_matcher(s))
            .collect();
        if !handled.is_empty() {
            self.sections.get_mut("Body Rewrite").unwrap().retain(|line| {
                let Some((pattern, filter)) = line.strip_prefix("http-response-jq ").and_then(|s| s.split_once(' ')) else { return true };
                !matches!(filter, r#"'delpaths([["data"]])'"# | r#"'(delpaths([["data",0]])) | (delpaths([["data",1]])) | (delpaths([["data",2]]))'"#)
                    || !handled.contains(&pattern.replace(r"\/", "/"))
            });
        }
    }

    fn extract_from_text(
        &mut self,
        text: &str,
        default_policy: &str,
        category: &str,
        include_sections: bool,
        rules_only: bool,
        source: &str,
    ) {
        self.extract_source_text(
            text,
            default_policy,
            category,
            source,
            TextOptions {
                include_sections,
                rules_only,
                ..Default::default()
            },
        );
    }

    fn extract_source_text(
        &mut self,
        text: &str,
        default_policy: &str,
        category: &str,
        source: &str,
        options: TextOptions,
    ) {
        let mut current_section = "";
        let mut in_rule_section = false;
        let mut seen_real_header = false;

        self.current_source = source.to_string();
        for (index, line) in text.lines().enumerate() {
            self.current_line = index + 1;
            let stripped = line.trim();
            if stripped.is_empty() {
                continue;
            }

            if stripped.starts_with('[') && stripped.ends_with(']') && !stripped.starts_with('#') {
                current_section = &stripped[1..stripped.len() - 1];
                in_rule_section = matches!(current_section, "Rule" | "Adblock Plus");
                seen_real_header = true;
                continue;
            }

            if !seen_real_header {
                if options.rules_only {
                    continue;
                }
                if self.is_script_or_rewrite_line(stripped) {
                    continue;
                }
                // DOMAIN-SET uses a leading dot to include subdomains. Bare names
                // are exact. Mixed syntax (hosts, ABP, wildcards) keeps its own parser.
                if options.domain_set {
                    let mut name = if stripped.contains([' ', '\t']) {
                        crate::strip_inline_comment(stripped)
                    } else {
                        stripped.to_owned()
                    };
                    name.make_ascii_lowercase();
                    let (kind, host) = name
                        .strip_prefix('.')
                        .map_or(("DOMAIN", name.as_str()), |host| ("DOMAIN-SUFFIX", host));
                    if crate::dns_name::is_dotted_ascii_host(host) {
                        self.add_rule_line(&format!("{kind},{host}"), default_policy, category);
                        continue;
                    }
                }
                if stripped.starts_with("@@")
                    || crate::promax::rule::SurgeRule::parse(stripped).is_ok()
                    || stripped
                        .split_whitespace()
                        .next()
                        .is_some_and(|field| field.parse::<std::net::IpAddr>().is_ok())
                    || crate::promax::functional::normalize_domain_source_line(stripped).is_some()
                {
                    self.add_rule_line(stripped, default_policy, category);
                    continue;
                }
                if options.include_sections
                    && let Some(inferred) = self.infer_non_rule_section(stripped)
                {
                    if inferred == "MITM" && stripped.starts_with("hostname") {
                        let hosts = stripped
                            .split_once('=')
                            .map(|x| x.1)
                            .unwrap_or("")
                            .replace("%APPEND%", "")
                            .replace("%INSERT%", "");
                        for h in hosts.split(',') {
                            let h = h.trim();
                            if !h.is_empty() {
                                self.add_mitm_host(h);
                            }
                        }
                    } else {
                        self.add_section_line(inferred, stripped);
                    }
                }
                continue;
            }

            if in_rule_section {
                self.add_rule_line(stripped, default_policy, category);
            } else if current_section.eq_ignore_ascii_case("IP Rewrite") {
                if let Some((target, action)) =
                    crate::strip_inline_comment(stripped).split_once('=')
                    && let Some(policy) = ip_consensus::action_policy(action.trim())
                    && let Ok(net) = target.trim().parse::<ipnet::IpNet>().or_else(|_| {
                        target
                            .trim()
                            .parse::<std::net::IpAddr>()
                            .map(ipnet::IpNet::from)
                    })
                    && super::drop_feed::allowed_network(&net, net.addr().is_ipv4())
                {
                    let kind = if net.addr().is_ipv4() {
                        "IP-CIDR"
                    } else {
                        "IP-CIDR6"
                    };
                    self.add_rule_line(&format!("{kind},{net},no-resolve"), policy, category);
                }
            } else if options.include_sections && !stripped.starts_with('#') {
                if self.sections.contains_key(current_section) {
                    self.add_section_line(current_section, stripped);
                } else if current_section == "MITM" && stripped.starts_with("hostname") {
                    let hosts = stripped
                        .split_once('=')
                        .map(|x| x.1)
                        .unwrap_or("")
                        .replace("%APPEND%", "")
                        .replace("%INSERT%", "");
                    for h in hosts.split(',') {
                        let h = h.trim();
                        if !h.is_empty() {
                            self.add_mitm_host(h);
                        }
                    }
                }
            }
        }
    }

    fn extract_from_file(
        &mut self,
        path: &Path,
        default_policy: &str,
        category: &str,
        include_sections: bool,
        rules_only: bool,
    ) {
        if !path.exists() {
            return;
        }
        if let Ok(text) = fs::read_to_string(path) {
            let source = path
                .strip_prefix(&self.root_dir)
                .unwrap_or(path)
                .to_string_lossy()
                .to_string();
            self.extract_from_text(
                &text,
                default_policy,
                category,
                include_sections,
                rules_only,
                &source,
            );
        }
    }

    fn process_source_entries(
        &mut self,
        source_entries: &[SourceEntry],
        remote_contents: &HashMap<String, String>,
    ) -> Vec<String> {
        let mut failures = Vec::new();
        let mut category_sources = HashMap::<String, usize>::new();
        self.verified_rolling_feeds.clear();
        // Project browser feeds after network feeds so suffix coverage is known.
        let (network, browser): (Vec<_>, Vec<_>) = source_entries
            .iter()
            .filter(|entry| !matches!(entry.kind.as_str(), "spamhaus-drop" | "ip-consensus"))
            .partition(|entry| entry.kind != "browser-domains");
        let mut supplements = Vec::new();
        for entry in network.into_iter().chain(browser) {
            let category = entry
                .category
                .clone()
                .unwrap_or_else(|| self.determine_category(&entry.source).to_string());
            *category_sources.entry(category.clone()).or_default() += 1;
            let is_module = entry.source.ends_with(".sgmodule")
                || entry.source.ends_with(".module")
                || entry
                    .resolved_path(&self.root_dir)
                    .to_string_lossy()
                    .ends_with(".sgmodule")
                || entry
                    .resolved_path(&self.root_dir)
                    .to_string_lossy()
                    .ends_with(".module");

            let local_text;
            let mod_text = if entry.is_remote() {
                remote_contents.get(&entry.source).map(String::as_str)
            } else {
                local_text = fs::read_to_string(entry.resolved_path(&self.root_dir)).ok();
                local_text.as_deref()
            };

            let mod_text = match mod_text {
                Some(text) => text,
                None => {
                    println!(
                        "\x1b[0;33m[WARN]\x1b[0m   ⚠ Failed: {}",
                        entry.display_name(&self.root_dir)
                    );
                    failures.push(entry.display_name(&self.root_dir));
                    continue;
                }
            };
            let provenance = if entry.is_remote() {
                entry.source.clone()
            } else {
                entry.display_name(&self.root_dir)
            };

            if entry.source == super::browser_filter::SCAM_HOSTS {
                if entry.kind != "auto" || entry.policy != "REJECT" || category != "ThreatIntel" {
                    failures.push("Scam Blocklist: unreviewed source settings".into());
                    continue;
                }
                match super::browser_filter::scam_hosts(mod_text) {
                    Ok(rules) => {
                        println!(
                            "[INFO] Verified Scam Blocklist: {} unique hosts",
                            rules.len()
                        );
                        self.current_source = provenance;
                        for (line, rule) in rules {
                            self.current_line = line;
                            self.add_rule_line(&rule, &entry.policy, &category);
                        }
                    }
                    Err(error) => failures.push(format!("Scam Blocklist: {error}")),
                }
                continue;
            }

            if entry.kind == "browser-domains" {
                if super::browser_filter::category(&entry.source) != Some(category.as_str()) {
                    failures.push(format!(
                        "{}: browser source category is not reviewed",
                        entry.display_name(&self.root_dir)
                    ));
                    continue;
                }
                match super::browser_filter::project(
                    &entry.source,
                    mod_text,
                    &self.safety.protected_keywords,
                ) {
                    Ok(rules) => {
                        println!(
                            "[INFO] Projected {} browser filter host candidates: {}",
                            rules.len(),
                            entry.display_name(&self.root_dir)
                        );
                        let (extra, reviewed): (Vec<_>, Vec<_>) =
                            rules.into_iter().partition(|(_, rule)| {
                                rule.strip_prefix("DOMAIN,").is_some_and(|name| {
                                    super::browser_filter::supplement(&entry.source, name)
                                })
                            });
                        if !extra.is_empty() {
                            supplements.push(supplements::Supplement {
                                source: provenance.clone(),
                                category: category.clone(),
                                rules: extra,
                            });
                        }
                        self.current_source = provenance;
                        for (line, rule) in reviewed {
                            if super::browser_filter::skip_covered_hosts(&entry.source)
                                && let Some(host) = rule.strip_prefix("DOMAIN,")
                                && crate::dns_name::ancestors(host).any(|suffix| {
                                    self.seen_rules["REJECT"]
                                        .contains_key(&format!("DOMAIN-SUFFIX,{suffix}"))
                                })
                            {
                                continue;
                            }
                            self.current_line = line;
                            self.add_rule_line(&rule, &entry.policy, &category);
                        }
                    }
                    Err(error) => {
                        failures.push(format!("{}: {error}", entry.display_name(&self.root_dir)))
                    }
                }
                continue;
            }

            if entry.policy == "REJECT" {
                match super::feed::verify_rolling_feed(&entry.source, &category, mod_text) {
                    Ok(Some(feed)) => {
                        println!(
                            "[INFO] Verified rolling source {} version {}: {} declared entries match its complete body.",
                            feed.source, feed.version, feed.declared_entries
                        );
                        self.verified_rolling_feeds.insert(category.clone(), feed);
                    }
                    Ok(None) => {}
                    Err(error) => {
                        failures.push(format!("{}: {error}", entry.display_name(&self.root_dir)));
                        continue;
                    }
                }
            }

            if is_module {
                let has_rule_section = {
                    let mut has = false;
                    for line in mod_text.lines() {
                        let stripped = line.trim();
                        if stripped.starts_with('[')
                            && stripped.ends_with(']')
                            && !stripped.starts_with('#')
                        {
                            let name = &stripped[1..stripped.len() - 1];
                            if name == "Rule"
                                || name == "Adblock Plus"
                                || name.eq_ignore_ascii_case("IP Rewrite")
                            {
                                has = true;
                                break;
                            }
                        }
                    }
                    has
                };
                if !has_rule_section {
                    println!(
                        "\x1b[0;32m[INFO]\x1b[0m   ⊘ Skip (no [Rule] section, script/rewrite-only): {}",
                        entry.display_name(&self.root_dir)
                    );
                    continue;
                }
                println!(
                    "\x1b[0;32m[INFO]\x1b[0m Fetching source: {} (Category: {})",
                    entry.display_name(&self.root_dir),
                    category
                );
                self.extract_from_text(
                    mod_text,
                    &entry.policy,
                    &category,
                    false,
                    true,
                    &provenance,
                );
                println!(
                    "\x1b[0;32m[SUCCESS]\x1b[0m   ✓ {}",
                    entry.display_name(&self.root_dir)
                );
            } else {
                println!(
                    "\x1b[0;32m[INFO]\x1b[0m Fetching source: {} (Category: {})",
                    entry.display_name(&self.root_dir),
                    category
                );
                self.extract_source_text(
                    mod_text,
                    &entry.policy,
                    &category,
                    &provenance,
                    TextOptions {
                        domain_set: entry.kind == "domainset",
                        ..Default::default()
                    },
                );
                println!(
                    "\x1b[0;32m[SUCCESS]\x1b[0m   ✓ {}",
                    entry.display_name(&self.root_dir)
                );
            }
        }
        if failures.is_empty()
            && let Err(error) = supplements::apply(self, supplements)
        {
            failures.push(error);
        }
        self.verified_rolling_feeds
            .retain(|category, _| category_sources.get(category) == Some(&1));
        failures
    }

    fn source_exception_matcher(&self) -> Result<regex::RegexSet, String> {
        regex::RegexSet::new(self.source_exceptions.iter().map(|domain| {
            let pattern = regex::escape(domain)
                .replace("\\*", ".*")
                .replace("\\?", ".");
            format!("(?i)(?:^|\\.){pattern}$")
        }))
        .map_err(|error| format!("cannot compile AdGuard domain exceptions: {error}"))
    }

    fn split_rules<'a>(
        rules: &'a HashSet<String>,
        exceptions: &regex::RegexSet,
    ) -> [Vec<&'a str>; 3] {
        use crate::promax::rule::{RuleKind, SurgeRule};

        let mut parts = [Vec::new(), Vec::new(), Vec::new()];
        for rule in rules {
            let part = match SurgeRule::parse(rule) {
                Ok(parsed) => {
                    if matches!(
                        parsed.kind,
                        RuleKind::Domain | RuleKind::DomainSuffix | RuleKind::DomainWildcard
                    ) && exceptions.is_match(&parsed.payload)
                    {
                        continue;
                    }
                    match parsed.kind {
                        RuleKind::Domain
                        | RuleKind::DomainSuffix
                        | RuleKind::DomainKeyword
                        | RuleKind::DomainWildcard
                        | RuleKind::DomainRegex => 0,
                        RuleKind::IpCidr
                        | RuleKind::IpCidr6
                        | RuleKind::IpAsn
                        | RuleKind::GeoIp => 1,
                        _ => 2,
                    }
                }
                Err(_) => 2,
            };
            parts[part].push(rule.as_str());
        }
        for part in &mut parts {
            part.sort_unstable();
        }
        parts
    }

    #[cfg(test)]
    fn partition_rules<'a>(
        rules: &'a HashSet<String>,
        exceptions: &regex::RegexSet,
    ) -> [Vec<&'a str>; 3] {
        let mut parts = [("Local", Self::split_rules(rules, exceptions))];
        audit::compact(&mut parts, &audit::Evidence::default());
        let [(_, result)] = parts;
        result
    }

    fn generate_ruleset(
        &self,
    ) -> Result<(Vec<String>, Vec<crate::promax::artifact::GeneratedArtifact>), String> {
        self.render_rulesets(&mut audit::Report::default())
    }

    fn render_rulesets(
        &self,
        report: &mut audit::Report,
    ) -> Result<(Vec<String>, Vec<crate::promax::artifact::GeneratedArtifact>), String> {
        let mut generated_files = Vec::new();
        let mut artifacts = Vec::new();
        let adblock_dir = self.root_dir.join("rulesets/AdBlock");
        if !adblock_dir.exists() {
            let _ = fs::create_dir_all(&adblock_dir);
        }

        println!(
            "\x1b[0;32m[INFO]\x1b[0m Generating split rulesets in rulesets/AdBlock (≤{} rules/shard)",
            RULES_PER_SHARD
        );

        let exceptions = self.source_exception_matcher()?;
        let mut partitions: Vec<_> = CATEGORIES
            .iter()
            .map(|&category| {
                (
                    category,
                    Self::split_rules(&self.rules["REJECT"][category], &exceptions),
                )
            })
            .collect();
        *report = audit::compact(&mut partitions, &self.evidence);
        for (category, [domains, ips, other]) in partitions {
            if domains.is_empty() && ips.is_empty() && other.is_empty() {
                println!(
                    "\x1b[0;32m[INFO]\x1b[0m   ⊘ Skip shard for {}: no unique rules",
                    category
                );
                continue;
            }

            let meta = CATEGORY_META.get(category).unwrap();
            for (suffix, part_rules) in [("", domains), ("_ip", ips), ("_other_extra", other)] {
                // All four CNAME URLs are in deployed profiles. Repopulate each
                // with current data even when an upstream retirement shrinks the set.
                let cname = category == "Privacy_CNAME" && suffix.is_empty();
                let start = artifacts.len();
                let size = if cname {
                    part_rules
                        .len()
                        .div_ceil(crate::promax::artifact::CNAME_SHARDS)
                        .clamp(1, RULES_PER_SHARD)
                } else {
                    RULES_PER_SHARD
                };
                let chunk_count = part_rules.len().div_ceil(size);
                for (idx, chunk) in part_rules.chunks(size).enumerate() {
                    let filename = if suffix.is_empty() {
                        if chunk_count == 1 {
                            format!("AdBlock_{}.list", category)
                        } else {
                            format!("AdBlock_{}_{:02}.list", category, idx + 1)
                        }
                    } else if chunk_count == 1 {
                        format!("AdBlock_{}{}.list", category, suffix)
                    } else {
                        format!("AdBlock_{}{}_{:02}.list", category, suffix, idx + 1)
                    };
                    let shard_label = if chunk_count == 1 {
                        "1/1".to_string()
                    } else {
                        format!("{}/{}", idx + 1, chunk_count)
                    };

                    let mut out_str = format!(
                        "# Ruleset: AdBlock · {}\n# Purpose: {}\n# Category-Key: {}\n# Shard: {}\n# Total Rules: {}\n",
                        meta.label_zh,
                        meta.desc,
                        category,
                        shard_label,
                        chunk.len()
                    );
                    if category == "Advertising" && suffix.is_empty() {
                        out_str.push_str("# Selected exact hosts: hostsVN (c) 2026 BigDargon (MIT), YousList by yous (CC BY 4.0). Hub supplies REJECT.\n# Sources, changes and licenses: https://github.com/nowaytouse/script_hub/tree/master/rulesets/Sources/licenses\n");
                    }
                    for rule in chunk {
                        out_str.push_str(rule);
                        out_str.push('\n');
                    }
                    let rel_path = format!("rulesets/AdBlock/{filename}");
                    artifacts.push(crate::promax::artifact::GeneratedArtifact {
                        target: adblock_dir.join(&filename),
                        content: out_str,
                        kind: crate::promax::artifact::ArtifactKind::ExternalRuleset,
                    });
                    generated_files.push(rel_path);
                    println!(
                        "\x1b[0;32m[SUCCESS]\x1b[0m   ✓ {} ({} rules, {})",
                        filename,
                        chunk.len(),
                        meta.label_zh
                    );
                }
                // Compare the emitted union with the selected, post-exception
                // domain partition, including order and multiplicity.
                if cname
                    && !artifacts[start..]
                        .iter()
                        .flat_map(|item| item.content.lines())
                        .filter(|line| !line.starts_with('#'))
                        .eq(part_rules.iter().copied())
                {
                    return Err("CNAME output differs from the selected domains".into());
                }
            }
        }

        Ok((generated_files, artifacts))
    }

    fn stale_ruleset_shard_paths(
        &self,
        generated_files: &[String],
    ) -> Result<Vec<PathBuf>, String> {
        let catalog_path = self.root_dir.join("rulesets/AdBlock/catalog.json");
        let catalog = match fs::read_to_string(&catalog_path) {
            Ok(content) => content,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(format!("cannot read previous shard catalog: {error}")),
        };
        let value: serde_json::Value = serde_json::from_str(&catalog)
            .map_err(|error| format!("cannot parse previous shard catalog: {error}"))?;
        let shards = value["shards"]
            .as_array()
            .ok_or_else(|| "previous shard catalog is missing a shards array".to_string())?;
        let mut retired = HashSet::new();
        for shard in shards {
            let file = shard["file"]
                .as_str()
                .ok_or_else(|| "previous shard catalog contains a missing file path".to_string())?;
            let name = file.strip_prefix("rulesets/AdBlock/").ok_or_else(|| {
                format!("previous shard path is outside rulesets/AdBlock: {file}")
            })?;
            if name.contains('/')
                || name.contains('\\')
                || !Self::is_known_shard_filename(name)
                || Path::new(file).parent() != Some(Path::new("rulesets/AdBlock"))
            {
                return Err(format!(
                    "previous shard path is not a direct AdBlock shard: {file}"
                ));
            }
            if !generated_files.iter().any(|generated| generated == file) {
                retired.insert(file.to_string());
            }
        }
        Ok(retired
            .into_iter()
            .map(|file| self.root_dir.join(file))
            .collect())
    }

    fn prune_legacy_and_stale_rulesets(&self, stale_shards: &[PathBuf]) -> Result<(), String> {
        let frozen = inventory::frozen_shards(&self.root_dir)?;
        inventory::prune_projections(&self.root_dir, stale_shards)?;
        let mut retired = stale_shards.to_vec();
        retired.extend([
            self.root_dir.join("rulesets/RULE-SET/AdBlock.list"),
            self.root_dir.join("rulesets/RULE-SET/github/AdBlock.list"),
        ]);
        for path in retired {
            if frozen.contains(&path) {
                continue;
            }
            let parent = path.parent().ok_or_else(|| {
                format!("retired PROMAX artifact has no parent: {}", path.display())
            })?;
            let relative_parent = parent.strip_prefix(&self.root_dir).map_err(|_| {
                format!(
                    "retired PROMAX artifact escapes repository: {}",
                    path.display()
                )
            })?;
            let mut directory = self.root_dir.clone();
            let mut parent_missing = false;
            for component in relative_parent.components() {
                let std::path::Component::Normal(name) = component else {
                    return Err(format!(
                        "invalid retired PROMAX artifact parent: {}",
                        parent.display()
                    ));
                };
                directory.push(name);
                let metadata = match fs::symlink_metadata(&directory) {
                    Ok(metadata) => metadata,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        parent_missing = true;
                        break;
                    }
                    Err(error) => {
                        return Err(format!(
                            "cannot inspect retired PROMAX artifact parent {}: {error}",
                            directory.display()
                        ));
                    }
                };
                if metadata.file_type().is_symlink() || !metadata.is_dir() {
                    return Err(format!(
                        "refusing to prune through non-directory or symlink {}",
                        directory.display()
                    ));
                }
            }
            if parent_missing {
                continue;
            }
            match fs::remove_file(&path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(format!(
                        "cannot remove retired PROMAX artifact {}: {error}",
                        path.display()
                    ));
                }
            }
        }
        Ok(())
    }

    fn is_known_shard_filename(filename: &str) -> bool {
        let Some(body) = filename
            .strip_prefix("AdBlock_")
            .and_then(|stem| stem.strip_suffix(".list"))
        else {
            return false;
        };
        CATEGORIES.iter().any(|category| {
            if body == *category {
                return true;
            }
            let Some(suffix) = body.strip_prefix(&format!("{category}_")) else {
                return false;
            };
            if !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit()) {
                return true;
            }
            ["ip", "other_extra"].iter().any(|kind| {
                suffix == *kind
                    || suffix
                        .strip_prefix(&format!("{kind}_"))
                        .is_some_and(|index| {
                            !index.is_empty() && index.bytes().all(|byte| byte.is_ascii_digit())
                        })
            })
        })
    }

    fn prune_stale_split_artifacts(&self, generated_files: &HashSet<String>) {
        let split_dir = self.root_dir.join("modules/source/build/promax_splits");
        if !split_dir.is_dir() {
            return;
        }
        let mut removed = Vec::new();
        if let Ok(entries) = fs::read_dir(split_dir) {
            for entry in entries.map_while(Result::ok) {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.ends_with(".ad-extract.sgmodule")
                    && !generated_files.contains(&name)
                    && fs::remove_file(entry.path()).is_ok()
                {
                    removed.push(name);
                }
            }
        }
        if !removed.is_empty() {
            removed.sort();
            println!(
                "\x1b[0;32m[INFO]\x1b[0m Pruned {} stale PROMAX split artifact(s): {}",
                removed.len(),
                removed.join(", ")
            );
        }
    }

    fn integrate_functional_sections(
        &mut self,
        remote_contents: &HashMap<String, String>,
    ) -> Result<HashMap<String, usize>, String> {
        println!(
            "\x1b[0;32m[INFO]\x1b[0m ============================================================"
        );
        println!(
            "\x1b[0;32m[INFO]\x1b[0m 🚀 Integrating Functional Sections (Script / Rewrite / MITM)"
        );
        println!(
            "\x1b[0;32m[INFO]\x1b[0m ============================================================"
        );

        let mut counts_before = HashMap::new();
        for name in &[
            "URL Rewrite",
            "Map Local",
            "Script",
            "Body Rewrite",
            "Header Rewrite",
        ] {
            counts_before.insert(name.to_string(), self.sections.get(*name).unwrap().len());
        }
        let mitm_before = self.mitm_hosts.len();

        let (local_paths, remote_urls) = self.load_functional_source_paths()?;
        let mut seen_functional_content = HashSet::new();

        for u in remote_urls {
            let content = Self::functional_remote_payload(remote_contents, &u)?;
            let digest = format!("{:x}", md5::compute(content.as_bytes()));
            if !seen_functional_content.insert(digest) {
                println!("\x1b[0;32m[INFO]\x1b[0m   ⊘ Duplicate functional content: {u}");
                continue;
            }
            let parts: Vec<&str> = u.split('/').collect();
            println!(
                "\x1b[0;32m[INFO]\x1b[0m   + Functional remote: {}",
                parts.last().unwrap_or(&u.as_str())
            );
            let prepared = super::functional::prepare_functional_source(&u, content);
            self.extract_from_text(&prepared, "REJECT", "Local", true, false, &u);
        }

        // Current official app modules own their scripts; do not re-add stale aggregate copies.
        let official_app_scripts: HashSet<&str> =
            super::script_resources::required_resources(&self.sections["Script"].join("\n"))
                .into_iter()
                .filter(|url| url.starts_with("https://raw.githubusercontent.com/app2smile/"))
                .collect();
        for (path, ingest_mode) in local_paths {
            let tag = if ingest_mode == "split" {
                "split"
            } else {
                "full"
            };
            let rel = path
                .strip_prefix(&self.root_dir)
                .unwrap_or(&path)
                .to_string_lossy()
                .to_string();
            println!("\x1b[0;32m[INFO]\x1b[0m   + Functional ({}): {}", tag, rel);

            let content = fs::read_to_string(&path)
                .map_err(|error| format!("cannot read functional source {rel}: {error}"))?;
            let content = if path.ends_with("modules/source/local/BiliBili.ADBlock.sgmodule") {
                super::functional::resolve_bili_adblock_arguments(&content)?
            } else if path.ends_with("rulesets/Sources/LocalModules/IT之家去广告.beta.sgmodule")
            {
                super::functional::resolve_ithome_adblock_arguments(&content)?
            } else {
                content
            };
            let digest = format!("{:x}", md5::compute(content.as_bytes()));
            if !seen_functional_content.insert(digest) {
                println!("\x1b[0;32m[INFO]\x1b[0m   ⊘ Duplicate functional content: {rel}");
                continue;
            }
            let content = content
                .lines()
                .filter(|line| {
                    super::script_resources::script_resource_url(line)
                        .and_then(super::script_resources::app_resource_identity)
                        .is_none_or(|url| !official_app_scripts.contains(url))
                })
                .collect::<Vec<_>>()
                .join("\n");
            if ingest_mode == "split" {
                if let Some(filtered) = self.stage_promax_split_artifact(&path, &content, &rel) {
                    self.extract_from_text(&filtered, "REJECT", "Local", true, false, &rel);
                }
            } else {
                self.extract_from_text(&content, "REJECT", "Local", true, false, &rel);
            }
        }

        for section in [
            "URL Rewrite",
            "Map Local",
            "Script",
            "Body Rewrite",
            "Header Rewrite",
        ] {
            let lines = self.sections.get_mut(section).unwrap();
            *lines = crate::smart_cleanup::dedupe_section_lines_pub(section, lines);
        }
        let mut claimed_matchers = HashSet::new();
        for section in ["Map Local", "Body Rewrite", "URL Rewrite"] {
            self.sections.get_mut(section).unwrap().retain(|line| {
                crate::smart_cleanup::functional_matcher_key_pub(section, line)
                    .is_none_or(|matcher| claimed_matchers.insert(matcher))
            });
        }
        self.retain_referenced_mitm_hosts();
        self.optimize_runtime_sections();

        // Apply reviewed replacements before calculating the module header,
        // coverage checks and catalog statistics. Partial fixtures omit the catalog.
        let scripts = self.sections.get_mut("Script").unwrap();
        let complete = self
            .root_dir
            .join("modules/source/placements.json")
            .try_exists()
            .map_err(|e| e.to_string())?;
        *scripts = super::placements::project(scripts, complete)?;

        let mut added = HashMap::new();
        let mut summary_parts = Vec::new();
        for name in &[
            "URL Rewrite",
            "Map Local",
            "Script",
            "Body Rewrite",
            "Header Rewrite",
        ] {
            let before = *counts_before.get(*name).unwrap();
            let after = self.sections.get(*name).unwrap().len();
            let diff = after.saturating_sub(before);
            if diff > 0 {
                added.insert(name.to_string(), diff);
                summary_parts.push(format!("{}={}", name, diff));
            }
        }
        let diff_mitm = self.mitm_hosts.len() - mitm_before;
        if diff_mitm > 0 {
            added.insert("MITM".to_string(), diff_mitm);
            summary_parts.push(format!("MITM={}", diff_mitm));
        }

        let summary = if summary_parts.is_empty() {
            "no new lines".to_string()
        } else {
            summary_parts.join(", ")
        };
        println!(
            "\x1b[0;32m[SUCCESS]\x1b[0m Functional sections merged: {}",
            summary
        );
        Ok(added)
    }

    fn split_candidate_rejection(
        &self,
        section: &str,
        line: &str,
    ) -> Option<(String, crate::promax::safety::RiskClass)> {
        if let Some(error) =
            crate::promax::validation::validate_surge_section_line(section, line).first()
        {
            return Some((
                format!("invalid-functional-syntax:{}", error.code),
                crate::promax::safety::RiskClass::Invalid,
            ));
        }

        let decision = if section == "Rule" {
            let parsed = crate::promax::rule::SurgeRule::parse(line).ok()?;
            self.safety.decision(&parsed)
        } else if section == "MITM" {
            return None;
        } else {
            self.safety.functional_decision(line)
        };
        if let crate::promax::safety::SafetyDecision::Quarantine(reason) = decision {
            let risk = if reason.contains("protected")
                || matches!(
                    reason,
                    "broad-commerce-handler" | "sensitive-service-interception"
                ) {
                crate::promax::safety::RiskClass::ProtectedService
            } else {
                crate::promax::safety::RiskClass::BroadMedia
            };
            Some((reason.to_string(), risk))
        } else {
            None
        }
    }

    fn filter_split_mitm_hosts(
        &mut self,
        sections: &mut HashMap<String, Vec<String>>,
        source_label: &str,
        source_lines: &HashMap<(String, String), usize>,
    ) {
        let functional_lines: Vec<String> = sections
            .iter()
            .filter(|(section, _)| section.as_str() != "MITM")
            .flat_map(|(_, lines)| lines.iter().cloned())
            .collect();
        let host_patterns =
            crate::promax::safety::SafetyPolicy::functional_host_patterns(&functional_lines);
        let Some(mitm_lines) = sections.get_mut("MITM") else {
            return;
        };

        let mut filtered_lines = Vec::new();
        for line in mitm_lines.iter() {
            let source_line = *source_lines
                .get(&("MITM".to_string(), line.trim().to_string()))
                .unwrap_or(&0);
            let hosts = line
                .split_once('=')
                .map(|(_, hosts)| hosts)
                .unwrap_or("")
                .replace("%APPEND%", "")
                .replace("%INSERT%", "");
            let mut kept_hosts = Vec::new();
            for host in hosts
                .split(',')
                .map(str::trim)
                .filter(|host| !host.is_empty())
            {
                let rejection = if self.safety.hostname_is_protected(host)
                    && !self.safety.hostname_can_have_mainland_handler(host)
                {
                    Some((
                        "protected-mitm-host",
                        crate::promax::safety::RiskClass::ProtectedService,
                    ))
                } else if !self
                    .safety
                    .hostname_is_referenced_by_patterns(host, &host_patterns)
                {
                    Some((
                        "unreferenced-mitm-host",
                        crate::promax::safety::RiskClass::BroadMedia,
                    ))
                } else {
                    None
                };
                if let Some((reason, risk)) = rejection {
                    self.quarantine
                        .push(crate::promax::safety::QuarantineRecord {
                            source: source_label.to_string(),
                            line: source_line,
                            candidate: host.to_string(),
                            reason: reason.to_string(),
                            risk,
                        });
                } else {
                    kept_hosts.push(host.to_string());
                }
            }
            if !kept_hosts.is_empty() {
                filtered_lines.push(format!("hostname = %APPEND% {}", kept_hosts.join(", ")));
            }
        }
        *mitm_lines = filtered_lines;
    }

    fn stage_promax_split_artifact(
        &mut self,
        source_path: &Path,
        text: &str,
        source_label: &str,
    ) -> Option<String> {
        let stem = source_path
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .to_string();
        let safe_stem = Regex::new(r"[^\w\u4e00-\u9fff.-]+")
            .unwrap()
            .replace_all(&stem, "_")
            .to_string();
        let out_dir = self.root_dir.join("modules/source/build/promax_splits");
        let out_path = out_dir.join(format!("{}.ad-extract.sgmodule", safe_stem));
        if self
            .split_artifacts
            .iter()
            .any(|artifact| artifact.target == out_path)
        {
            println!(
                "\x1b[0;32m[INFO]\x1b[0m   ↳ split artifact already staged for {}",
                safe_stem
            );
            return None;
        }

        {
            let (mut ad_sections, mut stats) = crate::smart_cleanup::split_module_sections_pub(
                source_path.to_str().unwrap(),
                text,
            );
            let original_kept = *stats.get("kept_lines").unwrap_or(&0);
            let mut source_lines = HashMap::new();
            let mut current_section = String::new();
            for (index, raw_line) in text.lines().enumerate() {
                let stripped = raw_line.trim();
                if stripped.starts_with('[') && stripped.ends_with(']') {
                    current_section = stripped[1..stripped.len() - 1].to_string();
                } else if !stripped.is_empty() && !stripped.starts_with('#') {
                    source_lines
                        .entry((current_section.clone(), stripped.to_string()))
                        .or_insert(index + 1);
                }
            }
            for (section, lines) in &mut ad_sections {
                for line in lines.iter_mut() {
                    if let Some(reviewed) = reviewed_section_line(section, line) {
                        *line = reviewed;
                    }
                }
                lines.retain(|line| {
                    let rejection = self.split_candidate_rejection(section, line);
                    if let Some((reason, risk)) = rejection {
                        self.quarantine
                            .push(crate::promax::safety::QuarantineRecord {
                                source: source_label.to_string(),
                                line: *source_lines
                                    .get(&(section.clone(), line.trim().to_string()))
                                    .unwrap_or(&0),
                                candidate: line.trim().to_string(),
                                reason,
                                risk,
                            });
                        false
                    } else {
                        true
                    }
                });
                *lines = crate::smart_cleanup::dedupe_section_lines_pub(section, lines);
            }
            self.filter_split_mitm_hosts(&mut ad_sections, source_label, &source_lines);
            ad_sections.retain(|_, lines| !lines.is_empty());
            let filtered_kept: usize = ad_sections.values().map(Vec::len).sum();
            let filtered_out = original_kept.saturating_sub(filtered_kept);
            stats.insert("kept_lines".to_string(), filtered_kept);
            *stats.entry("skipped_lines".to_string()).or_insert(0) += filtered_out;
            let kept = *stats.get("kept_lines").unwrap_or(&0);
            let total = *stats.get("total_lines").unwrap_or(&0);
            if kept == 0 {
                return None;
            }
            let _ = fs::create_dir_all(&out_dir);

            let note = format!(
                "从混合模块拆出的去广告行 {}/{}；解锁/增强仍留在原模块",
                kept, total
            );

            let formatted =
                crate::smart_cleanup::format_split_module_pub(source_label, &ad_sections, &note);
            let rel = out_path
                .strip_prefix(&self.root_dir)
                .unwrap_or(&out_path)
                .to_string_lossy()
                .to_string();
            self.split_artifacts
                .push(crate::promax::artifact::GeneratedArtifact {
                    target: out_path,
                    content: formatted.clone(),
                    kind: crate::promax::artifact::ArtifactKind::Surge,
                });
            println!(
                "\x1b[0;32m[INFO]\x1b[0m   ↳ split artifact: {} ({}/{} lines)",
                rel, kept, total
            );
            Some(formatted)
        }
    }

    fn functional_local_has_payload(path: &Path, content: &str) -> bool {
        super::functional::has_active_payload(content)
            || (path.ends_with("modules/source/local/YouTube.ADBlock.sgmodule")
                && content.lines().any(|line| {
                    let line = line.trim();
                    line.starts_with("hostname =")
                        && super::validation::validate_surge_section_line("MITM", line).is_empty()
                })
                && super::validation::validate_surge_module(content).is_empty())
    }

    fn functional_remote_payload<'a>(
        contents: &'a HashMap<String, String>,
        url: &str,
    ) -> Result<&'a str, String> {
        contents
            .get(url)
            .filter(|body| super::functional::has_active_payload(body))
            .map(String::as_str)
            .ok_or_else(|| {
                format!(
                    "missing or inactive functional module: {}",
                    crate::redact_url(url)
                )
            })
    }

    fn load_functional_source_paths(&self) -> Result<FunctionalSources, String> {
        let mut paths = Vec::new();
        let mut remote_urls = Vec::new();
        let mut seen = HashSet::new();

        let root = self
            .root_dir
            .canonicalize()
            .map_err(|error| format!("cannot resolve PROMAX root: {error}"))?;
        let manifest = root.join(FUNCTIONAL_MANIFEST);
        let content = fs::read_to_string(&manifest)
            .map_err(|error| format!("cannot read {FUNCTIONAL_MANIFEST}: {error}"))?;
        for (index, line) in content.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if line.starts_with("http://") || line.starts_with("https://") {
                remote_urls.push(line.to_string());
                continue;
            }
            let norm = manifest
                .parent()
                .unwrap()
                .join(line)
                .canonicalize()
                .map_err(|error| {
                    format!(
                        "{FUNCTIONAL_MANIFEST}:{} cannot resolve {line}: {error}",
                        index + 1
                    )
                })?;
            if !norm.starts_with(&root) || !norm.is_file() {
                return Err(format!(
                    "{FUNCTIONAL_MANIFEST}:{} expected a file inside the repository: {line}",
                    index + 1
                ));
            }
            if !seen.insert(norm.clone()) {
                continue;
            }
            let body = fs::read_to_string(&norm).map_err(|error| {
                format!(
                    "{FUNCTIONAL_MANIFEST}:{} cannot read {line}: {error}",
                    index + 1
                )
            })?;
            // The YouTube split can legitimately have only MITM hosts. Optional
            // discovered files may also be metadata-only after rules extraction.
            if !Self::functional_local_has_payload(&norm, &body) {
                return Err(format!(
                    "{FUNCTIONAL_MANIFEST}:{} no usable entries in {line}",
                    index + 1
                ));
            }
            let mode = self.resolve_module_ingest_mode(&norm, true);
            if mode == "skip" {
                return Err(format!(
                    "{FUNCTIONAL_MANIFEST}:{} declared source is not eligible for PROMAX: {line}",
                    index + 1
                ));
            }
            paths.push((norm, mode));
        }

        for relative in ["modules/source/local", "rulesets/Sources/LocalModules"] {
            let entries = match fs::read_dir(root.join(relative)) {
                Ok(entries) => entries,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => {
                    return Err(format!(
                        "cannot read functional source directory {relative}: {error}"
                    ));
                }
            };
            let mut files = entries
                .map(|entry| entry.map(|entry| entry.path()))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| {
                    format!("cannot list functional source directory {relative}: {error}")
                })?;
            files.sort();
            for file in files {
                if file.ends_with("script_hub.surge.sgmodule")
                    && relative == "rulesets/Sources/LocalModules"
                {
                    continue;
                }
                if !matches!(
                    file.extension().and_then(|ext| ext.to_str()),
                    Some("sgmodule" | "module")
                ) {
                    continue;
                }
                let norm = file.canonicalize().map_err(|error| {
                    format!(
                        "cannot resolve functional source {}: {error}",
                        file.display()
                    )
                })?;
                if !norm.starts_with(&root) {
                    return Err(format!(
                        "functional source escapes repository: {}",
                        file.display()
                    ));
                }
                if seen.insert(norm.clone()) {
                    let mode = self.resolve_module_ingest_mode(&norm, false);
                    if mode != "skip" {
                        paths.push((norm, mode));
                    }
                }
            }
        }

        let split_n = paths.iter().filter(|(_, m)| *m == "split").count();
        println!(
            "\x1b[0;32m[INFO]\x1b[0m Resolved {} functional module(s) ({} mixed→line-split), {} remote URL(s)",
            paths.len(),
            split_n,
            remote_urls.len()
        );
        Ok((paths, remote_urls))
    }

    fn generate_catalog_artifacts(
        &self,
        generated_rulesets: &[String],
        ruleset_artifacts: &[crate::promax::artifact::GeneratedArtifact],
    ) -> Vec<crate::promax::artifact::GeneratedArtifact> {
        let now = crate::publication_now()
            .strftime("%Y-%m-%d %H:%M:%S")
            .to_string();

        let surge_promax_cdn = super::SURGE_PROMAX_PATH;
        let surge_promax_github = super::SURGE_PROMAX_RAW_PATH;

        let sr_promax_cdn = "modules/shadowrocket/head_expanse/🚫 Universal Ad-Blocking Rules Dependency Component PROMAX (Kali-style).module";
        let sr_promax_github = "modules/shadowrocket/head_expanse/github/🚫 Universal Ad-Blocking Rules Dependency Component PROMAX (Kali-style).module";

        let mut modules = BTreeMap::new();
        modules.insert(
            "surge_promax_cdn".to_string(),
            CatalogItem {
                path: surge_promax_cdn.to_string(),
                install_url: format!(
                    "{}{}",
                    CDN_BASE_URL,
                    percent_encoding::utf8_percent_encode(
                        surge_promax_cdn,
                        percent_encoding::NON_ALPHANUMERIC
                    )
                ),
                url_source: "cdn".to_string(),
                note: "CDN 兼容链接（如遇 403，请选用 GitHub Raw）".to_string(),
            },
        );
        modules.insert(
            "surge_promax_github".to_string(),
            CatalogItem {
                path: surge_promax_github.to_string(),
                install_url: format!(
                    "{}{}",
                    GITHUB_RAW_URL,
                    percent_encoding::utf8_percent_encode(
                        surge_promax_github,
                        percent_encoding::NON_ALPHANUMERIC
                    )
                ),
                url_source: "github".to_string(),
                note: "GitHub Raw 版（推荐，内部规则集默认使用 Raw）".to_string(),
            },
        );
        modules.insert(
            "shadowrocket_promax_cdn".to_string(),
            CatalogItem {
                path: sr_promax_cdn.to_string(),
                install_url: format!(
                    "{}{}",
                    CDN_BASE_URL,
                    percent_encoding::utf8_percent_encode(
                        sr_promax_cdn,
                        percent_encoding::NON_ALPHANUMERIC
                    )
                ),
                url_source: "cdn".to_string(),
                note: "CDN 加速版（推荐，12-24h 缓存延迟）".to_string(),
            },
        );
        modules.insert(
            "shadowrocket_promax_github".to_string(),
            CatalogItem {
                path: sr_promax_github.to_string(),
                install_url: format!(
                    "{}{}",
                    GITHUB_RAW_URL,
                    percent_encoding::utf8_percent_encode(
                        sr_promax_github,
                        percent_encoding::NON_ALPHANUMERIC
                    )
                ),
                url_source: "github".to_string(),
                note: "GitHub Raw 版（即时更新，内部规则集也用 GitHub Raw）".to_string(),
            },
        );

        let mut artifacts_by_path = HashMap::with_capacity(ruleset_artifacts.len());
        for artifact in ruleset_artifacts {
            artifacts_by_path
                .entry(&artifact.target)
                .or_insert(artifact);
        }
        let mut shards = Vec::new();
        for rs_path in generated_rulesets {
            let filename = rs_path.split('/').next_back().unwrap();
            let category = Self::category_from_filename(filename);
            let meta = CATEGORY_META.get(category).unwrap();
            let shard_index = SHARD_INDEX_RE
                .captures(filename)
                .and_then(|caps| caps[1].parse::<usize>().ok())
                .unwrap_or(1);
            let full_path = self.root_dir.join(rs_path);
            let rule_count = artifacts_by_path
                .get(&full_path)
                .map(|artifact| {
                    artifact
                        .content
                        .lines()
                        .filter(|line| !line.trim().is_empty() && !line.trim().starts_with('#'))
                        .count()
                })
                .unwrap_or(0);

            let encoded =
                percent_encoding::utf8_percent_encode(rs_path, percent_encoding::NON_ALPHANUMERIC)
                    .to_string();
            shards.push(ShardItem {
                file: rs_path.clone(),
                category: category.to_string(),
                label_zh: meta.label_zh.to_string(),
                purpose: meta.desc.to_string(),
                shard_index,
                rule_count,
                cdn_url: format!("{}{}", CDN_BASE_URL, encoded),
                github_url: format!("{}{}", GITHUB_RAW_URL, encoded),
            });
        }

        let mut functional_stats = BTreeMap::new();
        for (k, v) in &self.sections {
            functional_stats.insert(k.clone(), v.len());
        }
        if !self.mitm_hosts.is_empty() {
            functional_stats.insert("MITM".to_string(), self.mitm_hosts.len());
        }

        let catalog_data = CatalogJson {
            updated: now.clone(),
            rules_per_shard_max: RULES_PER_SHARD,
            modules,
            manifest: "rulesets/Sources/Links/AdBlock_sources.list".to_string(),
            functional_manifest: "rulesets/Sources/Links/AdBlock_functional_sources.list"
                .to_string(),
            functional_sections: functional_stats,
            verified_rolling_feeds: self.verified_rolling_feeds.clone(),
            shards,
        };

        let catalog_path = self.root_dir.join("rulesets/AdBlock/catalog.json");
        let json_str = serde_json::to_string_pretty(&catalog_data).unwrap();

        let readme = render_catalog_readme(&catalog_data);
        let readme_path = self.root_dir.join("rulesets/AdBlock/README.md");
        vec![
            crate::promax::artifact::GeneratedArtifact {
                target: catalog_path,
                content: format!("{}\n", json_str),
                kind: crate::promax::artifact::ArtifactKind::Metadata,
            },
            crate::promax::artifact::GeneratedArtifact {
                target: readme_path,
                content: readme,
                kind: crate::promax::artifact::ArtifactKind::Metadata,
            },
        ]
    }

    fn ip_rewrite_rules(&self) -> Vec<(u8, String, crate::promax::rule::SurgeRule)> {
        use crate::promax::rule::SurgeRule;
        use crate::promax::safety::{IpNetwork, SafetyDecision};

        let exceptions: Vec<_> = ["DIRECT", "REJECT-NO-DROP"]
            .iter()
            .flat_map(|policy| self.rules[*policy].values())
            .flatten()
            .filter_map(|raw| SurgeRule::parse(raw).ok())
            .filter(|rule| rule.ip_rewrite_target().is_some())
            .filter_map(|rule| IpNetwork::parse(&rule.payload))
            .collect();
        let mut candidates = Vec::new();
        for (policy, priority) in [("REJECT", 1), ("REJECT-DROP", 2)] {
            for raw in self.rules[policy].values().flatten() {
                if !raw.starts_with("IP-CIDR,") && !raw.starts_with("IP-CIDR6,") {
                    continue;
                }
                let Ok(mut rule) = SurgeRule::parse(raw) else {
                    continue;
                };
                if rule.options.iter().any(|option| option != "NO-RESOLVE") {
                    continue;
                }
                let Some(target) = rule.ip_rewrite_target() else {
                    continue;
                };
                if !self
                    .ip_rewrite_candidates
                    .get(policy)
                    .is_some_and(|targets| targets.contains(&target))
                {
                    continue;
                }
                if self.safety.decision(&rule) != SafetyDecision::Keep {
                    continue;
                }
                let reviewed = policy == "REJECT-DROP" && self.reviewed_ip_drops.contains(&target);
                if !reviewed
                    && IpNetwork::parse(&rule.payload).is_some_and(|network| {
                        exceptions
                            .iter()
                            .any(|exception| exception.overlaps(network))
                    })
                {
                    continue;
                }
                // Match the existing IP policy order, not longest-prefix or blanket DROP precedence.
                let priority = if reviewed { 0 } else { priority };
                rule.policy = Some(policy.to_string());
                rule.prevent_dns_resolution();
                candidates.push((priority, target, rule));
            }
        }
        candidates.sort_by(|left, right| {
            (&left.0, &left.1, &left.2.payload).cmp(&(&right.0, &right.1, &right.2.payload))
        });
        let mut seen = HashSet::new();
        candidates.retain(|(_, target, _)| seen.insert(target.clone()));
        candidates
    }

    #[cfg(test)]
    fn generate_module(
        &self,
        generated_rulesets: &[String],
        url_source: &str,
    ) -> crate::promax::artifact::GeneratedArtifact {
        let [cdn, github] = self.generate_modules(generated_rulesets, &[]).unwrap();
        match url_source {
            "cdn" => cdn,
            "github" => github,
            _ => panic!("unexpected mirror: {url_source}"),
        }
    }

    fn generate_modules(
        &self,
        generated_rulesets: &[String],
        artifacts: &[crate::promax::artifact::GeneratedArtifact],
    ) -> Result<[crate::promax::artifact::GeneratedArtifact; 2], String> {
        let current_date = crate::publication_now().strftime("%Y-%m-%d").to_string();
        let complex_prefixes = ["URL-REGEX,", "USER-AGENT,", "PROCESS-NAME,", "DEST-PORT,"];

        // Validate each shard, order rules and compute pre-matching once. Both
        // delivery channels are projections of this same rule program.
        let base_url = GITHUB_RAW_URL;
        let ip_rewrites = self.ip_rewrite_rules();

        let mut inline_shards = HashMap::new();
        let mut inline_targets = HashSet::new();
        for path in generated_rulesets {
            let name = path.rsplit('/').next().unwrap_or(path);
            let is_ip = name.ends_with("_ip.list")
                || name.rsplit_once("_ip_").is_some_and(|(_, suffix)| {
                    suffix.strip_suffix(".list").is_some_and(|index| {
                        !index.is_empty() && index.bytes().all(|b| b.is_ascii_digit())
                    })
                });
            if !is_ip {
                continue;
            }
            let mut matches = artifacts
                .iter()
                .filter(|artifact| artifact.target == self.root_dir.join(path));
            let artifact = matches
                .next()
                .ok_or_else(|| format!("missing staged IP ruleset: {path}"))?;
            if matches.next().is_some()
                || artifact.kind != crate::promax::artifact::ArtifactKind::ExternalRuleset
            {
                return Err(format!("ambiguous or invalid staged IP ruleset: {path}"));
            }
            let mut rows = Vec::new();
            for line in artifact
                .content
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty() && !line.starts_with('#'))
            {
                let mut rule = crate::promax::rule::SurgeRule::parse(line)
                    .map_err(|error| format!("invalid staged IP ruleset {path}: {error}"))?;
                if !matches!(
                    rule.kind,
                    crate::promax::rule::RuleKind::IpCidr
                        | crate::promax::rule::RuleKind::IpCidr6
                        | crate::promax::rule::RuleKind::IpAsn
                        | crate::promax::rule::RuleKind::GeoIp
                ) || rule.policy.is_some()
                    || rule.options.iter().any(|option| option != "NO-RESOLVE")
                {
                    return Err(format!("invalid staged IP ruleset entry in {path}: {line}"));
                }
                let target = rule.ip_rewrite_target();
                if let Some(target) = &target {
                    inline_targets.insert(target.clone());
                }
                rule.prevent_dns_resolution();
                rule.options.push("PRE-MATCHING".to_string());
                let key = target.unwrap_or_else(|| format!("{:?},{}", rule.kind, rule.payload));
                rows.push((key, rule.render_module("REJECT")));
            }
            if rows.is_empty() {
                return Err(format!("empty staged IP ruleset: {path}"));
            }
            inline_shards.insert(path.clone(), rows);
        }

        let shard_count = generated_rulesets.len() - inline_shards.len();
        let mut rule_lines = Vec::new();
        if !ip_rewrites.is_empty() {
            rule_lines.push("# IP Rewrite is VIF-only; proxy-server requests still need these no-resolve rules.".to_string());
            rule_lines.extend(
                ip_rewrites
                    .iter()
                    .filter(|(priority, _, _)| *priority == 0)
                    .map(|(_, _, rule)| rule.render_module("REJECT-DROP")),
            );
        }
        rule_lines.push("# --- SYNCED PORT RULES START ---".to_string());
        rule_lines.push("# Automated update from ports source".to_string());

        let ports_source = self
            .root_dir
            .join("rulesets/Sources/conf/SurgeConf_DirectPorts.list");
        let port_rules = if ports_source.exists() {
            crate::firewall_sync::read_port_rules(&ports_source)?
        } else {
            Vec::new()
        };
        let port_count = port_rules.len();
        rule_lines.extend(port_rules);

        rule_lines.push("# --- SYNCED PORT RULES END ---".to_string());
        let domain_position = rule_lines.len();
        let mut actions = DomainActions::default();
        rule_lines.extend(vec![
            "# HTTPDNS rules are compiled from the maintained AdBlock source manifest.".to_string(),
            "# Split REJECT Rulesets (purpose-grouped; see rulesets/AdBlock/README.md)".to_string(),
        ]);

        rule_lines.extend(
            ip_rewrites
                .iter()
                .filter(|(priority, target, _)| *priority == 1 && !inline_targets.contains(target))
                .map(|(_, _, rule)| rule.render_module("REJECT")),
        );

        let mut shards_by_category: HashMap<String, Vec<String>> = HashMap::new();
        for rs_path in generated_rulesets {
            let cat = Self::category_from_filename(rs_path.split('/').next_back().unwrap());
            shards_by_category
                .entry(cat.to_string())
                .or_default()
                .push(rs_path.clone());
        }

        let mut seen_inline = HashSet::new();
        for category in CATEGORIES {
            if let Some(paths) = shards_by_category.get_mut(*category) {
                if paths.is_empty() {
                    continue;
                }
                let meta = CATEGORY_META.get(*category).unwrap();
                rule_lines.push(format!("# ── {} · {} ──", meta.label_zh, meta.desc));
                paths.sort_by_key(|p| {
                    let name = p.split('/').next_back().unwrap();
                    let shard_index = SHARD_INDEX_RE
                        .captures(name)
                        .and_then(|caps| caps[1].parse::<usize>().ok())
                        .unwrap_or(0);
                    (shard_index, name.to_string())
                });
                for rs_path in paths {
                    if let Some(rows) = inline_shards.get(rs_path) {
                        for (key, line) in rows {
                            if seen_inline.insert(key.clone()) {
                                rule_lines.push(line.clone());
                            }
                        }
                    } else {
                        rule_lines.push(super::matching::binding(
                            &format!("{base_url}{rs_path}"),
                            false,
                        ));
                    }
                }
            }
        }

        if artifacts
            .iter()
            .any(|artifact| artifact.target == self.root_dir.join(super::threat_intel::DROP_PATH))
        {
            rule_lines.push(super::threat_intel::binding(base_url));
        }
        rule_lines.extend(
            ip_rewrites
                .iter()
                .filter(|(priority, _, _)| *priority == 2)
                .map(|(_, _, rule)| rule.render_module("REJECT-DROP")),
        );
        let promoted: HashSet<_> = ip_rewrites
            .iter()
            .map(|(_, target, rule)| (rule.policy.as_deref().unwrap(), target.as_str()))
            .collect();

        // Every upstream, including DROP/NO-DROP lists, must pass the same
        // whitelist and safety checks before its rules reach the module.

        let mut complex_seen = HashSet::new();
        let active_cats: HashSet<&str> = CATEGORIES.iter().cloned().collect();
        for policy in &["REJECT", "REJECT-DROP", "REJECT-NO-DROP"] {
            let mut pool = HashSet::new();
            for cat in &active_cats {
                let Some(rules_in_cat) = self.rules.get(*policy).unwrap().get(*cat) else {
                    continue;
                };
                pool.extend(rules_in_cat.iter().map(String::as_str).filter(|rule| {
                    *policy != "REJECT"
                        || complex_prefixes
                            .iter()
                            .any(|prefix| rule.starts_with(prefix))
                }));
            }
            if pool.is_empty() {
                continue;
            }
            let mut candidates = Vec::new();
            for r in pool {
                if *policy != "REJECT" {
                    use crate::promax::rule::{RuleKind, SurgeRule};
                    let rule = SurgeRule::parse(r).map_err(|e| e.to_string())?;
                    if matches!(
                        rule.kind,
                        RuleKind::Domain
                            | RuleKind::DomainSuffix
                            | RuleKind::DomainWildcard
                            | RuleKind::DomainKeyword
                    ) {
                        actions.insert(rule.kind.as_str(), &rule.payload, policy)?;
                        continue;
                    }
                    if rule
                        .ip_rewrite_target()
                        .is_some_and(|target| promoted.contains(&(*policy, target.as_str())))
                    {
                        continue;
                    }
                }
                candidates.push(r);
            }
            if candidates.is_empty() {
                continue;
            }
            rule_lines.push(format!(
                "# Merged {} complex rules ({})",
                policy,
                candidates.len()
            ));
            candidates.sort();
            for raw in candidates {
                if let Some(line) = self.attach_policy(raw, policy)
                    && complex_seen.insert(line.clone())
                {
                    rule_lines.push(line);
                }
            }
        }
        if !actions.0.is_empty() {
            rule_lines.splice(
                domain_position..domain_position,
                std::iter::once(
                    "# Explicit domain actions before ordinary REJECT providers".to_string(),
                )
                .chain(actions.0.into_values()),
            );
        }
        let rule_lines = crate::smart_cleanup::dedupe_section_lines_pub("Rule", &rule_lines);

        let mut functional_sections = Vec::new();
        let mut func_counts = Vec::new();
        if port_count > 0 {
            func_counts.push(format!("Port Reject={port_count}"));
        }
        if !ip_rewrites.is_empty() {
            functional_sections.push(crate::smart_cleanup::ModuleSectionPub {
                name: "IP Rewrite".to_string(),
                lines: ip_rewrites
                    .iter()
                    .map(|(_, target, rule)| {
                        format!(
                            "{target} = {}",
                            if rule.policy.as_deref() == Some("REJECT-DROP") {
                                "drop"
                            } else {
                                "reject"
                            }
                        )
                    })
                    .collect(),
            });
            func_counts.push(format!("IP Rewrite={}", ip_rewrites.len()));
        }
        for sec_name in SECTION_ORDER {
            if *sec_name == "Rule"
                || *sec_name == "MITM"
                || *sec_name == "General"
                || *sec_name == "Host"
            {
                continue;
            }
            let lines = self.sections.get(*sec_name).unwrap();
            if lines.is_empty() {
                continue;
            }
            // optimize_runtime_sections already finalized and deduplicated scripts.
            // Re-aligning them here would change the signed-off placement rows.
            let deduped = if *sec_name == "Script" {
                lines.clone()
            } else {
                crate::smart_cleanup::dedupe_section_lines_pub(sec_name, lines)
            };
            if !deduped.is_empty() {
                functional_sections.push(crate::smart_cleanup::ModuleSectionPub {
                    name: sec_name.to_string(),
                    lines: deduped.clone(),
                });
                func_counts.push(format!("{}={}", sec_name, deduped.len()));
            }
        }

        if !self.mitm_hosts.is_empty() {
            let mut hosts: Vec<String> = self.mitm_hosts.iter().cloned().collect();
            hosts.sort();
            let mitm_line = format!("hostname = %APPEND% {}", hosts.join(", "));
            functional_sections.push(crate::smart_cleanup::ModuleSectionPub {
                name: "MITM".to_string(),
                lines: vec![mitm_line],
            });
            func_counts.push(format!("MITM={}", self.mitm_hosts.len()));
        }

        let mut all_sections = vec![crate::smart_cleanup::ModuleSectionPub {
            name: "Rule".to_string(),
            lines: rule_lines,
        }];
        all_sections.extend(functional_sections);
        all_sections = crate::smart_cleanup::merge_mitm_hosts_pub(&all_sections);
        let func_summary = if func_counts.is_empty() {
            "无脚本层".to_string()
        } else {
            func_counts.join(", ")
        };
        let name = format!(
            "🚫 Universal Ad-Blocking Rules (PROMAX) - [{}]",
            current_date
        );
        let desc = format!(
            "按用途分片({}片) + 应用内去广告({}); 索引 rulesets/AdBlock/catalog.json",
            shard_count, func_summary
        );
        let tag = if port_count > 0 {
            "AdBlock, Firewall, Dependency, HTTPDNS, Script"
        } else {
            "AdBlock, Dependency, HTTPDNS, Script"
        }
        .to_string();

        let mut header_meta = HashMap::new();
        header_meta.insert("name".to_string(), name);
        header_meta.insert("desc".to_string(), desc);
        header_meta.insert("author".to_string(), "ScriptHub-Automated".to_string());
        header_meta.insert(
            "icon".to_string(),
            "https://cdn.jsdelivr.net/gh/luestr/IconResource@main/Other_icon/120px/KeLee.png"
                .to_string(),
        );
        header_meta.insert("category".to_string(), GROUP_HEAD_EXPANSE.to_string());
        header_meta.insert("tag".to_string(), tag);
        header_meta.insert(
            "date".to_string(),
            crate::publication_now()
                .strftime("%Y-%m-%d %H:%M:%S")
                .to_string(),
        );

        let mut header_lines = crate::smart_cleanup::format_header_pub(&header_meta);
        if !ip_rewrites.is_empty() {
            header_lines.push("#!requirement=CORE_VERSION>=6010000".to_string());
        }
        header_lines.push(
            "# app2smile/rules + AdGuard CNAME + Steven Black original hosts: MIT; notices: rulesets/Sources/licenses/README.md"
                .to_string(),
        );
        let module_content = super::inline::organize(&crate::smart_cleanup::format_module_pub(
            &header_lines,
            &all_sections,
            false,
        ));

        let phases = super::matching::Phases::from_artifacts(&self.root_dir, artifacts);
        let program = phases.project(&module_content);
        Ok([
            (super::SURGE_PROMAX_PATH, true),
            (super::SURGE_PROMAX_RAW_PATH, false),
        ]
        .map(
            |(path, use_cdn)| crate::promax::artifact::GeneratedArtifact {
                target: self.root_dir.join(path),
                content: crate::url_rewriter::module_variant(&program, use_cdn),
                kind: crate::promax::artifact::ArtifactKind::Surge,
            },
        ))
    }

    fn attach_policy(&self, rule: &str, policy: &str) -> Option<String> {
        let mut parsed = crate::promax::rule::SurgeRule::parse(rule).ok()?;
        parsed.policy = Some(policy.to_ascii_uppercase());
        // Modules precede consumer routing rules: never resolve a domain just
        // to test an IP block supplied by PROMAX (including future upstreams).
        parsed.prevent_dns_resolution();
        Some(parsed.render_module(policy))
    }

    pub fn merge(&mut self, execute: bool) -> bool {
        println!(
            "\x1b[0;32m[INFO]\x1b[0m ============================================================"
        );
        println!("\x1b[0;32m[INFO]\x1b[0m 🚀 AdBlock Module Consolidation (Canonical Rebuild)");
        println!(
            "\x1b[0;32m[INFO]\x1b[0m ============================================================"
        );

        if let Err(error) = self.load_whitelist() {
            println!(
                "\x1b[0;31m[ERROR]\x1b[0m Refusing PROMAX build without safety whitelist: {error}"
            );
            return false;
        }
        self.evidence = match audit::Evidence::load(&self.root_dir) {
            Ok(evidence) => evidence,
            Err(error) => {
                eprintln!("[ERROR] Cannot audit PROMAX routes: {error}");
                return false;
            }
        };
        self.load_hashes();

        let mut source_entries = match self.load_source_entries() {
            Ok(entries) => entries,
            Err(error) => {
                eprintln!("[ERROR] Refusing partial PROMAX build: {error}");
                return false;
            }
        };
        let consensus = match ip_consensus::configured(&source_entries) {
            Ok(enabled) => enabled,
            Err(error) => {
                eprintln!("[ERROR] {error}");
                return false;
            }
        };

        let priority_map: HashMap<String, usize> = CATEGORIES
            .iter()
            .enumerate()
            .map(|(i, &c)| (c.to_string(), i))
            .collect();
        source_entries.sort_by_key(|e| {
            let cat = e
                .category
                .as_deref()
                .unwrap_or_else(|| self.determine_category(&e.source));
            *priority_map.get(cat).unwrap_or(&99)
        });

        let official = [super::drop_feed::DROP_V4, super::drop_feed::DROP_V6];
        let drop_sources: Vec<_> = source_entries
            .iter()
            .filter(|e| e.kind == "spamhaus-drop" || official.contains(&e.source.as_str()))
            .collect();
        let drop_artifact = if drop_sources.is_empty()
            && !self.root_dir.join(super::threat_intel::DROP_PATH).exists()
        {
            None
        } else if drop_sources.len() == 2
            && official.iter().all(|url| {
                drop_sources.iter().any(|e| {
                    e.source == *url
                        && e.kind == "spamhaus-drop"
                        && e.policy == "REJECT"
                        && e.category.as_deref() == Some("ThreatIntel")
                })
            })
        {
            match super::threat_intel::stage_for_build(&self.root_dir, &self.safety) {
                Ok(artifact) => Some(artifact),
                Err(error) => {
                    eprintln!("[ERROR] DROP refresh failed; published files unchanged: {error}");
                    return false;
                }
            }
        } else {
            eprintln!("[ERROR] DROP requires the two official feeds with REJECT/ThreatIntel");
            return false;
        };
        let remote_contents = match self.download_remote_contents(&source_entries) {
            Ok(contents) => contents,
            Err(failures) => {
                for failure in &failures {
                    println!(
                        "\x1b[0;31m[ERROR]\x1b[0m PROMAX source download failed: {} ({})",
                        crate::redact_url(&failure.url),
                        failure.error
                    );
                }
                println!(
                    "\x1b[0;31m[ERROR]\x1b[0m Refusing partial PROMAX build after {} download failure(s).",
                    failures.len()
                );
                return false;
            }
        };

        println!("\x1b[0;32m[INFO]\x1b[0m Integrating Local AdBlock Sources");
        let local_dir = self.root_dir.join("modules/source/local");
        if local_dir.is_dir()
            && let Ok(entries) = fs::read_dir(&local_dir)
        {
            let mut files: Vec<PathBuf> = entries.map_while(Result::ok).map(|e| e.path()).collect();
            files.sort();
            for f in files {
                let name = f.file_name().unwrap().to_string_lossy().to_string();
                if name.ends_with(".sgmodule") || name.ends_with(".module") {
                    println!(
                        "\x1b[0;32m[INFO]\x1b[0m   + Rules from local source: {}",
                        name
                    );
                    self.extract_from_file(&f, "REJECT", "Local", false, true);
                }
            }
        }

        println!("\x1b[0;32m[INFO]\x1b[0m Integrating App AdBlock Rules (LocalModules)");
        let local_modules_dir = self.root_dir.join("rulesets/Sources/LocalModules");
        if local_modules_dir.is_dir()
            && let Ok(entries) = fs::read_dir(&local_modules_dir)
        {
            let mut files: Vec<PathBuf> = entries.map_while(Result::ok).map(|e| e.path()).collect();
            files.sort();
            for f in files {
                let name = f.file_name().unwrap().to_string_lossy().to_string();
                if !name.ends_with(".sgmodule") && !name.ends_with(".module") {
                    continue;
                }
                let mode = self.resolve_module_ingest_mode(&f, false);
                if mode == "skip" {
                    continue;
                }
                println!(
                    "\x1b[0;32m[INFO]\x1b[0m   + Rules from LocalModules ({}): {}",
                    mode, name
                );
                self.extract_from_file(&f, "REJECT", "Local", false, true);
            }
        }

        println!("\x1b[0;32m[INFO]\x1b[0m Fetching Canonical AdBlock Sources");
        let mut failures = self.process_source_entries(&source_entries, &remote_contents);
        if consensus
            && failures.is_empty()
            && let Err(error) = self.add_consensus_ips(
                &remote_contents,
                drop_artifact
                    .as_ref()
                    .map_or("", |artifact| artifact.content.as_str()),
            )
        {
            eprintln!("[ERROR] IP consensus: {error}");
            failures.push(error);
        }

        if !failures.is_empty() {
            for reason in &failures {
                eprintln!("[ERROR] PROMAX source: {reason}");
            }
            println!(
                "\x1b[0;31m[ERROR]\x1b[0m Refusing partial PROMAX build after {} source failure(s).",
                failures.len()
            );
            return false;
        }

        if execute {
            self.functional_stats = match self.integrate_functional_sections(&remote_contents) {
                Ok(stats) => stats,
                Err(error) => {
                    eprintln!("[ERROR] Refusing functional PROMAX generation: {error}");
                    return false;
                }
            };
            let mut report = audit::Report::default();
            let (generated_rulesets, mut artifacts) = match self.render_rulesets(&mut report) {
                Ok(generated) => generated,
                Err(error) => {
                    eprintln!("[ERROR] Refusing PROMAX generation: {error}");
                    return false;
                }
            };
            if let Err(error) = crate::promax::artifact::validate_coverage_floor_with_rolling(
                &self.root_dir,
                &artifacts,
                &self.verified_rolling_feeds,
            ) {
                println!("\x1b[0;31m[ERROR]\x1b[0m Refusing PROMAX coverage regression: {error}");
                return false;
            }
            let lineage = self.lineage.report(&self.seen_rules["REJECT"], &artifacts);
            self.seen_rules.clear();
            artifacts.extend(self.generate_catalog_artifacts(&generated_rulesets, &artifacts));
            match report.artifact(&self.root_dir) {
                Ok(artifact) => artifacts.push(artifact),
                Err(error) => {
                    eprintln!("[ERROR] Cannot publish PROMAX audit: {error}");
                    return false;
                }
            }
            artifacts.extend(drop_artifact);
            let generated_splits: HashSet<String> = self
                .split_artifacts
                .iter()
                .filter_map(|artifact| {
                    artifact
                        .target
                        .file_name()
                        .map(|name| name.to_string_lossy().to_string())
                })
                .collect();
            artifacts.append(&mut self.split_artifacts);

            println!("\x1b[0;32m[INFO]\x1b[0m Rendering PROMAX Surge artifacts...");
            match self.generate_modules(&generated_rulesets, &artifacts) {
                Ok(modules) => artifacts.extend(modules),
                Err(error) => {
                    eprintln!("[ERROR] Refusing PROMAX generation: {error}");
                    return false;
                }
            }
            if let Some(text) = remote_contents.get("https://cdn.jsdelivr.net/gh/privacy-protection-tools/anti-AD@master/discretion/pcdn.txt") {
                match studio::peer_index(&self.root_dir, text) {
                    Ok(index) => artifacts.push(index),
                    Err(error) => {
                        eprintln!("[ERROR] Cannot publish Studio provenance: {error}");
                        return false;
                    }
                }
            }
            if self.root_dir.join(studio_live::INDEX).exists() {
                match studio_live::stage(&self.root_dir, &remote_contents, &artifacts) {
                    Ok(index) => artifacts.push(index),
                    Err(error) => crate::runtime::progress::report_incomplete_refresh(&format!(
                        "{error}. Keeping the previous Studio evidence index."
                    )),
                }
            }
            let stale_shards = match self.stale_ruleset_shard_paths(&generated_rulesets) {
                Ok(paths) => paths,
                Err(error) => {
                    println!("\x1b[0;31m[ERROR]\x1b[0m Refusing PROMAX publication: {error}");
                    return false;
                }
            };
            if let Err(error) = crate::promax::artifact::publish_artifacts(
                &self.root_dir,
                &artifacts,
                &self.quarantine,
            ) {
                println!("\x1b[0;31m[ERROR]\x1b[0m Refusing PROMAX publication: {error}");
                return false;
            }
            if let Err(error) = self.prune_legacy_and_stale_rulesets(&stale_shards) {
                println!(
                    "\x1b[0;31m[ERROR]\x1b[0m PROMAX publication completed but retired artifact cleanup failed: {error}"
                );
                return false;
            }
            self.prune_stale_split_artifacts(&generated_splits);
            lineage::save(&self.root_dir, lineage);
            println!(
                "\x1b[0;32m[SUCCESS]\x1b[0m Published validated PROMAX artifacts as one transaction."
            );

            let mut local_source_paths = Vec::new();
            for e in &source_entries {
                if !e.is_remote() {
                    local_source_paths.push(e.resolved_path(&self.root_dir));
                }
            }

            // Build input hashes
            let mut unique_local = HashSet::new();
            for p in local_source_paths {
                unique_local.insert(p);
            }

            let mut input_hashes = HashMap::new();
            for p in unique_local {
                if p.exists()
                    && let Ok(rel) = p.strip_prefix(&self.root_dir)
                    && let Ok(bytes) = fs::read(&p)
                {
                    let digest = md5::compute(bytes);
                    input_hashes.insert(rel.to_string_lossy().to_string(), format!("{:x}", digest));
                }
            }
            self.save_hashes(&input_hashes);
        } else {
            println!("\x1b[0;32m[INFO]\x1b[0m Dry Run Mode - Generation skipped.");
        }

        println!(
            "\x1b[0;32m[SUCCESS]\x1b[0m AdBlock merge completed successfully without failures."
        );

        true
    }
}

pub fn run_adblock_manager(root_dir: &str, execute: bool) -> bool {
    let root_path = PathBuf::from(root_dir);
    let mut manager = AdBlockManager::new(root_path);
    manager.merge(execute)
}

fn rewrite_module_rule_sets(
    content: &str,
    old_categories: &HashMap<String, String>,
    new_paths: &HashMap<String, Vec<String>>,
) -> Result<String, String> {
    let mut output = String::with_capacity(content.len());
    let mut expanded = HashSet::new();
    for line in content.split_inclusive('\n') {
        let body = line.trim_end_matches(['\r', '\n']);
        let ending = &line[body.len()..];
        let trimmed = body.trim_start();
        if !trimmed.starts_with("RULE-SET,") {
            output.push_str(line);
            continue;
        }
        let matching = old_categories
            .iter()
            .filter(|(path, _)| body.contains(path.as_str()))
            .max_by_key(|(path, _)| path.len());
        let Some((old_path, category)) = matching else {
            if body.contains("rulesets/AdBlock/") {
                return Err(format!(
                    "module contains an unlisted PROMAX shard reference: {body}"
                ));
            }
            output.push_str(line);
            continue;
        };
        let start = body.find(old_path).expect("matched path is present");
        let end = start + old_path.len();
        let prefix = &body[..start];
        let suffix = &body[end..];
        let key = format!("{category}\0{prefix}\0{suffix}");
        if !expanded.insert(key) {
            continue;
        }
        let paths = new_paths
            .get(category)
            .ok_or_else(|| format!("no migrated PROMAX shards for category {category}"))?;
        for path in paths {
            output.push_str(prefix);
            output.push_str(path);
            output.push_str(suffix);
            output.push_str(ending);
        }
    }
    Ok(output)
}

fn ensure_migration_target_inside_root(root: &Path, target: &Path) -> Result<(), String> {
    let parent = target
        .parent()
        .ok_or_else(|| format!("migration target has no parent: {}", target.display()))?;
    let resolved = parent.canonicalize().map_err(|error| {
        format!(
            "cannot resolve migration target parent {}: {error}",
            parent.display()
        )
    })?;
    if !resolved.starts_with(root) {
        return Err(format!(
            "migration target escapes root: {}",
            target.display()
        ));
    }
    Ok(())
}

/// Refreshes only the published README from the local catalog and validated shards, without network access.
pub fn refresh_published_index(root: &Path) -> Result<(), String> {
    let root = root
        .canonicalize()
        .map_err(|error| format!("cannot resolve index root: {error}"))?;
    let catalog_path = root.join("rulesets/AdBlock/catalog.json");
    ensure_migration_target_inside_root(&root, &catalog_path)?;
    let content = fs::read_to_string(&catalog_path)
        .map_err(|error| format!("cannot read PROMAX catalog: {error}"))?;
    let catalog: CatalogJson = serde_json::from_str(&content)
        .map_err(|error| format!("cannot parse PROMAX catalog: {error}"))?;
    let module_keys = [
        "surge_promax_cdn",
        "surge_promax_github",
        "shadowrocket_promax_cdn",
        "shadowrocket_promax_github",
    ];
    if catalog.shards.is_empty()
        || catalog.modules.len() != module_keys.len()
        || module_keys
            .iter()
            .any(|key| !catalog.modules.contains_key(*key))
    {
        return Err("PROMAX catalog is missing published shards or modules".to_string());
    }
    let inventory = inventory::classify(&root, &catalog)?;
    for shard in &catalog.shards {
        let relative = Path::new(&shard.file);
        let target = root.join(relative);
        ensure_migration_target_inside_root(&root, &target)?;
        let content = fs::read_to_string(&target)
            .map_err(|error| format!("cannot read published shard {}: {error}", shard.file))?;
        inventory.check_header(shard, &content)?;
        let count = content
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with(['#', ';', '/']))
            .collect::<HashSet<_>>()
            .len();
        if count == 0
            || count != shard.rule_count
            || !crate::promax::validation::validate_external_ruleset(&content).is_empty()
        {
            return Err(format!("published shard {} failed validation", shard.file));
        }
    }
    let target = root.join("rulesets/AdBlock/README.md");
    ensure_migration_target_inside_root(&root, &target)?;
    crate::promax::artifact::publish_generated_artifacts(
        &root,
        &[crate::promax::artifact::GeneratedArtifact {
            target,
            content: render_catalog_readme(&catalog),
            kind: crate::promax::artifact::ArtifactKind::Metadata,
        }],
    )
}

fn update_migration_readme(content: &str, shards: &[serde_json::Value]) -> Result<String, String> {
    const ENGLISH_HEADER: &str = "| Category | File | Rules | CDN | GitHub |";
    let (header, header_start) = [ENGLISH_HEADER, "| 用途 | 文件 | 规则数 | CDN | GitHub |"]
        .into_iter()
        .find_map(|header| content.find(header).map(|start| (header, start)))
        .ok_or_else(|| "PROMAX README is missing the current-shards table".to_string())?;
    let mut body_start = header_start + header.len();
    if content[body_start..].starts_with("\r\n") {
        body_start += 2;
    } else if content[body_start..].starts_with('\n') {
        body_start += 1;
    }
    let next_start = content[body_start..]
        .find("\n## ")
        .map(|offset| body_start + offset)
        .ok_or_else(|| "PROMAX README is missing the following section marker".to_string())?;
    let mut rows = "| --- | --- | --- | --- | --- |\n".to_string();
    for shard in shards {
        let label = shard[if header == ENGLISH_HEADER {
            "category"
        } else {
            "label_zh"
        }]
        .as_str()
        .unwrap_or_default();
        let file = shard["file"].as_str().unwrap_or_default();
        let count = shard["rule_count"].as_u64().unwrap_or_default();
        let cdn = shard["cdn_url"].as_str().unwrap_or_default();
        let github = shard["github_url"].as_str().unwrap_or_default();
        rows.push_str(&format!(
            "| {label} | `{file}` | {count} | [CDN]({cdn}) | [GitHub]({github}) |\n"
        ));
    }
    let mut updated = String::with_capacity(content.len() + rows.len());
    updated.push_str(&content[..body_start]);
    updated.push_str(&rows);
    updated.push_str(&content[next_start..]);
    Ok(updated)
}

/// Mechanically split the published, validated PROMAX shards without fetching sources.
pub fn migrate_published_rule_layout(root: &Path) -> Result<(), String> {
    let root = root
        .canonicalize()
        .map_err(|error| format!("cannot resolve migration root: {error}"))?;
    let catalog_path = root.join("rulesets/AdBlock/catalog.json");
    ensure_migration_target_inside_root(&root, &catalog_path)?;
    let catalog_content = fs::read_to_string(&catalog_path)
        .map_err(|error| format!("cannot read PROMAX catalog: {error}"))?;
    let mut catalog: serde_json::Value = serde_json::from_str(&catalog_content)
        .map_err(|error| format!("cannot parse PROMAX catalog: {error}"))?;
    let old_shards = catalog["shards"]
        .as_array()
        .ok_or_else(|| "PROMAX catalog is missing its shard list".to_string())?;
    if old_shards.is_empty() {
        return Err("PROMAX catalog has no published shards to migrate".to_string());
    }

    let mut manager = AdBlockManager::new(root.clone());
    let mut old_categories = HashMap::new();
    let mut source_rules = HashMap::<String, HashSet<String>>::new();
    let mut source_counts = HashMap::<String, usize>::new();
    for shard in old_shards {
        let file = shard["file"]
            .as_str()
            .ok_or_else(|| "PROMAX catalog contains a shard without a file path".to_string())?;
        let category = shard["category"]
            .as_str()
            .filter(|category| CATEGORIES.contains(category))
            .ok_or_else(|| format!("PROMAX catalog contains an unknown shard category: {file}"))?;
        let name = file
            .strip_prefix("rulesets/AdBlock/")
            .ok_or_else(|| format!("PROMAX shard is outside rulesets/AdBlock: {file}"))?;
        if name.contains('/')
            || name.contains('\\')
            || !AdBlockManager::is_known_shard_filename(name)
            || Path::new(file).parent() != Some(Path::new("rulesets/AdBlock"))
            || AdBlockManager::category_from_filename(name) != category
            || old_categories
                .insert(file.to_string(), category.to_string())
                .is_some()
        {
            return Err(format!(
                "invalid or duplicate PROMAX catalog shard path: {file}"
            ));
        }
        let shard_path = root.join(file);
        ensure_migration_target_inside_root(&root, &shard_path)?;
        let content = fs::read_to_string(&shard_path)
            .map_err(|error| format!("cannot read published shard {file}: {error}"))?;
        let validation = crate::promax::validation::validate_external_ruleset(&content);
        if !validation.is_empty() {
            return Err(format!("published shard {file} no longer validates"));
        }
        let expected_count = shard["rule_count"]
            .as_u64()
            .and_then(|count| usize::try_from(count).ok())
            .ok_or_else(|| format!("PROMAX catalog has an invalid rule count for {file}"))?;
        let mut count = 0usize;
        for line in content.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            crate::promax::rule::SurgeRule::parse(line)
                .map_err(|error| format!("invalid rule in {file}: {error}"))?;
            count = count.saturating_add(1);
            source_rules
                .entry(category.to_string())
                .or_default()
                .insert(line.to_string());
            manager
                .rules
                .get_mut("REJECT")
                .and_then(|policies| policies.get_mut(category))
                .ok_or_else(|| format!("PROMAX category is unavailable: {category}"))?
                .insert(line.to_string());
        }
        if count != expected_count {
            return Err(format!(
                "published shard {file} has {count} rules but catalog records {expected_count}"
            ));
        }
        *source_counts.entry(category.to_string()).or_default() += count;
    }

    let (generated_files, mut artifacts) = manager.generate_ruleset()?;
    let mut new_paths = HashMap::<String, Vec<String>>::new();
    let mut migrated_rules = HashMap::<String, HashSet<String>>::new();
    let mut migrated_counts = HashMap::<String, usize>::new();
    let mut new_shards = Vec::new();
    for artifact in &artifacts {
        let category = artifact
            .content
            .lines()
            .find_map(|line| line.strip_prefix("# Category-Key: "))
            .ok_or_else(|| {
                format!(
                    "generated shard has no category key: {}",
                    artifact.target.display()
                )
            })?;
        let category_meta = CATEGORY_META
            .get(category)
            .ok_or_else(|| format!("generated shard has unknown category {category}"))?;
        let relative = artifact
            .target
            .strip_prefix(&root)
            .map_err(|_| {
                format!(
                    "generated shard escapes migration root: {}",
                    artifact.target.display()
                )
            })?
            .to_string_lossy()
            .replace(std::path::MAIN_SEPARATOR, "/");
        let count = artifact
            .content
            .lines()
            .filter(|line| !line.trim().is_empty() && !line.trim().starts_with('#'))
            .count();
        let rules = migrated_rules.entry(category.to_string()).or_default();
        for line in artifact.content.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            rules.insert(line.to_string());
        }
        *migrated_counts.entry(category.to_string()).or_default() += count;
        new_paths
            .entry(category.to_string())
            .or_default()
            .push(relative.clone());
        let shard_index = SHARD_INDEX_RE
            .captures(&relative)
            .and_then(|captures| captures[1].parse::<usize>().ok())
            .unwrap_or(1);
        let encoded =
            percent_encoding::utf8_percent_encode(&relative, percent_encoding::NON_ALPHANUMERIC);
        new_shards.push(serde_json::json!({
            "file": relative,
            "category": category,
            "label_zh": category_meta.label_zh,
            "purpose": category_meta.desc,
            "shard_index": shard_index,
            "rule_count": count,
            "cdn_url": format!("{}{}", CDN_BASE_URL, encoded),
            "github_url": format!("{}{}", GITHUB_RAW_URL, encoded),
        }));
    }
    if migrated_rules != source_rules || migrated_counts != source_counts {
        return Err("PROMAX shard migration changed a category rule set or count".to_string());
    }

    let readme_path = root.join("rulesets/AdBlock/README.md");
    if readme_path.is_file() {
        ensure_migration_target_inside_root(&root, &readme_path)?;
        let readme = fs::read_to_string(&readme_path)
            .map_err(|error| format!("cannot read PROMAX README: {error}"))?;
        artifacts.push(crate::promax::artifact::GeneratedArtifact {
            target: readme_path,
            content: update_migration_readme(&readme, &new_shards)?,
            kind: crate::promax::artifact::ArtifactKind::Metadata,
        });
    }

    let modules = catalog["modules"]
        .as_object()
        .ok_or_else(|| "PROMAX catalog is missing its module map".to_string())?;
    let mut module_paths = modules
        .values()
        .map(|module| {
            module["path"]
                .as_str()
                .ok_or_else(|| "PROMAX catalog contains a module without a path".to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    module_paths.sort_unstable();
    if module_paths.is_empty() {
        return Err("PROMAX catalog has no modules to migrate".to_string());
    }
    let phases = super::matching::Phases::from_artifacts(&root, &artifacts);
    for relative in module_paths {
        if relative.contains('\\')
            || Path::new(relative).is_absolute()
            || Path::new(relative)
                .components()
                .any(|component| !matches!(component, std::path::Component::Normal(_)))
            || !relative.starts_with("modules/")
        {
            return Err(format!("invalid PROMAX module path in catalog: {relative}"));
        }
        let target = root.join(relative);
        ensure_migration_target_inside_root(&root, &target)?;
        let content = fs::read_to_string(&target)
            .map_err(|error| format!("cannot read PROMAX module {relative}: {error}"))?;
        let content = crate::url_rewriter::surge_options::project(
            &content,
            !relative.contains("/github/"),
            false,
        );
        let migrated = rewrite_module_rule_sets(&content, &old_categories, &new_paths)?;
        let kind = match target.extension().and_then(|extension| extension.to_str()) {
            Some("sgmodule") => crate::promax::artifact::ArtifactKind::Surge,
            Some("module") => crate::promax::artifact::ArtifactKind::Shadowrocket,
            _ => return Err(format!("unsupported PROMAX module artifact: {relative}")),
        };
        artifacts.push(crate::promax::artifact::GeneratedArtifact {
            target,
            content: if kind == crate::promax::artifact::ArtifactKind::Surge {
                phases.project(&migrated)
            } else {
                migrated
            },
            kind,
        });
    }

    catalog["shards"] = serde_json::Value::Array(new_shards);
    artifacts.push(crate::promax::artifact::GeneratedArtifact {
        target: catalog_path,
        content: format!(
            "{}\n",
            serde_json::to_string_pretty(&catalog).map_err(|error| error.to_string())?
        ),
        kind: crate::promax::artifact::ArtifactKind::Metadata,
    });
    let stale_shards = manager.stale_ruleset_shard_paths(&generated_files)?;
    crate::promax::artifact::publish_generated_artifacts(&root, &artifacts)?;
    manager.prune_legacy_and_stale_rulesets(&stale_shards)?;
    Ok(())
}

#[cfg(test)]
mod financial_tests;
#[cfg(test)]
mod tests;
