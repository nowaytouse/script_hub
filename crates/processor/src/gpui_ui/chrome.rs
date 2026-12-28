use super::{Hub, Page, Palette, Text, text};
use gpui::{
    Context, Div, ElementId, FontWeight, IntoElement, PathBuilder, Rgba, SharedString, Stateful,
    Window, canvas, div, img, point, prelude::*, px,
};

#[derive(Clone, Copy)]
enum Icon {
    Modules,
    Rules,
    Template,
    Relay,
    Settings,
    Book,
    Search,
}

impl Icon {
    fn element(self, ink: Rgba, size: f32) -> impl IntoElement {
        let lines: &[&[(u8, u8)]] = match self {
            Self::Modules => &[
                &[(3, 8), (12, 3), (21, 8), (12, 13), (3, 8)],
                &[(3, 12), (12, 17), (21, 12)],
                &[(3, 16), (12, 21), (21, 16)],
            ],
            Self::Rules => &[
                &[(3, 5), (5, 5)],
                &[(9, 5), (21, 5)],
                &[(3, 12), (5, 12)],
                &[(9, 12), (21, 12)],
                &[(3, 19), (5, 19)],
                &[(9, 19), (21, 19)],
            ],
            Self::Template => &[
                &[(5, 3), (14, 3), (19, 8), (19, 21), (5, 21), (5, 3)],
                &[(14, 3), (14, 8), (19, 8)],
                &[(8, 12), (16, 12)],
                &[(8, 16), (14, 16)],
            ],
            Self::Relay => &[&[(3, 7), (20, 7), (16, 3)], &[(21, 17), (4, 17), (8, 21)]],
            Self::Settings => &[
                &[(3, 7), (8, 7)],
                &[(8, 5), (12, 5), (12, 9), (8, 9), (8, 5)],
                &[(12, 7), (21, 7)],
                &[(3, 17), (13, 17)],
                &[(13, 15), (17, 15), (17, 19), (13, 19), (13, 15)],
                &[(17, 17), (21, 17)],
            ],
            Self::Book => &[&[
                (12, 6),
                (9, 4),
                (3, 4),
                (3, 18),
                (9, 18),
                (12, 20),
                (15, 18),
                (21, 18),
                (21, 4),
                (15, 4),
                (12, 6),
                (12, 20),
            ]],
            Self::Search => &[
                &[
                    (10, 3),
                    (14, 4),
                    (17, 7),
                    (17, 12),
                    (15, 15),
                    (12, 17),
                    (7, 17),
                    (4, 14),
                    (3, 10),
                    (4, 7),
                    (7, 4),
                    (10, 3),
                ],
                &[(15, 15), (21, 21)],
            ],
        };
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let at = |&(x, y): &(u8, u8)| {
                    point(
                        bounds.origin.x + bounds.size.width * (x as f32 / 24.),
                        bounds.origin.y + bounds.size.height * (y as f32 / 24.),
                    )
                };
                let mut path = PathBuilder::stroke(px(size / 12.0));
                for line in lines {
                    if let Some((first, rest)) = line.split_first() {
                        path.move_to(at(first));
                        for p in rest {
                            path.line_to(at(p));
                        }
                    }
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, ink);
                }
            },
        )
        .size(px(size))
        .flex_shrink_0()
    }
}

impl Hub {
    fn nav_link(
        &self,
        page: Page,
        icon: Icon,
        title: &'static str,
        active: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let bg = if active { p.rail_selected } else { p.rail };
        let ink = if active { p.rail_ink } else { p.rail_muted };
        div()
            .id(("nav-page", page as usize))
            .tab_index(0)
            .flex()
            .items_center()
            .gap(px(9.))
            .px(px(9.))
            .min_h(px(40.))
            .py(px(6.))
            .rounded_md()
            .border_1()
            .border_color(bg)
            .bg(bg)
            .cursor_pointer()
            .text_color(ink)
            .text_sm()
            .hover(move |s| s.bg(p.rail_selected).text_color(p.rail_ink))
            .focus(move |s| s.border_color(p.rail_marker).text_color(p.rail_ink))
            .child(icon.element(if active { p.rail_marker } else { ink }, 18.0))
            .child(
                div()
                    .min_w_0()
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .child(title),
            )
            .on_click(cx.listener(move |hub, _, _, cx| {
                if hub.page != page {
                    hub.navigate(page, cx);
                }
            }))
    }

    pub(super) fn sidebar(&self, window: &Window, p: Palette, cx: &mut Context<Self>) -> Div {
        let compact = window.viewport_size().width < px(940.);
        let scale = f32::from(self.preferences.scale_percent) / 100.;
        let rail_width = (if compact { 174.0_f32 } else { 194.0_f32 }).max(70. + 106. * scale);
        let language = self.preferences.language;
        let group_title = |label: &'static str| {
            div()
                .px(px(9.))
                .pb_1()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.rail_muted)
                .child(label)
        };
        let library = [
            (Page::Modules, Icon::Modules),
            (Page::Rules, Icon::Rules),
            (Page::Templates, Icon::Template),
        ];
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .w(px(rail_width))
            .h_full()
            .bg(p.rail)
            .px(px(11.))
            .py_4()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(6.))
                    .h(px(50.))
                    .child(img(self.logo.clone()).size(px(36.)).flex_shrink_0())
                    .child(
                        div()
                            .text_color(p.rail_ink)
                            .text_size(px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Script Hub"),
                    ),
            )
            .child(
                div()
                    .id("sidebar-navigation")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .mt_5()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(group_title(text(language, Text::ResourceLibrary)))
                            .children(library.map(|(page, icon)| {
                                self.nav_link(
                                    page,
                                    icon,
                                    page.label(language),
                                    self.page == page,
                                    p,
                                    cx,
                                )
                            }))
                            .child(div().mx_3().my_3().h(px(1.)).bg(p.rail_line))
                            .child(self.nav_link(
                                Page::Relay,
                                Icon::Relay,
                                "Rust Sub-Store",
                                self.page.section() == Page::Relay,
                                p,
                                cx,
                            )),
                    ),
            )
            .child(div().mx_3().mb_2().h(px(1.)).bg(p.rail_line))
            .child(self.nav_link(
                Page::Settings,
                Icon::Settings,
                Page::Settings.label(language),
                self.page == Page::Settings,
                p,
                cx,
            ))
            .child(self.nav_link(
                Page::About,
                Icon::Book,
                Page::About.label(language),
                self.page == Page::About,
                p,
                cx,
            ))
    }

    pub(super) fn header(&self, window: &Window, p: Palette, cx: &mut Context<Self>) -> Div {
        let language = self.preferences.language;
        let section = self.page.section_label(language);
        let page = self.page.label(language);
        let compact = window.viewport_size().width
            < px(960. * f32::from(self.preferences.scale_percent) / 100.);
        let tools = div()
            .flex()
            .items_center()
            .gap_2()
            .flex_shrink_0()
            .child(
                div()
                    .id("read-current-view")
                    .tab_index(0)
                    .cursor_pointer()
                    .rounded_md()
                    .px_2()
                    .py_1()
                    .border_1()
                    .border_color(p.surface)
                    .text_sm()
                    .text_color(p.muted)
                    .hover(move |s| s.text_color(p.accent))
                    .focus(move |s| s.border_color(p.accent))
                    .child(self.local("Read view", "读取视图", "画面を読む"))
                    .on_click(cx.listener(|hub, _, win, cx| hub.read_current_view(win, cx))),
            )
            .child(
                div()
                    .id("search-pages")
                    .tab_index(0)
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .min_h(px(32.))
                    .rounded_md()
                    .bg(p.canvas)
                    .border_1()
                    .border_color(if self.page_search_open {
                        p.accent
                    } else {
                        p.border
                    })
                    .text_sm()
                    .text_color(p.ink)
                    .hover(move |s| s.border_color(p.accent))
                    .focus(move |s| s.border_color(p.accent))
                    .child(Icon::Search.element(p.muted, 14.))
                    .child(self.tr(Text::PageSearchMenu))
                    .when(!compact, |n| {
                        n.child(
                            div()
                                .rounded_sm()
                                .bg(p.surface)
                                .px_1()
                                .text_xs()
                                .text_color(p.muted)
                                .child(if cfg!(target_os = "macos") {
                                    "⌘ K"
                                } else {
                                    "Ctrl K"
                                }),
                        )
                    })
                    .on_click(cx.listener(|hub, _, win, cx| hub.toggle_page_search(win, cx))),
            );
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .px_4()
            .py_2()
            .flex_shrink_0()
            .bg(p.surface)
            .border_b_1()
            .border_color(p.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .min_w_0()
                    .gap_2()
                    .text_sm()
                    .when(!compact && section != page, |n| {
                        n.child(div().text_color(p.muted).child(section))
                            .child(div().text_color(p.muted).child("/"))
                    })
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(page),
                    ),
            )
            .child(tools)
    }
}

pub(super) fn choice(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    p: Palette,
    selected: bool,
) -> Stateful<Div> {
    let fill = if selected { p.tint } else { p.surface };
    div()
        .id(id)
        .tab_index(0)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .min_h(px(32.))
        .px_3()
        .rounded_md()
        .border_1()
        .bg(fill)
        .border_color(if selected { p.tint } else { p.border })
        .text_sm()
        .text_color(if selected { p.accent } else { p.ink })
        .font_weight(if selected {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::NORMAL
        })
        .hover(move |s| s.bg(p.tint).border_color(p.accent))
        .focus(move |s| s.border_color(p.ink))
        .child(label.into())
}
