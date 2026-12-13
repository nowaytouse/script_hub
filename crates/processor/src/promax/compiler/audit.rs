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

#[derive(Default, Serialize)]
pub(super) struct Report {
    pub(super) automatic_whitelist: BTreeSet<String>,
    pub(super) applied: BTreeSet<String>,
    pub(super) review_only: BTreeMap<String, String>,
    pub(super) redundant_by_category: BTreeMap<String, usize>,
}

impl Report {
    pub(super) fn artifact(
        &self,
        root: &Path,
    ) -> Result<crate::promax::artifact::GeneratedArtifact, String> {
        use crate::promax::artifact::{ArtifactKind, GeneratedArtifact};
        println!(
            "[AUDIT] PROMAX: {} eligible exact hosts, {} applied, {} review only, {} redundant domain rules removed",
            self.automatic_whitelist.len(),
            self.applied.len(),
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
            "RULE-SET/AI.list",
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

type Partitions<'a> = (&'static str, [Vec<&'a str>; 3]);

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
            if let Some(source) = evidence.routes.get(host.as_ref()) {
                report
                    .review_only
                    .entry(host.to_string())
                    .or_insert_with(|| format!("{category} / {source}"));
            }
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
    // A parent suffix can cover a service even without a literal host rule.
    for (host, source) in &evidence.routes {
        if let Some(parent) = ancestors(host).skip(1).find(|p| suffixes.contains_key(*p)) {
            report
                .review_only
                .entry(host.clone())
                .or_insert_with(|| format!("DOMAIN-SUFFIX,{parent} / {source}"));
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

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
