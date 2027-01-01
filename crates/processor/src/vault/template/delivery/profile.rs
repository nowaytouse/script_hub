//! Offline, section-aware Surge form. Unknown lines, comments, includes, BOM
//! and line endings in an opened document are never rewritten by a no-op.
use super::super::{
    self as template, Client, Template, VaultError, derived, inline_comment, surge_api,
};
use super::{Invalid, MAX, Origin, Text};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
    path::Path,
};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

const GENERAL: &str = "[General]";
const TEST: &str = "[Testing]";
const MITM: &str = "[MITM]";
const MT: &str = "[MTProto]";
const GROUPS: &str = "[Proxy Group]";
const SECTIONS: [&str; 5] = [GENERAL, TEST, MITM, MT, GROUPS];
use surge_api::FIELDS as CONTROL;
const API: &str = CONTROL[0];
const TESTS: [(&str, &str); 6] = [
    (GENERAL, "internet-test-url"),
    (GENERAL, "proxy-test-url"),
    (TEST, "download-url"),
    (TEST, "download-url-proxy"),
    (TEST, "upload-url"),
    (TEST, "upload-url-proxy"),
];

#[derive(Default, Zeroize, ZeroizeOnDrop)]
pub(crate) struct Fields {
    pub tests: [String; 6],
    pub hosts: String,
    pub h2: Option<bool>,
    pub certificate: String,
    pub passphrase: String,
    pub mt: bool,
    pub port: String,
    pub secret: String,
    pub ipv6: Option<bool>,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Summary {
    pub tests: usize,
    pub mitm: bool,
    pub certificate: bool,
    pub mt: bool,
    pub controller: bool,
    pub includes: usize,
}

pub(crate) struct Local {
    pub original: Template,
    pub slots: Template,
    pub urls: Vec<Text>,
    pub names: Vec<Text>,
    pub key: Option<Text>,
    pub locked: bool,
    pub summary: Summary,
}

fn private(s: &str) -> Text {
    Zeroizing::new(s.to_owned())
}

fn unquote(value: &str) -> &str {
    value
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(value)
}

fn range(input: &str, part: &str) -> Range<usize> {
    let start = part.as_ptr() as usize - input.as_ptr() as usize;
    start..start + part.len()
}

// References point into the original, not a re-serialized INI document.
struct Row<'a> {
    line: &'a str,
    value: &'a str,
}
#[derive(Default)]
struct Layout<'a> {
    headers: BTreeMap<&'static str, &'a str>,
    fields: BTreeMap<(&'static str, &'a str), Row<'a>>,
    groups: Vec<(&'a str, &'a str)>,
    members: Vec<&'a str>,
    definitions: BTreeMap<&'a str, &'a str>,
    includes: usize,
}

impl<'a> Layout<'a> {
    fn parse(input: &'a str) -> Result<Self, Invalid> {
        if input.len() > MAX || input.contains('\0') {
            return Err(Invalid::Template);
        }
        let mut doc = Self::default();
        let mut active = None;
        for raw in input.trim_start_matches('\u{feff}').split_inclusive('\n') {
            let line = inline_comment(raw).0.trim();
            if line
                .get(..16)
                .is_some_and(|s| s.eq_ignore_ascii_case("#!managed-config"))
            {
                return Err(Invalid::Managed);
            }
            if line
                .get(..9)
                .is_some_and(|s| s.eq_ignore_ascii_case("#!include"))
            {
                doc.includes += 1;
                if matches!(active, Some(GENERAL | MITM | MT | TEST)) {
                    return Err(Invalid::Managed);
                }
            }
            if line.starts_with('[') {
                if !line.ends_with(']') {
                    return Err(Invalid::Template);
                }
                active = SECTIONS.into_iter().find(|s| line.eq_ignore_ascii_case(s));
                if let Some(sec) = active
                    && doc.headers.insert(sec, raw).is_some()
                {
                    return Err(Invalid::Template);
                }
                continue;
            }
            let Some(sec) = active else {
                continue;
            };
            if line.is_empty() || line.starts_with(['#', ';']) || line.starts_with("//") {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                if sec != GROUPS {
                    return Err(Invalid::Template);
                }
                continue;
            };
            let name = k.trim();
            if sec == GROUPS {
                let mut found = false;
                for option in derived::fields(v) {
                    if let Some((k, value)) = option.split_once('=')
                        && k.trim().eq_ignore_ascii_case("include-other-group")
                    {
                        doc.members.push(unquote(value.trim()));
                    }
                    if let Some((k, value)) = option.split_once('=')
                        && k.trim().eq_ignore_ascii_case("policy-path")
                    {
                        let value = unquote(value.trim());
                        if found
                            || doc.groups.len() >= crate::vault::MAX_TEMPLATES
                            || doc.groups.iter().any(|(n, _)| n.eq_ignore_ascii_case(name))
                            || name.is_empty()
                        {
                            return Err(Invalid::Template);
                        }
                        found = true;
                        doc.groups.push((name, value));
                        doc.definitions.insert(name, v);
                    }
                }
            } else {
                if doc.fields.len() >= 1024
                    || name.is_empty()
                    || line.contains("#!")
                    || doc.row(sec, name).is_some()
                {
                    return Err(Invalid::Template);
                }
                doc.fields.insert(
                    (sec, name),
                    Row {
                        line: raw,
                        value: v.trim(),
                    },
                );
            }
        }
        if !doc.headers.contains_key(GENERAL) {
            return Err(Invalid::Template);
        }
        Ok(doc)
    }
    fn row(&self, section: &str, key: &str) -> Option<&Row<'a>> {
        self.fields
            .iter()
            .find(|((s, k), _)| *s == section && k.eq_ignore_ascii_case(key))
            .map(|(_, r)| r)
    }
    fn get(&self, section: &str, key: &str) -> Option<&'a str> {
        self.row(section, key).map(|r| unquote(r.value))
    }
    fn flag(&self, section: &str, key: &str) -> Option<bool> {
        self.get(section, key).and_then(|v| {
            if v == "1" || v.eq_ignore_ascii_case("true") {
                Some(true)
            } else if v == "0" || v.eq_ignore_ascii_case("false") {
                Some(false)
            } else {
                None
            }
        })
    }
    fn key(&self) -> Result<Option<&'a str>, Invalid> {
        let Some(row) = self.row(GENERAL, API) else {
            if CONTROL[1..].iter().any(|k| self.row(GENERAL, k).is_some()) {
                return Err(Invalid::Password);
            }
            return Ok(None);
        };
        let Some((key, host)) = row.value.split_once('@') else {
            return Err(Invalid::Password);
        };
        if host != "127.0.0.1:6171" || !surge_api::valid(key) {
            return Err(Invalid::Password);
        }
        Ok(Some(key))
    }
    fn summary(&self) -> Summary {
        Summary {
            tests: TESTS
                .iter()
                .filter(|(s, k)| self.get(s, k).is_some())
                .count(),
            mitm: self.headers.contains_key(MITM),
            certificate: self.get(MITM, "ca-p12").is_some(),
            mt: self.headers.contains_key(MT),
            controller: self.get(GENERAL, "external-controller-access").is_some(),
            includes: self.includes,
        }
    }

    // Match which groups actually consume this provider. Two source families
    // may use the same URLs or share consumers with different filters.
    fn inherited_slot(&self, name: &str) -> Result<&'static str, Invalid> {
        let same_routes = |base: &str| {
            let mut used = false;
            for list in &self.members {
                let uses = |n: &str| list.split(',').any(|item| item.trim() == n);
                let present = uses(name);
                if present != uses(base) {
                    return false;
                }
                used |= present;
            }
            used
        };
        let candidates = [self.groups[0].0, self.groups[1].0];
        match candidates.map(same_routes) {
            [true, false] => Ok("SUBSCRIPTION_1"),
            [false, true] => Ok("SUBSCRIPTION_2"),
            [true, true] => {
                let options = |provider: &str| {
                    derived::fields(self.definitions[provider])
                        .filter(|arg| {
                            !arg.split_once('=').is_some_and(|(key, _)| {
                                key.trim().eq_ignore_ascii_case("policy-path")
                                    || key.trim().eq_ignore_ascii_case("hidden")
                            })
                        })
                        .collect::<Vec<_>>()
                };
                let actual = options(name);
                if options(candidates[0]) == actual {
                    Ok("SUBSCRIPTION_1")
                } else if options(candidates[1]) == actual {
                    Ok("SUBSCRIPTION_2")
                } else {
                    Err(Invalid::Migrate)
                }
            }
            [false, false] => Err(Invalid::Migrate),
        }
    }
    fn settings(&self) -> Fields {
        Fields {
            tests: TESTS.map(|(section, k)| self.get(section, k).unwrap_or_default().to_owned()),
            hosts: self.get(MITM, "hostname").unwrap_or_default().to_owned(),
            h2: self.flag(MITM, "h2"),
            mt: self.headers.contains_key(MT),
            port: self.get(MT, "port").unwrap_or("5753").to_owned(),
            secret: self.get(MT, "secret").unwrap_or_default().to_owned(),
            ipv6: self.flag(MT, "ipv6"),
            certificate: String::new(),
            passphrase: String::new(),
        }
    }
}

pub(crate) fn settings(content: &str) -> Result<(Fields, Summary), Invalid> {
    let doc = Layout::parse(content)?;
    Ok((doc.settings(), doc.summary()))
}

impl Local {
    pub fn read(path: &Path) -> Result<Self, Invalid> {
        if !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("conf"))
        {
            return Err(Invalid::Template);
        }
        let source = template::import_template(path, Client::Surge).map_err(|_| Invalid::Open)?;
        Self::new(source)
    }

    fn new(original: Template) -> Result<Self, Invalid> {
        let raw = original.content.as_str();
        if raw.contains("{{SUBSCRIPTION_") {
            return Err(Invalid::Template);
        }
        let layout = Layout::parse(raw)?;
        let mut content = private(raw);
        let mut names = Vec::new();
        let mut urls = Vec::new();
        for (i, (name, url)) in layout.groups.iter().enumerate() {
            template::validate_subscription_url(url).map_err(|_| Invalid::Address(i))?;
            names.push(private(name));
            urls.push(private(url));
        }
        for (i, (_, url)) in layout.groups.iter().enumerate().rev() {
            content.replace_range(range(raw, url), &format!("{{{{SUBSCRIPTION_{}}}}}", i + 1));
        }
        let slots = Template {
            name: String::new(),
            client: Client::Surge,
            content: std::mem::take(&mut content),
        };
        let key = layout.key();
        let locked = key.is_err();
        let key = key.ok().flatten().map(private);
        let summary = layout.summary();
        Ok(Self {
            original,
            slots,
            urls,
            names,
            key,
            locked,
            summary,
        })
    }
}

// An offline edit may drop direct callers of explicitly removed providers.
// The summary is shown before the user copies or saves the resulting profile.
#[derive(Clone, Copy, Default)]
pub(crate) struct RemovalSummary {
    pub groups: usize,
    pub updated_groups: usize,
    pub rules: usize,
}

fn valid_removal_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains([',', '"', '=', '(', ')', '[', ']', '\\'])
        && !name.chars().any(char::is_control)
}

fn is_removed(names: &BTreeSet<&str>, name: &str) -> bool {
    names
        .iter()
        .any(|n| n.eq_ignore_ascii_case(unquote(name.trim())))
}

fn mentions_removed(names: &BTreeSet<&str>, line: &str) -> bool {
    line.split([',', '=', '"', '(', ')', '[', ']'])
        .any(|v| is_removed(names, v))
}

enum GroupEdit {
    Keep,
    Rewrite(Text),
    Empty,
}

// Preserve all other members/options. An empty consumer is removed in the
// dependency pass instead of inserting an implicit DIRECT fallback.
fn clean_group(value: &str, names: &BTreeSet<&str>) -> Result<GroupEdit, Invalid> {
    let mut fields = derived::fields(value);
    let kind = fields.next().ok_or(Invalid::RemoveReference)?;
    let mut next = vec![kind.to_owned()];
    let mut changed = false;
    let mut sources = false;
    for f in fields {
        if let Some((key, v)) = f.split_once('=') {
            if key.trim().eq_ignore_ascii_case("include-other-group") {
                let list = unquote(v.trim());
                if list.split(',').any(|item| item.trim().is_empty()) {
                    return Err(Invalid::RemoveReference);
                }
                let kept = list
                    .split(',')
                    .map(str::trim)
                    .filter(|n| !is_removed(names, n))
                    .collect::<Vec<_>>();
                if kept.len() != list.split(',').count() {
                    changed = true;
                    if !kept.is_empty() {
                        next.push(format!("include-other-group=\"{}\"", kept.join(",")));
                        sources = true;
                    }
                    continue;
                }
                sources |= !list.is_empty();
            } else if key.trim().eq_ignore_ascii_case("policy-path") {
                sources = true;
            } else if key.trim().eq_ignore_ascii_case("include-all-proxies") {
                sources |= matches!(v.trim(), "1" | "true");
            } else if mentions_removed(names, v) {
                // Unknown options are not rewritten by guessing their meaning.
                return Err(Invalid::RemoveReference);
            }
        } else if is_removed(names, f) {
            changed = true;
            continue;
        } else if !f.is_empty() {
            sources = true;
        }
        next.push(f.to_owned());
    }
    Ok(if !changed {
        GroupEdit::Keep
    } else if sources {
        GroupEdit::Rewrite(Zeroizing::new(next.join(", ")))
    } else {
        GroupEdit::Empty
    })
}

// Return the actual policy field, never a matcher that merely happens to
// contain the group's name. Logical clauses may contain nested commas.
fn rule_policy(line: &str) -> Option<(String, bool)> {
    use crate::promax::{
        rule::{is_option, split_fields},
        validation::take_logical_group,
    };
    let valid_policy = |fields: &[String], idx: usize| {
        let policy = fields.get(idx)?;
        if policy.is_empty()
            || is_option(&policy.to_ascii_uppercase())
            || !fields[idx + 1..]
                .iter()
                .all(|s| is_option(&s.to_ascii_uppercase()))
        {
            return None;
        }
        Some(policy.clone())
    };
    let (kind, rest) = line.split_once(',')?;
    let kind = kind.trim().to_ascii_uppercase();
    let final_rule = kind == "FINAL";
    let fields = if matches!(kind.as_str(), "AND" | "OR" | "NOT") {
        let (_, tail) = take_logical_group(rest)?;
        split_fields(tail.trim_start().strip_prefix(',')?).ok()?
    } else {
        let fields = split_fields(line).ok()?;
        // Ordinary Surge matchers have exactly one payload before policy.
        // Unknown rule forms stay unchanged unless a reference is ambiguous.
        if final_rule {
            return valid_policy(&fields, 1).map(|p| (p, true));
        }
        if !matches!(
            kind.as_str(),
            "DOMAIN"
                | "DOMAIN-SUFFIX"
                | "DOMAIN-KEYWORD"
                | "DOMAIN-WILDCARD"
                | "DOMAIN-REGEX"
                | "IP-CIDR"
                | "IP-CIDR6"
                | "IP-ASN"
                | "GEOIP"
                | "RULE-SET"
                | "DOMAIN-SET"
                | "USER-AGENT"
                | "URL-REGEX"
                | "PROCESS-NAME"
                | "DEST-PORT"
                | "SRC-PORT"
                | "IN-PORT"
                | "SRC-IP"
                | "SUBNET"
                | "CELLULAR-RADIO"
                | "CELLULAR-CARRIER"
                | "DEVICE-NAME"
                | "MAC-ADDRESS"
                | "PROTOCOL"
                | "HOSTNAME-TYPE"
                | "SCRIPT"
        ) {
            return None;
        }
        return valid_policy(&fields, 2).map(|p| (p, false));
    };
    valid_policy(&fields, 0).map(|p| (p, final_rule))
}

// Keep sparse slot IDs and compute the transitive closure of groups made
// empty by this removal. Refuse external includes and a removed FINAL policy:
// selecting a fallback on the user's behalf would change unrelated traffic.
pub(crate) fn remove_imported(
    t: &Template,
    indices: &[usize],
) -> Result<(Template, RemovalSummary), Invalid> {
    if t.client != Client::Surge {
        return Err(Invalid::RemoveReference);
    }
    let raw = t.content.as_str();
    let parsed = Layout::parse(raw)?;
    let mut names = BTreeSet::new();
    for &i in indices {
        let slot = format!("{{{{SUBSCRIPTION_{}}}}}", i + 1);
        let mut matches = parsed.groups.iter().filter(|(_, value)| *value == slot);
        let (name, _) = matches.next().ok_or(Invalid::RemoveReference)?;
        if matches.next().is_some() || !valid_removal_name(name) {
            return Err(Invalid::RemoveReference);
        }
        names.insert(*name);
    }
    let providers = names.clone();
    let mut groups = BTreeMap::new();
    let mut manual_linked = false;
    let mut section = "";
    for row in raw.split_inclusive('\n') {
        let raw_line = row.trim_end_matches(['\r', '\n']);
        let line = inline_comment(raw_line)
            .0
            .trim_start_matches('\u{feff}')
            .trim();
        if line.starts_with('[') {
            section = line;
            continue;
        }
        let directive = raw_line.trim_start_matches('\u{feff}').trim();
        if directive.to_ascii_lowercase().starts_with("#!include")
            && [GROUPS, "[Proxy]", "[Rule]", ""]
                .iter()
                .any(|s| section.eq_ignore_ascii_case(s))
        {
            // This exact first-party include is produced by Hub itself. Its
            // group dependency contract is shared with the generator below.
            // Arbitrary/local/modified include URLs remain unverifiable.
            if (section.eq_ignore_ascii_case(GROUPS) || section.eq_ignore_ascii_case("[Rule]"))
                && directive.strip_prefix("#!include ")
                    == Some(crate::general_update::manual_routing::URL)
            {
                manual_linked = true;
            } else {
                return Err(Invalid::RemoveExternal);
            }
        }
        if !section.eq_ignore_ascii_case(GROUPS)
            || line.is_empty()
            || line.starts_with(['#', ';'])
            || line.starts_with("//")
        {
            continue;
        }
        let (name, value) = line.split_once('=').ok_or(Invalid::RemoveReference)?;
        let name = name.trim();
        if groups
            .insert(name.to_ascii_lowercase(), (name, value))
            .is_some()
        {
            return Err(Invalid::RemoveReference);
        }
        if is_removed(&providers, name) {
            // Do not erase a mixed provider's manually configured choices.
            let mixed = derived::fields(value)
                .skip(1)
                .any(|f| match f.split_once('=') {
                    Some((key, _)) => {
                        key.trim().eq_ignore_ascii_case("include-other-group")
                            || key.trim().eq_ignore_ascii_case("include-all-proxies")
                    }
                    None => !f.is_empty(),
                });
            if mixed {
                return Err(Invalid::RemoveMixed);
            }
        }
    }
    loop {
        let mut empty = Vec::new();
        for &(name, value) in groups.values() {
            if !is_removed(&names, name) && matches!(clean_group(value, &names)?, GroupEdit::Empty)
            {
                if !valid_removal_name(name) {
                    return Err(Invalid::RemoveReference);
                }
                empty.push(name);
            }
        }
        if empty.is_empty() {
            break;
        }
        names.extend(empty);
    }
    if manual_linked
        && names
            .iter()
            .any(|name| crate::general_update::manual_routing::references_group(name))
    {
        return Err(Invalid::RemoveLinked);
    }
    let mut summary = RemovalSummary::default();
    let mut out = Text::default();
    section = "";
    for row in raw.split_inclusive('\n') {
        let end = row.trim_end_matches(['\r', '\n']).len();
        let (body, comment) = inline_comment(&row[..end]);
        let line = body.trim_start_matches('\u{feff}').trim();
        if line.starts_with('[') {
            section = line;
        } else if !line.is_empty() && !line.starts_with(['#', ';']) && !line.starts_with("//") {
            if section.eq_ignore_ascii_case(GROUPS) {
                let (name, value) = line.split_once('=').ok_or(Invalid::RemoveReference)?;
                if is_removed(&names, name) {
                    summary.groups += 1;
                    continue;
                }
                match clean_group(value, &names)? {
                    GroupEdit::Keep => {}
                    GroupEdit::Empty => return Err(Invalid::RemoveReference),
                    GroupEdit::Rewrite(value) => {
                        let (prefix, _) = body.split_once('=').ok_or(Invalid::RemoveReference)?;
                        out.push_str(prefix);
                        out.push_str("= ");
                        out.push_str(&value);
                        out.push_str(comment);
                        out.push_str(&row[end..]);
                        summary.updated_groups += 1;
                        continue;
                    }
                }
            } else if section.eq_ignore_ascii_case("[Rule]") {
                if let Some((policy, final_rule)) = rule_policy(line) {
                    if is_removed(&names, &policy) {
                        if final_rule {
                            return Err(Invalid::RemoveFinal);
                        }
                        summary.rules += 1;
                        continue;
                    }
                } else if mentions_removed(&names, line) {
                    return Err(Invalid::RemoveReference);
                }
            } else if mentions_removed(&names, line) {
                // Unknown references and chained proxies need a separate edit.
                return Err(Invalid::RemoveReference);
            }
        }
        out.push_str(row);
    }
    if summary.groups != names.len() || out.len() > MAX {
        return Err(Invalid::RemoveReference);
    }
    let after = Layout::parse(&out)?;
    if after.groups.len() + providers.len() != parsed.groups.len()
        || after.groups.iter().any(|(n, _)| is_removed(&names, n))
    {
        return Err(Invalid::RemoveReference);
    }
    Ok((
        Template {
            name: t.name.clone(),
            client: t.client,
            content: std::mem::take(&mut *out),
        },
        summary,
    ))
}

// Replace only the value inside an existing assignment (including preserving
// quotes). New keys are inserted in their own section, never inside an include.
struct Changes<'a> {
    raw: &'a str,
    layout: Layout<'a>,
    edits: Vec<(Range<usize>, Text)>,
    append: BTreeMap<&'static str, Text>,
    nl: &'static str,
}
impl<'a> Changes<'a> {
    fn new(raw: &'a str) -> Result<Self, Invalid> {
        Ok(Self {
            raw,
            layout: Layout::parse(raw)?,
            edits: Vec::new(),
            append: BTreeMap::new(),
            nl: if raw.contains("\r\n") { "\r\n" } else { "\n" },
        })
    }
    fn set(
        &mut self,
        section: &'static str,
        key: &str,
        value: Option<&str>,
    ) -> Result<(), Invalid> {
        if value.is_some_and(|v| {
            v.len() > MAX
                || v.contains(['\n', '\r', '\0', '"'])
                || v.trim() != v
                || inline_comment(v).0 != v
        }) {
            return Err(Invalid::Template);
        }
        match (self.layout.row(section, key), value) {
            (Some(row), Some(v)) => {
                let old = unquote(row.value);
                if v != old {
                    self.edits.push((range(self.raw, old), private(v)));
                }
            }
            (Some(row), None) => self
                .edits
                .push((range(self.raw, row.line), Text::default())),
            (None, Some(v)) => {
                let target = self.append.entry(section).or_default();
                target.push_str(key);
                target.push_str(" = ");
                target.push_str(v);
                target.push_str(self.nl);
            }
            _ => {}
        }
        Ok(())
    }
    fn flag(&mut self, sec: &'static str, key: &str, value: Option<bool>) -> Result<(), Invalid> {
        if let Some(on) = value
            && self.layout.flag(sec, key) != value
        {
            self.set(sec, key, Some(if on { "true" } else { "false" }))?;
        }
        Ok(())
    }
    fn finish(mut self) -> Result<Text, Invalid> {
        let mut tail = Text::default();
        for (section, mut extra) in self.append {
            if let Some(header) = self.layout.headers.get(section) {
                let at = range(self.raw, header).end;
                if !header.ends_with('\n') {
                    extra.insert_str(0, self.nl);
                }
                self.edits.push((at..at, extra));
            } else {
                if tail.is_empty() && !self.raw.ends_with('\n') {
                    tail.push_str(self.nl);
                }
                tail.push_str(section);
                tail.push_str(self.nl);
                tail.push_str(&extra);
            }
        }
        self.edits.sort_by_key(|(r, _)| (r.start, r.end));
        let mut out = Text::default();
        let mut offset = 0;
        for (r, value) in self.edits {
            if r.start < offset {
                return Err(Invalid::Template);
            }
            out.push_str(&self.raw[offset..r.start]);
            out.push_str(&value);
            offset = r.end;
            if out.len() > MAX {
                return Err(Invalid::Template);
            }
        }
        out.push_str(&self.raw[offset..]);
        out.push_str(&tail);
        if out.len() > MAX {
            return Err(Invalid::Template);
        }
        Ok(out)
    }
}

fn valid_test(s: &str) -> bool {
    if s.len() > 8192
        || s.chars().any(|c| {
            c.is_whitespace()
                || c.is_control()
                || matches!(c, '#' | '\\' | '"' | '\'' | '{' | '}' | ',')
        })
    {
        return false;
    }
    url::Url::parse(s).is_ok_and(|url| {
        matches!(url.scheme(), "https" | "http")
            && url.host().is_some()
            && url.username().is_empty()
            && url.password().is_none()
    })
}
fn valid_hosts(hosts: &str) -> bool {
    hosts.len() <= 16384
        && hosts.split(',').all(|s| {
            let item = s.trim();
            let name = item.strip_prefix('-').unwrap_or(item);
            let host = name.strip_prefix("*.").unwrap_or(name);
            host.len() <= 253
                && host.contains('.')
                && host.split('.').all(|part| {
                    (1..=63).contains(&part.len())
                        && !part.starts_with('-')
                        && !part.ends_with('-')
                        && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                })
        })
}

pub(crate) fn mt_key() -> Result<Text, VaultError> {
    let mut random = Zeroizing::new([0u8; 16]);
    getrandom::fill(&mut *random).map_err(|_| VaultError::Randomness)?;
    let mut key = Text::default();
    use std::fmt::Write;
    for b in random.iter() {
        write!(key, "{b:02x}").expect("string");
    }
    Ok(key)
}
pub(crate) fn valid_secret(value: &str) -> bool {
    (value.len() == 32 || value.len() == 34 && value.starts_with("dd"))
        && value.bytes().all(|c| c.is_ascii_hexdigit())
}

// Inspect only the public envelope of user-pasted PKCS#12. Never import a
// certificate, open a keychain, test a passphrase or re-encode an existing CA.
fn p12_envelope(bytes: &[u8]) -> bool {
    use der::{
        Decode, Reader, Tag, TagNumber, Tagged,
        asn1::{AnyRef, ObjectIdentifier},
    };
    let Ok(pfx) = AnyRef::from_der(bytes) else {
        return false;
    };
    pfx.sequence(|reader| -> der::Result<bool> {
        let version: u8 = reader.decode()?;
        let info: AnyRef<'_> = reader.decode()?;
        let content = info.sequence(|r| -> der::Result<bool> {
            let kind: ObjectIdentifier = r.decode()?;
            let content: AnyRef<'_> = r.decode()?;
            Ok(kind == ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.1")
                && content.tag()
                    == Tag::ContextSpecific {
                        constructed: true,
                        number: TagNumber(0),
                    }
                && <&der::asn1::OctetStringRef>::from_der(content.value()).is_ok_and(|s| {
                    AnyRef::from_der(s.as_bytes())
                        .is_ok_and(|a| a.tag() == Tag::Sequence && !a.value().is_empty())
                }))
        })?;
        let mac: Option<AnyRef<'_>> = reader.decode()?;
        Ok(version == 3 && content && mac.is_none_or(|v| v.tag() == Tag::Sequence))
    })
    .unwrap_or(false)
}

pub(crate) fn apply(text: &str, fields: &Fields) -> Result<(Text, Summary), Invalid> {
    let mut change = Changes::new(text)?;
    for (i, (section, key)) in TESTS.iter().enumerate() {
        let value = fields.tests[i].as_str();
        if !value.is_empty() && !valid_test(value) {
            return Err(Invalid::Test(i));
        }
        change.set(section, key, (!value.is_empty()).then_some(value))?;
    }
    if fields.hosts != change.layout.get(MITM, "hostname").unwrap_or_default() {
        if !fields.hosts.is_empty() && !valid_hosts(&fields.hosts) {
            return Err(Invalid::Hosts);
        }
        change.set(
            MITM,
            "hostname",
            (!fields.hosts.is_empty()).then_some(&fields.hosts),
        )?;
    }
    change.flag(MITM, "h2", fields.h2)?;
    if !fields.certificate.is_empty() || !fields.passphrase.is_empty() {
        use base64::{Engine, engine::general_purpose::STANDARD};
        if fields.certificate.len() > MAX / 2
            || fields.passphrase.is_empty()
            || fields.passphrase.len() > 1024
            || fields.passphrase.chars().any(char::is_control)
            || !STANDARD
                .decode(&fields.certificate)
                .ok()
                .map(Zeroizing::new)
                .is_some_and(|v| p12_envelope(&v))
        {
            return Err(Invalid::Certificate);
        }
        change
            .set(MITM, "ca-p12", Some(&fields.certificate))
            .map_err(|_| Invalid::Certificate)?;
        change
            .set(MITM, "ca-passphrase", Some(&fields.passphrase))
            .map_err(|_| Invalid::Certificate)?;
    }
    if fields.mt {
        if !fields.port.bytes().all(|b| b.is_ascii_digit())
            || fields.port.parse::<u16>().ok().is_none_or(|p| p == 0)
            || !valid_secret(&fields.secret)
            || change
                .layout
                .get(MT, "interface")
                .is_some_and(|s| s != "127.0.0.1")
        {
            return Err(Invalid::Mt);
        }
        change.set(MT, "interface", Some("127.0.0.1"))?;
        change.set(MT, "port", Some(&fields.port))?;
        change.set(MT, "secret", Some(&fields.secret))?;
        change.flag(MT, "ipv6", fields.ipv6)?;
    } else if let Some(header) = change.layout.headers.get(MT) {
        if change.layout.fields.keys().any(|(s, k)| {
            *s == MT
                && !["interface", "port", "secret", "ipv6"]
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(k))
        }) {
            return Err(Invalid::Mt);
        }
        change.edits.push((range(text, header), Text::default()));
        for key in ["interface", "port", "secret", "ipv6"] {
            change.set(MT, key, None)?;
        }
    }
    let output = change.finish()?;
    let doc = Layout::parse(&output)?;
    let summary = doc.summary();
    let checked = doc.settings();
    if summary.mt != fields.mt
        || checked.tests != fields.tests
        || checked.hosts != fields.hosts
        || (fields.mt
            && (doc.get(MT, "secret") != Some(&fields.secret)
                || doc.get(MT, "port") != Some(&fields.port)))
        || (!fields.certificate.is_empty()
            && (doc.get(MITM, "ca-p12") != Some(&fields.certificate)
                || doc.get(MITM, "ca-passphrase") != Some(&fields.passphrase)))
    {
        return Err(Invalid::Template);
    }
    Ok((output, summary))
}

// A user-opened document can contain a separate, pre-existing controller.
// Keep it byte-for-byte; do not enable it or copy it into a fresh profile.
pub(super) fn local_api(text: &str, key: Option<&str>) -> Result<Text, Invalid> {
    let mut change = Changes::new(text)?;
    let existing = change.layout.key();
    if existing.is_err() && key.is_none() {
        return Ok(private(text));
    } // read-only legacy setting
    let old = existing?;
    if old == key {
        return Ok(private(text));
    }
    if let Some(key) = key {
        if !surge_api::valid(key) {
            return Err(Invalid::Password);
        }
        let mut binding = private(key);
        binding.push_str("@127.0.0.1:6171");
        change.set(GENERAL, API, Some(&binding))?;
        if old.is_none() {
            for (field, value) in surge_api::options(surge_api::DEFAULT_TLS, false) {
                change.flag(GENERAL, field, Some(value))?;
            }
        }
    } else {
        for k in CONTROL {
            change.set(GENERAL, k, None)?;
        }
    }
    let output = change.finish()?;
    if Layout::parse(&output)?.key()? != key {
        return Err(Invalid::Password);
    }
    Ok(output)
}

// Transfer a validated local listener's MCP preference separately. Neither the
// old listener nor an API directive from the shared template is copied.
pub(crate) fn migrate(public: &Template, local: &Local) -> Result<(Template, Origin), Invalid> {
    if public.client != Client::Surge || local.locked || local.urls.len() < 2 {
        return Err(Invalid::Migrate);
    }
    let current = Layout::parse(&public.content)?;
    let old = Layout::parse(&local.slots.content)?;
    let mcp = if old.row(GENERAL, "http-api-mcp").is_some() {
        old.flag(GENERAL, "http-api-mcp").ok_or(Invalid::Migrate)?
    } else {
        false
    };
    if current.groups.len() != 2
        || old
            .groups
            .iter()
            .zip(&current.groups)
            .any(|((a, _), (b, _))| a != b)
        || (old.row(GENERAL, "http-api-tls").is_some()
            && old.flag(GENERAL, "http-api-tls").is_none())
        || old.get(MT, "interface").is_some_and(|v| v != "127.0.0.1")
    {
        return Err(Invalid::Migrate);
    }
    let mut out = Template {
        name: String::new(),
        client: Client::Surge,
        content: public.content.clone(),
    };
    for (name, _) in old.groups.iter().skip(2) {
        // Additional providers in the app are hidden, linked subscription groups.
        out = template::add_subscription_group(&out, old.inherited_slot(name)?, name)
            .map_err(|_| Invalid::Migrate)?;
    }
    let mut change = Changes::new(&out.content)?;
    for ((section, key), row) in &old.fields {
        let allowed = match *section {
            GENERAL => matches!(
                key.to_ascii_lowercase().as_str(),
                "proxy-test-url" | "internet-test-url"
            ),
            TEST => matches!(
                key.to_ascii_lowercase().as_str(),
                "download-url"
                    | "download-url-proxy"
                    | "upload-url"
                    | "upload-url-proxy"
                    | "download-concurrency"
                    | "upload-concurrency"
                    | "download-duration-limit"
                    | "upload-duration-limit"
                    | "upload-size-limit"
            ),
            MITM => matches!(
                key.to_ascii_lowercase().as_str(),
                "h2" | "ca-p12" | "ca-passphrase" | "hostname"
            ),
            MT => matches!(
                key.to_ascii_lowercase().as_str(),
                "interface" | "port" | "secret" | "ipv6"
            ),
            _ => false,
        };
        if allowed {
            change
                .set(section, key, Some(unquote(row.value)))
                .map_err(|_| Invalid::Migrate)?;
        } else if *section != GENERAL {
            return Err(Invalid::Migrate);
        }
    }
    let mut updated = change.finish()?;
    out.content.zeroize();
    out.content = std::mem::take(&mut *updated);
    Ok((out, Origin::Migration { mcp }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::template::delivery::Draft;
    fn template(body: &str) -> Template {
        Template {
            client: Client::Surge,
            name: "Synthetic".to_owned(),
            content: body.into(),
        }
    }
    fn fixture() -> Text {
        // Two different provider families; the third follows only the second.
        let api = surge_api::generate().unwrap();
        let mt = mt_key().unwrap();
        private(
            &format!(
                concat!(
                    "\u{feff}[General]\n",
                    "internet-test-url = http://check.example.invalid/204\n",
                    "proxy-test-url = https://check.example.invalid/proxy # untouched\n",
                    "http-api = {}@127.0.0.1:6171\n",
                    "external-controller-access = fixture@127.0.0.1:6170\n",
                    "http-api-mcp = false\n",
                    "[Proxy Group]\n",
                    "Primary = smart,policy-path=\"https://one.invalid/list?p=1\",hidden=1\n",
                    "Reserve = smart,policy-path=https://two.invalid/list,hidden=1\n",
                    "Custom = smart,policy-path=https://three.invalid/list,hidden=1\n",
                    "Main = select, include-other-group=\"Primary\"\n",
                    "Alt = select, include-other-group=\"Reserve,Custom\"\n",
                    "[Testing]\n",
                    "download-url = \"https://down.invalid/test?bytes=1\"\n",
                    "download-url-proxy = \"https://down.invalid/proxy\"\n",
                    "upload-url = https://up.invalid/demo\n",
                    "upload-url-proxy = https://up.invalid/proxy\n",
                    "upload-size-limit = 25000\n",
                    "[MITM]\n",
                    "ca-p12 = fixture-preserve-only\n",
                    "ca-passphrase = fixture-opaque\n",
                    "h2 = true\n",
                    "[MTProto]\n",
                    "interface = 127.0.0.1\n",
                    "port = 5753\n",
                    "secret = dd{}\n",
                    "ipv6 = true\n",
                    "[Rule]\n",
                    "#!include local-test.dconf\n",
                    "FINAL,DIRECT"
                ),
                api.as_str(),
                mt.as_str()
            )
            .replace('\n', "\r\n"),
        )
    }
    fn draft(local: &Local, fields: Fields) -> Draft {
        Draft {
            template: template(&local.slots.content),
            urls: local.urls.clone(),
            additions: vec![],
            removed_imports: vec![],
            windows_dns: false,
            key_length: local.key.as_deref().map(String::len),
            origin: Origin::Local,
            edits: Some(fields),
        }
    }
    #[test]
    fn imported_profile_round_trip_and_surgical_changes() {
        let body = fixture();
        let opened = Local::new(template(&body)).unwrap();
        let key = opened.key.as_deref().map(String::as_str);
        assert_eq!(opened.summary.tests, 6);
        assert_eq!(opened.urls.len(), 3);
        assert_eq!(opened.summary.includes, 1);
        assert!(opened.summary.mt && opened.summary.certificate && opened.summary.controller);
        let (fields, _) = settings(&body).unwrap();
        let exact = draft(&opened, fields).prepare().unwrap();
        assert!(exact.unchanged(&opened, key) && exact.output(key).unwrap() == body);
        let (mut fields, _) = settings(&body).unwrap();
        fields.tests[2] = "https://download.example.invalid/large".into();
        let mut edited = draft(&opened, fields);
        edited.urls[2] = private("https://alternate.invalid/subscription");
        let prepared = edited.prepare().unwrap();
        assert!(!prepared.unchanged(&opened, key));
        let result = prepared.output(key).unwrap();
        assert!(
            result.as_str()
                == body
                    .replace(
                        "https://three.invalid/list",
                        "https://alternate.invalid/subscription"
                    )
                    .replace(
                        "https://down.invalid/test?bytes=1",
                        "https://download.example.invalid/large"
                    )
        );
        let new = surge_api::generate().unwrap();
        let replaced = prepared.output(Some(&new)).unwrap();
        assert!(replaced.as_str() == result.replacen(key.unwrap(), &new, 1));
        let off = local_api(&body, None).unwrap();
        assert!(!off.contains("http-api") && off.contains("external-controller-access = fixture@"));
    }
    #[test]
    fn ambiguity_and_legacy_credentials_are_not_auto_migrated() {
        let raw = fixture();
        for broken in [
            raw.replace("[General]", "[General]\n[General]"),
            raw.replace("proxy-test-url =", "Proxy-test-URL=x\nproxy-test-url ="),
            raw.replace("[Testing]", "[Testing]\n#!include settings.conf"),
            raw.replace(
                "[General]",
                "#!MANAGED-CONFIG https://example.invalid\n[General]",
            ),
            raw.replace("https://two.invalid/list", "http://two.invalid/list"),
            raw.replace(
                "https://two.invalid/list",
                "https://two.invalid/list,policy-path=https://bad.invalid",
            ),
        ] {
            assert!(Local::new(template(&broken)).is_err());
        }
        let old = raw.replace("@127.0.0.1:6171", "@127.0.0.1:7011");
        let opened = Local::new(template(&old)).unwrap();
        assert!(opened.locked && opened.key.is_none());
        let result = draft(&opened, settings(&old).unwrap().0).prepare().unwrap();
        assert!(result.output(None).unwrap().as_str() == old);
        assert!(local_api(&old, Some("another")).is_err());
    }
    #[test]
    fn optional_sections_remain_local_and_validate_boundaries() {
        let raw = "[General]\r\n[Rule]\r\nFINAL,DIRECT\r\n";
        let (mut f, _) = settings(raw).unwrap();
        assert!(apply(raw, &f).unwrap().0.as_str() == raw);
        f.tests[3] = "https://download.invalid/check\r\nhttp-api = invalid".into();
        assert!(matches!(apply(raw, &f), Err(Invalid::Test(3))));
        f.tests[3] = "https://download.invalid/check".into();
        for invalid in [
            "*",
            "*.com",
            "example.org, *",
            "example.org,\\bad",
            "a.invalid\nx=1",
        ] {
            f.hosts = invalid.into();
            assert!(matches!(apply(raw, &f), Err(Invalid::Hosts)));
        }
        f.hosts = "-safe.example.invalid, *.example.invalid".into();
        f.h2 = Some(true);
        f.mt = true;
        f.secret = mt_key().unwrap().to_string();
        for port in ["0", "-1", "65536", "5753\nsecret=x"] {
            f.port = port.into();
            assert!(matches!(apply(raw, &f), Err(Invalid::Mt)));
        }
        f.port = "5753".into();
        f.ipv6 = Some(true);
        let (valid, details) = apply(raw, &f).unwrap();
        assert!(details.mt && details.mitm && details.tests == 1);
        assert!(valid.contains("interface = 127.0.0.1\r\n") && !valid.contains("0.0.0.0"));
        assert!(valid.matches('\n').count() == valid.matches("\r\n").count());
        f.mt = false;
        let (disabled, _) = apply(&valid, &f).unwrap();
        assert!(!disabled.contains("[MTProto]") && !disabled.contains(&f.secret));
        f.mt = true;
        for bad in ["dd", "001122", "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee", "xyz"] {
            f.secret = bad.into();
            assert!(matches!(apply(raw, &f), Err(Invalid::Mt)));
        }
        f.mt = false;
        f.certificate = "MAAAAAAAAAAAAAAAAAAAAAAAAAA=".into();
        f.passphrase = "synthetic".into();
        assert!(matches!(apply(raw, &f), Err(Invalid::Certificate)));
        assert!(mt_key().unwrap() != mt_key().unwrap());
    }
    fn latest() -> Template {
        template(concat!(
            "[General]\n[Proxy Group]\n",
            "Primary = smart,policy-path={{SUBSCRIPTION_1}}\n",
            "Reserve = smart,policy-path={{SUBSCRIPTION_2}}\n",
            "Main = select, include-other-group=\"Primary\"\n",
            "Alt = select, include-other-group=\"Reserve\"\n",
            "[Rule]\nFINAL,DIRECT\n"
        ))
    }
    #[test]
    fn imported_subscription_removal_preserves_other_bindings_and_original() {
        let input = fixture().replace("#!include local-test.dconf\r\n", "");
        let source = Local::new(template(&input)).unwrap();
        let mut task = draft(&source, settings(&input).unwrap().0);
        task.removed_imports = vec![2];
        // Even a cleared removed input must not invalidate the remaining draft.
        task.urls[2].clear();
        let ready = task.prepare().unwrap();
        assert_eq!(ready.subscriptions, 2);
        let out = ready
            .output(source.key.as_deref().map(String::as_str))
            .unwrap();
        assert!(!out.contains("three.invalid") && !out.contains("Custom ="));
        assert!(out.contains("include-other-group=\"Reserve\""));
        assert!(
            out.contains("https://one.invalid/list?p=1")
                && out.contains("https://two.invalid/list")
        );
        assert!(out.contains("external-controller-access = fixture@127.0.0.1:6170"));
        assert!(out.contains("\r\n") && out.starts_with('\u{feff}'));
        // Undo is a new render from the untouched original slot list.
        let undone = draft(&source, settings(&input).unwrap().0)
            .prepare()
            .unwrap();
        assert!(undone.unchanged(&source, source.key.as_deref().map(String::as_str)));
    }

    #[test]
    fn removed_imports_are_sparse_and_migration_and_additions_keep_routing() {
        let input = fixture().replace("#!include local-test.dconf\r\n", "");
        let source = Local::new(template(&input)).unwrap();
        for migrate_mode in [false, true] {
            let mut task = draft(&source, settings(&input).unwrap().0);
            if migrate_mode {
                (task.template, task.origin) = migrate(&latest(), &source).unwrap();
            }
            task.removed_imports = vec![1];
            task.additions.push(super::super::Group {
                name: "Replacement".into(),
                secondary: true,
                address: "https://replacement.invalid/list".into(),
            });
            let ready = task.prepare().unwrap();
            let out = ready
                .output(source.key.as_deref().map(String::as_str))
                .unwrap();
            assert_eq!(ready.subscriptions, 3);
            assert!(!out.contains("two.invalid") && !out.contains("Reserve ="));
            assert!(out.contains("three.invalid") && out.contains("replacement.invalid"));
            assert!(out.contains("include-other-group=\"Custom,Replacement\""));
        }
    }

    #[test]
    fn imported_removal_cleans_direct_and_transitive_callers_and_reports_counts() {
        let input = fixture()
            .replace("#!include local-test.dconf\r\n", concat!(
                "DOMAIN,example.invalid,Custom\r\n",
                "RULE-SET,https://rules.invalid/list,Dependent,no-resolve,update-interval=86400\r\n",
                "AND,((DOMAIN,logical.invalid),(DOMAIN-SUFFIX,example.invalid)),Leaf\r\n",
                "DOMAIN-KEYWORD,Custom,DIRECT\r\n",
                "DOMAIN,keep.example,Reserve\r\n",
                "URL-REGEX,\"^x,Custom,y$\",DIRECT\r\n",
            ))
            .replace("[Testing]", concat!(
                "Leaf = select, Custom\r\n",
                "Dependent = select, include-other-group=\"Leaf\"\r\n",
                "Keep = select, DIRECT, Leaf, Reserve # keep options\r\n",
                "[Testing]",
            ));
        let local = Local::new(template(&input)).unwrap();
        let mut task = draft(&local, settings(&input).unwrap().0);
        task.removed_imports = vec![2];
        let ready = task.prepare().unwrap();
        let out = ready
            .output(local.key.as_deref().map(String::as_str))
            .unwrap();
        assert_eq!(ready.subscriptions, 2);
        assert_eq!(ready.removal.groups, 3);
        assert_eq!(ready.removal.updated_groups, 2);
        assert_eq!(ready.removal.rules, 3);
        assert!(
            !out.contains("Custom =") && !out.contains("Leaf =") && !out.contains("Dependent =")
        );
        assert!(
            !out.contains("DOMAIN,example.invalid,Custom")
                && !out.contains("https://rules.invalid/list")
                && !out.contains("DOMAIN,logical.invalid")
        );
        assert!(
            out.contains("DOMAIN-KEYWORD,Custom,DIRECT")
                && out.contains("DOMAIN,keep.example,Reserve")
                && out.contains("URL-REGEX,\"^x,Custom,y$\",DIRECT")
        );
        assert!(out.contains("Keep = select, DIRECT, Reserve # keep options"));
        assert!(out.contains("FINAL,DIRECT"));
        assert!(
            draft(&local, settings(&input).unwrap().0)
                .prepare()
                .unwrap()
                .unchanged(&local, local.key.as_deref().map(String::as_str))
        );
    }

    #[test]
    fn imported_removal_accepts_the_exact_hub_link_but_protects_linked_selectors() {
        use crate::general_update::manual_routing::URL;
        let link = format!("#!include {URL}");
        let input = fixture()
            .replace("#!include local-test.dconf", &link)
            .replace("[Testing]", &format!("{link}\r\n[Testing]"))
            .replace(
                "Alt = select, include-other-group=\"Reserve,Custom\"",
                "🇺🇸 United States = select, include-other-group=\"Reserve,Custom\"",
            );
        let local = Local::new(template(&input)).unwrap();
        let mut task = draft(&local, settings(&input).unwrap().0);
        task.removed_imports = vec![2];
        let ready = task.prepare().unwrap();
        let out = ready
            .output(local.key.as_deref().map(String::as_str))
            .unwrap();
        assert_eq!(ready.subscriptions, 2);
        assert_eq!(out.matches(&link).count(), 2);
        assert!(out.contains("🇺🇸 United States = select, include-other-group=\"Reserve\""));
        assert!(!out.contains("three.invalid") && !out.contains("Custom ="));
        let mut task = draft(&local, settings(&input).unwrap().0);
        task.removed_imports = vec![1, 2];
        assert!(matches!(task.prepare(), Err(Invalid::RemoveLinked)));
        let unfamiliar = input.replace(URL, "https://example.invalid/ManualRouting.dconf");
        let local = Local::new(template(&unfamiliar)).unwrap();
        let mut task = draft(&local, settings(&unfamiliar).unwrap().0);
        task.removed_imports = vec![2];
        assert!(matches!(task.prepare(), Err(Invalid::RemoveExternal)));
    }

    #[test]
    fn imported_removal_refuses_unresolved_references_or_removed_final() {
        for input in [
            fixture().to_string(),
            fixture().replace("#!include local-test.dconf", "  #!include local-test.dconf"),
            fixture()
                .replace("#!include local-test.dconf\r\n", "")
                .replace("Custom = smart,", "Custom = smart,DIRECT,"),
            fixture()
                .replace("#!include local-test.dconf\r\n", "")
                .replace("FINAL,DIRECT", "FINAL,Custom"),
            fixture()
                .replace("#!include local-test.dconf\r\n", "")
                .replace("Reserve,Custom", "Custom")
                .replace("FINAL,DIRECT", "FINAL,Alt"),
            fixture().replace(
                "#!include local-test.dconf\r\n",
                "UNKNOWN,some,data,Custom\r\n",
            ),
            fixture().replace(
                "#!include local-test.dconf\r\n",
                "URL-REGEX,^bad,Custom,DIRECT\r\n",
            ),
        ] {
            let local = Local::new(template(&input)).unwrap();
            let mut task = draft(&local, settings(&input).unwrap().0);
            task.removed_imports = vec![2];
            assert!(matches!(
                task.prepare(),
                Err(Invalid::RemoveReference
                    | Invalid::RemoveExternal
                    | Invalid::RemoveLinked
                    | Invalid::RemoveFinal
                    | Invalid::RemoveMixed)
            ));
        }
    }

    #[test]
    fn migration_respects_explicit_local_mcp_and_never_imports_other_controllers() {
        let public = latest();
        for (setting, want) in [
            ("HTTP-API-MCP = true # opt in", true),
            ("http-api-mcp = false", false),
            ("", false),
        ] {
            let input = fixture()
                .replace("http-api-mcp = false", setting)
                .replace("[General]", "[General]\r\nhttp-api-web-dashboard = true");
            let source = Local::new(template(&input)).unwrap();
            let original = source.key.as_deref().map(String::as_str);
            let keep = draft(&source, settings(&input).unwrap().0)
                .prepare()
                .unwrap();
            assert!(keep.output(original).unwrap().as_str() == input);
            for enabled in [true, false] {
                let mut task = draft(&source, settings(&input).unwrap().0);
                (task.template, task.origin) = migrate(&public, &source).unwrap();
                let rotated = surge_api::generate().unwrap();
                task.key_length = enabled.then_some(rotated.len());
                let output = task.prepare().unwrap();
                let result = output.output(enabled.then_some(rotated.as_str())).unwrap();
                assert_eq!(output.bytes, result.len());
                assert!(!result.contains("external-controller-access"));
                assert!(!result.contains(original.unwrap()));
                if enabled {
                    let layout = Layout::parse(&result).unwrap();
                    assert_eq!(layout.flag(GENERAL, "http-api-mcp"), Some(want));
                    assert_eq!(layout.flag(GENERAL, "http-api-web-dashboard"), Some(false));
                    assert_eq!(layout.flag(GENERAL, "http-api-tls"), Some(true));
                    assert!(layout.key().unwrap() == Some(rotated.as_str()));
                } else {
                    assert!(!surge_api::contains_api(&result));
                }
            }
        }
    }

    #[test]
    fn migration_preserves_binding_and_selected_fields_without_unrelated_controls() {
        let input = fixture();
        let source = Local::new(template(&input)).unwrap();
        let public = latest();
        let mut task = draft(&source, settings(&input).unwrap().0);
        (task.template, task.origin) = migrate(&public, &source).unwrap();
        let out = task
            .prepare()
            .unwrap()
            .output(source.key.as_deref().map(String::as_str))
            .unwrap();
        assert!(
            out.contains("include-other-group=\"Reserve,Custom\"")
                && !out.contains("Primary,Custom")
        );
        assert!(!out.contains("external-controller-access") && !out.contains("local-test.dconf"));
        assert!(
            out.contains("http-api-mcp = false") && out.contains("http-api-web-dashboard = false")
        );
        let before = Layout::parse(&input).unwrap();
        let after = Layout::parse(&out).unwrap();
        assert!(before.groups == after.groups);
        for ((s, k), _) in before.fields.iter().filter(|((s, _), _)| *s != GENERAL) {
            assert!(before.get(s, k) == after.get(s, k));
        }
        let tls = input.replace("[General]", "[General]\nhttp-api-tls = true");
        assert!(out.contains("http-api-tls = true"));
        assert!(migrate(&public, &Local::new(template(&tls)).unwrap()).is_ok());
        for invalid in [
            tls.replace("http-api-tls = true", "http-api-tls = unknown"),
            tls.replace("http-api-mcp = false", "http-api-mcp = unknown"),
            tls.replace("@127.0.0.1:6171", "@0.0.0.0:6171"),
            tls.lines()
                .filter(|line| !line.starts_with("http-api = "))
                .collect::<Vec<_>>()
                .join("\n"),
        ] {
            assert!(migrate(&public, &Local::new(template(&invalid)).unwrap()).is_err());
        }
    }

    #[test]
    fn new_local_listener_uses_tls_but_existing_transport_is_preserved() {
        let empty = "[General]\n[Rule]\nFINAL,DIRECT\n";
        let key = surge_api::generate().unwrap();
        let secure = local_api(empty, Some(&key)).unwrap();
        assert!(secure.contains("http-api-tls = true"));
        assert!(secure.contains("http-api-mcp = false"));
        assert!(secure.contains("http-api-web-dashboard = false"));
        for flag in ["true", "false"] {
            let old = secure.replace("http-api-tls = true", &format!("http-api-tls = {flag}"));
            assert!(local_api(&old, Some(&key)).unwrap().as_str() == old);
            let next = surge_api::generate().unwrap();
            assert!(
                local_api(&old, Some(&next)).unwrap().as_str() == old.replace(key.as_str(), &next)
            );
            assert!(!local_api(&old, None).unwrap().contains("http-api"));
        }
    }
}
