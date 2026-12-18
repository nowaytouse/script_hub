//! Local task history, backed by the same store as the maintenance worker.

use super::{Palette, button, heading, input::TextInput, panel};
use crate::desktop::i18n::{Text, text};
use crate::runtime::history::{
    HistoryRecord, HistoryStore, record_relay_completion, redact_log_line,
};
use crate::runtime::job::JobOutcome;
use crate::runtime::settings::{Language, LogLevel, Preferences};
use gpui::{
    AppContext as _, ClipboardItem, Context, Entity, FontWeight, Window, div, prelude::*, px,
};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    time::Instant,
};

#[derive(Clone, Copy)]
pub(super) enum RelayTask {
    Preview,
    Export,
}

impl RelayTask {
    fn kind(self) -> &'static str {
        match self {
            Self::Preview => "relay_preview",
            Self::Export => "relay_export",
        }
    }
}

pub(super) struct RelayRun {
    task: RelayTask,
    started: Instant,
    recording: Option<LogLevel>,
}

fn relay_line(outcome: JobOutcome) -> &'static str {
    match outcome {
        JobOutcome::Success => "[INFO] Operation completed.",
        JobOutcome::Warnings => "[WARN] Operation did not complete; review the source again.",
        JobOutcome::Failed => "[ERROR] Operation failed.",
    }
}

fn visible_logs(logs: &[String], level: LogLevel) -> Vec<String> {
    logs.iter()
        .filter(|line| level.includes(line))
        .map(|line| redact_log_line(line))
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Read,
    RemoveFinished,
    RemoveUnfinished,
}

impl Action {
    fn label(self) -> Text {
        match self {
            Self::Read => Text::RefreshStatus,
            Self::RemoveFinished => Text::ClearHistory,
            Self::RemoveUnfinished => Text::RemoveUnfinishedHistory,
        }
    }

    fn notice(self) -> Option<Text> {
        match self {
            Self::Read => None,
            Self::RemoveFinished => Some(Text::HistoryCleared),
            Self::RemoveUnfinished => Some(Text::UnfinishedHistoryRemoved),
        }
    }
}

fn read_or_change(path: &Path, action: Action) -> Result<Vec<HistoryRecord>, String> {
    match path.symlink_metadata() {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.to_string()),
        Ok(_) => {}
    }
    let store = HistoryStore::open(path)?;
    match action {
        Action::Read => store.recent(100),
        Action::RemoveFinished => store.clear(),
        Action::RemoveUnfinished => store.clear_unfinished(),
    }
}

pub(super) struct TaskHistory {
    path: Option<PathBuf>,
    language: Language,
    search: Entity<TextInput>,
    records: Vec<HistoryRecord>,
    selected: Option<i64>,
    busy: Option<Action>,
    pending: Option<Action>,
    refresh_pending: bool,
    log_level: LogLevel,
    recording: Option<LogLevel>,
    session: VecDeque<(RelayTask, JobOutcome)>,
    relay_writes: usize,
    notice: Option<Text>,
    error: Option<String>,
}

impl TaskHistory {
    pub(super) fn new(path: Option<PathBuf>, language: Language, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| TextInput::new(text(language, Text::HistorySearch), false, cx));
        cx.observe(&search, |_, _, cx| cx.notify()).detach();
        Self {
            path,
            language,
            search,
            records: Vec::new(),
            selected: None,
            busy: None,
            pending: None,
            refresh_pending: false,
            log_level: LogLevel::All,
            recording: None,
            session: VecDeque::new(),
            relay_writes: 0,
            notice: None,
            error: None,
        }
    }

    pub(super) fn set_language(&mut self, language: Language, cx: &mut Context<Self>) {
        self.language = language;
        self.search.update(cx, |input, cx| {
            input.set_placeholder(text(language, Text::HistorySearch), cx);
        });
        cx.notify();
    }

    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            self.refresh_pending = true;
        } else {
            self.start(Action::Read, cx);
        }
    }

    pub(super) fn set_log_level(&mut self, level: LogLevel, cx: &mut Context<Self>) {
        self.log_level = level;
        cx.notify();
    }

    pub(super) fn set_recording(&mut self, saved: Option<&Preferences>) {
        self.recording = saved
            .filter(|preferences| preferences.record_history)
            .map(Preferences::effective_file_log_level);
    }

    pub(super) fn begin_relay(&self, task: RelayTask) -> RelayRun {
        RelayRun {
            task,
            started: Instant::now(),
            recording: self.recording,
        }
    }

    pub(super) fn has_records(&self) -> bool {
        !self.records.is_empty()
    }

    pub(super) fn record_demo(
        &mut self,
        kind: &str,
        start: Instant,
        ok: bool,
        cx: &mut Context<Self>,
    ) {
        debug_assert!(self.path.is_none());
        let id = self.records.first().map_or(1, |row| row.id + 1);
        let elapsed = start.elapsed();
        self.records.insert(
            0,
            HistoryRecord {
                id,
                kind: kind.to_owned(),
                started_at: jiff::Timestamp::now().as_second() - elapsed.as_secs() as i64,
                elapsed_ms: elapsed.as_millis() as u64,
                outcome: if ok { "success" } else { "failed" }.to_owned(),
                exit_code: None,
                logs: vec![
                    relay_line(if ok {
                        JobOutcome::Success
                    } else {
                        JobOutcome::Failed
                    })
                    .to_owned(),
                ],
            },
        );
        self.records.truncate(30);
        self.notice = None;
        cx.notify();
    }

    pub(super) fn finish_relay(
        &mut self,
        run: RelayRun,
        outcome: JobOutcome,
        cx: &mut Context<Self>,
    ) {
        const MAX_SESSION_EVENTS: usize = 30;
        if self.session.len() == MAX_SESSION_EVENTS {
            self.session.pop_front();
        }
        self.session.push_back((run.task, outcome));
        cx.notify();
        let (Some(path), Some(level)) = (self.path.clone(), run.recording) else {
            return;
        };
        self.relay_writes += 1;
        let elapsed = run.started.elapsed();
        let pending = cx.background_executor().spawn(async move {
            record_relay_completion(
                &path,
                run.task.kind(),
                outcome,
                elapsed,
                level,
                relay_line(outcome),
            )
        });
        cx.spawn(async move |view, cx| {
            let result = pending.await;
            let _ = view.update(cx, |view, cx| {
                view.relay_writes -= 1;
                if result.is_ok() {
                    view.refresh(cx);
                } else {
                    view.error = Some(view.tr(Text::HistoryRecordWriteFailed).into());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn dismiss_confirmation(&mut self) {
        self.pending = None;
    }

    pub(super) fn is_writing(&self) -> bool {
        self.relay_writes != 0 || self.busy.is_some_and(|action| action != Action::Read)
    }

    fn tr(&self, key: Text) -> &'static str {
        text(self.language, key)
    }

    fn start(&mut self, action: Action, cx: &mut Context<Self>) {
        let Some(path) = self.path.clone() else {
            return;
        };
        if self.busy.is_some()
            || (action != Action::Read && (self.relay_writes != 0 || self.error.is_some()))
        {
            return;
        }
        self.busy = Some(action);
        self.pending = None;
        self.notice = None;
        self.error = None;
        let task = cx
            .background_executor()
            .spawn(async move { read_or_change(&path, action) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |model, cx| {
                model.busy = None;
                match result {
                    Ok(records) => {
                        model.selected = model
                            .selected
                            .filter(|id| records.iter().any(|entry| entry.id == *id));
                        model.records = records;
                        model.notice = action.notice();
                    }
                    Err(error) => model.error = Some(error),
                }
                if std::mem::take(&mut model.refresh_pending) {
                    model.refresh(cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

fn task_label(kind: &str) -> Text {
    match kind {
        "validate" => Text::Validate,
        "refresh_catalog" => Text::RefreshCatalog,
        "update" => Text::FullUpdate,
        "quick_update" => Text::QuickUpdate,
        "gaming_only" => Text::GamingUpdate,
        "adblock" => Text::AdBlockUpdate,
        "srs" => Text::RebuildSrs,
        "git_pull" => Text::Pull,
        "git_commit" => Text::Commit,
        "git_push" => Text::Push,
        "relay_preview" => Text::HistoryRelayPreview,
        "relay_export" => Text::HistoryRelayExport,
        "demo_import" => Text::RelayDemoImportSample,
        "demo_check" => Text::RelayDemoRun,
        _ => Text::Tasks,
    }
}

fn outcome_label(outcome: &str) -> Text {
    match outcome {
        "success" => Text::Succeeded,
        "warnings" => Text::Warnings,
        "failed" => Text::Failed,
        _ => Text::Unfinished,
    }
}

// Show and copy the same aggregates; never interpolate a query, task name or log body.
fn diagnostics(records: &[&HistoryRecord], language: Language, level: LogLevel) -> String {
    let tr = |key| text(language, key);
    let (mut success, mut warnings, mut failed) = (0usize, 0usize, 0usize);
    let (mut lines, mut errors, mut warns) = (0, 0, 0);
    let mut durations = Vec::with_capacity(records.len());
    for record in records {
        if level != LogLevel::Off {
            for line in &record.logs {
                let severity = LogLevel::for_line(line);
                if severity <= level {
                    lines += 1;
                    errors += i32::from(severity == LogLevel::Error);
                    warns += i32::from(severity == LogLevel::Warning);
                }
            }
        }
        match record.outcome.as_str() {
            "success" => success += 1,
            "warnings" => warnings += 1,
            "failed" => failed += 1,
            _ => continue,
        }
        durations.push(record.elapsed_ms);
    }
    let finished = success + warnings + failed;
    let mean = if finished == 0 {
        "N/A".to_owned()
    } else {
        durations.sort_unstable();
        let mean = durations.iter().copied().map(u128::from).sum::<u128>() / finished as u128;
        let p95 = durations[(finished * 95).div_ceil(100) - 1];
        format!(
            "{}   ·   P95 {}",
            duration_label(mean as u64),
            duration_label(p95)
        )
    };
    format!(
        "{} {}   ·   {} {success}   ·   {} {warnings}   ·   {} {failed}   ·   {} {}\n{} {mean}   ·   {} {lines}   ·   WARN {warns}   ·   ERROR {errors}",
        tr(Text::HistoryRecent),
        records.len(),
        tr(Text::Succeeded),
        tr(Text::Warnings),
        tr(Text::Failed),
        tr(Text::Unfinished),
        records.len() - finished,
        tr(Text::HistoryMean),
        tr(Text::HistoryLines)
    )
}

fn duration_label(ms: u64) -> String {
    if ms < 1000 {
        format!("{ms} ms")
    } else {
        format!("{:.2}s", ms as f64 / 1000.)
    }
}

impl Render for TaskHistory {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window, cx);
        let session = self
            .session
            .iter()
            .rev()
            .filter(|(_, outcome)| self.log_level.includes(relay_line(*outcome)))
            .map(|(task, outcome)| {
                let status = match outcome {
                    JobOutcome::Success => Text::Succeeded,
                    JobOutcome::Warnings => Text::Warnings,
                    JobOutcome::Failed => Text::Failed,
                };
                format!("{} · {}", self.tr(task_label(task.kind())), self.tr(status))
            })
            .collect::<Vec<_>>();
        let page = div()
            .flex()
            .flex_col()
            .gap_4()
            .when(!session.is_empty(), |page| {
                page.child(
                    panel(p)
                        .p_4()
                        .gap_2()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(self.tr(Text::HistorySessionLogs)),
                        )
                        .child(
                            button("copy-session-logs", self.tr(Text::CopyLogs), p, false)
                                .on_click({
                                    let copied = session.join("\n");
                                    move |_, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            copied.clone(),
                                        ))
                                    }
                                }),
                        )
                        .child(
                            div()
                                .id("session-log-lines")
                                .max_h(px(250.))
                                .overflow_y_scroll()
                                .children(
                                    session.into_iter().map(|line| div().text_sm().child(line)),
                                ),
                        ),
                )
            })
            .child(heading(
                self.tr(Text::History),
                self.tr(if self.path.is_none() && !self.records.is_empty() {
                    Text::HistorySessionLogs
                } else {
                    Text::HistoryIntro
                }),
                p,
            ));
        if self.path.is_none() && self.records.is_empty() {
            return page.child(
                panel(p)
                    .p_5()
                    .child(self.tr(Text::HistorySettingsUnavailable)),
            );
        }
        let query = self.search.read(cx).value().trim().to_lowercase();
        let filtered = self
            .records
            .iter()
            .filter(|record| {
                format!(
                    "{} {} {}",
                    self.tr(task_label(&record.kind)),
                    self.tr(outcome_label(&record.outcome)),
                    record.kind
                )
                .to_lowercase()
                .contains(&query)
            })
            .collect::<Vec<_>>();
        let controls = if self.path.is_some() && self.busy.is_none() {
            let can_remove = self.relay_writes == 0 && self.error.is_none();
            let actions = [
                (
                    Action::RemoveFinished,
                    self.records
                        .iter()
                        .any(|record| record.outcome != "running"),
                ),
                (
                    Action::RemoveUnfinished,
                    self.records
                        .iter()
                        .any(|record| record.outcome == "running"),
                ),
            ];
            div()
                .flex()
                .items_center()
                .gap_2()
                .flex_wrap()
                .child(
                    button("history-refresh", self.tr(Text::RefreshStatus), p, false)
                        .on_click(cx.listener(|view, _, _, cx| view.refresh(cx))),
                )
                .children(
                    actions
                        .into_iter()
                        .filter(|&(_, applicable)| can_remove && applicable)
                        .map(|(action, _)| {
                            button(
                                ("history-remove", action as usize),
                                self.tr(action.label()),
                                p,
                                false,
                            )
                            .on_click(cx.listener(
                                move |view, _, _, cx| {
                                    view.pending = Some(action);
                                    cx.notify();
                                },
                            ))
                        }),
                )
        } else {
            div()
        };
        let mut page = page
            .child(self.search.clone())
            .when(
                !filtered.is_empty() && self.busy.is_none() && self.error.is_none(),
                |page| {
                    let summary = diagnostics(&filtered, self.language, self.log_level);
                    let report = format!(
                        "Script Hub {} · {} / {}\n{summary}",
                        env!("CARGO_PKG_VERSION"),
                        std::env::consts::OS,
                        std::env::consts::ARCH
                    );
                    page.child(
                        panel(p)
                            .p_4()
                            .gap_2()
                            .child(div().text_sm().child(summary))
                            .child(
                                div().flex().child(
                                    button(
                                        "copy-history-diagnostics",
                                        self.tr(Text::HistoryCopyDiagnostics),
                                        p,
                                        false,
                                    )
                                    .on_click(cx.listener(
                                        move |view, _, _, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                report.clone(),
                                            ));
                                            view.notice = Some(Text::Copied);
                                            cx.notify();
                                        },
                                    )),
                                ),
                            ),
                    )
                },
            )
            .child(controls)
            .when(self.busy.is_some(), |page| {
                page.child(self.tr(Text::HistoryLoading))
            })
            .when_some(self.error.as_ref(), |page, error| {
                page.child(
                    panel(p)
                        .p_4()
                        .child(self.tr(Text::HistoryRefreshFailed))
                        .child(div().text_sm().text_color(p.muted).child(error.clone())),
                )
            })
            .when_some(self.notice, |page, notice| {
                page.child(div().text_color(p.accent).child(self.tr(notice)))
            });
        if let Some(action) = self.pending {
            page = page.child(
                panel(p)
                    .p_4()
                    .gap_3()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.tr(action.label())),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(p.muted)
                            .child(self.tr(match action {
                                Action::RemoveFinished => Text::ConfirmClearHistory,
                                Action::RemoveUnfinished => Text::ConfirmRemoveUnfinishedHistory,
                                Action::Read => Text::HistoryIntro,
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                button("history-cancel", self.tr(Text::Cancel), p, false).on_click(
                                    cx.listener(|view, _, _, cx| {
                                        view.pending = None;
                                        cx.notify();
                                    }),
                                ),
                            )
                            .child(
                                button("history-confirm", self.tr(action.label()), p, true)
                                    .on_click(
                                        cx.listener(move |view, _, _, cx| view.start(action, cx)),
                                    ),
                            ),
                    ),
            );
        }
        if filtered.is_empty() && self.error.is_none() && self.busy.is_none() {
            page = page.child(panel(p).p_5().text_color(p.muted).child(self.tr(
                if self.records.is_empty() {
                    Text::HistoryEmpty
                } else {
                    Text::HistoryNoMatches
                },
            )));
        }
        page.children(filtered.into_iter().map(|record| {
            let id = record.id;
            let task = self.tr(task_label(&record.kind));
            let outcome = self.tr(outcome_label(&record.outcome));
            let time = jiff::Timestamp::from_second(record.started_at)
                .ok()
                .map(|date| {
                    date.to_zoned_datetime(jiff::tz::TimeZone::system())
                        .strftime("%Y-%m-%d %H:%M:%S")
                        .to_string()
                })
                .unwrap_or_else(|| record.started_at.to_string());
            let details = format!(
                "{}  ·  {}  ·  {} {}",
                time,
                duration_label(record.elapsed_ms),
                self.tr(Text::ExitCode),
                record
                    .exit_code
                    .map_or_else(|| "—".to_owned(), |code| code.to_string())
            );
            let summary = format!("{task} · {outcome}\n{details}");
            let selected = self.selected == Some(id);
            let has_logs = record.logs.iter().any(|line| self.log_level.includes(line));
            let logs = if selected && has_logs {
                visible_logs(&record.logs, self.log_level)
            } else {
                Vec::new()
            };
            panel(p)
                .p_4()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(task))
                        .child(div().text_sm().text_color(p.accent).child(outcome)),
                )
                .child(div().text_sm().text_color(p.muted).child(details))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .flex_wrap()
                        .child(
                            button(
                                ("history-summary", id as usize),
                                self.tr(Text::CopySummary),
                                p,
                                false,
                            )
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(summary.clone()))
                            }),
                        )
                        .when(has_logs, |row| {
                            row.child(
                                button(
                                    ("history-logs", id as usize),
                                    self.tr(Text::Logs),
                                    p,
                                    selected,
                                )
                                .on_click(cx.listener(
                                    move |view, _, _, cx| {
                                        view.selected = if selected { None } else { Some(id) };
                                        cx.notify();
                                    },
                                )),
                            )
                        }),
                )
                .when(!logs.is_empty(), |panel| {
                    panel
                        .child(
                            button(
                                ("history-copy-logs", id as usize),
                                self.tr(Text::CopyLogs),
                                p,
                                false,
                            )
                            .on_click({
                                let copied = logs.join("\n");
                                move |_, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()))
                                }
                            }),
                        )
                        .child(
                            div()
                                .id(("history-lines", id as usize))
                                .overflow_y_scroll()
                                .max_h(px(300.))
                                .p_3()
                                .bg(p.subtle)
                                .rounded_md()
                                .text_xs()
                                .children(logs.into_iter().map(|line| div().py_1().child(line))),
                        )
                })
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostics_count_only_selected_records_and_visible_lines() {
        let mut record = HistoryRecord {
            id: 1,
            kind: "private-task".into(),
            started_at: 0,
            exit_code: None,
            outcome: "running".into(),
            elapsed_ms: 9999,
            logs: vec![
                "[WARN] private".into(),
                "[FATAL] private".into(),
                "private".into(),
            ],
        };
        let running = diagnostics(&[&record], Language::En, LogLevel::Error);
        assert!(
            running.contains("N/A") && running.contains("ERROR 1") && running.contains("WARN 0")
        );
        assert!(!running.contains("private"));
        let unfinished = record.clone();
        record.outcome = "success".into();
        record.elapsed_ms = 120;
        let mixed = diagnostics(&[&record, &unfinished], Language::En, LogLevel::Warning);
        assert!(mixed.contains("120 ms") && mixed.contains("WARN 2") && mixed.contains("ERROR 2"));
        assert!(!mixed.contains("private"));
        let mut sample = vec![&record; 19];
        let mut slow = record.clone();
        slow.elapsed_ms = 1500;
        sample.insert(0, &slow);
        assert!(diagnostics(&sample, Language::En, LogLevel::Off).contains("P95 120 ms"));
        sample.pop();
        assert!(diagnostics(&sample, Language::En, LogLevel::Off).contains("P95 1.50s"));
        assert!(diagnostics(&[&record], Language::En, LogLevel::Off).contains("ERROR 0"));
    }

    #[test]
    fn displayed_and_copied_logs_share_the_filtered_redacted_data() {
        let lines = [
            "[INFO] Preview ready",
            r#"[WARN] Read "/Users/example user/example-file" failed"#,
            "[ERROR] token=secret",
        ]
        .map(str::to_owned);
        assert!(visible_logs(&lines, LogLevel::Off).is_empty());
        assert_eq!(
            visible_logs(&lines, LogLevel::Warning).join("\n"),
            "[WARN] Read [REDACTED PATH] failed\n[ERROR] token=[REDACTED]"
        );
        assert_eq!(visible_logs(&lines, LogLevel::Info).len(), 3);
    }

    #[test]
    fn visiting_empty_history_does_not_create_a_database() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory =
            std::env::temp_dir().join(format!("script-hub-history-{}-{nonce}", std::process::id()));
        let path = directory.join("history.sqlite3");
        assert!(read_or_change(&path, Action::Read).unwrap().is_empty());
        assert!(!directory.exists());
    }
}
