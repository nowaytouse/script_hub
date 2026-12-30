//! Audit the shared REJECT catalog after upstream exceptions, before sharding.
//! Positive routing data is evidence for review, never blanket permission.
use super::*;
use crate::dns_name::{ancestors, is_dotted_ascii_host};
use crate::promax::rule::{RuleKind, SurgeRule};
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Evidence {
    routes: HashMap<String, &'static str>,
    eligible: BTreeSet<String>,
    veto: HashSet<String>,
}

#[derive(Default, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Report {
    pub(super) automatic_whitelist: BTreeSet<String>,
    pub(super) applied: BTreeSet<String>,
    pub(super) review_only: BTreeMap<String, String>,
    #[serde(default)]
    reviewed_blocked: BTreeMap<String, Review>,
    pub(super) redundant_by_category: BTreeMap<String, usize>,
}

impl Report {
    pub(super) fn artifact(
        &self,
        root: &Path,
    ) -> Result<crate::promax::artifact::GeneratedArtifact, String> {
        use crate::promax::artifact::{ArtifactKind, GeneratedArtifact};
        println!(
            "[AUDIT] PROMAX: {} eligible exact hosts, {} applied, {} reviewed blocks, {} review only, {} redundant domain rules removed",
            self.automatic_whitelist.len(),
            self.applied.len(),
            self.reviewed_blocked.len(),
            self.review_only.len(),
            self.redundant_by_category.values().sum::<usize>()
        );
        Ok(GeneratedArtifact {
            target: root.join("rulesets/AdBlock/audit.json"),
            content: serde_json::to_string_pretty(self).map_err(|e| e.to_string())? + "\n",
            kind: ArtifactKind::Metadata,
        })
    }
}

// Only a single reviewed operational label on a first-party root is eligible.
// No registrable-domain guessing, shared hosting, API/CDN or wildcard grants.
fn service_endpoint(host: &str) -> bool {
    let Some((role, root)) = host.split_once('.') else {
        return false;
    };
    match role {
        "download" | "downloads" => matches!(
            root,
            "amd.com"
                | "nvidia.com"
                | "docker.com"
                | "jetbrains.com"
                | "epicgames.com"
                | "microsoft.com"
                | "visualstudio.microsoft.com"
                | "windowsupdate.com"
                | "xbox.com"
                | "unity3d.com"
        ),
        "accounts" | "account" | "login" | "signin" | "auth" => matches!(
            root,
            "google.com"
                | "microsoft.com"
                | "microsoftonline.com"
                | "live.com"
                | "github.com"
                | "openai.com"
                | "paypal.com"
                | "epicgames.com"
        ),
        "checkout" => matches!(root, "paypal.com" | "stripe.com"),
        _ => false,
    }
}

impl Evidence {
    pub(super) fn load(root: &Path) -> Result<Self, String> {
        let mut evidence = Self::default();
        for source in [
            "Sources/custom/DownloadDirect_manual.list",
            "Sources/custom/GitHub_manual.list",
            "Sources/custom/Microsoft_manual.list",
            "Sources/custom/Google_manual.list",
            "RULE-SET/Microsoft_direct.list",
            "RULE-SET/Microsoft_proxy.list",
            "RULE-SET/Google.list",
            "RULE-SET/PayPal.list",
            "RULE-SET/AI_direct.list",
            "RULE-SET/AI_proxy.list",
            "RULE-SET/Gaming_Download.list",
            "RULE-SET/Gaming_Play.list",
            "RULE-SET/Gaming_Web.list",
            "Sources/compiled/CDN.list",
            "RULE-SET/Direct.list",
            "RULE-SET/GlobalProxy.list",
        ] {
            let path = root.join("rulesets").join(source);
            if !path.try_exists().map_err(|e| e.to_string())? {
                continue;
            }
            let text = crate::filesystem::read_public_bounded(root, &path, 32 * 1024 * 1024)?;
            let trusted = !matches!(
                source,
                "Sources/compiled/CDN.list" | "RULE-SET/Direct.list" | "RULE-SET/GlobalProxy.list"
            );
            for line in text.lines() {
                let Some((kind, raw)) = line.trim().split_once(',') else {
                    continue;
                };
                if !matches!(kind, "DOMAIN" | "DOMAIN-SUFFIX")
                    || !is_dotted_ascii_host(raw)
                    || crate::is_ruleset_watermark(raw)
                {
                    continue;
                }
                let host = raw.to_ascii_lowercase();
                if trusted && service_endpoint(&host) {
                    evidence.eligible.insert(host.clone());
                }
                // General fallback routes only contribute review candidates.
                if trusted
                    || matches!(
                        host.split('.').next(),
                        Some(
                            "login"
                                | "auth"
                                | "checkout"
                                | "account"
                                | "download"
                                | "api"
                                | "accounts"
                                | "signin"
                                | "store"
                                | "passport"
                        )
                    )
                {
                    evidence.routes.entry(host).or_insert(source);
                }
            }
        }
        Ok(evidence)
    }

    // Observe before first-source deduplication so an identical later threat
    // or privacy rule always vetoes an automatic exception.
    pub(super) fn observe(&mut self, rule: &SurgeRule, policy: &str, category: &str) {
        if self.eligible.is_empty() {
            return;
        }
        match rule.kind {
            RuleKind::Domain => {
                let host = rule.payload.to_ascii_lowercase();
                if self.eligible.contains(&host)
                    && (policy != "REJECT"
                        || !matches!(category, "Advertising" | "AntiAD")
                        || !rule.options.is_empty()
                        || crate::promax::safety::is_reviewed_exact_privacy_domain(rule)
                        || crate::promax::safety::is_mainland_ad_or_telemetry_domain(rule))
                {
                    self.veto.insert(host);
                }
            }
            RuleKind::DomainSuffix if policy != "REJECT" || !rule.options.is_empty() => {
                self.veto.extend(
                    self.eligible
                        .iter()
                        .filter(|host| {
                            ancestors(host).any(|p| p.eq_ignore_ascii_case(&rule.payload))
                        })
                        .cloned(),
                );
            }
            _ => {}
        }
    }
}

pub(super) type Partitions<'a> = (&'static str, [Vec<&'a str>; 3]);

// Use a separate bit for extended matching. All other option combinations,
// IP ranges, regexes and logical rules retain their original semantics.
fn key(row: &str) -> Option<(bool, Cow<'_, str>, u8)> {
    let (kind, value) = row.split_once(',')?;
    let suffix = match kind {
        "DOMAIN" => false,
        "DOMAIN-SUFFIX" => true,
        _ => return None,
    };
    let (host, bit) = match value.split_once(',') {
        None => (value, 1),
        Some((host, "extended-matching")) => (host, 2),
        _ => return None,
    };
    if !host.contains('.') {
        return None;
    }
    let host = if host.bytes().any(|b| b.is_ascii_uppercase()) {
        Cow::Owned(host.to_ascii_lowercase())
    } else {
        Cow::Borrowed(host)
    };
    Some((suffix, host, bit))
}

pub(super) fn compact(parts: &mut [Partitions<'_>], evidence: &Evidence) -> Report {
    let mut report = Report::default();
    // Borrow the host text from the sorted partitions. Parent suffixes must
    // be indexed before any child is removed, regardless of source order.
    let mut suffixes: HashMap<Cow<'_, str>, u8> = HashMap::new();
    for &row in parts.iter().flat_map(|(_, p)| p[0].iter()) {
        if let Some((true, host, bit)) = key(row) {
            *suffixes.entry(host).or_default() |= bit;
        }
    }
    report.automatic_whitelist = evidence
        .eligible
        .iter()
        .filter(|h| !evidence.veto.contains(*h) && !ancestors(h).any(|a| suffixes.contains_key(a)))
        .cloned()
        .collect();

    let mut conflicts = Conflicts::new(evidence);
    let mut exact: HashMap<Cow<'_, str>, u8> = HashMap::new();
    for (category, parts) in parts {
        let mut redundant = 0usize;
        parts[0].retain(|&row| {
            let Some((suffix, host, bit)) = key(row) else {
                return true;
            };
            if ancestors(&host)
                .skip(usize::from(suffix))
                .take_while(|s| s.contains('.'))
                .any(|a| suffixes.get(a).is_some_and(|bits| bits & bit != 0))
            {
                redundant += 1;
                return false;
            }
            if !suffix
                && bit == 1
                && matches!(*category, "Advertising" | "AntiAD")
                && report.automatic_whitelist.contains(host.as_ref())
            {
                report.applied.insert(host.into_owned());
                return false;
            }
            conflicts.observe(&host, category, row);
            // Higher bits mark the first surviving copy in category order.
            let flags = if suffix {
                suffixes.get_mut(host.as_ref()).unwrap()
            } else {
                exact.entry(host).or_default()
            };
            if *flags & (bit << 2) != 0 {
                redundant += 1;
                return false;
            }
            *flags |= bit << 2;
            true
        });
        if redundant > 0 {
            report
                .redundant_by_category
                .insert((*category).to_string(), redundant);
        }
    }
    conflicts.resolve(evidence, &mut report);
    report
}

// A review describes an existing block. It can never create a block or exception.
// A new route, parent, matcher, option or category invalidates the decision.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Review {
    source: String,
    hits: BTreeSet<String>,
    reason: String,
}

static REVIEWS: Lazy<BTreeMap<String, Review>> = Lazy::new(|| {
    serde_json::from_str(include_str!("audit_reviews.json")).expect("invalid review registry")
});

struct Conflicts<'a> {
    watched: HashSet<&'a str>,
    hits: HashMap<String, BTreeSet<String>>,
}

impl<'a> Conflicts<'a> {
    fn new(evidence: &'a Evidence) -> Self {
        Self {
            watched: evidence.routes.keys().flat_map(|h| ancestors(h)).collect(),
            hits: HashMap::new(),
        }
    }
    fn observe(&mut self, host: &str, category: &str, row: &str) {
        if self.watched.contains(host) {
            self.hits
                .entry(host.to_owned())
                .or_default()
                .insert(format!("{category} / {row}"));
        }
    }
    fn resolve(self, evidence: &Evidence, report: &mut Report) {
        for (host, source) in &evidence.routes {
            let mut hits = BTreeSet::new();
            for parent in ancestors(host) {
                if let Some(rows) = self.hits.get(parent) {
                    hits.extend(
                        rows.iter()
                            .filter(|row| parent == host || row.contains(" / DOMAIN-SUFFIX,"))
                            .cloned(),
                    );
                }
            }
            if hits.is_empty() {
                continue;
            }
            if let Some(review) = REVIEWS.get(host)
                && review.source == *source
                && review.hits == hits
            {
                report.reviewed_blocked.insert(host.clone(), review.clone());
            } else {
                report.review_only.insert(
                    host.clone(),
                    format!(
                        "{} / {source}",
                        hits.into_iter().collect::<Vec<_>>().join(" + ")
                    ),
                );
            }
        }
    }
}

// Only original feed ingestion can approve exceptions or calculate removal
// counts. An export must recheck current routes without granting new access.
pub(crate) fn reconcile_audit(root: &Path, write: bool) -> Result<(), String> {
    use crate::filesystem::read_public_bounded;
    let dir = root.join("rulesets/AdBlock");
    let index = dir.join("catalog.json");
    let audit = dir.join("audit.json");
    if !index.try_exists().map_err(|e| e.to_string())?
        && !audit.try_exists().map_err(|e| e.to_string())?
        && !root
            .join("rulesets/Sources/adblock_whitelist.list")
            .try_exists()
            .map_err(|e| e.to_string())?
    {
        return Ok(());
    }
    let mut catalog: CatalogJson =
        serde_json::from_str(&read_public_bounded(root, &index, 4 * 1024 * 1024)?)
            .map_err(|e| format!("invalid PROMAX catalog: {e}"))?;
    let previous: Report =
        serde_json::from_str(&read_public_bounded(root, &audit, 4 * 1024 * 1024)?)
            .map_err(|e| format!("invalid PROMAX audit: {e}"))?;
    let mut evidence = Evidence::load(root)?;
    if !previous.applied.is_subset(&previous.automatic_whitelist)
        || !previous.applied.is_subset(&evidence.eligible)
    {
        return Err("PROMAX exception lost its service route, rebuild from upstream".into());
    }
    let inventory = super::inventory::classify(root, &catalog)?;
    let mut sources = Vec::new();
    for shard in &catalog.shards {
        let category = CATEGORIES
            .iter()
            .copied()
            .find(|c| *c == shard.category)
            .ok_or("invalid PROMAX category")?;
        let text = read_public_bounded(root, &root.join(&shard.file), 64 * 1024 * 1024)?;
        inventory.check_header(shard, &text)?;
        sources.push((category, text, shard));
    }
    let mut phases = crate::promax::matching::Phases::default();
    let mut parts = Vec::new();
    for (category, text, shard) in &sources {
        let rows: Vec<_> = text
            .lines()
            .map(str::trim)
            .filter(|r| !r.is_empty() && !r.starts_with('#'))
            .collect();
        if rows.len() != shard.rule_count {
            return Err(format!(
                "PROMAX shard count mismatch: {} (expected {}, got {})",
                shard.file,
                shard.rule_count,
                rows.len()
            ));
        }
        phases.record(&shard.file, rows.iter().copied());
        parts.push((*category, [rows, Vec::new(), Vec::new()]));
    }
    // A snapshot cannot reconstruct earlier duplicate-source vetoes.
    evidence.veto = evidence.eligible.iter().cloned().collect();
    let mut current = compact(&mut parts, &evidence);
    if !current.redundant_by_category.is_empty() {
        return Err(format!(
            "redundant PROMAX domains in {:?}, rebuild from upstream",
            current.redundant_by_category
        ));
    }
    current.automatic_whitelist = previous
        .automatic_whitelist
        .intersection(&evidence.eligible)
        .filter(|h| {
            !current.review_only.contains_key(*h) && !current.reviewed_blocked.contains_key(*h)
        })
        .cloned()
        .collect();
    if !previous.applied.is_subset(&current.automatic_whitelist) {
        return Err("applied PROMAX exception still blocked, rebuild from upstream".into());
    }
    current.applied = previous.applied.clone();
    current.redundant_by_category = previous.redundant_by_category.clone();
    if current != previous && !write {
        return Err("stale PROMAX service audit, refresh classification before publication".into());
    }
    let frozen = inventory.frozen;
    let mut artifacts = Vec::new();
    if current != previous {
        artifacts.push(current.artifact(root)?);
    }
    if let Some(count) = crate::promax::placements::stage(root, &mut artifacts, &phases)? {
        let total = catalog
            .functional_sections
            .get_mut("Script")
            .ok_or("missing PROMAX script count")?;
        if *total != count {
            *total = count;
            artifacts.push(crate::promax::artifact::GeneratedArtifact {
                target: index,
                content: format!(
                    "{}\n",
                    serde_json::to_string_pretty(&catalog).map_err(|e| e.to_string())?
                ),
                kind: crate::promax::artifact::ArtifactKind::Metadata,
            });
        }
    }
    if !artifacts.is_empty() {
        if !write {
            return Err("stale PROMAX pre-matching, placement bindings, count or runtime".into());
        }
        crate::promax::artifact::publish_generated_artifacts(root, &artifacts)?;
    }
    super::studio::sync(root, &catalog, &parts, write)?;
    if write {
        super::inventory::prune_projections(root, &frozen)?;
    }
    println!(
        "[AUDIT] checked {} PROMAX shards, {} reviewed blocks, {} pending reviews",
        catalog.shards.len(),
        current.reviewed_blocked.len(),
        current.review_only.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_functional_inputs_still_match_the_reviewed_placements() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .unwrap();
        let mut manager = super::super::AdBlockManager::new(root);
        manager.load_whitelist().unwrap();
        let (_, urls) = manager.load_functional_source_paths().unwrap();
        let remote = urls
            .into_iter()
            .enumerate()
            .map(|(i, url)| {
                (
                    url,
                    format!("[Rule]\nDOMAIN,test-{i}.example.test,REJECT\n"),
                )
            })
            .collect();
        manager.integrate_functional_sections(&remote).unwrap();
        let scripts = &manager.sections["Script"];
        assert_eq!(
            &crate::promax::placements::project(scripts, true).unwrap(),
            scripts
        );
        let rendered = manager.generate_module(&[], "github").content;
        assert!(rendered.contains(&format!(", Script={},", scripts.len())));
        assert!(rendered.contains("Hub placement cn-home = "));
        assert!(
            !rendered.contains("cainiao_json.js") && !rendered.contains("Cainiao_remove_ads.js")
        );
    }

    #[test]
    fn registry_decisions_are_scoped_to_individual_existing_hosts() {
        for (host, review) in REVIEWS.iter() {
            assert!(is_dotted_ascii_host(host) && !service_endpoint(host));
            assert!(!review.reason.trim().is_empty() && !review.hits.is_empty());
            for hit in &review.hits {
                let (category, row) = hit.split_once(" / ").unwrap();
                assert!(CATEGORIES.contains(&category));
                let (suffix, name, _) = key(row).unwrap();
                assert!(name == host.as_str() || (suffix && ancestors(host).any(|p| p == name)));
            }
        }
    }

    #[test]
    fn reviewed_blocks_reopen_when_inputs_change_and_never_grant_access() {
        let host = "hsr.onelink.me";
        let mut evidence = Evidence::default();
        evidence
            .routes
            .insert(host.into(), "RULE-SET/Gaming_Web.list");
        evidence
            .routes
            .insert("other.onelink.me".into(), "RULE-SET/Gaming_Web.list");
        let mut parts = [(
            "Advertising",
            [vec!["DOMAIN-SUFFIX,onelink.me"], vec![], vec![]],
        )];
        let result = compact(&mut parts, &evidence);
        assert!(result.reviewed_blocked.contains_key(host));
        assert!(result.review_only.contains_key("other.onelink.me"));
        assert!(result.applied.is_empty());
        assert_eq!(parts[0].1[0], ["DOMAIN-SUFFIX,onelink.me"]);
        parts[0].1[0].push("DOMAIN,hsr.onelink.me,extended-matching");
        assert!(
            compact(&mut parts, &evidence)
                .review_only
                .contains_key(host)
        );
        parts[0].1[0].pop();
        evidence.routes.insert(host.into(), "RULE-SET/Direct.list");
        assert!(
            compact(&mut parts, &evidence)
                .review_only
                .contains_key(host)
        );
        parts[0].1[0] = vec!["DOMAIN,onelink.me"];
        let disappeared = compact(&mut parts, &evidence);
        assert!(disappeared.reviewed_blocked.is_empty() && disappeared.review_only.is_empty());
    }

    #[test]
    fn partial_export_rechecks_the_final_routes_and_rejects_stale_or_redundant_shards() {
        let root = std::env::temp_dir().join(format!("audit-export-{}", std::process::id()));
        let dir = root.join("rulesets/AdBlock");
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir_all(root.join("rulesets/RULE-SET")).unwrap();
        let file = dir.join("AdBlock_Advertising.list");
        let report = dir.join("audit.json");
        fs::write(&report, serde_json::to_string(&Report::default()).unwrap()).unwrap();
        fs::write(dir.join("catalog.json"),serde_json::json!({
            "updated":"fixture","rules_per_shard_max":100000,"modules":{},"manifest":"",
            "functional_manifest":"","functional_sections":{},"shards":[{
                "file":"rulesets/AdBlock/AdBlock_Advertising.list","category":"Advertising",
                "label_zh":"","purpose":"","shard_index":1,"rule_count":2,"cdn_url":"","github_url":""
            }]
        }).to_string()).unwrap();
        fs::write(&file, "DOMAIN-SUFFIX,example.test\nDOMAIN,other.test\n").unwrap();
        reconcile_audit(&root, false).unwrap();
        let index = dir.join("catalog.json");
        let good = fs::read_to_string(&index).unwrap();
        for wrong in [
            good.replace("\"Advertising\"", "\"Privacy\""),
            good.replace("\"shard_index\":1", "\"shard_index\":2"),
        ] {
            fs::write(&index, wrong).unwrap();
            assert!(reconcile_audit(&root, false).is_err());
            assert!(crate::promax::compatibility_shards(&root).is_err());
        }
        fs::write(&index, good).unwrap();
        fs::write(
            root.join("rulesets/RULE-SET/Gaming_Web.list"),
            "DOMAIN,login.example.test\n",
        )
        .unwrap();
        assert!(reconcile_audit(&root, false).is_err());
        reconcile_audit(&root, true).unwrap();
        reconcile_audit(&root, false).unwrap();
        let checked = fs::read_to_string(&report).unwrap();
        assert!(checked.contains("login.example.test"));
        fs::write(&file, "DOMAIN-SUFFIX,example.test\nDOMAIN,x.example.test\n").unwrap();
        assert!(
            reconcile_audit(&root, true)
                .unwrap_err()
                .contains("redundant")
        );
        assert_eq!(checked, fs::read_to_string(&report).unwrap());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn retired_shards_are_only_available_to_exact_frozen_urls() {
        let root = std::env::temp_dir().join(format!("frozen-export-{}", std::process::id()));
        let dir = root.join("rulesets/AdBlock");
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir_all(root.join("rulesets/RULE-SET")).unwrap();
        fs::write(
            dir.join("audit.json"),
            serde_json::to_string(&Report::default()).unwrap(),
        )
        .unwrap();
        let mut rows = Vec::new();
        let mut frozen = vec!["[Rule]\n".to_owned(); 2];
        let mut active = Vec::new();
        let mut old = Vec::new();
        for i in 1..=7 {
            let name = format!("AdBlock_Advertising_{i:02}.list");
            let file = format!("rulesets/AdBlock/{name}");
            let header = if i <= 4 {
                format!("# Shard: {i}/4\n")
            } else {
                String::new()
            };
            fs::write(dir.join(&name), format!("{header}DOMAIN,ad{i}.test\n")).unwrap();
            old.push(serde_json::json!({"file":file}));
            if i <= 4 {
                rows.push(serde_json::json!({"file":file,"category":"Advertising","label_zh":"","purpose":"","shard_index":i,"rule_count":1,"cdn_url":"","github_url":""}));
                active.push(file.clone());
            }
            let prefix = [
                "https://raw.githubusercontent.com/nowaytouse/script_hub/master/",
                "https://cdn.jsdelivr.net/gh/nowaytouse/script_hub@master/",
            ][i % 2];
            let marker = if i == 5 { "# HubLegacyRuleSet: " } else { "" };
            frozen[i % 2].push_str(&format!(
                "{marker}RULE-SET,{prefix}{file},REJECT,no-resolve\n"
            ));
        }
        let orphan = dir.join("AdBlock_Advertising_08.list");
        old.push(serde_json::json!({"file":"rulesets/AdBlock/AdBlock_Advertising_08.list"}));
        fs::write(&orphan, "DOMAIN,orphan.test\n").unwrap();
        let index = dir.join("catalog.json");
        fs::write(&index, serde_json::json!({"shards":old}).to_string()).unwrap();
        let manager = AdBlockManager::new(root.clone());
        let stale = manager.stale_ruleset_shard_paths(&active).unwrap();
        let raw =
            "https://raw.githubusercontent.com/nowaytouse/script_hub/master/rulesets/AdBlock/";
        let name = "AdBlock_Advertising_08.list";
        frozen[0].push_str(&format!("# RULE-SET,{raw}{name},REJECT\nRULE-SET,https://example.test/{name},REJECT\nRULE-SET,{raw}../{name},REJECT\nRULE-SET,{raw}{name}?foo,REJECT\n[Script]\nRULE-SET,{raw}{name},REJECT\n"));
        for (product, body) in crate::promax::published_products()
            .iter()
            .skip(2)
            .zip(frozen)
        {
            let path = root.join(product.path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, body).unwrap();
        }
        fs::write(&index,serde_json::json!({"updated":"fixture","rules_per_shard_max":100000,"modules":{},"manifest":"","functional_manifest":"","functional_sections":{},"shards":rows}).to_string()).unwrap();
        let studio = root.join("rulesets/Studio");
        fs::create_dir_all(&studio).unwrap();
        let projected = studio.join("AdBlock_Advertising_05.list");
        let guard = studio.join("AdBlock_Advertising_05_Exceptions.list");
        let current = studio.join("AdBlock_Advertising_04.list");
        let manual = studio.join("AdBlock_Advertising_06.list");
        let old_projection = "# PROMAX Studio · ads\n# Total Rules: 1\nDOMAIN,stale.test\n";
        fs::write(&projected, old_projection).unwrap();
        fs::write(&current, old_projection).unwrap();
        fs::write(&manual, "DOMAIN,manual.test\n").unwrap();
        fs::write(
            &guard,
            "# Studio: explicit owners outside ads\n# Total Rules: 1\nDOMAIN,guard.test\n",
        )
        .unwrap();
        manager.prune_legacy_and_stale_rulesets(&stale).unwrap();
        assert!(!orphan.exists());
        assert!(!projected.exists() && !guard.exists());
        assert_eq!(fs::read_to_string(current).unwrap(), old_projection);
        assert_eq!(fs::read_to_string(manual).unwrap(), "DOMAIN,manual.test\n");
        fs::write(dir.join("HTTPDNS_Hijack.list"), "DOMAIN,dns.test\n").unwrap();
        for i in 5..=7 {
            assert_eq!(
                fs::read_to_string(dir.join(format!("AdBlock_Advertising_{i:02}.list"))).unwrap(),
                format!("DOMAIN,ad{i}.test\n")
            );
        }
        reconcile_audit(&root, false).unwrap();
        assert_eq!(crate::promax::compatibility_shards(&root).unwrap().len(), 3);
        // A frozen subscriber may still reference a missing middle shard.
        let valid = fs::read(&index).unwrap();
        let mut broken: serde_json::Value = serde_json::from_slice(&valid).unwrap();
        broken["shards"].as_array_mut().unwrap().remove(1);
        fs::write(&index, broken.to_string()).unwrap();
        assert!(
            reconcile_audit(&root, false)
                .unwrap_err()
                .contains("Advertising_02")
        );
        let mut missing_tail: serde_json::Value = serde_json::from_slice(&valid).unwrap();
        missing_tail["shards"].as_array_mut().unwrap().pop();
        fs::write(&index, missing_tail.to_string()).unwrap();
        assert!(reconcile_audit(&root, false).unwrap_err().contains("1/4"));
        fs::write(&index, valid).unwrap();
        fs::create_dir_all(dir.join("github")).unwrap();
        let stale_mirror = dir.join("github/AdBlock_Advertising_05.list");
        fs::write(&stale_mirror, "DOMAIN,stale.test\n").unwrap();
        crate::url_rewriter::copy_github_variants(root.to_str().unwrap()).unwrap();
        assert!(!stale_mirror.exists());
        assert!(dir.join("github/AdBlock_Advertising_04.list").exists());
        assert!(dir.join("github/HTTPDNS_Hijack.list").exists());
        assert_eq!(
            fs::read_to_string(dir.join("AdBlock_Advertising_05.list")).unwrap(),
            "DOMAIN,ad5.test\n"
        );
        crate::pipeline::mihomo_generator::run_generator(&root).unwrap();
        crate::pipeline::mihomo_generator::validate_generated(&root).unwrap();
        assert!(dir.join("Mihomo/HTTPDNS_Hijack.yaml").is_file());
        for i in 1..=7 {
            assert_eq!(
                dir.join(format!("Mihomo/AdBlock_Advertising_{i:02}.yaml"))
                    .exists(),
                i <= 4
            );
        }
        fs::write(&orphan, "DOMAIN,orphan.test\n").unwrap();
        assert!(
            reconcile_audit(&root, true)
                .unwrap_err()
                .contains("unlisted")
        );
        fs::remove_file(&orphan).unwrap();
        fs::remove_file(dir.join("AdBlock_Advertising_05.list")).unwrap();
        assert!(reconcile_audit(&root, false).is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(
                dir.join("AdBlock_Advertising_01.list"),
                dir.join("AdBlock_Advertising_05.list"),
            )
            .unwrap();
            assert!(
                reconcile_audit(&root, false)
                    .unwrap_err()
                    .contains("symlink")
            );
        }
        fs::remove_file(index).unwrap();
        assert!(crate::promax::compatibility_shards(&root).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn suffixes_cross_shards_but_not_dns_boundaries_or_options() {
        let mut parts = [
            (
                "Advertising",
                [
                    vec![
                        "DOMAIN,x.foo.test",
                        "DOMAIN,notfoo.test",
                        "DOMAIN-SUFFIX,sub.foo.test",
                        "DOMAIN,y.foo.test,extended-matching",
                        "DOMAIN-SUFFIX,example.test,extended-matching",
                        "DOMAIN-KEYWORD,foo",
                    ],
                    vec!["IP-CIDR,192.0.2.0/24"],
                    vec![],
                ],
            ),
            (
                "Privacy",
                [
                    vec![
                        "DOMAIN-SUFFIX,Foo.Test",
                        "DOMAIN-SUFFIX,foo.test",
                        "DOMAIN,example.test",
                        "DOMAIN,x.example.test,extended-matching",
                    ],
                    vec![],
                    vec![],
                ],
            ),
        ];
        let evidence = Evidence::default();
        let report = compact(&mut parts, &evidence);
        assert_eq!(report.redundant_by_category["Advertising"], 2);
        assert_eq!(report.redundant_by_category["Privacy"], 2);
        assert_eq!(
            parts[0].1[0],
            [
                "DOMAIN,notfoo.test",
                "DOMAIN,y.foo.test,extended-matching",
                "DOMAIN-SUFFIX,example.test,extended-matching",
                "DOMAIN-KEYWORD,foo"
            ]
        );
        assert_eq!(parts[0].1[1], ["IP-CIDR,192.0.2.0/24"]);
        assert_eq!(
            parts[1].1[0],
            ["DOMAIN-SUFFIX,Foo.Test", "DOMAIN,example.test"]
        );
        assert!(
            compact(&mut parts, &evidence)
                .redundant_by_category
                .is_empty()
        );
    }

    #[test]
    fn only_reviewed_exact_endpoints_can_be_exempted() {
        for host in [
            "ads.docker.com",
            "tracking.login.live.com",
            "login.live.com.fake.test",
            "checkout.partner.test",
            "beacons.gvt2.com",
            "api.so",
            "docker.com",
        ] {
            assert!(!service_endpoint(host));
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .unwrap();
        let evidence = Evidence::load(&root).unwrap();
        let host = "download.docker.com";
        assert!(evidence.eligible.contains(host));
        let mut parts = [(
            "AntiAD",
            [
                vec![
                    "DOMAIN,download.docker.com",
                    "DOMAIN,ads.download.docker.com",
                    "DOMAIN,download.docker.com.fake.test",
                    "DOMAIN,tracking.docker.com",
                ],
                vec![],
                vec![],
            ],
        )];
        let report = compact(&mut parts, &evidence);
        assert!(report.applied.contains(host));
        assert_eq!(parts[0].1[0].len(), 3);
        let mut parent = [(
            "Advertising",
            [vec!["DOMAIN-SUFFIX,docker.com"], vec![], vec![]],
        )];
        let blocked = compact(&mut parent, &evidence);
        assert!(blocked.review_only.contains_key(host));
        assert!(!blocked.automatic_whitelist.contains(host));
        assert_eq!(parent[0].1[0], ["DOMAIN-SUFFIX,docker.com"]);
    }

    #[test]
    fn duplicate_from_another_feed_vetoes_an_exception_before_dedup() {
        for category in [
            "Privacy",
            "Privacy_CNAME",
            "ThreatIntel_TIF",
            "Security",
            "Local",
        ] {
            let mut m = AdBlockManager::new(PathBuf::new());
            let host = "login.live.com";
            m.evidence.eligible.insert(host.to_string());
            let line = "DOMAIN,login.live.com";
            m.add_rule_line(line, "REJECT", "Advertising");
            assert!(!m.evidence.veto.contains(host));
            m.add_rule_line(line, "REJECT", category);
            assert!(m.evidence.veto.contains(host));
            let mut parts = [("Advertising", [vec![line], vec![], vec![]])];
            assert!(compact(&mut parts, &m.evidence).applied.is_empty());
            assert_eq!(parts[0].1[0], [line]);
        }
    }
}
