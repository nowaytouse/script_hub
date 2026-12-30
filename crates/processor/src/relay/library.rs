//! Private, offline subscription workspace.
use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use super::{
    export::OutputFormat,
    model::{self, editor::Options},
};

const MAX_CACHE: usize = 4 * 1024 * 1024;
const MAX_DOCUMENT: usize = 8 * 1024 * 1024;
const MEMBER_NAME_SEPARATOR: &str = ": ";
pub const MAX_SUBSCRIPTIONS: usize = 256;
pub const MAX_COLLECTIONS: usize = 128;

#[derive(Clone, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
#[serde(deny_unknown_fields)]
pub struct Workspace {
    pub version: u8,
    pub next_id: u64,
    pub subscriptions: Vec<Entry>,
    pub collections: Vec<Collection>,
}

#[derive(Clone, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub id: u64,
    pub name: String,
    pub source: String,
    pub source_file: String,
    pub content: String,
    pub processing: Options,
    #[serde(default, skip_serializing_if = "PublishSettings::is_default")]
    pub publish: PublishSettings,
}

impl Entry {
    fn script_source_kind(&self) -> &'static str {
        super::input::script_source_kind(self.source.trim(), &self.source_file)
    }
}

#[derive(Clone, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
#[serde(deny_unknown_fields)]
pub struct Collection {
    pub id: u64,
    pub name: String,
    pub members: Vec<u64>,
    pub processing: Options,
    #[serde(default, skip_serializing_if = "PublishSettings::is_default")]
    pub publish: PublishSettings,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
#[serde(deny_unknown_fields)]
pub struct PublishSettings {
    pub output: String,
    pub output_file: String,
    #[serde(default, skip_serializing_if = "OutputFormat::is_original")]
    #[zeroize(skip)]
    pub format: OutputFormat,
    pub title: String,
    pub interval_minutes: u64,
}

impl Default for PublishSettings {
    fn default() -> Self {
        let config = super::RelayConfig::default();
        Self {
            output: config.output,
            output_file: config.output_file,
            format: config.output_format,
            title: config.title,
            interval_minutes: super::schedule::DEFAULT_INTERVAL.as_secs() / 60,
        }
    }
}

impl PublishSettings {
    fn is_default(&self) -> bool {
        self == &Self::default()
    }

    pub fn validate(&self) -> Result<(), Error> {
        let seconds = self
            .interval_minutes
            .checked_mul(60)
            .ok_or(Error::Invalid)?;
        if !(super::schedule::MIN_INTERVAL.as_secs()..=super::schedule::MAX_INTERVAL.as_secs())
            .contains(&seconds)
            || self.output.len() > 8192
            || self.output.chars().any(char::is_control)
            || super::gist::validate_filename(&self.output_file).is_err()
            || super::gist::validate_name(&self.title).is_err()
            || (!self.output.trim().is_empty()
                && super::gist::GistFile::parse(self.output.trim(), &self.output_file).is_err())
        {
            return Err(Error::Invalid);
        }
        Ok(())
    }

    fn aliases_source(&self, entry: &Entry) -> bool {
        if self.output.trim().is_empty() || entry.source.trim().is_empty() {
            return false;
        }
        matches!(
            (super::gist::GistFile::parse(self.output.trim(), &self.output_file),
             super::input::target(entry.source.trim(), &entry.source_file)),
            (Ok(output), Ok(super::input::Target::Gist(source))) if output.id == source.id
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Invalid,
    TooLarge,
    NotFound,
    Referenced,
    Unsupported,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Invalid => "Invalid workspace",
            Self::TooLarge => "Workspace is too large",
            Self::NotFound => "Item not found",
            Self::Referenced => "Item is referenced by a collection",
            Self::Unsupported => "Collection cannot be merged safely",
        })
    }
}
impl std::error::Error for Error {}

impl Default for Workspace {
    fn default() -> Self {
        Self {
            version: 1,
            next_id: 1,
            subscriptions: Vec::new(),
            collections: Vec::new(),
        }
    }
}

// JSON values contain subscription credentials and must not survive error paths.
struct PrivateJson(serde_json::Value);
impl Drop for PrivateJson {
    fn drop(&mut self) {
        fn wipe(value: &mut serde_json::Value) {
            match value {
                serde_json::Value::String(s) => s.zeroize(),
                serde_json::Value::Array(a) => a.iter_mut().for_each(wipe),
                serde_json::Value::Object(o) => {
                    for (mut key, mut value) in std::mem::take(o) {
                        key.zeroize();
                        wipe(&mut value);
                    }
                }
                _ => {}
            }
        }
        wipe(&mut self.0);
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 512 && !name.chars().any(char::is_control)
}

pub(super) fn collection_member_name(merged_name: &str) -> Option<&str> {
    let (index, name) = merged_name.split_once(MEMBER_NAME_SEPARATOR)?;
    (!index.starts_with('0')
        && index.bytes().all(|b| b.is_ascii_digit())
        && index
            .parse::<usize>()
            .is_ok_and(|index| (1..=MAX_SUBSCRIPTIONS).contains(&index))
        && !name.is_empty())
    .then_some(name)
}

/// A node in one immutable workspace snapshot. Only the entry ID survives
/// a cache refresh. Never persist the source index as a node identifier.
#[derive(Clone, Copy, PartialEq, Eq, Zeroize)]
pub struct NodeOrigin {
    pub entry_id: u64,
    pub source_index: usize,
}

/// Positional side table for the merged content. It is never serialized.
pub struct Merged<'a> {
    snapshot: &'a Workspace,
    pub content: Zeroizing<String>,
    origins: Zeroizing<Vec<NodeOrigin>>,
}

fn checked_order(order: &[usize], size: usize) -> Result<(), Error> {
    if order.len() > size {
        return Err(Error::Invalid);
    }
    let mut seen = vec![false; size];
    for &index in order {
        if index >= size || std::mem::replace(&mut seen[index], true) {
            return Err(Error::Invalid);
        }
    }
    Ok(())
}

impl Merged<'_> {
    /// Restoring a library can reuse every ID and byte. Only this exact
    /// borrowed instance can supply a current projection.
    pub fn origins_for(&self, workspace: &Workspace) -> Result<&[NodeOrigin], Error> {
        if !std::ptr::eq(workspace, self.snapshot) {
            return Err(Error::Invalid);
        }
        Ok(&self.origins)
    }

    /// Project through subsequent collection edits and cleanup, in order.
    /// Each retained list indexes the previous stage, not the original input.
    pub fn project(
        &self,
        workspace: &Workspace,
        stages: &[&[usize]],
    ) -> Result<Zeroizing<Vec<NodeOrigin>>, Error> {
        let mut current = Zeroizing::new(self.origins_for(workspace)?.to_vec());
        for stage in stages {
            checked_order(stage, current.len())?;
            let mut next = Zeroizing::new(Vec::with_capacity(stage.len()));
            for &index in *stage {
                next.push(current[index]);
            }
            current = next;
        }
        Ok(current)
    }
}

impl Workspace {
    pub fn validate(&self) -> Result<(), Error> {
        if self.version != 1 || self.next_id == 0 {
            return Err(Error::Invalid);
        }
        if self.subscriptions.len() > MAX_SUBSCRIPTIONS || self.collections.len() > MAX_COLLECTIONS
        {
            return Err(Error::TooLarge);
        }
        let mut ids = HashSet::new();
        let mut names = HashSet::new();
        let mut bytes = 0usize;
        for entry in &self.subscriptions {
            if entry.id == 0
                || entry.id >= self.next_id
                || !ids.insert(entry.id)
                || !valid_name(&entry.name)
                || !names.insert(&entry.name)
                || entry.source.len() > 8192
                || entry.source_file.len() > 512
                || entry.source.chars().any(char::is_control)
                || entry.source_file.chars().any(char::is_control)
            {
                return Err(Error::Invalid);
            }
            if (!entry.source.trim().is_empty()
                && super::input::target(entry.source.trim(), &entry.source_file).is_err())
                || model::pipeline::validate(&entry.processing.pipeline).is_err()
                || entry.publish.validate().is_err()
                || entry.publish.aliases_source(entry)
            {
                return Err(Error::Invalid);
            }
            bytes = bytes
                .checked_add(entry.content.len())
                .ok_or(Error::TooLarge)?;
        }
        if bytes > MAX_CACHE {
            return Err(Error::TooLarge);
        }
        let entry_ids = ids.clone();
        names.clear();
        for collection in &self.collections {
            if collection.id == 0
                || collection.id >= self.next_id
                || !ids.insert(collection.id)
                || !valid_name(&collection.name)
                || !names.insert(&collection.name)
                || model::pipeline::validate(&collection.processing.pipeline).is_err()
                || collection.publish.validate().is_err()
            {
                return Err(Error::Invalid);
            }
            let mut members = HashSet::new();
            if collection
                .members
                .iter()
                .any(|id| !entry_ids.contains(id) || !members.insert(id))
            {
                return Err(Error::Invalid);
            }
            if collection.members.iter().any(|id| {
                self.subscriptions
                    .iter()
                    .any(|entry| entry.id == *id && collection.publish.aliases_source(entry))
            }) {
                return Err(Error::Invalid);
            }
        }
        Ok(())
    }

    pub fn encode(&self) -> Result<Zeroizing<Vec<u8>>, Error> {
        self.validate()?;
        let mut bytes = Zeroizing::new(Vec::new());
        serde_json::to_writer(&mut *bytes, self).map_err(|_| Error::Invalid)?;
        if bytes.len() > MAX_DOCUMENT {
            return Err(Error::TooLarge);
        }
        Ok(bytes)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() > MAX_DOCUMENT {
            return Err(Error::TooLarge);
        }
        let value = PrivateJson(
            serde_json::from_slice::<model::UniqueValue>(bytes)
                .map_err(|_| Error::Invalid)?
                .0,
        );
        drop(value);
        let workspace: Self = serde_json::from_slice(bytes).map_err(|_| Error::Invalid)?;
        workspace.validate()?;
        Ok(workspace)
    }

    fn change(&mut self, f: impl FnOnce(&mut Self) -> Result<(), Error>) -> Result<(), Error> {
        let mut candidate = self.clone();
        f(&mut candidate)?;
        candidate.validate()?;
        *self = candidate;
        Ok(())
    }

    pub fn add_entry(&mut self, mut entry: Entry) -> Result<u64, Error> {
        let id = self.next_id;
        self.change(|w| {
            entry.id = id;
            w.next_id = id.checked_add(1).ok_or(Error::Invalid)?;
            w.subscriptions.push(entry);
            Ok(())
        })?;
        Ok(id)
    }
    pub fn update_entry(&mut self, entry: Entry) -> Result<(), Error> {
        self.change(|w| {
            let existing = w
                .subscriptions
                .iter()
                .find(|item| item.id == entry.id)
                .ok_or(Error::NotFound)?;
            if w.collections
                .iter()
                .any(|c| c.members.contains(&entry.id) && !c.processing.nodes.is_empty())
            {
                let mut old = Zeroizing::new(Vec::new());
                let mut new = Zeroizing::new(Vec::new());
                serde_json::to_writer(&mut *old, &existing.processing)
                    .map_err(|_| Error::Invalid)?;
                serde_json::to_writer(&mut *new, &entry.processing).map_err(|_| Error::Invalid)?;
                // Member scripts can change which nodes occupy a collection position.
                let changed_script_context =
                    model::pipeline::has_script(&existing.processing.pipeline)
                        && (existing.script_source_kind() != entry.script_source_kind()
                            || (existing.name != entry.name
                                && super::RelayConfig::script_source_label(&existing.name)
                                    != super::RelayConfig::script_source_label(&entry.name)));
                if existing.content != entry.content || *old != *new || changed_script_context {
                    return Err(Error::Referenced);
                }
            }
            let slot = w
                .subscriptions
                .iter_mut()
                .find(|item| item.id == entry.id)
                .ok_or(Error::NotFound)?;
            *slot = entry;
            Ok(())
        })
    }
    pub fn remove_entry(&mut self, id: u64) -> Result<(), Error> {
        self.change(|w| {
            if w.collections.iter().any(|c| c.members.contains(&id)) {
                return Err(Error::Referenced);
            }
            let index = w
                .subscriptions
                .iter()
                .position(|e| e.id == id)
                .ok_or(Error::NotFound)?;
            w.subscriptions.remove(index);
            Ok(())
        })
    }
    pub fn add_collection(&mut self, mut collection: Collection) -> Result<u64, Error> {
        let id = self.next_id;
        self.change(|w| {
            collection.id = id;
            w.next_id = id.checked_add(1).ok_or(Error::Invalid)?;
            w.collections.push(collection);
            Ok(())
        })?;
        Ok(id)
    }
    pub fn update_collection(&mut self, collection: Collection) -> Result<(), Error> {
        self.change(|w| {
            let slot = w
                .collections
                .iter_mut()
                .find(|item| item.id == collection.id)
                .ok_or(Error::NotFound)?;
            if slot.members != collection.members && !collection.processing.nodes.is_empty() {
                return Err(Error::Referenced);
            }
            *slot = collection;
            Ok(())
        })
    }
    pub fn remove_collection(&mut self, id: u64) -> Result<(), Error> {
        self.change(|w| {
            let index = w
                .collections
                .iter()
                .position(|c| c.id == id)
                .ok_or(Error::NotFound)?;
            w.collections.remove(index);
            Ok(())
        })
    }

    pub fn merge(&self, id: u64) -> Result<Zeroizing<String>, Error> {
        Ok(self.merge_with_origins(id)?.content)
    }

    pub fn merge_with_origins(&self, id: u64) -> Result<Merged<'_>, Error> {
        self.validate()?;
        let mut origins = Zeroizing::new(Vec::new());
        let collection = self
            .collections
            .iter()
            .find(|c| c.id == id)
            .ok_or(Error::NotFound)?;
        if collection.members.is_empty() {
            return Err(Error::Invalid);
        }
        let mut output = Zeroizing::new(vec![b'[']);
        let mut first = true;
        for (member_index, id) in collection.members.iter().enumerate() {
            let entry = self
                .subscriptions
                .iter()
                .find(|e| e.id == *id)
                .ok_or(Error::Invalid)?;
            if entry.processing.pipeline.iter().any(|s| {
                s.enabled
                    && matches!(
                        &s.operation,
                        model::pipeline::Operation::ResolveDomain { .. }
                    )
            }) {
                return Err(Error::Unsupported);
            }
            let sub = model::Subscription::parse(&entry.content).map_err(|_| Error::Unsupported)?;
            let health = vec![model::Health::Unknown; sub.nodes().len()];
            let rendered = sub
                .render_processed_for(
                    &health,
                    &model::EnhanceOptions {
                        rename: false,
                        sort: false,
                    },
                    &entry.processing,
                    super::export::OutputFormat::SingBox,
                    None,
                    &model::script::SourceContext {
                        kind: entry.script_source_kind(),
                        label: super::RelayConfig::script_source_label(&entry.name),
                        member_index: Some(member_index + 1),
                    },
                )
                .map_err(|_| Error::Unsupported)?;
            if rendered.retained.is_empty() {
                continue;
            }
            let processed =
                model::Subscription::parse(&rendered.content).map_err(|_| Error::Unsupported)?;
            let source_indices = rendered.retained;
            checked_order(&source_indices, sub.nodes().len())?;
            if source_indices.len() != processed.nodes().len() {
                return Err(Error::Unsupported);
            }
            let mut namespaced = Options::default();
            for (index, node) in processed.nodes().iter().enumerate() {
                let name = format!("{}{MEMBER_NAME_SEPARATOR}{}", member_index + 1, node.name());
                if !valid_name(&name) {
                    return Err(Error::Unsupported);
                }
                namespaced.nodes.push(model::editor::NodeEdit {
                    index,
                    included: true,
                    name: Some(name),
                });
            }
            let health = vec![model::Health::Unknown; processed.nodes().len()];
            let rendered = processed
                .render_processed(
                    &health,
                    &model::EnhanceOptions {
                        rename: false,
                        sort: false,
                    },
                    &namespaced,
                )
                .map_err(|_| Error::Unsupported)?;
            let processed =
                model::Subscription::parse(&rendered.content).map_err(|_| Error::Unsupported)?;
            if rendered.retained.len() != processed.nodes().len() {
                return Err(Error::Unsupported);
            }
            checked_order(&rendered.retained, source_indices.len())?;
            for (node, index) in processed.nodes().iter().zip(rendered.retained) {
                let source_index = source_indices[index];
                origins.push(NodeOrigin {
                    entry_id: entry.id,
                    source_index,
                });
                let mut bytes = Zeroizing::new(Vec::new());
                node.write_export_sing_box(&mut bytes)
                    .map_err(|_| Error::Unsupported)?;
                if output
                    .len()
                    .checked_add(bytes.len())
                    .and_then(|n| n.checked_add(2))
                    .is_none_or(|n| n > MAX_CACHE)
                {
                    return Err(Error::TooLarge);
                }
                if !first {
                    output.push(b',');
                }
                first = false;
                output.extend_from_slice(&bytes);
            }
        }
        if first {
            return Err(Error::Invalid);
        }
        output.push(b']');
        let text = String::from_utf8(std::mem::take(&mut *output)).map_err(|_| Error::Invalid)?;
        Ok(Merged {
            snapshot: self,
            content: Zeroizing::new(text),
            origins,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, content: &str) -> Entry {
        Entry {
            id: 0,
            name: name.into(),
            source: String::new(),
            source_file: String::new(),
            content: content.into(),
            processing: Options::default(),
            publish: PublishSettings::default(),
        }
    }

    fn collection(members: Vec<u64>) -> Collection {
        Collection {
            id: 0,
            name: "group".into(),
            members,
            processing: Options::default(),
            publish: PublishSettings::default(),
        }
    }

    const NODE: &str =
        r#"[{"type":"socks","tag":"same","server":"example.com","server_port":1080}]"#;

    #[test]
    fn legacy_publish_defaults_and_custom_settings_roundtrip() {
        let mut w = Workspace::default();
        let id = w.add_entry(entry("one", NODE)).unwrap();
        w.add_collection(collection(vec![id])).unwrap();
        let legacy = w.encode().unwrap();
        assert!(
            !std::str::from_utf8(&legacy)
                .unwrap()
                .contains("\"publish\"")
        );
        let mut restored = Workspace::decode(&legacy).unwrap();
        assert!(restored.subscriptions[0].publish.is_default());
        assert!(restored.collections[0].publish.is_default());
        restored.subscriptions[0].publish.interval_minutes = 2;
        restored.collections[0].publish.title = "Custom".into();
        let restored = Workspace::decode(&restored.encode().unwrap()).unwrap();
        assert_eq!(restored.subscriptions[0].publish.interval_minutes, 2);
        assert_eq!(restored.collections[0].publish.title, "Custom");
        assert!(serde_json::from_str::<PublishSettings>(
            r#"{"output":"","output_file":"nodes.list","title":"x","interval_minutes":60,"token":"secret"}"#
        )
        .is_err());
    }

    #[test]
    fn publish_settings_validate_and_reject_source_aliases() {
        let mut w = Workspace::default();
        let mut e = entry("one", NODE);
        e.source = "0123456789abcdef0123456789abcdef".into();
        let id = w.add_entry(e).unwrap();
        w.add_collection(collection(vec![id])).unwrap();
        for interval in [0, 10081, u64::MAX] {
            w.subscriptions[0].publish.interval_minutes = interval;
            assert_eq!(w.validate(), Err(Error::Invalid));
        }
        w.subscriptions[0].publish.interval_minutes = 60;
        w.subscriptions[0].publish.output_file = "../bad".into();
        assert_eq!(w.validate(), Err(Error::Invalid));
        w.subscriptions[0].publish.output_file = "nodes.list".into();
        w.subscriptions[0].publish.output = "invalid".into();
        assert_eq!(w.validate(), Err(Error::Invalid));
        w.subscriptions[0].publish.output = w.subscriptions[0].source.clone();
        assert_eq!(w.validate(), Err(Error::Invalid));
        w.subscriptions[0].publish.output.clear();
        w.collections[0].publish.output = w.subscriptions[0].source.clone();
        assert_eq!(w.validate(), Err(Error::Invalid));
        w.collections[0].publish.output.clear();
        w.collections[0].publish.title = "bad\nname".into();
        assert_eq!(w.validate(), Err(Error::Invalid));
    }

    #[test]
    fn roundtrip_rejects_duplicate_keys() {
        let mut w = Workspace::default();
        w.add_entry(entry("one", NODE)).unwrap();
        let encoded = w.encode().unwrap();
        let restored = Workspace::decode(&encoded).unwrap();
        assert_eq!(restored.subscriptions[0].content, NODE);
        assert!(matches!(
            Workspace::decode(
                br#"{"version":1,"version":1,"next_id":1,"subscriptions":[],"collections":[]}"#
            ),
            Err(Error::Invalid)
        ));
    }

    #[test]
    fn publishing_format_is_persisted_and_old_settings_default_to_original() {
        let old = br#"{"output":"","output_file":"nodes.list","title":"Saved relay","interval_minutes":60}"#;
        let legacy: PublishSettings = serde_json::from_slice(old).unwrap();
        assert_eq!(legacy.format, OutputFormat::Original);
        let mut workspace = Workspace::default();
        let mut item = entry("one", NODE);
        item.publish.format = OutputFormat::SingBox;
        workspace.add_entry(item).unwrap();
        let encoded = workspace.encode().unwrap();
        assert!(
            std::str::from_utf8(&encoded)
                .unwrap()
                .contains(r#""format":"sing-box""#)
        );
        let restored = Workspace::decode(&encoded).unwrap();
        assert_eq!(
            restored.subscriptions[0].publish.format,
            OutputFormat::SingBox
        );
    }

    #[test]
    fn referenced_delete_is_atomic() {
        let mut w = Workspace::default();
        let id = w.add_entry(entry("one", NODE)).unwrap();
        w.add_collection(collection(vec![id])).unwrap();
        assert_eq!(w.remove_entry(id), Err(Error::Referenced));
        assert_eq!(w.subscriptions.len(), 1);
    }

    #[test]
    fn referenced_index_edits_reject_changed_member_content_and_processing() {
        let mut w = Workspace::default();
        let id = w.add_entry(entry("one", NODE)).unwrap();
        let mut group = collection(vec![id]);
        group.processing.nodes.push(model::editor::NodeEdit {
            index: 0,
            included: false,
            name: None,
        });
        w.add_collection(group).unwrap();
        let mut changed = w.subscriptions[0].clone();
        changed.content.push(' ');
        assert_eq!(w.update_entry(changed), Err(Error::Referenced));
        let mut changed = w.subscriptions[0].clone();
        changed.processing.include = "test".into();
        assert_eq!(w.update_entry(changed), Err(Error::Referenced));
        assert_eq!(w.subscriptions[0].content, NODE);
        assert!(w.subscriptions[0].processing.include.is_empty());
        let mut renamed = w.subscriptions[0].clone();
        renamed.name = "renamed".into();
        assert!(w.update_entry(renamed).is_ok());
    }

    #[test]
    fn referenced_index_edits_reject_changes_to_member_script_context() {
        let mut workspace = Workspace::default();
        let mut member = entry("first", NODE);
        member.processing.pipeline.push(model::pipeline::Step {
            id: 1,
            enabled: true,
            operation: model::pipeline::Operation::Script {
                source: r#"fn operator(nodes, context) {
                    if context.source_label == "first" && context.source_kind == "local" {
                        nodes
                    } else {
                        []
                    }
                }"#
                .into(),
                arguments: Default::default(),
            },
        });
        let first = workspace.add_entry(member).unwrap();
        let second = workspace.add_entry(entry("second", NODE)).unwrap();
        let mut group = collection(vec![first, second]);
        group.processing.nodes.push(model::editor::NodeEdit {
            index: 0,
            included: false,
            name: None,
        });
        let group = workspace.add_collection(group).unwrap();
        let original = workspace.merge(group).unwrap();

        let mut renamed = workspace.subscriptions[0].clone();
        renamed.name = "renamed".into();
        assert_eq!(workspace.update_entry(renamed), Err(Error::Referenced));
        let mut remote = workspace.subscriptions[0].clone();
        remote.source = "https://example.com/sub".into();
        assert_eq!(workspace.update_entry(remote), Err(Error::Referenced));
        assert_eq!(*workspace.merge(group).unwrap(), *original);
    }

    #[test]
    fn changing_collection_members_requires_clearing_position_edits() {
        let mut workspace = Workspace::default();
        let first = workspace.add_entry(entry("first", NODE)).unwrap();
        let second = workspace.add_entry(entry("second", NODE)).unwrap();
        let mut group = collection(vec![first, second]);
        group.processing.nodes.push(model::editor::NodeEdit {
            index: 0,
            included: false,
            name: None,
        });
        workspace.add_collection(group).unwrap();

        let mut reordered = workspace.collections[0].clone();
        reordered.members.reverse();
        assert_eq!(
            workspace.update_collection(reordered.clone()),
            Err(Error::Referenced)
        );
        assert_eq!(workspace.collections[0].members, [first, second]);

        reordered.processing.nodes.clear();
        workspace.update_collection(reordered).unwrap();
        assert_eq!(workspace.collections[0].members, [second, first]);
    }

    #[test]
    fn workspace_limits_are_checked() {
        let mut w = Workspace::default();
        w.subscriptions = (0..=MAX_SUBSCRIPTIONS)
            .map(|_| entry("one", NODE))
            .collect();
        assert_eq!(w.validate(), Err(Error::TooLarge));
        w.subscriptions.clear();
        w.collections = (0..=MAX_COLLECTIONS)
            .map(|_| collection(Vec::new()))
            .collect();
        assert_eq!(w.validate(), Err(Error::TooLarge));
    }

    #[test]
    fn identical_bytes_do_not_identify_a_source_or_restored_snapshot() {
        let mut w = Workspace::default();
        let a = w.add_entry(entry("one", NODE)).unwrap();
        let b = w.add_entry(entry("two", NODE)).unwrap();
        let id = w.add_collection(collection(vec![a, b])).unwrap();
        let first = w.merge_with_origins(id).unwrap();
        assert_eq!(first.origins_for(&w).unwrap()[0].entry_id, a);
        let restored = Workspace::decode(&w.encode().unwrap()).unwrap();
        assert!(first.origins_for(&restored).is_err());
        assert!(first.project(&restored, &[]).is_err());
        let bytes = first.content;
        w.collections[0].members.reverse();
        let reverse = w.merge_with_origins(id).unwrap();
        assert_eq!(*bytes, *reverse.content);
        assert_eq!(reverse.origins_for(&w).unwrap()[0].entry_id, b);
    }

    #[test]
    fn twin_origins() {
        let mut w = Workspace::default();
        let a = w
            .add_entry(entry(
                "A",
                r#"Twin = socks5, a.invalid, 1080
Solo = socks5, aux.invalid, 1081, udp-relay=true
"#,
            ))
            .unwrap();
        let b = w
            .add_entry(entry(
                "B",
                r#"proxies:
  - {name: Twin, type: socks5, server: b.invalid, port: 2080, udp: true}
  - {name: Lane, type: socks5, server: lane.invalid, port: 2081, udp: false, dialer-proxy: Twin}
"#,
            ))
            .unwrap();
        let id = w.add_collection(collection(vec![a, b])).unwrap();
        // Captured before adding provenance. Both original byte sequences
        // and the position-dependent dialer names are part of the contract.
        for (members, expected, pos) in [
            (
                vec![a, b],
                r#"[{"network":"tcp","server":"a.invalid","server_port":1080,"tag":"1: Twin","type":"socks","version":"5"},{"server":"aux.invalid","server_port":1081,"tag":"1: Solo","type":"socks","version":"5"},{"server":"b.invalid","server_port":2080,"tag":"2: Twin","type":"socks","version":"5"},{"detour":"2: Twin","network":"tcp","server":"lane.invalid","server_port":2081,"tag":"2: Lane","type":"socks","version":"5"}]"#,
                2usize,
            ),
            (
                vec![b, a],
                r#"[{"server":"b.invalid","server_port":2080,"tag":"1: Twin","type":"socks","version":"5"},{"detour":"1: Twin","network":"tcp","server":"lane.invalid","server_port":2081,"tag":"1: Lane","type":"socks","version":"5"},{"network":"tcp","server":"a.invalid","server_port":1080,"tag":"2: Twin","type":"socks","version":"5"},{"server":"aux.invalid","server_port":1081,"tag":"2: Solo","type":"socks","version":"5"}]"#,
                0usize,
            ),
        ] {
            w.collections[0].members = members;
            let snapshot = w.encode().unwrap();
            assert_eq!(w.merge(id).unwrap().as_str(), expected);
            let result = w.merge_with_origins(id).unwrap();
            assert_eq!(result.content.as_str(), expected);
            assert_eq!(result.origins.len(), 4);
            assert_eq!(result.origins[pos].entry_id, b);
            assert_eq!(result.origins[pos].source_index, 0);
            assert_eq!(result.origins[pos + 1].entry_id, b);
            assert_eq!(result.origins[pos + 1].source_index, 1);
            let projected = result.project(&w, &[&[pos + 1, pos], &[1]]).unwrap();
            assert_eq!(projected.len(), 1);
            assert!(projected[0] == result.origins[pos]);
            assert!(result.project(&w, &[&[0, 0]]).is_err());
            assert!(result.project(&w, &[&[1], &[1]]).is_err());
            assert_eq!(*w.encode().unwrap(), *snapshot);
        }
        w.subscriptions[0]
            .processing
            .nodes
            .push(model::editor::NodeEdit {
                index: 0,
                included: false,
                name: None,
            });
        let result = w.merge_with_origins(id).unwrap();
        assert_eq!(result.origins.len(), 3);
        assert_eq!(result.origins[2].entry_id, a);
        assert_eq!(result.origins[2].source_index, 1);
    }

    #[test]
    fn merge_namespaces_collisions_and_preserves_dependencies() {
        let mut w = Workspace::default();
        let a = w.add_entry(entry("one", NODE)).unwrap();
        let b = w.add_entry(entry("two", NODE)).unwrap();
        let c = w.add_collection(collection(vec![a, b])).unwrap();
        let merged = w.merge(c).unwrap();
        let parsed = model::Subscription::parse(&merged).unwrap();
        assert_eq!(parsed.nodes().len(), 2);
        assert_ne!(parsed.nodes()[0].name(), parsed.nodes()[1].name());
        let mut dependent = w.subscriptions[1].clone();
        dependent.content = r#"[{"type":"socks","tag":"child","server":"example.com","server_port":1080,"detour":"same"},{"type":"socks","tag":"same","server":"example.com","server_port":1080}]"#.into();
        w.update_entry(dependent).unwrap();
        let mut group = w.collections[0].clone();
        group.members = vec![b];
        w.update_collection(group).unwrap();
        let merged: serde_json::Value = serde_json::from_str(&w.merge(c).unwrap()).unwrap();
        assert_eq!(merged[0]["tag"], "1: child");
        assert_eq!(merged[0]["detour"], "1: same");
    }

    #[test]
    fn merge_produces_node_array_and_rejects_unsupported_input() {
        let mut w = Workspace::default();
        let id = w.add_entry(entry("one", NODE)).unwrap();
        let c = w.add_collection(collection(vec![id])).unwrap();
        let merged = w.merge(c).unwrap();
        assert_eq!(
            model::Subscription::parse(&merged).unwrap().nodes().len(),
            1
        );
        let mut bad = w.subscriptions[0].clone();
        bad.content = "not a subscription".into();
        w.update_entry(bad).unwrap();
        assert!(matches!(w.merge(c), Err(Error::Unsupported)));
    }

    #[test]
    fn merge_preserves_surge_socks_udp_default() {
        let mut w = Workspace::default();
        let id = w
            .add_entry(entry("one", "alpha = socks5, example.com, 1080\n"))
            .unwrap();
        let c = w.add_collection(collection(vec![id])).unwrap();
        let merged: serde_json::Value = serde_json::from_str(&w.merge(c).unwrap()).unwrap();
        assert_eq!(merged[0]["network"], "tcp");
    }

    #[test]
    fn merge_rejects_unrepresentable_surge_controls() {
        let mut w = Workspace::default();
        let id = w
            .add_entry(entry(
                "one",
                "alpha = socks5, example.com, 1080, block-quic=true\n",
            ))
            .unwrap();
        let c = w.add_collection(collection(vec![id])).unwrap();
        assert!(matches!(w.merge(c), Err(Error::Unsupported)));
    }

    #[test]
    fn member_script_runs_before_collection_namespace() {
        let mut w = Workspace::default();
        let mut item = entry("one", NODE);
        item.processing.pipeline.push(model::pipeline::Step {
            id: 1,
            enabled: true,
            operation: model::pipeline::Operation::Script {
                source: r#"fn transform(node) { node.name = "script-" + node.name; node }"#.into(),
                arguments: Default::default(),
            },
        });
        let id = w.add_entry(item).unwrap();
        let c = w.add_collection(collection(vec![id])).unwrap();
        let merged = w.merge(c).unwrap();
        let parsed = model::Subscription::parse(&merged).unwrap();
        assert_eq!(parsed.nodes()[0].name(), "1: script-same");
    }

    #[test]
    fn collection_skips_an_empty_script_member_and_passes_the_composition_target() {
        let mut workspace = Workspace::default();
        let mut skipped = entry("skipped", NODE);
        let mut retained = entry("retained", NODE);
        for (item, source) in [
            (&mut skipped, "fn operator(nodes, context) { [] }"),
            (
                &mut retained,
                "fn transform(node, context) { if context.source_kind != \"local\" || context.source_label != \"retained\" || context.member_index != 2 { throw \"invalid context\"; } node.name = context.target_format; node }",
            ),
        ] {
            item.processing.pipeline.push(model::pipeline::Step {
                id: 1,
                enabled: true,
                operation: model::pipeline::Operation::Script {
                    source: source.into(),
                    arguments: Default::default(),
                },
            });
        }
        let skipped = workspace.add_entry(skipped).unwrap();
        let retained = workspace.add_entry(retained).unwrap();
        let both = workspace
            .add_collection(collection(vec![skipped, retained]))
            .unwrap();
        let merged = workspace.merge(both).unwrap();
        let parsed = model::Subscription::parse(&merged).unwrap();
        assert_eq!(parsed.nodes().len(), 1);
        assert_eq!(parsed.nodes()[0].name(), "2: sing-box");
        let mut only_empty = collection(vec![skipped]);
        only_empty.name = "Only empty".into();
        let empty = workspace.add_collection(only_empty).unwrap();
        assert!(matches!(workspace.merge(empty), Err(Error::Invalid)));
    }
}
