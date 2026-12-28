use super::{Client, Template, VaultError};
use std::collections::{BTreeMap, BTreeSet};

/// Managed names only; neither template contents nor unrecognized URLs are returned.
pub struct TemplateRuleReferences {
    pub names: Vec<String>,
    pub unsupported_count: usize,
}

pub fn final_ruleset_references(template: &Template) -> Result<TemplateRuleReferences, VaultError> {
    if template.client != Client::Surge {
        return Err(VaultError::Format);
    }
    let mut section = "";
    let mut sections: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for raw in template.content.lines() {
        let line = raw.trim();
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|line| line.strip_suffix(']'))
        {
            section = name;
        } else if !line.is_empty() && !line.starts_with(['#', ';']) && !line.starts_with("//") {
            sections.entry(section).or_default().push(line);
        }
    }
    fn visit<'a>(
        name: &'a str,
        sections: &BTreeMap<&'a str, Vec<&'a str>>,
        active: &mut BTreeSet<&'a str>,
        names: &mut BTreeSet<String>,
        unsupported: &mut usize,
    ) -> Result<(), VaultError> {
        if active.len() >= 8 || !active.insert(name) {
            return Err(VaultError::Format);
        }
        let lines = sections.get(name).ok_or(VaultError::Format)?;
        for line in lines {
            let mut fields = line.split(',').map(str::trim);
            if fields.next() != Some("RULE-SET") {
                continue;
            }
            let value = fields.next().ok_or(VaultError::Format)?;
            let nested = format!("Ruleset {value}");
            if let Some((key, _)) = sections.get_key_value(nested.as_str()) {
                visit(key, sections, active, names, unsupported)?;
                continue;
            }
            if matches!(value, "LAN" | "SYSTEM") {
                continue;
            }
            let suffix = value.strip_prefix("https://raw.githubusercontent.com/nowaytouse/script_hub/master/rulesets/RULE-SET/")
                .or_else(|| value.strip_prefix("https://cdn.jsdelivr.net/gh/nowaytouse/script_hub@master/rulesets/RULE-SET/"));
            let stem = suffix
                .and_then(|s| s.strip_prefix("github/").or(Some(s)))
                .and_then(|s| s.strip_suffix(".list"));
            match stem.filter(|s| {
                !s.is_empty()
                    && s.bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
            }) {
                Some(stem) => {
                    names.insert(stem.to_owned());
                }
                None => *unsupported += 1,
            }
        }
        active.remove(name);
        Ok(())
    }
    let mut names = BTreeSet::new();
    let mut unsupported_count = 0;
    visit(
        "Rule",
        &sections,
        &mut BTreeSet::new(),
        &mut names,
        &mut unsupported_count,
    )?;
    Ok(TemplateRuleReferences {
        names: names.into_iter().collect(),
        unsupported_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_only_reachable_nested_references_without_exposing_external_urls() {
        let template = Template {
            name: "fixture".into(), client: Client::Surge,
            content: "[Rule]\nRULE-SET,Outer,DIRECT\nRULE-SET,https://private.invalid/x?token=secret,DIRECT\n[Ruleset Outer]\nRULE-SET,https://raw.githubusercontent.com/nowaytouse/script_hub/master/rulesets/RULE-SET/JP.list\n[Ruleset Unused]\nRULE-SET,https://raw.githubusercontent.com/nowaytouse/script_hub/master/rulesets/RULE-SET/AI.list\n".into(),
        };
        let result = final_ruleset_references(&template).unwrap();
        assert_eq!(result.names, ["JP"]);
        assert_eq!(result.unsupported_count, 1);
    }

    #[test]
    fn bundled_surge_exposes_its_effective_rulesets() {
        let docs = include_str!("../../../../../docs/TEMPLATES.md");
        let password = crate::vault::tests::documented_sample_password(docs);
        let crlf = docs.lines().collect::<Vec<_>>().join("\r\n");
        assert!(password == crate::vault::tests::documented_sample_password(&crlf));
        let vault = super::super::unlock_for_display(
            include_bytes!("../../../assets/templates.vault"),
            password,
        )
        .unwrap();
        let surge = vault
            .library()
            .templates
            .iter()
            .find(|t| t.client == Client::Surge)
            .unwrap();
        let refs = final_ruleset_references(surge).unwrap();
        assert!(refs.names.iter().any(|name| name == "GlobalProxy"));
        assert!(refs.names.iter().any(|name| name == "Microsoft_direct"));
        for file in crate::rulesets::REGIONAL_SERVICES {
            let code = file.trim_end_matches(".list");
            assert!(refs.names.iter().any(|name| name == code), "{code}");
        }
        for name in [
            "JP",
            "StreamJP",
            "NSFW",
            "Pixiv",
            "StreamKR",
            "StreamDE",
            "StreamUS",
            "StreamFR",
            "StreamGB",
            "StreamNL",
            "StreamLT",
            "StreamIN",
            "StreamSG",
            "StreamMY",
            "Spotify",
            "Spotify_ip",
            "Netflix_ip",
            "Crypto",
            "AI_direct",
            "AI_proxy",
            "AI_proxy_ip",
            "AI_proxy_extra",
            "HK",
            "HK_extra",
            "MO",
            "TW",
            "TW_extra",
        ] {
            assert!(refs.names.iter().any(|item| item == name), "{name}");
        }
    }
}
