use super::*;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const PASSWORD: &str = "fixture-only strong passphrase";
const CONTENT: &str = "[General]\n# fixture-private-marker\n";

fn fixture() -> Library {
    Library {
        templates: vec![Template {
            name: "Fixture Surge".to_owned(),
            client: Client::Surge,
            content: CONTENT.to_owned(),
        }],
    }
}

pub(super) fn documented_sample_password(document: &str) -> &str {
    let mut lines = document.lines();
    let mut password = None;
    while let Some(line) = lines.next() {
        if line == "```text" {
            assert!(
                password.is_none(),
                "Use one public-password text block per document"
            );
            let value = lines
                .next()
                .expect("Missing public-password text block content");
            assert!(!value.is_empty(), "The public-password text block is empty");
            assert!(
                lines.next() == Some("```"),
                "The public-password block must contain exactly one line"
            );
            password = Some(value);
        }
    }
    password.expect("Missing public-password text block")
}

#[test]
#[ignore = "set SCRIPT_HUB_SURGE_BIN to the offline surge-cli parser"]
fn bundled_manual_routing_passes_native_parser() {
    use crate::general_update::manual_routing::{FILE, URL};
    let cli = std::env::var_os("SCRIPT_HUB_SURGE_BIN").unwrap();
    let pw = documented_sample_password(include_str!("../../../../docs/TEMPLATES.md"));
    let vault =
        template::unlock_for_display(include_bytes!("../../assets/templates.vault"), pw).unwrap();
    let surge = vault
        .library()
        .templates
        .iter()
        .find(|t| t.client == Client::Surge)
        .unwrap();
    let subscriptions = template::subscription_slots(surge)
        .into_iter()
        .map(|key| (key, "https://example.invalid/subscription".to_owned()))
        .collect();
    let rendered = template::render(surge, &subscriptions).unwrap();
    // --check only resolves downloaded profiles. Substitute the identical local artifact.
    let temp = TestDirectory::new();
    let linked = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(FILE);
    fs::copy(linked, temp.0.join("ManualRouting.dconf")).unwrap();
    let local = rendered.replace(URL, "ManualRouting.dconf");
    let key = template::surge_api::generate().unwrap();
    let private = template::surge_api::render(&local, Some(&key), false).unwrap();
    for (name, content) in [("A.conf", local.as_str()), ("B.conf", private.as_str())] {
        let path = temp.0.join(name);
        write_private(&path, content.as_bytes(), false).unwrap();
        let result = std::process::Command::new(&cli)
            .arg("--check")
            .arg(path)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "Surge rejected the linked profile {name}"
        );
    }
}

#[test]
#[ignore = "set SCRIPT_HUB_SURGE_BIN to Contents/Applications/surge-cli, not the GUI binary"]
fn bundled_throughput_section_passes_native_parser() {
    let cli =
        std::env::var_os("SCRIPT_HUB_SURGE_BIN").expect("Set SCRIPT_HUB_SURGE_BIN to surge-cli");
    let vault = unlock(
        include_bytes!("../../assets/templates.vault"),
        documented_sample_password(include_str!("../../../../docs/TEMPLATES.md")),
    )
    .unwrap();
    let template = vault
        .library()
        .templates
        .iter()
        .find(|entry| entry.client == Client::Surge)
        .unwrap();
    let template = &template::add_subscription_group(template, "SUBSCRIPTION_1", "备用 A").unwrap();
    let mut section = "";
    let mut profile = String::new();
    let subscriptions = template::subscription_slots(template)
        .into_iter()
        .map(|name| (name.clone(), format!("https://example.invalid/{name}")))
        .collect();
    let rendered = template::render(template, &subscriptions).unwrap();
    for row in rendered.lines() {
        if row.starts_with('[') && row.ends_with(']') {
            section = row;
        }
        let key = row.split_once('=').map(|(k, _)| k.trim());
        if row == "[General]"
            || matches!(section, "[Testing]" | "[Host]" | "[Proxy Group]")
            || (section == "[General]"
                && matches!(
                    key,
                    Some(
                        "ipv6"
                            | "ipv6-vif"
                            | "all-hybrid"
                            | "geoip-maxmind-url"
                            | "vif-lockdown"
                            | "encrypted-dns-server"
                    )
                ))
        {
            profile.push_str(row);
            profile.push('\n');
        }
    }
    profile.push_str("\n[Rule]\nFINAL,DIRECT\n");
    let file = std::env::temp_dir().canonicalize().unwrap().join(format!(
        "hub-public-throughput-{}-{}.conf",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    write_private(&file, profile.as_bytes(), false).unwrap();
    let result = std::process::Command::new(cli)
        .arg("--check")
        .arg(&file)
        .output();
    fs::remove_file(file).unwrap();
    assert!(
        result.unwrap().status.success(),
        "Surge rejected the bundled network or throughput settings"
    );
}

const MANUAL_BASE: &str =
    "https://raw.githubusercontent.com/nowaytouse/script_hub/master/rulesets/Manual/";

fn manual_file(url: &str) -> PathBuf {
    let name = url.strip_prefix(MANUAL_BASE).unwrap();
    assert!(!name.contains(['/', '\\']));
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../rulesets/Manual")
        .join(name);
    assert!(file.is_file(), "Unpublished manual provider: {name}");
    file
}

#[test]
fn bundled_manual_selectors_match_the_linked_profile_and_precede_broad_rules() {
    let vault = template::unlock_for_display(
        include_bytes!("../../assets/templates.vault"),
        documented_sample_password(include_str!("../../../../docs/TEMPLATES.md")),
    )
    .unwrap();
    let render = |client| {
        let entry = vault
            .library()
            .templates
            .iter()
            .find(|t| t.client == client)
            .unwrap();
        let slots = template::subscription_slots(entry)
            .into_iter()
            .map(|slot| (slot, "https://example.invalid/subscription".to_owned()))
            .collect();
        template::render(entry, &slots).unwrap()
    };
    let shadow = render(Client::Shadowrocket);
    let mihomo: serde_json::Value = serde_saphyr::from_str(&render(Client::FlClash)).unwrap();
    let sing: serde_json::Value = serde_json::from_str(&render(Client::SingBox)).unwrap();
    let linked = fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(crate::general_update::manual_routing::FILE),
    )
    .unwrap();
    assert!(render(Client::FlClash).contains("/rulesets/FlClash/ManualRouting.js"));
    let base: Vec<_> = crate::general_update::manual_routing::names().collect();
    assert_eq!(base.len(), 8);
    let groups: Vec<_> = linked
        .lines()
        .filter_map(|l| l.split_once(" = select, "))
        .filter(|(name, _)| name.strip_prefix("🧭 ").is_some_and(|n| base.contains(&n)))
        .collect();
    assert_eq!(
        groups.len(),
        crate::general_update::manual_routing::names().count()
    );
    let shadow_rules: Vec<_> = shadow
        .lines()
        .filter(|l| l.starts_with("RULE-SET,"))
        .collect();
    let mihomo_rules = mihomo["rules"].as_array().unwrap();
    let sing_rules = sing["route"]["rules"].as_array().unwrap();
    // The offline updater's domain precedence must follow the real unlocked template.
    let automatic: Vec<_> = mihomo_rules
        .iter()
        .filter_map(|row| {
            let (stem, policy) = row.as_str()?.strip_prefix("RULE-SET,")?.split_once(',')?;
            (!stem.starts_with("HubManual") && !stem.ends_with("_extra") && !stem.ends_with("_ip"))
                .then(|| (stem, policy.split(',').next().unwrap()))
        })
        .collect();
    let expected: Vec<_> = crate::general_update::manual_routing::AUTOMATIC
        .iter()
        .flat_map(|&(policy, stems)| stems.iter().map(move |&stem| (stem, policy)))
        .collect();
    assert_eq!(automatic, expected);
    let frozen_count = groups
        .iter()
        .filter(|(name, _)| *name != "🧭 Bilibili")
        .count();
    for (count, expected_count) in [
        (
            shadow_rules
                .iter()
                .filter(|l| l.contains(MANUAL_BASE))
                .count(),
            frozen_count,
        ),
        (
            mihomo_rules
                .iter()
                .filter(|r| r.as_str().unwrap().starts_with("RULE-SET,HubManual"))
                .count(),
            groups.len(),
        ),
        (
            sing_rules
                .iter()
                .filter(|r| {
                    r["rule_set"][0]
                        .as_str()
                        .is_some_and(|s| s.starts_with("HubManual"))
                })
                .count(),
            frozen_count,
        ),
    ] {
        assert_eq!(count, expected_count, "Missing or duplicated manual route");
    }
    let adblock = sing_rules
        .iter()
        .position(|r| {
            r["action"] == "reject"
                && r["rule_set"][0]
                    .as_str()
                    .is_some_and(|tag| tag.starts_with("AdBlock_"))
        })
        .unwrap();
    let index = |stem: &str, tag: &str| {
        let path = format!("/{stem}.list,");
        let mirror = path.replace("/RULE-SET/", "/RULE-SET/github/");
        let prefix = format!("RULE-SET,{tag},");
        [
            shadow_rules
                .iter()
                .position(|l| l.contains(&path) || l.contains(&mirror))
                .unwrap(),
            mihomo_rules
                .iter()
                .position(|r| r.as_str().unwrap().starts_with(&prefix))
                .unwrap(),
            sing_rules
                .iter()
                .position(|r| r["rule_set"][0] == tag)
                .unwrap(),
        ]
    };
    let exceptions = index("RULE-SET/Profile_Exceptions", "Profile_Exceptions");
    let sign_in = index("RULE-SET/Microsoft_direct", "Microsoft_direct");
    let apple = index("RULE-SET/Apple", "Apple");
    let delivery = index("Manual/HubManualSteamDelivery", "HubManualSteamDelivery");
    let steam = index("Manual/HubManualSteam", "HubManualSteam");
    assert!(delivery.iter().zip(steam).all(|(&a, b)| a < b));
    for (name, fields) in groups {
        let slug = name.strip_prefix("🧭 ").unwrap().replace(' ', "");
        let tag = format!("HubManual{slug}");
        let choices: Vec<_> = fields
            .split(',')
            .map(str::trim)
            .take_while(|p| !p.contains('='))
            .collect();
        if name == "🧭 Bilibili" {
            assert_eq!(choices, ["DIRECT", "⛵ HK-MO-TW"]);
            let group = mihomo["proxy-groups"]
                .as_array()
                .unwrap()
                .iter()
                .find(|g| g["name"] == name)
                .unwrap();
            assert_eq!(group["type"], "select");
            assert_eq!(group["proxies"], serde_json::json!(choices));
            let pos = mihomo_rules
                .iter()
                .position(|r| r.as_str() == Some("RULE-SET,HubManualBilibili,🧭 Bilibili"))
                .unwrap();
            assert!(exceptions[1] < pos && sign_in[1] < pos && pos < apple[1]);
            assert_eq!(
                mihomo["rule-providers"][&tag]["url"],
                format!("{MANUAL_BASE}{tag}.list")
            );
            manual_file(&format!("{MANUAL_BASE}{tag}.list"));
            assert!(!shadow.contains(&tag));
            assert!(!sing.to_string().contains(&tag));
            continue;
        }
        let sing_choices: Vec<_> = choices
            .iter()
            .map(|&p| if p == "DIRECT" { "direct" } else { p })
            .collect();
        let [sr, mh, sb] = index(&format!("Manual/{tag}"), &tag);
        assert!(
            adblock < sb,
            "Manual {name} must not bypass native filtering"
        );
        for (i, position) in [sr, mh, sb].into_iter().enumerate() {
            assert!(
                exceptions[i] < position && sign_in[i] < position && position < apple[i],
                "{name}"
            );
        }
        let list = format!("{MANUAL_BASE}{tag}.list");
        let source = format!("{MANUAL_BASE}{tag}.json");
        manual_file(&list);
        let frozen: serde_json::Value =
            serde_json::from_slice(&fs::read(manual_file(&source)).unwrap()).unwrap();
        assert_eq!(frozen["version"], 3);
        assert!(
            frozen["rules"]
                .as_array()
                .is_some_and(|rules| !rules.is_empty())
        );

        let row = shadow
            .lines()
            .find_map(|l| l.strip_prefix(&format!("{name} = ")))
            .unwrap();
        let mut items = row.split(',').map(str::trim);
        assert_eq!(items.next(), Some("select"));
        assert!(
            items
                .clone()
                .filter(|p| !p.contains('='))
                .eq(choices.iter().copied())
        );
        assert!(items.all(|p| !p.contains('=')
            || p == "select=0"
            || p.strip_prefix("policy-select-name=") == Some(choices[0])));
        assert_eq!(
            shadow_rules[sr].trim_end_matches(",no-resolve"),
            format!("RULE-SET,{list},{name}")
        );

        let group = mihomo["proxy-groups"]
            .as_array()
            .unwrap()
            .iter()
            .find(|g| g["name"] == name)
            .unwrap();
        assert_eq!(group["type"], "select");
        assert_eq!(group["proxies"], serde_json::json!(choices));
        let provider = &mihomo["rule-providers"][&tag];
        assert_eq!(provider["type"], "http");
        assert_eq!(provider["behavior"], "classical");
        assert_eq!(provider["format"], "text");
        assert_eq!(provider["url"], list);
        assert_eq!(
            mihomo_rules[mh]
                .as_str()
                .unwrap()
                .trim_end_matches(",no-resolve"),
            format!("RULE-SET,{tag},{name}")
        );

        let group = sing["outbounds"]
            .as_array()
            .unwrap()
            .iter()
            .find(|g| g["tag"] == name)
            .unwrap();
        assert_eq!(group["type"], "selector");
        assert_eq!(group["outbounds"], serde_json::json!(sing_choices));
        assert_eq!(group["default"], sing_choices[0]);
        let provider = sing["route"]["rule_set"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["tag"] == tag)
            .unwrap();
        assert_eq!(provider["type"], "remote");
        assert_eq!(provider["format"], "source");
        assert_eq!(provider["url"], source);
        assert_eq!(sing_rules[sb]["rule_set"], serde_json::json!([tag]));
        assert_eq!(sing_rules[sb]["outbound"], name);
    }
}

#[test]
#[ignore = "requires sing-box 1.14+ and Mihomo on PATH"]
fn bundled_dns_passes_native_cores() {
    let vault = template::unlock_for_display(
        include_bytes!("../../assets/templates.vault"),
        documented_sample_password(include_str!("../../../../docs/TEMPLATES.md")),
    )
    .unwrap();
    for entry in &vault.library().templates {
        let temp = TestDirectory::new();
        let (bin, args, config) = match entry.client {
            Client::SingBox => {
                let mut config: serde_json::Value = serde_json::from_str(&entry.content).unwrap();
                let providers = config["route"]["rule_set"].as_array_mut().unwrap();
                let mut found = false;
                for provider in providers {
                    let tag = provider["tag"].as_str().unwrap();
                    if tag.starts_with("HubManual") {
                        let path = manual_file(provider["url"].as_str().unwrap());
                        *provider = serde_json::json!({
                            "type":"local", "tag":tag, "format":provider["format"], "path":path
                        });
                        found = true;
                    }
                }
                assert!(found);
                ("sing-box", ["check", "-c"], config.to_string())
            }
            Client::FlClash => {
                let expanded =
                    template::add_subscription_group(entry, "SUBSCRIPTION_2", "备用 B").unwrap();
                let mut yaml: serde_json::Value =
                    serde_saphyr::from_str(&expanded.content).unwrap();
                // Check the real group graph without making the core fetch any resources.
                for (name, provider) in yaml["proxy-providers"].as_object_mut().unwrap() {
                    *provider = serde_json::json!({"type":"inline","payload":[{"type":"http","name":name,"server":"example.invalid","port":443}]});
                }
                // Optional offline QuickJS runner: main(config) with JSON on stdin/stdout.
                if let Some(bin) = std::env::var_os("SCRIPT_HUB_FLCLASH_EVALUATOR") {
                    use std::process::{Command, Stdio};
                    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                        .join("../..")
                        .join(crate::general_update::manual_routing::FLCLASH);
                    let apply = |input: &serde_json::Value| {
                        let mut child = Command::new(&bin)
                            .arg(&script)
                            .stdin(Stdio::piped())
                            .stdout(Stdio::piped())
                            .spawn()
                            .unwrap();
                        serde_json::to_writer(child.stdin.take().unwrap(), input).unwrap();
                        let result = child.wait_with_output().unwrap();
                        assert!(result.status.success());
                        serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap()
                    };
                    let updated = apply(&yaml);
                    assert_eq!(updated["proxy-providers"], yaml["proxy-providers"]);
                    assert_eq!(updated["dns"], yaml["dns"]);
                    assert!(updated["rule-providers"]["HubManualSteamDelivery"].is_object());
                    assert!(updated["rule-providers"].get("HubManualRiot").is_none());
                    assert_eq!(updated, apply(&updated));
                    yaml = updated;
                }
                let providers = yaml["rule-providers"].as_object_mut().unwrap();
                providers.retain(|name, _| name.starts_with("HubManual"));
                assert!(!providers.is_empty());
                for provider in providers.values_mut() {
                    let file = manual_file(provider["url"].as_str().unwrap());
                    let path = temp.0.join(file.file_name().unwrap());
                    fs::copy(&file, &path).unwrap();
                    *provider = serde_json::json!({
                        "type":"file", "behavior":provider["behavior"], "format":provider["format"],
                        "path":path
                    });
                }
                let rules = yaml["rules"].as_array_mut().unwrap();
                rules.retain(|r| r.as_str().unwrap().starts_with("RULE-SET,HubManual"));
                assert!(!rules.is_empty());
                rules.push(serde_json::json!("MATCH,DIRECT"));
                let config = serde_json::json!({
                    "dns":yaml["dns"], "hosts":yaml["hosts"], "ipv6":yaml["ipv6"],
                    "proxy-groups":yaml["proxy-groups"], "proxy-providers":yaml["proxy-providers"],
                    "rule-providers":yaml["rule-providers"], "rules":yaml["rules"]
                });
                ("mihomo", ["-t", "-f"], config.to_string())
            }
            _ => continue,
        };
        let file = temp.0.join("config.json");
        write_private(&file, config.as_bytes(), false).unwrap();
        let mut command = std::process::Command::new(bin);
        if bin == "mihomo" {
            command.arg("-d").arg(&temp.0);
        }
        assert!(
            command.args(args).arg(&file).status().unwrap().success(),
            "{bin} rejected the bundled DNS or manual routing settings"
        );
    }
}

#[test]
fn visible_source_stays_visible_but_its_new_subscription_is_hidden() {
    let source = Template {
        name: "Fixture".to_owned(),
        client: Client::Surge,
        content: concat!(
            "[Proxy Group]\r\n",
            "Bank = url-test, policy-path={{SUBSCRIPTION_1}}, hidden=0\r\n",
            "Region = select, include-other-group=Bank\r\n",
            "Separate = select, include-other-group=Bank2\r\n"
        )
        .into(),
    };
    let added = template::add_subscription_group(&source, "SUBSCRIPTION_1", "Extra").unwrap();
    assert!(
        added
            .content
            .contains("Bank = url-test, policy-path={{SUBSCRIPTION_1}}, hidden=0\r\n")
    );
    assert!(
        added
            .content
            .contains("Extra = url-test, policy-path={{SUBSCRIPTION_2}}, hidden=1\r\n")
    );
    assert!(
        added
            .content
            .contains("Region = select, include-other-group=\"Bank,Extra\"\r\n")
    );
    assert!(
        added
            .content
            .contains("Separate = select, include-other-group=Bank2\r\n")
    );
}

#[test]
fn bundled_subscription_groups_extend_region_pools_without_storing_urls() {
    let pw = documented_sample_password(include_str!("../../../../docs/TEMPLATES.md"));
    let mut v =
        template::unlock_for_display(include_bytes!("../../assets/templates.vault"), pw).unwrap();
    for t in &mut v.library_mut().templates {
        if !matches!(t.client, Client::Surge | Client::FlClash) {
            continue;
        }
        let groups = template::subscription_groups(t);
        assert_eq!(groups.len(), 2);
        for invalid in [
            "",
            "🔀 Mix · Primary",
            "DIRECT",
            "test, DIRECT",
            "test\n[Rule]",
            "https://wrong.test",
        ] {
            assert!(template::add_subscription_group(t, "SUBSCRIPTION_1", invalid).is_err());
        }
        for (slot, name) in [("SUBSCRIPTION_2", "备用 A"), ("SUBSCRIPTION_1", "备用 B")] {
            *t = template::add_subscription_group(t, slot, name).unwrap();
        }
        let slots = template::subscription_slots(t);
        assert_eq!(slots.len(), 4);
        let inputs = slots
            .iter()
            .map(|key| (key.clone(), format!("https://example.invalid/{key}")))
            .collect();
        let output = template::render(t, &inputs).unwrap();
        for url in inputs.values() {
            assert_eq!(output.matches(url).count(), 1);
            assert!(!t.content.contains(url));
        }
        if t.client == Client::Surge {
            assert!(
                output
                    .contains("备用 B = smart, policy-path=https://example.invalid/SUBSCRIPTION_4")
            );
            assert_eq!(
                output
                    .lines()
                    .filter(|l| l.contains("policy-path=") && l.contains("hidden=1"))
                    .count(),
                4
            );
            assert_eq!(
                output
                    .matches("🔀 Mix · Primary,⚠️ Mix · Unverified,备用 A,备用 B")
                    .count(),
                12
            );
            assert!(output.contains("vif-lockdown = true"));
            template::project_surge_profiles(t).unwrap();
        } else {
            let doc: serde_json::Value = serde_saphyr::from_str(&output).unwrap();
            let groups = doc["proxy-groups"].as_array().unwrap();
            assert_eq!(groups.iter().filter(|g| g["hidden"] == true).count(), 13);
            assert!(
                groups
                    .iter()
                    .all(|g| g.get("use").is_none_or(|v| v.is_array()))
            );
            assert_eq!(
                groups
                    .iter()
                    .filter(|g| g["use"].as_array().is_some_and(|v| v.len() == 4))
                    .count(),
                12
            );
            assert!(groups.iter().any(
                |g| g["name"] == "备用 B" && g["use"] == serde_json::json!(["subscription_4"])
            ));
        }
    }
    let saved = unlock(&v.seal().unwrap(), pw).unwrap();
    assert_eq!(
        saved
            .library()
            .templates
            .iter()
            .filter(|t| template::subscription_slots(t).len() == 4)
            .count(),
        2
    );
}

// Review the actual public module arguments, not just a duplicate list of
// expected labels. The frozen sing-box sample does not install these modules.
fn check_published_module_policy_defaults(client: Client, rendered: &str) {
    use std::collections::BTreeSet;
    let directory = match client {
        Client::Surge => "surge",
        Client::Shadowrocket => "shadowrocket",
        Client::FlClash => "flclash-rs", // ordinary and RS use the same published module
        _ => return,
    };
    let groups: BTreeSet<String> = if client == Client::FlClash {
        let config: serde_json::Value = serde_saphyr::from_str(rendered).unwrap();
        config["proxy-groups"]
            .as_array()
            .unwrap()
            .iter()
            .map(|group| group["name"].as_str().unwrap().to_owned())
            .collect()
    } else {
        rendered
            .split_once("[Proxy Group]")
            .unwrap()
            .1
            .lines()
            .map(str::trim)
            .take_while(|line| !line.starts_with('['))
            .filter(|line| !line.starts_with(['#', ';']) && !line.starts_with("//"))
            .filter_map(|line| line.split_once('=').map(|(name, _)| name.trim().to_owned()))
            .collect()
    };
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules")
        .join(directory);
    let mut references = 0;
    for entry in walkdir::WalkDir::new(root) {
        let entry = entry.unwrap();
        if !entry.file_type().is_file()
            || !entry
                .path()
                .extension()
                .is_some_and(|x| x == "sgmodule" || x == "module")
        {
            continue;
        }
        let header = crate::module_header::read(entry.path()).unwrap();
        let metadata = crate::merge_bundles::module_metadata_pub(&header);
        let Some(arguments) = metadata.get("arguments") else {
            continue;
        };
        for argument in crate::smart_cleanup::split_script_parameters(arguments) {
            let Some((key, value)) = argument.split_once(':') else {
                continue;
            };
            let (key, value) = (key.trim(), value.trim());
            // Fail closed for newly introduced policy-looking arguments until
            // their semantics and supported template targets are reviewed.
            let normalized = key.to_lowercase();
            if !["proxy", "proxies", "policy", "group"].iter().any(|name| {
                normalized == *name
                    || normalized.starts_with(&format!("{name}."))
                    || normalized.ends_with(name)
            }) {
                continue;
            }
            let expected = crate::merge_bundles::BILIBILI_GLOBAL_DEFAULTS
                .iter()
                .find(|(name, _)| *name == key && name.starts_with("Proxies."))
                .map(|(_, value)| *value)
                .unwrap_or_else(|| {
                    panic!(
                        "Review new module policy argument {key} in {}",
                        entry.path().display()
                    )
                });
            assert_eq!(
                value,
                expected,
                "Drifted module policy {key} in {}",
                entry.path().display()
            );
            let policy: String = serde_json::from_str(value).unwrap();
            assert!(
                policy == "DIRECT" || groups.contains(&policy),
                "Unbound module policy {key} in {} for {directory}",
                entry.path().display()
            );
            references += 1;
        }
    }
    assert!(
        references >= 4,
        "Missing published video policy arguments for {directory}"
    );
    eprintln!("{directory}: verified {references} published module policy defaults");
}

#[test]
fn documented_public_password_authenticates_the_sanitized_encrypted_sample() {
    const GEOIP_URL: &str = crate::pipeline::geo_rulesets::MMDB_URL;
    const DOH: &str = crate::firewall_sync::ALIDNS_DOH;
    const DIRECT_PROBE: &str = "http://www.msftconnecttest.com/connecttest.txt";
    const PROXY_PROBE: &str = "https://cp.cloudflare.com/generate_204";
    const FROZEN_PROBE: &str = "https://connectivitycheck.grapheneos.network/generate_204";
    let group_probe =
        regex::Regex::new(r#"(?i)(?:^|,)[ \t]*url[ \t]*=[ \t]*"?(https?://[^ \t\r\n",]+)"#)
            .unwrap();
    let english = documented_sample_password(include_str!("../../../../docs/TEMPLATES.md"));
    let chinese = documented_sample_password(include_str!("../../../../docs/TEMPLATES.zh-CN.md"));
    assert!(english == chinese, "The public-password documents disagree");
    let password = zeroize::Zeroizing::new(english.to_owned());
    let vault =
        template::unlock_for_display(include_bytes!("../../assets/templates.vault"), &password)
            .expect("The public-password documents and encrypted sample do not authenticate");
    drop(password);
    assert_eq!(vault.library().templates.len(), 4);
    for client in [
        Client::Surge,
        Client::Shadowrocket,
        Client::FlClash,
        Client::SingBox,
    ] {
        assert_eq!(
            vault
                .library()
                .templates
                .iter()
                .filter(|entry| entry.client == client)
                .count(),
            1
        );
    }
    assert!(
        validate_library(vault.library()).is_ok(),
        "The public encrypted sample is invalid"
    );
    let han = regex::Regex::new(r"\p{Han}").unwrap();
    for template in &vault.library().templates {
        assert!(
            !han.is_match(&template.content),
            "Bundled profile should use English labels and escaped node aliases"
        );
        // Derived sing-box content comes from the sanitized Surge source, not
        // arbitrary JSON admitted through public provisioning.
        if matches!(template.client, Client::Surge | Client::Shadowrocket) {
            let sanitized = template::sanitize(template)
                .expect("The public encrypted sample cannot pass the sanitizer");
            assert!(
                sanitized.name == template.name
                    && sanitized.client == template.client
                    && sanitized.content == template.content,
                "The public encrypted sample still requires sanitization"
            );
        }
        let subscriptions = template::subscription_slots(template)
            .into_iter()
            .map(|slot| (slot, "https://example.invalid/subscription".to_owned()))
            .collect::<std::collections::BTreeMap<_, _>>();
        let rendered = template::render(template, &subscriptions)
            .expect("The public encrypted sample has invalid subscription slots");
        let include = format!("#!include {}", crate::general_update::manual_routing::URL);
        assert_eq!(
            rendered.matches(&include).count(),
            if template.client == Client::Surge {
                3
            } else {
                0
            }
        );
        if template.client == Client::Surge {
            assert!(rendered.contains(&format!("{include}\nRULE-SET,Direct,DIRECT,")));
            assert!(rendered.contains(&format!("[Ruleset *]\n{include}")));
            assert!(
                rendered
                    .split_once("[Proxy Group]")
                    .unwrap()
                    .1
                    .split("\n[")
                    .next()
                    .unwrap()
                    .contains(&include)
            );
        }
        assert!(!rendered.contains("/Microsoft_extra.list"));
        assert!(!rendered.contains("/GitHub.list"));
        assert!(!rendered.contains("/Microsoft.list"));
        assert!(rendered.contains("AI_direct") && rendered.contains("AI_proxy"));
        let optional = [
            ("StreamKR", "🇰🇷 South Korea", "🇯🇵 Japan"),
            ("StreamSG", "🇸🇬 Singapore", "🇯🇵 Japan"),
            ("StreamMY", "🇲🇾 Malaysia", "🇯🇵 Japan"),
            ("StreamIN", "🇮🇳 India", "🇯🇵 Japan"),
            ("StreamDE", "🇩🇪 Germany", "🇺🇸 United States"),
            ("StreamFR", "🇫🇷 France", "🇺🇸 United States"),
            ("StreamGB", "🇬🇧 United Kingdom", "🇺🇸 United States"),
            ("StreamNL", "🇳🇱 Netherlands", "🇺🇸 United States"),
            ("StreamLT", "🇱🇹 Lithuania", "🇺🇸 United States"),
        ];
        let region_codes = optional.map(|(stream, _, _)| stream.strip_prefix("Stream").unwrap());
        assert!(
            crate::rulesets::REGIONAL_SERVICES
                .iter()
                .map(|file| file.trim_end_matches(".list"))
                .eq(region_codes)
        );
        let split_routes = [
            ("JP", "🇯🇵 Japan"),
            ("SocialMedia", "🇺🇸 United States"),
            ("StreamJP", "🇯🇵 Japan"),
            ("NSFW", "🇯🇵 Japan"),
            ("Pixiv", "🇯🇵 Japan"),
            ("StreamUS", "🇺🇸 United States"),
            ("Netflix_ip", "🇺🇸 United States"),
            ("Spotify", "🇺🇸 United States"),
            ("Crypto", "🇺🇸 United States"),
        ]
        .into_iter()
        .chain(
            optional
                .into_iter()
                .zip(region_codes)
                .flat_map(|((stream, policy, _), code)| [(code, policy), (stream, policy)]),
        )
        .collect::<Vec<_>>();
        for retired in [
            "/StreamEU",
            "/us.list",
            "/us.yaml",
            "/us_Singbox.srs",
            "/us_extra",
            "/us_ip",
            "/StreamUS_ip",
            "/JP_extra.",
            "/AI.list",
            "/AI.yaml",
            "/AI_Singbox.srs",
            "/AI_extra.",
            "/AI_ip.",
        ] {
            assert!(!rendered.contains(retired), "retired provider: {retired}");
        }
        for domain in ["zijieapi.com", "bytednsdoc.com"] {
            assert!(
                !rendered.contains(domain),
                "inline profile override: {domain}"
            );
        }
        check_published_module_policy_defaults(template.client, &rendered);
        if matches!(template.client, Client::Surge | Client::Shadowrocket) {
            for private_setting in [
                "[MTProto]",
                "DEVICE:",
                "dns.nextdns.io",
                "ca-p12",
                "ca-passphrase",
            ] {
                assert!(
                    !rendered.contains(private_setting),
                    "Private {private_setting} leaked into bundled template"
                );
            }
            for (_, name, default) in optional {
                let line = rendered
                    .lines()
                    .find(|l| l.starts_with(&format!("{name} = ")))
                    .unwrap();
                assert!(line.starts_with(&format!("{name} = select, {default}, {name} · Auto,")));
                assert!(!line.contains("DIRECT"));
            }
            for (group, examples) in [
                ("🇫🇷 France · Auto", &["FR01", "法国", "🇫🇷", "Paris"][..]),
                (
                    "🇬🇧 United Kingdom · Auto",
                    &["GB01", "英国", "🇬🇧", "London"][..],
                ),
                (
                    "🇳🇱 Netherlands · Auto",
                    &["NL01", "荷兰", "🇳🇱", "Amsterdam"][..],
                ),
                (
                    "🇱🇹 Lithuania · Auto",
                    &["LT01", "立陶宛", "🇱🇹", "Vilnius"][..],
                ),
                ("🇮🇳 India · Auto", &["IN01", "印度", "🇮🇳", "Mumbai"][..]),
                (
                    "🇸🇬 Singapore · Auto",
                    &["SG01", "新加坡", "🇸🇬", "🇸🇬 Singapore"][..],
                ),
                (
                    "🇲🇾 Malaysia · Auto",
                    &["MY01", "马来西亚", "🇲🇾", "Kuala Lumpur"][..],
                ),
                (
                    "🇰🇷 South Korea · Auto",
                    &["KR01", "韓國", "🇰🇷", "[ICN]", "Seoul"][..],
                ),
                (
                    "🇩🇪 Germany · Auto",
                    &["DE01", "德國", "🇩🇪", "Frankfurt", "Berlin"],
                ),
                ("🇯🇵 Japan", &["JP01", "東京", "🇯🇵", "[KIX]", "Osaka"][..]),
                (
                    "🇺🇸 United States",
                    &["US02", "美國", "🇺🇸", "Los-Angeles", "JFK"],
                ),
                (
                    "⛵ HK-MO-TW",
                    &[
                        "HK01",
                        "Hong Kong",
                        "九龍",
                        "🇲🇴",
                        "Macao",
                        "MO-2",
                        "臺灣",
                        "TPE",
                    ],
                ),
            ] {
                let pattern = rendered
                    .lines()
                    .find(|line| {
                        line.split_once('=')
                            .is_some_and(|(name, _)| name.trim() == group)
                    })
                    .and_then(|line| line.split_once("policy-regex-filter="))
                    .map(|(_, tail)| tail.split(',').next().unwrap().trim())
                    .expect("missing region filter");
                let regex = regex::Regex::new(pattern).unwrap();
                for label in examples {
                    assert!(regex.is_match(label), "{group} missed {label}");
                }
                for label in [
                    "AUS-01", "RUS-02", "Network", "JPG", "2Hop", "macOS", "NODE", "UKRAINE",
                ] {
                    assert!(!regex.is_match(label), "{group} matched {label}");
                }
                assert_eq!(regex.is_match("Denver"), group == "🇺🇸 United States");
                if group == "🇮🇳 India · Auto" {
                    assert!(!regex.is_match("印度尼西亚"));
                    assert!(!regex.is_match("Indonesia"));
                }
            }
            assert!(!rendered.lines().any(|line| line.starts_with("台湾 =")
                || line.split(',').any(|field| field.trim() == "台湾")));
            // Apple and mainland Bilibili defaults depend on direct template routes.
            for tag in [
                "AI_direct",
                "Apple",
                "Apple_extra",
                "Apple_ip",
                "Bilibili",
                "Bilibili_extra",
                "Bilibili_ip",
            ] {
                let path = format!("/{tag}.list");
                let mut section = "";
                assert!(
                    rendered.lines().map(str::trim).any(|line| {
                        if line.starts_with('[') {
                            section = line;
                        }
                        line.starts_with("RULE-SET,")
                            && line.contains(&path)
                            && match template.client {
                                Client::Surge => {
                                    matches!(section, "[Ruleset Direct]" | "[Ruleset Direct-Final]")
                                }
                                Client::Shadowrocket => line.split(',').nth(2) == Some("DIRECT"),
                                _ => false,
                            }
                    }),
                    "Review module defaults after a template routing change ({tag})"
                );
            }
            let direct = rendered.find("/Microsoft_direct.list");
            let proxy = rendered.find("/Microsoft_proxy.list");
            assert!(
                matches!((direct, proxy), (Some(direct), Some(proxy)) if direct < proxy)
                    && !rendered.contains("/Microsoft.list,"),
                "The public sample must export the new Microsoft routing split"
            );
            for &(name, policy) in &split_routes {
                let path = format!("/{name}.list");
                if template.client == Client::Surge {
                    let group = match (policy, name.ends_with("_ip")) {
                        ("🇯🇵 Japan", _) => "JP",
                        (_, true) => "US-Final",
                        ("🇺🇸 United States", _) => "US",
                        _ => name.strip_prefix("Stream").unwrap_or(name),
                    };
                    assert!(rendered.contains(&format!("RULE-SET,{group},{policy},")));
                    let section = rendered
                        .split_once(&format!("[Ruleset {group}]"))
                        .unwrap()
                        .1;
                    assert!(
                        section.split("\n[").next().unwrap().contains(&path),
                        "{name}"
                    );
                } else {
                    assert!(rendered.contains(&format!("{path},{policy}")), "{name}");
                }
            }
            let before_us = if template.client == Client::Surge {
                let order = ["Direct"].into_iter().chain(region_codes).chain([
                    "JP",
                    "US",
                    "HK-MO-TW",
                    "Proxy-Fallback",
                ]);
                assert!(
                    order
                        .clone()
                        .map(|code| rendered.find(&format!("RULE-SET,{code},")).unwrap())
                        .is_sorted()
                );
                assert!(
                    order
                        .map(|code| rendered.find(&format!("[Ruleset {code}]")).unwrap())
                        .is_sorted()
                );
                assert!(rendered.contains("RULE-SET,HK-MO-TW,⛵ HK-MO-TW,extended-matching\nRULE-SET,Proxy-Fallback,🇺🇸 United States,extended-matching"));
                let fallback = rendered
                    .split_once("[Ruleset Proxy-Fallback]")
                    .unwrap()
                    .1
                    .split("\n[")
                    .next()
                    .unwrap();
                assert!(
                    fallback.contains("/GlobalProxy.list")
                        && fallback.contains("/GlobalProxy_extra.list")
                );
                assert!(
                    rendered
                        .split("[Ruleset US]")
                        .nth(1)
                        .unwrap()
                        .split("\n[")
                        .next()
                        .unwrap()
                        .contains("/AI_proxy.list")
                );
                (
                    rendered.find("RULE-SET,JP,🇯🇵 Japan"),
                    rendered.find("RULE-SET,US,🇺🇸 United States"),
                )
            } else {
                assert!(rendered.contains("/AI_proxy.list,🇺🇸 United States"));
                assert!(
                    rendered.find("/TW.list,⛵ HK-MO-TW").unwrap()
                        < rendered.find("/GlobalProxy.list,🇺🇸 United States").unwrap()
                );
                (
                    rendered.find("/JP.list,🇯🇵 Japan"),
                    rendered.find("/GlobalProxy.list,🇺🇸 United States"),
                )
            };
            assert!(matches!(before_us, (Some(jp), Some(us)) if jp < us));
        }
        if template.client == Client::FlClash {
            assert!(!subscriptions.is_empty());
            assert!(template::is_flclash_config(&rendered));
            let config: serde_json::Value = serde_saphyr::from_str(&rendered).unwrap();
            let providers = config["proxy-providers"].as_object().unwrap();
            assert_eq!(providers.len(), 2);
            let groups = config["proxy-groups"].as_array().unwrap();
            assert!(!rendered.contains(FROZEN_PROBE));
            for provider in providers.values() {
                assert_eq!(provider["health-check"]["url"], PROXY_PROBE);
            }
            for group in groups.iter().filter(|g| g["type"] == "url-test") {
                assert_eq!(group["url"], PROXY_PROBE);
            }
            for (_, name, default) in optional {
                let selector = groups.iter().find(|g| g["name"] == name).unwrap();
                assert_eq!(selector["type"], "select");
                assert_eq!(selector["proxies"][0], default);
                assert_eq!(selector["proxies"][1], format!("{name} · Auto"));
                assert!(
                    !selector["proxies"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|p| p == "DIRECT")
                );
                for member in [default.to_string(), format!("{name} · Auto")] {
                    let pool = groups.iter().find(|g| g["name"] == member).unwrap();
                    assert_eq!(pool["type"], "url-test");
                    assert_eq!(pool["empty-fallback"], "REJECT");
                    assert!(pool["filter"].is_string());
                }
            }
            assert!(providers.values().all(|p| p["interval"] == 43200));
            for (name, key) in [
                ("🇯🇵 Japan", "jp"),
                ("🇺🇸 United States", "us"),
                ("⛵ HK-MO-TW", "hmt"),
                ("🧭 Default Route", "final"),
                ("🔀 Mix · Primary", "mix"),
                ("⚠️ Mix · Unverified", "alternate"),
            ]
            .into_iter()
            .map(|(name, key)| (name, key.to_owned()))
            .chain(
                optional
                    .iter()
                    .zip(region_codes)
                    .map(|((_, name, _), code)| (*name, code.to_ascii_lowercase())),
            ) {
                let file = format!("group-{key}.png");
                let url = format!(
                    "https://raw.githubusercontent.com/nowaytouse/script_hub/master/crates/processor/assets/{file}"
                );
                assert!(
                    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                        .join("assets")
                        .join(file)
                        .is_file()
                );
                assert!(
                    config["proxy-groups"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|g| g["name"] == name && g["icon"] == url)
                );
            }
            assert_eq!(
                config["dns"]["nameserver"],
                serde_json::json!(["https://cloudflare-dns.com/dns-query"])
            );
            assert_eq!(config["dns"]["ipv6"], true);
            assert_eq!(config["unified-delay"], true);
            assert_eq!(config["tcp-concurrent"], true);
            assert_eq!(config["geodata-loader"], "memconservative");
            assert_eq!(
                config["dns"]["default-nameserver"],
                serde_json::json!([
                    "https://223.5.5.5/dns-query#DIRECT",
                    "https://223.6.6.6/dns-query#DIRECT",
                    "https://[2400:3200::1]/dns-query#DIRECT&name-cert-verify=dns.alidns.com",
                    "https://[2400:3200:baba::1]/dns-query#DIRECT&name-cert-verify=dns.alidns.com"
                ])
            );
            assert_eq!(config["dns"]["fake-ip-range6"], "fdfe:dcba:9876::1/64");
            let hosts = config["hosts"].as_object().unwrap();
            assert!(!hosts.contains_key("doh.18bit.cn"));
            assert_eq!(
                config["dns"]["proxy-server-nameserver"],
                serde_json::json!(["https://dns.alidns.com/dns-query#DIRECT"])
            );
            assert_eq!(
                config["dns"]["direct-nameserver"],
                serde_json::json!(["https://dns.alidns.com/dns-query#DIRECT"])
            );
            assert_eq!(config["dns"]["direct-nameserver-follow-policy"], true);
            assert!(config["dns"].get("fallback").is_none());
            let guarded = template::render_flclash_windows_dns(template, &subscriptions).unwrap();
            let windows: serde_json::Value = serde_saphyr::from_str(&guarded).unwrap();
            assert_eq!(config["dns"], windows["dns"]);
            let policy = &config["dns"]["nameserver-policy"];
            assert!(policy.get("geosite:cn").is_none());
            for (host, resolver) in crate::firewall_sync::exact_dns_bindings() {
                let suffix = if resolver == "dns.alidns.com" {
                    "#DIRECT"
                } else {
                    ""
                };
                assert_eq!(
                    policy[host],
                    format!("https://{resolver}/dns-query{suffix}")
                );
            }
            for zone in crate::firewall_sync::regional_zones() {
                assert_eq!(
                    policy[format!("+.{zone}")],
                    "https://dns.alidns.com/dns-query#DIRECT"
                );
            }
            let text = config["dns"].to_string();
            for invalid in ["adguard", "18bit", "nextdns", "94.140.", "2a10:50c0:"] {
                assert!(!text.contains(invalid));
            }
            for &(name, addresses) in crate::pipeline::firewall_sync::PUBLIC_DOH_BOOTSTRAPS {
                assert_eq!(
                    hosts[name],
                    serde_json::json!(addresses.split(", ").collect::<Vec<_>>())
                );
            }
            assert_eq!(
                hosts.len(),
                crate::pipeline::firewall_sync::PUBLIC_DOH_BOOTSTRAPS.len()
            );
            assert_eq!(config["geodata-mode"], false);
            let geo_fragment: serde_json::Value = serde_saphyr::from_str(include_str!(
                "../../../../rulesets/GeoData/flclash-geo.yaml"
            ))
            .unwrap();
            assert_eq!(config["geox-url"], geo_fragment["geox-url"]);
            assert_eq!(config["geox-url"]["mmdb"], GEOIP_URL);
            assert_eq!(
                config["geox-url"]["geosite"],
                "https://github.com/nowaytouse/script_hub/releases/download/geosite/geosite.dat"
            );
            assert_eq!(
                config["geox-url"]["asn"],
                crate::pipeline::geo_rulesets::ASN_URL
            );
            assert_eq!(config["geo-auto-update"], true);
            assert_eq!(config["geo-update-interval"], 168);
            for tag in [
                "JP",
                "HK",
                "MO",
                "TW",
                "Microsoft_direct",
                "Microsoft_proxy",
            ] {
                assert!(config["rule-providers"][tag]["url"].is_string());
            }
            assert!(
                config["proxy-groups"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|group| group["name"] == "⛵ HK-MO-TW")
            );
            let rules = config["rules"].as_array().unwrap();
            let game_order = [
                "Gaming_Download,DIRECT",
                "Gaming_Play,DIRECT",
                "Direct,DIRECT",
                "Gaming_Web,🇺🇸 United States",
                "GlobalProxy,🇺🇸 United States",
            ]
            .map(|route| {
                let expected = format!("RULE-SET,{route}");
                rules
                    .iter()
                    .position(|rule| {
                        rule.as_str()
                            .is_some_and(|s| s.trim_end_matches(",no-resolve") == expected)
                    })
                    .unwrap_or_else(|| panic!("Missing FlClash route: {route}"))
            });
            assert!(game_order.is_sorted());
            for tag in [
                "Apple",
                "Apple_extra",
                "Apple_ip",
                "Bilibili",
                "Bilibili_extra",
                "Bilibili_ip",
            ] {
                let rule = format!("RULE-SET,{tag},DIRECT");
                assert!(
                    rules
                        .iter()
                        .any(|entry| entry.as_str().is_some_and(|line| line == rule
                            || line.strip_suffix(",no-resolve") == Some(rule.as_str()))),
                    "Review module defaults after a FlClash routing change ({tag})"
                );
            }
            for route in [
                "RULE-SET,HK",
                "RULE-SET,MO",
                "RULE-SET,TW",
                "GEOIP,HK",
                "GEOIP,MO",
                "GEOIP,TW",
            ] {
                let expected = format!("{route},⛵ HK-MO-TW");
                assert!(rules.iter().any(|rule| rule == &expected), "{route}");
            }
            for (tag, policy) in [("AI_direct", "DIRECT"), ("AI_proxy", "🇺🇸 United States")]
                .into_iter()
                .chain(split_routes.iter().copied())
            {
                let route = format!("RULE-SET,{tag},{policy}");
                let pos = rules
                    .iter()
                    .position(|rule| {
                        rule.as_str()
                            .is_some_and(|s| s.trim_end_matches(",no-resolve") == route)
                    })
                    .unwrap();
                if region_codes.contains(&tag) {
                    assert!(
                        pos < rules
                            .iter()
                            .position(|r| r == "RULE-SET,GlobalProxy,🇺🇸 United States")
                            .unwrap()
                    );
                }
            }
            let jp = rules.iter().position(|rule| rule == "RULE-SET,JP,🇯🇵 Japan");
            let tw = rules
                .iter()
                .position(|rule| rule == "RULE-SET,TW,⛵ HK-MO-TW")
                .unwrap();
            assert!(
                tw < rules
                    .iter()
                    .position(|rule| rule == "RULE-SET,GlobalProxy,🇺🇸 United States")
                    .unwrap()
            );
            let global = rules
                .iter()
                .position(|rule| rule == "RULE-SET,GlobalProxy,🇺🇸 United States");
            assert!(matches!((jp, global), (Some(jp), Some(global)) if jp < global));
        }
        if matches!(template.client, Client::Surge | Client::Shadowrocket) {
            let mut section = "";
            let mut settings = std::collections::BTreeMap::new();
            let mut group_count = 0;
            let mut bootstrap_count = 0;
            for line in rendered.lines().map(str::trim) {
                if let Some(header) = line
                    .strip_prefix('[')
                    .and_then(|value| value.strip_suffix(']'))
                {
                    section = header;
                } else if section.eq_ignore_ascii_case("General")
                    && let Some((key, value)) = line.split_once('=')
                {
                    settings.insert(key.trim(), value.trim().trim_matches('"'));
                } else if section.eq_ignore_ascii_case("Host")
                    && line
                        == "dns.alidns.com = 223.5.5.5, 223.6.6.6, 2400:3200::1, 2400:3200:baba::1"
                {
                    bootstrap_count += 1;
                } else if section.eq_ignore_ascii_case("Proxy Group")
                    && !line.starts_with(['#', ';', '/'])
                {
                    for capture in group_probe.captures_iter(line) {
                        assert!(
                            &capture[1] == FROZEN_PROBE,
                            "A group uses an unexpected probe"
                        );
                        group_count += 1;
                    }
                }
            }
            assert_eq!(bootstrap_count, 1);
            assert_eq!(rendered.matches("doh.18bit.cn = ").count(), 1);
            assert!(rendered.contains("doh.18bit.cn = server:https://dns.alidns.com/dns-query"));
            if template.client == Client::Surge {
                assert_eq!(settings.get("vif-lockdown"), Some(&"true"));
                assert_eq!(
                    rendered
                        .lines()
                        .filter(|line| line.trim_start().starts_with("vif-lockdown"))
                        .count(),
                    1
                );
                assert!(rendered.contains("category=🌐 Core Routes"));
                assert_eq!(rendered.matches("category=🌏 Across Asia").count(), 8);
                assert_eq!(rendered.matches("category=🌍 Across Europe").count(), 10);
            }
            for (key, expected) in [
                ("internet-test-url", DIRECT_PROBE),
                (
                    "proxy-test-url",
                    if template.client == Client::Surge {
                        PROXY_PROBE
                    } else {
                        FROZEN_PROBE
                    },
                ),
            ] {
                assert!(
                    settings.get(key) == Some(&expected),
                    "Unexpected connectivity probe: {key}"
                );
            }
            if template.client == Client::Surge {
                assert_eq!(
                    settings.get("encrypted-dns-server"),
                    Some(&"https://dns.alidns.com/dns-query")
                );
                let ips: Vec<std::net::IpAddr> = settings["dns-server"]
                    .split(", ")
                    .map(|s| s.parse().unwrap())
                    .collect();
                assert_eq!(ips.iter().filter(|ip| ip.is_ipv4()).count(), 2);
                assert_eq!(ips.iter().filter(|ip| ip.is_ipv6()).count(), 2);
                assert_eq!(
                    settings["dns-server"],
                    crate::firewall_sync::ALIDNS_DOH_BOOTSTRAP
                );
                assert_eq!(settings["encrypted-dns-follow-outbound-mode"], "false");
                assert_ne!(settings.get("use-local-host-item-for-proxy"), Some(&"true"));
                let overrides: Vec<_> = rendered
                    .lines()
                    .filter(|l| l.contains(" = server:"))
                    .collect();
                assert_eq!(
                    overrides,
                    [
                        "api-m.paypal.com = server:https://cloudflare-dns.com/dns-query",
                        "doh.18bit.cn = server:https://dns.alidns.com/dns-query",
                    ]
                );
                assert_eq!(settings.get("all-hybrid"), Some(&"true"));
                assert_eq!(settings.get("ipv6"), Some(&"true"));
                assert_eq!(settings.get("ipv6-vif"), Some(&"always"));
                let (_, testing) = rendered.split_once("\n[Testing]\n").unwrap();
                let fields: std::collections::BTreeMap<_, _> = testing
                    .lines()
                    .take_while(|line| !line.starts_with('['))
                    .filter_map(|line| line.split_once(" = "))
                    .collect();
                let download = "https://speed.cloudflare.com/__down?bytes=25000000";
                let upload = "https://speed.cloudflare.com/__up";
                assert_eq!(
                    fields,
                    [
                        ("download-url", download),
                        ("download-url-proxy", download),
                        ("upload-url", upload),
                        ("upload-url-proxy", upload),
                        ("download-concurrency", "2"),
                        ("upload-concurrency", "2"),
                        ("download-duration-limit", "8s"),
                        ("upload-duration-limit", "8s"),
                        ("upload-size-limit", "25000000")
                    ]
                    .into()
                );
                assert_eq!(settings.get("geoip-maxmind-url"), Some(&GEOIP_URL));
                assert_eq!(settings.get("disable-geoip-db-auto-update"), Some(&"false"));
                for key in [
                    "loglevel",
                    "log-file-size-limit",
                    "debug-cpu-usage",
                    "debug-memory-usage",
                ] {
                    assert!(!settings.contains_key(key), "Local Surge setting: {key}");
                }
                // Current Surge inherits the global proxy probe; legacy group url= is ignored.
                assert_eq!(group_count, 0);
                assert_eq!(settings.get("proxy-test-udp"), Some(&"example.com@1.1.1.1"));
                for name in ["Direct", "US", "JP", "HK-MO-TW", "Direct-Final"] {
                    assert!(rendered.contains(&format!("[Ruleset {name}]")));
                }
                for name in ["HK-MO-TW", "HK-MO-TW-Final"] {
                    assert!(
                        rendered
                            .contains(&format!("RULE-SET,{name},⛵ HK-MO-TW,extended-matching"))
                    );
                }
                assert!(
                    rendered.contains("[Ruleset HK-MO-TW-Final]\nGEOIP,HK\nGEOIP,MO\nGEOIP,TW\n")
                );
            } else {
                for code in ["HK", "MO", "TW"] {
                    assert!(rendered.lines().any(|line| line.starts_with("RULE-SET,")
                        && line.contains(&format!("/{code}.list,⛵ HK-MO-TW"))));
                    assert!(
                        rendered
                            .lines()
                            .any(|line| line == format!("GEOIP,{code},⛵ HK-MO-TW"))
                    );
                }
                assert!(
                    rendered
                        .lines()
                        .any(|line| line == template::GEOIP_MANUAL_NOTE)
                );
                assert!(!settings.contains_key("geoip-maxmind-url"));
                assert!(
                    rendered
                        .lines()
                        .any(|line| line == template::ASN_MANUAL_NOTE)
                );
                assert_eq!(group_count, 12);
                assert!(!settings.contains_key("fallback-dns-server"));
                assert!(!rendered.contains("[Ruleset "));
                for (key, value) in [
                    ("ipv6", "true"),
                    ("dns-direct-system", "false"),
                    ("dns-direct-fallback-proxy", "false"),
                    ("direct-dns-server", DOH),
                    ("dns-server", DOH),
                ] {
                    assert!(
                        settings.get(key) == Some(&value),
                        "Unexpected Shadowrocket setting: {key}"
                    );
                }
            }
        }
        if template.client == Client::SingBox {
            let config: serde_json::Value = serde_json::from_str(&rendered).unwrap();
            let servers = config["dns"]["servers"].as_array().unwrap();
            let endpoints = servers
                .iter()
                .filter(|server| server["type"] == "https")
                .map(|s| {
                    format!(
                        "https://{}{}",
                        s["server"].as_str().unwrap(),
                        s["path"].as_str().unwrap()
                    )
                })
                .collect::<Vec<_>>();
            assert_eq!(endpoints.join(", "), DOH);
            for server in servers.iter().filter(|server| server["type"] == "https") {
                let host = server["server"].as_str().unwrap();
                assert_eq!(server["domain_resolver"], "dns-hosts");
                let addresses =
                    servers.iter().find(|s| s["tag"] == "dns-hosts").unwrap()["predefined"][host]
                        .as_array()
                        .unwrap();
                let ips = addresses
                    .iter()
                    .map(|value| value.as_str().unwrap().parse::<std::net::IpAddr>().unwrap())
                    .collect::<Vec<_>>();
                assert!(
                    ips.iter().any(std::net::IpAddr::is_ipv4)
                        && ips.iter().any(std::net::IpAddr::is_ipv6)
                );
            }
            assert_eq!(config["dns"]["final"], "doh-1");
            assert_eq!(config["route"]["default_domain_resolver"], "doh-1");
            assert_eq!(config["dns"]["rules"], serde_json::json!([]));
            assert_eq!(servers.len(), 2);
            assert_eq!(servers[1]["tag"], "doh-1");
            let rules = config["route"]["rules"].as_array().unwrap();
            for (tag, policy) in [
                ("AI_direct", "direct"),
                ("AI_proxy", "🇺🇸 United States"),
                ("HK", "⛵ HK-MO-TW"),
                ("MO", "⛵ HK-MO-TW"),
                ("TW", "⛵ HK-MO-TW"),
                ("GeoIP_HK", "⛵ HK-MO-TW"),
                ("GeoIP_MO", "⛵ HK-MO-TW"),
                ("GeoIP_TW", "⛵ HK-MO-TW"),
            ]
            .into_iter()
            .chain(split_routes)
            {
                let pos = rules
                    .iter()
                    .position(|rule| {
                        rule["rule_set"] == serde_json::json!([tag]) && rule["outbound"] == policy
                    })
                    .unwrap();
                if region_codes.contains(&tag) {
                    assert!(
                        pos < rules
                            .iter()
                            .position(|r| r["rule_set"] == serde_json::json!(["GlobalProxy"]))
                            .unwrap()
                    );
                }
            }
            let jp = rules
                .iter()
                .position(|rule| rule["rule_set"] == serde_json::json!(["JP"]));
            let global = rules
                .iter()
                .position(|rule| rule["rule_set"] == serde_json::json!(["GlobalProxy"]));
            let tw = rules
                .iter()
                .position(|rule| rule["rule_set"] == serde_json::json!(["TW"]))
                .unwrap();
            assert!(tw < global.unwrap());
            assert!(matches!((jp, global), (Some(jp), Some(global)) if jp < global));
            let outbounds = config["outbounds"].as_array().unwrap();
            for (_, name, default) in optional {
                let selector = outbounds.iter().find(|g| g["tag"] == name).unwrap();
                assert_eq!(selector["default"], default);
                assert_eq!(selector["outbounds"][0], default);
                assert_eq!(selector["outbounds"][1], format!("{name} · Auto"));
                assert!(
                    !selector["outbounds"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|p| p == "direct")
                );
            }
            for tag in [
                "JP",
                "HK",
                "MO",
                "TW",
                "Microsoft_direct",
                "Microsoft_proxy",
            ] {
                assert!(
                    config["route"]["rule_set"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|provider| provider["tag"] == tag)
                );
            }
            assert!(
                config["route"]["rule_set"]
                    .as_array()
                    .is_some_and(|rules| !rules.is_empty())
            );
            assert!(subscriptions.is_empty());
        }
    }
}

#[test]
fn opening_a_user_library_does_not_rewrite_legacy_rules() {
    let mut library = fixture();
    let template = &mut library.templates[0];
    let base = "https://raw.githubusercontent.com/nowaytouse/script_hub/master/rulesets/RULE-SET/";
    template.content = format!(
        "[Rule]\nRULE-SET,{base}Microsoft.list,PROXY\nRULE-SET,{base}GitHub.list,PROXY\nFINAL,DIRECT"
    );
    let vault = create(library, PASSWORD).unwrap();
    let encrypted = vault.seal().unwrap();
    let reopened = template::unlock_for_display(&encrypted, PASSWORD).unwrap();
    assert!(
        reopened.library().templates[0].content == vault.library().templates[0].content,
        "Opening a user-owned vault must preserve its routing"
    );
    assert!(
        template::render(&reopened.library().templates[0], &Default::default()).is_err(),
        "A retired repository rule-set URL must not be exported"
    );
}

#[test]
fn created_library_is_hidden_until_correct_password_unlocks_it() {
    let vault = create(fixture(), PASSWORD).unwrap();
    let ciphertext = vault.seal().unwrap();
    for marker in [
        b"fixture-private-marker".as_slice(),
        b"Fixture Surge".as_slice(),
    ] {
        assert!(!ciphertext.windows(marker.len()).any(|part| part == marker));
    }
    let reopened = unlock(&ciphertext, PASSWORD).unwrap();
    assert_eq!(reopened.library().templates[0].content, CONTENT);
}

pub(super) struct TestDirectory(pub(super) PathBuf);

impl TestDirectory {
    pub(super) fn new() -> Self {
        let sequence = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "script-hub-vault-{}-{sequence}",
            std::process::id()
        ));
        fs::create_dir(&path).unwrap();
        Self(path.canonicalize().unwrap())
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn private_file_round_trip_preserves_bytes_and_refuses_unapproved_overwrite() {
    let directory = TestDirectory::new();
    let path = directory.0.join("library.vault");
    let original = b"\0\xffnot-text\r\nexact bytes\0";
    write_private(&path, original, false).unwrap();
    assert_eq!(read_bounded(&path).unwrap(), original);
    assert_eq!(
        write_private(&path, b"replacement", false),
        Err(VaultError::AlreadyExists)
    );
    assert_eq!(read_bounded(&path).unwrap(), original);
    write_private(&path, b"replacement", true).unwrap();
    assert_eq!(read_bounded(&path).unwrap(), b"replacement");
    assert_eq!(fs::read_dir(&directory.0).unwrap().count(), 1);
}

#[test]
fn json_escaping_cannot_bypass_the_plaintext_limit_at_creation() {
    let library = Library {
        templates: (0..2)
            .map(|index| Template {
                name: format!("Fixture {index}"),
                client: Client::Other,
                content: "\u{1}".repeat(MAX_TEMPLATE_BYTES),
            })
            .collect(),
    };
    assert!(matches!(
        create(library, PASSWORD),
        Err(VaultError::TooLarge)
    ));
}

#[test]
fn incorrect_password_and_authenticated_data_mutations_never_unlock() {
    let ciphertext = create(fixture(), PASSWORD).unwrap().seal().unwrap();
    assert!(matches!(
        unlock(&ciphertext, "different fixture password"),
        Err(VaultError::Authentication)
    ));
    for index in [9, 25, ciphertext.len() - 1] {
        let mut damaged = ciphertext.clone();
        damaged[index] ^= 1;
        assert!(matches!(
            unlock(&damaged, PASSWORD),
            Err(VaultError::Authentication)
        ));
    }
}

#[test]
fn every_save_has_a_fresh_nonce_and_every_creation_has_a_fresh_salt() {
    let vault = create(fixture(), PASSWORD).unwrap();
    let first = vault.seal().unwrap();
    let second = vault.seal().unwrap();
    assert_ne!(first, second);
    assert_eq!(
        unlock(&second, PASSWORD).unwrap().library().templates[0].content,
        CONTENT
    );
    let independent = create(fixture(), PASSWORD).unwrap().seal().unwrap();
    assert_ne!(&first[9..25], &independent[9..25]);
}

#[test]
fn truncation_and_unknown_versions_are_rejected_without_returning_partial_plaintext() {
    let ciphertext = create(fixture(), PASSWORD).unwrap().seal().unwrap();
    for length in [0, 8, 49, 64, ciphertext.len() - 1] {
        assert!(unlock(&ciphertext[..length], PASSWORD).is_err());
    }
    let mut unsupported = ciphertext;
    unsupported[8] = 2;
    assert!(matches!(
        unlock(&unsupported, PASSWORD),
        Err(VaultError::Format)
    ));
}

#[test]
fn oversized_untrusted_ciphertext_is_rejected_before_attempting_a_password() {
    let bytes = vec![0u8; MAX_PLAINTEXT_BYTES + 1024];
    assert!(matches!(unlock(&bytes, ""), Err(VaultError::TooLarge)));
}

#[test]
fn password_boundaries_do_not_trim_the_supplied_password() {
    assert!(matches!(
        create(fixture(), "short"),
        Err(VaultError::Password)
    ));
    assert!(matches!(
        create(fixture(), &"x".repeat(MAX_PASSWORD_BYTES + 1)),
        Err(VaultError::Password)
    ));
    let padded = "  fixture password with spaces  ";
    let ciphertext = create(fixture(), padded).unwrap().seal().unwrap();
    assert!(matches!(
        unlock(&ciphertext, padded.trim()),
        Err(VaultError::Authentication)
    ));
    assert_eq!(
        unlock(&ciphertext, padded).unwrap().library().templates[0].content,
        CONTENT
    );
}

#[test]
fn library_limits_apply_before_password_derivation_and_after_mutation() {
    let too_many = Library {
        templates: (0..=MAX_TEMPLATES)
            .map(|index| Template {
                name: format!("Fixture {index}"),
                client: Client::Other,
                content: CONTENT.to_owned(),
            })
            .collect(),
    };
    assert!(matches!(
        create(too_many, PASSWORD),
        Err(VaultError::TooLarge)
    ));
    let mut vault = create(fixture(), PASSWORD).unwrap();
    vault.library_mut().templates[0].content = "x".repeat(MAX_TEMPLATE_BYTES + 1);
    assert!(matches!(vault.seal(), Err(VaultError::TooLarge)));
}

#[test]
fn reads_refuse_oversized_files_and_missing_directories_are_not_created() {
    let directory = TestDirectory::new();
    let oversized = directory.0.join("oversized");
    fs::File::create(&oversized)
        .unwrap()
        .set_len((MAX_PLAINTEXT_BYTES + 1024) as u64)
        .unwrap();
    assert_eq!(read_bounded(&oversized), Err(VaultError::TooLarge));
    assert_eq!(
        write_private(&directory.0.join("missing/file"), b"test", false),
        Err(VaultError::Io)
    );
    assert!(!directory.0.join("missing").exists());
    assert_eq!(read_bounded(&directory.0), Err(VaultError::Io));
}

#[cfg(unix)]
#[test]
fn private_outputs_are_owner_only_including_after_atomic_replacement() {
    use std::os::unix::fs::PermissionsExt;
    let directory = TestDirectory::new();
    let path = directory.0.join("private.conf");
    write_private(&path, b"first", false).unwrap();
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    write_private(&path, b"second", true).unwrap();
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

#[cfg(windows)]
#[test]
fn windows_private_outputs_do_not_inherit_a_read_shared_parent_acl() {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    fn powershell(stage: &str, path: &std::path::Path, script: &str) {
        // Keep this short fixture compatible with Windows PowerShell's path provider.
        let temporary = std::env::temp_dir();
        let canonical_temporary = temporary.canonicalize().unwrap();
        let shell_path = temporary.join(path.strip_prefix(canonical_temporary).unwrap());
        assert_eq!(shell_path.canonicalize().unwrap().as_path(), path);
        let executable = PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join("System32/WindowsPowerShell/v1.0/powershell.exe");
        let output = Command::new(executable)
            .args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                script,
            ])
            .env("SCRIPT_HUB_ACL_TEST_PATH", shell_path)
            .stdin(Stdio::null())
            .creation_flags(0x0800_0000)
            .output()
            .unwrap();
        // ACL diagnostics can contain local names and paths; keep them out of logs.
        assert!(
            output.status.success(),
            "Windows ACL fixture {stage} failed (exit {:?})",
            output.status.code()
        );
    }

    let directory = TestDirectory::new();
    powershell(
        "setup",
        &directory.0,
        // Framework ACL APIs do not depend on inherited PowerShell module search paths.
        r#"$ErrorActionPreference = 'Stop'
try { $acl = [System.IO.Directory]::GetAccessControl($env:SCRIPT_HUB_ACL_TEST_PATH) } catch { exit 71 }
$everyone = [System.Security.Principal.SecurityIdentifier]::new('S-1-1-0')
$rule = [System.Security.AccessControl.FileSystemAccessRule]::new($everyone, 'ReadAndExecute', 'ContainerInherit,ObjectInherit', 'None', 'Allow')
$acl.AddAccessRule($rule)
try { [System.IO.Directory]::SetAccessControl($env:SCRIPT_HUB_ACL_TEST_PATH, $acl) } catch { exit 72 }"#,
    );
    let path = directory.0.join("private.conf");
    const ASSERT_PRIVATE: &str = r#"$ErrorActionPreference = 'Stop'
try { $acl = [System.IO.File]::GetAccessControl($env:SCRIPT_HUB_ACL_TEST_PATH) } catch { exit 81 }
$sid = [System.Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$rules = @($acl.GetAccessRules($true, $true, [System.Security.Principal.SecurityIdentifier]))
if (!$acl.AreAccessRulesProtected) { exit 82 }
if ($rules.Count -ne 1) { exit 83 }
if ($rules[0].IdentityReference.Value -ne $sid) { exit 84 }
if ($rules[0].AccessControlType -ne 'Allow') { exit 85 }
if ($rules[0].IsInherited) { exit 86 }
if (($rules[0].FileSystemRights -band [System.Security.AccessControl.FileSystemRights]::FullControl) -ne [System.Security.AccessControl.FileSystemRights]::FullControl) { exit 87 }"#;
    write_private(&path, b"fixture first private payload", false).unwrap();
    assert_eq!(
        read_bounded(&path).unwrap(),
        b"fixture first private payload"
    );
    powershell("created", &path, ASSERT_PRIVATE);
    // Replacing the already-private target must not inherit the shared parent ACL.
    write_private(&path, b"fixture replacement payload", true).unwrap();
    assert_eq!(read_bounded(&path).unwrap(), b"fixture replacement payload");
    powershell("replaced", &path, ASSERT_PRIVATE);
    assert_eq!(fs::read_dir(&directory.0).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn symlink_leaves_and_ancestors_cannot_redirect_reads_or_writes() {
    use std::os::unix::fs::symlink;
    let directory = TestDirectory::new();
    let real = directory.0.join("real");
    fs::create_dir(&real).unwrap();
    let original = real.join("original");
    fs::write(&original, b"keep fixture unchanged").unwrap();
    let leaf = directory.0.join("leaf");
    symlink(&original, &leaf).unwrap();
    assert_eq!(read_bounded(&leaf), Err(VaultError::Io));
    assert_eq!(
        write_private(&leaf, b"replacement", true),
        Err(VaultError::Io)
    );
    let alias = directory.0.join("alias");
    symlink(&real, &alias).unwrap();
    assert_eq!(read_bounded(&alias.join("original")), Err(VaultError::Io));
    assert_eq!(
        write_private(&alias.join("new"), b"replacement", false),
        Err(VaultError::Io)
    );
    assert_eq!(fs::read(&original).unwrap(), b"keep fixture unchanged");
    assert!(!real.join("new").exists());
}

#[test]
fn surge_private_export_keeps_bundled_template_clipboard_and_derived_clients_key_free() {
    use template::surge_api as api;
    let pw = documented_sample_password(include_str!("../../../../docs/TEMPLATES.md"));
    let vault =
        template::unlock_for_display(include_bytes!("../../assets/templates.vault"), pw).unwrap();
    let surge = vault
        .library()
        .templates
        .iter()
        .find(|v| v.client == Client::Surge)
        .unwrap();
    let subscriptions = template::subscription_slots(surge)
        .into_iter()
        .map(|k| (k, "https://example.invalid/subscription".to_owned()))
        .collect();
    let plain = template::render(surge, &subscriptions).unwrap();
    assert!(api::inspect(&plain) == api::Source::Clean);
    let key = api::generate().unwrap();
    let device = api::render(&plain, Some(&key), false).unwrap();
    assert!(device.contains(key.as_str()) && !plain.contains(key.as_str()));
    assert!(api::render(&device, None, false).unwrap() == plain);
    assert!(
        vault
            .library()
            .templates
            .iter()
            .all(|v| !v.content.contains(key.as_str()))
    );
    assert!(template::render(surge, &subscriptions).unwrap() == plain);
    let private = Template {
        client: Client::Surge,
        name: "Synthetic".into(),
        content: device.to_string(),
    };
    assert!(template::project_surge_profiles(&private).is_err());
    let public = template::sanitize(&private).unwrap();
    assert!(!api::contains_api(&public.content) && !public.content.contains(key.as_str()));
    let d = TestDirectory::new();
    let path = d.0.join("Device.conf");
    write_private(&path, device.as_bytes(), false).unwrap();
    assert!(fs::read(&path).unwrap() == device.as_bytes());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o077, 0);
    }
}
