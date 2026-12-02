//! The Volumes and Networks screens, and their dialogs: create volume,
//! create network, connect a container, and the port-conflict dialog shown
//! before a container whose host ports are taken is created.
//!
//! Rendering only: every decision is in `infra.rs` or the application layer,
//! and every action is a `Shell` method.

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, ElementId, FontWeight, SharedString, div, px, rgb};
use kai_domain::{Container, ContainerState, Network, NetworkDriver};

use crate::Shell;
use crate::components::{Badge, Button, ButtonSize, ButtonVariant, Modal, TextInput, status_dot};
use crate::form::FormState;
use crate::infra::{InfraState, PendingConfirm, PortConflictState, connectable};
use crate::theme::Theme;

fn eid(parts: &[&str]) -> ElementId {
    ElementId::Name(SharedString::from(parts.join(":")))
}

fn head(theme: &Theme, w: Option<f32>, t: &'static str) -> Div {
    let d = div()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(theme.faint))
        .child(t.to_uppercase());
    match w {
        Some(w) => d.w(px(w)),
        None => d.flex_1(),
    }
}

fn empty(theme: &Theme, title: &'static str, hint: &'static str) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .p_12()
        .gap_2()
        .child(
            div()
                .text_lg()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(theme.text))
                .child(title),
        )
        .child(div().text_sm().text_color(rgb(theme.muted)).child(hint))
}

/// The Confirm / Cancel pair that replaces a destructive button.
fn confirm_pair(theme: &Theme, key: &str, label: &'static str, cx: &mut Context<Shell>) -> Div {
    div()
        .flex()
        .gap_1()
        .child(
            Button::new(eid(&["confirm", key]), label)
                .variant(ButtonVariant::Danger)
                .size(ButtonSize::Sm)
                .render(theme)
                .on_click(cx.listener(|s, _, _, cx| s.run_confirmed(cx))),
        )
        .child(
            Button::new(eid(&["cancel", key]), "Cancel")
                .size(ButtonSize::Sm)
                .secondary()
                .render(theme)
                .on_click(cx.listener(|s, _, _, cx| s.cancel_confirm(cx))),
        )
}

// ------------------------------------------------------------------ volumes

/// The Volumes screen: volumes in use first, each with its measured size and
/// the containers that mount it; orphaned ones marked.
pub fn volumes_view(theme: &Theme, infra: &InfraState, cx: &mut Context<Shell>) -> AnyElement {
    let list = &infra.volumes;
    if list.volumes.is_empty() {
        return empty(
            theme,
            "No volumes",
            "Create one here, or run a container with -v name:/path.",
        )
        .into_any_element();
    }
    let mut table = div()
        .id("volumes-table")
        .flex()
        .flex_col()
        .px_6()
        .py_3()
        .overflow_y_scroll()
        .flex_1()
        .child(
            div()
                .flex()
                .gap_3()
                .px_3()
                .pb_2()
                .child(head(theme, Some(240.), "Volume"))
                .child(head(theme, Some(90.), "Size"))
                .child(head(theme, None, "Used by"))
                .child(head(theme, Some(190.), "Actions")),
        );
    for v in &list.volumes {
        let key = v.name.as_str().to_owned();
        let confirming = infra.confirm == Some(PendingConfirm::RemoveVolume(v.name.clone()));
        let mut users = div().flex_1().flex().flex_wrap().gap_1().items_center();
        if v.is_orphaned() {
            users = users.child(Badge::new("unused").warn().subtle().render(theme));
        }
        for u in &v.users {
            let b = Badge::new(u.name.clone()).subtle();
            users = users.child(if u.running { b.ok() } else { b.info() }.render(theme));
        }
        let actions = if confirming {
            confirm_pair(theme, &key, "Confirm remove", cx)
        } else {
            let name = v.name.clone();
            let mut b = Button::new(eid(&["rm-vol", &key]), "Remove")
                .size(ButtonSize::Sm)
                .secondary()
                .disabled(!v.is_orphaned());
            if !v.is_orphaned() {
                b = b.subtle();
            }
            div().child(b.render(theme).on_click(cx.listener(move |s, _, _, cx| {
                s.ask_confirm(PendingConfirm::RemoveVolume(name.clone()), cx)
            })))
        };
        table = table.child(
            div()
                .flex()
                .gap_3()
                .items_center()
                .px_3()
                .py_2()
                .border_t_1()
                .border_color(rgb(theme.border))
                .text_sm()
                .child(
                    div()
                        .w(px(240.))
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(theme.text))
                                .truncate()
                                .child(v.name.short().to_owned()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(theme.faint))
                                .truncate()
                                .child(v.driver.clone()),
                        ),
                )
                .child(
                    div()
                        .w(px(90.))
                        .text_xs()
                        .text_color(rgb(theme.text))
                        .child(v.formatted_size()),
                )
                .child(users)
                .child(div().w(px(190.)).child(actions)),
        );
    }
    table.into_any_element()
}

/// The Volumes header's buttons: Prune (with what it would free) and Create.
pub fn volumes_header_actions(theme: &Theme, infra: &InfraState, cx: &mut Context<Shell>) -> Div {
    let preview = infra.volumes.prune_preview();
    let mut row = div().flex().gap_2().items_center();
    if infra.confirm == Some(PendingConfirm::PruneVolumes) {
        row = row
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(theme.muted))
                    .child(format!("Remove {} unused volumes?", preview.volumes.len())),
            )
            .child(confirm_pair(theme, "prune", "Confirm prune", cx));
    } else {
        let label = if preview.volumes.is_empty() {
            "Prune unused".to_owned()
        } else {
            format!(
                "Prune {} unused ({})",
                preview.volumes.len(),
                kai_domain::bytes::format_size(preview.reclaimable_bytes)
            )
        };
        row = row.child(
            Button::new("prune-volumes", label)
                .size(ButtonSize::Sm)
                .secondary()
                .disabled(preview.volumes.is_empty())
                .render(theme)
                .on_click(
                    cx.listener(|s, _, _, cx| s.ask_confirm(PendingConfirm::PruneVolumes, cx)),
                ),
        );
    }
    row.child(
        Button::new("create-volume", "+ Create Volume")
            .size(ButtonSize::Sm)
            .primary()
            .render(theme)
            .on_click(cx.listener(|s, _, _, cx| s.open_volume_form(cx))),
    )
}

// ----------------------------------------------------------------- networks

fn member_chip(
    theme: &Theme,
    net: &Network,
    m: &kai_domain::NetworkMember,
    cx: &mut Context<Shell>,
) -> Div {
    let (nid, cid, name) = (net.id.clone(), m.container.clone(), m.name.clone());
    let mut chip = div()
        .flex()
        .items_center()
        .gap_2()
        .px_2()
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(rgb(theme.border))
        .bg(rgb(theme.surface))
        .child(status_dot(theme.ok))
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(theme.text))
                .child(m.name.clone()),
        )
        .child(
            div()
                .text_xs()
                .text_color(rgb(theme.muted))
                .child(m.ipv4.clone().unwrap_or_else(|| "no address".into())),
        );
    if !net.is_builtin() || net.name == "bridge" {
        chip = chip.child(
            div()
                .id(eid(&["disconnect", net.id.as_str(), m.container.as_str()]))
                .px_1()
                .cursor_pointer()
                .text_xs()
                .text_color(rgb(theme.faint))
                .hover(|s| s.text_color(rgb(theme.danger)))
                .child("✕")
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.disconnect_container(nid.clone(), cid.clone(), name.clone(), cx)
                })),
        );
    }
    chip
}

/// The Networks screen: one card per network, drawn as its topology — the
/// bridge with its subnet and gateway, and every attached container with its
/// address.
pub fn networks_view(theme: &Theme, infra: &InfraState, cx: &mut Context<Shell>) -> AnyElement {
    if infra.networks.is_empty() {
        return empty(
            theme,
            "No networks",
            "The engine lists its built-in networks once it is running.",
        )
        .into_any_element();
    }
    let mut col = div()
        .id("networks-list")
        .flex()
        .flex_col()
        .gap_3()
        .px_6()
        .py_4()
        .overflow_y_scroll()
        .flex_1();
    for net in &infra.networks {
        let key = net.id.as_str().to_owned();
        let driver = Badge::new(net.driver.label().to_owned()).subtle();
        let mut title = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(theme.text))
                    .child(net.name.clone()),
            )
            .child(
                if net.driver == NetworkDriver::Bridge {
                    driver.accent()
                } else {
                    driver.info()
                }
                .render(theme),
            );
        if net.is_builtin() {
            title = title.child(Badge::new("built-in").subtle().render(theme));
        }
        if net.internal {
            title = title.child(Badge::new("internal").warn().subtle().render(theme));
        }
        let addressing = match (net.subnet, net.gateway) {
            (Some(s), Some(g)) => format!("{s} · gateway {g}"),
            (Some(s), None) => s.to_string(),
            _ => "no addressing".into(),
        };
        let mut actions = div().flex().gap_1();
        if !matches!(net.name.as_str(), "host" | "none") {
            let id = net.id.clone();
            actions = actions.child(
                Button::new(eid(&["connect", &key]), "Connect…")
                    .size(ButtonSize::Sm)
                    .secondary()
                    .render(theme)
                    .on_click(cx.listener(move |s, _, _, cx| s.open_connect(id.clone(), cx))),
            );
        }
        if !net.is_builtin() {
            if infra.confirm == Some(PendingConfirm::RemoveNetwork(net.id.clone())) {
                actions = actions.child(confirm_pair(theme, &key, "Confirm remove", cx));
            } else {
                let id = net.id.clone();
                actions = actions.child(
                    Button::new(eid(&["rm-net", &key]), "Remove")
                        .size(ButtonSize::Sm)
                        .secondary()
                        .disabled(!net.members.is_empty())
                        .render(theme)
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.ask_confirm(PendingConfirm::RemoveNetwork(id.clone()), cx)
                        })),
                );
            }
        }
        // Topology: the bridge node, a rail, and the members hanging off it.
        let bridge_node = div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .w(px(150.))
            .px_3()
            .py_2()
            .rounded_lg()
            .border_1()
            .border_color(rgb(theme.accent))
            .bg(Theme::tint(theme.accent, 0x14))
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(theme.text))
                    .child(net.driver.label().to_owned()),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(theme.muted))
                    .child(net.gateway.map_or_else(|| "—".into(), |g| g.to_string())),
            );
        let mut members = div().flex().flex_wrap().gap_2().flex_1();
        if net.members.is_empty() {
            members = members.child(
                div()
                    .text_xs()
                    .text_color(rgb(theme.faint))
                    .child("No containers attached"),
            );
        }
        for m in &net.members {
            members = members.child(member_chip(theme, net, m, cx));
        }
        let topology = div()
            .flex()
            .items_center()
            .gap_3()
            .child(bridge_node)
            .child(div().w(px(24.)).h(px(2.)).bg(rgb(theme.border)))
            .child(members);
        col = col.child(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .p_4()
                .rounded_lg()
                .border_1()
                .border_color(rgb(theme.border))
                .bg(rgb(theme.surface))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .items_center()
                        .child(
                            div().flex().flex_col().gap_1().child(title).child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(theme.muted))
                                    .child(addressing),
                            ),
                        )
                        .child(actions),
                )
                .child(topology),
        );
    }
    col.into_any_element()
}

// ------------------------------------------------------------------ dialogs

fn form_fields(theme: &Theme, form: &FormState, prefix: &str, cx: &mut Context<Shell>) -> Div {
    let mut col = div().flex().flex_col().gap_3();
    for (i, f) in form.fields.iter().enumerate() {
        let focused = form.focused == i;
        col = col.child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(theme.muted))
                        .child(f.label),
                )
                .child(
                    TextInput::new(eid(&[prefix, f.label]), f.placeholder)
                        .value(f.value.clone())
                        .focused(focused)
                        .selected_all(focused && form.selected_all)
                        .render(theme)
                        .on_click(cx.listener(move |s, _, _, cx| s.focus_form_field(i, cx))),
                ),
        );
    }
    if let Some(err) = &form.error {
        col = col.child(
            div()
                .text_xs()
                .text_color(rgb(theme.danger))
                .child(err.clone()),
        );
    }
    col
}

fn dialog_footer(
    theme: &Theme,
    prefix: &str,
    label: &'static str,
    cx: &mut Context<Shell>,
    submit: fn(&mut Shell, &mut Context<Shell>),
) -> [AnyElement; 2] {
    [
        Button::new(eid(&[prefix, "cancel"]), "Cancel")
            .size(ButtonSize::Sm)
            .secondary()
            .render(theme)
            .on_click(cx.listener(|s, _, _, cx| s.close_infra_dialogs(cx)))
            .into_any_element(),
        Button::new(eid(&[prefix, "submit"]), label)
            .size(ButtonSize::Sm)
            .primary()
            .render(theme)
            .on_click(cx.listener(move |s, _, _, cx| submit(s, cx)))
            .into_any_element(),
    ]
}

pub fn volume_dialog(theme: &Theme, form: &FormState, cx: &mut Context<Shell>) -> AnyElement {
    let [cancel, create] = dialog_footer(
        theme,
        "volume",
        "Create Volume",
        cx,
        Shell::submit_volume_form,
    );
    Modal::new("volume-dialog", "Create Volume")
        .subtitle("A local volume: its data outlives the containers that mount it.")
        .child(form_fields(theme, form, "volume", cx))
        .footer_action(cancel)
        .footer_action(create)
        .render(theme)
        .into_any_element()
}

pub fn network_dialog(theme: &Theme, form: &FormState, cx: &mut Context<Shell>) -> AnyElement {
    let [cancel, create] = dialog_footer(
        theme,
        "network",
        "Create Network",
        cx,
        Shell::submit_network_form,
    );
    let internal = form.toggle;
    Modal::new("network-dialog", "Create Network")
        .subtitle("A bridge network. Containers on it find each other by name.")
        .child(form_fields(theme, form, "network", cx))
        .child(
            div()
                .id("network-internal")
                .flex()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .child(
                    div()
                        .size(px(14.))
                        .rounded_sm()
                        .border_1()
                        .border_color(rgb(if internal { theme.accent } else { theme.border }))
                        .bg(rgb(if internal {
                            theme.accent
                        } else {
                            theme.surface
                        })),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(theme.text))
                        .child("Internal: no route out of this network"),
                )
                .on_click(cx.listener(|s, _, _, cx| s.toggle_network_internal(cx))),
        )
        .footer_action(cancel)
        .footer_action(create)
        .render(theme)
        .into_any_element()
}

pub fn connect_dialog(
    theme: &Theme,
    net: &Network,
    containers: &[Container],
    cx: &mut Context<Shell>,
) -> AnyElement {
    let candidates = connectable(containers, net);
    let mut list = div().flex().flex_col().gap_1();
    if candidates.is_empty() {
        list = list.child(
            div()
                .text_sm()
                .text_color(rgb(theme.muted))
                .child("Every container is already on this network."),
        );
    }
    for c in candidates {
        let (nid, cid, name) = (net.id.clone(), c.id.clone(), c.name.clone());
        let running = c.state == ContainerState::Running;
        list = list.child(
            div()
                .id(eid(&["join", net.id.as_str(), c.id.as_str()]))
                .flex()
                .items_center()
                .justify_between()
                .px_3()
                .py_2()
                .rounded_md()
                .cursor_pointer()
                .hover(|s| s.bg(rgb(theme.surface_hover)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(status_dot(if running { theme.ok } else { theme.muted }))
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(theme.text))
                                .child(c.name.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(theme.faint))
                                .child(c.image.clone()),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(theme.accent))
                        .child("Connect"),
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.connect_container(nid.clone(), cid.clone(), name.clone(), cx)
                })),
        );
    }
    Modal::new(
        "connect-dialog",
        format!("Connect a container to {}", net.name),
    )
    .subtitle("Running containers join at once, without a restart.")
    .child(list)
    .footer_action(
        Button::new("connect-close", "Close")
            .size(ButtonSize::Sm)
            .secondary()
            .render(theme)
            .on_click(cx.listener(|s, _, _, cx| s.close_infra_dialogs(cx))),
    )
    .render(theme)
    .into_any_element()
}

pub fn port_conflict_dialog(
    theme: &Theme,
    state: &PortConflictState,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let mut rows = div().flex().flex_col().gap_2();
    for c in &state.conflicts {
        rows = rows.child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .p_3()
                .rounded_md()
                .border_1()
                .border_color(rgb(theme.warn))
                .bg(Theme::tint(theme.warn, 0x14))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(theme.text))
                        .child(format!(
                            "Host port {} → container port {}",
                            c.host_port, c.container_port
                        )),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(theme.muted))
                        .child(c.describe()),
                ),
        );
    }
    let mut modal = Modal::new("port-conflict-dialog", "Ports already in use")
        .subtitle("These host ports are taken. The container would fail to start with them.")
        .width(520.)
        .child(rows)
        .footer_action(
            Button::new("conflict-back", "Back to edit")
                .size(ButtonSize::Sm)
                .secondary()
                .render(theme)
                .on_click(cx.listener(|s, _, _, cx| s.dismiss_port_conflict(cx))),
        );
    if state.can_remap() {
        modal = modal.footer_action(
            Button::new("conflict-remap", "Use free ports and create")
                .size(ButtonSize::Sm)
                .primary()
                .render(theme)
                .on_click(cx.listener(|s, _, _, cx| s.accept_port_remap(cx))),
        );
    }
    modal.render(theme).into_any_element()
}
