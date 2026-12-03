//! The Volumes screen: each volume with its size and the containers using
//! it; create, remove (refused while used) and prune unused, all confirmed.

use std::borrow::Cow;
use std::rc::Rc;

use kai_domain::bytes::format_size;
use rune::{Align, El, col, row, text};
use rune_kit::{Badge, BadgeVariant, Button, ButtonVariant, Cell, Kit, Table, TableColumn};

use crate::app::Kai;
use crate::infra::{InfraDialog, Pending};
use crate::infra_dialogs::guarded;
use crate::shell::count_of;

pub fn view(s: &Kai, k: &Kit) -> El {
    let v = &s.volumes;
    let preview = v.prune_preview();
    let prune_label = if preview.volumes.is_empty() {
        "Prune unused".to_owned()
    } else {
        // Sizes the engine has not measured are not guessed: no size then.
        match preview.reclaimable_bytes {
            0 => format!("Prune {} unused", preview.volumes.len()),
            b => format!(
                "Prune {} unused ({})",
                preview.volumes.len(),
                format_size(b)
            ),
        }
    };
    let header = row()
        .key("volumes-header")
        .w_full()
        .px(20.0)
        .py(12.0)
        .gap(12.0)
        .center_y()
        .child(
            text(format!(
                "{} · {} · {} unused",
                count_of(v.volumes.len(), "volume"),
                format_size(v.total_bytes),
                v.orphaned
            ))
            .font(k.ty.small)
            .color(k.c.text_muted)
            .grow(1.0),
        )
        .child(guarded(
            s,
            k,
            "volumes-prune",
            &prune_label,
            Pending::PruneVolumes,
            !preview.volumes.is_empty(),
        ))
        .child(
            Button::new("New volume")
                .variant(ButtonVariant::Contrast)
                .disabled(!s.is_connected())
                .on_press(|s: &mut Kai| s.open_infra(InfraDialog::Volume { error: None }))
                .build(k)
                .key("new-volume"),
        );
    let body = if v.volumes.is_empty() {
        col()
            .key("volumes-empty")
            .w_full()
            .grow(1.0)
            .center()
            .child(
                text(if s.is_connected() {
                    "No volumes yet."
                } else {
                    "The engine is not running."
                })
                .font(k.ty.body)
                .color(k.c.text_muted),
            )
    } else {
        table(s, k)
    };
    col()
        .key("volumes")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(header)
        .child(body)
        .child(details(s, k))
}

/// The selected volume, in full, and why it has no edit: the engine fixes a
/// volume's name, driver and options when it is created.
fn details(s: &Kai, k: &Kit) -> El {
    let picked = s
        .volumes_table
        .selected()
        .next()
        .and_then(|name| s.volumes.volumes.iter().find(|v| v.name.as_str() == name));
    let Some(v) = picked else {
        return col()
            .key("volume-details-hint")
            .w_full()
            .px(20.0)
            .py(10.0)
            .child(
                text("Select a volume to see where it lives and who uses it.")
                    .font(k.ty.small)
                    .color(k.c.text_muted),
            );
    };
    let users = if v.users.is_empty() {
        "Nothing".to_owned()
    } else {
        v.users
            .iter()
            .map(|u| {
                if u.running {
                    u.name.clone()
                } else {
                    format!("{} (stopped)", u.name)
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let facts = [
        ("Name", v.name.to_string()),
        ("Driver", v.driver.clone()),
        ("Size", v.formatted_size()),
        ("Mounted at", v.mountpoint.clone()),
        ("Created", v.created_at.clone()),
        ("Used by", users),
    ];
    let mut card = col()
        .key("volume-details")
        .w_full()
        .padding(16.0)
        .gap(6.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_weak);
    for (name, value) in facts {
        card = card.child(
            row()
                .w_full()
                .gap(12.0)
                .child(text(name).font(k.ty.small).color(k.c.text_muted).w(110.0))
                .child(
                    text(value)
                        .font(k.ty.small)
                        .color(k.c.text_base)
                        .wrap()
                        .grow(1.0),
                ),
        );
    }
    card.child(
        text("A volume cannot be renamed or changed once created: the engine fixes its name, driver and options. To change them, create a new volume and copy the data across.")
            .key("volume-fixed")
            .font(k.ty.small)
            .color(k.c.text_faint)
            .wrap()
            .w_full(),
    )
}

fn table(s: &Kai, k: &Kit) -> El {
    let kit = Rc::new(k.clone());
    Table::new(
        |s: &Kai| &s.volumes_table,
        |s: &mut Kai| &mut s.volumes_table,
        |s: &Kai| s.volumes.volumes.len(),
        |s: &Kai, i| Cow::Owned(s.volumes.volumes[i].name.to_string()),
    )
    .name("Volumes")
    .column(TableColumn::new("name", "Name").flex(1.0).min(180.0))
    .column(
        TableColumn::new("size", "Size")
            .width(96.0)
            .align(Align::End),
    )
    .column(TableColumn::new("users", "Used by").flex(1.0).min(160.0))
    .column(TableColumn::new("driver", "Driver").width(80.0))
    .column(
        TableColumn::new("actions", "")
            .width(220.0)
            .align(Align::End)
            .resizable(false),
    )
    .cell(move |s: &Kai, i, col| {
        let k = &*kit;
        let Some(vol) = s.volumes.volumes.get(i) else {
            return Cell::text("");
        };
        match col {
            "name" => Cell::text(vol.name.to_string()),
            "size" => Cell::text(vol.formatted_size()).muted(),
            "users" => {
                if vol.is_orphaned() {
                    Cell::el(Badge::new("Unused").variant(BadgeVariant::Subtle).build(k))
                } else {
                    Cell::text(
                        vol.users
                            .iter()
                            .map(|u| {
                                if u.running {
                                    u.name.clone()
                                } else {
                                    format!("{} (stopped)", u.name)
                                }
                            })
                            .collect::<Vec<_>>()
                            .join(", "),
                    )
                }
            }
            "driver" => Cell::text(vol.driver.clone()).muted(),
            // A used volume cannot be removed: the button says so by being off.
            _ => Cell::el(guarded(
                s,
                k,
                &format!("volume-{i}-remove"),
                "Remove",
                Pending::RemoveVolume(vol.name.clone()),
                vol.is_orphaned(),
            )),
        }
    })
    .zebra(true)
    .build(s, k)
    .grow(1.0)
    .min_h(0.0)
}
