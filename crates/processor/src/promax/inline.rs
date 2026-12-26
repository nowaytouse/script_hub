use super::rule::{RuleKind, SurgeRule, split_fields};
use std::collections::BTreeMap;

const PREFIX: &str = "Script Hub PROMAX ";
const REQUIREMENT: &str = "#!requirement=CORE_VERSION>=6010000";
const MAX_GROUP_ROWS: usize = 4096;

fn is_ip(kind: RuleKind) -> bool {
    matches!(
        kind,
        RuleKind::IpCidr | RuleKind::IpCidr6 | RuleKind::IpAsn | RuleKind::GeoIp
    )
}

fn is_port(kind: RuleKind) -> bool {
    matches!(
        kind,
        RuleKind::DestPort | RuleKind::SrcPort | RuleKind::InPort
    )
}

fn is_reject(policy: &str) -> bool {
    matches!(policy, "REJECT" | "REJECT-DROP" | "REJECT-NO-DROP")
}

fn grouped_rule(line: &str, in_ports: bool) -> Option<(SurgeRule, &'static str)> {
    // Only equivalent port rows and established pre-matching IP rows move here.
    if !in_ports && !line.ends_with(",no-resolve,pre-matching") {
        return None;
    }
    let rule = SurgeRule::parse(line).ok()?;
    if !rule.policy.as_deref().is_some_and(is_reject) {
        return None;
    }
    if in_ports && is_port(rule.kind) && rule.options.is_empty() {
        Some((rule, "Firewall ports"))
    } else if is_ip(rule.kind) && rule.options == ["NO-RESOLVE", "PRE-MATCHING"] {
        Some((rule, "IP pre-match"))
    } else {
        None
    }
}

pub(super) fn organize(content: &str) -> String {
    let mut output = Vec::new();
    let mut groups = Vec::new();
    let mut current = None;
    let mut in_rule = false;
    let mut in_ports = false;
    for line in content.lines() {
        if line.starts_with('[') && line.ends_with(']') {
            in_rule = line == "[Rule]";
        }
        match line {
            "# --- SYNCED PORT RULES START ---" => in_ports = true,
            "# --- SYNCED PORT RULES END ---" => in_ports = false,
            _ => {}
        }
        if let Some((rule, label)) = in_rule.then(|| grouped_rule(line, in_ports)).flatten() {
            let policy = rule
                .policy
                .as_deref()
                .expect("grouped rule requires a policy");
            let key = (label, policy.to_owned());
            if current.as_ref() != Some(&key)
                || groups
                    .last()
                    .is_some_and(|(_, rows): &(String, Vec<String>)| rows.len() == MAX_GROUP_ROWS)
            {
                let name = format!("{PREFIX}{label} {:02}", groups.len() + 1);
                let pre = if is_ip(rule.kind) {
                    ",pre-matching"
                } else {
                    ""
                };
                output.push(format!("RULE-SET,{name},{policy},no-resolve{pre}"));
                groups.push((name, Vec::new()));
                current = Some(key);
            }
            groups
                .last_mut()
                .expect("current group exists")
                .1
                .push(rule.render_external());
        } else {
            current = None;
            output.push(line.to_owned());
        }
    }
    if groups.is_empty() {
        return content.to_owned();
    }
    if !output.iter().any(|line| line == REQUIREMENT) {
        output.insert(1, REQUIREMENT.to_owned());
    }
    for (name, rows) in groups {
        output.push(String::new());
        output.push(format!("[Ruleset {name}]"));
        output.extend(rows);
    }
    output.join("\n") + "\n"
}

const STUDIO_GROUP: &str = "Script Hub Studio action ";

pub(super) fn studio_reference(index: usize) -> String {
    format!("(RULE-SET,{STUDIO_GROUP}{index:02},extended-matching,no-resolve)")
}

pub(super) fn studio_group(index: usize, matchers: &[String]) -> String {
    format!(
        "\n[Ruleset {STUDIO_GROUP}{index:02}]\n{}\n",
        matchers.join("\n")
    )
}

// Validate the original logical predicates, never the name of a ruleset.
// Only flat, numbered groups of ordinary domain matchers are allowed here.
// Each reference is expanded before running the normal PROMAX safety checks.
fn expand_studio(content: &str) -> Result<Option<String>, &'static str> {
    let mut parts = content.split("\n[Ruleset Script Hub Studio action ");
    let visible = parts.next().unwrap();
    if !visible.lines().any(|s| s == "#!name=PROMAX-Studio")
        || !visible
            .lines()
            .any(|s| s == "#!requirement=CORE_VERSION>=6011000")
        || visible
            .lines()
            .any(|s| s.trim_start().to_ascii_lowercase().starts_with("[ruleset "))
    {
        return Err("invalid Studio inline ruleset header");
    }
    let mut groups = BTreeMap::new();
    for part in parts {
        let mut lines = part.lines();
        let id = lines
            .next()
            .and_then(|s| s.strip_suffix(']'))
            .ok_or("invalid Studio group")?;
        let index = id
            .parse::<usize>()
            .map_err(|_| "invalid Studio group number")?;
        if index > 99 || id != format!("{index:02}") {
            return Err("invalid Studio group number");
        }
        let mut rules = Vec::new();
        for line in lines.filter(|s| !s.is_empty()) {
            let rule = SurgeRule::parse(line).map_err(|_| "invalid Studio matcher")?;
            if rules.len() >= MAX_GROUP_ROWS
                || !matches!(
                    rule.kind,
                    RuleKind::Domain
                        | RuleKind::DomainSuffix
                        | RuleKind::DomainKeyword
                        | RuleKind::DomainWildcard
                )
                || rule.policy.is_some()
                || !rule.options.is_empty()
                || line.contains(['(', ')'])
                || rule.render_external() != line
            {
                return Err("unsafe Studio matcher");
            }
            rules.push(format!("({line},extended-matching)"));
        }
        let predicate = match rules.as_slice() {
            [] => return Err("empty Studio group"),
            [only] => only.clone(),
            _ => format!("(OR,({}))", rules.join(",")),
        };
        if groups
            .insert(studio_reference(index), (predicate, false))
            .is_some()
        {
            return Err("duplicate Studio group");
        }
    }
    const LIMIT: usize = 16 * 1024 * 1024;
    let mut output = String::new();
    let mut in_rule = false;
    for line in visible.lines() {
        if line.starts_with('[') {
            in_rule = line == "[Rule]";
        }
        let mut rest = line;
        while let Some((prefix, suffix)) = rest.split_once("(RULE-SET,Script Hub Studio action ") {
            let (id, tail) = suffix
                .split_once(')')
                .ok_or("invalid Studio action reference")?;
            let key = format!("(RULE-SET,{STUDIO_GROUP}{id})");
            let (predicate, used) = groups
                .get_mut(&key)
                .ok_or("unknown Studio action reference")?;
            if !in_rule
                || !line.starts_with("AND,((")
                || output.len() + prefix.len() + predicate.len() > LIMIT
            {
                return Err("invalid Studio inline action expansion");
            }
            output.push_str(prefix);
            output.push_str(predicate);
            *used = true;
            rest = tail;
        }
        output.push_str(rest);
        output.push('\n');
    }
    if groups.values().any(|(_, used)| !used) || output.len() > LIMIT {
        return Err("unreferenced or oversized Studio action group");
    }
    Ok(Some(output))
}

/// Expand only our bounded, non-nested format; arbitrary profiles are untouched.
pub(super) fn expand(content: &str) -> Result<Option<String>, &'static str> {
    if content.contains("\n[Ruleset Script Hub Studio action ") {
        return expand_studio(content);
    }
    let Some(_) = content
        .lines()
        .find(|line| line.starts_with(&format!("[Ruleset {PREFIX}")))
    else {
        return Ok(None);
    };
    if !content.lines().any(|line| line == REQUIREMENT) {
        return Err("PROMAX inline rulesets require CORE_VERSION>=6010000");
    }

    let mut groups = BTreeMap::new();
    let mut visible = Vec::new();
    let mut current = None;
    for line in content.lines() {
        if let Some(section) = line
            .strip_prefix('[')
            .and_then(|line| line.strip_suffix(']'))
        {
            current = section
                .strip_prefix("Ruleset ")
                .filter(|name| name.starts_with(PREFIX));
            if let Some(name) = current {
                if groups.insert(name, Vec::new()).is_some() {
                    return Err("duplicate PROMAX inline ruleset");
                }
                if visible.last() == Some(&"") {
                    visible.pop();
                }
                continue;
            }
        }
        if let Some(name) = current {
            if let Some(row) = super::validation::external_rule_line(line) {
                let rows = groups.get_mut(name).expect("current group exists");
                if rows.len() >= MAX_GROUP_ROWS {
                    return Err("PROMAX inline ruleset exceeds its row limit");
                }
                rows.push(row);
            }
        } else {
            visible.push(line);
        }
    }

    let mut in_rule = false;
    let mut output = String::with_capacity(content.len());
    for line in visible {
        if line.starts_with('[') && line.ends_with(']') {
            in_rule = line == "[Rule]";
        }
        if in_rule && line.starts_with("RULE-SET,Script Hub PROMAX ") {
            let fields =
                split_fields(line).map_err(|_| "invalid PROMAX inline ruleset reference")?;
            let (name, policy, pre) = match fields.as_slice() {
                [_, name, policy, no] if no == "no-resolve" => (name, policy, false),
                [_, name, policy, no, pre] if no == "no-resolve" && pre == "pre-matching" => {
                    (name, policy, true)
                }
                _ => return Err("invalid PROMAX inline ruleset options"),
            };
            if !is_reject(policy) {
                return Err("invalid PROMAX inline ruleset policy");
            }
            let rows = groups
                .remove(name.as_str())
                .ok_or("missing or repeated PROMAX inline ruleset reference")?;
            if rows.is_empty() {
                return Err("empty PROMAX inline ruleset");
            }
            for row in rows {
                let mut rule = SurgeRule::parse(row).map_err(|_| "invalid PROMAX inline rule")?;
                if rule.policy.is_some()
                    || if pre {
                        !is_ip(rule.kind) || rule.options != ["NO-RESOLVE"]
                    } else {
                        !is_port(rule.kind) || !rule.options.is_empty()
                    }
                {
                    return Err("invalid matcher or options inside PROMAX inline ruleset");
                }
                if pre {
                    rule.options.push("PRE-MATCHING".into());
                }
                output.push_str(&rule.render_module(policy));
                output.push('\n');
            }
        } else {
            output.push_str(line);
            output.push('\n');
        }
    }
    if !groups.is_empty() {
        return Err("unreferenced PROMAX inline ruleset");
    }
    Ok(Some(output.trim_end().to_owned() + "\n"))
}

#[cfg(test)]
mod tests {
    use super::{expand, organize};
    use crate::promax::{
        artifact::convert_surge_to_shadowrocket,
        validation::{validate_shadowrocket_module, validate_surge_module},
    };

    #[test]
    fn studio_action_groups_are_flat_and_revalidated_after_expansion() {
        let reference = super::studio_reference(1);
        let group = super::studio_group(
            1,
            &[
                "DOMAIN,sponsor.test".into(),
                "DOMAIN-SUFFIX,peer.test".into(),
            ],
        );
        let good = format!(
            "#!name=PROMAX-Studio\n#!requirement=CORE_VERSION>=6011000\n[Rule]\nAND,({reference},(SCRIPT,gate)),REJECT-DROP\n{group}"
        );
        assert!(validate_surge_module(&good).is_empty());
        let plain = expand(&good).unwrap().unwrap();
        assert!(plain.contains("AND,((OR,((DOMAIN,sponsor.test,extended-matching),(DOMAIN-SUFFIX,peer.test,extended-matching))),(SCRIPT,gate)),REJECT-DROP"));
        assert!(!plain.contains("RULE-SET,"));
        for bad in [
            good.replace("sponsor.test", "apple.com"),
            good.replace(
                "DOMAIN,sponsor.test",
                "RULE-SET,https://unreviewed.test/ads.list",
            ),
            good.replace("DOMAIN,sponsor.test", "SCRIPT,another"),
            good.replace("sponsor.test", "sponsor.test,DIRECT"),
            good.replace("sponsor.test", "sponsor.test,no-resolve"),
            good.replace("action 01]", "action 02]"),
            good.replace(",no-resolve)", ")"),
            good.replace("#!requirement=", "# disabled="),
            format!("{good}{group}"),
            format!("{good}{}", group.replace("01]", "02]")),
            good.clone() + "[Rule]\nFINAL,DIRECT\n",
        ] {
            assert!(!validate_surge_module(&bad).is_empty(), "{bad}");
        }
    }

    const FIXTURE: &str = "\
#!name=PROMAX fixture
#!requirement=CORE_VERSION>=6010000
[IP Rewrite]
192.0.2.10 = reject
[Rule]
# --- SYNCED PORT RULES START ---
DEST-PORT,4444,REJECT-DROP
DEST-PORT,5555,REJECT
DEST-PORT,6666,REJECT
# --- SYNCED PORT RULES END ---
IP-CIDR,192.0.2.10/32,REJECT,no-resolve,pre-matching
IP-ASN,64496,REJECT,no-resolve,pre-matching
RULE-SET,https://raw.githubusercontent.com/nowaytouse/script_hub/master/rulesets/AdBlock/AdBlock_Local.list,REJECT,no-resolve
IP-CIDR,192.0.2.10/32,REJECT-DROP,no-resolve
";

    #[test]
    fn groups_round_trip_without_moving_filters_or_changing_policy() {
        let module = organize(FIXTURE);
        assert!(module.contains("[Ruleset Script Hub PROMAX Firewall ports 01]\nDEST-PORT,4444"));
        assert!(module.contains("[Ruleset Script Hub PROMAX Firewall ports 02]\nDEST-PORT,5555"));
        assert!(module.contains(
            "[Ruleset Script Hub PROMAX IP pre-match 03]\nIP-CIDR,192.0.2.10/32,no-resolve"
        ));
        assert_eq!(expand(&module).unwrap().unwrap(), FIXTURE);
        assert_eq!(organize(&module), module);
        assert!(validate_surge_module(&module).is_empty());
        assert!(!validate_shadowrocket_module(&module).is_empty());
        assert_eq!(
            convert_surge_to_shadowrocket(&module),
            convert_surge_to_shadowrocket(FIXTURE)
        );
    }

    #[test]
    fn rejects_invalid_groups_and_keeps_safety_checks_on_grouped_rows() {
        let module = organize(FIXTURE);
        for invalid in [
            module.replace(super::REQUIREMENT, ""),
            module.replace("IP-ASN,64496,no-resolve", "IP-ASN,64496"),
            module.replace(
                "[Ruleset Script Hub PROMAX Firewall ports 01]",
                "[Ruleset Script Hub PROMAX Firewall ports 02]",
            ),
            module.replace("DEST-PORT,4444\n", "DEST-PORT,5223\n"),
            module.replace("DEST-PORT,4444\n", "DEST-PORT,4444,REJECT\n"),
        ] {
            assert!(!validate_surge_module(&invalid).is_empty());
        }
    }
}
