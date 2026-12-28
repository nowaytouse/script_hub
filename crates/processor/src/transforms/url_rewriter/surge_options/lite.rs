//! An allowlist of reviewed endpoints, intersected with the current Full module.
use std::collections::BTreeSet;

const JSON: &str =
    r#" data-type=text data="{}" status-code=200 header="Content-Type:application/json""#;
const SCRIPTS: &str =
    "https://raw.githubusercontent.com/nowaytouse/script_hub/master/modules/source/scripts/";
const BODY_REWRITE: &str = "github_com_3c8396_body-rewrite.js";
const STARTUP: &str = "raw_githubusercontent_com_889c4b_startup.js";
const END: &str = r"(?:[/?]|$)";

// A general rewrite is eligible only while Full still deletes these exact promotions.
fn promotion(pattern: &str, argument: &str) -> Option<&'static str> {
    let (name, slots): (_, &[&str]) = match pattern {
        r"^https://conf\.diditaxi\.com\.cn/homepage/v1/other/fast\?" => (
            "DiDi home",
            &[
                "data.order_cards.marketing_card",
                "data.order_cards.super_banner_card",
            ],
        ),
        r"^https://res\.xiaojukeji\.com/resapi/activity/mget\?" => {
            ("DiDi banner", &["data.mult_home_banner"])
        }
        r"^https://common\.diditaxi\.com\.cn/common/v5/usercenter/layout$" => {
            ("DiDi profile", &["data.instances.center_marketing_card"])
        }
        r"^https://api\.pinduoduo\.com/api/alexa/homepage/hub\?" => {
            ("Pinduoduo home", &["result.dy_module.irregular_banner_dy"])
        }
        _ => return None,
    };
    let decoded = percent_encoding::percent_decode_str(argument)
        .decode_utf8()
        .ok()?;
    let [(action, fields)]: [(String, Vec<String>); 1] = serde_json::from_str(&decoded).ok()?;
    (action == "json-del" && slots.iter().all(|s| fields.iter().any(|f| f == s))).then_some(name)
}

fn script(line: &str) -> Option<String> {
    if line.starts_with("Hub placement ") {
        // Keep one eligibility table for both old and migrated snapshots.
        return script(&crate::promax::placements::previous_binding(line)?);
    }
    let url = crate::promax::script_resources::script_resource_url(line)?;
    let file = url.strip_prefix(SCRIPTS).or_else(|| {
        url.strip_prefix(
            "https://cdn.jsdelivr.net/gh/nowaytouse/script_hub@master/modules/source/scripts/",
        )
    })?;
    let fields = crate::smart_cleanup::split_script_parameters(line.split_once('=')?.1.trim());
    if !fields.contains(&"type=http-response")
        || !fields
            .iter()
            .any(|f| matches!(*f, "requires-body=true" | "requires-body=1"))
        || fields.iter().any(|f| f.starts_with("binary-body-mode="))
    {
        return None;
    }
    let mut arguments = fields.iter().filter_map(|f| f.strip_prefix("argument="));
    let argument = arguments.next();
    if arguments.next().is_some() || argument.is_some() != (file == BODY_REWRITE) {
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
        ) => ("Cainiao", "lite/cainiao.js", END),
        (
            "github_com_aa7488_Cainiao_remove_ads.js",
            r"^https://cn-acs\.m\.cainiao\.com/gw/mtop\.cainiao\.app\.e2e\.engine\.page\.fetch\.cn",
        ) => ("Cainiao v2", "lite/cainiao.js", END),
        (BODY_REWRITE, _) => (promotion(pattern, argument?)?, "lite/promotions.js", ""),
        (STARTUP, r"^https?://fmapp\.chinafamilymart\.com\.cn/api/app/market/start/ad") => {
            ("FamilyMart launch", "lite/startup.js", r"(?:\?|$)")
        }
        (STARTUP, r"^https?://cmsapi\.dmall\.com/app/home/homepageStartUpPic") => {
            ("Dmall launch", "lite/startup.js", r"(?:\?|$)")
        }
        (
            "raw_githubusercontent_com_eac411_lawson.js",
            r"^https://lawsonapi\.yorentown\.com/portal/app/globalLaunch/listAdvert\?",
        ) => ("Lawson launch", file, ""),
        (
            "raw_githubusercontent_com_677fdb_EMS.js",
            r"^https://ump\.ems\.com\.cn/new-generation-extend/redis/pageInfoByChannel",
        ) => ("EMS", file, END),
        (
            "raw_githubusercontent_com_6fc47b_dianyinglieshou.js",
            r"^https://app-v1\.ecoliving168\.com/api/v1/movie/index_recommend\?",
        ) => ("Movie Hunter", file, ""),
        (
            "raw_githubusercontent_com_74ce7e_MStand.js",
            r"^https://api\.prod\.dj\.mstand\.cn/scrm/mini/app/index/info",
        ) => ("M Stand", file, r"(?:\?|$)"),
        (
            "raw_githubusercontent_com_d9bf0b_Chayanyuese.js",
            r"^https://miniapp\.sexytea2013\.com/cms/slot/queryByCodes\?codes=INDEX_TOP_BANNER",
        ) => ("Sexy Tea", file, r"(?:&|$)"),
        (
            "raw_githubusercontent_com_624a43_FamilyMart.js",
            r"^https://minifm\.maxxipoint\.com/banner/list",
        ) => ("FamilyMart", file, END),
        (
            "raw_githubusercontent_com_17662b_CoCo.js",
            r"^https://coco-com\.e\.verystar\.net/v1/home/info",
        ) => ("CoCo", file, END),
        (
            "raw_githubusercontent_com_b80858_Qingju.js",
            r"^https://htwkop\.xiaojukeji\.com/gateway\?api=hm\.fa\.homeConfig",
        ) => ("Qingju", file, r"(?:&|$)"),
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
        let console = if list.ends_with(", promax.studio.invalid") {
            ", promax.studio.invalid"
        } else {
            ""
        };
        rows.insert((
            "[MITM]",
            format!(
                "hostname = %APPEND% {}{console}\n",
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

#[test]
fn lite_does_not_keep_retired_or_unreviewed_rewrite_fields() {
    let fixture = format!(
        "[Script]\nBanner = type=http-response,pattern=^https://res\\.xiaojukeji\\.com/resapi/activity/mget\\?,script-path={SCRIPTS}{BODY_REWRITE},requires-body=1,argument=%5B%5B%22json-del%22%2C%5B%22data.mult_home_banner%22%5D%5D%5D\n[MITM]\nhostname = %APPEND% res.xiaojukeji.com\n"
    );
    let selected = rows(&fixture);
    assert_eq!(selected.len(), 2);
    assert!(
        selected
            .iter()
            .any(|(_, line)| line.contains("lite/promotions.js") && !line.contains("argument="))
    );
    for changed in [
        fixture.replace("data.mult_home_banner", "data.other"),
        fixture.replace("json-del", "json-replace"),
        fixture.replace("requires-body=1", "requires-body=0"),
        fixture.replace("argument=", "argument=extra,argument="),
        fixture.replace("mget", "mgetAll"),
        fixture.replace(BODY_REWRITE, "other.js"),
    ] {
        assert!(rows(&changed).is_empty());
    }
}
