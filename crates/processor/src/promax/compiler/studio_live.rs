//! Rolling evidence is not a rule source. Index only the current compiled universe.
//! Projection below P4 Pending keeps all exported P3/P4 provider URLs working.
use crate::dns_name::{ancestors, is_dotted_ascii_host};
use crate::promax::artifact::{ArtifactKind, GeneratedArtifact};
use crate::promax::source::{DownloadConfig, Downloader};
use sha2::{Digest, Sha256};
use std::fmt::Write;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    path::Path,
};

const SOURCES: &str = include_str!("../../../../../rulesets/Studio/live-sources.tsv");
const HELD: &str = include_str!("../../../../../rulesets/Studio/review-conflicts.txt");
pub(super) const INDEX: &str = "rulesets/Studio/live.tsv";
pub(super) const IDS: [&str; 10] = [
    "CnameAd",
    "CnameTrack",
    "Micro",
    "Click",
    "Phish",
    "Mining",
    "Push",
    "Device",
    "Delivery",
    "Analytics",
];

fn feeds() -> impl Iterator<
    Item = (
        &'static str,
        &'static str,
        usize,
        &'static str,
        &'static str,
    ),
> {
    SOURCES.lines().filter(|l| !l.starts_with('#')).map(|l| {
        let mut f = l.split('\t');
        (
            f.next().unwrap(),
            f.next().unwrap(),
            f.next().unwrap().parse().unwrap(),
            f.next().unwrap(),
            f.next().unwrap(),
        )
    })
}

fn literal<'a>(name: &str, line: &'a str) -> Option<&'a str> {
    let host = match name {
        "mail" | "cad" | "ctr" | "micro" | "click" => line,
        "nocoin" => line.strip_prefix("0.0.0.0 ")?,
        _ => line.strip_prefix("||")?.strip_suffix('^')?,
    };
    is_dotted_ascii_host(host).then_some(host)
}

type Tags = BTreeMap<String, BTreeMap<&'static str, BTreeSet<&'static str>>>;

#[derive(Default)]
struct Evidence {
    tags: Tags,
    supplements: Tags,
    supplement_veto: HashSet<String>,
    veto: HashSet<String>,
    easy_aliases: HashSet<String>,
    easy_exceptions: HashSet<String>,
}

fn add_exception_hosts(exceptions: &mut HashSet<String>, text: &str) {
    for token in text.split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '.') {
        let host = token.trim_matches('.');
        if is_dotted_ascii_host(host) {
            exceptions.insert(host.to_ascii_lowercase());
        }
    }
}

impl Evidence {
    fn ads_union(&mut self, universe: &HashSet<&str>, body: &str) -> usize {
        let mut state = 0;
        let mut hosts = HashSet::new();
        let mut exceptions = HashSet::new();
        let mut count = 0;
        for text in body.lines().map(str::trim) {
            if text.starts_with("!#if") || text.starts_with("!#else") || text.starts_with("!#endif")
            {
                return 0;
            }
            if let Some(section) = text
                .strip_prefix("!--------")
                .and_then(|s| s.strip_suffix("--------!"))
            {
                match (state, section.trim_matches('-')) {
                    (0, "Ads-Union") => state = 1,
                    (1, "Popups") => state = 2,
                    (2, "URL Whitelist") => state = 3,
                    (3, "The End") => state = 4,
                    (1, _) | (_, "Ads-Union" | "Popups" | "URL Whitelist" | "The End") => return 0,
                    _ => (),
                }
            } else if text.starts_with("@@") || text.contains("badfilter") {
                add_exception_hosts(&mut exceptions, text);
            } else if state == 1
                && let Some(host) = literal("other_union", text)
            {
                count += 1;
                let host = host.to_ascii_lowercase();
                if universe.contains(host.as_str()) {
                    hosts.insert(host);
                }
            }
        }
        if state != 4 || exceptions.is_empty() {
            return 0;
        }
        for host in hosts {
            if !ancestors(&host).any(|h| exceptions.contains(h)) {
                self.supplements
                    .entry(host)
                    .or_default()
                    .entry("Delivery")
                    .or_default()
                    .insert("other_union");
            }
        }
        count
    }

    // Keep the exception scope local to the supplemental source. In
    // particular an EasyPrivacy exception must not remove an existing tag.
    fn easyprivacy(&mut self, universe: &HashSet<&str>, body: &str) -> usize {
        const SECTIONS: [&str; 20] = [
            "dataunlocker",
            "a8net",
            "plausible",
            "tracedock",
            "at-internet",
            "adobe",
            "acton",
            "otto",
            "commanders-act",
            "ingenious-technologies",
            "np6",
            "criteo",
            "oracle",
            "ad-ebis",
            "eulerian",
            "keyade",
            "lead-forensics",
            "webtrekk",
            "wizaly",
            "branch",
        ];
        let mut current = false;
        let mut sections = HashSet::new();
        let mut allowlist = false;
        let mut count = 0;
        for line in body.lines().map(str::trim) {
            if line.starts_with("!#") {
                // Do not guess at conditional scopes in a future template.
                return 0;
            }
            if line.starts_with("! ***") {
                current = false;
                if let Some(section) = line
                    .strip_prefix("! *** easylist:easyprivacy/easyprivacy_specific_cname_")
                    .and_then(|s| s.strip_suffix(".txt ***"))
                    && SECTIONS.contains(&section)
                {
                    if !sections.insert(section) {
                        return 0;
                    }
                    current = true;
                }
                allowlist |= line
                    == "! *** easylist:easyprivacy/easyprivacy_allowlist_international.txt ***";
            } else if let Some(exception) = line.strip_prefix("@@") {
                add_exception_hosts(&mut self.easy_exceptions, exception);
            } else if current && let Some(host) = literal("other_epcname", line) {
                count += 1;
                let host = host.to_ascii_lowercase();
                if universe.contains(host.as_str()) {
                    self.easy_aliases.insert(host);
                }
            }
        }
        if sections.len() == SECTIONS.len() && allowlist && !self.easy_exceptions.is_empty() {
            count
        } else {
            0
        }
    }

    fn add(
        &mut self,
        universe: &HashSet<&str>,
        name: &'static str,
        id: &'static str,
        body: &str,
    ) -> usize {
        if name == "other_union" {
            return self.ads_union(universe, body);
        }
        if name == "other_epcname" {
            return self.easyprivacy(universe, body);
        }
        let mut count = 0;
        let mut depth = 0usize;
        for text in body.lines().map(str::trim) {
            if text.starts_with("!#if ") {
                depth += 1;
                continue;
            }
            if text == "!#endif" {
                let Some(next) = depth.checked_sub(1) else {
                    return 0;
                };
                depth = next;
                continue;
            }
            if let Some(exc) = text.strip_prefix("@@||") {
                let veto = if name.starts_with("other_") {
                    &mut self.supplement_veto
                } else {
                    &mut self.veto
                };
                veto.insert(
                    exc.split(['^', '/', '$'])
                        .next()
                        .unwrap()
                        .to_ascii_lowercase(),
                );
                continue;
            }
            if depth != 0 {
                continue;
            }
            let Some(host) = literal(name, text) else {
                continue;
            };
            count += 1;
            let host = host.to_ascii_lowercase();
            if universe.contains(host.as_str()) {
                let tags = if name.starts_with("other_") {
                    &mut self.supplements
                } else {
                    &mut self.tags
                };
                tags.entry(host.clone())
                    .or_default()
                    .entry(id)
                    .or_default()
                    .insert(name);
            }
            // Dedicated Adobe collection zones documented in the source.
            // Project only existing descendants, never add the zone itself.
            if name == "agtrack" && host == "omtrdc.net" {
                for &h in universe {
                    if h.ends_with(".sc.omtrdc.net") {
                        self.tags
                            .entry(h.into())
                            .or_default()
                            .entry(id)
                            .or_default()
                            .insert("adobe");
                    }
                }
            }
        }
        if depth == 0 { count } else { 0 }
    }
    fn render(mut self, universe: &HashSet<&str>) -> String {
        self.veto.extend(HELD.lines().map(str::to_owned));
        for &host in universe {
            // Microsoft WNS firewall allowlist. Do not infer telemetry from the
            // much broader WindowsSpyBlocker source used by anti-AD.
            if host.ends_with(".wns.windows.com") || host.ends_with(".notify.windows.com") {
                self.tags
                    .entry(host.into())
                    .or_default()
                    .entry("Push")
                    .or_default()
                    .insert("wns");
            }
        }
        // Supplement only unlabeled rows, never reinterpret clickthroughs,
        // microsites, held hosts or another reviewed purpose.
        for host in self.easy_aliases {
            if !self.tags.contains_key(&host)
                && !ancestors(&host).any(|h| self.easy_exceptions.contains(h))
            {
                self.supplements
                    .entry(host)
                    .or_default()
                    .entry("CnameTrack")
                    .or_default()
                    .insert("other_epcname");
            }
        }
        for (host, additions) in self.supplements {
            if !ancestors(&host).any(|s| self.supplement_veto.contains(s)) {
                self.tags.entry(host).or_insert(additions);
            }
        }
        let mut result = String::new();
        for (host, mut tags) in self.tags {
            if ancestors(&host).any(|s| self.veto.contains(s)) {
                continue;
            }
            // A CNAME classification can specialize a matching generic purpose.
            for (specific, general) in [("CnameAd", "Delivery"), ("CnameTrack", "Analytics")] {
                if tags.contains_key(specific)
                    && let Some(extra) = tags.remove(general)
                {
                    tags.get_mut(specific).unwrap().extend(extra);
                }
            }
            let label = if tags.len() == 1 {
                tags.keys().next().unwrap()
            } else {
                &"Conflict"
            };
            let sources = tags
                .values()
                .flatten()
                .copied()
                .collect::<Vec<_>>()
                .join(",");
            result.push_str(&format!("{host}\t{label}\t{sources}\n"));
        }
        result
    }
}

fn build(
    root: &Path,
    remote: &HashMap<String, String>,
    extra: &HashMap<String, String>,
    universe: &HashSet<&str>,
) -> Result<GeneratedArtifact, String> {
    let mut data = Evidence::default();
    let mut content = String::from("# Existing hosts only: host, purpose, evidence IDs\n");
    for (name, id, min, header, url) in feeds() {
        let body = remote
            .get(url)
            .or_else(|| extra.get(url))
            .ok_or_else(|| format!("missing Studio feed {name}"))?;
        if !IDS.contains(&id)
            || !body.lines().take(10).any(|l| l.contains(header))
            || data.add(universe, name, id, body) < min
        {
            return Err(format!("invalid or truncated Studio feed {name}"));
        }
        write!(content, "# {name} ").unwrap();
        for byte in Sha256::digest(body) {
            write!(content, "{byte:02x}").unwrap();
        }
        content.push('\n');
    }
    content.push_str(&data.render(universe));
    Ok(GeneratedArtifact {
        target: root.join(INDEX),
        content,
        kind: ArtifactKind::Metadata,
    })
}

pub(super) fn stage(
    root: &Path,
    remote: &HashMap<String, String>,
    artifacts: &[GeneratedArtifact],
) -> Result<GeneratedArtifact, String> {
    let missing = feeds()
        .map(|f| f.4)
        .filter(|url| !remote.contains_key(*url));
    let extra = Downloader::new(DownloadConfig::default()).download_many(missing);
    if !extra.failures.is_empty() {
        return Err(format!(
            "{} unavailable Studio evidence feeds",
            extra.failures.len()
        ));
    }
    let mut universe = HashSet::new();
    for a in artifacts {
        if a.target
            .parent()
            .is_some_and(|p| p.ends_with("rulesets/AdBlock"))
            && a.content.lines().take(5).any(|l| {
                matches!(
                    l.strip_prefix("# Category-Key: "),
                    Some(
                        "Advertising" | "Privacy" | "Security" | "AntiAD" | "ThreatIntel_Ultimate"
                    )
                )
            })
        {
            for line in a.content.lines() {
                if let Some(("DOMAIN" | "DOMAIN-SUFFIX", host)) = line.split_once(',')
                    && !host.contains(',')
                {
                    universe.insert(host);
                }
            }
        }
    }
    if universe.is_empty() {
        return Err("empty Studio input".into());
    }
    build(root, remote, &extra.contents, &universe)
}

/// Explicit evidence-only refresh for maintainers. Publication still goes
/// through the same audited Studio renderer as a full ruleset update.
pub fn refresh_studio_evidence(root: &Path, inputs: Option<&Path>) -> Result<(), String> {
    use crate::filesystem::read_public_bounded;
    let catalog: super::CatalogJson = serde_json::from_str(&read_public_bounded(
        root,
        &root.join("rulesets/AdBlock/catalog.json"),
        4 * 1024 * 1024,
    )?)
    .map_err(|e| e.to_string())?;
    let mut providers = Vec::new();
    for shard in catalog.shards {
        let target = root.join(shard.file);
        if target.parent() != Some(root.join("rulesets/AdBlock").as_path()) {
            return Err("invalid Studio shard".into());
        }
        providers.push(GeneratedArtifact {
            content: read_public_bounded(root, &target, 16 * 1024 * 1024)?,
            target,
            kind: ArtifactKind::ExternalRuleset,
        });
    }
    let mut remote = HashMap::new();
    if let Some(dir) = inputs {
        for (name, _, _, _, url) in feeds() {
            let body = read_public_bounded(dir, &dir.join(name), 32 * 1024 * 1024)?;
            remote.insert(url.to_owned(), body);
        }
    }
    let index = stage(root, &remote, &providers)?;
    crate::promax::artifact::publish_generated_artifacts(root, &[index])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn current_membership_conflicts_exceptions_and_retirement() {
        let names = HashSet::from([
            "a.test",
            "b.test",
            "branch.sc.omtrdc.net",
            "d.test",
            "z.wns.windows.com",
        ]);
        let mut data = Evidence::default();
        data.add(&names, "ctr", "CnameTrack", "a.test\nb.test\noutside.test");
        data.add(&names, "cad", "CnameAd", "b.test");
        data.add(
            &names,
            "agtrack",
            "Analytics",
            "||omtrdc.net^\n||a.test^\n||d.test^$third-party",
        );
        assert_eq!(
            data.render(&names),
            "a.test\tCnameTrack\tagtrack,ctr\nb.test\tConflict\tcad,ctr\nbranch.sc.omtrdc.net\tAnalytics\tadobe\nz.wns.windows.com\tPush\twns\n"
        );
        let mut next = Evidence::default();
        next.add(&names, "cad", "CnameAd", "a.test\nd.test");
        next.add(&names, "agtrack", "Analytics", "@@||d.test^");
        assert_eq!(
            next.render(&names),
            "a.test\tCnameAd\tcad\nz.wns.windows.com\tPush\twns\n"
        );
        assert!(build(Path::new("."), &HashMap::new(), &HashMap::new(), &names).is_err());
    }

    #[test]
    fn conditional_analytics_do_not_claim_unconditional_ownership() {
        let names = HashSet::from(["a.test", "b.test"]);
        let mut data = Evidence::default();
        assert_eq!(
            data.add(
                &names,
                "spymobile",
                "Analytics",
                "!#if x\n||b.test^\n!#else\n||b.test^\n!#endif\n||a.test^"
            ),
            1
        );
        data.add(&names, "mail", "CnameTrack", "a.test");
        assert_eq!(data.render(&names), "a.test\tCnameTrack\tmail,spymobile\n");
        assert_eq!(
            Evidence::default().add(&names, "spyspecific", "Analytics", "||a.test^\n!#if broken"),
            0
        );
    }

    #[test]
    fn union_requires_boundaries_and_excludes_late_exceptions() {
        let names = HashSet::from(["a.test", "b.test", "x.c.test", "d.test", "e.test", "f.test"]);
        let body = "||b.test^\n!--------Ads-Union--------!\n||a.test^\n||x.c.test^\n||d.test^$third-party\n||f.test^\n!--------Popups--------!\n||e.test^\n!--------URL Whitelist--------!\n@@||c.test^\n!--------The End--------!";
        let mut data = Evidence::default();
        data.add(&names, "micro", "Micro", "f.test");
        assert_eq!(data.ads_union(&names, body), 3);
        assert_eq!(
            data.render(&names),
            "a.test\tDelivery\tother_union\nf.test\tMicro\tmicro\n"
        );
        for malformed in [
            body.replace("Popups", "New Section"),
            body.replace("The End", "Missing"),
            body.replace("||a.test^", "!#if foo"),
        ] {
            assert_eq!(Evidence::default().ads_union(&names, &malformed), 0);
        }
    }

    #[test]
    fn supplemental_cnames_do_not_override_clicks_microsites_or_exceptions() {
        let hosts = HashSet::from([
            "a.test",
            "b.test",
            "m.test",
            "c.test",
            "x.test",
            "sub.x.test",
            "z.test",
        ]);
        let mut data = Evidence::default();
        data.add(&hosts, "click", "Click", "c.test");
        data.add(&hosts, "micro", "Micro", "m.test");
        let body = "! *** easylist:easyprivacy/easyprivacy_specific_cname_adobe.txt ***\n||a.test^\n||b.test^$third-party\n||c.test^\n||m.test^\n||sub.x.test^\n! *** easylist:other.txt ***\n||z.test^\n@@||x.test^\n@@||c.test^";
        // Truncated feeds fail the publication gate. Exercise the parsed
        // subset separately to test routing independently of the size gate.
        assert_eq!(data.easyprivacy(&hosts, body), 0);
        assert_eq!(
            data.render(&hosts),
            "a.test\tCnameTrack\tother_epcname\nc.test\tClick\tclick\nm.test\tMicro\tmicro\n"
        );
    }

    #[test]
    fn regional_ads_do_not_expand_or_override_exceptions() {
        let universe = HashSet::from([
            "a.test",
            "sub.a.test",
            "b.test",
            "x.b.test",
            "other.test",
            "both.test",
        ]);
        let mut data = Evidence::default();
        data.add(
            &universe,
            "other_deads",
            "Delivery",
            "||a.test^\n||x.b.test^\n||other.test^$third-party\n||absent.test^\n||both.test^",
        );
        data.add(
            &universe,
            "other_frads",
            "Delivery",
            "@@||b.test^\n||a.test^",
        );
        data.add(&universe, "ctr", "CnameTrack", "both.test");
        assert_eq!(
            data.render(&universe),
            "a.test\tDelivery\tother_deads,other_frads\nboth.test\tCnameTrack\tctr\n"
        );
    }

    #[test]
    fn interrupted_snapshot_cannot_replace_the_previous_index() {
        let root = &std::env::temp_dir().join(format!("p5-studio_live-{}", std::process::id()));
        std::fs::create_dir(root).unwrap();
        let ad = root.join("rulesets/AdBlock");
        std::fs::create_dir_all(&ad).unwrap();
        std::fs::create_dir_all(root.join("rulesets/Studio")).unwrap();
        std::fs::write(root.join(INDEX), "old").unwrap();
        let result = build(
            root,
            &HashMap::from([(
                feeds().next().unwrap().4.into(),
                "# CNAME disguised ads\nx.test\n".into(),
            )]),
            &HashMap::new(),
            &HashSet::from(["x.test"]),
        );
        assert!(result.unwrap_err().contains("truncated"));
        assert_eq!(std::fs::read_to_string(root.join(INDEX)).unwrap(), "old");
        std::fs::remove_dir_all(root).unwrap();
    }
}
