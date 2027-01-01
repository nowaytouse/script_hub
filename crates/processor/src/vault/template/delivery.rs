//! A single rendering and validation path for the preview, clipboard and disk.
//! No vault, network or running Surge configuration is consulted by a render.
#[cfg(target_os = "macos")]
pub(crate) mod exchange;
pub(crate) mod profile;

use super::{Client, Template, surge_api};
use std::collections::BTreeMap;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

type Text = Zeroizing<String>;
const MAX: usize = crate::vault::MAX_TEMPLATE_BYTES;

#[derive(Zeroize, ZeroizeOnDrop)]
pub(crate) struct Group {
    pub name: String,
    pub secondary: bool,
    pub address: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Invalid {
    Missing(usize),
    Address(usize),
    Name(usize),
    Password,
    Template,
    Test(usize),
    Hosts,
    Certificate,
    Mt,
    Open,
    Managed,
    Migrate,
    RemoveReference,
    RemoveExternal,
    RemoveLinked,
    RemoveFinal,
    RemoveMixed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Origin {
    Template,
    Local,
    Migration { mcp: bool },
}

pub(crate) struct Prepared {
    client: Client,
    profile: Text,
    pub subscriptions: usize,
    pub bytes: usize,
    pub details: profile::Summary,
    pub removal: profile::RemovalSummary,
    origin: Origin,
    key_length: Option<usize>,
}

impl Prepared {
    pub fn unchanged(&self, original: &profile::Local, key: Option<&str>) -> bool {
        self.origin == Origin::Local
            && self.profile.as_str() == original.original.content
            && key == original.key.as_deref().map(String::as_str)
    }

    pub fn output(&self, key: Option<&str>) -> Result<Text, Invalid> {
        if key.map(str::len) != self.key_length {
            return Err(Invalid::Password);
        }
        if self.client != Client::Surge {
            return Ok(self.profile.clone());
        }
        if self.origin == Origin::Local {
            return profile::local_api(&self.profile, key);
        }
        let mcp = matches!(self.origin, Origin::Migration { mcp: true });
        surge_api::render_with_mcp(&self.profile, key, surge_api::DEFAULT_TLS, mcp)
            .map_err(|_| Invalid::Password)
    }
}

// A shared address still occupies both template slots.
pub(crate) fn added_slot(base_count: usize, extra_index: usize) -> usize {
    base_count + extra_index
}

pub(crate) struct Draft {
    pub template: Template,
    pub urls: Vec<Text>,
    pub additions: Vec<Group>,
    pub removed_imports: Vec<usize>,
    pub windows_dns: bool,
    pub key_length: Option<usize>,
    pub edits: Option<profile::Fields>,
    pub origin: Origin,
}

impl Draft {
    pub fn prepare(self) -> Result<Prepared, Invalid> {
        let Self {
            mut template,
            urls,
            additions,
            removed_imports,
            windows_dns,
            key_length,
            edits,
            origin,
        } = self;
        let client = template.client;
        let dynamic = matches!(client, Client::Surge | Client::FlClash);
        if (client != Client::Surge
            && (origin != Origin::Template || key_length.is_some() || edits.is_some()))
            || (client != Client::FlClash && windows_dns)
            || (!dynamic && (!urls.is_empty() || !additions.is_empty()))
            || (!removed_imports.is_empty()
                && (client != Client::Surge
                    || origin == Origin::Template
                    || removed_imports.len() >= urls.len()
                    || removed_imports.iter().any(|&i| i >= urls.len())
                    || removed_imports
                        .iter()
                        .collect::<std::collections::BTreeSet<_>>()
                        .len()
                        != removed_imports.len()))
            || additions.len() + urls.len() > crate::vault::MAX_TEMPLATES
        {
            return Err(Invalid::Template);
        }
        let mut slots = BTreeMap::new();
        let mut removal = profile::RemovalSummary::default();
        if dynamic {
            let addresses = || {
                urls.iter()
                    .map(|s| s.as_str())
                    .chain(additions.iter().map(|a| a.address.as_str()))
            };
            for (i, value) in addresses().enumerate() {
                if removed_imports.contains(&i) {
                    continue;
                }
                if value.is_empty() {
                    return Err(Invalid::Missing(i));
                }
                super::validate_subscription_url(value).map_err(|_| Invalid::Address(i))?;
            }
            for (i, group) in additions.iter().enumerate() {
                let source = if group.secondary {
                    "SUBSCRIPTION_2"
                } else {
                    "SUBSCRIPTION_1"
                };
                template = super::add_subscription_group(&template, source, &group.name)
                    .map_err(|_| Invalid::Name(added_slot(urls.len(), i)))?;
            }
            // Keep original slot identities when removal leaves gaps. Additions are cloned
            // before removal so a replacement can inherit the original routing family.
            if !removed_imports.is_empty() {
                (template, removal) = profile::remove_imported(&template, &removed_imports)?;
            }
            // Bind by actual slot even where YAML sorts subscription_10 before subscription_2.
            for (i, value) in addresses().enumerate() {
                if !removed_imports.contains(&i) {
                    slots.insert(format!("SUBSCRIPTION_{}", i + 1), value.to_owned());
                }
            }
        }
        let result = if windows_dns {
            super::render_flclash_windows_dns(&template, &slots)
        } else {
            super::render(&template, &slots)
        };
        slots.values_mut().for_each(Zeroize::zeroize);
        let mut profile = result.map_err(|_| Invalid::Template)?;
        let mut details = profile::Summary::default();
        if client == Client::Surge {
            if origin != Origin::Local && surge_api::inspect(&profile) != surge_api::Source::Clean {
                return Err(Invalid::Template);
            }
            if key_length.is_some_and(|n| !(1..=64).contains(&n)) {
                return Err(Invalid::Password);
            }
            if let Some(fields) = edits {
                (profile, details) = profile::apply(&profile, &fields)?;
            }
        }
        let mut result = Prepared {
            client,
            profile,
            subscriptions: slots.len(),
            bytes: 0,
            key_length,
            details,
            removal,
            origin,
        };
        let mask = key_length.map(|n| "x".repeat(n));
        result.bytes = result.output(mask.as_deref())?.len();
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn prepare(
        template: Template,
        a: Text,
        b: Text,
        additions: Vec<Group>,
        windows_dns: bool,
        key_length: Option<usize>,
    ) -> Result<Prepared, Invalid> {
        let urls = if matches!(template.client, Client::Surge | Client::FlClash) {
            vec![a, b]
        } else {
            vec![]
        };
        let edits = (template.client == Client::Surge)
            .then(|| profile::settings(&template.content).unwrap().0);
        Draft {
            template,
            urls,
            additions,
            removed_imports: vec![],
            windows_dns,
            key_length,
            edits,
            origin: Origin::Template,
        }
        .prepare()
    }
    use crate::vault::tests::documented_sample_password;
    fn base(client: Client) -> Template {
        let pw = documented_sample_password(include_str!("../../../../../docs/TEMPLATES.md"));
        let mut vault =
            super::super::unlock_for_display(include_bytes!("../../../assets/templates.vault"), pw)
                .unwrap();
        let list = &mut vault.library_mut().templates;
        list.remove(list.iter().position(|t| t.client == client).unwrap())
    }
    fn url(i: usize) -> Zeroizing<String> {
        Zeroizing::new(format!("https://example.invalid/nodes/{i:02}?fixture=1"))
    }
    fn group(i: usize) -> Group {
        Group {
            name: format!("Extra {i}"),
            secondary: i % 2 == 1,
            address: url(i).to_string(),
        }
    }
    fn must<T>(r: Result<T, Invalid>) -> T {
        r.unwrap_or_else(|_| panic!("fixture rejected"))
    }

    #[test]
    fn copying_and_saving_only_apply_the_explicit_template_fields() {
        let surge = base(Client::Surge);
        let normal = super::super::render(
            &surge,
            &BTreeMap::from([
                ("SUBSCRIPTION_1".into(), url(0).to_string()),
                ("SUBSCRIPTION_2".into(), url(1).to_string()),
            ]),
        )
        .unwrap();
        let key = surge_api::generate().unwrap();
        let draft = must(prepare(
            surge,
            url(0),
            url(1),
            vec![],
            false,
            Some(key.len()),
        ));
        assert!(!draft.profile.contains(key.as_str()));
        assert!(draft.output(None).is_err());
        let copy = must(draft.output(Some(&key)));
        assert!(copy.len() == draft.bytes && copy == must(draft.output(Some(&key))));
        assert!(copy.contains(&format!("http-api = {}@127.0.0.1:6171", key.as_str())));
        assert_eq!(key.len(), 64);
        assert!(copy.contains("http-api-tls = true"));
        assert!(copy.contains("http-api-web-dashboard = false"));
        assert!(copy.contains("http-api-mcp = false"));
        assert!(surge_api::render(&copy, None, false).unwrap() == normal);
        assert!(
            !copy.contains("HubRules") && !copy.contains("PROMAX") && !copy.contains("SCRIPT,")
        );
        let off = must(prepare(
            base(Client::Surge),
            url(0),
            url(1),
            vec![],
            false,
            None,
        ));
        assert!(must(off.output(None)) == normal);
    }

    #[test]
    fn added_groups_follow_their_own_urls_after_removal_and_past_ten_slots() {
        for client in [Client::Surge, Client::FlClash] {
            let mut items = (2..12).map(group).collect::<Vec<_>>();
            items.remove(3);
            let data = must(prepare(
                base(client),
                url(0),
                url(1),
                items,
                client == Client::FlClash,
                None,
            ));
            assert_eq!(data.subscriptions, 11);
            let output = must(data.output(None));
            assert!(!output.contains("Extra 5") && !output.contains(url(5).as_str()));
            assert!(!output.contains("{{SUBSCRIPTION_") && !output.contains("http-api ="));
            let yaml = if client == Client::FlClash {
                Some(serde_saphyr::from_str::<serde_json::Value>(&output).unwrap())
            } else {
                None
            };
            for i in (2..12).filter(|i| *i != 5) {
                let label = format!("Extra {i}");
                let address = url(i);
                assert_eq!(output.matches(address.as_str()).count(), 1);
                if let Some(y) = &yaml {
                    let g = y["proxy-groups"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|g| g["name"] == label)
                        .unwrap();
                    let id = g["use"][0].as_str().unwrap();
                    assert!(y["proxy-providers"][id]["url"] == address.as_str());
                    assert!(y["proxy-groups"].as_array().unwrap().iter().any(|g| {
                        g["use"]
                            .as_array()
                            .is_some_and(|list| list.len() > 1 && list.iter().any(|x| x == id))
                    }));
                } else {
                    assert!(
                        output.lines().any(|s| s.starts_with(&format!("{label} = "))
                            && s.contains(address.as_str()))
                    );
                    assert!(
                        output
                            .lines()
                            .any(|s| s.contains("include-other-group=") && s.contains(&label))
                    );
                }
            }
        }
    }

    #[test]
    fn group_errors_follow_visible_slots_with_shared_addresses_and_undo() {
        for count in [1, 2, 4] {
            let prepare_groups = |additions| {
                let mut content = String::from("[General]\n[Proxy Group]\n");
                for i in 1..=count {
                    content.push_str(&format!(
                        "Base{i} = smart, policy-path={{{{SUBSCRIPTION_{i}}}}}\n"
                    ));
                }
                content.push_str(
                    "Main = select, include-other-group=\"Base1\"\n[Rule]\nFINAL,DIRECT\n",
                );
                Draft {
                    template: Template {
                        client: Client::Surge,
                        name: "Synthetic".into(),
                        content,
                    },
                    urls: vec![url(0); count],
                    additions,
                    removed_imports: vec![],
                    windows_dns: false,
                    key_length: None,
                    edits: None,
                    origin: Origin::Local,
                }
                .prepare()
            };
            let mut rows = vec![group(2), group(2)];
            assert!(
                matches!(prepare_groups(vec![group(2), group(2)]), Err(Invalid::Name(i)) if i == count + 1)
            );
            let removed = rows.remove(0);
            assert_eq!(must(prepare_groups(rows)).subscriptions, count + 1);
            let mut restored = vec![group(2)];
            restored.insert(0, removed);
            assert!(matches!(prepare_groups(restored), Err(Invalid::Name(i)) if i == count + 1));
            let mut renamed = group(2);
            renamed.name = "Renamed".into();
            let output = must(must(prepare_groups(vec![group(2), renamed])).output(None));
            assert!(
                output
                    .lines()
                    .any(|s| s.starts_with("Renamed = ") && s.contains(url(2).as_str()))
            );
            assert_eq!(output.matches(url(0).as_str()).count(), count);
        }
    }

    #[test]
    fn reject_missing_duplicate_and_malformed_input_without_leaking_any_draft() {
        assert!(matches!(
            prepare(
                base(Client::Surge),
                url(0),
                url(1),
                vec![group(2), group(2)],
                false,
                None
            ),
            Err(Invalid::Name(3))
        ));
        let mut bad = group(3);
        bad.address.push_str("\n[MITM]");
        assert!(matches!(
            prepare(base(Client::Surge), url(0), url(1), vec![bad], false, None),
            Err(Invalid::Address(2))
        ));
        assert!(matches!(
            prepare(
                base(Client::Surge),
                url(0),
                Zeroizing::default(),
                vec![],
                false,
                None
            ),
            Err(Invalid::Missing(1))
        ));
        let draft = must(prepare(
            base(Client::Surge),
            url(0),
            url(0),
            vec![group(3)],
            false,
            Some(1),
        ));
        assert_eq!(
            must(draft.output(Some("x")))
                .matches(url(0).as_str())
                .count(),
            2
        );
        for client in [Client::Shadowrocket, Client::SingBox] {
            let frozen = must(prepare(
                base(client),
                Zeroizing::default(),
                Zeroizing::default(),
                vec![],
                false,
                None,
            ));
            assert!(frozen.output(Some("x")).is_err());
            assert!(must(frozen.output(None)).as_str() == base(client).content);
        }
    }
}
