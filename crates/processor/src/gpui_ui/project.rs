use super::{Hub, Page, Palette, UiStyle, button, chrome::choice, heading, panel};
use crate::desktop::i18n::Text;
use crate::desktop::template_paths::resolve_project_root;
use crate::runtime::catalog::{Catalog, ModulePlatform};
use crate::runtime::settings::{
    self, Accent, Density, Language, LogLevel, TemplateLock, Theme, WindowSize,
};
use gpui::{Context, Div, FontWeight, Window, div, prelude::*};
use std::path::PathBuf;

impl Hub {
    fn choose_project(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        let choice = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let result = choice.await;
            let _ = this.update(cx, |hub, cx| {
                hub.loading = false;
                match result {
                    Ok(Ok(Some(mut paths))) if paths.len() == 1 => {
                        hub.load_project(Some(paths.remove(0)), cx);
                    }
                    Ok(Ok(None)) => {}
                    _ => {
                        hub.message = Some(
                            hub.local(
                                "Could not select a repository.",
                                "无法选择仓库目录。",
                                "リポジトリを選択できませんでした。",
                            )
                            .into(),
                        )
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn load_project(&mut self, explicit: Option<PathBuf>, cx: &mut Context<Self>) {
        self.loading = true;
        let remembered = PathBuf::from(&self.saved_preferences.root);
        let task = cx.background_executor().spawn(async move {
            let root = resolve_project_root(
                explicit.as_deref(),
                Some(&remembered),
                std::env::current_exe().ok().as_deref(),
                std::env::current_dir().ok().as_deref(),
            )?;
            Ok::<_, String>(root.map(|root| {
                let surge = Catalog::load_platform(&root, ModulePlatform::Surge);
                let shadowrocket = Catalog::load_platform(&root, ModulePlatform::Shadowrocket);
                (root, surge, shadowrocket)
            }))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |hub, cx| {
                hub.loading = false;
                match result {
                    Ok(Some((root, surge, shadowrocket))) => {
                        hub.root = Some(root.clone());
                        hub.rule_sources
                            .update(cx, |view, cx| view.set_root(Some(root.clone()), cx));
                        if hub.page == Page::Vault {
                            hub.templates.update(cx, |templates, cx| {
                                templates.visit_project(Some(root.clone()), cx);
                            });
                        }
                        let mut warnings = Vec::new();
                        hub.surge = surge.unwrap_or_else(|error| {
                            warnings.push(error);
                            Catalog::bundled(ModulePlatform::Surge)
                        });
                        hub.shadowrocket = shadowrocket.unwrap_or_else(|error| {
                            warnings.push(error);
                            Catalog::bundled(ModulePlatform::Shadowrocket)
                        });
                        hub.reset_catalog_selection();
                        if !warnings.is_empty() {
                            hub.message = Some(warnings.join("\n"));
                        }
                    }
                    Ok(None) => {
                        hub.message = Some(hub.local(
                            "No accessible local repository. Using the bundled library.",
                            "未找到可访问的本地仓库，继续使用内置资源库。",
                            "ローカルリポジトリにアクセスできません。内蔵ライブラリを使用します。",
                        ).into());
                    }
                    Err(error) => {
                        if hub.root.take().is_some() {
                            hub.rule_sources
                                .update(cx, |view, cx| view.set_root(None, cx));
                            hub.surge = Catalog::bundled(ModulePlatform::Surge);
                            hub.shadowrocket = Catalog::bundled(ModulePlatform::Shadowrocket);
                            hub.reset_catalog_selection();
                            hub.templates.update(cx, |templates, cx| {
                                templates.detach_workspace(cx);
                            });
                        }
                        hub.message = Some(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn reset_catalog_selection(&mut self) {
        self.checked_modules.clear();
        self.checked_rules.clear();
        self.copy_feedback = Default::default();
        self.inspect_module = None;
        self.active_category = None;
    }

    fn save_preferences(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(path) = &self.preference_path else {
            self.message = Some(
                self.local(
                    "Settings storage is unavailable.",
                    "设置存储不可用。",
                    "設定を保存できません。",
                )
                .into(),
            );
            cx.notify();
            return false;
        };
        let mut preferences = self.preferences.clone();
        preferences.singbox = self.singbox.read(cx).value().trim().into();
        let saved = match settings::save(path, &preferences) {
            Ok(()) => {
                self.preferences = preferences;
                self.saved_preferences = self.preferences.clone();
                self.delivery.update(cx, |view, cx| {
                    view.set_policy(self.saved_preferences.template_lock, cx)
                });
                self.templates.update(cx, |view, cx| {
                    view.set_lock_policy(self.saved_preferences.template_lock, cx);
                });
                self.preferences_ready = true;
                self.history.update(cx, |view, cx| {
                    view.set_log_level(self.saved_preferences.gui_log_level, cx);
                    view.set_recording(Some(&self.saved_preferences));
                    if self.preferences.developer_mode {
                        view.refresh(cx);
                    }
                });
                self.message = Some(self.tr(Text::SettingsSaved).into());
                true
            }
            Err(error) => {
                self.message = Some(error);
                false
            }
        };
        cx.notify();
        saved
    }

    fn apply_settings_draft(&mut self, preferences: settings::Preferences, cx: &mut Context<Self>) {
        self.singbox.update(cx, |field, cx| {
            field.set_value(preferences.singbox.clone(), cx)
        });
        self.preferences = preferences;
        self.message = None;
        self.reset_language(cx);
        cx.set_global(UiStyle::from(&self.preferences));
        cx.refresh_windows();
    }

    fn finish_settings_quit(&mut self, save: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.close_blocked(cx) {
            self.can_close(cx);
        } else if !save || self.save_preferences(cx) {
            self.confirm_quit = false;
            window.remove_window();
        }
    }

    fn settings_quit_card(&self, palette: Palette, cx: &mut Context<Self>) -> Div {
        panel(palette)
            .p_4()
            .gap_3()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.tr(Text::UnsavedChanges)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .when(self.preference_path.is_some(), |row| {
                        row.child(
                            button(
                                "save-settings-quit",
                                self.tr(Text::SettingsSaveAndQuit),
                                palette,
                                true,
                            )
                            .on_click(cx.listener(
                                |hub, _, window, cx| hub.finish_settings_quit(true, window, cx),
                            )),
                        )
                    })
                    .child(
                        button(
                            "discard-settings-quit",
                            self.tr(Text::SettingsDiscardAndQuit),
                            palette,
                            false,
                        )
                        .on_click(cx.listener(|hub, _, window, cx| {
                            hub.finish_settings_quit(false, window, cx)
                        })),
                    )
                    .child(
                        button(
                            "cancel-settings-quit",
                            self.tr(Text::Cancel),
                            palette,
                            false,
                        )
                        .on_click(cx.listener(|hub, _, _, cx| {
                            hub.confirm_quit = false;
                            cx.notify();
                        })),
                    ),
            )
    }

    pub(super) fn settings_page(&self, palette: Palette, cx: &mut Context<Self>) -> Div {
        let theme = [Theme::System, Theme::Light, Theme::Dark];
        let language = [
            (Language::System, self.tr(Text::System)),
            (Language::En, "English"),
            (Language::ZhCn, "简体中文"),
            (Language::Ja, "日本語"),
        ];
        let accents = [
            (Accent::Purple, self.local("Violet", "紫色", "バイオレット")),
            (Accent::Blue, self.local("Blue", "蓝色", "ブルー")),
            (Accent::Teal, self.local("Teal", "青色", "ティール")),
            (Accent::Amber, self.local("Amber", "琥珀色", "アンバー")),
        ];
        let heading_style = |name| div().text_sm().font_weight(FontWeight::MEDIUM).child(name);
        let toggles = [
            (
                "setting-history",
                self.local("Keep task history", "保留任务历史", "タスク履歴を保持"),
                self.preferences.record_history,
            ),
            (
                "setting-developer",
                self.local("Developer mode", "开发者模式", "開発者モード"),
                self.preferences.developer_mode,
            ),
        ];
        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(heading(
                self.tr(Text::Settings),
                self.local(
                    "Appearance and application preferences",
                    "外观和应用偏好",
                    "外観とアプリの設定",
                ),
                palette,
            ))
            .when(self.confirm_quit, |page| {
                page.child(self.settings_quit_card(palette, cx))
            })
            .when(!self.preferences_ready, |page| {
                page.child(
                    panel(palette)
                        .p_4()
                        .child(self.tr(Text::HistorySettingsUnavailable)),
                )
            })
            .child(
                panel(palette)
                    .p_5()
                    .gap_3()
                    .child(heading_style(self.tr(Text::Theme)))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .children(theme.map(|theme| {
                                let label = self.tr(match theme {
                                    Theme::System => Text::System,
                                    Theme::Light => Text::Light,
                                    Theme::Dark => Text::Dark,
                                });
                                choice(
                                    ("set-theme", theme as usize),
                                    label,
                                    palette,
                                    self.preferences.theme == theme,
                                )
                                .on_click(cx.listener(
                                    move |hub, _, _, cx| {
                                        hub.preferences.theme = theme;
                                        cx.set_global(UiStyle::from(&hub.preferences));
                                        cx.refresh_windows();
                                        cx.notify();
                                    },
                                ))
                            })),
                    )
                    .child(heading_style(self.local("Accent", "强调色", "アクセント")))
                    .child(div().flex().flex_wrap().gap_2().children(accents.map(
                        |(accent, label)| {
                            choice(
                                ("set-accent", accent as usize),
                                label,
                                palette,
                                self.preferences.accent == accent,
                            )
                            .gap_2()
                            .child(
                                div().size(gpui::px(12.)).rounded_full().bg(Palette::new(
                                    palette.dark,
                                    accent,
                                )
                                .accent),
                            )
                            .on_click(cx.listener(
                                move |hub, _, _, cx| {
                                    hub.preferences.accent = accent;
                                    cx.set_global(UiStyle::from(&hub.preferences));
                                    cx.refresh_windows();
                                    cx.notify();
                                },
                            ))
                        },
                    )))
                    .child(heading_style(self.tr(Text::Language)))
                    .child(div().flex().flex_wrap().gap_2().children(language.map(
                        |(language, label)| {
                            choice(
                                ("set-language", language as usize),
                                label,
                                palette,
                                self.preferences.language == language,
                            )
                            .on_click(cx.listener(
                                move |hub, _, _, cx| {
                                    hub.preferences.language = language;
                                    hub.reset_language(cx);
                                },
                            ))
                        },
                    )))
                    .child(heading_style(self.local(
                        "List density",
                        "列表密度",
                        "リストの密度",
                    )))
                    .child(
                        div().flex().flex_wrap().gap_2().children(
                            [
                                (
                                    Density::Comfortable,
                                    self.local("Comfortable", "舒适", "ゆったり"),
                                ),
                                (
                                    Density::Compact,
                                    self.local("Compact", "紧凑", "コンパクト"),
                                ),
                            ]
                            .map(|(density, label)| {
                                choice(
                                    ("set-density", density as usize),
                                    label,
                                    palette,
                                    self.preferences.density == density,
                                )
                                .on_click(cx.listener(
                                    move |hub, _, _, cx| {
                                        hub.preferences.density = density;
                                        cx.notify();
                                    },
                                ))
                            }),
                        ),
                    )
                    .child(heading_style(self.local(
                        "View transitions",
                        "页面切换动效",
                        "画面切り替えのアニメーション",
                    )))
                    .child(
                        div().flex().flex_wrap().gap_2().children(
                            [
                                (false, self.tr(Text::SupportStatusOff)),
                                (true, self.tr(Text::SupportStatusOn)),
                            ]
                            .map(|(enabled, label)| {
                                choice(
                                    ("set-transitions", usize::from(enabled)),
                                    label,
                                    palette,
                                    self.preferences.enable_transitions == enabled,
                                )
                                .on_click(cx.listener(
                                    move |hub, _, _, cx| {
                                        hub.preferences.enable_transitions = enabled;
                                        cx.notify();
                                    },
                                ))
                            }),
                        ),
                    )
                    .child(heading_style(self.local(
                        "Interface scale",
                        "界面缩放",
                        "表示倍率",
                    )))
                    .child(
                        div().flex().flex_wrap().gap_2().children(
                            [
                                80u16,
                                90,
                                100,
                                115,
                                130,
                                150,
                                self.preferences.scale_percent,
                            ]
                            .into_iter()
                            .collect::<std::collections::BTreeSet<_>>()
                            .into_iter()
                            .map(|scale| {
                                choice(
                                    ("set-scale", usize::from(scale)),
                                    format!("{scale}%"),
                                    palette,
                                    self.preferences.scale_percent == scale,
                                )
                                .on_click(cx.listener(
                                    move |hub, _, _, cx| {
                                        hub.preferences.scale_percent = scale;
                                        cx.notify();
                                    },
                                ))
                            }),
                        ),
                    )
                    .child(heading_style(self.local(
                        "Window size on next launch",
                        "下次启动时的窗口尺寸",
                        "次回起動時のウィンドウサイズ",
                    )))
                    .child(
                        div().flex().flex_wrap().gap_2().children(
                            [
                                (
                                    WindowSize::Compact,
                                    self.local("Compact", "小", "コンパクト"),
                                ),
                                (WindowSize::Standard, self.local("Standard", "标准", "標準")),
                                (WindowSize::Wide, self.local("Wide", "宽", "ワイド")),
                            ]
                            .map(|(size, label)| {
                                choice(
                                    ("set-window", size as usize),
                                    label,
                                    palette,
                                    self.preferences.window == size,
                                )
                                .on_click(cx.listener(
                                    move |hub, _, _, cx| {
                                        hub.preferences.window = size;
                                        cx.notify();
                                    },
                                ))
                            }),
                        ),
                    ),
            )
            .child(self.template_lock_settings(palette, cx))
            .child(
                panel(palette)
                    .p_5()
                    .gap_3()
                    .child(heading_style(self.local(
                        "Relay and diagnostics",
                        "中继与诊断",
                        "中継と診断",
                    )))
                    .child(self.singbox.clone())
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .children(toggles.into_iter().map(|(id, label, enabled)| {
                                button(
                                    id,
                                    format!("{} {label}", if enabled { "✓" } else { "□" }),
                                    palette,
                                    false,
                                )
                                .on_click(cx.listener(
                                    move |hub, _, _, cx| {
                                        match id {
                                            "setting-history" => {
                                                hub.preferences.record_history =
                                                    !hub.preferences.record_history
                                            }
                                            "setting-developer" => {
                                                hub.preferences.developer_mode =
                                                    !hub.preferences.developer_mode;
                                                if hub.preferences.developer_mode {
                                                    hub.history
                                                        .update(cx, |view, cx| view.refresh(cx));
                                                } else {
                                                    hub.history.update(cx, |view, _| {
                                                        view.dismiss_confirmation()
                                                    });
                                                }
                                            }
                                            _ => unreachable!(),
                                        }
                                        cx.notify();
                                    },
                                ))
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .when(cfg!(target_os = "macos") && self.root.is_none(), |row| {
                                row.child(
                                    button(
                                        "load-local-project",
                                        self.local(
                                            "Choose repository folder for this session…",
                                            "选择本次使用的仓库文件夹…",
                                            "今回使用するリポジトリを選択…",
                                        ),
                                        palette,
                                        false,
                                    )
                                    .on_click(cx.listener(
                                        |hub, _, _, cx| {
                                            hub.choose_project(cx);
                                        },
                                    )),
                                )
                            })
                            .child(
                                button(
                                    "save-preferences",
                                    self.local("Save settings", "保存设置", "設定を保存"),
                                    palette,
                                    true,
                                )
                                .on_click(cx.listener(
                                    |hub, _, _, cx| {
                                        hub.save_preferences(cx);
                                    },
                                )),
                            )
                            .child(
                                button(
                                    "revert-preferences",
                                    self.local("Revert changes", "撤销更改", "変更を取り消す"),
                                    palette,
                                    false,
                                )
                                .on_click(cx.listener(
                                    |hub, _, _, cx| {
                                        hub.apply_settings_draft(hub.saved_preferences.clone(), cx);
                                    },
                                )),
                            )
                            .child(
                                button(
                                    "reset-settings",
                                    self.tr(Text::ResetSettings),
                                    palette,
                                    false,
                                )
                                .on_click(cx.listener(
                                    |hub, _, _, cx| {
                                        hub.apply_settings_draft(
                                            settings::Preferences {
                                                root: hub.preferences.root.clone(),
                                                ..Default::default()
                                            },
                                            cx,
                                        );
                                    },
                                )),
                            )
                            .child(
                                button(
                                    "quit-settings",
                                    self.tr(Text::SettingsQuit),
                                    palette,
                                    false,
                                )
                                .on_click(cx.listener(
                                    |hub, _, window, cx| {
                                        if hub.can_close(cx) {
                                            window.remove_window();
                                        }
                                    },
                                )),
                            ),
                    ),
            )
            .when(self.preferences.developer_mode, |page| {
                page.child(self.log_settings(palette, cx))
                    .child(self.history.clone())
            })
            .child(self.settings_tools(palette, cx))
    }

    fn template_lock_settings(&self, p: Palette, cx: &Context<Self>) -> Div {
        let selected = self.preferences.template_lock;
        let custom = match selected {
            TemplateLock::Custom(value) => value,
            _ => 10,
        };
        let options = [
            (TemplateLock::Adaptive, Text::VaultAdaptive),
            (TemplateLock::Sensitive, Text::VaultSensitive),
            (TemplateLock::Relaxed, Text::VaultRelaxed),
            (TemplateLock::Custom(custom), Text::VaultCustom),
            (TemplateLock::Off, Text::SupportStatusOff),
        ];
        panel(p)
            .p_5()
            .gap_3()
            .child(heading(
                self.tr(Text::VaultTimeout),
                self.tr(Text::VaultTimeoutHelp),
                p,
            ))
            .child(
                div().flex().child(
                    button(
                        "manage-vault",
                        self.local(
                            "Manage encrypted libraries",
                            "管理加密模板库",
                            "暗号化ライブラリの管理",
                        ),
                        p,
                        false,
                    )
                    .on_click(cx.listener(|hub, _, _, cx| hub.navigate(Page::Vault, cx))),
                ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children(
                        options
                            .into_iter()
                            .enumerate()
                            .map(|(index, (policy, label))| {
                                choice(
                                    ("template-lock", index),
                                    self.tr(label),
                                    p,
                                    selected == policy,
                                )
                                .on_click(cx.listener(
                                    move |hub, _, _, cx| {
                                        hub.preferences.template_lock = policy;
                                        cx.notify();
                                    },
                                ))
                            }),
                    ),
            )
            .when(matches!(selected, TemplateLock::Custom(_)), |card| {
                card.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(format!("{custom} {}", self.tr(Text::VaultMinutes)))
                        .children([-5i8, -1, 1, 5].into_iter().enumerate().map(|(i, step)| {
                            button(("lock-minutes", i), format!("{step:+}"), p, false).on_click(
                                cx.listener(move |hub, _, _, cx| {
                                    hub.preferences.template_lock = TemplateLock::Custom(
                                        custom.saturating_add_signed(step).clamp(1, 120),
                                    );
                                    cx.notify();
                                }),
                            )
                        })),
                )
            })
    }

    fn log_settings(&self, palette: Palette, cx: &mut Context<Self>) -> Div {
        let label = |level| {
            self.tr(match level {
                LogLevel::Off => Text::SupportStatusOff,
                LogLevel::Error => Text::LogLevelError,
                LogLevel::Warning => Text::LogLevelWarning,
                LogLevel::Info => Text::LogLevelInfo,
                LogLevel::All => Text::LogLevelAll,
            })
        };
        let mut card = panel(palette).p_5().gap_3().child(heading(
            self.tr(Text::Logs),
            self.tr(Text::LogSettingsIntro),
            palette,
        ));
        for (file, title, selected) in [
            (false, Text::GuiLogLevel, self.preferences.gui_log_level),
            (
                true,
                Text::FileLogLevel,
                self.preferences.configured_file_log_level(),
            ),
        ] {
            card = card
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .child(self.tr(title)),
                )
                .child(
                    div().flex().flex_wrap().gap_2().children(
                        LogLevel::OPTIONS
                            .into_iter()
                            .enumerate()
                            .map(|(index, level)| {
                                button(
                                    (
                                        if file {
                                            "file-log-level"
                                        } else {
                                            "gui-log-level"
                                        },
                                        index,
                                    ),
                                    label(level),
                                    palette,
                                    selected == level,
                                )
                                .on_click(cx.listener(
                                    move |hub, _, _, cx| {
                                        if file {
                                            hub.preferences.file_log_level = Some(level);
                                        } else {
                                            hub.preferences.gui_log_level = level;
                                        }
                                        cx.notify();
                                    },
                                ))
                            }),
                    ),
                );
        }
        card
    }

    fn settings_tools(&self, palette: Palette, cx: &mut Context<Self>) -> Div {
        panel(palette)
            .p_5()
            .gap_3()
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.local("Offline demo", "离线演示", "オフラインデモ")),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(palette.muted)
                    .child(self.tr(Text::RelayDemoOffline)),
            )
            .child(
                div().flex().flex_wrap().gap_2().child(
                    button(
                        "open-demo",
                        self.tr(Text::RelayDemoOpenWindow),
                        palette,
                        true,
                    )
                    .on_click(cx.listener(|hub, _, _, cx| hub.open_demo(cx))),
                ),
            )
    }
}
