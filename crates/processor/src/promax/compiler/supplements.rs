//! A new browser-derived host must not take ownership of an existing rule.
//! Reuse the compiler's exact-rule index. Only the routes, option-bearing
//! rules and broad patterns need a second, temporary index at build time.
use super::{AdBlockManager, HashSet};
use crate::dns_name::ancestors;
use regex::{RegexSet, RegexSetBuilder};
use std::fs;

pub(super) struct Supplement {
    pub source: String,
    pub category: String,
    pub rules: Vec<(usize, String)>,
}

#[derive(Default)]
struct Conflicts {
    exact: HashSet<String>,
    suffix: HashSet<String>,
    patterns: RegexSet,
}

impl Conflicts {
    fn load(manager: &AdBlockManager) -> Result<Self, String> {
        let mut index = Self::default();
        let mut patterns = HashSet::new();
        let mut add = |index: &mut Self, line: &str| -> Result<(), String> {
            let mut fields = line.split(',');
            let kind = fields.next().unwrap_or_default();
            if !kind.starts_with("DOMAIN") {
                return Ok(());
            }
            let name = fields
                .next()
                .filter(|s| !s.is_empty())
                .ok_or("missing target in domain policy")?
                .to_ascii_lowercase();
            match kind {
                "DOMAIN" => index.exact.insert(name),
                "DOMAIN-SUFFIX" => index.suffix.insert(name),
                "DOMAIN-KEYWORD" => patterns.insert(regex::escape(&name)),
                "DOMAIN-WILDCARD" if !name.contains(['[', ']']) => patterns.insert(format!(
                    "^{}$",
                    regex::escape(&name)
                        .replace(r"\*", ".*")
                        .replace(r"\?", ".")
                )),
                _ => return Err(format!("review {kind} before expanding browser filters")),
            };
            Ok(())
        };

        let root = &manager.root_dir;
        let dir = root.join("rulesets/RULE-SET");
        for entry in
            fs::read_dir(dir).map_err(|e| format!("cannot inspect routing catalog: {e}"))?
        {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.extension().is_some_and(|e| e == "list") {
                let text = crate::filesystem::read_public_bounded(root, &path, 8 * 1024 * 1024)?;
                for line in text
                    .lines()
                    .map(str::trim)
                    .filter(|s| s.starts_with("DOMAIN"))
                {
                    add(&mut index, crate::strip_inline_comment(line).trim())?;
                }
            }
        }
        if index.exact.is_empty() && index.suffix.is_empty() {
            return Err("empty routing catalog for browser filters".into());
        }
        for row in manager.seen_rules.values().flat_map(|m| m.keys()) {
            if let Some((kind, target)) = row.split_once(',')
                && (!matches!(kind, "DOMAIN" | "DOMAIN-SUFFIX") || target.contains(','))
            {
                add(&mut index, row)?;
            }
        }
        index.patterns = RegexSetBuilder::new(patterns)
            .size_limit(16 * 1024 * 1024)
            .build()
            .map_err(|e| format!("cannot check domain conflicts: {e}"))?;
        Ok(index)
    }

    fn overlaps(&self, manager: &AdBlockManager, rule: &str, name: &str) -> bool {
        let known = |row: &str| manager.seen_rules.values().any(|m| m.contains_key(row));
        self.exact.contains(name)
            || known(rule)
            || ancestors(name).any(|parent| {
                self.suffix.contains(parent) || known(&format!("DOMAIN-SUFFIX,{parent}"))
            })
            || self.patterns.is_match(name)
    }
}

pub(super) fn apply(manager: &mut AdBlockManager, feeds: Vec<Supplement>) -> Result<(), String> {
    if feeds.is_empty() {
        return Ok(());
    }
    let conflicts = Conflicts::load(manager)?;
    for feed in feeds {
        manager.current_source = feed.source;
        let total = feed.rules.len();
        let mut skipped = 0;
        for (line, rule) in feed.rules {
            let name = rule
                .strip_prefix("DOMAIN,")
                .ok_or("expected exact browser host")?;
            if conflicts.overlaps(manager, &rule, name) {
                skipped += 1;
                continue;
            }
            manager.current_line = line;
            manager.add_rule_line(&rule, "REJECT", &feed.category);
        }
        println!(
            "[INFO] {}: {skipped}/{total} browser hosts already covered or routed, {} sent to safety review",
            crate::redact_url(&manager.current_source),
            total - skipped
        );
    }
    Ok(())
}
