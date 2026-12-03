//! The Overview: the engine, what runs on it, and what just happened. Every
//! number is read from the engine; nothing is estimated or made up.

use kai_application::EngineStatus;
use kai_domain::ContainerAction;
use kai_domain::bytes::format_size;
use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, Card, Kit};

use crate::app::Kai;
use crate::model::Section;
use crate::shell::heading;

pub fn view(s: &Kai, k: &Kit) -> El {
    let body = col()
        .key("overview")
        .w_full()
        .padding(20.0)
        .gap(20.0)
        .child(engine(s, k));
    let body = if s.is_connected() {
        body.child(stats(s, k)).child(running(s, k))
    } else {
        body
    };
    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .scroll(Default::default())
        .child(body.child(activity(s, k)))
}

fn engine(s: &Kai, k: &Kit) -> El {
    let (title, detail) = match &s.status {
        None => ("Connecting to the engine…".to_owned(), String::new()),
        Some(EngineStatus::Connected(i)) => (
            if i.engine_version.is_empty() {
                "Engine running".to_owned()
            } else {
                format!("Kiri {} running", i.engine_version)
            },
            format!("Docker API {} · {}/{}", i.api_version, i.os, i.arch),
        ),
        Some(EngineStatus::Unreachable(why)) => ("Engine not running".to_owned(), why.clone()),
    };
    let mut card = Card::new().title(title, None).description(detail);
    if matches!(s.status, Some(EngineStatus::Unreachable(_))) && s.can_start_engine() {
        card = card.action(
            Button::new(if s.starting_engine {
                "Starting…"
            } else {
                "Start engine"
            })
            .variant(ButtonVariant::Contrast)
            .disabled(s.starting_engine)
            .on_press(|s: &mut Kai| s.start_engine())
            .build(k)
            .key("start-engine"),
        );
    }
    card.build(k).key("engine-card")
}

fn stats(s: &Kai, k: &Kit) -> El {
    let running = s.list.running;
    let total = s.list.containers.len();
    let tile = |key: &str, label: &str, value: String, detail: String, section: Section| {
        col()
            .key(key)
            .grow(1.0)
            .padding(14.0)
            .gap(4.0)
            .radius(k.radius.md)
            .fill(k.c.layer_01)
            .border(1.0, k.c.border_weak)
            .hover(k.c.hover)
            .on_press(move |s: &mut Kai| s.show(section))
            .child(
                text(label.to_owned())
                    .font(k.ty.small)
                    .color(k.c.text_muted),
            )
            .child(
                text(value)
                    .font(rune::tok::type_::TITLE)
                    .color(k.c.text_base),
            )
            .child(text(detail).font(k.ty.small).color(k.c.text_faint))
    };
    row()
        .key("stats")
        .w_full()
        .gap(12.0)
        .child(tile(
            "stat-containers",
            "Containers",
            total.to_string(),
            format!("{running} running"),
            Section::Containers,
        ))
        .child(tile(
            "stat-images",
            "Images",
            s.images.len().to_string(),
            format_size(s.images.iter().map(|i| i.size_bytes).sum()),
            Section::Images,
        ))
        .child(tile(
            "stat-volumes",
            "Volumes",
            s.volumes.volumes.len().to_string(),
            format!(
                "{} · {} unused",
                format_size(s.volumes.total_bytes),
                s.volumes.orphaned
            ),
            Section::Volumes,
        ))
        .child(tile(
            "stat-networks",
            "Networks",
            s.networks.len().to_string(),
            format!(
                "{} user-defined",
                s.networks.iter().filter(|n| !n.is_builtin()).count()
            ),
            Section::Networks,
        ))
}

fn running(s: &Kai, k: &Kit) -> El {
    let active: Vec<_> = s
        .list
        .containers
        .iter()
        .filter(|c| c.state.is_active())
        .collect();
    let mut list = col()
        .key("running")
        .w_full()
        .gap(6.0)
        .child(heading("Running", k));
    if active.is_empty() {
        return list.child(
            text("Nothing is running.")
                .font(k.ty.small)
                .color(k.c.text_muted),
        );
    }
    for c in active {
        let id = c.id.clone();
        let busy = s.is_busy(&c.id);
        list = list.child(
            row()
                .key(format!("running-{}", c.name))
                .w_full()
                .h(40.0)
                .px(12.0)
                .gap(12.0)
                .center_y()
                .radius(k.radius.sm)
                .fill(k.c.layer_01)
                .child(
                    text(c.name.clone())
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base),
                )
                .child(
                    text(c.image.clone())
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .grow(1.0)
                        .truncate(),
                )
                .child(
                    text(c.status.clone())
                        .font(k.ty.small)
                        .color(k.c.text_faint),
                )
                .child(
                    Button::new(if busy { "Stopping…" } else { "Stop" })
                        .variant(ButtonVariant::Ghost)
                        .disabled(busy || !c.state.allows(ContainerAction::Stop))
                        .on_press(move |s: &mut Kai| s.act(id.clone(), ContainerAction::Stop))
                        .build(k)
                        .key(format!("{}-stop", c.name)),
                ),
        );
    }
    list
}

fn activity(s: &Kai, k: &Kit) -> El {
    let mut list = col()
        .key("activity")
        .w_full()
        .gap(4.0)
        .child(heading("Recent activity", k));
    if s.activity.is_empty() {
        return list.child(
            text("No activity yet.")
                .font(k.ty.small)
                .color(k.c.text_muted),
        );
    }
    for (i, e) in s.activity.iter().enumerate() {
        list = list.child(
            text(e.summary())
                .key(format!("activity-{i}"))
                .font(k.ty.small)
                .color(k.c.text_base),
        );
    }
    list
}
