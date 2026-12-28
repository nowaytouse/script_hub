use gpui::prelude::FluentBuilder;
use gpui::{
    App, AppContext, ClipboardItem, Context, Div, Entity, ExternalPaths, Focusable, FontWeight,
    InteractiveElement, IntoElement, ListHorizontalSizingBehavior, ParentElement,
    PathPromptOptions, Render, SharedString, Stateful, StatefulInteractiveElement, Styled,
    Subscription, Task, Window, div, px, rgb, uniform_list,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use zeroize::{Zeroize, Zeroizing};

use super::{
    Palette, button,
    chrome::choice,
    heading,
    input::{ConfigSyntax, TextInput},
    localized, panel,
};
use crate::desktop::i18n::{Text, text};
use crate::desktop::template_paths::{
    configuration_export_path, inferred_client, safe_export_destination,
    writable_template_destination,
};
use crate::runtime::settings::{Language, TemplateLock};
use crate::vault::{
    self, Client, Library, Template, UnlockedVault, VaultError, managed::ManagedStore,
};

mod surge_api;

const BUNDLED: &[u8] = include_bytes!("../../assets/templates.vault");
pub(super) fn expired(policy: TemplateLock, idle: Duration, background: Option<Duration>) -> bool {
    let minutes = match policy {
        TemplateLock::Adaptive => {
            if background.is_some_and(|elapsed| elapsed >= Duration::from_secs(300)) {
                return true;
            }
            15
        }
        TemplateLock::Sensitive => 1,
        TemplateLock::Relaxed => 60,
        TemplateLock::Custom(minutes) => minutes,
        TemplateLock::Off => return false,
    };
    idle >= Duration::from_secs(u64::from(minutes) * 60)
}

// Compare borrowed slices. Only fixed labels and counts may leave the editor.
fn surge_changes(before: &str, after: &str, other: &str) -> String {
    const KNOWN: &[&str] = &[
        "General",
        "Proxy",
        "Proxy Group",
        "Rule",
        "Host",
        "MITM",
        "MTProto",
        "Script",
        "URL Rewrite",
        "Header Rewrite",
        "Body Rewrite",
        "Map Local",
        "IP Rewrite",
        "Panel",
        "Replica",
        "WireGuard",
        "SSID Setting",
    ];
    fn sections(content: &str) -> Vec<Vec<&str>> {
        let mut groups = vec![Vec::new(); KNOWN.len() + 1];
        let mut group = KNOWN.len();
        let mut start = 0;
        let mut offset = 0;
        for line in content.split_inclusive('\n') {
            let header = line.trim().trim_start_matches('\u{feff}');
            if let Some(name) = header.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                if offset > start {
                    groups[group].push(&content[start..offset]);
                }
                start = offset;
                group = KNOWN
                    .iter()
                    .position(|s| s.eq_ignore_ascii_case(name.trim()))
                    .unwrap_or(KNOWN.len());
            }
            offset += line.len();
        }
        if start < content.len() {
            groups[group].push(&content[start..]);
        }
        groups
    }
    let mut changes = Vec::new();
    for (i, (old, new)) in sections(before).iter().zip(sections(after)).enumerate() {
        if *old == new {
            continue;
        }
        let name = KNOWN.get(i).copied().unwrap_or(other);
        let common = old.len().min(new.len());
        let edited = old.iter().zip(&new).filter(|(a, b)| a != b).count();
        changes.push(format!(
            "{name}  +{}  −{}  Δ{edited}",
            new.len() - common,
            old.len() - common
        ));
    }
    if changes.is_empty() && before != after {
        return format!("{other}  Δ");
    }
    changes.join(" · ")
}

#[test]
fn section_preview_redacts_private_values_and_tracks_repeated_sections() {
    let old = "[MITM]\r\npassphrase=secret\r\n[Rule]\r\nx\r\n[Rule]\r\ny\r\n";
    let new = old.replace("secret", "private").replace("y\r\n", "z\r\n")
        + "[MTProto]\nsecret=private\n[secret-name]\nprivate";
    let preview = surge_changes(old, &new, "Other");
    for expected in [
        "MITM  +0  −0  Δ1",
        "Rule  +0  −0  Δ1",
        "MTProto  +1",
        "Other  +1",
    ] {
        assert!(preview.contains(expected));
    }
    assert!(!preview.contains("secret") && !preview.contains("private"));
    assert!(surge_changes(&new, old, "Other").contains("MTProto  +0  −1"));
    assert!(surge_changes(old, old, "Other").is_empty());
    assert!(new.starts_with("[MITM]\r\npassphrase=private\r\n"));
}

fn surge_section(content: &str, header: &str) -> (usize, Option<String>) {
    if let Some(index) = content.lines().position(|line| {
        line.trim()
            .trim_start_matches('\u{feff}')
            .eq_ignore_ascii_case(header)
    }) {
        return (index + 1, None);
    }
    let newline = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut draft = content.to_owned();
    if !draft.is_empty() && !draft.ends_with('\n') {
        draft.push_str(newline);
    }
    let line = draft.lines().count() + 1;
    draft.push_str(header);
    draft.push_str(newline);
    let fields: &[&str] = match header {
        "[MITM]" => &["# hostname = "],
        _ => &["# interface = 127.0.0.1", "# port = 5753", "# secret = "],
    };
    for field in fields {
        draft.push_str(field);
        draft.push_str(newline);
    }
    (line, Some(draft))
}

#[test]
fn surge_sections_preserve_existing_data_and_do_not_enable_listeners() {
    assert_eq!(
        surge_section("[General]\r\n[mitm]\r\nhostname = example.test", "[MITM]"),
        (2, None)
    );
    let (line, draft) = surge_section("[General]\r\nx = 1", "[MTProto]");
    let draft = draft.unwrap();
    assert_eq!(line, 3);
    assert!(draft.starts_with("[General]\r\nx = 1\r\n[MTProto]\r\n"));
    assert!(draft.lines().skip(3).all(|line| line.starts_with('#')));
    assert_eq!(surge_section(&draft, "[MTProto]"), (3, None));
}

pub(super) fn clipboard_matches(expected: &str, actual: Option<&str>) -> bool {
    actual.is_some_and(|text| {
        text == expected
            || text.ends_with('\n') == expected.ends_with('\n') && text.lines().eq(expected.lines())
    })
}

const CLIENTS: [Client; 5] = [
    Client::Surge,
    Client::Shadowrocket,
    Client::FlClash,
    Client::SingBox,
    Client::Other,
];

#[derive(Clone)]
enum Source {
    Bundled,
    Disk(PathBuf),
    External(PathBuf),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Unlock,
    Create,
    Prepare,
}

struct Preparation {
    inputs: Vec<PathBuf>,
    outputs: Option<(PathBuf, PathBuf)>,
}

impl Drop for Templates {
    fn drop(&mut self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
    }
}

enum Completed {
    Opened(UnlockedVault, Option<PathBuf>),
    Imported(Vec<Template>),
    Saved(PathBuf),
    Exported,
    Prepared(PathBuf),
}

pub(super) struct Templates {
    language: Language,
    workspace: Option<PathBuf>,
    next_workspace: Option<Option<PathBuf>>,
    store: Option<ManagedStore>,
    managed: Option<PathBuf>,
    source: Source,
    mode: Mode,
    preparation: Preparation,
    queued_imports: Vec<PathBuf>,
    password: Entity<TextInput>,
    confirmation: Entity<TextInput>,
    vault: Option<UnlockedVault>,
    selected: usize,
    client: Client,
    slots: Vec<(String, Entity<TextInput>)>,
    groups: BTreeMap<String, String>,
    group_source: Option<String>,
    group_name: Entity<TextInput>,
    undo_group: Option<(Template, bool)>,
    edit_name: Entity<TextInput>,
    edit_content: Entity<TextInput>,
    edit_find: Entity<TextInput>,
    find_found: Option<bool>,
    editor_expanded: bool,
    show_changes: bool,
    edit_client: Client,
    editing: bool,
    preview: bool,
    dirty: bool,
    confirm_lock: bool,
    confirm_remove: bool,
    replace_vault: bool,
    replace_export: bool,
    plaintext: bool,
    strict_dns: bool,
    api: Option<surge_api::Editor>,
    error: Option<String>,
    copy_feedback: super::CopyFeedback,
    copy_error: Option<Text>,
    notice: Option<Text>,
    busy: bool,
    picking: bool,
    generation: Arc<AtomicU64>,
    last_active: Instant,
    policy: TemplateLock,
    background_since: Option<Instant>,
    activation: Option<Subscription>,
    _clock: Task<()>,
}

impl Templates {
    pub(super) fn new(cx: &mut Context<Self>) -> Self {
        let edit_content = cx.new(|cx| TextInput::multiline("", 12, cx));
        cx.observe(&edit_content, |view, _, cx| {
            if view.show_changes && view.editing {
                cx.notify();
            }
        })
        .detach();
        let clock = cx.spawn(async |view, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                if view.update(cx, Self::lock_if_idle).is_err() {
                    break;
                }
            }
        });
        Self {
            language: Language::System.resolved(),
            workspace: None,
            next_workspace: None,
            store: None,
            managed: None,
            source: Source::Bundled,
            mode: Mode::Unlock,
            preparation: Preparation {
                inputs: Vec::new(),
                outputs: None,
            },
            queued_imports: Vec::new(),
            password: cx.new(|cx| TextInput::new("", true, cx)),
            confirmation: cx.new(|cx| TextInput::new("", true, cx)),
            vault: None,
            selected: 0,
            client: Client::Other,
            slots: Vec::new(),
            groups: BTreeMap::new(),
            group_source: None,
            group_name: cx.new(|cx| TextInput::new("", false, cx)),
            undo_group: None,
            edit_name: cx.new(|cx| TextInput::new("", false, cx)),
            edit_content,
            edit_find: cx.new(|cx| TextInput::new("", false, cx)),
            find_found: None,
            editor_expanded: false,
            show_changes: false,
            edit_client: Client::Other,
            editing: false,
            preview: false,
            dirty: false,
            confirm_lock: false,
            confirm_remove: false,
            replace_vault: false,
            replace_export: false,
            plaintext: false,
            strict_dns: false,
            api: None,
            error: None,
            copy_feedback: Default::default(),
            copy_error: None,
            notice: None,
            busy: false,
            picking: false,
            generation: Arc::new(AtomicU64::new(0)),
            last_active: Instant::now(),
            policy: TemplateLock::default(),
            background_since: None,
            activation: None,
            _clock: clock,
        }
    }

    pub(super) fn set_language(&mut self, language: Language, cx: &mut Context<Self>) {
        let language = language.resolved();
        if self.language != language {
            self.language = language;
            cx.notify();
        }
    }

    pub(super) fn set_workspace(&mut self, root: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.vault.is_some() || self.busy || self.picking {
            self.next_workspace = (self.workspace != root).then_some(root);
            self.visit(cx);
            return;
        }
        if self.workspace != root {
            self.clear_passwords(cx);
            self.change_workspace(root, cx);
        }
    }

    pub(super) fn visit_project(&mut self, root: Option<PathBuf>, cx: &mut Context<Self>) {
        if root.is_some() && self.workspace != root {
            self.set_workspace(root, cx);
        } else {
            self.visit(cx);
        }
    }

    pub(super) fn detach_workspace(&mut self, cx: &mut Context<Self>) {
        if self.can_close() {
            self.next_workspace = Some(None);
            self.lock(false, cx);
        } else {
            // A refresh can fail while an edit or file operation is underway.
            self.set_workspace(None, cx);
        }
    }

    fn change_workspace(&mut self, root: Option<PathBuf>, cx: &mut Context<Self>) {
        self.workspace = root;
        self.store = self.workspace.as_deref().and_then(|path| {
            ManagedStore::new(path)
                .ok()
                .filter(|store| writable_template_destination(&store.library(false)))
        });
        self.managed = None;
        if !matches!(self.source, Source::External(_)) {
            self.source = Source::Bundled;
        }
        if self.preparation.outputs.is_none() {
            self.mode = Mode::Unlock;
        }
        self.visit(cx);
        cx.notify();
    }

    pub(super) fn can_close(&self) -> bool {
        !(self.editing || self.dirty || self.busy || self.picking)
    }

    pub(super) fn prepare(
        &mut self,
        inputs: Vec<PathBuf>,
        public: PathBuf,
        backup: PathBuf,
        cx: &mut Context<Self>,
    ) {
        self.set_mode(Mode::Prepare, cx);
        self.preparation = Preparation {
            inputs,
            outputs: Some((public, backup)),
        };
    }

    pub(super) fn visit(&mut self, cx: &mut Context<Self>) {
        let Some(store) = &self.store else {
            return;
        };
        let active = self.vault.is_some() || self.busy || self.picking;
        let managed = if active {
            let Some(path) = &self.managed else {
                return;
            };
            if std::fs::symlink_metadata(path)
                .is_ok_and(|metadata| metadata.is_file() && !vault::is_link(&metadata))
            {
                return;
            }
            store.prune_missing()
        } else {
            store.restore()
        };
        match managed {
            Ok(managed) => {
                if !active
                    && managed.is_none()
                    && matches!(&self.source, Source::Disk(path) if *path == store.library(false))
                {
                    self.source = Source::Bundled;
                    self.clear_passwords(cx);
                    cx.notify();
                }
                if self.managed != managed {
                    self.managed = managed;
                    cx.notify();
                }
            }
            Err(error) => self.display_error(error, cx),
        }
    }

    fn t(&self, key: Text) -> &'static str {
        text(self.language, key)
    }

    fn client_name(&self, client: Client) -> &'static str {
        match client {
            Client::Surge => "Surge",
            Client::Shadowrocket => "Shadowrocket",
            Client::FlClash => "FlClash",
            Client::SingBox => "sing-box",
            Client::Other => self.t(Text::VaultOther),
        }
    }

    fn display_error(&mut self, error: impl ToString, cx: &mut Context<Self>) {
        self.error = Some(error.to_string());
        self.notice = None;
        cx.notify();
    }

    fn clear_passwords(&self, cx: &mut App) {
        self.password.update(cx, TextInput::clear);
        self.confirmation.update(cx, TextInput::clear);
    }

    fn lock(&mut self, automatic: bool, cx: &mut Context<Self>) {
        let discard = self.dirty || self.editing;
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.vault = None;
        self.queued_imports.clear();
        self.clear_passwords(cx);
        self.select(0, cx);
        self.dirty = false;
        self.confirm_lock = false;
        self.replace_vault = false;
        self.error = None;
        self.notice = automatic.then_some(if discard {
            Text::VaultAutoLockedUnsaved
        } else {
            Text::VaultAutoLocked
        });
        if let Some(workspace) = self.next_workspace.take() {
            self.change_workspace(workspace, cx);
        } else {
            self.visit(cx);
        }
        cx.notify();
    }

    fn has_session_data(&self, cx: &App) -> bool {
        self.vault.is_some()
            || self.busy
            || !self.queued_imports.is_empty()
            || !self.password.read(cx).value().is_empty()
            || !self.confirmation.read(cx).value().is_empty()
    }

    pub(super) fn set_lock_policy(&mut self, policy: TemplateLock, cx: &mut Context<Self>) {
        if self.policy != policy {
            self.activity(cx);
            self.policy = policy;
            cx.notify();
        }
    }

    fn lock_if_idle(&mut self, cx: &mut Context<Self>) {
        if expired(
            self.policy,
            self.last_active.elapsed(),
            self.background_since.map(|at| at.elapsed()),
        ) && self.has_session_data(cx)
        {
            self.lock(true, cx);
        }
    }

    fn activity(&mut self, cx: &mut Context<Self>) {
        self.lock_if_idle(cx);
        self.last_active = Instant::now();
    }

    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        self.selected = index;
        self.cancel_edit(cx);
        self.group_name.update(cx, TextInput::clear);
        self.group_source = None;
        self.undo_group = None;
        self.groups = self
            .selected()
            .map(vault::template::subscription_groups)
            .unwrap_or_default();
        for (_, field) in &self.slots {
            field.update(cx, TextInput::clear);
        }
        self.slots.clear();
        let mut keys = self
            .selected()
            .map_or_else(Vec::new, vault::template::subscription_slots);
        if keys.is_empty()
            && self
                .selected()
                .is_some_and(|template| template.client == Client::Shadowrocket)
        {
            keys.push(String::new());
        }
        self.slots = keys
            .into_iter()
            .map(|key| (key, cx.new(|cx| TextInput::new("", true, cx))))
            .collect();
        self.confirm_remove = false;
        self.replace_export = false;
        self.strict_dns = false;
        self.api = self.selected().and_then(|t| {
            surge_api::Editor::for_template(
                t,
                matches!(&self.source, Source::Bundled) && !self.dirty,
            )
        });
        cx.notify();
    }

    pub(super) fn accessible_summary(&self) -> String {
        if self.selected().is_none() {
            return self
                .t(if self.vault.is_none() {
                    Text::VaultLocked
                } else {
                    Text::VaultUnlocked
                })
                .into();
        }
        let mut lines = vec![self.t(Text::VaultClipboardWarning)];
        if let Some(error) = self.copy_error {
            lines.push(self.t(error));
        } else if self
            .copy_feedback
            .last
            .is_some_and(|(_, until)| Instant::now() < until)
        {
            lines.push(self.t(Text::Copied));
        }
        lines.join("\n")
    }

    fn selected(&self) -> Option<&Template> {
        self.vault.as_ref()?.library().templates.get(self.selected)
    }

    fn start(
        &mut self,
        cx: &mut Context<Self>,
        operation: impl FnOnce(&AtomicU64, u64) -> Result<Completed, VaultError> + Send + 'static,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        self.notice = None;
        let generation = self.generation.clone();
        let expected = generation.load(Ordering::Acquire);
        let work = cx
            .background_executor()
            .spawn(async move { operation(&generation, expected) });
        cx.spawn(async move |view, cx| {
            let result = work.await;
            let _ = view.update(cx, |view, cx| {
                view.lock_if_idle(cx);
                view.busy = false;
                if view.generation.load(Ordering::Acquire) == expected {
                    match result {
                        Ok(result) => view.completed(result, cx),
                        Err(error) => view.display_error(error, cx),
                    }
                }
                if view.vault.is_none()
                    && let Some(workspace) = view.next_workspace.take()
                {
                    view.change_workspace(workspace, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn completed(&mut self, result: Completed, cx: &mut Context<Self>) {
        match result {
            Completed::Opened(vault, saved_path) => {
                self.vault = Some(vault);
                self.mode = Mode::Unlock;
                self.dirty = false;
                if let Some(path) = saved_path {
                    self.source = Source::Disk(path.clone());
                    self.managed = Some(path);
                    self.notice = Some(Text::VaultSaved);
                }
                self.select(0, cx);
                self.activity(cx);
            }
            Completed::Imported(templates) => {
                if let Some(vault) = &mut self.vault {
                    let index = vault.library().templates.len();
                    vault.library_mut().templates.extend(templates);
                    if let Err(error) = vault.validate_for_storage() {
                        vault.library_mut().templates.truncate(index);
                        self.display_error(error, cx);
                        return;
                    }
                    self.dirty = true;
                    self.select(index, cx);
                    self.notice = Some(Text::VaultImported);
                }
            }
            Completed::Saved(path) => {
                self.undo_group = None;
                self.source = Source::Disk(path.clone());
                self.managed = Some(path);
                self.dirty = false;
                self.replace_vault = false;
                self.notice = Some(Text::VaultSaved);
            }
            Completed::Exported => {
                self.plaintext = false;
                self.replace_export = false;
                self.notice = Some(
                    if self.api.as_ref().is_some_and(surge_api::Editor::enabled) {
                        Text::VaultApiSaved
                    } else {
                        Text::VaultExported
                    },
                );
            }
            Completed::Prepared(path) => {
                self.mode = Mode::Unlock;
                self.source = Source::Disk(path);
                self.preparation.inputs.clear();
                self.preparation.outputs = None;
                self.notice = Some(Text::VaultPrepared);
            }
        }
    }

    fn choose_source(&mut self, source: Source, cx: &mut Context<Self>) {
        self.source = source;
        self.set_mode(Mode::Unlock, cx);
    }

    fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        self.mode = mode;
        self.error = None;
        self.notice = None;
        self.clear_passwords(cx);
        cx.notify();
    }

    fn open(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.picking || self.vault.is_some() {
            return;
        }
        let password = self.password.read(cx).value();
        if password.is_empty() {
            self.display_error(VaultError::Password, cx);
            return;
        }
        if self.mode != Mode::Unlock && password != self.confirmation.read(cx).value() {
            self.display_error(
                match self.language {
                    Language::ZhCn => "两次输入的密码不一致。",
                    Language::Ja => "入力したパスワードが一致しません。",
                    _ => "The passwords do not match.",
                },
                cx,
            );
            return;
        }
        let password = Zeroizing::new(password.to_owned());
        self.clear_passwords(cx);
        let source = self.source.clone();
        let mode = self.mode;
        let store = self.store.clone();
        let import_external = self.managed.is_none();
        let inputs = self.preparation.inputs.clone();
        let outputs = self.preparation.outputs.clone();
        let client = self.client;
        self.start(cx, move |generation, expected| match mode {
            Mode::Create => {
                let store = store.ok_or(VaultError::Io)?;
                let vault = vault::create(
                    Library {
                        templates: Vec::new(),
                    },
                    &password,
                )?;
                let bytes = vault.seal()?;
                require_current(generation, expected)?;
                let saved_path = store.publish(&bytes, false)?;
                Ok(Completed::Opened(vault, Some(saved_path)))
            }
            Mode::Unlock => unlock_source(
                &source,
                &password,
                store.as_ref().filter(|_| import_external),
                generation,
                expected,
            ),
            Mode::Prepare => {
                let sources = inputs
                    .into_iter()
                    .map(|path| {
                        let detected = inferred_client(&path);
                        (
                            path,
                            if detected == Client::Other {
                                client
                            } else {
                                detected
                            },
                        )
                    })
                    .collect::<Vec<_>>();
                if sources.is_empty()
                    || sources.len() > vault::MAX_TEMPLATES
                    || sources.iter().any(|(_, client)| *client == Client::Other)
                {
                    return Err(VaultError::Format);
                }
                require_current(generation, expected)?;
                let path = if let Some((public, backup)) = outputs {
                    if !writable_template_destination(&public)
                        || !writable_template_destination(&backup)
                    {
                        return Err(VaultError::Io);
                    }
                    vault::provision::provision(&sources, &public, &backup, &password)?;
                    public
                } else {
                    let store = store.ok_or(VaultError::Io)?;
                    vault::provision::provision_managed(&sources, store.root(), &password)?;
                    store.public()
                };
                Ok(Completed::Prepared(path))
            }
        });
    }

    fn choose_files(&mut self, multiple: bool, window: &Window, cx: &mut Context<Self>) {
        if self.picking || self.busy {
            return;
        }
        self.picking = true;
        let expected = self.generation.load(Ordering::Acquire);
        let response = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple,
            prompt: None,
        });
        cx.spawn_in(window, async move |view, cx| {
            let response = response.await;
            let _ = view.update_in(cx, |view, _, cx| {
                view.picking = false;
                view.lock_if_idle(cx);
                if view.generation.load(Ordering::Acquire) == expected {
                    match response {
                        Ok(Ok(Some(paths))) => view.receive_paths(paths, cx),
                        Ok(Ok(None)) => {}
                        _ => view.display_error(VaultError::Io, cx),
                    }
                }
                if view.vault.is_none()
                    && let Some(workspace) = view.next_workspace.take()
                {
                    view.change_workspace(workspace, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn receive_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() || self.busy || self.editing {
            return;
        }
        if self.vault.is_some() {
            self.import_paths(paths, cx);
        } else if self.mode == Mode::Prepare {
            if paths.len() > vault::MAX_TEMPLATES {
                self.display_error(VaultError::TooLarge, cx);
            } else {
                self.preparation.inputs = paths;
                self.error = None;
                cx.notify();
            }
        } else if let [path] = paths.as_slice() {
            self.choose_source(Source::External(path.clone()), cx);
        }
    }

    fn drop_paths(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        if paths.is_empty() || self.busy || self.picking || self.editing {
            return;
        }
        if self.vault.is_some() || (self.mode != Mode::Prepare && dropped_vault(paths)) {
            self.receive_paths(paths.to_vec(), cx);
            return;
        }
        let queue = if self.mode == Mode::Prepare {
            &mut self.preparation.inputs
        } else {
            &mut self.queued_imports
        };
        if queue.len().saturating_add(paths.len()) > vault::MAX_TEMPLATES {
            self.display_error(VaultError::TooLarge, cx);
            return;
        }
        queue.extend_from_slice(paths);
        self.error = None;
        cx.notify();
    }

    fn import_queued(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.picking || self.editing || self.queued_imports.is_empty() {
            return;
        }
        let Some(vault) = &self.vault else {
            return;
        };
        let total = self
            .queued_imports
            .len()
            .saturating_add(vault.library().templates.len());
        if total > vault::MAX_TEMPLATES {
            self.display_error(VaultError::TooLarge, cx);
            return;
        }
        let paths = std::mem::take(&mut self.queued_imports);
        self.import_paths(paths, cx);
    }

    fn queued_imports_label(&self) -> String {
        format!(
            "{} · {}",
            self.t(Text::VaultQueuedImports),
            self.queued_imports.len()
        )
    }

    fn import_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let Some(vault) = &self.vault else {
            return;
        };
        if paths.len().saturating_add(vault.library().templates.len()) > vault::MAX_TEMPLATES {
            self.display_error(VaultError::TooLarge, cx);
            return;
        }
        let client = self.client;
        self.start(cx, move |_, _| {
            paths
                .iter()
                .map(|path| {
                    let client = if client == Client::Other {
                        inferred_client(path)
                    } else {
                        client
                    };
                    vault::template::import_template(path, client)
                })
                .collect::<Result<Vec<_>, _>>()
                .map(Completed::Imported)
        });
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let (Some(store), Some(vault)) = (self.store.clone(), self.vault.as_ref()) else {
            return;
        };
        let bytes = match vault.seal() {
            Ok(bytes) => bytes,
            Err(error) => {
                self.display_error(error, cx);
                return;
            }
        };
        let overwrite = self.replace_vault;
        self.start(cx, move |generation, expected| {
            require_current(generation, expected)?;
            store.publish(&bytes, overwrite).map(Completed::Saved)
        });
    }

    fn edit(&mut self, cx: &mut Context<Self>) {
        let Some(template) = self.selected() else {
            return;
        };
        let client = template.client;
        let name = template.name.clone();
        let content = if self.api.as_ref().is_some_and(surge_api::Editor::raw_hidden) {
            let Ok(mut stripped) =
                vault::template::surge_api::render(&template.content, None, false)
            else {
                return self.display_error(self.t(Text::VaultApiUnsupported), cx);
            };
            std::mem::take(&mut *stripped)
        } else {
            template.content.clone()
        };
        self.edit_name
            .update(cx, |field, cx| field.set_value(name, cx));
        self.edit_content.update(cx, |field, cx| {
            field.set_value(content, cx);
            field.set_syntax(config_syntax(client), cx);
            field.go_to_line(1, cx);
            field.set_rows(24, cx);
        });
        self.editor_expanded = true;
        self.show_changes = false;
        self.edit_client = client;
        self.editing = true;
        self.reset_copy();
        self.preview = false;
        self.confirm_remove = false;
        self.plaintext = false;
        self.error = None;
        self.notice = None;
        cx.notify();
    }

    fn change_group(&mut self, undo: bool, cx: &mut Context<Self>) {
        let (updated, dirty) = if undo {
            let Some(previous) = self.undo_group.take() else {
                return;
            };
            previous
        } else {
            let (Some(template), Some(key)) = (self.selected(), self.group_source.as_ref()) else {
                return;
            };
            let name = self.group_name.read(cx).value().trim();
            match vault::template::add_subscription_group(template, key, name) {
                Ok(template) => (template, true),
                Err(VaultError::Format) => {
                    return self.display_error(self.t(Text::VaultGroupInvalid), cx);
                }
                Err(error) => return self.display_error(error, cx),
            }
        };
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        let previous =
            std::mem::replace(&mut vault.library_mut().templates[self.selected], updated);
        if let Err(error) = vault.validate_for_storage() {
            vault.library_mut().templates[self.selected] = previous;
            self.display_error(error, cx);
            return;
        }
        // Keep secrets with their slot, not their position in the serialized profile.
        let mut inputs: BTreeMap<_, _> = std::mem::take(&mut self.slots).into_iter().collect();
        let strict_dns = self.strict_dns;
        let api = self.api.take();
        self.select(self.selected, cx);
        self.api = api;
        self.strict_dns = strict_dns;
        for (key, input) in &mut self.slots {
            if let Some(existing) = inputs.remove(key) {
                *input = existing;
            }
        }
        for input in inputs.into_values() {
            input.update(cx, TextInput::clear);
        }
        if !undo {
            self.undo_group = Some((previous, self.dirty));
        }
        self.dirty = dirty;
        self.error = None;
        self.notice = None;
        cx.notify();
    }

    fn apply_edit(&mut self, cx: &mut Context<Self>) {
        let (Some(vault), true) = (&mut self.vault, self.editing) else {
            return;
        };
        let Some(template) = vault.library_mut().templates.get_mut(self.selected) else {
            return;
        };
        if self.edit_client == Client::Surge
            && vault::template::surge_api::contains_api(self.edit_content.read(cx).value())
        {
            return self.display_error(self.t(Text::VaultApiUseFields), cx);
        }
        let previous = std::mem::replace(
            template,
            Template {
                name: self.edit_name.read(cx).value().to_owned(),
                client: self.edit_client,
                content: self.edit_content.read(cx).value().to_owned(),
            },
        );
        if let Err(error) = vault.validate_for_storage() {
            vault.library_mut().templates[self.selected] = previous;
            self.display_error(error, cx);
            return;
        }
        self.dirty = true;
        self.select(self.selected, cx);
    }

    fn cancel_edit(&mut self, cx: &mut Context<Self>) {
        self.reset_copy();
        self.plaintext = false;
        self.editing = false;
        self.preview = false;
        self.edit_name.update(cx, TextInput::clear);
        self.edit_content.update(cx, TextInput::clear);
        self.edit_find.update(cx, TextInput::clear);
        self.find_found = None;
        self.editor_expanded = false;
        self.show_changes = false;
        self.edit_content
            .update(cx, |field, cx| field.set_rows(12, cx));
        cx.notify();
    }

    fn remove(&mut self, cx: &mut Context<Self>) {
        if self.confirm_remove
            && let Some(vault) = &mut self.vault
            && self.selected < vault.library().templates.len()
        {
            vault.library_mut().templates.remove(self.selected);
            self.dirty = true;
            self.select(self.selected.saturating_sub(1), cx);
        }
    }

    fn rendered(&self, cx: &App) -> Result<Zeroizing<String>, VaultError> {
        let template = self.selected().ok_or(VaultError::Format)?;
        let mut slots = self
            .slots
            .iter()
            .filter(|(key, _)| !key.is_empty())
            .map(|(key, field)| (key.clone(), field.read(cx).value().to_owned()))
            .collect::<BTreeMap<_, _>>();
        let result = if self.strict_dns {
            vault::template::render_flclash_windows_dns(template, &slots)
        } else {
            vault::template::render(template, &slots)
        };
        slots.values_mut().for_each(Zeroize::zeroize);
        result
    }

    fn reset_copy(&mut self) {
        self.copy_feedback = Default::default();
        self.copy_error = None;
    }

    fn write_copy(&mut self, key: &'static str, output: &str, cx: &mut Context<Self>) {
        self.reset_copy();
        self.notice = None;
        self.error = None;
        if !output.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(output.to_owned()));
            let actual = cx
                .read_from_clipboard()
                .and_then(|item| item.text())
                .map(Zeroizing::new);
            if clipboard_matches(output, actual.as_deref().map(String::as_str)) {
                self.copy_feedback.mark((key, 0), cx);
                return;
            }
        }
        self.copy_error = Some(Text::VaultClipboardFailed);
        cx.notify();
    }

    fn copy_original(&mut self, cx: &mut Context<Self>) {
        if !self.plaintext {
            return;
        }
        let content = if self.editing {
            self.edit_content.read(cx).value().to_owned()
        } else if let Some(template) = self.selected() {
            template.content.clone()
        } else {
            return;
        };
        let content = Zeroizing::new(content);
        if (self.editing && self.edit_client == Client::Surge
            || !self.editing && self.api.is_some())
            && vault::template::surge_api::contains_api(&content)
        {
            return self.display_error(self.t(Text::VaultApiUseFields), cx);
        }
        self.write_copy("vault-copy-original", &content, cx);
    }

    fn copy(&mut self, subscription: bool, cx: &mut Context<Self>) {
        if !self.plaintext {
            return;
        }
        self.reset_copy();
        let output = if subscription {
            self.slots
                .iter()
                .find(|(key, _)| key.is_empty())
                .ok_or(VaultError::Format)
                .and_then(|(_, field)| {
                    let value = field.read(cx).value();
                    vault::template::validate_subscription_url(value)?;
                    Ok(Zeroizing::new(value.to_owned()))
                })
        } else {
            self.rendered(cx).and_then(|s| {
                if self.api.is_some() && vault::template::surge_api::contains_api(&s) {
                    vault::template::surge_api::render(&s, None, false)
                } else {
                    Ok(s)
                }
            })
        };
        match output {
            Ok(output) => self.write_copy(
                if subscription {
                    "vault-copy-sub"
                } else {
                    "vault-copy-config"
                },
                &output,
                cx,
            ),
            Err(VaultError::Format)
                if self.slots.iter().any(|(key, field)| {
                    key.is_empty() == subscription
                        && vault::template::validate_subscription_url(field.read(cx).value())
                            .is_err()
                }) =>
            {
                self.copy_error = Some(Text::VaultCheckSubscription);
                cx.notify();
            }
            Err(error) => self.display_error(error, cx),
        }
    }

    fn choose_export(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !self.plaintext || self.picking || self.busy {
            return;
        }
        let Some(template) = self.selected() else {
            return;
        };
        if let Some(editor) = &self.api
            && let Err(error) = editor.password(cx)
        {
            return self.display_error(self.t(error), cx);
        }
        let client = template.client;
        let suffix = match client {
            Client::FlClash => "yaml",
            Client::SingBox => "json",
            _ => "conf",
        };
        let directory = ["USERPROFILE", "HOME"]
            .into_iter()
            .filter_map(std::env::var_os)
            .map(PathBuf::from)
            .map(|home| {
                if cfg!(target_os = "macos") {
                    home
                } else {
                    home.join("Downloads")
                }
            })
            .find(|path| path.is_dir())
            .unwrap_or_else(std::env::temp_dir);
        let name = format!("ScriptHub.{suffix}");
        let expected = self.generation.load(Ordering::Acquire);
        self.picking = true;
        let response = cx.prompt_for_new_path(&directory, Some(&name));
        cx.spawn_in(window, async move |view, cx| {
            let response = response.await;
            let _ = view.update_in(cx, |view, _, cx| {
                view.picking = false;
                view.lock_if_idle(cx);
                if view.generation.load(Ordering::Acquire) == expected {
                    match response {
                        Ok(Ok(Some(path))) => view.export(&path, client, cx),
                        Ok(Ok(None)) => {}
                        _ => view.display_error(VaultError::Io, cx),
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn export(&mut self, path: &Path, client: Client, cx: &mut Context<Self>) {
        if !self.plaintext {
            return;
        }
        let Some(path) = configuration_export_path(path, client) else {
            self.display_error(VaultError::Format, cx);
            return;
        };
        let same_vault = match &self.source {
            Source::Bundled => false,
            Source::Disk(source) | Source::External(source) => source
                .canonicalize()
                .ok()
                .is_some_and(|source| path.canonicalize().ok().as_ref() == Some(&source)),
        };
        if same_vault || !safe_export_destination(&path, self.workspace.as_deref()) {
            self.display_error(self.t(export_destination_hint(client)), cx);
            return;
        }
        let output = match self.rendered(cx) {
            Ok(output) => output,
            Err(error) => {
                self.display_error(error, cx);
                return;
            }
        };
        if self
            .selected()
            .is_none_or(|template| template.client != client)
            || (client == Client::Surge) != self.api.is_some()
        {
            return self.display_error(VaultError::Format, cx);
        }
        let output = if let Some(editor) = &self.api {
            match editor.for_file(output, cx) {
                Ok(output) => output,
                Err(error) => return self.display_error(self.t(error), cx),
            }
        } else {
            output
        };
        let overwrite = self.replace_export;
        self.start(cx, move |generation, expected| {
            require_current(generation, expected)?;
            vault::write_private(&path, output.as_bytes(), overwrite)?;
            Ok(Completed::Exported)
        });
    }
}

fn dropped_vault(paths: &[PathBuf]) -> bool {
    matches!(paths, [path] if path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("vault")))
}

fn export_destination_hint(client: Client) -> Text {
    match client {
        Client::FlClash => Text::VaultExportYamlHint,
        Client::SingBox => Text::VaultExportJsonHint,
        _ => Text::VaultExportHint,
    }
}

fn unlock_source(
    source: &Source,
    password: &str,
    store: Option<&ManagedStore>,
    generation: &AtomicU64,
    expected: u64,
) -> Result<Completed, VaultError> {
    match source {
        Source::Bundled => {
            let vault = vault::template::unlock_for_display(BUNDLED, password)?;
            Ok(Completed::Opened(vault, None))
        }
        Source::Disk(path) | Source::External(path) => {
            let bytes = vault::read_bounded(path)?;
            let vault = vault::template::unlock_for_display(&bytes, password)?;
            let saved = if let (Source::External(_), Some(store)) = (source, store) {
                require_current(generation, expected)?;
                Some(store.import_authenticated(path, &bytes)?)
            } else {
                None
            };
            Ok(Completed::Opened(vault, saved))
        }
    }
}

fn require_current(generation: &AtomicU64, expected: u64) -> Result<(), VaultError> {
    if generation.load(Ordering::Acquire) == expected {
        Ok(())
    } else {
        Err(VaultError::Io)
    }
}

fn action(
    control: Stateful<Div>,
    enabled: bool,
    cx: &Context<Templates>,
    handler: impl Fn(&mut Templates, &mut Window, &mut Context<Templates>) + 'static,
) -> Stateful<Div> {
    if enabled {
        control.on_click(cx.listener(move |view, _, window, cx| handler(view, window, cx)))
    } else {
        control.opacity(0.42).cursor_default().tab_stop(false)
    }
}

fn actions() -> Div {
    div().flex().items_center().flex_wrap().gap_2()
}

fn card(p: Palette, label: &'static str) -> Div {
    panel(p)
        .p_4()
        .gap_3()
        .child(div().font_weight(FontWeight::SEMIBOLD).child(label))
}

fn detail(p: Palette, value: impl Into<SharedString>) -> Div {
    div()
        .text_sm()
        .line_height(px(20.))
        .text_color(p.muted)
        .child(value.into())
}

fn field(p: Palette, label: impl Into<SharedString>, field: &Entity<TextInput>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(detail(p, label))
        .child(field.clone())
}

fn toggle_label(checked: bool, label: &str) -> String {
    format!("{}  {label}", if checked { "☑" } else { "☐" })
}

fn config_syntax(client: Client) -> Option<ConfigSyntax> {
    match client {
        Client::Surge | Client::Shadowrocket => Some(ConfigSyntax::Ini),
        Client::FlClash => Some(ConfigSyntax::Yaml),
        Client::SingBox => Some(ConfigSyntax::Json),
        Client::Other => None,
    }
}

impl Templates {
    fn clients(&self, editing: bool, p: Palette, cx: &Context<Self>) -> Div {
        let current = if editing {
            self.edit_client
        } else {
            self.client
        };
        actions()
            .child(detail(p, self.t(Text::Platform)).mr_1())
            .children(CLIENTS.into_iter().enumerate().map(|(index, client)| {
                let label = if !editing && client == Client::Other {
                    self.t(Text::VaultDetectClient)
                } else {
                    self.client_name(client)
                };
                button(("vault-client", index), label, p, client == current).on_click(cx.listener(
                    move |view, _, _, cx| {
                        if editing {
                            view.edit_client = client;
                            view.edit_content.update(cx, |field, cx| {
                                field.set_syntax(config_syntax(client), cx)
                            });
                        } else {
                            view.client = client;
                        }
                        cx.notify();
                    },
                ))
            }))
    }

    fn locked(&self, p: Palette, cx: &Context<Self>) -> Div {
        let enabled = !self.busy && !self.picking;
        let unlocking = self.mode == Mode::Unlock;
        let preparing = self.mode == Mode::Prepare;
        let creating = self.mode == Mode::Create;
        let method = match self.mode {
            Mode::Unlock => Text::VaultUnlock,
            Mode::Create => Text::VaultCreateNew,
            Mode::Prepare => Text::VaultPrepare,
        };
        let source_row = if preparing {
            let queued = if self.preparation.inputs.is_empty() {
                self.t(Text::VaultPrepareSourcesHelp).to_owned()
            } else {
                format!(
                    "{} · {}",
                    self.t(Text::VaultQueuedImports),
                    self.preparation.inputs.len()
                )
            };
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(detail(p, self.t(Text::VaultPrepareHelp)))
                .child(actions().child(action(
                    button(
                        "choose-prepare-inputs",
                        self.t(Text::VaultPrepareSources),
                        p,
                        false,
                    ),
                    enabled,
                    cx,
                    |view, window, cx| view.choose_files(true, window, cx),
                )))
                .child(detail(p, queued))
                .child(self.clients(false, p, cx))
        } else if unlocking {
            let source = match &self.source {
                Source::Bundled => None,
                Source::Disk(path) | Source::External(path) => Some(
                    path.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                ),
            };
            div()
                .flex()
                .flex_col()
                .gap_2()
                .when_some(source, |node, name| node.child(detail(p, name)))
                .child(
                    actions()
                        .child(action(
                            choice(
                                "vault-open-bundled",
                                self.t(Text::VaultLibraryBundled),
                                p,
                                matches!(self.source, Source::Bundled),
                            ),
                            enabled,
                            cx,
                            |view, _, cx| view.choose_source(Source::Bundled, cx),
                        ))
                        .children(self.managed.as_ref().map(|path| {
                            let path = path.clone();
                            action(
                                choice(
                                    "vault-open-private",
                                    self.t(Text::VaultLibraryTemplates),
                                    p,
                                    matches!(&self.source, Source::Disk(active) if active == &path),
                                ),
                                enabled,
                                cx,
                                move |view, _, cx| {
                                    view.choose_source(Source::Disk(path.clone()), cx)
                                },
                            )
                        }))
                        .child(action(
                            button(
                                "vault-open-file",
                                localized(
                                    self.language,
                                    "Choose file…",
                                    "选择文件…",
                                    "ファイルを選択…",
                                ),
                                p,
                                false,
                            ),
                            enabled,
                            cx,
                            |view, window, cx| view.choose_files(false, window, cx),
                        )),
                )
                .when(matches!(self.source, Source::Bundled), |node| {
                    node.child(detail(p, self.t(Text::VaultPublicGateHelp)))
                })
                .when(
                    matches!(self.source, Source::External(_))
                        && self.store.is_some()
                        && self.managed.is_none(),
                    |node| node.child(detail(p, self.t(Text::VaultImportEncryptedHint))),
                )
        } else {
            detail(p, self.t(Text::VaultPasswordHelp))
        };
        card(p, self.t(Text::VaultLocked))
            .child(
                actions()
                    .child(action(
                        choice(
                            "vault-tab-open",
                            self.t(Text::VaultOpenExisting),
                            p,
                            unlocking,
                        ),
                        enabled,
                        cx,
                        |view, _, cx| view.set_mode(Mode::Unlock, cx),
                    ))
                    .child(action(
                        choice(
                            "vault-tab-create",
                            self.t(Text::VaultCreateNew),
                            p,
                            creating,
                        ),
                        enabled && self.store.is_some() && self.managed.is_none(),
                        cx,
                        |view, _, cx| view.set_mode(Mode::Create, cx),
                    ))
                    .child(action(
                        choice(
                            "vault-tab-prepare",
                            self.t(Text::VaultPrepare),
                            p,
                            preparing,
                        ),
                        enabled && (self.store.is_some() || self.preparation.outputs.is_some()),
                        cx,
                        |view, _, cx| view.set_mode(Mode::Prepare, cx),
                    )),
            )
            .child(source_row)
            .when(!preparing && !self.queued_imports.is_empty(), |node| {
                node.child(detail(p, self.queued_imports_label()))
            })
            .when(!enabled, |node| {
                node.child(detail(p, self.t(Text::VaultWorking)))
            })
            .when(enabled, |node| {
                node.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .max_w(px(420.))
                        .child(field(p, self.t(Text::VaultPassword), &self.password))
                        .when(!unlocking, |node| {
                            node.child(field(
                                p,
                                self.t(Text::VaultConfirmPassword),
                                &self.confirmation,
                            ))
                        }),
                )
                .child(actions().child(action(
                    button("vault-unlock", self.t(method), p, true),
                    unlocking
                        || (creating && self.store.is_some())
                        || (preparing && !self.preparation.inputs.is_empty()),
                    cx,
                    |view, _, cx| view.open(cx),
                )))
            })
            .when(
                self.store.is_none() && self.preparation.outputs.is_none(),
                |node| node.child(detail(p, self.t(Text::VaultStorageUnavailable))),
            )
    }

    fn header(&self, p: Palette, cx: &Context<Self>) -> Div {
        card(p, self.t(Text::VaultUnlocked))
            .when(matches!(self.source, Source::Bundled), |node| {
                node.child(detail(p, localized(
                    self.language,
                    "This sample uses a public password. A saved copy retains that password; do not use it for private data.",
                    "此示例使用公开密码。保存的副本仍使用该密码，请勿用于私人数据。",
                    "このサンプルは公開パスワードを使用します。保存したコピーも同じパスワードを使用するため、個人データには使用しないでください。",
                )))
            })
            .when(self.dirty, |node| {
                node.child(detail(p, self.t(Text::UnsavedChanges)))
            })
            .child(
                actions()
                    .child(action(
                        button("vault-encrypted-save", self.t(Text::VaultSave), p, true),
                        self.store.is_some() && !self.editing && !self.busy && !self.picking,
                        cx,
                        |view, _, cx| view.save(cx),
                    ))
                    .child(
                        button("vault-lock", self.t(Text::VaultLock), p, false).on_click(
                            cx.listener(|view, _, _, cx| {
                                if view.dirty || view.editing {
                                    view.confirm_lock = true;
                                    cx.notify();
                                } else {
                                    view.lock(false, cx);
                                }
                            }),
                        ),
                    ),
            )
            .when(self.store.is_some(), |node| {
                node.child(actions().child(action(
                    button(
                        "vault-replace",
                        toggle_label(self.replace_vault, self.t(Text::VaultOverwrite)),
                        p,
                        false,
                    ),
                    !self.busy && !self.editing && !self.picking,
                    cx,
                    |view, _, cx| {
                        view.replace_vault = !view.replace_vault;
                        cx.notify();
                    },
                )))
            })
            .child(detail(
                p,
                self.t(if self.store.is_some() {
                    Text::VaultSessionHelp
                } else {
                    Text::VaultStorageUnavailable
                }),
            ))
    }

    fn library(&self, p: Palette, cx: &Context<Self>) -> Div {
        let Some(vault) = &self.vault else {
            return div();
        };
        let templates = &vault.library().templates;
        card(p, self.t(Text::VaultChooseTemplate))
            .when(templates.is_empty(), |node| {
                node.child(detail(p, self.t(Text::VaultEmpty)))
            })
            .children(templates.iter().enumerate().map(|(index, template)| {
                let selected = index == self.selected;
                let (badge, color) = match template.client {
                    Client::Surge => ("SU", 0x5143a8),
                    Client::Shadowrocket => ("SR", 0x9b3958),
                    Client::FlClash => ("FC", 0x215c9e),
                    Client::SingBox => ("SB", 0x10685f),
                    Client::Other => ("··", 0x505663),
                };
                let control = div()
                    .id(("choose-template", index))
                    .flex()
                    .justify_between()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .border_1()
                    .border_color(if selected { p.accent } else { p.border })
                    .cursor_pointer()
                    .hover(move |style| style.border_color(p.accent))
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(32.))
                            .h(px(30.))
                            .rounded_md()
                            .bg(rgb(color))
                            .text_color(rgb(0xffffff))
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(badge),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .child(template.name.clone()),
                    )
                    .child(detail(p, self.client_name(template.client)).flex_shrink_0());
                action(control, !self.editing, cx, move |view, _, cx| {
                    view.select(index, cx)
                })
            }))
    }

    fn find_in_template(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = Zeroizing::new(self.edit_find.read(cx).value().to_owned());
        self.find_found = Some(self.edit_content.update(cx, |field, cx| {
            if let Some(line) = query
                .strip_prefix(':')
                .and_then(|s| s.parse::<usize>().ok())
            {
                if !field.go_to_line(line, cx) {
                    return false;
                }
                field.focus_handle(cx).focus(window, cx);
                return true;
            }
            field.find_next(&query, window, cx)
        }));
        cx.notify();
    }

    fn copy_controls(&self, p: Palette, cx: &Context<Self>) -> Div {
        let label = if self.editing {
            Text::VaultCopyDraft
        } else {
            Text::VaultCopyOriginal
        };
        actions()
            .child(
                button(
                    "vault-accept-plaintext",
                    toggle_label(self.plaintext, self.t(Text::VaultPlaintextConsent)),
                    p,
                    false,
                )
                .on_click(cx.listener(|view, _, _, cx| {
                    view.plaintext = !view.plaintext;
                    view.reset_copy();
                    cx.notify();
                })),
            )
            .child(action(
                self.copy_feedback.button(
                    ("vault-copy-original", 0),
                    self.language,
                    self.t(label),
                    p,
                    false,
                ),
                self.plaintext
                    && (self.editing
                        || !self.api.as_ref().is_some_and(surge_api::Editor::raw_hidden)),
                cx,
                |view, _, cx| view.copy_original(cx),
            ))
            .when_some(self.copy_error, |row, error| {
                row.child(detail(p, self.t(error)).text_color(p.accent))
            })
    }

    fn editor(&self, p: Palette, cx: &Context<Self>) -> Div {
        panel(p)
            .p_4()
            .gap_2()
            .child(
                actions()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.client_name(self.edit_client)),
                    )
                    .child(
                        button("vault-apply-edit", self.t(Text::VaultApplyEdit), p, true)
                            .on_click(cx.listener(|view, _, _, cx| view.apply_edit(cx))),
                    )
                    .child(
                        button("vault-cancel-edit", self.t(Text::Cancel), p, false)
                            .on_click(cx.listener(|view, _, _, cx| view.cancel_edit(cx))),
                    )
                    .when(self.edit_client == Client::Surge, |row| {
                        row.child(
                            button(
                                "vault-changes",
                                localized(self.language, "Changes", "分段变化", "変更点"),
                                p,
                                self.show_changes,
                            )
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.show_changes = !view.show_changes;
                                cx.notify();
                            })),
                        )
                        .children(
                            [("[MITM]", "MITM"), ("[MTProto]", "MTProto")].map(
                                |(header, label)| {
                                    button(header, label, p, false).on_click(cx.listener(
                                        move |view, _, window, cx| {
                                            view.edit_content.update(cx, |field, cx| {
                                                let (line, draft) =
                                                    surge_section(field.value(), header);
                                                if let Some(draft) = draft {
                                                    field.set_value(draft, cx);
                                                }
                                                field.go_to_line(line, cx);
                                                field.focus_handle(cx).focus(window, cx);
                                            });
                                            cx.notify();
                                        },
                                    ))
                                },
                            ),
                        )
                    })
                    .child(
                        button(
                            "vault-expand-editor",
                            if self.editor_expanded {
                                localized(
                                    self.language,
                                    "Name & format",
                                    "名称与格式",
                                    "名前と形式",
                                )
                            } else {
                                localized(self.language, "Focus mode", "专注编辑", "集中モード")
                            },
                            p,
                            false,
                        )
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.editor_expanded = !view.editor_expanded;
                            let rows = if view.editor_expanded { 24 } else { 12 };
                            view.edit_content
                                .update(cx, |field, cx| field.set_rows(rows, cx));
                            cx.notify();
                        })),
                    )
                    .child(
                        button("vault-lock-editor", self.t(Text::VaultLock), p, false).on_click(
                            cx.listener(|view, _, _, cx| {
                                view.confirm_lock = true;
                                cx.notify();
                            }),
                        ),
                    )
                    .child(detail(
                        p,
                        match self.edit_client {
                            Client::Surge | Client::Shadowrocket => "INI",
                            Client::FlClash => "YAML",
                            Client::SingBox => "JSON",
                            Client::Other => {
                                localized(self.language, "Plain text", "纯文本", "プレーンテキスト")
                            }
                        },
                    )),
            )
            .when(
                self.show_changes && self.edit_client == Client::Surge,
                |node| {
                    let Some(template) = self.selected() else {
                        return node;
                    };
                    let changes = surge_changes(
                        &template.content,
                        self.edit_content.read(cx).value(),
                        localized(self.language, "Other", "其他", "その他"),
                    );
                    if changes.is_empty() {
                        node.child(detail(
                            p,
                            localized(
                                self.language,
                                "No content changes",
                                "正文未改动",
                                "本文の変更なし",
                            ),
                        ))
                    } else {
                        let legend = localized(
                            self.language,
                            "+ added  − removed  Δ edited",
                            "+ 新增  − 删除  Δ 修改",
                            "+ 追加  − 削除  Δ 変更",
                        );
                        node.child(detail(p, format!("{legend}  ·  {changes}")))
                    }
                },
            )
            .when(!self.editor_expanded, |node| {
                node.child(field(p, self.t(Text::VaultEditName), &self.edit_name))
                    .child(self.clients(true, p, cx))
                    .child(detail(p, self.t(Text::VaultEditHelp)))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(detail(
                        p,
                        localized(
                            self.language,
                            "Find or :line",
                            "查找或 :行号",
                            "検索 または :行番号",
                        ),
                    ))
                    .child(div().min_w_0().flex_1().child(self.edit_find.clone()))
                    .child(
                        button(
                            "vault-find-next",
                            localized(self.language, "Find next", "查找下一个", "次を検索"),
                            p,
                            false,
                        )
                        .on_click(
                            cx.listener(|view, _, window, cx| view.find_in_template(window, cx)),
                        ),
                    ),
            )
            .when(self.find_found == Some(false), |node| {
                node.child(detail(
                    p,
                    localized(self.language, "No match", "未找到匹配项", "一致なし"),
                ))
            })
            .child(self.copy_controls(p, cx))
            .child(field(p, self.t(Text::VaultEditContent), &self.edit_content))
    }

    fn use_template(&self, p: Palette, cx: &Context<Self>) -> Div {
        let Some(template) = self.selected() else {
            return div();
        };
        let client = template.client;
        let redacted = self.api.as_ref().is_some_and(surge_api::Editor::raw_hidden);
        let mut config = card(p, self.t(Text::VaultConfigure)).child(
            actions()
                .child(
                    button(
                        "vault-edit",
                        self.t(if redacted {
                            Text::VaultApiEdit
                        } else {
                            Text::VaultEditTemplate
                        }),
                        p,
                        false,
                    )
                    .on_click(cx.listener(|view, _, _, cx| view.edit(cx))),
                )
                .when(!redacted, |bar| {
                    bar.child(
                        button(
                            "vault-view-content",
                            toggle_label(self.preview, self.t(Text::VaultShowTemplate)),
                            p,
                            false,
                        )
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.preview = !view.preview;
                            cx.notify();
                        })),
                    )
                }),
        );
        config = config
            .child(detail(p, self.t(Text::VaultClipboardWarning)))
            .child(self.copy_controls(p, cx))
            .when(self.slots.iter().any(|(key, _)| !key.is_empty()), |node| {
                node.child(detail(p, self.t(Text::VaultOriginalHint)))
            });
        if self.preview && !redacted {
            let view = cx.entity().downgrade();
            let widest = template
                .content
                .lines()
                .enumerate()
                .max_by_key(|(_, line)| line.len())
                .map(|(index, _)| index);
            config = config
                .child(detail(p, self.t(Text::VaultTemplatePreviewHelp)))
                .child(
                    uniform_list(
                        "vault-preview",
                        template.content.lines().count(),
                        move |range, _, cx| {
                            view.upgrade()
                                .and_then(|view| view.read(cx).selected())
                                .map(|template| {
                                    template
                                        .content
                                        .lines()
                                        .skip(range.start)
                                        .take(range.len())
                                        .map(|line| {
                                            div()
                                                .text_sm()
                                                .line_height(px(19.))
                                                .font_family(if cfg!(windows) {
                                                    "Consolas"
                                                } else {
                                                    "Menlo"
                                                })
                                                .whitespace_nowrap()
                                                .px_2()
                                                .child(line.to_owned())
                                        })
                                        .collect()
                                })
                                .unwrap_or_default()
                        },
                    )
                    .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
                    .with_width_from_item(widest)
                    .h(px(235.))
                    .border_1()
                    .border_color(p.border)
                    .rounded_md(),
                );
        }
        config
            .children(match client {
                Client::FlClash => Some(detail(p, self.t(Text::VaultFlClashHelp))),
                Client::Shadowrocket => Some(detail(p, self.t(Text::VaultShadowrocketHelp))),
                Client::SingBox => Some(detail(p, self.t(Text::VaultSingBoxHelp))),
                _ => None,
            })
            .children(self.slots.iter().enumerate().map(|(index, (key, input))| {
                let label = if key.is_empty() {
                    self.t(Text::VaultSeparateSubscription).to_owned()
                } else if let Some(name) = self.groups.get(key) {
                    format!("{name} · {}", self.t(Text::VaultSubscription))
                } else {
                    format!("{} {}", self.t(Text::VaultSubscription), index + 1)
                };
                field(p, label, input)
            }))
            .when(!self.groups.is_empty(), |node| {
                if let Some(source) = &self.group_source {
                    node.child(detail(p, self.t(Text::VaultGroupHelp)))
                        .child(actions().children(self.groups.iter().enumerate().map(
                            |(index, (key, name))| {
                                let key = key.clone();
                                choice(
                                    ("vault-group-source", index),
                                    name.clone(),
                                    p,
                                    &key == source,
                                )
                                .on_click(cx.listener(
                                    move |view, _, _, cx| {
                                        view.group_source = Some(key.clone());
                                        cx.notify();
                                    },
                                ))
                            },
                        )))
                        .child(field(p, self.t(Text::VaultGroupName), &self.group_name))
                        .child(
                            actions()
                                .child(
                                    button(
                                        "vault-confirm-group",
                                        self.t(Text::VaultAddGroup),
                                        p,
                                        true,
                                    )
                                    .on_click(
                                        cx.listener(|view, _, _, cx| view.change_group(false, cx)),
                                    ),
                                )
                                .child(
                                    button("vault-cancel-group", self.t(Text::Cancel), p, false)
                                        .on_click(cx.listener(|view, _, _, cx| {
                                            view.group_source = None;
                                            view.group_name.update(cx, TextInput::clear);
                                            view.error = None;
                                            cx.notify();
                                        })),
                                ),
                        )
                } else {
                    node.child(
                        actions()
                            .child(
                                button("vault-add-group", self.t(Text::VaultAddGroup), p, false)
                                    .on_click(cx.listener(|view, _, window, cx| {
                                        view.group_source = view.groups.keys().next().cloned();
                                        view.group_name.read(cx).focus_handle(cx).focus(window, cx);
                                        cx.notify();
                                    })),
                            )
                            .when(self.undo_group.is_some(), |row| {
                                row.child(
                                    button(
                                        "vault-undo-group",
                                        self.t(Text::VaultUndoGroup),
                                        p,
                                        false,
                                    )
                                    .on_click(
                                        cx.listener(|view, _, _, cx| view.change_group(true, cx)),
                                    ),
                                )
                            }),
                    )
                }
            })
            .when_some(self.api.as_ref(), |node, editor| {
                node.child(self.api_controls(editor, p, cx))
            })
            .when(client == Client::FlClash, |node| {
                node.child(
                    actions().child(
                        button(
                            "vault-strict-dns",
                            toggle_label(self.strict_dns, self.t(Text::VaultWindowsStrictDns)),
                            p,
                            false,
                        )
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.strict_dns = !view.strict_dns;
                            cx.notify();
                        })),
                    ),
                )
                .when(self.strict_dns, |node| {
                    node.child(detail(p, self.t(Text::VaultWindowsStrictDnsHelp)))
                })
            })
            .when(self.plaintext, |node| {
                node.child(detail(p, self.t(export_destination_hint(client))))
                    .when(client == Client::FlClash, |node| {
                        node.child(detail(p, self.t(Text::VaultFlClashExportHelp)))
                    })
                    .child(
                        actions().child(
                            button(
                                "vault-overwrite-export",
                                toggle_label(self.replace_export, self.t(Text::VaultOverwrite)),
                                p,
                                false,
                            )
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.replace_export = !view.replace_export;
                                cx.notify();
                            })),
                        ),
                    )
            })
            .child(
                actions()
                    .child(action(
                        self.copy_feedback.button(
                            ("vault-copy-config", 0),
                            self.language,
                            self.t(
                                if self.api.as_ref().is_some_and(surge_api::Editor::enabled)
                                    || redacted
                                {
                                    Text::VaultApiCopiedProfile
                                } else {
                                    Text::VaultCopyConfiguration
                                },
                            ),
                            p,
                            true,
                        ),
                        self.plaintext,
                        cx,
                        |view, _, cx| view.copy(false, cx),
                    ))
                    .child(action(
                        button(
                            "vault-export-config",
                            self.t(
                                if self.api.as_ref().is_some_and(surge_api::Editor::enabled) {
                                    Text::VaultApiPrivateExport
                                } else {
                                    Text::VaultExport
                                },
                            ),
                            p,
                            false,
                        ),
                        self.plaintext,
                        cx,
                        |view, window, cx| view.choose_export(window, cx),
                    ))
                    .when(self.slots.iter().any(|(key, _)| key.is_empty()), |node| {
                        node.child(action(
                            self.copy_feedback.button(
                                ("vault-copy-sub", 0),
                                self.language,
                                self.t(Text::VaultCopySubscription),
                                p,
                                false,
                            ),
                            self.plaintext,
                            cx,
                            |view, _, cx| view.copy(true, cx),
                        ))
                    }),
            )
            .when_some(self.copy_error, |row, error| {
                row.child(detail(p, self.t(error)).text_color(p.accent))
            })
            .when(!self.confirm_remove, |node| {
                node.child(actions().child(
                    button("vault-remove", self.t(Text::VaultRemove), p, false).on_click(
                        cx.listener(|view, _, _, cx| {
                            view.confirm_remove = true;
                            cx.notify();
                        }),
                    ),
                ))
            })
            .when(self.confirm_remove, |node| {
                node.child(detail(p, self.t(Text::VaultRemoveConfirm)))
                    .child(
                        actions()
                            .child(
                                button("vault-confirm-remove", self.t(Text::VaultRemove), p, false)
                                    .on_click(cx.listener(|view, _, _, cx| view.remove(cx))),
                            )
                            .child(
                                button("vault-cancel-remove", self.t(Text::Cancel), p, false)
                                    .on_click(cx.listener(|view, _, _, cx| {
                                        view.confirm_remove = false;
                                        cx.notify();
                                    })),
                            ),
                    )
            })
    }
}

impl Render for Templates {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.activation.is_none() {
            self.activation = Some(cx.observe_window_activation(window, |view, window, cx| {
                view.lock_if_idle(cx);
                if window.is_window_active() {
                    view.background_since = None;
                } else {
                    view.background_since.get_or_insert_with(Instant::now);
                }
            }));
        }
        let p = Palette::for_window(window, cx);
        let mut body = div()
            .id("template-vault")
            .flex()
            .flex_col()
            .gap_4()
            .min_w_0()
            .capture_any_mouse_down(cx.listener(|view, _, _, cx| view.activity(cx)))
            .on_scroll(cx.listener(|view, _, _, cx| view.activity(cx)))
            .capture_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, window, cx| {
                view.activity(cx);
                if view.editing && !view.confirm_lock && !event.is_held {
                    let find = view.edit_find.read(cx).focus_handle(cx);
                    let key = &event.keystroke;
                    if key.key == "f"
                        && if cfg!(target_os = "macos") {
                            key.modifiers.platform
                        } else {
                            key.modifiers.control
                        }
                    {
                        find.focus(window, cx);
                        cx.stop_propagation();
                    } else if key.key == "enter" && find.is_focused(window) {
                        view.find_in_template(window, cx);
                        cx.stop_propagation();
                    }
                }
                if view.vault.is_none()
                    && event.keystroke.key == "enter"
                    && !event.is_held
                    && !view.password.read(cx).value().is_empty()
                {
                    view.open(cx);
                    cx.stop_propagation();
                }
            }))
            .on_drop(cx.listener(|view, paths: &ExternalPaths, _, cx| {
                view.activity(cx);
                view.drop_paths(paths.paths(), cx);
            }))
            .when(!self.editing, |node| {
                node.child(heading(
                    localized(
                        self.language,
                        "Library management",
                        "模板库管理",
                        "ライブラリ管理",
                    ),
                    self.t(Text::VaultIntro),
                    p,
                ))
            })
            .when_some(self.error.as_ref(), |node, error| {
                node.child(
                    panel(p)
                        .p_3()
                        .text_color(rgb(0xc85448))
                        .child(error.clone()),
                )
            })
            .when_some(self.notice, |node, notice| {
                node.child(panel(p).p_3().text_color(p.accent).child(self.t(notice)))
            });
        if self.picking {
            return body.child(panel(p).p_4().child(detail(p, self.t(Text::VaultWorking))));
        }
        if self.vault.is_none() {
            return body.child(self.locked(p, cx));
        }
        if !self.editing {
            body = body.child(self.header(p, cx));
        }
        if self.confirm_lock {
            return body.child(
                card(p, self.t(Text::UnsavedChanges))
                    .child(detail(
                        p,
                        self.t(if self.editing {
                            Text::VaultLockEditHelp
                        } else {
                            Text::VaultLockSaveHelp
                        }),
                    ))
                    .child(
                        actions()
                            .child(
                                button("vault-cancel-lock", self.t(Text::Cancel), p, true)
                                    .on_click(cx.listener(|view, _, _, cx| {
                                        view.confirm_lock = false;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                button(
                                    "vault-discard-lock",
                                    self.t(Text::VaultDiscardAndLock),
                                    p,
                                    false,
                                )
                                .on_click(cx.listener(|view, _, _, cx| view.lock(false, cx))),
                            ),
                    ),
            );
        }
        if self.busy {
            return body.child(panel(p).p_4().child(detail(p, self.t(Text::VaultWorking))));
        }
        if self.editing {
            return body.child(self.editor(p, cx));
        }
        body.child(
            card(p, self.t(Text::VaultAddTemplate))
                .child(detail(p, self.t(Text::VaultImportHelp)))
                .child(self.clients(false, p, cx))
                .when(!self.queued_imports.is_empty(), |node| {
                    let label = match self.language {
                        Language::ZhCn => "导入已选文件",
                        Language::Ja => "選択したファイルをインポート",
                        _ => "Import selected files",
                    };
                    node.child(detail(p, self.queued_imports_label())).child(
                        actions().child(
                            button("vault-import-queued", label, p, true)
                                .on_click(cx.listener(|view, _, _, cx| view.import_queued(cx))),
                        ),
                    )
                })
                .child(actions().child(
                    button("vault-import-files", self.t(Text::VaultImport), p, false).on_click(
                        cx.listener(|view, _, window, cx| view.choose_files(true, window, cx)),
                    ),
                )),
        )
        .child(self.library(p, cx))
        .child(self.use_template(p, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct WorkspaceFixture(PathBuf);

    #[test]
    fn template_idle_ignores_brief_window_switches_but_checks_before_resume() {
        let min = |n: u64| Duration::from_secs(60 * n);
        let policy = TemplateLock::Adaptive;
        assert!(!expired(policy, min(12), Some(min(1))));
        assert!(expired(policy, min(6), Some(min(5))));
        assert!(expired(policy, min(15), None));
        assert!(expired(TemplateLock::Sensitive, min(1), None));
        assert!(!expired(TemplateLock::Relaxed, min(59), Some(min(35))));
        assert!(expired(TemplateLock::Custom(7), min(7), None));
        assert!(!expired(TemplateLock::Off, min(600), Some(min(300))));
    }

    #[test]
    fn template_original_can_be_copied_repeatedly_without_binding_urls() {
        let template = Template {
            name: "Example".into(),
            client: Client::Surge,
            content: "[Proxy Group]\n测试 = smart, policy-path={{SUBSCRIPTION_1}}\n".into(),
        };
        assert!(vault::template::render(&template, &BTreeMap::new()).is_err());
        let slots = BTreeMap::from([("SUBSCRIPTION_1".into(), "https://example.org/nodes".into())]);
        let rendered = vault::template::render(&template, &slots).unwrap();
        assert!(rendered.contains("https://example.org/nodes"));
        for text in [
            template.content.as_str(),
            rendered.as_str(),
            template.content.as_str(),
        ] {
            let item = ClipboardItem::new_string(text.to_owned());
            assert!(clipboard_matches(text, item.text().as_deref()));
        }
    }

    #[test]
    fn template_copy_requires_full_clipboard_readback() {
        let draft = "[Rule]\nFINAL,DIRECT\n";
        assert!(clipboard_matches(draft, Some(draft)));
        assert!(clipboard_matches(draft, Some("[Rule]\r\nFINAL,DIRECT\r\n")));
        assert!(!clipboard_matches(draft, Some("[Rule]\n")));
        assert!(!clipboard_matches(draft, Some(draft.trim_end())));
        assert!(!clipboard_matches(draft, None));
        assert!(!clipboard_matches(draft, Some("previous")));
    }

    impl WorkspaceFixture {
        fn new() -> Self {
            let nonce = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
                "script-hub-template-{}-{nonce}",
                std::process::id()
            ));
            std::fs::create_dir(&root).unwrap();
            Self(root)
        }
    }

    impl Drop for WorkspaceFixture {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn only_a_single_vault_drop_selects_an_encrypted_source() {
        assert!(dropped_vault(&[PathBuf::from("example.VaUlT")]));
        assert!(!dropped_vault(&[PathBuf::from("example.yaml")]));
        assert!(!dropped_vault(&[
            PathBuf::from("example.vault"),
            PathBuf::from("other.vault"),
        ]));
    }

    #[test]
    fn external_open_imports_only_after_authentication_in_the_current_session() {
        const PASSWORD: &str = "synthetic external template test password";
        let workspace = WorkspaceFixture::new();
        let source_path = workspace.0.join("external.vault");
        let original = vault::create(Library { templates: vec![] }, PASSWORD)
            .unwrap()
            .seal()
            .unwrap();
        vault::write_private(&source_path, &original, false).unwrap();
        let source = Source::External(source_path.clone());
        let store = ManagedStore::new(&workspace.0).unwrap();
        let generation = AtomicU64::new(1);
        assert!(matches!(
            unlock_source(
                &source,
                "incorrect synthetic password",
                Some(&store),
                &generation,
                1,
            ),
            Err(VaultError::Authentication)
        ));
        assert!(!store.library(false).exists());
        assert!(matches!(
            unlock_source(&source, PASSWORD, Some(&store), &generation, 0),
            Err(VaultError::Io)
        ));
        assert!(!store.library(false).exists());
        assert!(matches!(
            unlock_source(&source, PASSWORD, Some(&store), &generation, 1),
            Ok(Completed::Opened(_, Some(path))) if path == store.library(false)
        ));
        assert_eq!(vault::read_bounded(&source_path).unwrap(), original);
        assert_eq!(
            vault::read_bounded(&store.library(false)).unwrap(),
            original
        );
        assert!(matches!(
            unlock_source(&source, PASSWORD, None, &generation, 1),
            Ok(Completed::Opened(_, None))
        ));
    }
}
