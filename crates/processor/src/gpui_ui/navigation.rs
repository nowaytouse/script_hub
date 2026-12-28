use super::{Hub, Page, Palette, button, panel};
use crate::desktop::i18n::Text;
use gpui::{App, Context, Div, Focusable, FontWeight, Window, div, prelude::*};

pub(super) const COMMAND_CONTEXT: &str = "HubPageSearch";
pub(super) const HUB_CONTEXT: &str = "ScriptHub";

const PAGES: [Page; 8] = [
    Page::Overview,
    Page::Modules,
    Page::Rules,
    Page::Templates,
    Page::Subscriptions,
    Page::Relay,
    Page::Settings,
    Page::About,
];

#[cfg(target_os = "macos")]
pub(super) fn native_menu(language: crate::runtime::settings::Language, cx: &App) {
    use gpui::{Menu, MenuItem};
    let label = |key| crate::desktop::i18n::text(language, key);
    cx.set_menus(vec![
        Menu {
            disabled: false,
            name: "Script Hub".into(),
            items: vec![
                MenuItem::action(label(Text::About), super::OpenAbout),
                MenuItem::action(label(Text::Settings), super::OpenSettings),
                MenuItem::separator(),
                MenuItem::action(label(Text::SettingsQuit), super::RequestClose),
            ],
        },
        Menu {
            disabled: false,
            name: label(Text::NavigateMenu).into(),
            items: vec![
                MenuItem::action(label(Text::ResourceLibrary), super::OpenResourceLibrary),
                MenuItem::action("Rust Sub-Store", super::OpenRustStore),
                MenuItem::action(label(Text::PageSearchMenu), super::TogglePageSearch),
                MenuItem::action(
                    super::localized(
                        language,
                        "Read current view",
                        "读取当前视图",
                        "現在の画面を読み上げる",
                    ),
                    super::ReadCurrentView,
                ),
            ],
        },
        Menu {
            disabled: false,
            name: label(Text::ResourceLibrary).into(),
            items: vec![
                MenuItem::action(
                    super::localized(language, "Search modules", "搜索模块", "モジュールを検索"),
                    super::SearchModules,
                ),
                MenuItem::action(
                    super::localized(
                        language,
                        "Search rule sets",
                        "搜索规则集",
                        "ルールセットを検索",
                    ),
                    super::SearchRules,
                ),
                MenuItem::action(label(Text::Templates), super::OpenTemplates),
            ],
        },
        Menu {
            disabled: false,
            name: "Rust Sub-Store".into(),
            items: vec![
                MenuItem::action(
                    super::localized(language, "Load file", "载入文件", "ファイルを読み込む"),
                    super::RelayLoadFile,
                ),
                MenuItem::action(
                    super::localized(
                        language,
                        "Load clipboard",
                        "载入剪贴板",
                        "クリップボードを読み込む",
                    ),
                    super::RelayLoadClipboard,
                ),
                MenuItem::action(
                    super::localized(
                        language,
                        "Review source or run preview",
                        "检查来源或运行预览",
                        "ソースを確認またはプレビュー",
                    ),
                    super::RelayPreview,
                ),
            ],
        },
    ]);
}

impl Hub {
    pub(super) fn accessible_summary(&self, cx: &App) -> String {
        match self.page {
            Page::Overview | Page::Modules | Page::Rules => {
                let modules = match self.module_platform {
                    crate::runtime::catalog::ModulePlatform::Surge => &self.surge.modules,
                    crate::runtime::catalog::ModulePlatform::Shadowrocket => {
                        &self.shadowrocket.modules
                    }
                };
                let filter = self.search.read(cx).value().trim().to_lowercase();
                let category = self.active_category.as_deref().unwrap_or("");
                let mut visible: Vec<_> = modules
                    .iter()
                    .filter(|module| module.matches(&filter, category))
                    .collect();
                visible.sort_by_key(|module| !module.filename.contains("PROMAX (Kali-style)"));
                let query = self.rule_search.read(cx).value().trim().to_lowercase();
                let rules: Vec<_> = self
                    .surge
                    .rules
                    .iter()
                    .filter(|rule| {
                        rule.name.to_lowercase().contains(&query)
                            || rule.category.to_lowercase().contains(&query)
                    })
                    .collect();
                let mut lines = Vec::new();
                if self.page != Page::Rules {
                    lines.push(format!(
                        "{}: {}. {}: {}.",
                        self.tr(Text::Modules),
                        visible.len(),
                        self.tr(Text::Selected),
                        self.checked_modules.len()
                    ));
                    lines.extend(visible.iter().take(20).map(|module| module.name.clone()));
                    if visible.len() > 20 {
                        lines.push(
                            self.local(
                                "Only the first 20 matches are listed.",
                                "仅列出前 20 个结果。",
                                "先頭の 20 件のみ表示しています。",
                            )
                            .into(),
                        );
                    }
                }
                if self.page != Page::Modules {
                    lines.push(format!(
                        "{}: {}. {}: {}.",
                        self.local("Rule sets", "规则集", "ルールセット"),
                        rules.len(),
                        self.tr(Text::Selected),
                        self.checked_rules.len()
                    ));
                    lines.extend(rules.iter().take(20).map(|rule| rule.name.clone()));
                    if rules.len() > 20 {
                        lines.push(
                            self.local(
                                "Only the first 20 matches are listed.",
                                "仅列出前 20 个结果。",
                                "先頭の 20 件のみ表示しています。",
                            )
                            .into(),
                        );
                    }
                }
                if self.page == Page::Modules && self.copy_feedback.last.is_some() {
                    lines.insert(
                        0,
                        self.local(
                            "Last module link copy: successful.",
                            "上次模块链接复制成功。",
                            "前回のモジュールリンクのコピーに成功しました。",
                        )
                        .into(),
                    );
                }
                lines.join("\n")
            }
            Page::Templates => self.delivery.read(cx).accessible_summary(cx),
            Page::Vault => self.templates.read(cx).accessible_summary(),
            Page::Relay | Page::Subscriptions => self.subscriptions.read(cx).accessible_summary(cx),
            _ => self
                .local(
                    "Use the page controls or navigation menu to continue.",
                    "请使用页面控件或导航菜单继续。",
                    "画面のコントロールまたはナビゲーションメニューを使用してください。",
                )
                .into(),
        }
    }

    pub(super) fn toggle_page_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page_search_open {
            self.close_page_search(cx);
            self.main_focus.focus(window, cx);
        } else {
            self.page_search_open = true;
            self.page_query.read(cx).focus_handle(cx).focus(window, cx);
            cx.notify();
        }
    }

    pub(super) fn close_page_search(&mut self, cx: &mut Context<Self>) {
        if self.page_search_open {
            self.page_search_open = false;
            self.page_query.update(cx, super::input::TextInput::clear);
            cx.notify();
        }
    }

    fn matching_pages(&self, cx: &App) -> impl Iterator<Item = Page> + use<> {
        let query = self.page_query.read(cx).value().trim().to_lowercase();
        let language = self.preferences.language;
        PAGES.into_iter().filter(move |page| {
            query.is_empty()
                || page.label(language).to_lowercase().contains(&query)
                || page.section_label(language).to_lowercase().contains(&query)
        })
    }

    pub(super) fn open_first_matching_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page_search_open
            && let Some(page) = self.matching_pages(cx).next()
        {
            self.navigate(page, cx);
            self.main_focus.focus(window, cx);
        }
    }

    pub(super) fn page_search(&self, palette: Palette, cx: &mut Context<Self>) -> Div {
        let matches = self.matching_pages(cx).collect::<Vec<_>>();
        div().px_5().py_3().child(
            panel(palette).p_4().gap_3().child(
                div()
                    .id("page-search")
                    .key_context(COMMAND_CONTEXT)
                    .flex()
                    .flex_col()
                    .gap_3()
                    .on_action(cx.listener(|hub, _: &super::ClosePageSearch, window, cx| {
                        hub.close_page_search(cx);
                        hub.main_focus.focus(window, cx);
                    }))
                    .on_action(
                        cx.listener(|hub, _: &super::OpenPageSearchResult, window, cx| {
                            hub.open_first_matching_page(window, cx)
                        }),
                    )
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.tr(Text::NavigateMenu)),
                    )
                    .child(self.page_query.clone())
                    .when(matches.is_empty(), |search| {
                        search.child(div().text_sm().text_color(palette.muted).child(self.local(
                            "No matching pages",
                            "没有匹配的页面",
                            "一致するページがありません",
                        )))
                    })
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .children(matches.into_iter().map(|page| {
                                button(
                                    ("page-search-result", page as usize),
                                    page.label(self.preferences.language),
                                    palette,
                                    self.page == page,
                                )
                                .on_click(cx.listener(
                                    move |hub, _, window, cx| {
                                        hub.navigate(page, cx);
                                        hub.main_focus.focus(window, cx);
                                    },
                                ))
                            })),
                    ),
            ),
        )
    }

    pub(super) fn store_switcher(&self, palette: Palette, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_wrap()
            .gap_1()
            .children([Page::Relay, Page::Subscriptions].map(|page| {
                super::chrome::choice(
                    ("store-page", page as usize),
                    page.label(self.preferences.language),
                    palette,
                    self.page == page,
                )
                .on_click(cx.listener(move |hub, _, _, cx| {
                    if hub.page != page {
                        hub.navigate(page, cx);
                    }
                }))
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_feedback_is_scoped_and_repeatable() {
        let now = std::time::Instant::now();
        let mut feedback = super::super::CopyFeedback::default();
        let key = ("config", 0);
        assert!(!feedback.active(key, now));
        feedback.last = Some((key, now + std::time::Duration::from_secs(1)));
        assert!(feedback.active(key, now));
        assert!(!feedback.active(("other", 0), now));
        let boundary = now + std::time::Duration::from_secs(1);
        assert!(!feedback.active(key, boundary));
        feedback.last = Some((key, boundary + std::time::Duration::from_secs(1)));
        assert!(feedback.active(key, boundary));
    }

    #[test]
    fn every_searchable_page_has_a_workspace() {
        for page in PAGES {
            assert!([Page::Overview, Page::Relay, Page::Settings].contains(&page.section()));
            assert_eq!(
                PAGES.iter().filter(|candidate| **candidate == page).count(),
                1
            );
        }
    }

    #[test]
    fn reduced_motion_takes_precedence_over_transition_preference() {
        assert!(!super::super::should_animate(false, false));
        assert!(!super::super::should_animate(false, true));
        assert!(!super::super::should_animate(true, true));
        assert!(super::super::should_animate(true, false));
    }
}
