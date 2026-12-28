//! Session-only controls for the private file export, never the library.
use super::*;
use crate::vault::template::surge_api::{self as api, Source as Layout};

enum Key {
    Off,
    Review,
    Failed,
    Generated(Zeroizing<String>),
    Custom(Entity<TextInput>, Entity<TextInput>),
}

pub(super) struct Editor {
    source: Layout,
    key: Key,
    tls: bool,
    copying: Option<(Instant, Zeroizing<String>)>,
}

impl Editor {
    pub(super) fn for_template(template: &Template, bundled: bool) -> Option<Self> {
        if template.client != Client::Surge {
            return None;
        }
        let source = api::inspect(&template.content);
        let key = match source {
            Layout::Clean if bundled => random_key(),
            Layout::Existing { .. } => Key::Review,
            Layout::Unsupported if api::contains_api(&template.content) => Key::Review,
            _ => Key::Off,
        };
        Some(Self {
            source,
            key,
            tls: match source {
                Layout::Existing { tls } => tls,
                _ => api::DEFAULT_TLS,
            },
            copying: None,
        })
    }

    pub(super) fn enabled(&self) -> bool {
        matches!(self.key, Key::Generated(_) | Key::Custom(..))
    }

    pub(super) fn password<'a>(&'a self, cx: &'a App) -> Result<Option<&'a str>, Text> {
        match &self.key {
            Key::Off => Ok(None),
            Key::Review => Err(Text::VaultApiReview),
            Key::Failed => Err(Text::VaultApiRandomError),
            Key::Generated(value) => Ok(Some(value)),
            Key::Custom(first, second) => {
                let key = first.read(cx).value();
                if !api::valid(key) {
                    return Err(Text::VaultApiFormat);
                }
                if key != second.read(cx).value() {
                    return Err(Text::VaultApiMismatch);
                }
                Ok(Some(key))
            }
        }
    }

    pub(super) fn for_file(
        &self,
        rendered: Zeroizing<String>,
        cx: &App,
    ) -> Result<Zeroizing<String>, Text> {
        let key = self.password(cx)?;
        if key.is_none() && !api::contains_api(&rendered) {
            return Ok(rendered);
        }
        if api::inspect(&rendered) != self.source {
            return Err(Text::VaultApiUnsupported);
        }
        api::render(&rendered, key, self.tls).map_err(|_| Text::VaultApiUnsupported)
    }

    pub(super) fn raw_hidden(&self) -> bool {
        matches!(self.source, Layout::Existing { .. })
            || (self.source == Layout::Unsupported && matches!(self.key, Key::Review))
    }
}

fn random_key() -> Key {
    api::generate().map_or(Key::Failed, Key::Generated)
}

impl Templates {
    fn set_api_key(&mut self, key: Key, cx: &mut Context<Self>) {
        let Some(editor) = self.api.as_mut() else {
            return;
        };
        editor.copying = None;
        editor.key = key;
        self.error = None;
        self.notice = None;
        self.reset_copy();
        cx.notify();
    }

    fn copy_api_key(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.api.as_mut() else {
            return;
        };
        let key = match editor.password(cx) {
            Ok(Some(key)) => Zeroizing::new(key.to_owned()),
            Ok(None) => return,
            Err(error) => return self.display_error(self.t(error), cx),
        };
        if editor
            .copying
            .take()
            .is_some_and(|(until, previous)| Instant::now() < until && previous == key)
        {
            self.write_copy("vault-api-copy", &key, cx);
        } else {
            editor.copying = Some((Instant::now() + Duration::from_secs(20), key));
            self.reset_copy();
            cx.notify();
        }
    }

    pub(super) fn api_controls(&self, editor: &Editor, p: Palette, cx: &Context<Self>) -> Div {
        let mut controls = card(p, self.t(Text::VaultApiTitle));
        if editor.source == Layout::Unsupported {
            return controls.child(detail(p, self.t(Text::VaultApiUnsupported)));
        }
        let status = match editor.key {
            Key::Off => Text::VaultApiOff,
            Key::Review => Text::VaultApiReview,
            Key::Failed => Text::VaultApiRandomError,
            Key::Generated(_) => Text::VaultApiRandom,
            Key::Custom(..) => Text::VaultApiFormat,
        };
        let active = matches!(editor.key, Key::Generated(_) | Key::Custom(..));
        controls = controls.child(detail(p, self.t(status))).child(
            actions()
                .child(
                    button(
                        "vault-api-generate",
                        self.t(Text::VaultApiGenerate),
                        p,
                        !active,
                    )
                    .on_click(cx.listener(|view, _, _, cx| view.set_api_key(random_key(), cx))),
                )
                .child(
                    button("vault-api-custom", self.t(Text::VaultApiCustom), p, false).on_click(
                        cx.listener(|view, _, window, cx| {
                            let first = cx.new(|cx| TextInput::new("", true, cx));
                            first.read(cx).focus_handle(cx).focus(window, cx);
                            let second = cx.new(|cx| TextInput::new("", true, cx));
                            view.set_api_key(Key::Custom(first, second), cx);
                        }),
                    ),
                )
                .when(!matches!(editor.key, Key::Off), |row| {
                    row.child(
                        button("vault-api-off", self.t(Text::VaultApiDisable), p, false)
                            .on_click(cx.listener(|view, _, _, cx| view.set_api_key(Key::Off, cx))),
                    )
                }),
        );
        if !active {
            return controls;
        }
        if let Key::Custom(first, second) = &editor.key {
            controls = controls
                .child(field(p, self.t(Text::VaultPassword), first))
                .child(field(p, self.t(Text::VaultConfirmPassword), second));
        }
        let confirm = editor
            .copying
            .as_ref()
            .is_some_and(|(until, _)| Instant::now() < *until);
        controls
            .child(detail(p, self.t(Text::VaultApiHelp)))
            .child(
                actions()
                    .child(action(
                        button(
                            "vault-api-tls",
                            toggle_label(editor.tls, self.t(Text::VaultApiTls)),
                            p,
                            false,
                        ),
                        editor.source != Layout::Existing { tls: true },
                        cx,
                        |view, _, cx| {
                            if let Some(editor) = &mut view.api {
                                editor.tls = !editor.tls;
                            }
                            cx.notify();
                        },
                    ))
                    .child(
                        self.copy_feedback
                            .button(
                                ("vault-api-copy", 0),
                                self.language,
                                self.t(if confirm {
                                    Text::VaultApiConfirmCopy
                                } else {
                                    Text::VaultApiCopy
                                }),
                                p,
                                confirm,
                            )
                            .on_click(cx.listener(|view, _, _, cx| view.copy_api_key(cx))),
                    ),
            )
            .when(confirm, |row| {
                row.child(detail(p, self.t(Text::VaultClipboardWarning)))
            })
    }
}
