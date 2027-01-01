use super::{Hub, Palette, button, chrome::choice, heading, panel};
use crate::desktop::i18n::Text;
use crate::general_update::manual_routing::FLCLASH;
use crate::pipeline::geo_rulesets::{ASN_URL, GEOSITE_URL, MMDB_URL};
use crate::runtime::catalog::{
    Catalog, ModuleItem, ModulePlatform, selected_flclash_urls, selected_module_urls,
    selected_rule_urls, selected_surge_rule_set_snippets,
};
use gpui::{
    Context, Div, FontWeight, Window, div, img, linear_color_stop, linear_gradient, prelude::*, px,
};
use std::collections::BTreeSet;

const GEO_RESOURCES: [(&str, &str); 3] = [
    ("MMDB · Country", MMDB_URL),
    ("ASN", ASN_URL),
    ("GEOSITE", GEOSITE_URL),
];
const GEO_FRAGMENT: &str = include_str!("../../../../rulesets/GeoData/flclash-geo.yaml");

fn manual_routing_url() -> String {
    format!("https://raw.githubusercontent.com/nowaytouse/script_hub/master/{FLCLASH}")
}

fn selection_box(checked: bool, p: Palette) -> Div {
    div()
        .size(px(17.))
        .flex_shrink_0()
        .rounded_sm()
        .border_1()
        .border_color(if checked { p.accent } else { p.muted })
        .bg(if checked { p.accent } else { p.surface })
        .flex()
        .justify_center()
        .items_center()
        .text_size(px(12.))
        .text_color(p.on_accent)
        .child(if checked { "✓" } else { "" })
}

// The publisher may repeat the update date in the name and the metadata.
fn detail_title<'a>(name: &'a str, date: &str) -> &'a str {
    let Some((title, suffix)) = name.rsplit_once(" - [") else {
        return name;
    };
    let Some(day) = suffix.strip_suffix(']') else {
        return name;
    };
    if !title.trim().is_empty()
        && day.len() == 10
        && date.split_whitespace().next() == Some(day)
        && jiff::civil::Date::strptime("%Y-%m-%d", day).is_ok()
    {
        title
    } else {
        name
    }
}

impl Hub {
    fn catalog_heading(
        &self,
        title: &'static str,
        help: &'static str,
        window: &Window,
        p: Palette,
    ) -> Div {
        let illustrated = window.viewport_size().width
            >= px(990. * f32::from(self.preferences.scale_percent) / 100.);
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .rounded_xl()
            .border_1()
            .border_color(p.border)
            .overflow_hidden()
            .bg(linear_gradient(
                90.,
                linear_color_stop(p.surface, 0.),
                linear_color_stop(p.tint, 1.),
            ))
            .px_5()
            .py_3()
            .child(heading(title, help, p).flex_1().min_w_0())
            .when(illustrated, |row| {
                row.child(
                    img(self.catalog_art.clone())
                        .w(px(128.))
                        .h(px(86.))
                        .flex_shrink_0(),
                )
            })
    }

    fn category_label<'a>(&self, category: &'a str) -> &'a str {
        match category {
            "amplify_nexus" => self.local("App enhancements", "应用增强", "アプリ拡張"),
            "studio" => "PROMAX Studio",
            "head_expanse" => self.local(
                "Network and filtering",
                "网络与过滤",
                "ネットワークとフィルタリング",
            ),
            _ => category,
        }
    }

    fn module_catalog(&self) -> &Catalog {
        match self.module_platform {
            ModulePlatform::Surge => &self.surge,
            ModulePlatform::Shadowrocket => &self.shadowrocket,
        }
    }

    fn change_platform(&mut self, platform: ModulePlatform, cx: &mut Context<Self>) {
        self.module_platform = platform;
        self.active_category = None;
        self.inspect_module = None;
        self.checked_modules.clear();
        self.copy_feedback = Default::default();
        cx.notify();
    }

    pub(super) fn modules_page(
        &mut self,
        window: &Window,
        palette: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let filter = self.search.read(cx).value().trim().to_lowercase();
        let catalog = self.module_catalog();
        let categories: BTreeSet<_> = catalog
            .modules
            .iter()
            .map(|module| module.category.clone())
            .collect();
        let category = self.active_category.as_deref().unwrap_or("");
        let mut visible: Vec<_> = catalog
            .modules
            .iter()
            .enumerate()
            .filter(|(_, module)| module.matches(&filter, category))
            .map(|(index, _)| index)
            .collect();
        visible.sort_by_key(|&index| {
            !catalog.modules[index]
                .filename
                .contains("PROMAX (Kali-style)")
        });
        let inspection = self
            .inspect_module
            .filter(|index| visible.contains(index))
            .or(visible.first().copied());
        let module_count = format!("{} / {}", visible.len(), catalog.modules.len());
        let all_label = self.local("All categories", "所有类别", "すべてのカテゴリ");
        let category_filters: Vec<_> = std::iter::once((None, all_label.to_owned()))
            .chain(categories.into_iter().map(|name| {
                let label = self.category_label(&name).to_owned();
                (Some(name), label)
            }))
            .enumerate()
            .map(|(index, (category, label))| {
                choice(
                    ("category", index),
                    label,
                    palette,
                    self.active_category == category,
                )
                .on_click(cx.listener(move |hub, _, _, cx| {
                    hub.active_category = category.clone();
                    cx.notify();
                }))
            })
            .collect();
        let all_visible = visible
            .iter()
            .copied()
            .filter(|&index| catalog.modules[index].merged_into.is_empty())
            .collect::<Vec<_>>();
        let wide = window.viewport_size().width
            >= px(1040. * f32::from(self.preferences.scale_percent) / 100.);
        let count = self.checked_modules.len();
        let column = div()
            .min_w_0()
            .when_else(wide, |col| col.flex_1(), |col| col.w_full())
            .child(
                panel(palette)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .flex_wrap()
                            .gap_2()
                            .px_4()
                            .py_2()
                            .border_b_1()
                            .border_color(palette.border)
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(self.tr(Text::Modules)),
                                    )
                                    .child(
                                        div()
                                            .rounded_md()
                                            .bg(palette.subtle)
                                            .px_2()
                                            .text_xs()
                                            .text_color(palette.muted)
                                            .child(module_count),
                                    ),
                            )
                            .when(!all_visible.is_empty(), |row| {
                                row.child(
                                    choice(
                                        "select-visible-modules",
                                        self.tr(Text::SelectVisible),
                                        palette,
                                        false,
                                    )
                                    .on_click(cx.listener(
                                        move |hub, _, _, cx| {
                                            hub.checked_modules.extend(all_visible.iter().copied());
                                            hub.copy_feedback = Default::default();
                                            cx.notify();
                                        },
                                    )),
                                )
                            }),
                    )
                    .child(
                        div()
                            .id("module-list")
                            .overflow_y_scroll()
                            .max_h(px(if wide { 485. } else { 245. }))
                            .when(visible.is_empty(), |list| {
                                list.child(div().p_5().text_color(palette.muted).child(self.local(
                                    "No matching modules",
                                    "找不到符合条件的模块",
                                    "一致するモジュールがありません",
                                )))
                            })
                            .children(visible.iter().map(|&index| {
                                let module = &catalog.modules[index];
                                let active = inspection == Some(index);
                                let row = self.module_row(index, module, active, palette, cx);
                                if wide || !active || !module.merged_into.is_empty() {
                                    return row;
                                }
                                div().flex().flex_col().bg(palette.tint).child(row).child(
                                    div().px_4().py_2().child(self.module_links(
                                        Some(index),
                                        palette,
                                        cx,
                                    )),
                                )
                            })),
                    ),
            );
        let detail = if let Some(index) = inspection {
            self.module_detail(index, &catalog.modules[index], wide, palette, cx)
        } else {
            panel(palette)
                .p_5()
                .text_color(palette.muted)
                .child(self.local(
                    "Select a module to view its links.",
                    "选择模块查看订阅链接。",
                    "モジュールを選択してリンクを表示します。",
                ))
        };
        let list_and_detail = div()
            .flex()
            .gap_4()
            .items_start()
            .when(!wide, |node| node.flex_col())
            .child(column)
            .child(
                detail
                    .w_full()
                    .when(wide, |node| node.w(px(348.)).flex_shrink_0()),
            );
        let platforms = [
            (ModulePlatform::Surge, "Surge + FlClash RS"),
            (ModulePlatform::Shadowrocket, "Shadowrocket"),
        ];
        let clients = div()
            .flex()
            .flex_shrink_0()
            .flex_wrap()
            .gap_1()
            .children(platforms.map(|(platform, name)| {
                choice(name, name, palette, platform == self.module_platform).on_click(cx.listener(
                    move |hub, _, _, cx| {
                        if hub.module_platform != platform {
                            hub.change_platform(platform, cx);
                        }
                    },
                ))
            }));
        let filters = panel(palette)
            .p_3()
            .gap_2()
            .child(
                div()
                    .flex()
                    .gap_3()
                    .when_else(wide, |row| row.items_center(), |row| row.flex_col())
                    .child(clients)
                    .child(
                        div()
                            .min_w_0()
                            .when(wide, |node| node.flex_1())
                            .child(self.search.clone()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .children(category_filters),
            );
        let intro = self.local(
            "Browse published modules and copy an installation link for your client.",
            "按客户端和类别筛选模块，查看详情并复制安装链接。",
            "クライアントとカテゴリでモジュールを絞り込み、インストールリンクをコピーできます。",
        );
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(self.catalog_heading(self.tr(Text::Modules), intro, window, palette))
            .child(filters)
            .when(count > 0, |page| {
                let clear = button(
                    "clear-module-selection",
                    self.local("Clear selection", "清除选择", "選択を解除"),
                    palette,
                    false,
                )
                .on_click(cx.listener(|hub, _, _, cx| {
                    hub.checked_modules.clear();
                    hub.copy_feedback = Default::default();
                    cx.notify();
                }));
                page.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .flex_wrap()
                        .child(div().text_sm().text_color(palette.muted).child(format!(
                            "{} {}",
                            self.tr(Text::Selected),
                            count
                        )))
                        .child(clear)
                        .child(self.module_links(None, palette, cx)),
                )
            })
            .child(list_and_detail)
    }

    fn module_links(&self, single: Option<usize>, palette: Palette, cx: &mut Context<Self>) -> Div {
        let actions = match single {
            Some(index) => [
                (("copy-module-github", index), Text::CopyGithub, true),
                (("copy-module-cdn", index), Text::CopyCdn, false),
            ],
            None => [
                (("copy-modules-github", 0), Text::CopySelectedGithub, true),
                (("copy-modules-cdn", 0), Text::CopySelectedCdn, false),
            ],
        };
        div()
            .flex()
            .gap_2()
            .flex_wrap()
            .when(self.module_platform == ModulePlatform::Surge, |row| {
                let key = ("copy-flclash", single.unwrap_or(usize::MAX));
                let helpers = single.and_then(|index| {
                    self.module_catalog()
                        .modules
                        .get(index)?
                        .flclash_vendor_url()
                });
                let selected = single.map(|index| BTreeSet::from([index]));
                let Some(links) = selected_flclash_urls(
                    &self.module_catalog().modules,
                    selected.as_ref().unwrap_or(&self.checked_modules),
                ) else {
                    return row;
                };
                let label = if links.includes_promax {
                    if single.is_some() {
                        "FlClash RS · PROMAX"
                    } else {
                        self.local(
                            "FlClash RS incl. PROMAX",
                            "FlClash RS · 含独立 PROMAX",
                            "FlClash RS · PROMAX 含む",
                        )
                    }
                } else if helpers.is_some() {
                    "FlClash RS · Unified"
                } else {
                    "FlClash RS"
                };
                row.child(
                    self.copy_feedback
                        .button(key, self.preferences.language, label, palette, false)
                        .on_click(cx.listener(move |hub, _, _, cx| {
                            hub.copy(links.urls.clone(), cx);
                            hub.copy_feedback.mark(key, cx);
                        })),
                )
                .when_some(helpers, |row, url| {
                    let key = ("copy-flclash-vendor", key.1);
                    row.child(
                        self.copy_feedback
                            .button(
                                key,
                                self.preferences.language,
                                "FlClash RS · Vendor",
                                palette,
                                false,
                            )
                            .on_click(cx.listener(move |hub, _, _, cx| {
                                hub.copy(url.clone(), cx);
                                hub.copy_feedback.mark(key, cx);
                            })),
                    )
                })
            })
            .children(actions.map(|(key, label, github)| {
                self.copy_feedback
                    .button(
                        key,
                        self.preferences.language,
                        self.tr(label),
                        palette,
                        github,
                    )
                    .on_click(cx.listener(move |hub, _, _, cx| {
                        let selected = single.map(|index| BTreeSet::from([index]));
                        let links = selected_module_urls(
                            &hub.module_catalog().modules,
                            selected.as_ref().unwrap_or(&hub.checked_modules),
                            github,
                        );
                        if !links.is_empty() {
                            hub.copy(links, cx);
                            hub.copy_feedback.mark(key, cx);
                        }
                    }))
            }))
    }

    fn module_row(
        &self,
        index: usize,
        module: &ModuleItem,
        active: bool,
        palette: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let checked = self.checked_modules.contains(&index);
        let status = if module.merged_into.is_empty() {
            self.category_label(&module.category).to_owned()
        } else {
            format!("{} {}", self.tr(Text::MergedInto), module.merged_into)
        };
        let padding = if self.preferences.density == crate::runtime::settings::Density::Compact {
            7.
        } else {
            11.
        };
        div()
            .flex()
            .items_center()
            .gap_3()
            .border_b_1()
            .border_color(palette.border)
            .px_4()
            .py(px(padding))
            .bg(if active {
                palette.tint
            } else {
                palette.surface
            })
            .when(module.merged_into.is_empty(), |row| {
                row.child(
                    selection_box(checked, palette)
                        .id(("module-check", index))
                        .tab_index(0)
                        .focus(move |style| style.border_color(palette.ink))
                        .cursor_pointer()
                        .on_click(cx.listener(move |hub, _, _, cx| {
                            hub.copy_feedback = Default::default();
                            if !hub.checked_modules.remove(&index) {
                                hub.checked_modules.insert(index);
                            }
                            cx.notify();
                        })),
                )
            })
            .child(
                div()
                    .id(("module-row", index))
                    .tab_index(0)
                    .focus(move |style| style.text_color(palette.accent))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .min_w_0()
                    .flex_1()
                    .cursor_pointer()
                    .text_color(if active { palette.accent } else { palette.ink })
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .child(module.name.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(palette.muted)
                            .truncate()
                            .child(status),
                    )
                    .on_click(cx.listener(move |hub, _, _, cx| {
                        hub.inspect_module = Some(index);
                        cx.notify();
                    })),
            )
            .child(div().text_color(palette.muted).child("›"))
    }

    fn module_detail(
        &self,
        index: usize,
        module: &ModuleItem,
        show_links: bool,
        palette: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let version: Vec<_> = [&module.author, &module.date]
            .into_iter()
            .filter(|value| !value.is_empty())
            .map(|value| value.as_str())
            .collect();
        panel(palette)
            .p_5()
            .gap_3()
            .child(
                div().flex().items_center().child(
                    div()
                        .rounded_md()
                        .bg(palette.tint)
                        .px_2()
                        .py_1()
                        .text_xs()
                        .text_color(palette.accent)
                        .font_weight(FontWeight::MEDIUM)
                        .child(self.category_label(&module.category).to_owned()),
                ),
            )
            .child(
                div()
                    .text_size(px(20.))
                    .line_height(px(27.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(detail_title(&module.name, &module.date).to_owned()),
            )
            .when(!version.is_empty(), |node| {
                node.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .text_xs()
                        .text_color(palette.muted)
                        .children(version.into_iter().map(|item| div().child(item.to_owned()))),
                )
            })
            .when_else(
                module.merged_into.is_empty(),
                |node| {
                    node.when(show_links, |detail| {
                        detail.child(self.module_links(Some(index), palette, cx))
                    })
                },
                |node| {
                    node.child(div().text_sm().text_color(palette.accent).child(format!(
                        "{} {}",
                        self.tr(Text::MergedInto),
                        module.merged_into
                    )))
                },
            )
            .when(!module.desc.is_empty(), |node| {
                node.child(
                    div()
                        .border_t_1()
                        .border_color(palette.border)
                        .pt_4()
                        .text_sm()
                        .line_height(px(20.))
                        .text_color(palette.muted)
                        .child(module.desc.replace("\\n", "\n")),
                )
            })
    }

    pub(super) fn rules_page(
        &self,
        window: &Window,
        palette: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let page = div().flex().flex_col().gap_5().child(self.catalog_heading(
            self.local("Rule sets", "规则集", "ルールセット"),
            self.local(
                "Copy public rule set links or Surge RULE-SET entries.",
                "复制公开规则集链接或 Surge RULE-SET 条目。",
                "公開ルールセットのリンクや Surge RULE-SET をコピーできます。",
            ),
            window,
            palette,
        ));
        let page = page.child(
            panel(palette)
                .p_3()
                .gap_2()
                .child(heading(
                    self.local("FlClash / Mihomo Geo resources", "FlClash / Mihomo Geo 资源", "FlClash / Mihomo Geo リソース"),
                    self.local("Copy the matching download URL into each resource field; these are not proxy subscriptions.", "按资源名称复制对应下载地址，不是代理订阅。", "各リソース欄に対応するダウンロード URL をコピーします。プロキシ購読ではありません。"),
                    palette,
                ))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .children(GEO_RESOURCES.into_iter().enumerate().map(|(index, (label, url))| {
                            button(("geo-resource-copy", index), label, palette, false)
                                .on_click(cx.listener(move |hub, _, _, cx| hub.copy(url.to_owned(), cx)))
                        }))
                        .child(
                            button("geo-fragment-copy", self.local("Copy YAML fragment", "复制 YAML 片段", "YAML 断片をコピー"), palette, false)
                                .on_click(cx.listener(|hub, _, _, cx| hub.copy(GEO_FRAGMENT.to_owned(), cx))),
                        ),
                ),
        );
        let guide_url = self.local(
            "https://github.com/nowaytouse/script_hub/blob/master/docs/TEMPLATES.md#manual-routing",
            "https://github.com/nowaytouse/script_hub/blob/master/docs/TEMPLATES.zh-CN.md",
            "https://github.com/nowaytouse/script_hub/blob/master/docs/TEMPLATES.md#manual-routing",
        );
        let page = page.child(
            panel(palette).p_3().gap_2()
                .child(heading(
                    self.local("FlClash / FlClash RS · Manual Routing", "FlClash / FlClash RS · 手动路由", "FlClash / FlClash RS · 手動ルーティング"),
                    self.local(
                        "Import the URL as an extension script and bind it to a regular file profile. This is not a RULE-SET entry or a proxy subscription.",
                        "将 URL 导入为扩展脚本并绑定到普通文件配置。这不是 RULE-SET 条目或代理订阅。",
                        "URL を拡張スクリプトとして取り込み、通常のファイルプロファイルに紐付けます。RULE-SET やプロキシ購読ではありません。",
                    ),
                    palette,
                ))
                .child(div().flex().flex_wrap().gap_2()
                    .child(button("manual-routing-copy", self.local("Copy ManualRouting.js URL", "复制 ManualRouting.js URL", "ManualRouting.js の URL をコピー"), palette, false)
                        .on_click(cx.listener(|hub, _, _, cx| hub.copy(manual_routing_url(), cx))))
                    .child(button("manual-routing-guide", self.local("Setup guide", "配置教程", "設定ガイド"), palette, false)
                        .on_click(move |_, _, cx| cx.open_url(guide_url)))),
        );
        let query = self.rule_search.read(cx).value().trim().to_lowercase();
        let visible: Vec<_> = self
            .surge
            .rules
            .iter()
            .enumerate()
            .filter(|(_, rule)| {
                rule.name.to_lowercase().contains(&query)
                    || rule.category.to_lowercase().contains(&query)
            })
            .collect();
        let shown: Vec<_> = visible.iter().map(|(index, _)| *index).collect();
        let wide = window.viewport_size().width
            >= px(990. * f32::from(self.preferences.scale_percent) / 100.);
        let page = page
            .child(
                panel(palette)
                    .p_3()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .when_else(wide, |row| row.items_center(), |row| row.flex_col())
                            .child(
                                div()
                                    .min_w_0()
                                    .when(wide, |field| field.flex_1())
                                    .child(self.rule_search.clone()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(palette.muted)
                                            .child(self.tr(Text::RuleSetPolicy)),
                                    )
                                    .child(
                                        div()
                                            .min_w_0()
                                            .when_else(
                                                wide,
                                                |field| field.w(px(246.)),
                                                |field| field.flex_1(),
                                            )
                                            .child(self.rule_policy.clone()),
                                    ),
                            ),
                    )
                    .child(self.rule_sources.clone()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(div().text_sm().text_color(palette.muted).child(format!(
                        "{} {}",
                        self.tr(Text::Selected),
                        self.checked_rules.len()
                    )))
                    .child(
                        button(
                            "select-visible-rules",
                            self.tr(Text::SelectVisible),
                            palette,
                            false,
                        )
                        .on_click(cx.listener(move |hub, _, _, cx| {
                            hub.checked_rules.extend(shown.iter().copied());
                            cx.notify();
                        })),
                    )
                    .when(!self.checked_rules.is_empty(), |actions| {
                        actions
                            .child(
                                button(
                                    "clear-rule-selection",
                                    self.local("Clear selection", "清除选择", "選択を解除"),
                                    palette,
                                    false,
                                )
                                .on_click(cx.listener(
                                    |hub, _, _, cx| {
                                        hub.checked_rules.clear();
                                        cx.notify();
                                    },
                                )),
                            )
                            .children(
                                [true, false]
                                    .into_iter()
                                    .flat_map(|github| {
                                        [true, false].map(move |snippet| (github, snippet))
                                    })
                                    .enumerate()
                                    .map(|(index, (github, snippet))| {
                                        button(
                                            ("rule-copy", index),
                                            if snippet {
                                                if github {
                                                    "RULE-SET · GitHub"
                                                } else {
                                                    "RULE-SET · CDN"
                                                }
                                            } else if github {
                                                self.tr(Text::CopySelectedGithub)
                                            } else {
                                                self.tr(Text::CopySelectedCdn)
                                            },
                                            palette,
                                            false,
                                        )
                                        .on_click(
                                            cx.listener(move |hub, _, _, cx| {
                                                let rules = &hub.surge.rules;
                                                let result = if snippet {
                                                    selected_surge_rule_set_snippets(
                                                        rules,
                                                        &hub.checked_rules,
                                                        github,
                                                        hub.rule_policy.read(cx).value(),
                                                    )
                                                } else {
                                                    Some(selected_rule_urls(
                                                        rules,
                                                        &hub.checked_rules,
                                                        github,
                                                    ))
                                                };
                                                if let Some(value) = result {
                                                    hub.copy(value, cx);
                                                } else {
                                                    hub.message = Some(
                                                        hub.tr(Text::InvalidRuleSetPolicy).into(),
                                                    );
                                                    cx.notify();
                                                }
                                            }),
                                        )
                                    }),
                            )
                    }),
            );
        page.child(
            panel(palette)
                .when(visible.is_empty(), |node| {
                    node.child(div().p_5().text_color(palette.muted).child(self.local(
                        "No matching rule sets",
                        "找不到符合条件的规则集",
                        "一致するルールセットがありません",
                    )))
                })
                .children(visible.into_iter().map(|(index, rule)| {
                    let checked = self.checked_rules.contains(&index);
                    div()
                        .id(("rule-row", index))
                        .tab_index(0)
                        .focus(move |style| style.bg(palette.subtle).text_color(palette.accent))
                        .flex()
                        .items_center()
                        .gap_3()
                        .px_4()
                        .py_3()
                        .cursor_pointer()
                        .border_b_1()
                        .border_color(palette.border)
                        .bg(if checked {
                            palette.tint
                        } else {
                            palette.surface
                        })
                        .hover(move |style| style.bg(palette.subtle))
                        .child(selection_box(checked, palette))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .child(rule.name.clone()),
                        )
                        .child(
                            div()
                                .rounded_md()
                                .bg(palette.subtle)
                                .px_2()
                                .py_1()
                                .text_xs()
                                .text_color(palette.muted)
                                .child(rule.category.clone()),
                        )
                        .when_some(rule.count, |row, count| {
                            row.child(
                                div()
                                    .text_sm()
                                    .text_color(palette.muted)
                                    .child(count.to_string()),
                            )
                        })
                        .on_click(cx.listener(move |hub, _, _, cx| {
                            if !hub.checked_rules.remove(&index) {
                                hub.checked_rules.insert(index);
                            }
                            cx.notify();
                        }))
                })),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{GEO_FRAGMENT, GEO_RESOURCES, detail_title, manual_routing_url};

    #[test]
    fn manual_routing_button_uses_the_published_script_and_documented_url() {
        let url = manual_routing_url();
        assert_eq!(
            url,
            "https://raw.githubusercontent.com/nowaytouse/script_hub/master/rulesets/FlClash/ManualRouting.js"
        );
        for doc in [
            include_str!("../../../../docs/TEMPLATES.md"),
            include_str!("../../../../docs/TEMPLATES.zh-CN.md"),
        ] {
            assert!(doc.contains(&url));
        }
        assert!(!GEO_RESOURCES.iter().any(|(_, geo)| *geo == url));
    }

    #[test]
    fn geo_resource_buttons_match_public_profile_fragment() {
        let value: serde_json::Value = serde_saphyr::from_str(GEO_FRAGMENT).unwrap();
        for ((_, url), key) in GEO_RESOURCES.into_iter().zip(["mmdb", "asn", "geosite"]) {
            assert_eq!(value["geox-url"][key], url);
            assert!(url.starts_with("https://"));
        }
        assert_ne!(GEO_RESOURCES[0].1, GEO_RESOURCES[2].1);
    }

    #[test]
    fn only_omit_a_date_already_shown_in_the_inspector() {
        let name = "Example - [2026-12-11]";
        assert_eq!(detail_title(name, "2026-12-11 13:20:15"), "Example");
        for date in ["", "2026-12-12", "2026-12-11-note"] {
            assert_eq!(detail_title(name, date), name);
        }
        assert_eq!(detail_title("Example - [beta]", "beta"), "Example - [beta]");
    }
}
