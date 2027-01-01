use super::*;

type Input = Entity<TextInput>;
type Secret = Zeroizing<String>;
pub(super) struct Extra {
    pub name: Input,
    pub address: Input,
    pub secondary: bool,
}
pub(super) struct Form {
    pub urls: Vec<Input>,
    pub same: bool,
    pub extra: Vec<Extra>,
    pub removed: Option<(usize, Extra)>,
    pub removed_imports: Vec<usize>,
    pub password: Input,
    pub api: bool,
    pub tests: [Input; 6],
    pub hosts: Input,
    pub cert: Input,
    pub pass: Input,
    pub h2: Option<bool>,
    pub mt: bool,
    pub port: Input,
    pub secret: Input,
    pub ipv6: Option<bool>,
}
pub(super) struct Opened {
    #[cfg(target_os = "macos")]
    pub path: PathBuf,
    #[cfg(target_os = "macos")]
    pub replaced: Option<Secret>,
    pub source: Local,
    pub migrate: bool,
    pub previous: Form,
}

pub(super) fn input(
    hint: &'static str,
    value: &str,
    private: bool,
    cx: &mut Context<Delivery>,
) -> Input {
    let field = cx.new(|cx| {
        let mut field = TextInput::new(hint, private, cx);
        if !value.is_empty() {
            field.set_value(value, cx);
        }
        field
    });
    cx.subscribe(&field, |view, _, _: &Edited, cx| view.changed(cx))
        .detach();
    field
}

impl Form {
    pub(super) fn new(fields: Fields, source: Option<&Local>, cx: &mut Context<Delivery>) -> Self {
        let urls = if let Some(local) = source {
            local
                .urls
                .iter()
                .map(|s| input("https://…", s, true, cx))
                .collect()
        } else {
            (0..2).map(|_| input("https://…", "", true, cx)).collect()
        };
        let key = match source {
            Some(local) => local.key.clone(),
            None => surge_api::generate().ok(),
        };
        Self {
            urls,
            same: false,
            extra: Vec::new(),
            removed: None,
            removed_imports: Vec::new(),
            password: input("", key.as_deref().map_or("", String::as_str), true, cx),
            api: source.is_none() || key.is_some(),
            tests: std::array::from_fn(|i| input("https://…", &fields.tests[i], true, cx)),
            hosts: input("example.com, *.example.org", &fields.hosts, true, cx),
            cert: input("PKCS#12 · Base64", "", true, cx),
            pass: input("", "", true, cx),
            h2: fields.h2,
            mt: fields.mt,
            port: input("5753", &fields.port, false, cx),
            secret: input("", &fields.secret, true, cx),
            ipv6: fields.ipv6,
        }
    }

    fn settings(&self, cx: &App) -> Fields {
        let read = |field: &Input| field.read(cx).value().to_owned();
        Fields {
            tests: std::array::from_fn(|i| read(&self.tests[i])),
            hosts: read(&self.hosts),
            h2: self.h2,
            certificate: read(&self.cert),
            passphrase: read(&self.pass),
            mt: self.mt,
            port: read(&self.port),
            secret: read(&self.secret),
            ipv6: self.ipv6,
        }
    }

    pub(super) fn clear(&self, cx: &mut App) {
        for field in self
            .urls
            .iter()
            .chain(&self.tests)
            .chain([
                &self.password,
                &self.hosts,
                &self.cert,
                &self.pass,
                &self.secret,
                &self.port,
            ])
            .chain(
                self.extra
                    .iter()
                    .chain(self.removed.iter().map(|(_, e)| e))
                    .flat_map(|e| [&e.name, &e.address]),
            )
        {
            field.update(cx, TextInput::clear);
        }
    }
}

impl Delivery {
    pub(super) fn add(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = self.form.as_mut() else {
            return;
        };
        if f.urls.is_empty() || f.urls.len() + f.extra.len() >= vault::MAX_TEMPLATES {
            return;
        }
        let label = self.language;
        let name = (f.urls.len() + 1..)
            .map(|i| {
                format!(
                    "{} {i}",
                    super::super::localized(label, "Subscription", "订阅", "購読")
                )
            })
            .find(|s| {
                !f.extra.iter().any(|a| a.name.read(cx).value() == s)
                    && !self
                        .file
                        .as_ref()
                        .is_some_and(|o| o.source.names.iter().any(|n| n.as_str() == s))
            })
            .expect("finite list");
        let address = input("https://…", "", !self.visible_urls, cx);
        address.read(cx).focus_handle(cx).focus(w, cx);
        f.extra.push(Extra {
            name: input("", &name, false, cx),
            address,
            secondary: false,
        });
        f.removed = None;
        self.hide_details(cx);
        self.detail = None;
        self.changed(cx);
        self.notice = Notice::Added;
        self.scroll.scroll_to_bottom();
    }
    pub(super) fn remove(&mut self, i: usize, cx: &mut Context<Self>) {
        if let Some(f) = self.form.as_mut()
            && i < f.extra.len()
        {
            f.removed = Some((i, f.extra.remove(i)));
            self.changed(cx);
            self.notice = Notice::Removed;
        }
    }
    pub(super) fn remove_imported(&mut self, i: usize, cx: &mut Context<Self>) {
        if self.file.is_some()
            && let Some(f) = self.form.as_mut()
            && i < f.urls.len()
            && !f.removed_imports.contains(&i)
            && f.urls.len() > f.removed_imports.len() + 1
        {
            // Keep the confidential input entity in the draft for undo; it is
            // never bound into the output while marked removed.
            f.removed = None;
            f.removed_imports.push(i);
            self.changed(cx);
            self.notice = Notice::Removed;
        }
    }
    pub(super) fn undo_remove(&mut self, cx: &mut Context<Self>) {
        let Some(f) = self.form.as_mut() else {
            return;
        };
        if let Some((i, old)) = f.removed.take() {
            f.extra.insert(i, old);
        } else if f.removed_imports.pop().is_none() {
            return;
        }
        self.changed(cx);
        self.notice = Notice::UndoRemove;
    }
    pub(super) fn mt_key(&mut self, cx: &mut Context<Self>) {
        let Some(f) = self.form.as_ref() else {
            return;
        };
        if let Ok(mut key) = profile::mt_key() {
            f.secret.update(cx, |input, cx| {
                input.set_value(std::mem::take(&mut *key), cx)
            });
            self.changed(cx);
            self.notice = Notice::MtRotated;
        }
    }
    pub(super) fn toggle_mt(&mut self, cx: &mut Context<Self>) {
        if let Some(f) = self.form.as_mut() {
            f.mt = !f.mt;
            if f.mt && f.secret.read(cx).value().is_empty() {
                self.mt_key(cx);
            } else {
                self.changed(cx);
            }
            self.scroll.scroll_to_bottom();
        }
    }
    pub(super) fn key<'a>(&'a self, cx: &'a App) -> Option<&'a str> {
        let f = self.form.as_ref()?;
        (self.client == Client::Surge && f.api).then(|| f.password.read(cx).value())
    }

    pub(super) fn draft(&self, cx: &App) -> Result<delivery::Draft, Invalid> {
        let f = self.form.as_ref().ok_or(Invalid::Template)?;
        let public = self.current().ok_or(Invalid::Template)?;
        let key = self.key(cx);
        if key.is_some_and(|s| !surge_api::valid(s)) {
            return Err(Invalid::Password);
        }
        let clone = |t: &Template| Template {
            client: t.client,
            name: String::new(),
            content: t.content.clone(),
        };
        let (template, origin) = if let Some(opened) = &self.file {
            if self.client != Client::Surge {
                return Err(Invalid::Template);
            }
            if opened.migrate {
                profile::migrate(public, &opened.source)?
            } else {
                (clone(&opened.source.slots), delivery::Origin::Local)
            }
        } else {
            (clone(public), delivery::Origin::Template)
        };
        let mut urls = Vec::new();
        let mut additions = Vec::new();
        if matches!(self.client, Client::Surge | Client::FlClash) {
            for (i, entry) in f.urls.iter().enumerate() {
                let entity = if i == 1 && f.same { &f.urls[0] } else { entry };
                urls.push(Secret::new(entity.read(cx).value().to_owned()));
            }
            for item in &f.extra {
                additions.push(delivery::Group {
                    name: item.name.read(cx).value().to_owned(),
                    address: item.address.read(cx).value().to_owned(),
                    secondary: item.secondary,
                });
            }
        }
        Ok(delivery::Draft {
            template,
            urls,
            additions,
            removed_imports: f.removed_imports.clone(),
            origin,
            edits: (self.client == Client::Surge).then(|| f.settings(cx)),
            windows_dns: self.client == Client::FlClash && self.windows_dns,
            key_length: key.map(str::len),
        })
    }
}
