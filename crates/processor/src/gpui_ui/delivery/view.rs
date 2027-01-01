use super::*;
use crate::desktop::i18n::{
    Text::{self, *},
    text,
};

use crate::runtime::settings::Language;

const TEST_LABELS: [Text; 6] = [
    DeployConnectivity,
    DeployProxyTest,
    DeployDirectDownload,
    DeployProxyDownload,
    DeployDirectUpload,
    DeployProxyUpload,
];

fn row() -> Div {
    div().flex().items_center().flex_wrap().gap_2()
}
fn title(value: impl Into<gpui::SharedString>) -> Div {
    div()
        .text_base()
        .font_weight(FontWeight::SEMIBOLD)
        .child(value.into())
}
fn line(p: Palette, value: impl Into<gpui::SharedString>) -> Div {
    div()
        .text_sm()
        .line_height(px(20.))
        .text_color(p.muted)
        .child(value.into())
}
fn problem(p: Palette) -> gpui::Rgba {
    rgb(if p.dark { 0xffb4a4 } else { 0xa02b25 })
}

fn enabled(btn: Stateful<Div>, active: bool) -> Stateful<Div> {
    if active {
        btn
    } else {
        btn.cursor_default().tab_stop(false).opacity(0.48)
    }
}

impl Delivery {
    fn t(&self, key: Text) -> &'static str {
        text(self.language, key)
    }
    fn client_name(&self) -> &'static str {
        CLIENTS
            .iter()
            .find(|(client, _)| self.client == *client)
            .map_or("", |item| item.1)
    }

    fn update_label(&self) -> Option<&'static str> {
        self.update_message(self.status)
    }

    fn update_message(&self, status: Update) -> Option<&'static str> {
        Some(self.t(match status {
            Update::Idle => return None,
            Update::Checking => DeployFetching,
            Update::Current => DeployCurrent,
            Update::Applied => DeployApplied,
            Update::Error(e) => match e {
                Issue::Network => DeployOffline,
                Issue::Format => DeployFormat,
                Issue::Integrity => DeployIntegrity,
                Issue::Rollback => DeployRollback,
                Issue::Storage => DeployStorage,
                Issue::Busy => DeployBusy,
                Issue::Incompatible => DeployIncompatible,
            },
        }))
    }

    fn feedback(&self) -> Option<&'static str> {
        if self.saving {
            return Some(self.t(DeployWorking));
        }
        Some(self.t(match self.notice {
            Notice::Idle | Notice::Modified => return None,
            Notice::Copied => DeployCopied,
            Notice::CopyFailed => DeployFailed,
            Notice::Saved => DeploySaved,
            Notice::SaveFailed => DeploySaveError,
            Notice::Cancelled => DeployCancelled,
            Notice::Existing => DeployExisting,
            Notice::Unsafe => DeployUnsafe,
            Notice::Rotated => DeployRotated,
            Notice::KeyCopied => DeployKeyCopied,
            Notice::SecretCopied => DeploySecretCopied,
            Notice::MtRotated => DeployMtRotated,
            Notice::Loaded => DeployLoaded,
            Notice::OpenFailed => DeployPickFailed,
            Notice::InvalidFile => DeployBadFile,
            Notice::NotEditable => DeployManaged,
            Notice::Restored => DeployRestored,
            Notice::Added => DeployAdded,
            Notice::Removed if matches!(self.preview, Some(Err(_))) => return None,
            Notice::Removed => DeployRemoved,
            Notice::UndoRemove => DeployUndone,
            #[cfg(target_os = "macos")]
            Notice::Replaced => MacOnlyDeployReplaced,
            #[cfg(target_os = "macos")]
            Notice::Recovered => MacOnlyDeployRecovered,
            #[cfg(target_os = "macos")]
            Notice::Conflict => MacOnlyDeployConflict,
            #[cfg(target_os = "macos")]
            Notice::Review => MacOnlyDeployReview,
        }))
    }
    fn problem_label(&self, why: Invalid) -> String {
        let key = match why {
            Invalid::Password => VaultApiFormat,
            Invalid::Template => DeployInvalid,
            Invalid::Open => DeployPickFailed,
            Invalid::Managed => DeployManaged,
            Invalid::Migrate => DeployUnsupported,
            Invalid::RemoveReference => DeployRemoveReference,
            Invalid::RemoveExternal => DeployRemoveExternal,
            Invalid::RemoveLinked => DeployRemoveLinked,
            Invalid::RemoveFinal => DeployRemoveFinal,
            Invalid::RemoveMixed => DeployRemoveMixed,
            Invalid::Hosts => DeployBadHosts,
            Invalid::Certificate => DeployBadCert,
            Invalid::Mt => DeployBadMt,
            Invalid::Test(i) => {
                return format!("{} · {}", self.t(TEST_LABELS[i]), self.t(DeployBadTest));
            }
            Invalid::Name(i) => {
                return format!(
                    "{} {} · {}",
                    self.t(DeployName),
                    i + 1,
                    self.t(DeployBadName)
                );
            }
            Invalid::Missing(i) | Invalid::Address(i) => {
                let label = match i {
                    0 if self.file.is_none() => self.t(DeployPrimary).to_owned(),
                    1 if self.file.is_none() => self.t(DeploySecond).to_owned(),
                    _ => format!("{} {}", self.t(DeploySubscriptions), i + 1),
                };
                return if matches!(why, Invalid::Address(_)) {
                    format!("{label} · {}", self.t(DeployAddress))
                } else {
                    format!("{} {label}", self.t(DeployMissing))
                };
            }
        };
        self.t(key).to_owned()
    }

    fn summary(&self, cx: &App) -> String {
        let mut parts = vec![self.client_name().to_owned()];
        if self.notice == Notice::Modified {
            parts.push(self.t(DeployDirty).into());
        }
        match &self.preview {
            None => parts.push(self.t(DeployVerify).into()),
            Some(Err(why)) => parts.push(self.problem_label(*why)),
            Some(Ok(data)) => {
                let exact = self
                    .file
                    .as_ref()
                    .is_some_and(|o| !o.migrate && data.unchanged(&o.source, self.key(cx)));
                parts.push(
                    self.t(if exact { DeployUnchanged } else { DeployReady })
                        .into(),
                );
                if data.subscriptions > 0 {
                    parts.push(format!("{} {}", data.subscriptions, self.t(DeployTotal)));
                }
                if data.removal.groups > 0 {
                    parts.push(format!(
                        "{} {} · {} {} · {} {}",
                        data.removal.groups,
                        self.t(DeployRemovedGroups),
                        data.removal.updated_groups,
                        self.t(DeployUpdatedGroups),
                        data.removal.rules,
                        self.t(DeployRemovedRules)
                    ));
                }
                if self.client == Client::Surge
                    && !self.file.as_ref().is_some_and(|f| f.source.locked)
                {
                    let api = self.t(if self.key(cx).is_some() {
                        DeployOn
                    } else {
                        DeployOff
                    });
                    parts.push(format!("HTTP API {api}"));
                }
                parts.push(format!("{:.1} KB", data.bytes as f32 / 1024.));
            }
        }
        parts.join("  ·  ")
    }

    pub(in crate::gpui_ui) fn accessible_summary(&self, cx: &App) -> String {
        if self.release.is_none() {
            return format!(
                "{}\n{}",
                self.t(DeployGate),
                self.gate_message().unwrap_or_default()
            );
        }
        [
            Some(self.summary(cx)),
            self.feedback().map(str::to_owned),
            self.update_label().map(str::to_owned),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n")
    }

    fn gate_message(&self) -> Option<&'static str> {
        Some(self.t(match self.gate {
            Gate::Ready | Gate::Opening => return None,
            Gate::Expired => DeployExpired,
            Gate::Incorrect => DeployWrong,
            Gate::Damaged => DeployBroken,
        }))
    }

    fn entry(&self, p: Palette, cx: &Context<Self>) -> Div {
        let busy = self.gate == Gate::Opening
            || self.status == Update::Checking
            || self.code_status == Update::Checking;
        div().px_5().py_5().mx_auto().w_full().max_w(px(570.)).child(
            panel(p).p_6().gap_4()
                .child(div().text_xl().font_weight(FontWeight::SEMIBOLD).child(self.t(DeployOpen)))
                .child(line(p,self.t(DeployGate)))
                .when_some(self.candidate.as_ref(), |body, candidate| body.child(line(p, format!("{} v{} · {}", self.t(DeployFeed), candidate.manifest.revision, candidate.manifest.published))))
                .when_some(self.update_label().filter(|_| self.candidate.is_none() || self.status != Update::Current), |body, msg| body.child(line(p, msg)))
                .child(row()
                    .child(enabled(button("prefetch-public", self.t(DeployCheck),p,false), !busy).on_click(cx.listener(|this,_,_,cx|this.prefetch(cx))))
                    .when(self.candidate.is_some() || self.status == Update::Checking, |r| r.child(button("open-offline-public", self.t(DeployOfflineCopy),p,false).on_click(cx.listener(|this,_,_,cx|this.use_offline(cx))))))
                .child(row().child(enabled(button("public-local-code", self.t(DeployLocalCode),p,false), !busy).on_click(cx.listener(|this,_,_,cx|this.reveal_public_code(cx)))))
                .when_some(match self.code_status {
                    Update::Current => Some(self.t(DeployLocalCodeReady)),
                    Update::Checking => Some(self.t(DeployCodeFetching)),
                    Update::Error(_) => Some(self.t(DeployCodeUnavailable)),
                    _ => None,
                }, |body, msg| body.child(line(p,msg)))
                .when_some(self.code_manifest.as_ref(), |body, manifest| body.child(line(p,format!("CODE v{} · {}", manifest.revision, manifest.published))))
                .child(div().flex().flex_col().gap_2()
                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(self.t(DeployCode)))
                    .child(self.passphrase.clone().into_any_element())
                    .when_some(self.gate_message(),|body,msg|body.child(line(p,msg).text_color(problem(p)))))
                .child(row().justify_between().child(
                    button("public-guide",self.t(DeployGuide),p,false).on_click(cx.listener(|this,_,_,cx|{
                        let url=if this.language.resolved()==Language::ZhCn{
                            "https://github.com/nowaytouse/script_hub/blob/master/docs/TEMPLATES.zh-CN.md"
                        }else{"https://github.com/nowaytouse/script_hub/blob/master/docs/TEMPLATES.md"};
                        cx.open_url(url);
                    }))).child(enabled(button("open-public",self.t(if self.gate == Gate::Opening {DeployChecking}else{DeployEnter}),p,true),!busy)
                        .on_click(cx.listener(|view,_,_,cx|view.open(cx)))))
        )
    }

    fn selector(&self, release: &Release, p: Palette, cx: &Context<Self>) -> Div {
        let m = &release.manifest;
        let source = match &release.installed {
            Some(at) => format!("{} {at}", self.t(DeployUpdated)),
            None => format!("{} {}", self.t(DeployBuiltIn), m.published),
        };
        let checking = self.status == Update::Checking;
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                row()
                    .justify_between()
                    .child(line(
                        p,
                        format!("{} v{}  ·  {source}", self.t(DeployFeed), m.revision),
                    ))
                    .child(
                        row()
                            .child(
                                enabled(
                                    button(
                                        "check-templates",
                                        self.t(if checking {
                                            DeployFetching
                                        } else {
                                            DeployCheck
                                        }),
                                        p,
                                        false,
                                    ),
                                    !checking,
                                )
                                .on_click(cx.listener(|v, _, _, cx| v.refresh(cx))),
                            )
                            .child(
                                button("lock-public", self.t(DeployLock), p, false)
                                    .on_click(cx.listener(|v, _, _, cx| v.close(Gate::Ready, cx))),
                            ),
                    ),
            )
            .when_some(self.update_label().filter(|_| !checking), |d, msg| {
                d.child(
                    line(p, msg).text_color(if matches!(self.status, Update::Error(_)) {
                        problem(p)
                    } else {
                        p.accent
                    }),
                )
            })
            .when(self.file.is_none(), |d| {
                d.child(row().children(CLIENTS.into_iter().enumerate().map(
                    |(i, (client, name))| {
                        choice(("profile-client", i), name, p, self.client == client)
                            .flex_1()
                            .when(self.client == client, |b| b.border_color(p.accent))
                            .on_click(cx.listener(move |v, _, _, cx| v.select(client, cx)))
                    },
                )))
            })
    }

    fn bindings(&self, f: &Form, p: Palette, cx: &Context<Self>) -> Div {
        let field = |i: usize| {
            let invalid = matches!(&self.preview,Some(Err(Invalid::Address(j))) if i==*j);
            let label = if let Some(file) = &self.file {
                format!(
                    "{} {}  ·  {}",
                    self.t(DeploySubscriptions),
                    i + 1,
                    file.source.names[i].as_str()
                )
            } else {
                self.t(if i == 0 { DeployPrimary } else { DeploySecond })
                    .to_owned()
            };
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(180.))
                .gap_1()
                .child(
                    row()
                        .justify_between()
                        .child(
                            line(p, label)
                                .flex_1()
                                .truncate()
                                .when(invalid, |l| l.text_color(problem(p))),
                        )
                        .when(
                            self.file.is_some() && f.urls.len() > f.removed_imports.len() + 1,
                            |r| {
                                r.child(
                                    button(
                                        ("remove-imported-source", i),
                                        self.t(DeployRemove),
                                        p,
                                        false,
                                    )
                                    .on_click(
                                        cx.listener(move |v, _, _, cx| v.remove_imported(i, cx)),
                                    ),
                                )
                            },
                        ),
                )
                .child(f.urls[i].clone())
        };
        let can_add = !f.urls.is_empty() && f.urls.len() + f.extra.len() < vault::MAX_TEMPLATES;
        let existing = self.file.is_some();
        panel(p)
            .p_4()
            .gap_2()
            .child(
                row()
                    .justify_between()
                    .child(title(self.t(DeploySubscriptions)))
                    .child(
                        row()
                            .when(!existing && self.client == Client::Surge, |r| {
                                r.child(
                                    button("open-surge", self.t(DeployImport), p, false)
                                        .on_click(cx.listener(|v, _, w, cx| v.choose(w, cx))),
                                )
                            })
                            .child(
                                button(
                                    "reveal-urls",
                                    self.t(if self.visible_urls {
                                        DeployMask
                                    } else {
                                        DeployReveal
                                    }),
                                    p,
                                    false,
                                )
                                .on_click(cx.listener(|v, _, _, cx| v.toggle_urls(cx))),
                            )
                            .when(f.urls.len() == 2 && !existing, |r| {
                                r.child(
                                    choice(
                                        "one-source",
                                        format!(
                                            "{}  {}",
                                            if f.same { "✓" } else { "○" },
                                            self.t(DeploySame)
                                        ),
                                        p,
                                        f.same,
                                    )
                                    .on_click(cx.listener(
                                        |v, _, _, cx| {
                                            if let Some(form) = &mut v.form {
                                                form.same = !form.same;
                                                v.changed(cx);
                                            }
                                        },
                                    )),
                                )
                            }),
                    ),
            )
            .when(!existing && self.client == Client::Surge, |d| {
                d.child(line(p, self.t(DeployImportHint)))
            })
            .children(
                (0..f.urls.len())
                    .filter(|i| !f.removed_imports.contains(i))
                    .collect::<Vec<_>>()
                    .chunks(2)
                    .map(|pair| {
                        row()
                            .gap_4()
                            .child(field(pair[0]))
                            .when(!f.same && pair.len() == 2, |d| d.child(field(pair[1])))
                    })
                    .collect::<Vec<_>>(),
            )
            .when(!f.extra.is_empty(), |d| {
                d.child(line(p, self.t(DeployGroupHint)))
            })
            .children(f.extra.iter().enumerate().map(|(i, extra)| {
                let slot = delivery::added_slot(f.urls.len(), i);
                let index = slot + 1;
                let invalid = matches!(&self.preview, Some(Err(Invalid::Name(j))) if *j == slot);
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .border_t_1()
                    .border_color(p.border)
                    .pt_2()
                    .child(
                        row()
                            .child(
                                line(p, format!("{} {index}", self.t(DeployName)))
                                    .when(invalid, |l| l.text_color(problem(p))),
                            )
                            .child(div().flex_1().min_w(px(118.)).child(extra.name.clone()))
                            .when(f.urls.len() > 1, |r| {
                                r.children([false, true].map(|second| {
                                    let label = self.t(if second {
                                        DeployUseSecond
                                    } else {
                                        DeployUseFirst
                                    });
                                    choice(
                                        ("base-source", i * 2 + usize::from(second)),
                                        label,
                                        p,
                                        extra.secondary == second,
                                    )
                                    .on_click(cx.listener(
                                        move |view, _, _, cx| {
                                            if let Some(item) =
                                                view.form.as_mut().and_then(|v| v.extra.get_mut(i))
                                            {
                                                item.secondary = second;
                                                view.changed(cx);
                                            }
                                        },
                                    ))
                                }))
                            })
                            .child(
                                button(("remove-source", i), self.t(DeployRemove), p, false)
                                    .on_click(cx.listener(move |v, _, _, cx| v.remove(i, cx))),
                            ),
                    )
                    .child(extra.address.clone())
            }))
            .child(
                row()
                    .justify_between()
                    .when(can_add, |r| {
                        r.child(
                            button("add-source", self.t(DeployAdd), p, false)
                                .on_click(cx.listener(|v, _, w, cx| v.add(w, cx))),
                        )
                    })
                    .when(f.removed.is_some() || !f.removed_imports.is_empty(), |r| {
                        r.child(
                            button("undo-remove", self.t(DeployUndo), p, false)
                                .on_click(cx.listener(|v, _, _, cx| v.undo_remove(cx))),
                        )
                    }),
            )
    }

    fn file_options(&self, file: &Opened, p: Palette, cx: &Context<Self>) -> Div {
        let mut info = panel(p)
            .p_3()
            .gap_2()
            .child(
                row()
                    .justify_between()
                    .child(
                        row().children(
                            [(false, DeployKeep), (true, DeployMigrate)]
                                .into_iter()
                                .enumerate()
                                .map(|(i, (migrate, key))| {
                                    choice(
                                        ("surge-origin", i),
                                        self.t(key),
                                        p,
                                        file.migrate == migrate,
                                    )
                                    .when(file.migrate == migrate, |b| b.border_color(p.accent))
                                    .on_click(cx.listener(
                                        move |v, _, _, cx| {
                                            if let Some(file) = &mut v.file
                                                && file.migrate != migrate
                                            {
                                                file.migrate = migrate;
                                                v.changed(cx);
                                            }
                                        },
                                    ))
                                }),
                        ),
                    )
                    .child(
                        button("back-to-draft", self.t(DeployRestore), p, false)
                            .on_click(cx.listener(|v, _, _, cx| v.detach_file(cx))),
                    ),
            )
            .child(line(
                p,
                self.t(if file.migrate {
                    DeployScope
                } else {
                    DeployPreserve
                }),
            ));
        if !file.migrate && file.source.summary.controller {
            info = info.child(line(p, self.t(DeployKeptControl)).text_color(p.ink));
        }
        info
    }

    fn api(&self, f: &Form, p: Palette, cx: &Context<Self>) -> Div {
        if self
            .file
            .as_ref()
            .is_some_and(|opened| opened.source.locked)
        {
            return panel(p).p_4().child(line(p, self.t(DeployReadOnly)));
        }
        let key = f.password.read(cx).value();
        let valid = surge_api::valid(key);
        let short = valid && key.len() < 16;
        let toggle = div()
            .id("http-api-switch")
            .tab_index(0)
            .cursor_pointer()
            .flex()
            .gap_2()
            .items_center()
            .rounded_md()
            .border_1()
            .border_color(p.surface)
            .px_1()
            .min_h(px(32.))
            .focus(move |s| s.border_color(p.accent))
            .hover(move |s| s.bg(p.tint))
            .child(line(p, self.t(if f.api { DeployOn } else { DeployOff })).text_color(p.ink))
            .child(
                div()
                    .flex()
                    .items_center()
                    .w(px(42.))
                    .h(px(24.))
                    .p(px(3.))
                    .rounded_full()
                    .bg(if f.api { p.accent } else { p.muted })
                    .when(f.api, |d| d.justify_end())
                    .child(div().w(px(18.)).h(px(18.)).rounded_full().bg(p.surface)),
            )
            .on_click(cx.listener(|v, _, _, cx| {
                if let Some(f) = &mut v.form {
                    f.api = !f.api;
                    if f.api && f.password.read(cx).value().is_empty() {
                        v.rotate(cx);
                    } else {
                        v.conceal(cx);
                        v.changed(cx);
                    }
                }
            }));
        panel(p)
            .p_4()
            .gap_2()
            .child(
                row()
                    .justify_between()
                    .child(
                        row()
                            .gap_3()
                            .child(title("HTTP API"))
                            .when(f.api, |r| r.child(line(p, self.t(DeployOnlyLocal)))),
                    )
                    .child(toggle),
            )
            .when(f.api, |d| {
                d.child(
                    row()
                        .child(line(p, self.t(DeployPass)).text_color(p.ink))
                        .child(div().flex_1().min_w(px(116.)).child(f.password.clone()))
                        .child(
                            button(
                                "key-visibility",
                                self.t(if self.revealed {
                                    DeployHide
                                } else {
                                    DeployShow
                                }),
                                p,
                                false,
                            )
                            .on_click(cx.listener(|v, _, _, cx| v.toggle_mask(cx))),
                        )
                        .child(
                            button("new-key", self.t(DeployRegenerate), p, false)
                                .on_click(cx.listener(|v, _, _, cx| v.rotate(cx))),
                        )
                        .child(
                            enabled(button("key-copy", self.t(DeployCopyKey), p, false), valid)
                                .on_click(cx.listener(|v, _, _, cx| v.copy(true, cx))),
                        ),
                )
                .when(!valid || short, |d| {
                    d.child(
                        line(p, self.t(if short { DeployShort } else { VaultApiFormat }))
                            .text_color(if short { p.muted } else { problem(p) }),
                    )
                })
            })
    }

    fn details(&self, f: &Form, p: Palette, cx: &Context<Self>) -> Div {
        let count = self
            .preview
            .as_ref()
            .and_then(|v| v.as_ref().ok())
            .map_or_else(
                || {
                    f.tests
                        .iter()
                        .filter(|i| !i.read(cx).value().is_empty())
                        .count()
                },
                |d| d.details.tests,
            );
        let toggle = |v: bool| self.t(if v { DeployOn } else { DeployOff });
        let items = [
            (
                Detail::Tests,
                format!("{}  ·  {count}", self.t(DeployTests)),
            ),
            (Detail::Certificate, "MITM".to_owned()),
            (Detail::Telegram, format!("MTProto  ·  {}", toggle(f.mt))),
            (Detail::Check, self.t(DeployInspect).into()),
        ];
        let field = |key: Text, input: &Entity<TextInput>| {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(155.))
                .gap_1()
                .child(line(p, self.t(key)).text_color(p.ink))
                .child(input.clone())
        };
        let bar = row().children(items.into_iter().enumerate().map(|(i, (kind, label))| {
            let active = self.detail == Some(kind);
            choice(
                ("extra-options", i),
                format!("{} {label}", if active { "▾" } else { "▸" }),
                p,
                active,
            )
            .flex_1()
            .when(active, |d| d.border_color(p.accent))
            .on_click(cx.listener(move |v, _, _, cx| {
                v.hide_details(cx);
                v.detail = if active { None } else { Some(kind) };
                if !active {
                    v.scroll.scroll_to_bottom();
                }
                cx.notify();
            }))
        }));
        let mut box_ = div().flex().flex_col().gap_2().child(bar);
        match self.detail {
            None => {}
            Some(Detail::Tests) => {
                box_ = box_.child(
                    panel(p)
                        .p_4()
                        .gap_2()
                        .child(
                            row()
                                .justify_between()
                                .child(line(p, self.t(DeployTestHint)))
                                .child(
                                    button(
                                        "test-url-visibility",
                                        self.t(if self.visible_detail == Some(Detail::Tests) {
                                            DeployMask
                                        } else {
                                            DeployReveal
                                        }),
                                        p,
                                        false,
                                    )
                                    .on_click(cx.listener(
                                        |v, _, _, cx| v.reveal_detail(Some(Detail::Tests), cx),
                                    )),
                                ),
                        )
                        .children((0..6).step_by(2).map(|i| {
                            row()
                                .gap_4()
                                .child(field(TEST_LABELS[i], &f.tests[i]))
                                .child(field(TEST_LABELS[i + 1], &f.tests[i + 1]))
                        })),
                );
            }
            Some(Detail::Certificate) => {
                box_ = box_.child(
                    panel(p)
                        .p_4()
                        .gap_2()
                        .child(line(p, self.t(DeployHostHint)))
                        .child(
                            row()
                                .child(field(DeployHostname, &f.hosts))
                                .child(
                                    choice(
                                        "mitm-h2",
                                        format!("HTTP/2  {}", toggle(f.h2.unwrap_or(false))),
                                        p,
                                        f.h2 == Some(true),
                                    )
                                    .on_click(cx.listener(
                                        |v, _, _, cx| {
                                            if let Some(f) = &mut v.form {
                                                f.h2 = Some(!f.h2.unwrap_or(false));
                                                v.changed(cx);
                                            }
                                        },
                                    )),
                                )
                                .child(
                                    button(
                                        "host-visibility",
                                        self.t(
                                            if self.visible_detail == Some(Detail::Certificate) {
                                                DeployHide
                                            } else {
                                                DeployShow
                                            },
                                        ),
                                        p,
                                        false,
                                    )
                                    .on_click(cx.listener(
                                        |v, _, _, cx| {
                                            v.reveal_detail(Some(Detail::Certificate), cx)
                                        },
                                    )),
                                ),
                        )
                        .when(
                            self.file
                                .as_ref()
                                .is_some_and(|o| o.source.summary.certificate),
                            |d| d.child(line(p, self.t(DeployKeepCert))),
                        )
                        .child(
                            row()
                                .gap_4()
                                .child(field(DeployCert, &f.cert))
                                .child(field(DeployCertPassword, &f.pass)),
                        )
                        .child(line(p, self.t(DeployCertNote))),
                );
            }
            Some(Detail::Telegram) => {
                box_ = box_.child(
                    panel(p)
                        .p_4()
                        .gap_2()
                        .child(
                            row()
                                .justify_between()
                                .child(line(p, self.t(DeployMtHint)))
                                .child(
                                    choice(
                                        "mt-switch",
                                        format!("MTProto  {}", toggle(f.mt)),
                                        p,
                                        f.mt,
                                    )
                                    .on_click(cx.listener(|v, _, _, cx| v.toggle_mt(cx))),
                                ),
                        )
                        .when(f.mt, |d| {
                            d.child(
                                row()
                                    .items_end()
                                    .child(
                                        div()
                                            .w(px(78.))
                                            .flex()
                                            .flex_col()
                                            .gap_1()
                                            .child(line(p, self.t(DeployPort)))
                                            .child(f.port.clone()),
                                    )
                                    .child(field(DeploySecret, &f.secret))
                                    .child(
                                        enabled(
                                            button("mt-copy", self.t(DeployCopySecret), p, false),
                                            profile::valid_secret(f.secret.read(cx).value()),
                                        )
                                        .on_click(cx.listener(|v, _, _, cx| v.copy_mt(cx))),
                                    )
                                    .child(
                                        button("mt-refresh", self.t(DeployRegenerate), p, false)
                                            .on_click(cx.listener(|v, _, _, cx| v.mt_key(cx))),
                                    )
                                    .child(
                                        choice(
                                            "mt-v6",
                                            format!("IPv6  {}", toggle(f.ipv6.unwrap_or(false))),
                                            p,
                                            f.ipv6 == Some(true),
                                        )
                                        .on_click(
                                            cx.listener(|v, _, _, cx| {
                                                if let Some(f) = &mut v.form {
                                                    f.ipv6 = Some(!f.ipv6.unwrap_or(false));
                                                    v.changed(cx);
                                                }
                                            }),
                                        ),
                                    ),
                            )
                        }),
                );
            }
            Some(Detail::Check) => {
                let mut panel = panel(p).p_4().gap_2();
                if let Some(Ok(data)) = &self.preview {
                    let s = data.details;
                    panel = panel.child(line(p, self.t(DeployVerified)));
                    let api = if self.file.as_ref().is_some_and(|v| v.source.locked) {
                        self.t(DeployReadOnly)
                    } else if !f.api {
                        self.t(DeployOff)
                    } else if let Some(file) = &self.file {
                        self.t(
                            if self.key(cx) == file.source.key.as_deref().map(String::as_str) {
                                DeployOriginalKey
                            } else {
                                DeployDifferentKey
                            },
                        )
                    } else {
                        self.t(DeployOnlyLocal)
                    };
                    let ca = if !f.cert.read(cx).value().is_empty() {
                        DeployNewCert
                    } else if s.certificate {
                        DeployOriginalCert
                    } else if s.mitm {
                        DeployNoCert
                    } else {
                        DeployOff
                    };
                    for (label, value) in [
                        (
                            self.t(DeploySubscriptions),
                            format!(
                                "{} {}  ·  {} {}",
                                data.subscriptions,
                                self.t(DeployTotal),
                                s.tests,
                                self.t(DeployTests)
                            ),
                        ),
                        ("HTTP API", api.to_string()),
                        (
                            "MITM",
                            format!(
                                "{}  ·  {} {}",
                                self.t(ca),
                                f.hosts
                                    .read(cx)
                                    .value()
                                    .split(',')
                                    .filter(|x| !x.trim().is_empty())
                                    .count(),
                                self.t(DeployHostCount)
                            ),
                        ),
                        ("MTProto", toggle(s.mt).to_owned()),
                    ] {
                        panel = panel.child(
                            row()
                                .child(
                                    line(p, label)
                                        .w(px(118.))
                                        .text_color(p.ink)
                                        .font_weight(FontWeight::MEDIUM),
                                )
                                .child(line(p, value).flex_1().min_w(px(146.))),
                        );
                    }
                    if s.includes > 0 {
                        panel = panel.child(line(
                            p,
                            format!("{} {}", s.includes, self.t(DeployExternal)),
                        ));
                    }
                } else {
                    panel = panel.child(line(p, self.summary(cx)));
                }
                box_ = box_.child(panel);
            }
        }
        box_
    }

    #[cfg(target_os = "macos")]
    fn replacement(&self, p: Palette, cx: &Context<Self>) -> Div {
        let Some(file) = &self.file else {
            return div();
        };
        let undo = file.replaced.is_some();
        if self.confirm {
            let name = file
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            return row()
                .w_full()
                .min_w_0()
                .child(
                    line(
                        p,
                        format!(
                            "{}  ·  {}",
                            name,
                            self.t(if undo {
                                MacOnlyDeployUndoWarning
                            } else if file.migrate {
                                MacOnlyDeployUpdateWarning
                            } else {
                                MacOnlyDeployWarning
                            })
                        ),
                    )
                    .flex_1()
                    .min_w(px(185.))
                    .text_color(p.ink),
                )
                .child(
                    button("cancel-replace", self.t(MacOnlyDeployCancel), p, false).on_click(
                        cx.listener(|v, _, _, cx| {
                            v.confirm = false;
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    button(
                        "perform-replace",
                        self.t(if undo {
                            MacOnlyDeployConfirmRestore
                        } else {
                            MacOnlyDeployConfirm
                        }),
                        p,
                        true,
                    )
                    .on_click(cx.listener(|v, _, _, cx| {
                        if v.confirm {
                            v.replace(cx);
                        }
                    })),
                );
        }
        let possible = self.preview.as_ref().is_some_and(|r| {
            r.as_ref()
                .is_ok_and(|d| !d.unchanged(&file.source, self.key(cx)))
        });
        row().when((undo || possible) && self.status != Update::Checking, |r| {
            r.child(
                button(
                    "ask-replace",
                    self.t(if undo {
                        MacOnlyDeployUndoReplace
                    } else {
                        MacOnlyDeployReplace
                    }),
                    p,
                    false,
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    if !v.confirm {
                        v.replace(cx);
                    }
                })),
            )
        })
    }

    fn footer(&self, p: Palette, cx: &Context<Self>) -> Div {
        let ready = matches!(self.preview, Some(Ok(_))) && !self.saving;
        let bad = matches!(self.preview,Some(Err(e)) if !matches!(e,Invalid::Missing(_)));
        let issue = matches!(
            self.notice,
            Notice::Existing
                | Notice::Unsafe
                | Notice::CopyFailed
                | Notice::SaveFailed
                | Notice::InvalidFile
                | Notice::OpenFailed
                | Notice::NotEditable
        );
        #[cfg(target_os = "macos")]
        let issue = issue || matches!(self.notice, Notice::Review | Notice::Conflict);
        let private = matches!(self.client, Client::Surge | Client::FlClash);
        let primary = button("copy-full-profile", self.t(DeployCopy), p, true)
            .min_h(px(42.))
            .px_5()
            .font_weight(FontWeight::SEMIBOLD);
        let secondary = button("save-local-copy", self.t(DeploySave), p, false);
        let actions = row().justify_between().when(!self.confirm, |r| {
            r.child(
                line(
                    p,
                    self.t(if private {
                        DeploySensitive
                    } else {
                        DeployLocal
                    }),
                )
                .flex_1()
                .min_w(px(115.)),
            )
        });
        #[cfg(target_os = "macos")]
        let actions = actions.when(self.file.is_some() && !self.saving, |r| {
            r.child(self.replacement(p, cx))
        });
        let actions = actions.when(!self.confirm, |r| {
            r.child(enabled(secondary, ready).on_click(cx.listener(|v, _, w, cx| v.save(w, cx))))
                .child(enabled(primary, ready).on_click(cx.listener(|v, _, _, cx| {
                    if matches!(v.preview, Some(Ok(_))) && !v.saving {
                        v.copy(false, cx);
                    }
                })))
        });
        div()
            .flex_none()
            .bg(p.surface)
            .border_t_1()
            .border_color(p.border)
            .child(
                div()
                    .w_full()
                    .mx_auto()
                    .max_w(px(1000.))
                    .px_5()
                    .py_3()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        row()
                            .justify_between()
                            .child(
                                line(p, self.summary(cx))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if bad { problem(p) } else { p.ink }),
                            )
                            .when_some(self.feedback(), |d, message| {
                                d.child(
                                    line(p, message)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(if issue { problem(p) } else { p.accent }),
                                )
                            }),
                    )
                    .child(actions),
            )
    }
}

impl Render for Delivery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.activation.is_none() {
            self.activation = Some(cx.observe_window_activation(window, |view, w, cx| {
                view.expire(cx);
                if w.is_window_active() {
                    view.inactive = None;
                } else {
                    view.inactive.get_or_insert_with(Instant::now);
                    view.conceal(cx);
                }
            }));
        }
        let p = Palette::for_window(window, cx);
        let body = if self.saving {
            div().p_5().child(line(p, self.t(DeployWorking)))
        } else if let (Some(release), Some(f)) = (&self.release, &self.form) {
            div()
                .flex()
                .flex_col()
                .gap_3()
                .w_full()
                .max_w(px(1000.))
                .mx_auto()
                .p_5()
                .child(self.selector(release, p, cx))
                .when_some(self.file.as_ref(), |d, file| {
                    d.child(self.file_options(file, p, cx))
                })
                .when(
                    matches!(self.client, Client::Surge | Client::FlClash),
                    |d| d.child(self.bindings(f, p, cx)),
                )
                .when(self.client == Client::Surge, |d| {
                    d.child(self.api(f, p, cx)).child(self.details(f, p, cx))
                })
                .when(self.client == Client::FlClash, |d| {
                    d.child(
                        panel(p)
                            .p_4()
                            .gap_2()
                            .child(
                                row().child(
                                    choice(
                                        "strict-dns",
                                        format!(
                                            "{}  {}",
                                            if self.windows_dns { "✓" } else { "○" },
                                            self.t(VaultWindowsStrictDns)
                                        ),
                                        p,
                                        self.windows_dns,
                                    )
                                    .on_click(cx.listener(
                                        |v, _, _, cx| {
                                            v.windows_dns = !v.windows_dns;
                                            v.changed(cx);
                                        },
                                    )),
                                ),
                            )
                            .child(line(p, self.t(VaultWindowsStrictDnsHelp))),
                    )
                })
                .when(
                    matches!(self.client, Client::Shadowrocket | Client::SingBox),
                    |d| {
                        d.child(
                            panel(p)
                                .p_4()
                                .gap_2()
                                .child(title(self.client_name()))
                                .child(line(p, self.t(DeploySnapshot)))
                                .child(line(
                                    p,
                                    self.t(if self.client == Client::Shadowrocket {
                                        VaultShadowrocketHelp
                                    } else {
                                        VaultSingBoxHelp
                                    }),
                                )),
                        )
                    },
                )
        } else {
            self.entry(p, cx)
        };
        div()
            .id("public-profiles")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .capture_any_mouse_down(cx.listener(|view, _, _, cx| {
                view.expire(cx);
                view.last = Instant::now();
            }))
            .on_scroll(cx.listener(|view, _, _, cx| {
                view.expire(cx);
                view.last = Instant::now();
            }))
            .capture_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, window, cx| {
                view.expire(cx);
                view.last = Instant::now();
                if view.release.is_none()
                    && event.keystroke.key == "enter"
                    && !event.is_held
                    && view.passphrase.read(cx).focus_handle(cx).is_focused(window)
                {
                    view.open(cx);
                    cx.stop_propagation();
                }
            }))
            .on_drop(cx.listener(|v, paths: &gpui::ExternalPaths, _, cx| v.load(paths.paths(), cx)))
            .child(
                div()
                    .id("profile-form")
                    .track_scroll(&self.scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(body),
            )
            .when(self.release.is_some(), |d| d.child(self.footer(p, cx)))
    }
}
