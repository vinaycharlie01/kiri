//! The Networks screen: a card per network with its topology drawn by
//! `rune-mermaid`, each container on it (with its address and Disconnect),
//! and Connect / Remove for the networks Kai may change.

use kai_domain::Network;
use rune::{El, ScrollSpec, col, row, text};
use rune_kit::markdown::MarkdownStyle;
use rune_kit::{Badge, BadgeVariant, Button, ButtonVariant, Kit};

use crate::app::Kai;
use crate::infra::{InfraDialog, Pending, topology};
use crate::infra_dialogs::guarded;
use crate::shell::count_of;

pub fn view(s: &Kai, k: &Kit) -> El {
    let user = s.networks.iter().filter(|n| !n.is_builtin()).count();
    let header = row()
        .key("networks-header")
        .w_full()
        .px(20.0)
        .py(12.0)
        .gap(12.0)
        .center_y()
        .child(
            text(format!(
                "{} · {user} user-defined",
                count_of(s.networks.len(), "network")
            ))
            .font(k.ty.small)
            .color(k.c.text_muted)
            .grow(1.0),
        )
        .child(
            Button::new("New network")
                .variant(ButtonVariant::Contrast)
                .disabled(!s.is_connected())
                .on_press(|s: &mut Kai| s.open_infra(InfraDialog::Network { error: None }))
                .build(k)
                .key("new-network"),
        );
    let style = MarkdownStyle::from_kit(k);
    let mut cards = col()
        .key("network-cards")
        .w_full()
        .px(20.0)
        .pb(20.0)
        .gap(16.0);
    if s.networks.is_empty() {
        cards = cards.child(
            text(if s.is_connected() {
                "No networks."
            } else {
                "The engine is not running."
            })
            .font(k.ty.body)
            .color(k.c.text_muted),
        );
    }
    for (i, n) in s.networks.iter().enumerate() {
        cards = cards.child(card(s, i, n, k, &style));
    }
    col()
        .key("networks")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(header)
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(cards),
        )
}

fn card(s: &Kai, i: usize, n: &Network, k: &Kit, style: &MarkdownStyle) -> El {
    let mut badges = row().gap(6.0).child(
        Badge::new(format!("{:?}", n.driver).to_lowercase())
            .variant(BadgeVariant::Subtle)
            .build(k),
    );
    if n.is_builtin() {
        badges = badges.child(
            Badge::new("built-in")
                .variant(BadgeVariant::Neutral)
                .build(k),
        );
    }
    if n.internal {
        badges = badges.child(
            Badge::new("internal")
                .variant(BadgeVariant::Accent)
                .build(k),
        );
    }
    let mut head = row()
        .w_full()
        .gap(10.0)
        .center_y()
        .child(
            text(n.name.clone())
                .key(format!("network-{i}-name"))
                .font(k.ty.body_medium)
                .color(k.c.text_base),
        )
        .child(badges)
        .child(
            text(n.subnet.map(|s| s.to_string()).unwrap_or_default())
                .font(k.ty.small)
                .color(k.c.text_muted)
                .grow(1.0),
        );
    // Nothing joins host or none after creation, and built-ins are not removed.
    let can_join = !matches!(n.name.as_str(), "host" | "none");
    if can_join {
        let id = n.id.clone();
        head = head.child(
            Button::new("Connect")
                .disabled(!s.is_connected())
                .on_press(move |s: &mut Kai| {
                    s.open_infra(InfraDialog::Connect {
                        network: id.clone(),
                        error: None,
                    })
                })
                .build(k)
                .key(format!("network-{i}-connect")),
        );
    }
    if !n.is_builtin() {
        head = head.child(guarded(
            s,
            k,
            &format!("network-{i}-remove"),
            "Remove",
            Pending::RemoveNetwork(n.id.clone()),
            n.members.is_empty(),
        ));
    }
    let mut card = col()
        .key(format!("network-{i}"))
        .w_full()
        .padding(16.0)
        .gap(12.0)
        .radius(k.radius.md)
        .fill(k.c.layer_01)
        .border(1.0, k.c.border_weak)
        .child(head);
    if !n.members.is_empty()
        && let Some(diagram) = rune_kit::mermaid::render(&topology(n), style)
    {
        card = card.child(diagram.key(format!("network-{i}-topology")));
    }
    let mut members = row().w_full().gap(8.0).flex_wrap();
    for (j, m) in n.members.iter().enumerate() {
        let (net, cid, name) = (n.id.clone(), m.container.clone(), m.name.clone());
        let mut chip = row()
            .gap(6.0)
            .center_y()
            .px(10.0)
            .py(4.0)
            .radius(k.radius.sm)
            .fill(k.c.layer_02)
            .child(
                text(m.name.clone())
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base),
            )
            .child(
                text(m.ipv4.clone().unwrap_or_default())
                    .font(k.ty.small)
                    .color(k.c.text_muted),
            );
        if can_join {
            chip = chip.child(
                Button::new("Disconnect")
                    .variant(ButtonVariant::GhostMuted)
                    .on_press(move |s: &mut Kai| {
                        s.disconnect(net.clone(), cid.clone(), name.clone())
                    })
                    .build(k)
                    .key(format!("network-{i}-member-{j}-disconnect")),
            );
        }
        members = members.child(chip);
    }
    // What a network lets change: who is on it. Its name, subnet and
    // gateway are the engine's to keep.
    card = card.child(
        text(if n.is_builtin() {
            "Built into the engine: it cannot be changed or removed."
        } else {
            "Containers can join and leave at any time. The name, subnet and gateway are fixed when the network is created."
        })
        .key(format!("network-{i}-fixed"))
        .font(k.ty.small)
        .color(k.c.text_faint)
        .wrap()
        .w_full(),
    );
    if n.members.is_empty() {
        card.child(
            text("No containers on this network.")
                .font(k.ty.small)
                .color(k.c.text_muted),
        )
    } else {
        card.child(members)
    }
}
