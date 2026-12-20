//! An allowlist of reviewed endpoints, intersected with the current Full module.
use std::collections::BTreeSet;

const JSON: &str =
    r#" data-type=text data="{}" status-code=200 header="Content-Type:application/json""#;
const SCRIPTS: &str =
    "https://raw.githubusercontent.com/nowaytouse/script_hub/master/modules/source/scripts/";

fn script(line: &str) -> Option<String> {
    let url = crate::promax::script_resources::script_resource_url(line)?;
    let file = url.strip_prefix(SCRIPTS).or_else(|| {
        url.strip_prefix(
            "https://cdn.jsdelivr.net/gh/nowaytouse/script_hub@master/modules/source/scripts/",
        )
    })?;
    let fields = crate::smart_cleanup::split_script_parameters(line.split_once('=')?.1.trim());
    if !fields.contains(&"type=http-response") {
        return None;
    }
    let pattern = fields
        .iter()
        .find_map(|f| f.strip_prefix("pattern="))?
        .trim_matches('"');
    let (name, file, end) = match (file, pattern) {
        (
            "github_com_aa7488_Cainiao_remove_ads.js",
            r"^https://cn-acs\.m\.cainiao\.com/gw/mtop\.cainiao\.app\.mine\.main\.cn",
        ) => ("Cainiao", "lite/cainiao.js", r"(?:[/?]|$)"),
        (
            "github_com_aa7488_Cainiao_remove_ads.js",
            r"^https://cn-acs\.m\.cainiao\.com/gw/mtop\.cainiao\.app\.e2e\.engine\.page\.fetch\.cn",
        ) => ("Cainiao v2", "lite/cainiao.js", r"(?:[/?]|$)"),
        (
            "raw_githubusercontent_com_624a43_FamilyMart.js",
            r"^https://minifm\.maxxipoint\.com/banner/list",
        ) => (
            "FamilyMart",
            "raw_githubusercontent_com_624a43_FamilyMart.js",
            r"(?:[/?]|$)",
        ),
        (
            "raw_githubusercontent_com_17662b_CoCo.js",
            r"^https://coco-com\.e\.verystar\.net/v1/home/info",
        ) => (
            "CoCo",
            "raw_githubusercontent_com_17662b_CoCo.js",
            r"(?:[/?]|$)",
        ),
        (
            "raw_githubusercontent_com_b80858_Qingju.js",
            r"^https://htwkop\.xiaojukeji\.com/gateway\?api=hm\.fa\.homeConfig",
        ) => (
            "Qingju",
            "raw_githubusercontent_com_b80858_Qingju.js",
            r"(?:&|$)",
        ),
        _ => return None,
    };
    Some(format!(
        "Lite {name} = type=http-response,pattern={pattern}{end},requires-body=true,max-size=131072,script-path={SCRIPTS}{file}"
    ))
}

pub(super) fn rows(base: &str) -> Vec<(&'static str, String)> {
    let mut rows = BTreeSet::new();
    let mut hosts = BTreeSet::new();
    let Some((_, mitm)) = base.split_once("\n[MITM]\n") else {
        return Vec::new();
    };
    let Some(list) = mitm
        .lines()
        .take_while(|l| !l.starts_with('['))
        .find_map(|l| l.strip_prefix("hostname = %APPEND% "))
    else {
        return Vec::new();
    };
    let mut section = "";
    for line in base.lines() {
        if line.starts_with('[') {
            section = line;
            continue;
        }
        if line.trim_start().starts_with(['#', ';', '/']) || !line.contains("https") {
            continue;
        }
        let line = line.replace(r"\/", "/");
        let (heading, body) = match section {
            "[URL Rewrite]"
                if matches!(
                    line.as_str(),
                    r"^https?://cloud\.189\.cn/include/splash/ _ reject"
                        | r"^https?://www\.bodivis\.com\.cn/app/splashAdvertise _ reject"
                        | r"^https?://pic\.edaijia\.cn/adsplash/ _ reject"
                        | r"^https?://m\.tuniu\.com/api/operation/splash/ _ reject"
                        | r"^https?://zone\.guiderank-app\.com/guiderank-web/app/ad/listLaunchADByCity\.do _ reject"
                ) =>
            {
                ("[URL Rewrite]", line)
            }
            "[Map Local]"
                if matches!(
                    line.strip_suffix(JSON),
                    Some(
                        r"^https?://api-one-wscn\.awtmt\.com/apiv1/advertising/ads/[0-9]+/materials"
                            | r"^https?://rms\.meituan\.com/api/v\d/rmsmina/c/queryWechatAdvertisement(?:\?|$)"
                            | r"^https://dsp\.fcbox\.com/adSearch/"
                            | r"^https://acs\.m\.goofish\.com/gw/mtop\.taobao\.idlecommerce\.splash\.ads/"
                    )
                ) =>
            {
                ("[Map Local]", line)
            }
            "[Body Rewrite]"
                if line
                    == r#"http-response-jq ^https://app\.bilibili\.com/x/v2/splash/(list|show|event/list2)\? '.data |= with_entries(if .key | IN("show", "event_list") then .value = [] else . end)'"# =>
            {
                ("[Body Rewrite]", line)
            }
            "[Script]" => {
                let Some(script) = script(&line) else {
                    continue;
                };
                ("[Script]", script)
            }
            _ => continue,
        };
        let host = body
            .split_once("://")
            .unwrap()
            .1
            .split('/')
            .next()
            .unwrap()
            .replace(r"\.", ".");
        let covered = list
            .split(',')
            .map(str::trim)
            .any(|h| h == host || (h == "*.cainiao.com" && host == "cn-acs.m.cainiao.com"));
        if covered {
            hosts.insert(host);
            rows.insert((heading, format!("{body}\n")));
        }
    }
    if !hosts.is_empty() {
        rows.insert((
            "[MITM]",
            format!(
                "hostname = %APPEND% {}\n",
                hosts.into_iter().collect::<Vec<_>>().join(", ")
            ),
        ));
    }
    rows.into_iter().collect()
}

#[test]
fn lite_retires_the_hook_and_host_together() {
    let fixture = "[URL Rewrite]\n^https?://cloud\\.189\\.cn/include/splash/ _ reject\n[MITM]\nhostname = %APPEND% cloud.189.cn\n";
    assert_eq!(rows(fixture).len(), 2);
    for changed in [
        fixture.replace("reject", "reject-200"),
        fixture.replace("cloud.189.cn", "other.189.cn"),
        fixture.replace("/splash/", "/new/"),
        fixture.replace("[MITM]", "[MITM]\n[Other]"),
    ] {
        assert!(rows(&changed).is_empty());
    }
}
