//! Compile reviewed upstream behavior into local response handlers.
use std::{path::Path, sync::LazyLock};

use regex::Regex;
use sha2::{Digest, Sha256};

use crate::promax::source::{DownloadConfig, Downloader};

struct Recipe {
    upstream: &'static str,
    filename: &'static str,
    behavior: Behavior,
}

enum Behavior {
    Mini {
        sha256: &'static str,
        route: &'static str,
        marker: &'static str,
        transform: &'static str,
    },
    DeleteFields(&'static [&'static str]),
    Reviewed {
        source: &'static str,
        runtime: &'static str,
    },
}

const RECIPES: &[Recipe] = &[
    Recipe {
        upstream: "https://raw.githubusercontent.com/fmz200/wool_scripts/main/Scripts/FamilyMart.js",
        filename: "raw_githubusercontent_com_624a43_FamilyMart.js",
        behavior: Behavior::DeleteFields(&["topBanner"]),
    },
    Recipe {
        upstream: "https://raw.githubusercontent.com/fmz200/wool_scripts/main/Scripts/coco.js",
        filename: "raw_githubusercontent_com_17662b_CoCo.js",
        behavior: Behavior::DeleteFields(&["top_background_url", "bottom_banner_list"]),
    },
    Recipe {
        upstream: "https://raw.githubusercontent.com/fmz200/wool_scripts/main/Scripts/qingju.js",
        filename: "raw_githubusercontent_com_b80858_Qingju.js",
        behavior: Behavior::DeleteFields(&["bannerInfoConfig"]),
    },
    Recipe {
        upstream: "https://raw.githubusercontent.com/fmz200/wool_scripts/main/Scripts/ems.js",
        filename: "raw_githubusercontent_com_677fdb_EMS.js",
        behavior: Behavior::Reviewed {
            source: include_str!("reviewed/ems.js"),
            runtime: include_str!("ems.js"),
        },
    },
    Recipe {
        upstream: "https://raw.githubusercontent.com/ZenmoFeiShi/Qx/refs/heads/main/MeiTuanNoAd.js",
        filename: "raw_githubusercontent_com_b02c6b_MeiTuan.js",
        behavior: Behavior::Reviewed {
            source: include_str!("reviewed/meituan.js"),
            runtime: include_str!("meituan.js"),
        },
    },
    Recipe {
        upstream: "https://raw.githubusercontent.com/zirawell/R-Store/main/Res/Scripts/AntiAd/foliday.js",
        filename: "raw_githubusercontent_com_bc070f_foliday.js",
        behavior: Behavior::Reviewed {
            source: include_str!("reviewed/foliday.js"),
            runtime: include_str!("foliday.js"),
        },
    },
    Recipe {
        upstream: "https://raw.githubusercontent.com/fmz200/wool_scripts/main/Scripts/lawson.js",
        filename: "raw_githubusercontent_com_eac411_lawson.js",
        behavior: Behavior::Reviewed {
            source: include_str!("reviewed/lawson.js"),
            runtime: include_str!("lawson.js"),
        },
    },
    Recipe {
        upstream: "https://raw.githubusercontent.com/fmz200/wool_scripts/main/Scripts/dianyinglieshou.js",
        filename: "raw_githubusercontent_com_6fc47b_dianyinglieshou.js",
        behavior: Behavior::Reviewed {
            source: include_str!("reviewed/dianyinglieshou.js"),
            runtime: include_str!("dianyinglieshou.js"),
        },
    },
    Recipe {
        upstream: "https://raw.githubusercontent.com/fmz200/wool_scripts/main/Scripts/alittle-tea.js",
        filename: "raw_githubusercontent_com_153077_AlittleTea_T3.js",
        behavior: Behavior::Mini {
            sha256: "c765215071712fa0c0c0ef3719263fff81d4a1ce0189f8bc0861aa721657a44c",
            route: r"/^https:\/\/cappapi\.alittle-tea\.com\/open\?method=catering\.set\.ad(?:&|$)/",
            marker: r#"/"data"/"#,
            transform: r#"delete obj.data;"#,
        },
    },
    Recipe {
        upstream: "https://raw.githubusercontent.com/fmz200/wool_scripts/main/Scripts/T3.js",
        filename: "t3-ads.js",
        behavior: Behavior::Mini {
            sha256: "20eb0dcaeb258ced382d3cff90378f1286b8622199e34f31e76d1561226c3882",
            route: r"/^https:\/\/passenger\.t3go\.cn\/[^?#]*\/ad\/getNegativescreen(?:\?|$)/",
            marker: r#"/"data"/"#,
            transform: r#"delete obj.data;"#,
        },
    },
    Recipe {
        upstream: "https://raw.githubusercontent.com/fmz200/wool_scripts/main/Scripts/ming.js",
        filename: "raw_githubusercontent_com_5d39f8_Guming.js",
        behavior: Behavior::Mini {
            sha256: "3880e62638f5d9ac9b4729fb44cb881ad9b6c0ee88cf1bada0e7f3bef6b396a4",
            route: r"/^https:\/\/newton\.gumingnc\.com\/newton-buyer\/newton\/buyer\/(?:ump|touch|external\/front)(?:[/?]|$)/",
            marker: r#"/"(?:adId|advertId|advertisementId)"/"#,
            transform: r#"if (!Array.isArray(data)) return {};
        const kept = data.filter(item => !item?.adId && !item?.advertId && !item?.advertisementId);
        if (kept.length === data.length) return {};
        obj.data = kept;"#,
        },
    },
    Recipe {
        upstream: "https://raw.githubusercontent.com/fmz200/wool_scripts/main/Scripts/cyys.js",
        filename: "raw_githubusercontent_com_d9bf0b_Chayanyuese.js",
        behavior: Behavior::Mini {
            sha256: "020a7037d57f8820850adb53ee99873420e6d2b649a585fc426dfef51501d793",
            route: r"/^https:\/\/miniapp\.sexytea2013\.com\/cms\/slot\/queryByCodes\?codes=INDEX_TOP_BANNER(?:[&,]|%2[Cc]|$)/",
            marker: r#"/"INDEX_(?:SLOT_0[12]|TOP_BANNER)"/"#,
            transform: r#"if (Array.isArray(data)) return {};
        let changed = "INDEX_SLOT_01" in data || "INDEX_SLOT_02" in data;
        delete data.INDEX_SLOT_01;
        delete data.INDEX_SLOT_02;
        for (const slot of data.INDEX_TOP_BANNER?.contents ?? []) {
            if (!slot || typeof slot !== "object" || !("bubble" in slot || "figure" in slot)) continue;
            delete slot.bubble;
            delete slot.figure;
            changed = true;
        }
        if (!changed) return {};"#,
        },
    },
    Recipe {
        upstream: "https://raw.githubusercontent.com/fmz200/wool_scripts/main/Scripts/xiaotucc.js",
        filename: "xiaotucc-ads.js",
        behavior: Behavior::Mini {
            sha256: "197bc64c8ddf1188d1b876d7b980d5708a0bdb79a01be51a9f3b14adc936cc9d",
            route: r"/^https?:\/\/mapi\.xiaotucc\.com\/main_page\/index\/getActivity(?:\?|$)/",
            marker: r#"/"p3"/"#,
            transform: r#"if (!("p3" in data)) return {};
        delete data.p3;"#,
        },
    },
    Recipe {
        upstream: "https://raw.githubusercontent.com/fmz200/wool_scripts/main/Scripts/huifutianxia_ads.js",
        filename: "huifu-ads.js",
        behavior: Behavior::Mini {
            sha256: "5ce8a5f5d2f6c0a2e98ee393727754368656eacbb32fe06c708c8e4b585a619e",
            route: r"/^https:\/\/(?:saas-ad\.cloudpnr\.com\/huifuad-base-api\/api\/tactics\/ad(?:\?|$)|mcsp\.cloudpnr\.com\/api\/miniapp\/popular\/T_MINIAPP$)/",
            marker: r#"/"data"/"#,
            transform: r#"if (url.startsWith("https://mcsp.")) {
            delete obj.data;
        } else {
            if (!Array.isArray(data) || data.length === 0) return {};
            data.splice(0, 3);
        }"#,
        },
    },
];
const RUNTIME: &str = include_str!("delete_fields.js");

fn compile_deletions(allowed: &[&str], source: &str) -> Result<String, String> {
    static BODY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\A\s*(?:let|const|var)\s+obj\s*=\s*JSON\.parse\(\s*\$response\.body\s*\)\s*;\s*((?:delete\s+obj\.data\.[A-Za-z_][A-Za-z_0-9]*\s*;\s*)+)\$done\(\s*\{\s*body\s*:\s*JSON\.stringify\(\s*obj\s*\)\s*\}\s*\)\s*;?\s*\z").unwrap()
    });
    static KEY: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"obj\.data\.([A-Za-z_][A-Za-z_0-9]*)").unwrap());
    let body = BODY.captures(source).ok_or("upstream behavior changed")?;
    let mut fields = Vec::new();
    for capture in KEY.captures_iter(body.get(1).unwrap().as_str()) {
        let key = capture.get(1).unwrap().as_str();
        if !allowed.contains(&key) {
            return Err(format!("unreviewed data field {key}"));
        }
        if !fields.contains(&key) {
            fields.push(key);
        }
    }
    let fields = serde_json::to_string(&fields).map_err(|e| e.to_string())?;
    Ok(RUNTIME.replace("/*fields*/[]", &fields))
}

fn compile(recipe: &Recipe, input: &str) -> Result<String, String> {
    let runtime = match recipe.behavior {
        Behavior::Mini {
            sha256,
            route,
            marker,
            transform,
        } => {
            // Audit the upstream program, but never execute or embed downloaded JS.
            let mut digest = String::with_capacity(64);
            for byte in Sha256::digest(input.trim().replace("\r\n", "\n")) {
                use std::fmt::Write;
                write!(digest, "{byte:02x}").unwrap();
            }
            if digest != sha256 {
                return Err("upstream mini-program behavior needs review".into());
            }
            include_str!("mini_response.js")
                .replace("/ROUTE/", route)
                .replace("/MARKER/", marker)
                .replace("/*transform*/", transform)
        }
        Behavior::DeleteFields(allowed) => compile_deletions(allowed, input)?,
        Behavior::Reviewed { source, runtime } => {
            if source.trim().replace("\r\n", "\n") != input.trim().replace("\r\n", "\n") {
                return Err("upstream behavior needs review".into());
            }
            runtime.to_owned()
        }
    };
    Ok(format!(
        "// Generated from {} by Script Hub.\n{}",
        recipe.upstream,
        runtime.replace("\r\n", "\n")
    ))
}

pub(super) fn refresh(root: &Path) -> Result<(), String> {
    let downloader = Downloader::new(DownloadConfig {
        max_bytes: 8192,
        max_total_bytes: 8192 * RECIPES.len() as u64,
        ..DownloadConfig::default()
    });
    let batch = downloader.download_many(RECIPES.iter().map(|r| r.upstream));
    let mut errors = Vec::new();
    for recipe in RECIPES {
        let url = recipe.upstream;
        let result = (|| {
            let source = batch.contents.get(url).ok_or_else(|| {
                batch
                    .failures
                    .iter()
                    .find(|failure| failure.url == url)
                    .map_or("missing download", |failure| failure.error.as_str())
                    .to_string()
            })?;
            let compiled = compile(recipe, source)?;
            let path = root.join("modules/source/scripts").join(recipe.filename);
            let old = crate::filesystem::read_public_bounded(root, &path, 8192)?;
            if old != compiled {
                crate::filesystem::replace_file(&path, compiled.as_bytes())
                    .map_err(|e| e.to_string())?;
            }
            Ok::<_, String>(())
        })();
        if let Err(e) = result {
            errors.push(format!("{}: {e}", recipe.upstream));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mini_programs_reject_unreviewed_logic() {
        for recipe in RECIPES {
            if matches!(recipe.behavior, Behavior::Mini { .. }) {
                assert!(compile(recipe, "$done({});").is_err());
            }
        }
        let tea = RECIPES
            .iter()
            .find(|r| r.upstream.ends_with("alittle-tea.js"))
            .unwrap();
        let source = "let obj=JSON.parse($response.body);\r\ndelete obj.data;\r\n$done({body: JSON.stringify(obj)});";
        let output = compile(tea, source).unwrap();
        assert!(output.contains("catering") && !output.contains("/*transform*/"));
    }

    #[test]
    fn rolling_sources_cannot_replace_local_response_handlers() {
        for filename in [
            "hub-placements.js",
            "github_com_6a936c_Amap_remove_ads.js",
            "github_com_aa7488_Cainiao_remove_ads.js",
            "github_com_3c8396_body-rewrite.js",
        ] {
            assert!(!RECIPES.iter().any(|recipe| recipe.filename == filename));
        }
    }

    #[test]
    fn reviewed_programs_accept_line_endings_but_reject_changed_logic() {
        for recipe in RECIPES {
            if let Behavior::Reviewed { source, .. } = recipe.behavior {
                let lf = source.replace("\r\n", "\n");
                assert_eq!(
                    compile(recipe, &lf).unwrap(),
                    compile(recipe, &lf.replace('\n', "\r\n")).unwrap()
                );
                assert!(compile(recipe, &format!("{source}\nextra();")).is_err());
            }
        }
    }

    #[test]
    fn only_complete_reviewed_programs_are_projected() {
        let recipe = &RECIPES[1];
        let source = "let obj=JSON.parse($response.body);\ndelete obj.data.bottom_banner_list ;\n$done({body: JSON.stringify(obj)});";
        let compiled = compile(recipe, source).unwrap();
        assert!(compiled.contains(r#"const fields = ["bottom_banner_list"];"#));
        assert!(!compiled.contains("top_background_url"));
        for changed in [
            format!("log(); {source}"),
            format!("{source} extra();"),
            source.replace("bottom_banner_list", "__proto__"),
            source.replace("delete obj.data.", "delete obj.account."),
            source.replace("delete obj", "if (flag) delete obj"),
        ] {
            assert!(compile(recipe, &changed).is_err());
        }
    }
}
