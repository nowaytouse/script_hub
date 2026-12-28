//! Replace audited response hooks, never rule feeds or arbitrary downloaded code.
//! The online merge and offline export use the same normalized Full script rows.
use super::artifact::{ArtifactKind, GeneratedArtifact};
use super::script_resources::{script_resource_url, simple_response_pattern};
use crate::{filesystem::read_public_bounded, url_rewriter};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::sync::LazyLock;

const SPEC: &str = include_str!("../../../../modules/source/placements.json");
const ADAPTER: &str = include_str!("../../../../tools/studio-review/adapter.js");
const ASSET: &str = "modules/source/scripts/hub-placements.js";
const RAW: &str = "https://raw.githubusercontent.com/nowaytouse/script_hub/master/";
const PREFIX: &str = "Hub placement ";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalog {
    schema: u8,
    origins: BTreeMap<String, Origin>,
    placements: Vec<Placement>,
    retire: Vec<Retired>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Origin {
    url: String,
    revision: String,
    license: String,
    evidence: Option<String>,
    credit: Option<String>,
}

impl Origin {
    // A retired hook is only an identifier. It does not grant rights to a
    // script, a mirror, or the repository hosting it.
    fn approved(&self, postal: bool) -> bool {
        let Some((repo, path)) = self
            .url
            .strip_prefix("https://raw.githubusercontent.com/")
            .and_then(|s| s.split_once("/main/").or_else(|| s.split_once("/master/")))
        else {
            return false;
        };
        let Some(evidence) = &self.evidence else {
            return false;
        };
        let Some((rev, file)) = evidence
            .strip_prefix(&format!("https://github.com/{repo}/blob/"))
            .and_then(|tail| tail.split_once('/'))
        else {
            return false;
        };
        let pinned = |s: &str| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit());
        // This applet script also handles unrelated services. Only the reviewed
        // EMS revision is evidence for this integration, never the whole repo.
        let ems = repo == "zirawell/R-Store"
            && path == "Res/Scripts/AntiAd/wechatApplet.js"
            && rev == "6e73cf7267a0823f5378080ba99626bcdb910312"
            && self.revision == "cc6efbe086d5a9fd1c78ca971912dadc62371dde"
            && self.credit.as_deref() == Some("zirawell / R-Store");
        (if postal {
            ems
        } else {
            matches!(repo, "nowaytouse/script_hub" | "fmz200/wool_scripts")
        }) && self.license == "GPL-3.0"
            && self.credit.as_ref().is_some_and(|s| !s.trim().is_empty())
            && pinned(&self.revision)
            && pinned(rev)
            && file == path
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Retired {
    reason: String,
    matches: Vec<[String; 2]>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Query {
    #[default]
    Optional,
    Required,
    Forbidden,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Placement {
    id: String,
    app: String,
    label: String,
    risk: String,
    evidence: String,
    fixture: [serde_json::Value; 2],
    source: [String; 2],
    // Full can merge a second local mirror that Lite still projects independently.
    lite_source: Option<[String; 2]>,
    host: String,
    path: String,
    http: bool,
    mtop: bool,
    #[serde(default)]
    query: Query,
    action: String,
    field: String,
    except_paths: Vec<String>,
}

#[derive(Serialize)]
struct Plan<'a> {
    pattern: String,
    action: &'a str,
    field: &'a str,
}

struct Program {
    // Resource identity alone is insufficient. One file can serve unrelated APIs.
    // A single legacy matcher may span several independently switched paths.
    // An empty list denotes an explicitly retired hook.
    rules: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    rows: BTreeMap<String, String>,
    previous: BTreeMap<String, String>,
    script: String,
}

fn literal_path(path: &str) -> bool {
    path.len() <= 200
        && path
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-/".contains(&c))
        && path
            .strip_prefix('/')
            .is_some_and(|rest| rest.split('/').all(|s| !matches!(s, "" | "." | "..")))
}

fn compile(spec: &str) -> Result<Program, String> {
    let catalog: Catalog = serde_json::from_str(spec).map_err(|e| e.to_string())?;
    if catalog.schema != 1 || catalog.placements.is_empty() {
        return Err("unsupported or empty placement schema".into());
    }
    let mut rules = BTreeMap::<String, BTreeMap<String, Vec<String>>>::new();
    let mut bind = |[key, matcher]: &[String; 2], id: Option<&String>| -> Result<(), String> {
        let origin = catalog.origins.get(key).ok_or("unknown placement source")?;
        let matchers = rules.entry(origin.url.clone()).or_default();
        if let Some(id) = id {
            // Endpoints and ids are checked for overlap before binding. Retirements
            // are processed last and can never override an active projection.
            matchers
                .entry(matcher.clone())
                .or_default()
                .push(id.clone());
        } else if matchers.insert(matcher.clone(), Vec::new()).is_some() {
            return Err("duplicate or conflicting placement retirement".into());
        }
        Ok(())
    };
    let mut plans = BTreeMap::new();
    let mut previous = BTreeMap::new();
    let mut endpoints: Vec<(&Placement, regex::Regex)> = Vec::new();
    for item in &catalog.placements {
        let Placement {
            id,
            host,
            path,
            action,
            field,
            ..
        } = item;
        if !catalog
            .origins
            .get(&item.evidence)
            .is_some_and(|origin| origin.approved(action == "postal"))
        {
            return Err(format!("missing reviewed rights and attribution for {id}"));
        }
        if (action == "postal" && item.source[0] != item.evidence)
            || [&item.app, &item.label, &item.risk]
                .iter()
                .any(|s| s.trim().is_empty())
            || !item.fixture.iter().all(serde_json::Value::is_object)
            || item.fixture[0] == item.fixture[1]
            || !id.starts_with(|c: char| c.is_ascii_lowercase())
            || id.len() > 40
            || !id
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
            || plans.contains_key(id)
            || !crate::dns_name::is_dotted_ascii_host(host)
            || super::safety::sensitive_mitm_target(host)
            || !literal_path(path)
            || host != &host.to_ascii_lowercase()
            || !(1..=32).contains(&item.except_paths.len())
            || !item.except_paths.iter().all(|p| literal_path(p))
            || item.except_paths.iter().collect::<HashSet<_>>().len() != item.except_paths.len()
            || !matches!(
                (action.as_str(), field.as_str()),
                ("cards", "data.result.dataList")
                    | ("remove", "data.banner" | "data.data.banner")
                    | ("empty", "data.feed_banner_cards" | "data.adList")
                    | ("blank", "data.relayDisplayUrl")
                    | ("timed", "data.welcomePage")
                    | ("ranking" | "deals" | "search", "data.rows")
                    | ("postal", "info.moduleJson")
                    | ("marketing", "data")
                    | ("banners" | "launch", "result")
            )
        {
            return Err(format!("unsafe or conflicting placement {id}"));
        }
        let scheme = if item.http { "https?" } else { "https" };
        let version = if item.mtop {
            r"(?:/(?:[0-9]+(?:\.[0-9]+)?/?)?)?"
        } else {
            ""
        };
        let authority = host.replace('.', r"\.");
        let route = path.replace('.', r"\.");
        let boundary = match item.query {
            Query::Optional => r"(?:\?|$)",
            Query::Required => r"\?",
            Query::Forbidden => "$",
        };
        let pattern = format!(r"^{scheme}://{authority}{route}{version}{boundary}");
        let check = regex::Regex::new(&pattern).map_err(|e| e.to_string())?;
        // Exception paths are protected both with and without a query.
        let covers = |rule: &regex::Regex, p: &str| {
            ["", "?"]
                .iter()
                .any(|q| rule.is_match(&format!("https://{host}{p}{q}")))
        };
        let hits_exception =
            |rule: &regex::Regex, x: &Placement| x.except_paths.iter().any(|p| covers(rule, p));
        let old = regex::Regex::new(&item.source[1]).map_err(|e| e.to_string())?;
        let versions: &[&str] = if item.mtop {
            &["", "/", "/1", "/1.0/"]
        } else {
            &[""]
        };
        let widened = ["http", "https"].iter().any(|protocol| {
            versions.iter().any(|v| {
                ["", "?", "?test=1"].iter().any(|q| {
                    let url = format!("{protocol}://{host}{path}{v}{q}");
                    check.is_match(&url) && !old.is_match(&url)
                })
            })
        });
        if widened
            || hits_exception(&check, item)
            || endpoints.iter().any(|(other, rule)| {
                other.host == *host
                    && (covers(rule, path)
                        || covers(&check, &other.path)
                        || hits_exception(rule, item)
                        || hits_exception(&check, other))
            })
        {
            return Err(format!("widened, protected or overlapping placement {id}"));
        }
        endpoints.push((item, check));
        bind(&item.source, Some(id))?;
        let [key, matcher] = item.lite_source.as_ref().unwrap_or(&item.source);
        let origin = catalog.origins.get(key).ok_or("unknown previous binding")?;
        if let Some(mirror) = &item.lite_source {
            // Retire only the redundant Full hook for this same endpoint. The
            // normal Lite eligibility table still checks both file and matcher.
            if !origin
                .url
                .starts_with(&format!("{RAW}modules/source/scripts/"))
                || origin.license != "identifier-only"
                || matcher != &format!("^https://{authority}{route}")
                || item.mtop
                || !matches!(item.query, Query::Optional)
            {
                return Err(format!("unrelated Lite source for {id}"));
            }
            bind(mirror, None)?;
        }
        let url = &origin.url;
        previous.insert(id.clone(), format!(
            "Previous = type=http-response,pattern={matcher},requires-body=true,script-path={url}"
        ));
        plans.insert(
            id.clone(),
            Plan {
                pattern,
                action,
                field,
            },
        );
    }
    for retired in catalog.retire {
        if retired.reason.trim().is_empty() || retired.matches.is_empty() {
            return Err("unexplained handler retirement".into());
        }
        for matcher in &retired.matches {
            bind(matcher, None)?;
        }
    }
    let data = serde_json::to_string(&plans).map_err(|e| e.to_string())?;
    let adapter = ADAPTER.replace("\r\n", "\n");
    let script = format!(
        r#"// Generated by Script Hub from placements.json and studio-review/adapter.js.
(() => {{
{adapter}
const plans = {data};
let result = {{}};
try {{
  if (typeof $argument === 'string' && Object.prototype.hasOwnProperty.call(plans,$argument))
    result = applyPlacement(plans[$argument],$request,$response);
}} catch {{ /* Missing client globals leave the response untouched. */ }}
$done(result);
}})();
"#
    );
    let url = super::script_resources::versioned(&format!("{RAW}{ASSET}"), &script);
    let rows = plans
        .into_iter()
        .map(|(id, plan)| {
            let row = format!(
                "{PREFIX}{id} = type=http-response,pattern={},requires-body=true,\
             max-size=131072,argument={id},script-path={url}",
                plan.pattern
            );
            (id, row)
        })
        .collect();
    Ok(Program {
        rules,
        rows,
        previous,
        script,
    })
}

static PROGRAM: LazyLock<Result<Program, String>> = LazyLock::new(|| compile(SPEC));
fn program() -> Result<&'static Program, String> {
    PROGRAM.as_ref().map_err(Clone::clone)
}

// Preserve the reviewed Lite projection across a runtime hash refresh. Only
// the stamp can change; parameters, argument, matcher and URL all have to agree.
fn binding_id<'a>(program: &'a Program, raw: &str) -> Option<&'a String> {
    let (id, _) = raw.strip_prefix(PREFIX)?.split_once(" = ")?;
    let (body, stamp) = raw.rsplit_once("?v=")?;
    let (id, row) = program.rows.get_key_value(id)?;
    let (expected, _) = row.rsplit_once("?v=")?;
    (expected == body && stamp.len() == 16 && stamp.bytes().all(|b| b.is_ascii_hexdigit()))
        .then_some(id)
}

pub(crate) fn previous_binding(line: &str) -> Option<String> {
    let program = program().ok()?;
    let raw = url_rewriter::module_variant(line, false);
    let id = binding_id(program, &raw)?;
    program.previous.get(id).cloned()
}

// This runs after the ordinary priority and deduplication pass. Keep unowned
// lines byte-for-byte. Never interpret a URL appearing in a label or argument.
pub(super) fn project(lines: &[String], complete: bool) -> Result<Vec<String>, String> {
    let program = program()?;
    let mut seen = HashSet::new();
    let mut output = Vec::with_capacity(lines.len());
    for row in lines {
        let line = row.trim();
        if line.starts_with(['#', ';']) || line.starts_with("//") || !line.contains("script-path=")
        {
            output.push(row.clone());
            continue;
        }
        let raw = url_rewriter::module_variant(line, false);
        let Some(url) = script_resource_url(&raw) else {
            output.push(row.clone());
            continue;
        };
        let ids: &[String] = if raw.starts_with(PREFIX)
            || url
                .strip_prefix(RAW)
                .is_some_and(|path| path.starts_with(ASSET))
        {
            std::slice::from_ref(binding_id(program, &raw).ok_or("unrecognized local placement")?)
        } else {
            let Some(matchers) = program.rules.get(url) else {
                output.push(row.clone());
                continue;
            };
            let pattern =
                simple_response_pattern(&raw).map(|s| s.trim_matches('"').replace(r"\/", "/"));
            match pattern.as_ref().and_then(|p| matchers.get(p)) {
                Some(keys) => keys,
                None if url.to_ascii_lowercase().contains("cainiao") => {
                    return Err("Cainiao handler changed, review the new source matcher".into());
                }
                None => {
                    output.push(row.clone());
                    continue;
                }
            }
        };
        for id in ids {
            if !seen.insert(id.clone()) {
                return Err(format!("duplicated placement {id}"));
            }
            output.push(program.rows[id].clone());
        }
    }
    if complete && seen.len() != program.rows.len() {
        return Err(format!(
            "missing reviewed placements: {:?}",
            program
                .rows
                .keys()
                .filter(|k| !seen.contains(*k))
                .collect::<Vec<_>>()
        ));
    }
    // A narrowing can expose a second handler for the very same matcher.
    let mut keys = HashSet::new();
    if output
        .iter()
        .filter_map(|line| crate::smart_cleanup::script_matcher_key_pub(line))
        .any(|key| !keys.insert(key))
    {
        return Err("overlapping response handlers after placement projection".into());
    }
    Ok(output)
}

// Offline rebuild and validation use the published Full snapshot. No network,
// source script execution, or changes to frozen subscriber URLs are needed.
pub(super) fn stage(
    root: &Path,
    artifacts: &mut Vec<GeneratedArtifact>,
    phases: &super::matching::Phases,
) -> Result<Option<usize>, String> {
    if !root.join("modules/surge").is_dir() {
        return Ok(None);
    }
    for (path, expected) in [
        ("modules/source/placements.json", SPEC),
        ("tools/studio-review/adapter.js", ADAPTER),
    ] {
        let file = root.join(path);
        if read_public_bounded(root, &file, 256 * 1024)?.replace("\r\n", "\n")
            != expected.replace("\r\n", "\n")
        {
            return Err(format!(
                "rebuild the processor before exporting changed {path}"
            ));
        }
    }
    let mut expected_count = None;
    for product in super::published_products()
        .iter()
        .filter(|p| p.kind == super::ProductKind::Surge)
    {
        let target = root.join(product.path);
        let full = read_public_bounded(root, &target, 16 * 1024 * 1024)?;
        url_rewriter::validate_channel(&target, &full)?;
        let plain = url_rewriter::surge_options::project(&full, false, false);
        let (prefix, tail) = plain
            .split_once("\n[Script]\n")
            .ok_or("no PROMAX script section")?;
        let (source, rest) = tail
            .split_once("\n[")
            .ok_or("unterminated PROMAX script section")?;
        let lines: Vec<_> = source.trim_end().lines().map(str::to_owned).collect();
        let next = project(&lines, true)?;
        let count = |rows: &[String]| {
            rows.iter()
                .filter(|s| script_resource_url(s).is_some())
                .count()
        };
        let (old, new) = (count(&lines), count(&next));
        if expected_count
            .replace(new)
            .is_some_and(|previous| previous != new)
        {
            return Err("inconsistent PROMAX script counts across channels".into());
        }
        let marker = format!(", Script={old},");
        if !prefix.contains(&marker) {
            return Err("unexpected PROMAX script count before migration".into());
        }
        let projected = phases.project(prefix);
        if next != lines || projected != prefix {
            let prefix = projected.replacen(&marker, &format!(", Script={new},"), 1);
            let content = format!("{prefix}\n[Script]\n{}\n\n[{rest}", next.join("\n"));
            artifacts.push(GeneratedArtifact {
                target,
                content,
                kind: ArtifactKind::Surge,
            });
        }
    }
    let target = root.join(ASSET);
    let script = &program()?.script;
    if !target.try_exists().map_err(|e| e.to_string())?
        || read_public_bounded(root, &target, 256 * 1024)?.replace("\r\n", "\n") != *script
    {
        artifacts.push(GeneratedArtifact {
            target,
            content: script.clone(),
            kind: ArtifactKind::Metadata,
        });
    }
    Ok(expected_count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn identification_is_not_authorization() {
        for (field, bad) in [
            ("evidence", json!("cn-mirror")),
            ("evidence", json!("pending")),
            ("host", json!("*.cainiao.com")),
            ("host", json!("api.mch.weixin.qq.com")),
            ("field", json!("data.wallet")),
            ("path", json!("/v1/../pay")),
            (
                "exceptPaths",
                json!(["/gw/mtop.cainiao.nbpresentation.protocol.homepage.get.cn/1.0/"]),
            ),
            ("exceptPaths", json!(["/gw/mtop.cainiao.app.mine.main.cn"])),
            ("exceptPaths", json!([])),
            ("script", json!("external.js")),
            ("id", json!("cn-page")),
        ] {
            let mut draft: serde_json::Value = serde_json::from_str(SPEC).unwrap();
            draft["placements"][0][field] = bad;
            assert!(compile(&draft.to_string()).is_err(), "{field}");
        }
        for invalid in [
            SPEC.replace("GPL-3.0", "unknown"),
            SPEC.replace("cc6efbe086d5", "000000000000"),
            SPEC.replace("AntiAd/wechatApplet.js", "AntiAd/unreviewed.js"),
            SPEC.replace("fmz200/wool_scripts/", "external/mirror/"),
            SPEC.replace(
                "/blob/d9154b4564681bb5de175adf5b9b87dcb18362fe/",
                "/blob/main/",
            ),
        ] {
            assert!(compile(&invalid).is_err());
        }
    }

    #[test]
    fn compound_sources_split_once_and_never_expand_queries_or_retire_active_slots() {
        let rows = &program().unwrap().rows;
        let pair = [rows["bevol-launch"].clone(), rows["bevol-shop"].clone()];
        let old = previous_binding(&pair[0]).unwrap();
        assert_eq!(previous_binding(&pair[1]).as_ref(), Some(&old));
        for src in [old.clone(), url_rewriter::module_variant(&old, true)] {
            assert_eq!(project(&[src], false).unwrap(), pair);
        }
        assert_eq!(project(&pair, false).unwrap(), pair);
        assert!(project(&[old, pair[1].clone()], false).is_err());
        for id in ["bevol-shop", "smzdm-ranking"] {
            let spec: serde_json::Value = serde_json::from_str(SPEC).unwrap();
            let i = spec["placements"]
                .as_array()
                .unwrap()
                .iter()
                .position(|x| x["id"] == id)
                .unwrap();
            for mutation in ["optional", "unknown", "conflict", "retire", "mtop"] {
                let mut draft = spec.clone();
                match mutation {
                    "mtop" => draft["placements"][i]["mtop"] = json!(true),
                    "conflict" => {
                        draft["placements"][i]["exceptPaths"] =
                            json!([spec["placements"][i]["path"]])
                    }
                    "retire" => {
                        draft["retire"][0]["matches"][0] = spec["placements"][i]["source"].clone()
                    }
                    q => draft["placements"][i]["query"] = json!(q),
                }
                assert!(compile(&draft.to_string()).is_err(), "{id} {mutation}");
            }
        }
    }

    #[test]
    fn postal_merge_keeps_the_lite_source_and_leaves_other_paths_alone() {
        let owned = &program().unwrap().rows["ems-ump"];
        let mirror = previous_binding(owned).unwrap();
        assert!(mirror.ends_with("/raw_githubusercontent_com_677fdb_EMS.js"));
        let applet = r"Applet = type=http-response,pattern=^https?://ump\.ems\.com\.cn/new-generation-extend/redis/pageInfoByChannel,requires-body=true,script-path=https://raw.githubusercontent.com/zirawell/R-Store/main/Res/Scripts/AntiAd/wechatApplet.js";
        let other = mirror.replace("pageInfoByChannel", "other");
        for cdn in [false, true] {
            let input = [&mirror, applet, &other].map(|s| url_rewriter::module_variant(s, cdn));
            let expected = [owned.clone(), input[2].clone()];
            assert_eq!(project(&input, false).unwrap(), expected);
            assert_eq!(project(&expected, false).unwrap(), expected);
            assert_eq!(
                previous_binding(&url_rewriter::module_variant(owned, cdn)),
                Some(mirror.clone())
            );
        }
        assert!(
            compile(&SPEC.replace(
                r#""liteSource": ["ems-mirror""#,
                r#""liteSource": ["rstore-ems""#
            ))
            .is_err()
        );
        assert!(
            compile(&SPEC.replace(
                r#"["ems-mirror", "^https://ump"#,
                r#"["ems-mirror", "^https://other"#
            ))
            .is_err()
        );
    }

    #[test]
    fn merged_search_owns_only_the_reviewed_pair() {
        let row = &program().unwrap().rows["smzdm-search"];
        let original = previous_binding(row).unwrap();
        let query = r"Search = type=http-response,pattern=^https?://s-api\.smzdm\.com/sou/list_v10\?,requires-body=true,script-path=https://raw.githubusercontent.com/fmz200/wool_scripts/main/Scripts/smzdm/smzdm_ads.js";
        let neighbor = query.replace("list_v10", "filter/tags/hot_tags");
        for cdn in [false, true] {
            let input = [&original, query, &neighbor].map(|s| url_rewriter::module_variant(s, cdn));
            let expected = [row.clone(), input[2].clone()];
            assert_eq!(project(&input, false).unwrap(), expected);
            assert_eq!(project(&expected, false).unwrap(), expected);
        }
        let wrong = SPEC.replace(
            r#""evidence": "wool-ranking""#,
            r#""evidence": "legacy-search""#,
        );
        assert!(compile(&wrong).is_err());
    }

    #[test]
    fn refresh_only_changes_an_owned_version_and_rejects_ambiguous_hooks() {
        let program = program().unwrap();
        let row = &program.rows["cn-home"];
        let previous = previous_binding(row).unwrap();
        let unowned = "Other = type=http-response,pattern=^https://other\\.test/promo,requires-body=1,script-path=https://example.test/script.js";
        let expected = [row.clone(), unowned.to_owned()];
        for legacy in [
            previous.clone(),
            url_rewriter::module_variant(&previous, true),
            format!("{}?v=0112233445566778", row.rsplit_once("?v=").unwrap().0),
        ] {
            assert_eq!(
                project(&[legacy, unowned.to_owned()], false).unwrap(),
                expected
            );
        }
        assert!(project(&expected, true).is_err());
        for changed in [
            row.replace("max-size=131072", "max-size=-1"),
            row.replace("argument=cn-home", "argument=cn-page"),
            row.replace("cn-acs", "not-cn-acs"),
            row.replace("?v=", "?other="),
            previous.replace("requires-body=true", "binary-body-mode=true"),
            previous.replace("cainiao\\.com", "other\\.test"),
        ] {
            assert!(project(&[changed], false).is_err());
        }
        assert!(project(&[previous.clone(), previous], false).is_err());
        let shadow = row
            .replacen("Hub placement cn-home", "Another", 1)
            .replace("hub-placements.js", "other.js");
        assert!(project(&[row.clone(), shadow], false).is_err());
    }
}
