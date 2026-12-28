//! Derive Surge phase eligibility from the actual shard, never its filename.
use super::artifact::{ArtifactKind, GeneratedArtifact};
use super::compiler::{CDN_BASE_URL, GITHUB_RAW_URL};
use super::rule::RuleKind;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub(super) fn eligible(row: &str) -> bool {
    row.split_once(',')
        .is_some_and(|(kind, _)| RuleKind::parse(kind).is_ok_and(RuleKind::supports_pre_matching))
}

#[derive(Default)]
pub(super) struct Phases {
    shards: BTreeMap<String, bool>,
    ports: BTreeSet<String>,
}

impl Phases {
    pub(super) fn from_artifacts(root: &Path, artifacts: &[GeneratedArtifact]) -> Self {
        let mut phases = Self::default();
        for item in artifacts
            .iter()
            .filter(|a| a.kind == ArtifactKind::ExternalRuleset)
        {
            if let Ok(relative) = item.target.strip_prefix(root.join("rulesets/AdBlock")) {
                let path = format!("rulesets/AdBlock/{}", relative.display());
                phases.record(
                    &path,
                    item.content
                        .lines()
                        .map(str::trim)
                        .filter(|r| !r.is_empty() && !r.starts_with('#')),
                );
            }
        }
        phases
    }

    pub(super) fn record<'a>(&mut self, path: &str, rows: impl Iterator<Item = &'a str> + Clone) {
        let can_pre_match = rows.clone().next().is_some() && rows.clone().all(eligible);
        self.shards.insert(path.to_owned(), can_pre_match);
        if !can_pre_match {
            // Ports are already emitted inline as well. Preserve the supported
            // SYN decision on that copy without enabling it on URL/UA rules.
            for row in rows.filter(|s| s.starts_with("DEST-PORT,") || s.starts_with("SRC-PORT,")) {
                self.ports.insert(format!("{row},REJECT"));
            }
        }
    }

    // Handle the single-source form before Raw/CDN and Full/Lite expansion.
    pub(super) fn project(&self, content: &str) -> String {
        let mut output = String::with_capacity(content.len());
        for line in content.split_inclusive('\n') {
            let row = line.trim_end_matches(['\r', '\n']);
            if let Some((url, options)) = row
                .strip_prefix("RULE-SET,")
                .and_then(|s| s.split_once(','))
                && let Some(path) = url
                    .strip_prefix(GITHUB_RAW_URL)
                    .or_else(|| url.strip_prefix(CDN_BASE_URL))
                && let Some(&pre) = self.shards.get(path)
                && matches!(
                    options,
                    "REJECT,extended-matching,pre-matching,update-interval=86400,no-resolve"
                        | "REJECT,extended-matching,update-interval=86400,no-resolve"
                )
            {
                output.push_str(&binding(url, pre));
            } else if self.ports.contains(row) {
                output.push_str(row);
                output.push_str(",pre-matching");
            } else {
                output.push_str(line);
                continue;
            }
            output.push_str(&line[row.len()..]);
        }
        output
    }
}

pub(super) fn binding(url: &str, pre: bool) -> String {
    let phase = if pre { ",pre-matching" } else { "" };
    format!("RULE-SET,{url},REJECT,extended-matching{phase},update-interval=86400,no-resolve")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projected_flags_follow_contents_and_keep_port_and_action_boundaries() {
        let good = "rulesets/AdBlock/AdBlock_Local_other_extra.list";
        let mixed = "rulesets/AdBlock/AdBlock_Advertising_03.list";
        let mut phases = Phases::default();
        phases.record(
            good,
            ["DOMAIN-SUFFIX,example.test", "DOMAIN-KEYWORD,ad"].into_iter(),
        );
        for invalid in [
            "URL-REGEX,^https",
            "USER-AGENT,Client",
            "PROCESS-NAME,test",
            "UNKNOWN,foo",
        ] {
            phases.record(mixed, ["DEST-PORT,7680", invalid].into_iter());
            for prefix in [CDN_BASE_URL, GITHUB_RAW_URL] {
                let supported = format!("{prefix}{good}");
                let other = format!("{prefix}{mixed}");
                let control = "DEST-PORT,7681,REJECT\nDEST-PORT,7680,REJECT-NO-DROP\nDOMAIN,fixture.test,REJECT-DROP,extended-matching,pre-matching";
                let raw = format!(
                    "{}\n{}\r\nDEST-PORT,7680,REJECT\n{control}",
                    binding(&supported, false),
                    binding(&other, true)
                );
                let expected = format!(
                    "{}\n{}\r\nDEST-PORT,7680,REJECT,pre-matching\n{control}",
                    binding(&supported, true),
                    binding(&other, false)
                );
                assert_eq!(phases.project(&raw), expected);
                assert_eq!(phases.project(&expected), expected);
            }
        }
    }
}
