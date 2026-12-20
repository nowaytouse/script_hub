use super::{CopyFeedback, Palette, button, input::TextInput, panel};
use crate::desktop::i18n::{Text, text};
use crate::pipeline::source_registry::{self, Registration};
use crate::runtime::settings::Language;
use crate::{general_update, vault};
use gpui::{Context, Entity, Render, Window, div, prelude::*, px};
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use zeroize::Zeroizing;

fn editable_url(url: &str) -> bool {
    url.starts_with("https://raw.githubusercontent.com/")
        && url.ends_with(".list")
        && url.len() <= 2048
        && !url
            .bytes()
            .any(|b| matches!(b, b'?' | b'#' | b'@' | b'%' | b'\\' | b' '))
}

fn checked_engine(path: &std::path::Path) -> Option<PathBuf> {
    let executable = crate::relay::engine::resolve_selected_engine(path).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if executable.metadata().ok()?.permissions().mode() & 0o111 == 0 {
            return None;
        }
    }
    Some(executable)
}

fn resolve_singbox(value: &str) -> Option<PathBuf> {
    let value = value.trim();
    if !(matches!(value, "" | "sing-box") || cfg!(windows) && value == "sing-box.exe") {
        return checked_engine(std::path::Path::new(value));
    }
    // Finder has a minimal PATH. Don't search the working directory or arbitrary user folders.
    #[cfg(target_os = "macos")]
    {
        ["/opt/homebrew", "/usr/local"]
            .into_iter()
            .find_map(|prefix| {
                let prefix = std::path::Path::new(prefix);
                let engine = checked_engine(&prefix.join("bin/sing-box"))?;
                (engine.starts_with(prefix.join("Cellar/sing-box"))
                    && engine.ends_with("bin/sing-box"))
                .then_some(engine)
            })
    }
    #[cfg(not(target_os = "macos"))]
    {
        let name = if cfg!(windows) {
            "sing-box.exe"
        } else {
            "sing-box"
        };
        std::env::split_paths(&std::env::var_os("PATH")?)
            .filter(|directory| directory.is_absolute())
            .find_map(|directory| checked_engine(&directory.join(name)))
    }
}

fn needs_external_review(diff: &str) -> bool {
    diff.contains("[Diff truncated.")
        || diff.contains("Binary files ")
        || diff.contains("GIT binary patch")
}

fn manifest_hash(root: &std::path::Path, path: &std::path::Path) -> Result<Vec<u8>, String> {
    Ok(Sha256::digest(std::fs::read(root.join(path)).map_err(|e| e.to_string())?).to_vec())
}

fn change_touches(change: &crate::runtime::repository::Change, path: &std::path::Path) -> bool {
    std::path::Path::new(&change.path) == path
        || change
            .previous_path
            .as_deref()
            .is_some_and(|p| std::path::Path::new(p) == path)
}

fn ensure_clean_manifest(root: &std::path::Path, path: &std::path::Path) -> Result<(), String> {
    let status = crate::runtime::repository::snapshot(root)?;
    if status
        .changes
        .iter()
        .any(|change| change_touches(change, path))
    {
        return Err("This source manifest already has changes; review it independently before editing here.".into());
    }
    Ok(())
}

enum Refresh {
    Dns,
    All(PathBuf),
}

pub(super) struct RuleSources {
    root: Option<PathBuf>,
    language: Language,
    password: Entity<TextInput>,
    url: Entity<TextInput>,
    singbox: Entity<TextInput>,
    filter: Entity<TextInput>,
    lookup: Entity<TextInput>,
    registry: Vec<Registration>,
    registry_error: Option<String>,
    registry_generation: u64,
    page: usize,
    copy_feedback: CopyFeedback,
    open: bool,
    names: Vec<String>,
    selected: Option<String>,
    inspection: Option<general_update::TemplateContributors>,
    pending: Option<(bool, String, String)>,
    message: Option<String>,
    busy: bool,
    generation: u64,
    reviewed_tree: Option<String>,
    review: Option<String>,
    pending_refresh: Option<Refresh>,
    confirm_publish: bool,
    external_review: bool,
    edited_paths: BTreeSet<PathBuf>,
    edited_hashes: HashMap<PathBuf, Vec<u8>>,
    source_review: Option<(String, String)>,
    confirm_record: bool,
}

impl RuleSources {
    pub(super) fn new(
        language: Language,
        singbox: Entity<TextInput>,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter =
            cx.new(|cx| TextInput::new(text(language, Text::RuleSourcesSearch), false, cx));
        cx.observe(&filter, |_, _, cx| cx.notify()).detach();
        let lookup = cx.new(|cx| TextInput::new(text(language, Text::RegistrySearch), false, cx));
        cx.observe(&lookup, |view, _, cx| {
            view.page = 0;
            cx.notify();
        })
        .detach();
        Self {
            lookup,
            registry: Vec::new(),
            registry_error: None,
            registry_generation: 0,
            page: 0,
            copy_feedback: CopyFeedback::default(),
            root: None,
            language,
            password: cx
                .new(|cx| TextInput::new(text(language, Text::RuleSourcesPassword), true, cx)),
            url: cx.new(|cx| {
                TextInput::new("https://raw.githubusercontent.com/.../file.list", false, cx)
            }),
            singbox,
            filter,
            open: false,
            names: Vec::new(),
            selected: None,
            inspection: None,
            pending: None,
            message: None,
            busy: false,
            generation: 0,
            reviewed_tree: None,
            review: None,
            pending_refresh: None,
            confirm_publish: false,
            external_review: false,
            edited_paths: BTreeSet::new(),
            edited_hashes: HashMap::new(),
            source_review: None,
            confirm_record: false,
        }
    }
    pub(super) fn set_root(&mut self, root: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.root != root {
            self.root = root;
            self.registry_generation += 1;
            self.registry.clear();
            self.registry_error = None;
            if self.open {
                self.reload_registry(cx);
            }
            self.names.clear();
            self.selected = None;
            self.inspection = None;
            self.pending = None;
            self.reviewed_tree = None;
            self.review = None;
            self.pending_refresh = None;
            self.confirm_publish = false;
            self.external_review = false;
            self.edited_paths.clear();
            self.edited_hashes.clear();
            self.source_review = None;
            self.confirm_record = false;
            self.generation += 1;
            cx.notify();
        }
    }
    pub(super) fn set_language(&mut self, language: Language, cx: &mut Context<Self>) {
        self.language = language;
        self.lookup.update(cx, |input, cx| {
            input.set_placeholder(text(language, Text::RegistrySearch), cx)
        });
        let placeholder = text(language, Text::RuleSourcesPassword);
        self.password
            .update(cx, |input, cx| input.set_placeholder(placeholder, cx));
        self.filter.update(cx, |input, cx| {
            input.set_placeholder(text(language, Text::RuleSourcesSearch), cx)
        });
        cx.notify();
    }
    fn reload_registry(&mut self, cx: &mut Context<Self>) {
        let root = self.root.clone();
        self.registry_generation += 1;
        let generation = self.registry_generation;
        let task = cx.background_executor().spawn(async move {
            match root {
                Some(root) => source_registry::load(&root),
                None => source_registry::bundled(),
            }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |view, cx| {
                if generation != view.registry_generation {
                    return;
                }
                view.copy_feedback = CopyFeedback::default();
                view.registry.clear();
                view.page = 0;
                view.registry_error = None;
                match result {
                    Ok(rows) => view.registry = rows,
                    Err(error) => view.registry_error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn registry_panel(&self, p: Palette, cx: &mut Context<Self>) -> gpui::Div {
        const PAGE_SIZE: usize = 5;
        let tr = |key| text(self.language, key);
        let key = source_registry::search_key(self.lookup.read(cx).value());
        let hits: Vec<_> = self
            .registry
            .iter()
            .enumerate()
            .filter(|(_, row)| row.matches(&key))
            .collect();
        let pages = hits.len().div_ceil(PAGE_SIZE).max(1);
        let page = self.page.min(pages - 1);
        let header = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(format!(
                "{}   {} / {}",
                tr(Text::RegistryTitle),
                hits.len(),
                self.registry.len()
            ))
            .child(div().flex_1())
            .when(page > 0, |row| {
                row.child(
                    button("registry-prev", tr(Text::RegistryPrev), p, false).on_click(
                        cx.listener(move |view, _, _, cx| {
                            view.page = page.saturating_sub(1);
                            cx.notify();
                        }),
                    ),
                )
            })
            .when(pages > 1, |row| {
                row.child(format!("{} / {pages}", page + 1))
            })
            .when(page + 1 < pages, |row| {
                row.child(
                    button("registry-next", tr(Text::RegistryNext), p, false).on_click(
                        cx.listener(move |view, _, _, cx| {
                            view.page = page + 1;
                            cx.notify();
                        }),
                    ),
                )
            })
            .when(self.root.is_some(), |row| {
                row.child(
                    button("registry-reload", tr(Text::RegistryReload), p, false)
                        .on_click(cx.listener(|view, _, _, cx| view.reload_registry(cx))),
                )
            });
        let mut body = div()
            .flex()
            .flex_col()
            .gap_2()
            .min_w_0()
            .child(header)
            .child(self.lookup.clone());
        if let Some(error) = &self.registry_error {
            return body.child(error.clone());
        }
        if hits.is_empty() {
            return body.child(
                div()
                    .text_sm()
                    .text_color(p.muted)
                    .child(tr(Text::RegistryEmpty)),
            );
        }
        for (index, entry) in hits.into_iter().skip(page * PAGE_SIZE).take(PAGE_SIZE) {
            let url = entry.url.clone();
            let file = url.rsplit('/').next().unwrap_or_default();
            let mut row = div()
                .flex()
                .items_center()
                .gap_2()
                .border_b_1()
                .border_color(p.border)
                .py_1()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .text_sm()
                        .child(div().truncate().child(format!(
                            "{}:{}{}    {file}",
                            entry.category,
                            entry.line,
                            entry.usage.label()
                        )))
                        .child(div().truncate().text_color(p.muted).child(url.clone())),
                );
            if entry.usage.routes()
                && let Some(name) = self.names.iter().find(|name| {
                    general_update::template_categories(name)
                        .1
                        .contains(&entry.category.as_str())
                })
            {
                let name = name.clone();
                row = row.child(
                    button(
                        ("registry-open", index),
                        format!("{} ›", name),
                        p,
                        self.selected.as_ref() == Some(&name),
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if !view.busy {
                            view.filter
                                .update(cx, |input, cx| input.set_value(name.clone(), cx));
                            view.inspect(name.clone(), cx);
                        }
                    })),
                );
            }
            if entry.redacted {
                body = body.child(row);
                continue;
            }
            let copy = ("registry-copy", index);
            body = body.child(
                row.child(
                    self.copy_feedback
                        .button(copy, self.language, tr(Text::RegistryCopy), p, false)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(url.clone()));
                            if cx
                                .read_from_clipboard()
                                .and_then(|item| item.text())
                                .as_deref()
                                == Some(url.as_str())
                            {
                                view.copy_feedback.mark(copy, cx);
                            } else {
                                view.copy_feedback = CopyFeedback::default();
                                view.message =
                                    Some(text(view.language, Text::VaultClipboardFailed).into());
                                cx.notify();
                            }
                        })),
                ),
            );
        }
        body
    }

    fn unlock(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.root.is_none() {
            return;
        }
        let password = Zeroizing::new(self.password.read(cx).value().to_owned());
        self.password
            .update(cx, |input, cx| input.set_value(String::new(), cx));
        self.busy = true;
        self.reviewed_tree = None;
        self.review = None;
        self.external_review = false;
        let generation = self.generation;
        let task = cx.background_executor().spawn(async move {
            let unlocked = vault::unlock(include_bytes!("../../assets/templates.vault"), &password)
                .map_err(|_| "Cannot unlock the public template".to_string())?;
            let template = unlocked
                .library()
                .templates
                .iter()
                .find(|item| item.client == vault::Client::Surge)
                .ok_or("Surge template unavailable")?;
            vault::template::final_ruleset_references(template)
                .map_err(|_| "Cannot inspect template references".to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |view, cx| {
                view.busy = false;
                if view.generation == generation {
                    match result {
                        Ok(refs) => {
                            view.names = refs.names;
                            view.message = (refs.unsupported_count > 0).then(|| {
                                format!(
                                    "{} {}",
                                    text(view.language, Text::RuleSourcesUnsupported),
                                    refs.unsupported_count
                                )
                            });
                        }
                        Err(error) => view.message = Some(error),
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn inspect(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else {
            return;
        };
        if self.busy || !self.names.contains(&name) {
            return;
        }
        self.selected = Some(name.clone());
        self.inspection = None;
        self.pending = None;
        self.busy = true;
        self.generation += 1;
        let generation = self.generation;
        let task = cx
            .background_executor()
            .spawn(async move { general_update::template_contributors(&root, &name) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |view, cx| {
                view.busy = false;
                if view.generation == generation {
                    match result {
                        Ok(value) => {
                            view.inspection = Some(value);
                        }
                        Err(error) => view.message = Some(error),
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn apply(&mut self, cx: &mut Context<Self>) {
        let (Some(root), Some(name), Some((add, category, url))) = (
            self.root.clone(),
            self.selected.clone(),
            self.pending.take(),
        ) else {
            return;
        };
        if self.busy || !self.names.contains(&name) {
            return;
        }
        self.busy = true;
        self.reviewed_tree = None;
        self.review = None;
        self.source_review = None;
        self.confirm_record = false;
        self.confirm_publish = false;
        self.external_review = false;
        let changed_path = PathBuf::from(format!("rulesets/Sources/Links/{category}_sources.list"));
        let worker_path = changed_path.clone();
        let expected_hash = self.edited_hashes.get(&changed_path).cloned();
        let generation = self.generation;
        let selected = name.clone();
        let task = cx.background_executor().spawn(async move {
            if expected_hash.is_none() {
                ensure_clean_manifest(&root, &worker_path)?;
            }
            let original =
                std::fs::read_to_string(root.join(&worker_path)).map_err(|e| e.to_string())?;
            if let Some(expected) = expected_hash {
                if Sha256::digest(original.as_bytes()).as_slice() != expected.as_slice() {
                    return Err(
                        "Source manifest changed outside this view; review it independently."
                            .into(),
                    );
                }
            } else {
                ensure_clean_manifest(&root, &worker_path)?;
            }
            let expected = if add {
                let ending = if original.contains("\r\n") {
                    "\r\n"
                } else {
                    "\n"
                };
                let separator = if original.is_empty() || original.ends_with('\n') {
                    ""
                } else {
                    ending
                };
                format!("{original}{separator}{url}{ending}")
            } else {
                original
                    .split_inclusive('\n')
                    .filter(|line| line.trim() != url)
                    .collect()
            };
            if add {
                general_update::add_template_source(&root, &name, &category, &url)?;
            } else {
                general_update::remove_template_source(&root, &name, &category, &url)?;
            }
            let hash = Sha256::digest(expected.as_bytes()).to_vec();
            if manifest_hash(&root, &worker_path)? != hash {
                return Err(
                    "Source changed during the edit; inspect the manifest before recording it."
                        .into(),
                );
            }
            Ok(hash)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |view, cx| {
                view.busy = false;
                if view.generation == generation {
                    match result {
                        Ok(hash) => {
                            view.reload_registry(cx);
                            view.edited_paths.insert(changed_path.clone());
                            view.edited_hashes.insert(changed_path, hash);
                            view.message = Some(text(view.language, Text::RuleSourcesUi01).into());
                            view.inspect(selected, cx);
                        }
                        Err(error) => view.message = Some(error),
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn review_sources(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else {
            return;
        };
        if self.busy || self.edited_paths.is_empty() {
            return;
        }
        self.source_review = None;
        self.confirm_record = false;
        self.busy = true;
        let paths: Vec<_> = self.edited_paths.iter().cloned().collect();
        let hashes = self.edited_hashes.clone();
        let generation = self.generation;
        let task = cx.background_executor().spawn(async move {
            for path in &paths {
                if hashes.get(path) != Some(&manifest_hash(&root, path)?) {
                    return Err(
                        "Source manifest changed outside this view; review it independently."
                            .into(),
                    );
                }
            }
            let review = crate::source_review::review(&root, &paths)?;
            for path in &paths {
                if hashes.get(path) != Some(&manifest_hash(&root, path)?) {
                    return Err(
                        "Source manifest changed during review; review it independently.".into(),
                    );
                }
            }
            Ok(review)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |view, cx| {
                view.busy = false;
                if view.generation == generation {
                    match result {
                        Ok(review) => view.source_review = Some((review.id, review.diff)),
                        Err(error) => view.message = Some(error),
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn record_sources(&mut self, cx: &mut Context<Self>) {
        let (Some(root), Some((id, _))) = (self.root.clone(), self.source_review.take()) else {
            return;
        };
        if self.busy || !self.confirm_record {
            return;
        }
        self.confirm_record = false;
        self.busy = true;
        let paths: Vec<_> = self.edited_paths.iter().cloned().collect();
        let generation = self.generation;
        let task = cx
            .background_executor()
            .spawn(async move { crate::source_review::record(&root, &paths, &id) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |view, cx| {
                view.busy = false;
                if view.generation == generation {
                    match result {
                        Ok(commit) => {
                            view.edited_paths.clear();
                            view.edited_hashes.clear();
                            view.message = Some(format!(
                                "{} {commit}",
                                text(view.language, Text::RuleSourcesLocalCommit)
                            ));
                        }
                        Err(error) => view.message = Some(error),
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else {
            return;
        };
        if self.busy {
            return;
        }
        let Some(refresh) = self.pending_refresh.take() else {
            return;
        };
        if let Refresh::All(shown) = &refresh
            && (self.names.is_empty()
                || resolve_singbox(self.singbox.read(cx).value()).as_ref() != Some(shown))
        {
            self.message = Some(text(self.language, Text::RuleSourcesUi02).into());
            cx.notify();
            return;
        };
        self.message = None;
        self.busy = true;
        self.reviewed_tree = None;
        self.review = None;
        self.external_review = false;
        self.confirm_publish = false;
        let generation = self.generation;
        let names = self.names.clone();
        let dns_only = matches!(refresh, Refresh::Dns);
        let task = cx.background_executor().spawn(async move {
            let tree = match refresh {
                Refresh::Dns => crate::pipeline::template_refresh::refresh_dns(&root)?,
                Refresh::All(singbox) => {
                    let allowed = general_update::template_manifest_paths(&root, &names)?;
                    crate::pipeline::template_refresh::refresh(&root, &singbox, &allowed)?
                }
            };
            let diff = crate::pipeline::template_refresh::review(&root, &tree)?;
            Ok::<_, String>((tree, diff))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |view, cx| {
                view.busy = false;
                if view.generation == generation {
                    match result {
                        Ok((tree, diff)) => {
                            view.reload_registry(cx);
                            if dns_only && diff.is_empty() {
                                view.message =
                                    Some(text(view.language, Text::RuleDnsCurrent).into());
                            } else {
                                view.reviewed_tree = Some(tree);
                                view.review = Some(diff);
                            }
                        }
                        Err(error) => view.message = Some(error),
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn publish(&mut self, cx: &mut Context<Self>) {
        let (Some(root), Some(tree)) = (self.root.clone(), self.reviewed_tree.clone()) else {
            return;
        };
        if self.busy
            || !self.confirm_publish
            || self
                .review
                .as_ref()
                .is_none_or(|diff| needs_external_review(diff) && !self.external_review)
        {
            return;
        }
        self.confirm_publish = false;
        self.busy = true;
        let generation = self.generation;
        let task = cx
            .background_executor()
            .spawn(async move { crate::pipeline::template_refresh::publish(&root, &tree) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |view, cx| {
                view.busy = false;
                if view.generation == generation {
                    match result {
                        Ok(commit) => {
                            view.reviewed_tree = None;
                            view.review = None;
                            view.message = Some(format!(
                                "{} {commit}",
                                text(view.language, Text::RuleSourcesPublished)
                            ));
                        }
                        Err(error) => view.message = Some(error),
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for RuleSources {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::for_window(window, cx);
        let toggle = button(
            "toggle-source-manager",
            text(
                self.language,
                if self.open {
                    Text::RuleSourcesClose
                } else {
                    Text::RuleSourcesManage
                },
            ),
            palette,
            false,
        )
        .on_click(cx.listener(|view, _, _, cx| {
            view.open = !view.open;
            if view.open && (view.root.is_some() || view.registry.is_empty()) {
                view.reload_registry(cx);
            }
            cx.notify();
        }));
        if !self.open {
            return div().flex().child(toggle);
        }
        let mut body = panel(palette)
            .p_4()
            .gap_2()
            .child(div().flex().child(toggle))
            .child(self.registry_panel(palette, cx));
        if self.root.is_none() {
            return body.child(text(self.language, Text::RuleSourcesUi03));
        }
        body = body
            .child(text(self.language, Text::RuleSourcesTitle))
            .child(text(self.language, Text::RuleSourcesIntro));
        if self.names.is_empty() {
            body = body.child(self.password.clone()).child(
                button(
                    "sources-unlock",
                    text(self.language, Text::RuleSourcesUnlock),
                    palette,
                    false,
                )
                .on_click(cx.listener(|view, _, _, cx| view.unlock(cx))),
            );
        }
        if self.busy {
            body = body.child(text(self.language, Text::RuleSourcesUi04));
        }
        if let Some(message) = &self.message {
            body = body.child(message.clone());
        }
        if self.names.is_empty() {
            return self.refresh_actions(body, palette, cx);
        }
        body = body.child(self.filter.clone());
        let query = self.filter.read(cx).value().trim().to_lowercase();
        body = body.child(
            div()
                .id("source-final-list")
                .max_h(px(180.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap_2()
                .children(
                    self.names
                        .iter()
                        .enumerate()
                        .filter(|(_, name)| name.to_lowercase().contains(&query))
                        .map(|(i, name)| {
                            let name = name.clone();
                            button(
                                ("source-final", i),
                                name.clone(),
                                palette,
                                self.selected.as_ref() == Some(&name),
                            )
                            .on_click(
                                cx.listener(move |view, _, _, cx| view.inspect(name.clone(), cx)),
                            )
                        }),
                ),
        );
        if let Some(inspection) = &self.inspection {
            for warning in &inspection.warnings {
                body = body.child(
                    div()
                        .text_sm()
                        .text_color(palette.muted)
                        .child(warning.clone()),
                );
            }
            for (i, contributor) in inspection.contributors.iter().enumerate() {
                body = body.child(contributor.category.clone());
                for (j, source) in contributor.remote_sources.iter().enumerate() {
                    let category = contributor.category.clone();
                    let url = source.clone();
                    let shared = contributor.shared_dns.contains(source);
                    body = body.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .when(shared, |row| row.child(" + DNS"))
                            .child(source.clone())
                            .when(
                                !shared && general_update::is_removable_template_source_url(source),
                                |row| {
                                    row.child(
                                        button(
                                            ("remove-source", i * 10000 + j),
                                            text(self.language, Text::RuleSourcesUi05),
                                            palette,
                                            false,
                                        )
                                        .on_click(
                                            cx.listener(move |view, _, _, cx| {
                                                view.pending =
                                                    Some((false, category.clone(), url.clone()));
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                },
                            ),
                    );
                }
                for source in &contributor.local_sources {
                    body = body.child(format!(
                        "{} {}",
                        text(self.language, Text::RuleSourcesLocal),
                        source.display()
                    ));
                }
                let category = contributor.category.clone();
                body = body.child(
                    button(
                        ("add-source", i),
                        text(self.language, Text::RuleSourcesUi06),
                        palette,
                        false,
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        let url = view.url.read(cx).value().trim().to_owned();
                        if !editable_url(&url) {
                            view.message = Some(text(view.language, Text::RuleSourcesUi07).into());
                        } else {
                            view.pending = Some((true, category.clone(), url));
                        }
                        cx.notify();
                    })),
                );
            }
            body = body.child(self.url.clone());
        }
        if let Some((add, category, url)) = &self.pending {
            body = body
                .child(format!(
                    "{} · {} · {}",
                    if *add {
                        text(self.language, Text::RuleSourcesUi08)
                    } else {
                        text(self.language, Text::RuleSourcesUi09)
                    },
                    category,
                    url
                ))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            button(
                                "confirm-source",
                                text(self.language, Text::RuleSourcesUi10),
                                palette,
                                true,
                            )
                            .on_click(cx.listener(|view, _, _, cx| view.apply(cx))),
                        )
                        .child(
                            button(
                                "cancel-source",
                                text(self.language, Text::RuleSourcesUi11),
                                palette,
                                false,
                            )
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.pending = None;
                                cx.notify();
                            })),
                        ),
                );
        }
        body = body.child(text(self.language, Text::RuleSourcesUi12));
        if !self.edited_paths.is_empty() && self.source_review.is_none() && !self.busy {
            body = body.child(
                button(
                    "review-source-changes",
                    text(self.language, Text::RuleSourcesUi13),
                    palette,
                    false,
                )
                .on_click(cx.listener(|view, _, _, cx| view.review_sources(cx))),
            );
        }
        if let Some((id, diff)) = &self.source_review {
            body = body
                .child(format!(
                    "{} {id}",
                    text(self.language, Text::RuleSourcesReviewId)
                ))
                .child(
                    div()
                        .id("source-review-diff")
                        .max_h(px(240.))
                        .overflow_y_scroll()
                        .text_sm()
                        .child(diff.clone()),
                )
                .child(
                    button(
                        "record-source-review",
                        text(self.language, Text::RuleSourcesUi14),
                        palette,
                        false,
                    )
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.confirm_record = true;
                        cx.notify();
                    })),
                );
        }
        if self.confirm_record {
            body = body
                .child(text(self.language, Text::RuleSourcesUi15))
                .child(
                    button(
                        "confirm-source-record",
                        text(self.language, Text::RuleSourcesUi16),
                        palette,
                        true,
                    )
                    .on_click(cx.listener(|view, _, _, cx| view.record_sources(cx))),
                )
                .child(
                    button(
                        "cancel-source-record",
                        text(self.language, Text::Cancel),
                        palette,
                        false,
                    )
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.confirm_record = false;
                        cx.notify();
                    })),
                );
        }
        self.refresh_actions(body, palette, cx)
    }
}

impl RuleSources {
    fn refresh_actions(
        &self,
        mut body: gpui::Div,
        palette: Palette,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        if self.busy {
            return body;
        }
        body = body.child(
            button(
                "refresh-dns",
                text(self.language, Text::RuleDnsRefresh),
                palette,
                false,
            )
            .on_click(cx.listener(|view, _, _, cx| {
                view.message = None;
                view.pending_refresh = Some(Refresh::Dns);
                cx.notify();
            })),
        );
        if !self.names.is_empty() {
            body = body.child(
                button(
                    "refresh-rule-sources",
                    text(self.language, Text::RuleSourcesUi18),
                    palette,
                    false,
                )
                .on_click(cx.listener(|view, _, _, cx| {
                    if !view.busy {
                        view.pending_refresh =
                            resolve_singbox(view.singbox.read(cx).value()).map(Refresh::All);
                        view.message = view.pending_refresh.is_none().then(|| {
                            format!("sing-box: {}", text(view.language, Text::RuleSourcesUi17))
                        });
                        cx.notify();
                    }
                })),
            );
        }
        if let Some(refresh) = &self.pending_refresh {
            let prompt = match refresh {
                Refresh::Dns => Text::RuleDnsConfirm,
                Refresh::All(engine) => {
                    body = body.child(format!("sing-box: {}", engine.display()));
                    Text::RuleSourcesUi19
                }
            };
            body = body
                .child(text(self.language, prompt))
                .child(
                    button(
                        "confirm-rule-refresh",
                        text(self.language, Text::RuleSourcesUi20),
                        palette,
                        true,
                    )
                    .on_click(cx.listener(|view, _, _, cx| view.refresh(cx))),
                )
                .child(
                    button(
                        "cancel-rule-refresh",
                        text(self.language, Text::Cancel),
                        palette,
                        false,
                    )
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.pending_refresh = None;
                        cx.notify();
                    })),
                );
        }
        if let (Some(tree), Some(diff)) = (&self.reviewed_tree, &self.review) {
            body = body
                .child(format!(
                    "{} {tree}",
                    text(self.language, Text::RuleSourcesReviewTree)
                ))
                .child(
                    div()
                        .id("refresh-review-diff")
                        .max_h(px(300.))
                        .overflow_y_scroll()
                        .text_sm()
                        .child(diff.clone()),
                )
                .child(
                    button(
                        "publish-rule-review",
                        text(self.language, Text::RuleSourcesUi21),
                        palette,
                        false,
                    )
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.confirm_publish = true;
                        cx.notify();
                    })),
                );
            if needs_external_review(diff) {
                body = body
                    .child(text(self.language, Text::RuleSourcesUi22))
                    .child(
                        button(
                            "external-review-confirm",
                            text(self.language, Text::RuleSourcesUi23),
                            palette,
                            self.external_review,
                        )
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.external_review = true;
                            cx.notify();
                        })),
                    );
            }
        }
        if self.confirm_publish {
            body = body
                .child(text(self.language, Text::RuleSourcesUi24))
                .child(
                    button(
                        "confirm-rule-publish",
                        text(self.language, Text::RuleSourcesUi25),
                        palette,
                        true,
                    )
                    .on_click(cx.listener(|view, _, _, cx| view.publish(cx))),
                )
                .child(
                    button(
                        "cancel-rule-publish",
                        text(self.language, Text::Cancel),
                        palette,
                        false,
                    )
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.confirm_publish = false;
                        cx.notify();
                    })),
                );
        }
        body
    }
}

#[cfg(test)]
mod tests {
    use super::{change_touches, editable_url, needs_external_review, resolve_singbox};

    #[test]
    fn source_input_does_not_accept_credentials_or_queries() {
        assert!(editable_url(
            "https://raw.githubusercontent.com/a/b/main/rules.list"
        ));
        for url in [
            "https://example.com/rules.list",
            "https://raw.githubusercontent.com/a/b/main/rules.list?token=secret",
            "https://user@raw.githubusercontent.com/a/b/main/rules.list",
            "https://raw.githubusercontent.com/a/b/main/rules.txt",
        ] {
            assert!(!editable_url(url));
        }
    }

    #[test]
    fn incomplete_diff_requires_external_review() {
        assert!(!needs_external_review("diff --git a/a b/a\n+example"));
        assert!(needs_external_review(
            "[Diff truncated. Review the complete staged diff"
        ));
        assert!(needs_external_review("Binary files a/a and b/a differ"));
    }

    #[test]
    fn rename_checks_both_paths() {
        let change = crate::runtime::repository::Change {
            path: "new".into(),
            previous_path: Some("old".into()),
            status: "R ".into(),
        };
        assert!(change_touches(&change, std::path::Path::new("old")));
        assert!(change_touches(&change, std::path::Path::new("new")));
        assert!(!change_touches(&change, std::path::Path::new("other")));
    }

    #[test]
    fn configured_singbox_path_resolves_without_running_it() {
        let executable = std::env::current_exe().unwrap();
        assert_eq!(
            resolve_singbox(executable.to_str().unwrap()),
            executable.canonicalize().ok()
        );
        assert!(resolve_singbox("/not-a-real-script-hub-test/sing-box").is_none());
        assert!(resolve_singbox("./sing-box").is_none());
        assert!(resolve_singbox("../sing-box").is_none());
        assert!(resolve_singbox("not-an-explicit-engine").is_none());
    }
}
