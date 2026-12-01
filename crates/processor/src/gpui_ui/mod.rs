//! Native window and navigation for the Script Hub desktop application.

mod catalog;
mod demo;
mod history;
mod input;
mod navigation;
mod project;
mod rule_sources;
mod subscriptions;
mod support;
mod templates;

use crate::desktop::i18n::{Text, text};
use crate::runtime::catalog::{Catalog, ModulePlatform};
use crate::runtime::settings::{self, Accent, Language, Preferences, Theme};
use gpui::{
    Animation, AnimationExt as _, App, Application, Bounds, ClipboardItem, Context, Div, ElementId,
    Entity, FocusHandle, Focusable, FontWeight, Global, Image, ImageFormat, Rgba, SharedString,
    Stateful, Window, WindowAppearance, WindowBounds, WindowHandle, WindowOptions, div, img,
    prelude::*, px, rgb, size,
};
use history::TaskHistory;
use input::TextInput;
use std::cell::Cell;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::Arc;
use subscriptions::Subscriptions;
use support::Support;
use templates::Templates;

fn system_reduce_motion() -> bool {
    #[cfg(target_os = "macos")]
    {
        objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
    }
    #[cfg(target_os = "windows")]
    {
        windows::UI::ViewManagement::UISettings::new()
            .and_then(|settings| settings.AnimationsEnabled())
            .map(|enabled| !enabled)
            .unwrap_or(true)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        true
    }
}

fn should_animate(enabled: bool, reduce_motion: bool) -> bool {
    enabled && !reduce_motion
}

gpui::actions!(
    script_hub,
    [
        NextControl,
        PreviousControl,
        OpenResourceLibrary,
        OpenRustStore,
        OpenSettings,
        OpenAbout,
        SearchModules,
        SearchRules,
        OpenTemplates,
        RelayLoadFile,
        RelayLoadClipboard,
        RelayPreview,
        ReadCurrentView,
        RequestClose,
        TogglePageSearch,
        ClosePageSearch,
        OpenPageSearchResult
    ]
);

#[derive(Clone, Copy)]
struct UiStyle {
    theme: Theme,
    accent: Accent,
}

impl Global for UiStyle {}

impl From<&Preferences> for UiStyle {
    fn from(preferences: &Preferences) -> Self {
        Self {
            theme: preferences.theme,
            accent: preferences.accent,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub(super) canvas: Rgba,
    pub(super) surface: Rgba,
    pub(super) subtle: Rgba,
    pub(super) border: Rgba,
    pub(super) ink: Rgba,
    pub(super) muted: Rgba,
    pub(super) accent: Rgba,
    pub(super) on_accent: Rgba,
}

impl Palette {
    pub(super) fn for_window(window: &Window, cx: &App) -> Self {
        let style = cx.try_global::<UiStyle>().copied().unwrap_or(UiStyle {
            theme: Theme::System,
            accent: Accent::Purple,
        });
        let dark = match style.theme {
            Theme::Dark => true,
            Theme::Light => false,
            Theme::System => matches!(
                window.appearance(),
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
        };
        let accent = match (style.accent, dark) {
            (Accent::Purple, false) => 0x5743a4,
            (Accent::Purple, true) => 0xbbaafa,
            (Accent::Blue, false) => 0x2459a0,
            (Accent::Blue, true) => 0x8ebdff,
            (Accent::Teal, false) => 0x0c6859,
            (Accent::Teal, true) => 0x7ed6ba,
            (Accent::Amber, false) => 0x845018,
            (Accent::Amber, true) => 0xf1c37b,
        };
        let (canvas, surface, subtle, border, ink, muted, on_accent) = if dark {
            (
                0x15171b, 0x1d2026, 0x272b33, 0x353b45, 0xf0f2f7, 0xa6afbd, 0x181323,
            )
        } else {
            (
                0xf6f6f8, 0xffffff, 0xeeeff3, 0xdfe0e7, 0x1f2130, 0x586176, 0xffffff,
            )
        };
        Self {
            canvas: rgb(canvas),
            surface: rgb(surface),
            subtle: rgb(subtle),
            border: rgb(border),
            ink: rgb(ink),
            muted: rgb(muted),
            accent: rgb(accent),
            on_accent: rgb(on_accent),
        }
    }
}

pub(super) fn button(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    palette: Palette,
    primary: bool,
) -> Stateful<Div> {
    let (bg, fg, line) = if primary {
        (palette.accent, palette.on_accent, palette.accent)
    } else {
        (palette.surface, palette.ink, palette.border)
    };
    div()
        .id(id)
        .tab_index(0)
        .cursor_pointer()
        .px_3()
        .h(px(36.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .border_1()
        .border_color(line)
        .bg(bg)
        .text_color(fg)
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .hover(move |style| style.border_color(palette.accent).opacity(0.88))
        .focus(move |style| style.border_color(palette.accent).bg(bg))
        .active(|style| style.opacity(0.72))
        .child(title.into())
}

#[derive(Default)]
struct CopyFeedback {
    last: Option<((&'static str, usize), std::time::Instant)>,
    reset: Option<gpui::Task<()>>,
}

impl CopyFeedback {
    fn active(&self, key: (&'static str, usize), now: std::time::Instant) -> bool {
        self.last
            .is_some_and(|(target, end)| target == key && now < end)
    }

    fn mark<V: 'static>(&mut self, key: (&'static str, usize), cx: &mut Context<V>) {
        let delay = std::time::Duration::from_millis(1500);
        self.last = Some((key, std::time::Instant::now() + delay));
        cx.notify();
        self.reset = Some(cx.spawn(async move |view, cx| {
            cx.background_executor().timer(delay).await;
            let _ = view.update(cx, |_, cx| cx.notify());
        }));
    }

    fn button(
        &self,
        key: (&'static str, usize),
        language: Language,
        title: &'static str,
        palette: Palette,
        primary: bool,
    ) -> Stateful<Div> {
        let copied = self.active(key, std::time::Instant::now());
        let label: SharedString = if copied {
            format!("✓ {}", text(language, Text::Copied)).into()
        } else {
            title.into()
        };
        button(key, label, palette, primary || copied)
    }
}

pub(super) fn panel(palette: Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .rounded_lg()
        .bg(palette.surface)
        .border_1()
        .border_color(palette.border)
}

pub(super) fn heading(
    title: impl Into<SharedString>,
    help: impl Into<SharedString>,
    palette: Palette,
) -> Div {
    let help = help.into();
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .text_size(px(30.))
                .line_height(px(38.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.into()),
        )
        .when(!help.is_empty(), |node| {
            node.child(
                div()
                    .text_sm()
                    .line_height(px(21.))
                    .text_color(palette.muted)
                    .child(help),
            )
        })
}

pub(super) fn localized(
    lang: Language,
    en: &'static str,
    zh: &'static str,
    ja: &'static str,
) -> &'static str {
    match lang.resolved() {
        Language::ZhCn => zh,
        Language::Ja => ja,
        Language::En | Language::System => en,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Overview,
    Modules,
    Rules,
    Templates,
    Subscriptions,
    Relay,
    Settings,
    About,
}

impl Page {
    fn label(self, language: Language) -> &'static str {
        match self {
            Self::Overview => text(language, Text::Overview),
            Self::Modules => text(language, Text::Modules),
            Self::Rules => localized(language, "Rule sets", "规则集", "ルールセット"),
            Self::Templates => text(language, Text::Templates),
            Self::Subscriptions => text(language, Text::StoreLibrary),
            Self::Relay => text(language, Text::StoreEditor),
            Self::Settings => text(language, Text::Settings),
            Self::About => text(language, Text::About),
        }
    }

    fn section(self) -> Self {
        match self {
            Self::Modules | Self::Rules | Self::Templates => Self::Overview,
            Self::Subscriptions => Self::Relay,
            Self::About => Self::Settings,
            page => page,
        }
    }

    fn section_label(self, language: Language) -> &'static str {
        match self.section() {
            Self::Overview => text(language, Text::ResourceLibrary),
            Self::Relay => "Rust Sub-Store",
            page => page.label(language),
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Overview => "⌂",
            Self::Modules => "◫",
            Self::Rules => "≡",
            Self::Templates => "▤",
            Self::Subscriptions => "◎",
            Self::Relay => "⇄",
            Self::Settings => "⚙",
            Self::About => "ⓘ",
        }
    }
}

struct Hub {
    page: Page,
    reduce_motion: bool,
    main_focus: FocusHandle,
    titled_page: Option<(Page, Language)>,
    root: Option<PathBuf>,
    loading: bool,
    preferences: Preferences,
    saved_preferences: Preferences,
    preference_path: Option<PathBuf>,
    preferences_ready: bool,
    module_platform: ModulePlatform,
    surge: Catalog,
    shadowrocket: Catalog,
    search: Entity<TextInput>,
    page_query: Entity<TextInput>,
    page_search_open: bool,
    rule_search: Entity<TextInput>,
    rule_policy: Entity<TextInput>,
    singbox: Entity<TextInput>,
    active_category: Option<String>,
    inspect_module: Option<usize>,
    checked_modules: BTreeSet<usize>,
    checked_rules: BTreeSet<usize>,
    templates: Entity<Templates>,
    rule_sources: Entity<rule_sources::RuleSources>,
    subscriptions: Entity<Subscriptions>,
    history: Entity<TaskHistory>,
    support: Entity<Support>,
    demo: Option<WindowHandle<demo::Demo>>,
    logo: Arc<Image>,
    copy_feedback: CopyFeedback,
    message: Option<String>,
    confirm_quit: bool,
}

impl Hub {
    fn new(
        preferences: Preferences,
        preference_path: Option<PathBuf>,
        preferences_ready: bool,
        message: Option<String>,
        cx: &mut Context<Self>,
    ) -> Self {
        let language = preferences.language;
        let search = cx.new(|cx| TextInput::new(text(language, Text::SearchModules), false, cx));
        let page_query = cx.new(|cx| {
            TextInput::new(
                localized(language, "Search pages", "搜索页面", "ページを検索"),
                false,
                cx,
            )
        });
        let rule_search = cx.new(|cx| TextInput::new(text(language, Text::SearchRules), false, cx));
        let rule_policy =
            cx.new(|cx| TextInput::new(text(language, Text::RuleSetPolicyHint), false, cx));
        let singbox = cx.new(|cx| {
            let mut input = TextInput::new("sing-box", false, cx);
            input.set_value(preferences.singbox.clone(), cx);
            input
        });
        for input in [&search, &page_query, &rule_search, &rule_policy, &singbox] {
            cx.observe(input, |_, _, cx| cx.notify()).detach();
        }
        let templates = cx.new(Templates::new);
        let rule_sources =
            cx.new(|cx| rule_sources::RuleSources::new(language, singbox.clone(), cx));
        let subscriptions = cx.new(Subscriptions::new);
        let history_path = preference_path
            .as_ref()
            .map(|path| path.with_file_name("history.sqlite3"));
        let history = cx.new(|cx| TaskHistory::new(history_path, language, cx));
        let support = cx.new(|cx| Support::new(language, cx));
        history.update(cx, |view, cx| {
            view.set_log_level(preferences.gui_log_level, cx);
            view.set_recording(preferences_ready.then_some(&preferences));
        });
        subscriptions.update(cx, |view, _| view.set_task_history(history.clone()));
        cx.subscribe(
            &subscriptions,
            |hub, _, _: &subscriptions::OpenRelay, cx| hub.navigate(Page::Relay, cx),
        )
        .detach();
        cx.subscribe(
            &subscriptions,
            |hub, _, _: &subscriptions::OpenSubscriptions, cx| {
                hub.navigate(Page::Subscriptions, cx);
            },
        )
        .detach();
        templates.update(cx, |state, cx| state.set_language(language, cx));
        subscriptions.update(cx, |state, cx| state.set_language(language, cx));
        Self {
            page: Page::Modules,
            titled_page: None,
            main_focus: cx.focus_handle().tab_stop(false),
            root: None,
            loading: false,
            saved_preferences: preferences.clone(),
            reduce_motion: system_reduce_motion(),
            preferences,
            preference_path,
            preferences_ready,
            module_platform: ModulePlatform::Surge,
            surge: Catalog::bundled(ModulePlatform::Surge),
            shadowrocket: Catalog::bundled(ModulePlatform::Shadowrocket),
            search,
            page_query,
            page_search_open: false,
            rule_search,
            rule_policy,
            singbox,
            active_category: None,
            inspect_module: None,
            checked_modules: BTreeSet::new(),
            checked_rules: BTreeSet::new(),
            templates,
            rule_sources,
            subscriptions,
            history,
            support,
            demo: None,
            logo: Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../../assets/logo.png").to_vec(),
            )),
            copy_feedback: CopyFeedback::default(),
            message,
            confirm_quit: false,
        }
    }

    fn local(&self, en: &'static str, zh: &'static str, ja: &'static str) -> &'static str {
        localized(self.preferences.language, en, zh, ja)
    }

    fn tr(&self, key: Text) -> &'static str {
        text(self.preferences.language, key)
    }

    fn reset_language(&mut self, cx: &mut Context<Self>) {
        let language = self.preferences.language;
        #[cfg(target_os = "macos")]
        navigation::native_menu(language, cx);
        let fields = [
            (&self.search, self.tr(Text::SearchModules)),
            (
                &self.page_query,
                self.local("Search pages", "搜索页面", "ページを検索"),
            ),
            (&self.rule_search, self.tr(Text::SearchRules)),
            (&self.rule_policy, self.tr(Text::RuleSetPolicyHint)),
        ];
        for (field, label) in fields {
            field.update(cx, |field, cx| field.set_placeholder(label, cx));
        }
        self.templates
            .update(cx, |state, cx| state.set_language(language, cx));
        self.rule_sources
            .update(cx, |state, cx| state.set_language(language, cx));
        self.subscriptions
            .update(cx, |state, cx| state.set_language(language, cx));
        self.history
            .update(cx, |state, cx| state.set_language(language, cx));
        self.support
            .update(cx, |state, cx| state.set_language(language, cx));
        cx.notify();
    }

    fn navigate(&mut self, page: Page, cx: &mut Context<Self>) {
        let page = if page == Page::Overview {
            Page::Modules
        } else {
            page
        };
        self.reduce_motion = system_reduce_motion();
        self.close_page_search(cx);
        self.page = page;
        self.confirm_quit = false;
        self.message = None;
        self.subscriptions.update(cx, |state, cx| {
            state.show_relay(page == Page::Relay, cx);
            if page != Page::Subscriptions {
                state.clear_bulk_sources(cx);
            }
            if !matches!(page, Page::Subscriptions | Page::Relay) {
                state.leave_relay_save(cx);
            }
        });
        if page == Page::Templates {
            let root = self.root.clone();
            self.templates
                .update(cx, |state, cx| state.visit_project(root, cx));
        }
        if page == Page::Settings && self.preferences.developer_mode {
            self.history.update(cx, |view, cx| view.refresh(cx));
        } else {
            self.history
                .update(cx, |view, _| view.dismiss_confirmation());
        }
        cx.notify();
    }

    fn relay_menu_ready(&mut self, cx: &mut Context<Self>) -> bool {
        if self.page == Page::Relay {
            return true;
        }
        self.message = Some(
            self.local(
                "Open Rust Sub-Store before using this action.",
                "请先打开 Rust Sub-Store 再使用此操作。",
                "この操作の前に Rust Sub-Store を開いてください。",
            )
            .into(),
        );
        cx.notify();
        false
    }

    fn project_writes_pending(&self, cx: &App) -> bool {
        self.history.read(cx).is_writing()
    }

    fn project_busy(&self, cx: &App) -> bool {
        self.loading || self.project_writes_pending(cx)
    }

    fn close_blocked(&self, cx: &App) -> bool {
        self.project_writes_pending(cx)
            || !self.templates.read(cx).can_close()
            || !self.subscriptions.read(cx).can_close(cx)
    }

    fn settings_dirty(&self, cx: &App) -> bool {
        self.preferences != self.saved_preferences
            || self.singbox.read(cx).value().trim() != self.saved_preferences.singbox
    }

    fn can_close(&mut self, cx: &mut Context<Self>) -> bool {
        if self.close_blocked(cx) {
            self.message = Some(
                self.local(
                    "Finish the current operation or review your changes before closing.",
                    "请先完成当前操作或处理未保存的更改。",
                    "現在の操作を完了するか、変更を確認してから閉じてください。",
                )
                .into(),
            );
            cx.notify();
            return false;
        }
        if self.subscriptions.read(cx).has_unsaved_session() {
            self.navigate(Page::Subscriptions, cx);
            self.subscriptions.update(cx, |view, cx| {
                view.clear_bulk_sources(cx);
                view.confirm_end_session(cx);
            });
            return false;
        }
        if self.settings_dirty(cx) {
            self.navigate(Page::Settings, cx);
            self.confirm_quit = true;
            cx.notify();
            return false;
        }
        true
    }

    fn copy(&mut self, value: String, cx: &mut Context<Self>) {
        if value.is_empty() {
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(value));
        self.message = Some(
            self.local(
                "Copied to clipboard",
                "已复制到剪贴板",
                "クリップボードにコピーしました",
            )
            .into(),
        );
        cx.notify();
    }

    fn open_demo(&mut self, cx: &mut Context<Self>) {
        if self.demo.as_ref().is_some_and(|handle| {
            handle
                .update(cx, |_, window, _| window.activate_window())
                .is_ok()
        }) {
            return;
        }
        match demo::open(self.preferences.language, cx) {
            Ok(handle) => self.demo = Some(handle),
            Err(error) => {
                self.message = Some(error);
                cx.notify();
            }
        }
    }

    fn sidebar(&self, window: &Window, palette: Palette, cx: &mut Context<Self>) -> Div {
        let compact = window.viewport_size().width < px(910.);
        let link = |page: Page| {
            let selected = self.page.section() == page;
            div()
                .id(("section", page as usize))
                .tab_index(0)
                .flex()
                .gap_3()
                .items_center()
                .h(px(40.))
                .flex_shrink_0()
                .px_3()
                .rounded_md()
                .cursor_pointer()
                .bg(if selected {
                    palette.subtle
                } else {
                    palette.surface
                })
                .text_color(if selected {
                    palette.accent
                } else {
                    palette.ink
                })
                .hover(move |style| style.bg(palette.subtle))
                .focus(move |style| style.bg(palette.subtle).text_color(palette.accent))
                .child(div().w(px(18.)).text_center().text_lg().child(page.icon()))
                .child(
                    div()
                        .text_sm()
                        .font_weight(if selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .child(page.section_label(self.preferences.language)),
                )
                .on_click(cx.listener(move |hub, _, _, cx| {
                    if hub.page.section() != page {
                        hub.navigate(page, cx);
                    }
                }))
        };
        let navigation = div()
            .id("sidebar-navigation")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .mt_5()
                    .children([Page::Overview, Page::Relay].map(link)),
            );
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .w(px(if compact { 166. } else { 208. }))
            .h_full()
            .bg(palette.surface)
            .border_r_1()
            .border_color(palette.border)
            .px_3()
            .pt_4()
            .pb_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_2()
                    .h(px(56.))
                    .flex_shrink_0()
                    .child(img(self.logo.clone()).size(px(48.)).flex_shrink_0())
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(17.))
                            .child("Script Hub"),
                    ),
            )
            .child(navigation)
            .child(link(Page::Settings))
    }

    fn header(&self, palette: Palette, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .py_2()
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .gap_4()
            .px_5()
            .bg(palette.surface)
            .border_b_1()
            .border_color(palette.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.page.section_label(self.preferences.language)),
                    )
                    .when(
                        self.page != self.page.section() && self.page.section() != Page::Overview,
                        |view| {
                            let section = self.page.section();
                            view.child(
                                button(
                                    "back-to-workspace",
                                    self.local(
                                        "Back to workspace",
                                        "返回工作区",
                                        "ワークスペースに戻る",
                                    ),
                                    palette,
                                    false,
                                )
                                .on_click(
                                    cx.listener(move |hub, _, _, cx| hub.navigate(section, cx)),
                                ),
                            )
                        },
                    )
                    .when(self.page == Page::Settings, |view| {
                        view.child(
                            button("open-about", self.tr(Text::About), palette, false).on_click(
                                cx.listener(|hub, _, _, cx| hub.navigate(Page::About, cx)),
                            ),
                        )
                    })
                    .when(self.page == Page::Relay, |view| {
                        view.child(
                            button(
                                "manage-subscriptions",
                                self.tr(Text::StoreLibrary),
                                palette,
                                false,
                            )
                            .on_click(
                                cx.listener(|hub, _, _, cx| hub.navigate(Page::Subscriptions, cx)),
                            ),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        button(
                            "read-current-view",
                            self.local("Read view", "读取视图", "画面を読む"),
                            palette,
                            false,
                        )
                        .on_click(
                            cx.listener(|hub, _, window, cx| hub.read_current_view(window, cx)),
                        ),
                    )
                    .child(
                        button(
                            "search-pages",
                            self.tr(Text::PageSearchMenu),
                            palette,
                            self.page_search_open,
                        )
                        .on_click(
                            cx.listener(|hub, _, window, cx| hub.toggle_page_search(window, cx)),
                        ),
                    ),
            )
    }

    fn read_current_view(&self, window: &mut Window, cx: &mut Context<Self>) {
        let summary = self.accessible_summary(cx);
        let title = self.page.label(self.preferences.language);
        let dismissal = window.prompt(
            gpui::PromptLevel::Info,
            title,
            Some(&summary),
            &[self.tr(Text::Close)],
            cx,
        );
        cx.spawn(async move |_, _| {
            let _ = dismissal.await;
        })
        .detach();
    }
}

impl Render for Hub {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = (self.page, self.preferences.language);
        if self.titled_page != Some(title) {
            let section = self.page.section_label(title.1);
            let page = self.page.label(title.1);
            window.set_window_title(&if section == page {
                format!("Script Hub — {page}")
            } else {
                format!("Script Hub — {section} · {page}")
            });
            self.titled_page = Some(title);
        }
        let project_busy = self.project_busy(cx);
        self.subscriptions
            .update(cx, |view, _| view.set_schedule_project_busy(project_busy));
        let scale = f32::from(self.preferences.scale_percent) / 100.;
        window.set_rem_size(px(16. * scale));
        let palette = Palette::for_window(window, cx);
        let gap = if window.viewport_size().width < px(990.) {
            20.
        } else {
            24.
        };
        let content = match self.page {
            Page::Overview | Page::Modules => {
                self.modules_page(window, palette, cx).into_any_element()
            }
            Page::Rules => self.rules_page(palette, cx).into_any_element(),
            Page::Templates => self.templates.clone().into_any_element(),
            Page::Subscriptions | Page::Relay => self.subscriptions.clone().into_any_element(),
            Page::Settings => self.settings_page(palette, cx).into_any_element(),
            Page::About => self.support.clone().into_any_element(),
        };
        let content = if self.page.section() == Page::Overview {
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(self.library_switcher(palette, cx))
                .child(content)
                .into_any_element()
        } else {
            content
        };
        let content = if should_animate(self.preferences.enable_transitions, self.reduce_motion) {
            div()
                .child(content)
                .with_animation(
                    ("page-enter", self.page as usize),
                    Animation::new(std::time::Duration::from_millis(150)),
                    |view, progress| view.opacity(1.0 - 0.25 * (1.0 - progress).powi(2)),
                )
                .into_any_element()
        } else {
            content
        };
        div()
            .id("script-hub")
            .track_focus(&self.main_focus)
            .key_context(navigation::HUB_CONTEXT)
            .tab_group()
            .on_action(cx.listener(|hub, _: &TogglePageSearch, window, cx| {
                hub.toggle_page_search(window, cx)
            }))
            .on_action(cx.listener(|hub, _: &OpenResourceLibrary, window, cx| {
                hub.navigate(Page::Overview, cx);
                hub.main_focus.focus(window);
            }))
            .on_action(cx.listener(|hub, _: &OpenRustStore, window, cx| {
                hub.navigate(Page::Relay, cx);
                hub.main_focus.focus(window);
            }))
            .on_action(cx.listener(|hub, _: &OpenSettings, window, cx| {
                hub.navigate(Page::Settings, cx);
                hub.main_focus.focus(window);
            }))
            .on_action(cx.listener(|hub, _: &OpenAbout, window, cx| {
                hub.navigate(Page::About, cx);
                hub.main_focus.focus(window);
            }))
            .on_action(cx.listener(|hub, _: &SearchModules, window, cx| {
                hub.navigate(Page::Modules, cx);
                hub.search.read(cx).focus_handle(cx).focus(window);
            }))
            .on_action(cx.listener(|hub, _: &SearchRules, window, cx| {
                hub.navigate(Page::Rules, cx);
                hub.rule_search.read(cx).focus_handle(cx).focus(window);
            }))
            .on_action(
                cx.listener(|hub, _: &OpenTemplates, _, cx| hub.navigate(Page::Templates, cx)),
            )
            .on_action(cx.listener(|hub, _: &RelayLoadFile, _, cx| {
                if hub.relay_menu_ready(cx) {
                    hub.subscriptions
                        .update(cx, |view, cx| view.menu_load_file(cx));
                }
            }))
            .on_action(cx.listener(|hub, _: &RelayLoadClipboard, _, cx| {
                if hub.relay_menu_ready(cx) {
                    hub.subscriptions
                        .update(cx, |view, cx| view.menu_load_clipboard(cx));
                }
            }))
            .on_action(cx.listener(|hub, _: &RelayPreview, _, cx| {
                if hub.relay_menu_ready(cx) {
                    hub.subscriptions
                        .update(cx, |view, cx| view.menu_preview(cx));
                }
            }))
            .on_action(cx.listener(|hub, _: &ReadCurrentView, window, cx| {
                hub.read_current_view(window, cx);
            }))
            .on_action(cx.listener(|hub, _: &RequestClose, window, cx| {
                if hub.can_close(cx) {
                    window.remove_window();
                }
            }))
            .on_action(|_: &NextControl, window, _| window.focus_next())
            .on_action(|_: &PreviousControl, window, _| window.focus_prev())
            .size_full()
            .flex()
            .bg(palette.canvas)
            .text_color(palette.ink)
            .text_size(px(14. * scale))
            .child(self.sidebar(window, palette, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .child(self.header(palette, cx))
                    .when(self.page_search_open, |view| {
                        view.child(self.page_search(palette, cx))
                    })
                    .when_some(self.message.as_ref(), |node, message| {
                        node.child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_3()
                                .px_5()
                                .py_2()
                                .bg(palette.subtle)
                                .text_sm()
                                .child(div().min_w_0().child(message.clone()))
                                .child(
                                    button("clear-notice", self.tr(Text::Close), palette, false)
                                        .on_click(cx.listener(|hub, _, _, cx| {
                                            hub.message = None;
                                            cx.notify();
                                        })),
                                ),
                        )
                    })
                    .child(
                        div()
                            .id(("page-scroll", self.page as usize))
                            .overflow_y_scroll()
                            .flex_1()
                            .min_h_0()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_5()
                                    .px(px(gap))
                                    .py_6()
                                    .w_full()
                                    .max_w(px(1450.))
                                    .mx_auto()
                                    .child(content),
                            ),
                    ),
            )
    }
}

fn bind_keys(cx: &mut App) {
    TextInput::bind_keys(cx);
    #[cfg(target_os = "macos")]
    cx.bind_keys([gpui::KeyBinding::new(
        "cmd-q",
        RequestClose,
        Some(navigation::HUB_CONTEXT),
    )]);
    cx.bind_keys([
        gpui::KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-shift-i"
            } else {
                "ctrl-shift-i"
            },
            ReadCurrentView,
            Some(navigation::HUB_CONTEXT),
        ),
        gpui::KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-1"
            } else {
                "ctrl-1"
            },
            OpenResourceLibrary,
            Some(navigation::HUB_CONTEXT),
        ),
        gpui::KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-2"
            } else {
                "ctrl-2"
            },
            OpenRustStore,
            Some(navigation::HUB_CONTEXT),
        ),
        gpui::KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-3"
            } else {
                "ctrl-3"
            },
            OpenSettings,
            Some(navigation::HUB_CONTEXT),
        ),
        gpui::KeyBinding::new("tab", NextControl, None),
        gpui::KeyBinding::new("shift-tab", PreviousControl, None),
        gpui::KeyBinding::new(
            if cfg!(target_os = "macos") {
                "cmd-k"
            } else {
                "ctrl-k"
            },
            TogglePageSearch,
            Some(navigation::HUB_CONTEXT),
        ),
        gpui::KeyBinding::new("escape", ClosePageSearch, Some(navigation::COMMAND_CONTEXT)),
        gpui::KeyBinding::new(
            "enter",
            OpenPageSearchResult,
            Some(navigation::COMMAND_CONTEXT),
        ),
    ]);
}

fn exit_when_all_windows_close(cx: &mut App) {
    cx.on_window_closed(|cx| {
        if cx.windows().is_empty() {
            cx.quit();
        }
    })
    .detach();
}

pub fn run(mut args: impl Iterator<Item = String>) -> ExitCode {
    let mut prepare = None;
    let root = match args.next().as_deref() {
        Some("--worker") => return crate::runtime::worker::run(args),
        Some("--demo") if args.next().is_none() => return demo::run(),
        Some("--prepare-templates") => {
            let Some(setup) = crate::desktop::template_paths::parse_template_setup(args) else {
                return ExitCode::from(2);
            };
            prepare = Some(setup);
            None
        }
        Some("--root") => match args.next() {
            Some(root) if !root.is_empty() && args.next().is_none() => Some(PathBuf::from(root)),
            _ => return ExitCode::from(2),
        },
        Some("--help" | "-h") => {
            println!(
                "Usage: script-hub-gui [--root <repository>]\n       script-hub-gui --demo | --prepare-templates <public.vault> <local-backup.vault> <config>..."
            );
            return ExitCode::SUCCESS;
        }
        Some(_) => return ExitCode::from(2),
        None => None,
    };
    let (preference_path, saved) = match settings::preferences_path() {
        Ok(path) => {
            let saved = settings::load(&path);
            (Some(path), saved)
        }
        Err(error) => (None, Err(error)),
    };
    let preferences_ready = saved.is_ok();
    let (preferences, message) = match saved {
        Ok(preferences) => (preferences.unwrap_or_default(), None),
        Err(error) => (Preferences::default(), Some(error)),
    };
    let result = Rc::new(Cell::new(ExitCode::SUCCESS));
    let exit = result.clone();
    Application::new().run(move |cx| {
        bind_keys(cx);
        #[cfg(target_os = "macos")]
        navigation::native_menu(preferences.language, cx);
        cx.set_global(UiStyle::from(&preferences));
        exit_when_all_windows_close(cx);
        let [width, height] = preferences.window.dimensions();
        let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
        let opened = cx.open_window(
            WindowOptions {
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some("Script Hub".into()),
                    ..Default::default()
                }),
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(750.), px(540.))),
                ..Default::default()
            },
            move |window, cx| {
                let root = cx.new(|cx| {
                    let mut hub =
                        Hub::new(preferences, preference_path, preferences_ready, message, cx);
                    hub.main_focus.focus(window);
                    cx.subscribe_in(
                        &hub.subscriptions,
                        window,
                        |hub, _, _: &subscriptions::QuitAfterLibraryReview, window, cx| {
                            if hub.can_close(cx) {
                                window.remove_window();
                            }
                        },
                    )
                    .detach();
                    cx.observe_window_appearance(window, |_, _, cx| cx.notify())
                        .detach();
                    if let Some((sources, public, backup)) = prepare {
                        hub.page = Page::Templates;
                        hub.templates.update(cx, |templates, cx| {
                            templates.prepare(sources, public, backup, cx)
                        });
                    } else {
                        hub.load_project(root, cx);
                    }
                    hub
                });
                let weak = root.downgrade();
                window.on_window_should_close(cx, move |_, cx| {
                    weak.update(cx, |hub, cx| hub.can_close(cx)).unwrap_or(true)
                });
                root
            },
        );
        if let Err(error) = opened {
            eprintln!("Cannot start Script Hub: {error}");
            exit.set(ExitCode::FAILURE);
            cx.quit();
        } else {
            cx.activate(true);
        }
    });
    result.get()
}
