use super::{
    Client, MAX_TEMPLATES, Template, VaultError, derived, flclash, inline_comment, slot_ranges,
};
use std::collections::BTreeMap;

fn group_row<'a>(active: &mut bool, line: &'a str) -> Option<(&'a str, &'a str)> {
    let line = inline_comment(line).0.trim();
    if line.starts_with('[') {
        *active = line.eq_ignore_ascii_case("[Proxy Group]");
    }
    if !*active || line.starts_with(['#', ';']) || line.starts_with("//") {
        return None;
    }
    let (name, args) = line.split_once('=')?;
    Some((name.trim(), args.trim()))
}

pub(crate) fn subscription_groups(template: &Template) -> BTreeMap<String, String> {
    let mut active = false;
    match template.client {
        Client::Surge => template
            .content
            .lines()
            .filter_map(|line| group_row(&mut active, line))
            .filter_map(|(name, args)| {
                let value = derived::fields(args).find_map(|field| {
                    let (key, value) = field.split_once('=')?;
                    (key.trim() == "policy-path").then(|| value.trim().trim_matches('"'))
                })?;
                let ranges = slot_ranges(value).ok()?;
                let [(0, end, key)] = ranges.as_slice() else {
                    return None;
                };
                (*end == value.len()).then(|| (key.clone(), name.to_owned()))
            })
            .collect(),
        Client::FlClash => flclash::group_names(template).unwrap_or_default(),
        _ => BTreeMap::new(),
    }
}

pub(crate) fn add_subscription_group(
    template: &Template,
    source: &str,
    name: &str,
) -> Result<Template, VaultError> {
    if name.is_empty()
        || name.trim() != name
        || name.chars().count() > 64
        || !name
            .chars()
            .all(|c| c.is_alphanumeric() || " ._-()".contains(c))
        || !name.chars().any(char::is_alphanumeric)
        || matches!(
            name.to_ascii_uppercase().as_str(),
            "DIRECT"
                | "PROXY"
                | "REJECT"
                | "REJECT-DROP"
                | "REJECT-NO-DROP"
                | "FINAL"
                | "GLOBAL"
                | "PASS"
                | "COMPATIBLE"
                | "SYSTEM"
        )
    {
        return Err(VaultError::Format);
    }
    let names = subscription_groups(template);
    let base = names.get(source).ok_or(VaultError::Format)?;
    let used = super::subscription_slots(template);
    let next = (1..=MAX_TEMPLATES)
        .map(|i| format!("SUBSCRIPTION_{i}"))
        .find(|k| !used.contains(k))
        .ok_or(VaultError::TooLarge)?;
    let slot = format!("{{{{{next}}}}}");
    let content = match template.client {
        Client::Surge => extend_surge(&template.content, base, source, name, &slot)?,
        Client::FlClash => flclash::extend_group(template, source, base, name, &slot)?,
        _ => return Err(VaultError::Format),
    };
    let updated = Template {
        name: template.name.clone(),
        client: template.client,
        content,
    };
    if subscription_groups(&updated).get(&next).map(String::as_str) != Some(name) {
        return Err(VaultError::Format);
    }
    Ok(updated)
}

fn extend_surge(
    content: &str,
    base: &str,
    source: &str,
    name: &str,
    slot: &str,
) -> Result<String, VaultError> {
    let marker = format!("{{{{{source}}}}}");
    let mut definition = None;
    let mut last = None;
    let mut linked = false;
    let mut active = false;
    let mut output = String::new();
    let newline = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    for raw in content.split_inclusive('\n') {
        let Some((group, args)) = group_row(&mut active, raw.trim_end_matches(['\n', '\r'])) else {
            super::checked_push(&mut output, raw)?;
            continue;
        };
        if group.eq_ignore_ascii_case(name) {
            return Err(VaultError::Format);
        }
        if group == base {
            if definition.is_some() || args.matches(&marker).count() != 1 {
                return Err(VaultError::Format);
            }
            let mut fields = derived::fields(args)
                .filter(|field| {
                    !field
                        .split_once('=')
                        .is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case("hidden"))
                })
                .collect::<Vec<_>>();
            fields.push("hidden=1");
            definition = Some(fields.join(", ").replace(&marker, slot));
        }
        let mut line = raw.to_owned();
        let mut provider = false;
        for field in derived::fields(args) {
            let Some((key, value)) = field.split_once('=') else {
                continue;
            };
            match key.trim() {
                "policy-path" => provider = true,
                "include-other-group" => {
                    let list = value.trim().trim_matches('"');
                    if list.split(',').any(|v| v.trim() == base) {
                        linked = true;
                        line = line.replacen(
                            field,
                            &format!("include-other-group=\"{list},{name}\""),
                            1,
                        );
                    }
                }
                _ => {}
            }
        }
        super::checked_push(&mut output, &line)?;
        if provider {
            last = Some(output.trim_end_matches(['\r', '\n']).len())
        }
    }
    if !linked {
        return Err(VaultError::Format);
    }
    let insert = format!(
        "{newline}{name} = {}",
        definition.ok_or(VaultError::Format)?
    );
    output.insert_str(last.ok_or(VaultError::Format)?, &insert);
    if output.len() > super::MAX_TEMPLATE_BYTES {
        return Err(VaultError::TooLarge);
    }
    Ok(output)
}
