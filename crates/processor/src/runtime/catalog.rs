//! Read-only catalog models shared by the desktop views and their tests.

use serde::Deserialize;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
#[path = "../rule_catalog.rs"]
mod rule_catalog;
use rule_catalog::load_rules;
pub use rule_catalog::{RuleItem, subscription_url};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ModulePlatform {
    #[default]
    Surge,
    Shadowrocket,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ModuleItem {
    pub name: String,
    pub desc: String,
    pub category: String,
    pub install_url: String,
    pub github_install_url: String,
    pub merged_into: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub filename: String,
}

impl ModuleItem {
    pub fn flclash_vendor_url(&self) -> Option<String> {
        use crate::pipeline::firewall_sync::{HELPER_SURGE_FILE, VENDOR_RS};
        (self.filename == HELPER_SURGE_FILE).then(|| {
            subscription_url(
                &format!("modules/flclash-rs/head_expanse/github/{VENDOR_RS}"),
                true,
            )
        })
    }

    pub fn matches(&self, query: &str, category: &str) -> bool {
        (category.is_empty() || self.category == category)
            && [&self.name, &self.desc, &self.category, &self.author]
                .iter()
                .any(|value| value.to_lowercase().contains(query))
    }
}

#[derive(Default)]
pub struct Catalog {
    pub modules: Vec<ModuleItem>,
    pub counterparts: Vec<ModuleItem>,
    pub rules: Vec<RuleItem>,
}

pub(crate) fn safe_https_single_field_url(url: &str) -> bool {
    if url.chars().any(|character| {
        character.is_whitespace()
            || character.is_control()
            || matches!(character, ',' | '#' | '\'' | '"')
    }) {
        return false;
    }
    let Some((authority, path)) = url
        .strip_prefix("https://")
        .and_then(|remainder| remainder.split_once('/'))
    else {
        return false;
    };
    !authority.is_empty()
        && !authority.starts_with(':')
        && !authority.contains('@')
        && !path.is_empty()
}

pub fn selected_module_urls(
    modules: &[ModuleItem],
    selected: &BTreeSet<usize>,
    github: bool,
) -> String {
    selected
        .iter()
        .filter_map(|index| modules.get(*index))
        .filter(|module| module.merged_into.is_empty())
        .map(|module| {
            if github {
                module.github_install_url.as_str()
            } else {
                module.install_url.as_str()
            }
        })
        .filter(|url| safe_https_single_field_url(url))
        .collect::<Vec<_>>()
        .join("\n")
}

pub struct FlClashLinks {
    pub urls: String,
    pub includes_promax: bool,
}

/// The RS publisher skips the Surge-only Studio controller. Its independent
/// PROMAX module lives beside the other head_expanse modules.
pub fn selected_flclash_urls(
    modules: &[ModuleItem],
    selected: &BTreeSet<usize>,
) -> Option<FlClashLinks> {
    let raw = |folder: &str, file: &str| {
        subscription_url(&format!("modules/surge/{folder}/github/{file}"), true)
    };
    let mut urls = Vec::new();
    let mut includes_promax = false;
    for &index in selected {
        let module = modules.get(index)?;
        if !module.merged_into.is_empty() {
            continue;
        }
        let folder = match module.category.as_str() {
            "head_expanse" if module.filename == crate::module_header::STUDIO_FILE => "studio",
            dir @ ("head_expanse" | "amplify_nexus") => dir,
            _ => return None,
        };
        if !module.filename.ends_with(".sgmodule")
            || module.filename.contains(['/', '\\'])
            || !crate::module_header::catalog_entry(folder, Path::new(&module.filename))
            || module.github_install_url != raw(folder, &module.filename)
        {
            return None;
        }
        let url = if folder == "studio" {
            includes_promax = true;
            let file = Path::new(crate::promax::SURGE_PROMAX_PATH)
                .file_name()?
                .to_str()?;
            raw("head_expanse", file)
        } else {
            module.github_install_url.clone()
        };
        urls.push(url.replacen("/modules/surge/", "/modules/flclash-rs/", 1));
    }
    (!urls.is_empty()).then(|| FlClashLinks {
        urls: urls.join("\n"),
        includes_promax,
    })
}

pub fn selected_rule_urls(rules: &[RuleItem], selected: &BTreeSet<usize>, github: bool) -> String {
    selected
        .iter()
        .filter_map(|index| rules.get(*index))
        .map(|rule| {
            if github {
                rule.github.as_str()
            } else {
                rule.cdn.as_str()
            }
        })
        .filter(|url| safe_https_single_field_url(url))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn valid_rule_set_policy(policy: &str) -> bool {
    !policy.is_empty()
        && policy.trim() == policy
        && !policy.chars().any(|character| {
            character.is_control()
                || (character.is_whitespace() && character != ' ')
                || matches!(character, ',' | '#' | ';' | '\'' | '"')
        })
        && !policy.contains("//")
}

pub fn selected_surge_rule_set_snippets(
    rules: &[RuleItem],
    selected: &BTreeSet<usize>,
    github: bool,
    policy: &str,
) -> Option<String> {
    if !valid_rule_set_policy(policy) {
        return None;
    }
    let snippets: Vec<_> = selected
        .iter()
        .filter_map(|index| rules.get(*index))
        .filter(|rule| {
            let url = if github { &rule.github } else { &rule.cdn };
            safe_https_single_field_url(url)
        })
        .map(|rule| {
            let url = if github { &rule.github } else { &rule.cdn };
            format!("RULE-SET,{url},{policy},no-resolve")
        })
        .collect();
    (!snippets.is_empty()).then(|| snippets.join("\n"))
}

impl Catalog {
    pub fn bundled(platform: ModulePlatform) -> Self {
        let read = |platform| {
            let json = match platform {
                ModulePlatform::Surge => {
                    include_str!(concat!(env!("OUT_DIR"), "/modules-surge.json"))
                }
                ModulePlatform::Shadowrocket => {
                    include_str!(concat!(env!("OUT_DIR"), "/modules-shadowrocket.json"))
                }
            };
            serde_json::from_str(json).expect("build-generated public module inventory")
        };
        Self {
            modules: read(platform),
            counterparts: read(if platform == ModulePlatform::Surge {
                ModulePlatform::Shadowrocket
            } else {
                ModulePlatform::Surge
            }),
            rules: serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/rules.json")))
                .expect("build-generated public ruleset inventory"),
        }
    }

    pub fn load_platform(root: &Path, platform: ModulePlatform) -> Result<Self, String> {
        Self::load(root, platform == ModulePlatform::Shadowrocket)
    }
    pub fn load(root: &Path, shadowrocket: bool) -> Result<Self, String> {
        let modules =
            serde_json::from_value(crate::module_catalog::catalog_snapshot(root, shadowrocket)?)
                .map_err(|error| format!("Invalid module catalog: {error}"))?;
        let counterparts = serde_json::from_value(crate::module_catalog::catalog_snapshot(
            root,
            !shadowrocket,
        )?)
        .map_err(|error| format!("Invalid counterpart catalog: {error}"))?;
        Ok(Self {
            modules,
            counterparts,
            rules: load_rules(root)?,
        })
    }

    pub fn counterpart_exists(&self, module: &ModuleItem) -> bool {
        let stem = |name: &str| {
            name.trim_end_matches(".sgmodule")
                .trim_end_matches(".module")
                .to_string()
        };
        self.counterparts
            .iter()
            .any(|other| stem(&other.filename) == stem(&module.filename))
    }
}

#[cfg(test)]
mod bundled_tests {
    use super::*;
    #[test]
    fn bundled_modules_match_public_workspace_and_copy_without_opening_it() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for (platform, namespace) in [
            (ModulePlatform::Surge, "modules/surge/"),
            (ModulePlatform::Shadowrocket, "modules/shadowrocket/"),
        ] {
            let bundled = Catalog::bundled(platform);
            let live = Catalog::load_platform(&root, platform).unwrap();
            assert!(!bundled.modules.is_empty());
            if namespace == "modules/surge/" {
                let studio: Vec<_> = bundled
                    .modules
                    .iter()
                    .filter(|m| m.name.contains("PROMAX") && m.merged_into.is_empty())
                    .inspect(|m| assert_eq!(m.category, "head_expanse"))
                    .map(|m| m.name.as_str())
                    .collect();
                assert_eq!(studio, ["PROMAX-Studio"]);
            }
            let indices = (0..bundled.modules.len()).collect();
            let live_indices = (0..live.modules.len()).collect();
            let urls = selected_module_urls(&bundled.modules, &indices, true);
            assert!(!urls.is_empty());
            assert!(urls.lines().all(|url| url.contains(namespace)));
            assert_eq!(
                urls,
                selected_module_urls(&live.modules, &live_indices, true)
            );
            assert_eq!(bundled.modules.len(), live.modules.len());
            for (bundled, live) in bundled.modules.iter().zip(&live.modules) {
                assert_eq!(bundled.name, live.name);
                assert_eq!(bundled.desc, live.desc);
            }
        }
    }

    #[test]
    fn bundled_rules_are_browsable_and_copyable_without_a_workspace() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let catalog = Catalog::bundled(ModulePlatform::Surge);
        let live = Catalog::load_platform(&root, ModulePlatform::Surge).unwrap();
        for name in [
            "AI_direct.list",
            "AI_proxy.list",
            "rulesets/AdBlock/AdBlock_Local.list",
        ] {
            let (index, rule) = catalog
                .rules
                .iter()
                .enumerate()
                .find(|(_, rule)| rule.name == name)
                .expect("public ruleset is present");
            assert!(live.rules.contains(rule));
            let selected = BTreeSet::from([index]);
            for (github, url) in [(true, &rule.github), (false, &rule.cdn)] {
                assert!(safe_https_single_field_url(url));
                assert_eq!(selected_rule_urls(&catalog.rules, &selected, github), *url);
                assert_eq!(
                    selected_surge_rule_set_snippets(&catalog.rules, &selected, github, "DIRECT"),
                    Some(format!("RULE-SET,{url},DIRECT,no-resolve"))
                );
            }
        }
    }
}

pub fn discover_root() -> PathBuf {
    let cwd = std::env::current_dir().unwrap_or_default();
    let executable = std::env::current_exe().ok();
    for start in [
        Some(cwd.as_path()),
        executable.as_deref().and_then(Path::parent),
    ]
    .into_iter()
    .flatten()
    {
        if let Some(root) = start.ancestors().find(|path| {
            path.join("rulesets/Sources/adblock_whitelist.list")
                .is_file()
        }) {
            return root.to_path_buf();
        }
    }
    cwd
}

pub fn select_root(explicit: Option<PathBuf>, saved: &str, discovered: PathBuf) -> PathBuf {
    explicit
        .or_else(|| (!saved.trim().is_empty()).then(|| PathBuf::from(saved)))
        .unwrap_or(discovered)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flclash_single_and_bulk_copy_target_published_modules_without_studio() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for catalog in [
            Catalog::bundled(ModulePlatform::Surge),
            Catalog::load_platform(&root, ModulePlatform::Surge).unwrap(),
        ] {
            let modules = &catalog.modules;
            let mut singles = Vec::new();
            let mut promax = 0;
            for (index, module) in modules.iter().enumerate() {
                let pick = BTreeSet::from([index]);
                let link = selected_flclash_urls(modules, &pick);
                if !module.merged_into.is_empty() {
                    assert!(link.is_none());
                    continue;
                }
                let link = link.unwrap();
                let decoded = percent_encoding::percent_decode_str(&link.urls)
                    .decode_utf8()
                    .unwrap();
                let target = decoded.strip_prefix(
                    "https://raw.githubusercontent.com/nowaytouse/script_hub/master/modules/flclash-rs/",
                ).unwrap();
                assert!(
                    root.join("modules/flclash-rs").join(target).is_file(),
                    "missing {target}"
                );
                if module.filename == "PROMAX-Studio.sgmodule" {
                    assert!(link.includes_promax);
                    assert!(target.starts_with("head_expanse/github/"));
                    assert!(target.ends_with("PROMAX (Kali-style).sgmodule"));
                    assert!(selected_module_urls(modules, &pick, true).contains("/studio/github/"));
                    promax += 1;
                } else {
                    assert!(!link.includes_promax);
                    assert_eq!(
                        link.urls,
                        module
                            .github_install_url
                            .replace("/modules/surge/", "/modules/flclash-rs/")
                    );
                }
                singles.push(link.urls);
            }
            assert_eq!(promax, 1);
            let all = (0..modules.len()).collect();
            let bulk = selected_flclash_urls(modules, &all).unwrap();
            assert!(bulk.includes_promax);
            assert_eq!(bulk.urls, singles.join("\n"));
            assert!(selected_flclash_urls(modules, &BTreeSet::new()).is_none());
            let mut invalid = modules.clone();
            let studio = invalid
                .iter_mut()
                .find(|m| m.filename == "PROMAX-Studio.sgmodule")
                .unwrap();
            studio.github_install_url = "https://wrong.test/modules/surge/file".into();
            assert!(selected_flclash_urls(&invalid, &all).is_none());
            assert!(selected_flclash_urls(modules, &BTreeSet::from([modules.len()])).is_none());
        }
    }

    #[test]
    fn only_the_surge_helper_offers_extra_flclash_links() {
        for platform in [ModulePlatform::Surge, ModulePlatform::Shadowrocket] {
            let catalog = Catalog::bundled(platform);
            let urls: Vec<_> = catalog
                .modules
                .iter()
                .filter_map(ModuleItem::flclash_vendor_url)
                .collect();
            assert_eq!(urls.len(), usize::from(platform == ModulePlatform::Surge));
            for url in urls {
                let decoded = percent_encoding::percent_decode_str(&url)
                    .decode_utf8()
                    .unwrap();
                let path = decoded.split_once("/master/").unwrap().1;
                assert!(path.starts_with("modules/flclash-rs/"));
                assert!(path.ends_with(crate::firewall_sync::VENDOR_RS));
                assert!(
                    Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("../..")
                        .join(path)
                        .is_file()
                );
            }
        }
    }

    #[test]
    fn subscription_paths_encode_components_without_losing_separators() {
        assert!(
            subscription_url("rulesets/RULE-SET/Apple Media.list", true)
                .ends_with("rulesets/RULE%2DSET/Apple%20Media%2Elist")
        );
    }

    #[test]
    fn missing_catalog_is_an_error_instead_of_a_silent_empty_view() {
        assert!(Catalog::load(Path::new("nonexistent-script-hub-root"), false).is_err());
    }

    #[test]
    fn both_platforms_load_without_network_and_have_counterparts() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        for platform in [false, true] {
            let catalog = Catalog::load(root, platform).unwrap();
            assert!(!catalog.modules.is_empty());
            assert!(catalog.modules.iter().all(|module| {
                safe_https_single_field_url(&module.install_url)
                    && safe_https_single_field_url(&module.github_install_url)
            }));
            assert!(catalog.rules.iter().any(|rule| rule.count.is_some()));
            assert!(
                catalog
                    .modules
                    .iter()
                    .any(|module| catalog.counterpart_exists(module))
            );
        }
    }

    #[test]
    fn explicit_workspace_overrides_saved_and_discovery() {
        assert_eq!(
            select_root(Some("explicit".into()), "saved", "discovered".into()),
            PathBuf::from("explicit")
        );
        assert_eq!(
            select_root(None, "saved", "discovered".into()),
            PathBuf::from("saved")
        );
        assert_eq!(
            select_root(None, "", "discovered".into()),
            PathBuf::from("discovered")
        );
    }

    #[test]
    fn batch_copy_uses_only_selected_urls_and_never_includes_retired_modules() {
        let modules = vec![
            ModuleItem {
                name: "one".into(),
                desc: String::new(),
                category: String::new(),
                install_url: "https://cdn.example.test/modules/one.sgmodule".into(),
                github_install_url: "https://raw.example.test/modules/one.sgmodule".into(),
                merged_into: String::new(),
                author: String::new(),
                date: String::new(),
                filename: String::new(),
            },
            ModuleItem {
                name: "retired".into(),
                desc: String::new(),
                category: String::new(),
                install_url: "https://cdn.example.test/modules/retired.sgmodule".into(),
                github_install_url: "https://raw.example.test/modules/retired.sgmodule".into(),
                merged_into: "PROMAX".into(),
                author: String::new(),
                date: String::new(),
                filename: String::new(),
            },
            ModuleItem {
                name: "injected".into(),
                desc: String::new(),
                category: String::new(),
                install_url: "https://cdn.example.test/rules.list,\nRULE-SET,evil,DIRECT".into(),
                github_install_url: "https://raw.example.test/rules.list#comment".into(),
                merged_into: String::new(),
                author: String::new(),
                date: String::new(),
                filename: String::new(),
            },
        ];
        let selected = BTreeSet::from([0, 1, 2, 99]);
        assert_eq!(
            selected_module_urls(&modules, &selected, false),
            "https://cdn.example.test/modules/one.sgmodule"
        );
        assert_eq!(
            selected_module_urls(&modules, &selected, true),
            "https://raw.example.test/modules/one.sgmodule"
        );
    }

    #[test]
    fn ruleset_copy_requires_an_explicit_single_field_policy() {
        let rules = vec![
            RuleItem {
                name: "ads.list".into(),
                category: "AdBlock".into(),
                cdn: "https://cdn.example.test/rules.list".into(),
                github: "https://raw.example.test/rules.list".into(),
                count: None,
            },
            RuleItem {
                name: "tracking.list".into(),
                category: "AdBlock".into(),
                cdn: "https://cdn.example.test/tracking.list".into(),
                github: "https://raw.example.test/tracking.list".into(),
                count: None,
            },
            RuleItem {
                name: "injected.list".into(),
                category: "AdBlock".into(),
                cdn: "https://cdn.example.test/rules.list,\nRULE-SET,evil,DIRECT".into(),
                github: "https://raw.example.test/rules.list#comment".into(),
                count: None,
            },
        ];
        let selected = BTreeSet::from([0]);
        for malformed in [
            "http://cdn.example.test/rules.list",
            "https:///rules.list",
            "https://cdn.example.test",
            "https://cdn.example.test/rules.list,\nRULE-SET,evil,DIRECT",
            "https://cdn.example.test/rules.list#comment",
        ] {
            assert!(!safe_https_single_field_url(malformed));
        }
        assert!(safe_https_single_field_url(
            "https://cdn.example.test/rules%2Clist"
        ));
        assert_eq!(
            selected_rule_urls(&rules, &selected, false),
            "https://cdn.example.test/rules.list"
        );
        assert_eq!(
            selected_rule_urls(&rules, &selected, true),
            "https://raw.example.test/rules.list"
        );
        assert_eq!(
            selected_surge_rule_set_snippets(&rules, &selected, false, "Reject Ads"),
            Some("RULE-SET,https://cdn.example.test/rules.list,Reject Ads,no-resolve".into())
        );
        assert_eq!(
            selected_surge_rule_set_snippets(&rules, &selected, false, "REJECT"),
            Some("RULE-SET,https://cdn.example.test/rules.list,REJECT,no-resolve".into())
        );
        assert_eq!(
            selected_surge_rule_set_snippets(&rules, &selected, true, "MyProxy"),
            Some("RULE-SET,https://raw.example.test/rules.list,MyProxy,no-resolve".into())
        );
        assert_eq!(
            selected_surge_rule_set_snippets(&rules, &selected, false, ""),
            None
        );
        for invalid in [
            "REJECT,PROXY",
            "REJECT\nRULE-SET,host,PROXY",
            "US\u{2028}Proxy",
            "US\tProxy",
            " REJECT",
            "REJECT ",
            "REJECT#comment",
            "REJECT;comment",
            "REJECT//comment",
            "REJECT'comment",
            "REJECT\"comment",
        ] {
            assert!(
                !valid_rule_set_policy(invalid),
                "accepted unsafe policy {invalid:?}"
            );
        }
        assert!(valid_rule_set_policy("US Proxy"));
        assert!(valid_rule_set_policy("🇯🇵 日本"));
        assert_eq!(
            selected_surge_rule_set_snippets(&rules, &selected, false, "🇯🇵 日本"),
            Some("RULE-SET,https://cdn.example.test/rules.list,🇯🇵 日本,no-resolve".into())
        );
        assert_eq!(
            selected_surge_rule_set_snippets(&rules, &BTreeSet::new(), false, "REJECT"),
            None
        );

        let selected = BTreeSet::from([2, 1, 0, 1, 99]);
        assert_eq!(
            selected_surge_rule_set_snippets(&rules, &selected, false, "  US Proxy  "),
            None
        );
        assert_eq!(
            selected_surge_rule_set_snippets(&rules, &selected, false, "US Proxy"),
            Some(
                "RULE-SET,https://cdn.example.test/rules.list,US Proxy,no-resolve\nRULE-SET,https://cdn.example.test/tracking.list,US Proxy,no-resolve"
                    .into()
            )
        );
        let invalid_url_only = BTreeSet::from([2]);
        assert!(selected_rule_urls(&rules, &invalid_url_only, false).is_empty());
        assert_eq!(
            selected_surge_rule_set_snippets(&rules, &invalid_url_only, false, "US Proxy"),
            None
        );
    }
}
