//! Keep Surge-only choices out of the canonical modules consumed by other clients.
use super::{is_github_source, module_variant};
use std::borrow::Cow;
use std::path::Path;

mod lite;

const RAW: &str = "'{{{HubSource}}}'!='CDN'";
const CDN: &str = "'{{{HubSource}}}'=='CDN'";
const FULL: &str = "'{{{HubMode}}}'!='Lite'";
const STUDIO_FULL: &str = "'{{{HubMode}}}'=='Full'";
const STUDIO_RULES: &str = "'{{{HubMode}}}'=='Rules'";
const STUDIO_IP: &str = "'{{{HubMode}}}'=='Full' OR '{{{HubMode}}}'=='Lite'";
const LITE_ONLY: &str = "'{{{HubMode}}}'=='Lite'";
const REQUIRE: &str = "#!REQUIREMENT \"";
const ARGS: &str = "#!arguments=HubSource:Raw";
const MODE: &str = ",HubMode:Full";
const VIDEO: &str = ",BiliMode:Eco";
const ECO: &str = "'{{{BiliMode}}}'!='Classic'";
const CLASSIC: &str = "'{{{BiliMode}}}'=='Classic'";
const VIDEO_HELP: &str =
    r"\nBiliMode: Eco（默认）直通分片；Classic 开启 CDN 重定向和额外去广告脚本。";
const DESC: &str = "#!arguments-desc=HubSource: Raw（默认）或 CDN（有延迟与大小限制）。";
const LITE: &str = r"\nHubMode: Full 含 IP Rewrite；Lite 无。均独立于 Studio，勿叠加。";

pub(super) fn applies(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "sgmodule")
        && path.ancestors().any(|p| p.ends_with("modules/surge"))
}

fn is_promax(path: &Path) -> bool {
    path.file_name() == Path::new(crate::promax::SURGE_PROMAX_PATH).file_name()
}

pub(crate) fn conditional(line: &str) -> Option<(&str, &str)> {
    line.strip_prefix(REQUIRE)?.split_once("\" ")
}

fn guard(out: &mut String, line: &str, channel: &str, mode: &str) {
    out.push_str(REQUIRE);
    out.push_str(channel);
    if !mode.is_empty() {
        if !channel.is_empty() {
            out.push_str(" AND ");
        }
        out.push_str(mode);
    }
    let mut body = line;
    if let Some((condition, rule)) = conditional(line) {
        if condition.starts_with(CLASSIC) || condition == ECO {
            out.push_str(" AND ");
            out.push_str(condition);
        } else {
            out.push_str(" AND (");
            out.push_str(condition);
            out.push(')');
        }
        body = rule;
    }
    out.push_str("\" ");
    // Surge removes a pair of outer quotes after a line requirement. Protect
    // both the quoted pattern and the final quoted Map Local parameter.
    let item = body.trim_end_matches('\n');
    if item.starts_with('"') && item.ends_with('"') {
        out.push('"');
        out.push_str(item);
        out.push('"');
        out.push_str(&body[item.len()..]);
    } else {
        out.push_str(body);
    }
}

// HubRules is a snapshot of the controller's v1 order. Keep Web as the
// fallback for existing installations and malformed or truncated codes.
const WEB: &str = "NOT ('{{{HubRules}}}' MATCHES '^N[01]{11}$')";
const BINDING: &str = "#!hub-payload=";
const SNAPSHOT: &str = "'{{{HubRules}}}' MATCHES '^N";
const LAYERS: [&str; 11] = [
    "apps", "ads", "pcdn", "privacy", "tracking", "security", "intel", "drop", "ports", "anti",
    "ultimate",
];

// Derive the alternative from the *final* predicate. In particular, don't
// recombine owners or move a URL decision across Full's IP rules.
fn studio_rule(out: &mut String, line: &str, channel: &str) -> Result<(), String> {
    use crate::promax::validation::take_logical_group;
    let Some((terms, tail)) = line
        .strip_prefix("AND,(")
        .and_then(|s| s.rsplit_once(",(SCRIPT,PROMAX Studio "))
    else {
        return Err("unexpected Studio gate".into());
    };
    let (owner, action) = tail
        .trim_end()
        .split_once(")),")
        .ok_or("missing Studio action")?;
    let index = LAYERS
        .iter()
        .position(|id| *id == owner)
        .ok_or("unknown Studio gate")?;
    if !matches!(action, "REJECT" | "REJECT-DROP" | "REJECT-NO-DROP")
        || terms.contains("SCRIPT,")
        || terms.contains("pre-matching")
    {
        return Err("unsupported Studio snapshot predicate".into());
    }
    let (term, rest) = take_logical_group(terms).ok_or("invalid Studio scope")?;
    let rule = if rest.starts_with(",(") {
        format!("AND,({terms}),{action}")
    } else if !rest.is_empty() {
        return Err("invalid Studio condition boundary".into());
    } else if term.starts_with("OR,") {
        format!("{term},{action}")
    } else {
        // A single matcher cannot be wrapped in a one-operand AND. Its
        // policy precedes options such as extended-matching and no-resolve.
        let (kind, fields) = term.split_once(',').ok_or("missing Studio value")?;
        if !matches!(
            kind,
            "DOMAIN"
                | "DOMAIN-SUFFIX"
                | "DOMAIN-WILDCARD"
                | "RULE-SET"
                | "IN-PORT"
                | "DEST-PORT"
                | "URL-REGEX"
        ) || fields.contains(['(', ')', '"'])
        {
            return Err("unsupported Studio leaf".into());
        }
        let value = fields.split(',').next().unwrap();
        // A SCRIPT gate is connection-only. Restore the early phase on
        // native leaves with the same standalone policy, never on other
        // port actions, URL conditions or mixed rule sets.
        let phase = match (owner, kind, action) {
            ("ports", "DEST-PORT", "REJECT") | ("pcdn", "DOMAIN-WILDCARD", "REJECT-NO-DROP") => {
                ",pre-matching"
            }
            _ => "",
        };
        format!("{kind},{value},{action}{}{phase}", &fields[value.len()..])
    };
    let after = LAYERS.len() - index - 1;
    let selected = format!("{SNAPSHOT}[01]{{{index}}}1[01]{{{after}}}$'");
    guard(out, line.trim_end(), channel, WEB);
    out.push('\n');
    guard(out, &rule, channel, &selected);
    if line.ends_with('\n') {
        out.push('\n');
    }
    Ok(())
}

// The two merges differ only by removed rows and the resulting host unions.
pub(crate) fn video_modes(classic: &str, eco: &str) -> Result<String, String> {
    fn key<'a>(section: &'a str, line: &'a str) -> Option<(&'a str, &'a str, &'a str)> {
        let row = line.trim();
        if section.is_empty()
            || row.is_empty()
            || (row.starts_with(['#', ';']) || row.starts_with("//")) && conditional(row).is_none()
        {
            return None;
        }
        let (name, body) = row.split_once('=').unwrap_or((row, ""));
        Some((section, name.trim_end(), body.trim_start()))
    }
    let mut rows = std::collections::HashSet::new();
    let mut section = "";
    for line in eco.lines() {
        if line.starts_with('[') {
            section = line;
        } else if let Some(k) = key(section, line) {
            rows.insert(k);
        }
    }
    let mut out = String::with_capacity(classic.len());
    section = "";
    for line in classic.split_inclusive('\n') {
        if line.starts_with('[') {
            section = line.trim_end();
        } else if let Some(k) = key(section, line)
            && !rows.remove(&k)
        {
            if matches!(k.1, "hostname" | "force-http-engine-hosts")
                && let Some(&other) = rows.iter().find(|r| r.0 == section && r.1 == k.1)
            {
                guard(&mut out, &format!("{} = {}\n", other.1, other.2), "", ECO);
                rows.remove(&other);
            }
            guard(&mut out, line, "", CLASSIC);
            continue;
        }
        out.push_str(line);
    }
    if !rows.is_empty() || !out.contains(CLASSIC) {
        return Err("unexpected Eco/Classic video merge difference".into());
    }
    Ok(out)
}

// 'base' is already normalized to the publication path. Only executable URLs
// switch channels. Icons, provenance, release assets and match regexes stay put.
pub(super) fn render(path: &Path, base: &str) -> Result<String, String> {
    let promax = is_promax(path);
    let studio = path.ends_with("PROMAX-Studio.sgmodule");
    let video = path.file_name() == Path::new(crate::functional_update::VIDEO_OUTPUT).file_name()
        && base.contains(CLASSIC);
    let github = is_github_source(path);
    let other = module_variant(base, github);
    let mut body = String::with_capacity(base.len());
    let light = if promax || studio {
        lite::rows(base)
    } else {
        Vec::new()
    };
    let mut full = false;
    let mut switched = false;
    for (line, alt) in base.split_inclusive('\n').zip(other.split_inclusive('\n')) {
        let text = line.trim();
        let section = text.starts_with('[') && text.ends_with(']');
        if section {
            full = (promax || studio)
                && matches!(
                    text,
                    "[IP Rewrite]"
                        | "[URL Rewrite]"
                        | "[Map Local]"
                        | "[Script]"
                        | "[Header Rewrite]"
                        | "[Body Rewrite]"
                        | "[MITM]"
                );
        }
        if text.is_empty()
            || section
            || text.starts_with(';')
            || text.starts_with("//")
            || text.starts_with('#') && !text.starts_with("#!REQUIREMENT ")
        {
            body.push_str(line);
            if section && full {
                if studio && text == "[MITM]" {
                    guard(
                        &mut body,
                        "hostname = %APPEND% promax.studio.invalid\n",
                        "",
                        STUDIO_RULES,
                    );
                }
                for (_, row) in light.iter().filter(|(heading, _)| *heading == text) {
                    let cdn = module_variant(row, true);
                    if cdn == *row {
                        guard(&mut body, row, "", LITE_ONLY);
                    } else {
                        guard(&mut body, row, RAW, LITE_ONLY);
                        guard(&mut body, &cdn, CDN, LITE_ONLY);
                    }
                }
            }
            continue;
        }
        if studio && text.contains("(SCRIPT,PROMAX Studio ") {
            if line == alt {
                studio_rule(&mut body, line, "")?;
            } else {
                let (raw, cdn) = if github { (line, alt) } else { (alt, line) };
                studio_rule(&mut body, raw, RAW)?;
                studio_rule(&mut body, cdn, CDN)?;
                switched = true;
            }
            continue;
        }
        let mode = if studio && text.starts_with("PROMAX Studio ") && text.contains(" = type=rule,")
        {
            WEB
        } else if studio && crate::promax::rule::RuleKind::ip_matcher(text).is_some() {
            STUDIO_IP
        } else if studio && full && !text.starts_with("PROMAX Studio ") {
            STUDIO_FULL
        } else if promax && full {
            FULL
        } else {
            ""
        };
        if line != alt {
            if (text.starts_with("#!REQUIREMENT ") && conditional(line).is_none())
                || line.contains("//!REQUIREMENT")
            {
                return Err("unsupported nested Surge resource condition".into());
            }
            let (raw, cdn) = if github { (line, alt) } else { (alt, line) };
            guard(&mut body, raw, RAW, mode);
            if !raw.ends_with('\n') {
                body.push('\n');
            }
            guard(&mut body, cdn, CDN, mode);
            switched = true;
        } else if !mode.is_empty() {
            guard(&mut body, line, "", mode);
        } else {
            body.push_str(line);
        }
    }
    if !switched {
        if video {
            return Err("video module has no switchable resources".into());
        }
        if promax {
            return Err("PROMAX has no switchable rule subscriptions".into());
        }
        return Ok(base.to_owned());
    }
    let mut headers = String::new();
    for (key, value, extra, video_extra, delimiter) in [
        ("#!arguments=", ARGS, MODE, VIDEO, ","),
        ("#!arguments-desc=", DESC, LITE, VIDEO_HELP, r"\n"),
    ] {
        let prefix = format!(
            "{value}{}",
            if promax {
                extra
            } else if video {
                video_extra
            } else {
                ""
            }
        );
        if body.lines().any(|line| line.starts_with(key)) {
            body = body.replacen(key, &format!("{prefix}{delimiter}"), 1);
        } else {
            headers.push_str(&prefix);
            headers.push('\n');
        }
    }
    let index = body
        .split_inclusive('\n')
        .take_while(|s| s.starts_with("#!"))
        .map(str::len)
        .sum();
    if studio && let Some((_, payload)) = body.split_once("\n[General]\n") {
        use sha2::{Digest, Sha256};
        // Both publication URLs share the same payload. Only volatile
        // headers change when the publisher assigns a version and date.
        let digest = Sha256::digest(payload.trim_end().replace("\r\n", "\n").as_bytes());
        use std::fmt::Write;
        headers.push_str(BINDING);
        for byte in digest {
            write!(headers, "{byte:02x}").unwrap();
        }
        headers.push('\n');
    }
    body.insert_str(index, &headers);
    Ok(body)
}

// Decode only the prefixes we own. Other conditions (e.g. DNSMode) survive
// unchanged. Round-tripping the complete publication catches missing branches.
pub(crate) fn project(text: &str, cdn: bool, economy: bool) -> Cow<'_, str> {
    decode(text, cdn, Some(economy))
}

pub(super) fn canonical(text: &str, cdn: bool) -> Cow<'_, str> {
    decode(text, cdn, None)
}

fn decode(text: &str, cdn: bool, projection: Option<bool>) -> Cow<'_, str> {
    let economy = projection == Some(true);
    if !text.contains(ARGS) {
        return Cow::Borrowed(text);
    }
    let mut output = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        if line.starts_with(BINDING) && text.starts_with("#!name=PROMAX-Studio\n") {
            continue;
        }
        if let Some(args) = line.strip_prefix(ARGS) {
            let video = args.strip_prefix(VIDEO);
            if let Some(rest) = video
                .or_else(|| args.strip_prefix(MODE))
                .unwrap_or(args)
                .strip_prefix(',')
            {
                output.push_str("#!arguments=");
                output.push_str(rest);
            }
            continue;
        }
        if let Some(desc) = line.strip_prefix("#!arguments-desc=HubSource:") {
            // Identify owned rows by field, not by the wording of the last release.
            let mut rest = desc.split_once(r"\n").map(|(_, tail)| tail);
            if let Some(mode) =
                rest.filter(|s| s.starts_with("HubMode:") || s.starts_with("BiliMode:"))
            {
                rest = mode.split_once(r"\n").map(|(_, tail)| tail);
            }
            if let Some(rest) = rest {
                output.push_str("#!arguments-desc=");
                output.push_str(rest);
            }
            continue;
        }
        let Some((mut cond, rule)) = conditional(line) else {
            output.push_str(line);
            continue;
        };
        if cond.starts_with(if cdn { RAW } else { CDN }) {
            continue;
        }
        if let Some(rest) = cond.strip_prefix(if cdn { CDN } else { RAW }) {
            cond = rest.strip_prefix(" AND ").unwrap_or(rest);
        }
        if cond.starts_with(SNAPSHOT) {
            continue;
        }
        if cond == WEB {
            cond = "";
        }
        if projection.is_none() && (cond.starts_with(CLASSIC) || cond == ECO) {
            output.push_str(REQUIRE);
            output.push_str(cond);
            output.push_str("\" ");
            output.push_str(rule);
            continue;
        }
        if matches!(cond, LITE_ONLY | ECO) {
            if economy {
                output.push_str(rule);
            }
            continue;
        }
        if cond == STUDIO_RULES {
            continue;
        }
        if cond == STUDIO_IP {
            cond = "";
        }
        if let Some(rest) = cond
            .strip_prefix(FULL)
            .or_else(|| cond.strip_prefix(STUDIO_FULL))
            .or_else(|| cond.strip_prefix(CLASSIC))
        {
            if economy {
                continue;
            }
            cond = rest.strip_prefix(" AND ").unwrap_or(rest);
        }
        if let Some(original) = cond.strip_prefix('(').and_then(|s| s.strip_suffix(')'))
            && (line.contains("{{{HubSource}}}")
                || line.contains("{{{HubMode}}}")
                || line.contains("{{{BiliMode}}}"))
        {
            output.push_str(REQUIRE);
            output.push_str(original);
            output.push_str("\" ");
        } else if !cond.is_empty() {
            output.push_str(line);
            continue;
        }
        let item = rule.trim_end_matches('\n');
        if item.starts_with("\"\"") && item.ends_with("\"\"") {
            output.push_str(&item[1..item.len() - 1]);
            output.push_str(&rule[item.len()..]);
        } else {
            output.push_str(rule);
        }
    }
    if economy
        && text.contains(VIDEO)
        && let Some(table) = output.lines().find_map(|s| s.strip_prefix("#!arguments="))
    {
        let args = crate::smart_cleanup::split_script_parameters(table)
            .into_iter()
            .filter(|arg| {
                arg.split_once(':')
                    .is_some_and(|(key, _)| output.contains(&format!("{{{{{{{}}}}}}}", key.trim())))
            })
            .collect::<Vec<_>>()
            .join(",");
        output = output.replacen(
            &format!("#!arguments={table}"),
            &format!("#!arguments={args}"),
            1,
        );
    }
    Cow::Owned(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::url_rewriter::{publication_variant, validate_channel};

    #[test]
    fn published_parameter_tables_have_one_short_guide_and_live_bindings() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../modules/surge");
        for entry in walkdir::WalkDir::new(root) {
            let file = entry.unwrap();
            let path = file.path();
            if !applies(path) {
                continue;
            }
            let body = std::fs::read_to_string(path).unwrap();
            let mut tables = body.lines().filter_map(|l| l.strip_prefix("#!arguments="));
            let Some(table) = tables.next() else { continue };
            let mut guides = body
                .lines()
                .filter_map(|l| l.strip_prefix("#!arguments-desc="));
            let guide = guides.next().expect("missing parameter guide");
            assert!(
                tables.next().is_none() && guides.next().is_none(),
                "{path:?}"
            );
            assert!(
                !guide.is_empty()
                    && !guide.contains("…")
                    && guide.split(r"\n").count() <= 8
                    && guide.split(r"\n").all(|line| line.chars().count() <= 52),
                "{path:?}"
            );
            let mut names = std::collections::HashSet::new();
            for item in crate::smart_cleanup::split_script_parameters(table) {
                let name = item.split_once(':').unwrap().0.trim();
                assert!(names.insert(name), "duplicate {name} in {path:?}");
                assert!(
                    body.contains(&format!("{{{{{{{name}}}}}}}")),
                    "unused {name} in {path:?}"
                );
            }
            for token in body.split("{{{").skip(1) {
                let name = token.split_once("}}}").unwrap().0;
                // Surge resolves the current gateway when applying a 302/307 rewrite.
                if name == "GATEWAY_ADDRESS" {
                    continue;
                }
                assert!(names.contains(name), "undeclared {name} in {path:?}");
            }
            for name in [
                "HubSource",
                "HubMode",
                "HubRules",
                "BiliMode",
                "DNSMode",
                "DirectDoH",
                "iOSExtras",
            ] {
                assert_eq!(
                    guide.contains(name),
                    names.contains(name),
                    "{path:?}: {name}"
                );
            }
        }
    }

    #[test]
    fn snapshots_are_reversible_and_keep_the_policy_before_options() {
        let path = Path::new("modules/surge/studio/github/PROMAX-Studio.sgmodule");
        let source = concat!(
            "#!name=PROMAX-Studio\n#!arguments=HubMode:Rules,HubRules:Web\n",
            "#!arguments-desc=Controller\n\n[Rule]\n",
            "AND,((DOMAIN,ad.example,extended-matching),(SCRIPT,PROMAX Studio ads)),REJECT-DROP\n",
            "AND,((DOMAIN,ad.example),(NOT,((DOMAIN,keep.example))),(SCRIPT,PROMAX Studio apps)),REJECT-NO-DROP\n",
            "[Script]\nPROMAX Studio ads = type=rule,script-path=https://raw.githubusercontent.com/org/repo/main/gate.js,argument=ads,engine=jsc\n",
        );
        let text = publication_variant(path, source).unwrap();
        let projected = "DOMAIN,ad.example,REJECT-DROP,extended-matching";
        assert!(text.contains(projected));
        assert!(
            text.contains("AND,((DOMAIN,ad.example),(NOT,((DOMAIN,keep.example)))),REJECT-NO-DROP")
        );
        assert_eq!(canonical(&text, false), source);
        assert_eq!(publication_variant(path, &text).unwrap(), text);
        assert!(
            validate_channel(path, &text.replace(projected, "DOMAIN,ad.example,DIRECT")).is_err()
        );
        for bad in ["unknown", "ads),(SCRIPT,other"] {
            assert!(
                publication_variant(path, &source.replace("ads)),", &format!("{bad})),"))).is_err()
            );
        }
    }

    #[test]
    fn choices_preserve_existing_requirements_and_detect_branch_drift() {
        let path = Path::new("modules/surge/head_expanse/github/sample.sgmodule");
        let original = concat!(
            "#!name=sample\n#!arguments=DNSMode:Unified\n#!arguments-desc=Original\n\n[Host]\n",
            "#!REQUIREMENT \"'{{{DNSMode}}}'=='Vendor'\" RULE-SET:https://raw.githubusercontent.com/org/repo/main/domains.list = server:system\n",
        );
        let text = publication_variant(path, original).unwrap();
        assert!(text.contains("#!arguments=HubSource:Raw,DNSMode:Unified"));
        let previous = text.replace(DESC, "#!arguments-desc=HubSource: previous wording");
        assert_eq!(publication_variant(path, &previous).unwrap(), text);
        assert_eq!(project(&text, false, false), original);
        assert_eq!(project(&text, true, false), module_variant(original, true));
        assert_eq!(publication_variant(path, &text).unwrap(), text);
        assert!(validate_channel(path, &text.replace("repo@main", "repo@dev")).is_err());
    }

    #[test]
    fn quoted_map_local_has_one_leading_guard_and_survives_projection() {
        let path = Path::new(crate::promax::SURGE_PROMAX_PATH);
        let base = "#!name=PROMAX\n[Map Local]\n\"^https://example[.]org/ad\" data=\"https://cdn.jsdelivr.net/gh/org/repo@main/body.txt\"\n";
        let text = publication_variant(path, base).unwrap();
        let rows: Vec<_> = text
            .lines()
            .skip_while(|l| *l != "[Map Local]")
            .skip(1)
            .collect();
        assert_eq!(rows.len(), 2);
        for row in rows {
            let (expr, item) = conditional(row).unwrap();
            assert!(expr.contains(FULL));
            assert!(item.starts_with("\"\"^https:") && item.ends_with("txt\"\""));
        }
        assert_eq!(project(&text, true, false), base);
        assert_eq!(project(&text, false, false), module_variant(base, false));
        for cdn in [false, true] {
            assert!(!project(&text, cdn, true).contains("data="));
        }
    }

    #[test]
    fn published_lite_keeps_the_firewall_and_only_reviewed_http_hooks() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(crate::promax::SURGE_PROMAX_PATH);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("#!arguments=HubSource:Raw,HubMode:Full"));
        assert!(!text.contains(" //!REQUIREMENT "));
        for cdn in [false, true] {
            let full = project(&text, cdn, false);
            let lite = project(&text, cdn, true);
            assert!(!lite.contains("{{{Hub"));
            assert!(!full.contains("{{{Hub"));
            assert!(full.contains("script-path=") && full.contains("hostname = %APPEND%"));
            let mut hooks = std::collections::HashSet::new();
            for hook in full.lines().filter_map(|l| l.split_once("= type=")) {
                assert!(hooks.insert(hook.1), "duplicate script: {}", hook.0);
            }
            assert!(!full.contains("scripts/lite/"));
            let mut lite_hooks = std::collections::HashSet::new();
            for hook in lite.lines().filter(|l| l.contains("script-path=")) {
                assert!(hook.starts_with("Lite ") && hook.contains("max-size=131072,"));
                assert_eq!(hook.contains("cdn.jsdelivr.net/"), cdn);
                let pattern = hook
                    .split_once("pattern=")
                    .unwrap()
                    .1
                    .split_once(',')
                    .unwrap()
                    .0;
                assert!(
                    lite_hooks.insert(pattern),
                    "duplicate Lite endpoint: {pattern}"
                );
            }
            let selected = lite::rows(&full);
            let hooks: Vec<_> = selected
                .iter()
                .filter(|(section, _)| *section == "[Script]")
                .collect();
            assert_eq!(lite_hooks.len(), hooks.len());
            assert!(
                hooks.len() >= 10,
                "unexpected loss of reviewed Lite endpoints"
            );
            for (_, hook) in hooks {
                assert!(lite.contains(&module_variant(hook, cdn)));
            }
            assert!(lite.contains(" _ reject\n") && lite.contains(" data-type=text "));
            assert!(lite.contains(r"http-response-jq ^https://app\.bilibili\.com/x/v2/splash/"));
            let hosts = lite
                .lines()
                .find_map(|l| l.strip_prefix("hostname = %APPEND% "))
                .unwrap();
            assert!(!hosts.contains(['*', '?']) && !hosts.contains("apple.com"));
            let allowed = selected
                .iter()
                .find(|(section, _)| *section == "[MITM]")
                .unwrap();
            assert_eq!(allowed.1, format!("hostname = %APPEND% {hosts}\n"));
            let rewrites = |s: &str| {
                s.split_once("[IP Rewrite]").map_or(0, |(_, rest)| {
                    rest.lines()
                        .take_while(|l| !l.starts_with('['))
                        .filter(|l| l.contains(" = "))
                        .count()
                })
            };
            assert!(rewrites(&full) > 0);
            assert_eq!(rewrites(&lite), 0);
            assert!(lite.contains("[Rule]") && lite.contains("Firewall ports"));
            assert!(lite.contains("RULE-SET,https://"));
            assert_eq!(
                lite.split_once("[Rule]")
                    .unwrap()
                    .1
                    .split_once("[URL Rewrite]")
                    .unwrap()
                    .0,
                full.split_once("[Rule]")
                    .unwrap()
                    .1
                    .split_once("[URL Rewrite]")
                    .unwrap()
                    .0
            );
            assert_eq!(
                lite.split_once("[Ruleset ").unwrap().1,
                full.split_once("[Ruleset ").unwrap().1
            );
        }
    }
}
