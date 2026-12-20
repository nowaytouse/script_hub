//! Keep Surge-only choices out of the canonical modules consumed by other clients.
use super::{is_github_source, module_variant};
use std::borrow::Cow;
use std::path::Path;

const RAW: &str = "'{{{HubSource}}}'!='CDN'";
const CDN: &str = "'{{{HubSource}}}'=='CDN'";
const FULL: &str = "'{{{HubMode}}}'!='Lite'";
const REQUIRE: &str = "#!REQUIREMENT \"";
const ARGS: &str = "#!arguments=HubSource:Raw";
const MODE: &str = ",HubMode:Full";
const DESC: &str =
    "#!arguments-desc=HubSource: Raw（默认）或 CDN。仅切换内部资源，CDN 有延迟和大小限制。";
const LITE: &str =
    r"\nHubMode: Full（默认，含脚本、复写与 MITM）或 Lite（仅域名、IP 和防火墙规则）。";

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

fn guard(out: &mut String, line: &str, channel: &str, full: bool) {
    out.push_str(REQUIRE);
    out.push_str(channel);
    if full {
        if !channel.is_empty() {
            out.push_str(" AND ");
        }
        out.push_str(FULL);
    }
    let mut body = line;
    if let Some((condition, rule)) = conditional(line) {
        out.push_str(" AND (");
        out.push_str(condition);
        out.push(')');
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

// 'base' is already normalized to the publication path. Only executable URLs
// switch channels. Icons, provenance, release assets and match regexes stay put.
pub(super) fn render(path: &Path, base: &str) -> Result<String, String> {
    let promax = is_promax(path);
    let github = is_github_source(path);
    let other = module_variant(base, github);
    let mut body = String::with_capacity(base.len());
    let mut full = false;
    let mut switched = false;
    for (line, alt) in base.split_inclusive('\n').zip(other.split_inclusive('\n')) {
        let text = line.trim();
        let section = text.starts_with('[') && text.ends_with(']');
        if section {
            full = promax
                && matches!(
                    text,
                    "[URL Rewrite]"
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
        } else if line != alt {
            if (text.starts_with("#!REQUIREMENT ") && conditional(line).is_none())
                || line.contains("//!REQUIREMENT")
            {
                return Err("unsupported nested Surge resource condition".into());
            }
            let (raw, cdn) = if github { (line, alt) } else { (alt, line) };
            guard(&mut body, raw, RAW, full);
            if !raw.ends_with('\n') {
                body.push('\n');
            }
            guard(&mut body, cdn, CDN, full);
            switched = true;
        } else if full {
            guard(&mut body, line, "", true);
        } else {
            body.push_str(line);
        }
    }
    if !switched {
        if promax {
            return Err("PROMAX has no switchable rule subscriptions".into());
        }
        return Ok(base.to_owned());
    }
    let mut headers = String::new();
    for (key, value, extra, delimiter) in [
        ("#!arguments=", ARGS, MODE, ","),
        ("#!arguments-desc=", DESC, LITE, r"\n"),
    ] {
        let prefix = format!("{value}{}", if promax { extra } else { "" });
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
    body.insert_str(index, &headers);
    Ok(body)
}

// Decode only the prefixes we own. Other conditions (e.g. DNSMode) survive
// unchanged. Round-tripping the complete publication catches missing branches.
pub(crate) fn project(text: &str, cdn: bool, lite: bool) -> Cow<'_, str> {
    if !text.contains(ARGS) {
        return Cow::Borrowed(text);
    }
    let mut output = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        if let Some(args) = line.strip_prefix(ARGS) {
            if let Some(rest) = args.strip_prefix(MODE).unwrap_or(args).strip_prefix(',') {
                output.push_str("#!arguments=");
                output.push_str(rest);
            }
            continue;
        }
        if let Some(desc) = line.strip_prefix("#!arguments-desc=HubSource:") {
            // Identify owned rows by field, not by the wording of the last release.
            let mut rest = desc.split_once(r"\n").map(|(_, tail)| tail);
            if let Some(mode) = rest.and_then(|s| s.strip_prefix("HubMode:")) {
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
        if let Some(rest) = cond.strip_prefix(FULL) {
            if lite {
                continue;
            }
            cond = rest.strip_prefix(" AND ").unwrap_or(rest);
        }
        if let Some(original) = cond.strip_prefix('(').and_then(|s| s.strip_suffix(')'))
            && (line.contains("{{{HubSource}}}") || line.contains("{{{HubMode}}}"))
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
                !guide.is_empty() && !guide.contains("…") && guide.split(r"\n").count() <= 8,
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
                assert!(names.contains(name), "undeclared {name} in {path:?}");
            }
            for name in ["HubSource", "HubMode", "DNSMode", "DirectDoH", "DoHPath"] {
                assert_eq!(
                    guide.contains(name),
                    names.contains(name),
                    "{path:?}: {name}"
                );
            }
        }
    }

    #[test]
    fn choices_preserve_existing_requirements_and_detect_branch_drift() {
        let path = Path::new("modules/surge/head_expanse/github/sample.sgmodule");
        let original = concat!(
            "#!name=sample\n#!arguments=DNSMode:Block\n#!arguments-desc=Original\n\n[Host]\n",
            "#!REQUIREMENT \"'{{{DNSMode}}}'=='Vendor'\" RULE-SET:https://raw.githubusercontent.com/org/repo/main/domains.list = server:system\n",
        );
        let text = publication_variant(path, original).unwrap();
        assert!(text.contains("#!arguments=HubSource:Raw,DNSMode:Block"));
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
    fn published_lite_keeps_the_firewall_but_no_http_hooks() {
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
            let mut core = false;
            let mut sections = Vec::new();
            for line in lite.lines().map(str::trim) {
                if line.starts_with('[') && line.ends_with(']') {
                    core =
                        matches!(line, "[Rule]" | "[IP Rewrite]") || line.starts_with("[Ruleset ");
                    if core {
                        sections.push(line);
                    }
                } else if !line.is_empty() && !line.starts_with('#') {
                    assert!(core, "Lite still processes HTTP: {line}");
                }
            }
            assert!(sections.contains(&"[Rule]") && sections.contains(&"[IP Rewrite]"));
            assert!(sections.iter().any(|s| s.contains("Firewall ports")));
            assert!(lite.contains("RULE-SET,https://"));
            assert_eq!(
                lite.split_once("[URL Rewrite]").unwrap().0,
                full.split_once("[URL Rewrite]").unwrap().0
            );
            assert_eq!(
                lite.split_once("[Ruleset ").unwrap().1,
                full.split_once("[Ruleset ").unwrap().1
            );
        }
    }
}
