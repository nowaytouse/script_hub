//! Prepare a complete profile in memory. Opening an existing Surge file never
//! writes it, discovers other files or fetches its URLs.
use super::{
    Palette, button,
    chrome::choice,
    input::{Edited, TextInput},
    panel,
    templates::{clipboard_matches, expired},
};
use crate::desktop::template_paths::{configuration_export_path, safe_export_destination};
use crate::runtime::settings::{self, Language, TemplateLock};
use crate::vault::{
    self, Client, Template, VaultError,
    template::{
        delivery::{
            self, Invalid, Prepared,
            profile::{self, Fields, Local},
        },
        release::{self, Candidate, Issue, Release},
        surge_api,
    },
};
use gpui::{
    App, ClipboardItem, Context, Div, Entity, Focusable, FontWeight, PathPromptOptions,
    ScrollHandle, Stateful, Subscription, Task, Window, div, prelude::*, px, rgb,
};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

mod form;
mod view;
use form::{Form, Opened};

const CLIENTS: [(Client, &str); 4] = [
    (Client::Surge, "Surge"),
    (Client::FlClash, "FlClash RS"),
    (Client::Shadowrocket, "Shadowrocket"),
    (Client::SingBox, "sing-box"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Notice {
    Idle,
    Modified,
    Copied,
    CopyFailed,
    Saved,
    SaveFailed,
    Cancelled,
    Existing,
    Unsafe,
    Rotated,
    KeyCopied,
    SecretCopied,
    MtRotated,
    Loaded,
    OpenFailed,
    InvalidFile,
    NotEditable,
    Restored,
    Added,
    Removed,
    UndoRemove,
    #[cfg(target_os = "macos")]
    Replaced,
    #[cfg(target_os = "macos")]
    Recovered,
    #[cfg(target_os = "macos")]
    Conflict,
    #[cfg(target_os = "macos")]
    Review,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Update {
    Idle,
    Checking,
    Current,
    Applied,
    Error(Issue),
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Gate {
    Ready,
    Opening,
    Incorrect,
    Damaged,
    Expired,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Detail {
    Tests,
    Certificate,
    Telegram,
    Check,
}

pub(super) struct Delivery {
    language: Language,
    passphrase: Entity<TextInput>,
    gate: Gate,
    release: Option<Release>,
    candidate: Option<Arc<Candidate>>,
    code_status: Update,
    code_manifest: Option<release::Manifest>,
    status: Update,
    checked: Option<Instant>,
    client: Client,
    form: Option<Form>,
    file: Option<Opened>,
    detail: Option<Detail>,
    scroll: ScrollHandle,
    windows_dns: bool,
    revealed: bool,
    visible_urls: bool,
    visible_detail: Option<Detail>,
    confirm: bool,
    notice: Notice,
    preview: Option<Result<Prepared, Invalid>>,
    validating: Option<Task<()>>,
    saving: bool,
    revision: u64,
    session: u64,
    policy: TemplateLock,
    last: Instant,
    inactive: Option<Instant>,
    activation: Option<Subscription>,
    _clock: Task<()>,
}

fn storage_dir() -> Option<PathBuf> {
    Some(settings::preferences_path().ok()?.parent()?.to_owned())
}
fn cache_path() -> Option<PathBuf> {
    Some(storage_dir()?.join("PublicTemplates").join("verified.hubt"))
}

impl Delivery {
    pub(super) fn new(language: Language, policy: TemplateLock, cx: &mut Context<Self>) -> Self {
        let passphrase = cx.new(|cx| TextInput::new("", true, cx));
        cx.subscribe(&passphrase, |view, _, _: &Edited, cx| {
            if view.gate == Gate::Opening {
                view.session += 1;
            }
            view.gate = Gate::Ready;
            cx.notify();
        })
        .detach();
        let clock = cx.spawn(async |view, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                if view.update(cx, Self::expire).is_err() {
                    break;
                }
            }
        });
        Self {
            language,
            passphrase,
            gate: Gate::Ready,
            release: None,
            candidate: None,
            code_status: Update::Idle,
            code_manifest: None,
            status: Update::Idle,
            checked: None,
            client: Client::Surge,
            form: None,
            file: None,
            detail: None,
            scroll: ScrollHandle::default(),
            windows_dns: false,
            revealed: false,
            visible_urls: false,
            visible_detail: None,
            confirm: false,
            notice: Notice::Idle,
            preview: None,
            validating: None,
            saving: false,
            revision: 0,
            session: 0,
            policy,
            last: Instant::now(),
            inactive: None,
            activation: None,
            _clock: clock,
        }
    }
    pub(super) fn saving(&self) -> bool {
        self.saving
    }
    pub(super) fn set_language(&mut self, language: Language, cx: &mut Context<Self>) {
        self.language = language;
        cx.notify();
    }
    pub(super) fn set_policy(&mut self, policy: TemplateLock, cx: &mut Context<Self>) {
        self.policy = policy;
        self.expire(cx);
    }
    pub(super) fn conceal(&mut self, cx: &mut Context<Self>) {
        if self.revealed {
            self.toggle_mask(cx);
        }
        self.hide_details(cx);
        if self.visible_urls {
            self.toggle_urls(cx);
        }
    }
    fn toggle_urls(&mut self, cx: &mut Context<Self>) {
        self.visible_urls = !self.visible_urls;
        if let Some(form) = &self.form {
            for field in form
                .urls
                .iter()
                .chain(form.removed.iter().map(|(_, g)| &g.address))
                .chain(form.extra.iter().map(|g| &g.address))
            {
                field.update(cx, |i, cx| i.set_masked(!self.visible_urls, cx));
            }
        }
        cx.notify();
    }

    fn hide_details(&mut self, cx: &mut Context<Self>) {
        if self.visible_detail.is_some() {
            self.reveal_detail(None, cx);
        }
    }
    fn reveal_detail(&mut self, next: Option<Detail>, cx: &mut Context<Self>) {
        self.visible_detail = if self.visible_detail == next {
            None
        } else {
            next
        };
        if let Some(f) = &self.form {
            for field in &f.tests {
                field.update(cx, |i, cx| {
                    i.set_masked(self.visible_detail != Some(Detail::Tests), cx)
                });
            }
            f.hosts.update(cx, |i, cx| {
                i.set_masked(self.visible_detail != Some(Detail::Certificate), cx)
            });
        }
        cx.notify();
    }
    fn toggle_mask(&mut self, cx: &mut Context<Self>) {
        self.revealed = !self.revealed;
        if let Some(f) = &self.form {
            f.password
                .update(cx, |input, cx| input.set_masked(!self.revealed, cx));
        }
        cx.notify();
    }

    fn expire(&mut self, cx: &mut Context<Self>) {
        if expired(
            self.policy,
            self.last.elapsed(),
            self.inactive.map(|t| t.elapsed()),
        ) && (self.release.is_some()
            || self.gate == Gate::Opening
            || !self.passphrase.read(cx).value().is_empty())
        {
            self.close(Gate::Expired, cx);
        }
    }
    fn close(&mut self, gate: Gate, cx: &mut Context<Self>) {
        self.session += 1;
        self.revision += 1;
        self.conceal(cx);
        self.passphrase.update(cx, TextInput::clear);
        if let Some(f) = self.form.take() {
            f.clear(cx);
        }
        if let Some(file) = self.file.take() {
            file.previous.clear(cx);
        }
        self.checked = None;
        self.release = None;
        self.candidate = None;
        self.code_status = Update::Idle;
        self.code_manifest = None;
        self.gate = gate;
        self.status = Update::Idle;
        self.preview = None;
        self.validating = None;
        self.client = Client::Surge;
        self.detail = None;
        self.confirm = false;
        self.windows_dns = false;
        self.notice = Notice::Idle;
        cx.notify();
    }

    pub(super) fn prefetch(&mut self, cx: &mut Context<Self>) {
        if self.release.is_some()
            || self.gate == Gate::Opening
            || self.status == Update::Checking
            || self.code_status == Update::Checking
            || self
                .checked
                .is_some_and(|at| at.elapsed() < Duration::from_secs(30))
        {
            return;
        }
        self.status = Update::Checking;
        self.code_status = Update::Idle;
        self.code_manifest = None;
        let session = self.session;
        let work = cx
            .background_executor()
            .spawn(async move { release::fetch_locked(cache_path().as_deref()) });
        cx.spawn(async move |view, cx| {
            let result = work.await;
            let _ = view.update(cx, |this, cx| {
                if this.session != session || this.release.is_some() {
                    return;
                }
                this.checked = Some(Instant::now());
                this.status = match result {
                    Ok(candidate) => {
                        this.candidate = candidate.map(Arc::new);
                        Update::Current
                    }
                    Err(issue) => Update::Error(issue),
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn reveal_public_code(&mut self, cx: &mut Context<Self>) {
        if self.release.is_some()
            || self.gate == Gate::Opening
            || self.status == Update::Checking
            || self.code_status == Update::Checking
        {
            return;
        }
        self.code_status = Update::Checking;
        self.code_manifest = None;
        let session = self.session;
        let candidate = self.candidate.clone();
        let work = cx.background_executor().spawn(async move {
            release::local_code(cache_path().as_deref(), candidate.as_deref())
        });
        cx.spawn(async move |view, cx| {
            let result = work.await;
            let _ = view.update(cx, |this, cx| {
                if this.session != session || this.release.is_some() {
                    return;
                }
                this.code_status = match result {
                    Ok((path, manifest)) => {
                        this.code_manifest = Some(manifest);
                        cx.reveal_path(&path);
                        Update::Current
                    }
                    Err(issue) => Update::Error(issue),
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn use_offline(&mut self, cx: &mut Context<Self>) {
        self.session += 1;
        self.candidate = None;
        self.code_status = Update::Idle;
        self.code_manifest = None;
        self.checked = Some(Instant::now());
        self.status = Update::Idle;
        self.gate = Gate::Ready;
        cx.notify();
    }

    fn open(&mut self, cx: &mut Context<Self>) {
        if self.gate == Gate::Opening
            || self.release.is_some()
            || self.status == Update::Checking
            || self.code_status == Update::Checking
        {
            return;
        }
        let key = Zeroizing::new(self.passphrase.read(cx).value().to_owned());
        if key.is_empty() {
            self.gate = Gate::Incorrect;
            cx.notify();
            return;
        }
        self.gate = Gate::Opening;
        let session = self.session;
        let candidate = self.candidate.clone();
        let work = cx.background_executor().spawn(async move {
            let path = cache_path();
            match candidate {
                Some(candidate) => release::open_downloaded(path.as_deref(), &candidate, &key),
                None => release::open(path.as_deref(), &key),
            }
        });
        cx.spawn(async move |view, cx| {
            let result = work.await;
            let _ = view.update(cx, |this, cx| {
                this.expire(cx);
                if session != this.session {
                    return;
                }
                match result {
                    Ok(templates) => {
                        this.status = templates.warning.map_or(Update::Idle, Update::Error);
                        this.release = Some(templates);
                        this.gate = Gate::Ready;
                        let Some(Ok((fields, _))) =
                            this.current().map(|t| profile::settings(&t.content))
                        else {
                            this.close(Gate::Damaged, cx);
                            return;
                        };
                        this.form = Some(Form::new(fields, None, cx));
                        this.changed(cx);
                        this.notice = Notice::Idle;
                    }
                    Err(error) => {
                        this.gate =
                            if matches!(error, VaultError::Password | VaultError::Authentication) {
                                Gate::Incorrect
                            } else {
                                Gate::Damaged
                            };
                        this.passphrase.update(cx, TextInput::clear);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let Some(release) = self.release.as_ref() else {
            return;
        };
        if self.status == Update::Checking {
            return;
        }
        if self
            .checked
            .is_some_and(|at| at.elapsed() < Duration::from_secs(30))
        {
            if self.status == Update::Idle {
                self.status = Update::Current;
            }
            cx.notify();
            return;
        }
        let Some(path) = cache_path() else {
            self.status = Update::Error(Issue::Storage);
            cx.notify();
            return;
        };
        self.status = Update::Checking;
        let session = self.session;
        let manifest = release.manifest.clone();
        let key = Zeroizing::new(self.passphrase.read(cx).value().to_owned());
        let task = cx
            .background_executor()
            .spawn(async move { release::refresh(&path, &manifest, &key) });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |this, cx| {
                this.expire(cx);
                if this.session != session {
                    return;
                }
                this.status = match result {
                    Ok(Some(release)) => {
                        this.release = Some(release);
                        this.checked = Some(Instant::now());
                        this.changed(cx);
                        Update::Applied
                    }
                    Ok(None) => {
                        this.checked = Some(Instant::now());
                        Update::Current
                    }
                    Err(e) => Update::Error(e),
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn current(&self) -> Option<&Template> {
        self.release
            .as_ref()?
            .library
            .library()
            .templates
            .iter()
            .find(|t| t.client == self.client)
    }
    fn select(&mut self, client: Client, cx: &mut Context<Self>) {
        if self.client == client || self.file.is_some() {
            return;
        }
        self.detail = None;
        self.conceal(cx);
        self.client = client;
        self.changed(cx);
    }

    fn rotate(&mut self, cx: &mut Context<Self>) {
        self.conceal(cx);
        let key = surge_api::generate()
            .map(|mut s| std::mem::take(&mut *s))
            .unwrap_or_default();
        if let Some(f) = &self.form {
            f.password.update(cx, |input, cx| input.set_value(key, cx));
        }
        self.changed(cx);
        self.notice = Notice::Rotated;
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.revision += 1;
        self.confirm = false;
        self.preview = None;
        self.notice = Notice::Modified;
        let revision = self.revision;
        self.validating = Some(cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(110))
                .await;
            let Ok(draft) = view.update(cx, |this, cx| this.draft(cx)) else {
                return;
            };
            let preview = cx
                .background_executor()
                .spawn(async move { draft.and_then(delivery::Draft::prepare) })
                .await;
            let _ = view.update(cx, |this, cx| {
                if revision == this.revision && this.release.is_some() {
                    this.preview = Some(preview);
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }
    fn output(&self, cx: &App) -> Result<Zeroizing<String>, Invalid> {
        let Some(Ok(ready)) = &self.preview else {
            return Err(Invalid::Template);
        };
        let body = ready.output(self.key(cx))?;
        if body.len() != ready.bytes {
            return Err(Invalid::Template);
        }
        Ok(body)
    }

    fn copy(&mut self, only_key: bool, cx: &mut Context<Self>) {
        self.expire(cx);
        if self.release.is_none() {
            return;
        }
        let expected = if only_key {
            let Some(key) = self.key(cx).filter(|k| surge_api::valid(k)) else {
                return;
            };
            Zeroizing::new(key.to_owned())
        } else {
            let Ok(output) = self.output(cx) else {
                self.changed(cx);
                return;
            };
            output
        };
        self.copy_value(
            expected,
            if only_key {
                Notice::KeyCopied
            } else {
                Notice::Copied
            },
            cx,
        );
    }
    fn copy_mt(&mut self, cx: &mut Context<Self>) {
        self.expire(cx);
        if let Some(f) = &self.form
            && f.mt
            && profile::valid_secret(f.secret.read(cx).value())
        {
            let secret = Zeroizing::new(f.secret.read(cx).value().to_owned());
            self.copy_value(secret, Notice::SecretCopied, cx);
        }
    }
    fn copy_value(&mut self, expected: Zeroizing<String>, done: Notice, cx: &mut Context<Self>) {
        self.confirm = false;
        cx.write_to_clipboard(ClipboardItem::new_string(expected.to_string()));
        let actual = cx
            .read_from_clipboard()
            .and_then(|v| v.text())
            .map(Zeroizing::new);
        self.notice = if !clipboard_matches(&expected, actual.as_deref().map(String::as_str)) {
            Notice::CopyFailed
        } else {
            done
        };
        cx.notify();
    }

    fn save(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.saving || !matches!(self.preview, Some(Ok(_))) {
            return;
        }
        let revision = self.revision;
        let client = self.client;
        let dir = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let ext = match client {
            Client::SingBox => "json",
            Client::FlClash => "yaml",
            _ => "conf",
        };
        let prompt = cx.prompt_for_new_path(&dir, Some(&format!("ScriptHub.{ext}")));
        self.saving = true;
        cx.spawn_in(window, async move |view, cx| {
            let response = prompt.await;
            let _ = view.update_in(cx, |this, _, cx| {
                this.saving = false;
                this.expire(cx);
                if this.revision != revision {
                    this.notice = Notice::Cancelled;
                    cx.notify();
                    return;
                }
                this.notice = match response {
                    Ok(Ok(Some(path))) => {
                        if let Some(path) = configuration_export_path(&path, client)
                            && safe_export_destination(&path, None)
                            && let Ok(result) = this.output(cx)
                        {
                            match vault::write_private(&path, result.as_bytes(), false) {
                                Ok(()) => Notice::Saved,
                                Err(VaultError::AlreadyExists) => Notice::Existing,
                                Err(_) => Notice::SaveFailed,
                            }
                        } else {
                            Notice::Unsafe
                        }
                    }
                    Ok(Ok(None)) => Notice::Cancelled,
                    _ => Notice::SaveFailed,
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn can_open(&self) -> bool {
        self.release.is_some()
            && self.client == Client::Surge
            && self.file.is_none()
            && !self.saving
    }
    fn choose(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !self.can_open() {
            return;
        }
        let revision = self.revision;
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        self.saving = true;
        cx.spawn_in(window, async move |view, cx| {
            let response = prompt.await;
            let _ = view.update_in(cx, |this, _, cx| {
                this.saving = false;
                this.expire(cx);
                if this.revision != revision {
                    return;
                }
                match response {
                    Ok(Ok(Some(paths))) => this.load(&paths, cx),
                    Ok(Ok(None)) => this.notice = Notice::Cancelled,
                    _ => this.notice = Notice::OpenFailed,
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn load(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        self.expire(cx);
        if !self.can_open() {
            return;
        }
        let [path] = paths else {
            self.notice = Notice::InvalidFile;
            cx.notify();
            return;
        };
        let path = path.clone();
        let revision = self.revision;
        self.saving = true;
        let task = cx.background_executor().spawn(async move {
            let source = Local::read(&path)?;
            let fields = profile::settings(&source.original.content)?.0;
            Ok::<_, Invalid>((path, source, fields))
        });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |this, cx| {
                this.saving = false;
                this.expire(cx);
                if this.revision != revision {
                    cx.notify();
                    return;
                }
                match result {
                    Ok((_path, source, fields)) => {
                        this.conceal(cx);
                        let Some(previous) =
                            this.form.replace(Form::new(fields, Some(&source), cx))
                        else {
                            return;
                        };
                        this.file = Some(Opened {
                            #[cfg(target_os = "macos")]
                            path: _path,
                            #[cfg(target_os = "macos")]
                            replaced: None,
                            source,
                            migrate: false,
                            previous,
                        });
                        this.detail = None;
                        this.changed(cx);
                        this.notice = Notice::Loaded;
                    }
                    Err(Invalid::Managed) => this.notice = Notice::NotEditable,
                    Err(Invalid::Open) => this.notice = Notice::OpenFailed,
                    Err(_) => this.notice = Notice::InvalidFile,
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn detach_file(&mut self, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        self.conceal(cx);
        if let Some(opened) = self.file.take() {
            if let Some(f) = self.form.replace(opened.previous) {
                f.clear(cx);
            }
            self.detail = None;
            self.changed(cx);
            self.notice = Notice::Restored;
        }
    }

    #[cfg(target_os = "macos")]
    fn replace(&mut self, cx: &mut Context<Self>) {
        use delivery::exchange::{Problem, replace};
        self.expire(cx);
        if self.saving {
            return;
        }
        let Some(file) = self.file.as_ref() else {
            return;
        };
        let undo = file.replaced.is_some();
        if self.status == Update::Checking {
            return;
        }
        let out = if undo {
            Zeroizing::default()
        } else if let Ok(out) = self.output(cx) {
            out
        } else {
            self.changed(cx);
            return;
        };
        if !undo && *out == file.source.original.content {
            return;
        }
        if !self.confirm {
            self.conceal(cx);
            self.confirm = true;
            cx.notify();
            return;
        }
        self.confirm = false;
        let Some(storage) = storage_dir() else {
            self.notice = Notice::Unsafe;
            cx.notify();
            return;
        };
        let before = Zeroizing::new(file.source.original.content.clone());
        let (expected, output) = if let Some(after) = &file.replaced {
            (after.clone(), before)
        } else {
            (before, out)
        };
        let path = file.path.clone();
        let revision = self.revision;
        let backup = (!undo).then(|| storage.join("ProfileRecovery"));
        self.saving = true;
        let task = cx.background_executor().spawn(async move {
            replace(&path, &expected, &output, backup.as_deref()).map(|()| output)
        });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |this, cx| {
                this.saving = false;
                cx.notify();
                if this.revision != revision {
                    return;
                }
                this.notice = match result {
                    Ok(output) => {
                        if let Some(file) = &mut this.file {
                            file.replaced = (!undo).then_some(output);
                        }
                        if undo {
                            Notice::Recovered
                        } else {
                            Notice::Replaced
                        }
                    }
                    Err(Problem::Changed) => Notice::Conflict,
                    Err(Problem::Io) => Notice::SaveFailed,
                    Err(Problem::Unsafe) => Notice::Unsafe,
                    Err(Problem::Inspect) => Notice::Review,
                };
            });
        })
        .detach();
        cx.notify();
    }
}
