//! The Containers screen: a `rune-kit` table of every container with the
//! actions its state allows; destructive ones ask again in place.

use std::borrow::Cow;
use std::rc::Rc;

use kai_domain::Container;
use rune::{Align, El, col, row, text};
use rune_kit::{Badge, BadgeVariant, Button, ButtonVariant, Cell, Kit, Switch, Table, TableColumn};

use crate::app::Kai;
use crate::model::{RowButton, row_buttons};

pub fn view(s: &Kai, k: &Kit, _layer: &mut Vec<El>) -> El {
    let header = row()
        .key("containers-header")
        .w_full()
        .px(20.0)
        .py(12.0)
        .gap(12.0)
        .center_y()
        .child(
            text(format!(
                "{} · {} running",
                crate::shell::count_of(s.list.containers.len(), "container"),
                s.list.running
            ))
            .font(k.ty.small)
            .color(k.c.text_muted)
            .grow(1.0),
        )
        .child(
            Button::new("New container")
                .variant(ButtonVariant::Contrast)
                .disabled(!s.is_connected())
                .on_press(|s: &mut Kai| s.open_create(None))
                .build(k)
                .key("new-container"),
        )
        .child(
            Switch::new(s.show_stopped)
                .label("Show stopped")
                .on_toggle(|s: &mut Kai| s.toggle_stopped())
                .build(k)
                .key("show-stopped"),
        );
    let body = if s.rows.is_empty() {
        empty(s, k)
    } else {
        table(s, k)
    };
    col()
        .key("containers")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(header)
        .child(body)
}

fn empty(s: &Kai, k: &Kit) -> El {
    let message = if !s.is_connected() {
        "The engine is not running."
    } else if s.list.containers.is_empty() {
        "No containers yet."
    } else {
        "No running containers. Turn on Show stopped to see the others."
    };
    col()
        .key("containers-empty")
        .w_full()
        .grow(1.0)
        .center()
        .child(text(message).font(k.ty.body).color(k.c.text_muted))
}

fn table(s: &Kai, k: &Kit) -> El {
    // Cells are built later, from the state alone: they keep this frame's kit.
    let kit = Rc::new(k.clone());
    Table::new(
        |s: &Kai| &s.table,
        |s: &mut Kai| &mut s.table,
        |s: &Kai| s.rows.len(),
        |s: &Kai, i| Cow::Owned(s.rows[i].id.as_str().to_owned()),
    )
    .name("Containers")
    .column(TableColumn::new("name", "Name").flex(1.0).min(140.0))
    .column(TableColumn::new("image", "Image").flex(1.0).min(140.0))
    .column(TableColumn::new("state", "State").width(96.0))
    .column(TableColumn::new("ports", "Ports").width(150.0))
    .column(TableColumn::new("status", "Status").width(170.0))
    .column(
        TableColumn::new("actions", "")
            .width(300.0)
            .align(Align::End)
            .resizable(false),
    )
    .cell(move |s: &Kai, i, col| {
        let k = &*kit;
        let Some(c) = s.rows.get(i) else {
            return Cell::text("");
        };
        match col {
            "name" => Cell::text(c.name.clone()),
            "image" => Cell::text(c.image.clone()).muted(),
            "state" => Cell::el(state_badge(c, k)),
            "ports" => Cell::text(
                c.ports
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", "),
            )
            .mono()
            .muted(),
            "status" => Cell::text(c.status.clone()).muted(),
            _ => Cell::el(actions(s, c, k)),
        }
    })
    .on_select(|s: &mut Kai, id: &str, _| {
        if let Ok(id) = kai_domain::ContainerId::new(id) {
            s.inspect(id);
        }
    })
    .zebra(true)
    .build(s, k)
    .grow(1.0)
    .min_h(0.0)
}

fn state_badge(c: &Container, k: &Kit) -> El {
    let variant = if c.state.is_active() {
        BadgeVariant::Accent
    } else {
        BadgeVariant::Subtle
    };
    Badge::new(c.state.label().to_owned())
        .variant(variant)
        .build(k)
}

fn actions(s: &Kai, c: &Container, k: &Kit) -> El {
    let confirming = s
        .confirm
        .as_ref()
        .filter(|(id, _)| *id == c.id)
        .map(|(_, a)| *a);
    let busy = s.is_busy(&c.id);
    let mut bar = row().gap(6.0).center_y();
    if busy {
        return bar.child(
            text("Working…")
                .font(k.ty.small)
                .color(k.c.text_muted)
                .key(format!("{}-busy", c.name)),
        );
    }
    for b in row_buttons(c, busy, confirming) {
        let id = c.id.clone();
        let (variant, key) = match b {
            RowButton::Action(a) => (
                if a.is_destructive() {
                    ButtonVariant::Ghost
                } else {
                    ButtonVariant::Neutral
                },
                format!("{}-{}", c.name, a.verb()),
            ),
            RowButton::Confirm(_) => (ButtonVariant::Danger, format!("{}-confirm", c.name)),
            RowButton::CancelConfirm => (ButtonVariant::Ghost, format!("{}-cancel", c.name)),
        };
        let button = Button::new(b.label()).variant(variant);
        let button = match b {
            RowButton::Action(a) => button.on_press(move |s: &mut Kai| s.act(id.clone(), a)),
            RowButton::Confirm(_) => button.on_press(|s: &mut Kai| s.confirm_action()),
            RowButton::CancelConfirm => button.on_press(|s: &mut Kai| s.cancel_confirm()),
        };
        bar = bar.child(button.build(k).key(key));
    }
    bar
}
