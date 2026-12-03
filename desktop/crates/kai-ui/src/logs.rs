//! Container logs: the latest lines a container wrote, filtered as you type,
//! following new lines while shown. Used by the Logs screen and by the
//! inspector's Logs tab.
//!
//! Reading is the refresh machine again (`sync`): one read at a time, and
//! when following, the next read is a timer two seconds after the last
//! answer. Following only runs while the lines are on screen, so a hidden
//! view never keeps the engine (or its VM) awake.

use std::borrow::Cow;

use kai_domain::{ContainerId, LogLine, LogQuery, LogStream, filter_lines};
use rune::machine::{Effects, Seq};
use rune::{El, GrowthSpec, ScrollSpec, TextEdit, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, Switch, TextInput};

use crate::app::Kai;
use crate::inspector::{Inspector, Tab};
use crate::jobs::Apply;
use crate::model::Section;
use crate::sync::{self, Sync, SyncEffect, SyncEvent};

/// How often a followed log is read again, in seconds.
pub const FOLLOW_EVERY: f64 = 2.0;

#[derive(Debug)]
pub struct LogView {
    pub target: Option<ContainerId>,
    pub lines: Vec<LogLine>,
    /// Indices into `lines` that match the filter.
    pub shown: Vec<usize>,
    pub filter: TextEdit,
    pub follow: bool,
    pub timestamps: bool,
    pub error: Option<String>,
    /// Bumped whenever the rows change, for `virtual_rows_version`.
    pub generation: u64,
    seq: Seq,
    feed: Sync,
}

impl Default for LogView {
    fn default() -> Self {
        Self {
            target: None,
            lines: Vec::new(),
            shown: Vec::new(),
            filter: TextEdit::new(""),
            follow: false,
            timestamps: false,
            error: None,
            generation: 0,
            seq: Seq::default(),
            feed: Sync::default(),
        }
    }
}

impl LogView {
    pub fn is_loading(&self) -> bool {
        self.feed.is_loading()
    }

    fn refilter(&mut self) {
        // The domain's rule (case-insensitive, trimmed), kept as indices.
        let f = self.filter.text.trim().to_lowercase();
        self.shown = (0..self.lines.len())
            .filter(|&i| {
                f.is_empty() || filter_lines(std::slice::from_ref(&self.lines[i]), &f).len() == 1
            })
            .collect();
        self.generation += 1;
    }
}

impl Kai {
    /// Shows `id`'s logs and reads them.
    pub fn show_logs(&mut self, id: ContainerId) {
        if self.logs.target.as_ref() != Some(&id) {
            self.logs.target = Some(id);
            self.logs.lines.clear();
            self.logs.error = None;
            self.logs.refilter();
        }
        self.read_logs();
    }

    pub fn read_logs(&mut self) {
        let effects = self.step_logs(SyncEvent::Request);
        self.carry_logs(effects, None);
    }

    pub fn toggle_follow(&mut self) {
        self.logs.follow = !self.logs.follow;
        if self.logs.follow {
            self.read_logs();
        }
    }

    pub fn toggle_timestamps(&mut self) {
        self.logs.timestamps = !self.logs.timestamps;
        self.logs.generation += 1;
    }

    pub fn filter_changed(&mut self) {
        self.logs.refilter();
    }

    /// Whether the lines are on screen: the Logs screen, or the inspector's
    /// Logs tab.
    pub fn logs_visible(&self) -> bool {
        self.section == Section::Logs
            || (self.section == Section::Containers
                && matches!(self.inspector, Inspector::Open { tab: Tab::Logs, .. }))
    }

    /// From `poll`: a followed, visible log reads again when due.
    pub(crate) fn tick_logs(&mut self, now: f64, tx: &mut Tx) {
        if self.logs.target.is_some() && self.logs_visible() {
            let effects = self.step_logs(SyncEvent::Tick { now });
            self.carry_logs(effects, Some(tx));
        }
    }

    fn step_logs(&mut self, event: SyncEvent) -> Effects<SyncEffect> {
        let every = (self.logs.follow && self.logs_visible()).then_some(FOLLOW_EVERY);
        sync::step(&mut self.logs.seq, &mut self.logs.feed, event, every)
    }

    fn carry_logs(&mut self, effects: Effects<SyncEffect>, mut tx: Option<&mut Tx>) {
        for e in effects {
            match e {
                SyncEffect::WakeAt(due) => {
                    if let Some(tx) = tx.as_deref_mut() {
                        tx.wake_at(due);
                    }
                }
                SyncEffect::Load(attempt) => {
                    let Some(id) = self.logs.target.clone() else {
                        continue;
                    };
                    let service = self.services.containers.clone();
                    self.jobs.run("kai-logs", move || {
                        let result = service.logs(&id, LogQuery::default());
                        Box::new(move |k: &mut Kai, tx: &mut Tx| {
                            // Lines for a container no longer shown are dropped.
                            if k.logs.target.as_ref() == Some(&id) {
                                match result {
                                    Ok(lines) => {
                                        k.logs.lines = lines;
                                        k.logs.error = None;
                                    }
                                    Err(e) => k.logs.error = Some(e.to_string()),
                                }
                                k.logs.refilter();
                            }
                            let effects = k.step_logs(SyncEvent::Loaded {
                                attempt,
                                now: tx.clock(),
                            });
                            k.carry_logs(effects, Some(tx));
                        }) as Apply
                    });
                }
            }
        }
    }
}

/// The Logs screen: containers on the left, the chosen one's lines on the right.
pub fn screen(s: &Kai, k: &Kit) -> El {
    let mut list = col()
        .key("logs-containers")
        .w(240.0)
        .h_full()
        .min_h(0.0)
        .padding(12.0)
        .gap(2.0)
        .scroll(ScrollSpec::default());
    if s.list.containers.is_empty() {
        list = list.child(
            text(if s.is_connected() {
                "No containers."
            } else {
                "The engine is not running."
            })
            .font(k.ty.small)
            .color(k.c.text_muted),
        );
    }
    for (i, c) in s.list.containers.iter().enumerate() {
        let id = c.id.clone();
        let chosen = s.logs.target.as_ref() == Some(&c.id);
        list = list.child(
            col()
                .key(format!("logs-pick-{i}"))
                .w_full()
                .px(10.0)
                .py(6.0)
                .gap(2.0)
                .radius(k.radius.sm)
                .fill(if chosen { k.c.layer_02 } else { k.c.bg_base })
                .hover(k.c.hover)
                .on_press(move |s: &mut Kai| s.show_logs(id.clone()))
                .child(
                    text(c.name.clone())
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .truncate(),
                )
                .child(
                    text(c.state.label().to_owned())
                        .font(k.ty.small)
                        .color(k.c.text_muted),
                ),
        );
    }
    let right = if s.logs.target.is_some() {
        viewer(s, k)
    } else {
        col().w_full().h_full().center().child(
            text("Choose a container to read its logs.")
                .font(k.ty.body)
                .color(k.c.text_muted),
        )
    };
    row()
        .key("logs")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(list)
        .child(
            col()
                .w_full()
                .h_full()
                .min_h(0.0)
                .grow(1.0)
                .border_sides([0.0, 0.0, 0.0, 1.0], k.c.border_weak)
                .child(right),
        )
}

/// The lines, with the filter, Follow, Timestamps and Refresh.
pub fn viewer(s: &Kai, k: &Kit) -> El {
    let v = &s.logs;
    let tools = row()
        .key("logs-tools")
        .w_full()
        .px(12.0)
        .py(8.0)
        .gap(12.0)
        .center_y()
        .child(
            TextInput::new(&v.filter)
                .label("Filter")
                .placeholder("Filter lines")
                .width(Some(220.0))
                .on_edit(|s: &mut Kai| &mut s.logs.filter)
                .on_change(|s: &mut Kai, _| s.filter_changed())
                .build(k)
                .key("logs-filter"),
        )
        .child(
            Switch::new(v.follow)
                .label("Follow")
                .on_toggle(|s: &mut Kai| s.toggle_follow())
                .build(k)
                .key("logs-follow"),
        )
        .child(
            Switch::new(v.timestamps)
                .label("Timestamps")
                .on_toggle(|s: &mut Kai| s.toggle_timestamps())
                .build(k)
                .key("logs-timestamps"),
        )
        .child(
            text(if v.filter.text.trim().is_empty() {
                format!("{} lines", v.lines.len())
            } else {
                format!("{} of {} lines", v.shown.len(), v.lines.len())
            })
            .key("logs-count")
            .font(k.ty.small)
            .color(k.c.text_muted)
            .grow(1.0),
        )
        .child(
            Button::new(if v.is_loading() {
                "Reading…"
            } else {
                "Refresh"
            })
            .variant(ButtonVariant::Ghost)
            .disabled(v.is_loading())
            .on_press(|s: &mut Kai| s.read_logs())
            .build(k)
            .key("logs-refresh"),
        );
    let body = if let Some(e) = &v.error {
        col().padding(16.0).child(
            text(e.clone())
                .key("logs-error")
                .font(k.ty.small)
                .color(k.c.danger.fg)
                .wrap()
                .w_full(),
        )
    } else if v.lines.is_empty() {
        col().padding(16.0).child(
            text(if v.is_loading() {
                "Reading…"
            } else {
                "No lines yet. A container writes logs once it runs."
            })
            .key("logs-empty")
            .font(k.ty.small)
            .color(k.c.text_muted),
        )
    } else {
        let (dark_err, faint, base) = (k.c.danger.fg, k.c.text_faint, k.c.text_base);
        let mono = k.ty.mono;
        let rows = col()
            .key("log-lines")
            .w_full()
            .px(12.0)
            .growth(GrowthSpec::default())
            .virtual_rows_version(v.generation)
            .virtual_rows(
                v.shown.len(),
                18.0,
                |s: &Kai, i| Cow::Owned(format!("l{}", s.logs.shown.get(i).copied().unwrap_or(i))),
                move |s: &Kai, i| {
                    let Some(line) = s.logs.shown.get(i).and_then(|&n| s.logs.lines.get(n)) else {
                        return rune::el();
                    };
                    let mut r = row().w_full().gap(10.0);
                    if s.logs.timestamps
                        && let Some(t) = &line.time
                    {
                        r = r.child(
                            text(t.get(..19).unwrap_or(t).replace('T', " "))
                                .font(mono)
                                .color(faint),
                        );
                    }
                    let color = if line.stream == LogStream::Stderr {
                        dark_err
                    } else {
                        base
                    };
                    r.child(
                        text(line.text.clone())
                            .font(mono)
                            .color(color)
                            .wrap()
                            .grow(1.0),
                    )
                },
            );
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec { stick_bottom: true })
            .child(rows)
    };
    col()
        .key("log-viewer")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(tools)
        .child(body.grow(1.0).min_h(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_filter_keeps_matching_lines_in_order() {
        let mut v = LogView {
            lines: ["boot", "error: x", "ready", "ERROR y"]
                .iter()
                .map(|t| LogLine {
                    stream: LogStream::Stdout,
                    time: None,
                    text: (*t).into(),
                })
                .collect(),
            ..LogView::default()
        };
        v.filter = TextEdit::new("error");
        v.refilter();
        assert_eq!(v.shown, [1, 3]);
        v.filter = TextEdit::new("");
        v.refilter();
        assert_eq!(v.shown.len(), 4);
    }
}
