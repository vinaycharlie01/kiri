//! The volume, network and connect dialogs, and the in-place Confirm /
//! Cancel pair the infrastructure screens share.

use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, Dialog, Field, Kit, Switch, TextInput};

use crate::app::Kai;
use crate::infra::{InfraDialog, Pending, connectable};

/// The action button, or Confirm / Cancel when `pending` is what awaits.
pub fn guarded(s: &Kai, k: &Kit, key: &str, label: &str, pending: Pending, enabled: bool) -> El {
    if s.pending.as_ref() == Some(&pending) {
        return row()
            .gap(6.0)
            .child(
                Button::new(format!("Confirm {}", label.to_lowercase()))
                    .variant(ButtonVariant::Danger)
                    .on_press(|s: &mut Kai| s.confirm_pending())
                    .build(k)
                    .key(format!("{key}-confirm")),
            )
            .child(
                Button::new("Cancel")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|s: &mut Kai| s.cancel_pending())
                    .build(k)
                    .key(format!("{key}-cancel")),
            );
    }
    Button::new(label.to_owned())
        .variant(ButtonVariant::Ghost)
        .disabled(!enabled)
        .on_press(move |s: &mut Kai| s.ask(pending.clone()))
        .build(k)
        .key(key.to_owned())
}

pub fn build(s: &Kai, k: &Kit, layer: &mut Vec<El>) {
    let busy = s.infra_running > 0;
    let error = |e: &Option<String>| {
        e.as_ref().map(|e| {
            text(e.clone())
                .key("infra-error")
                .font(k.ty.small)
                .color(k.c.danger.fg)
                .wrap()
                .w_full()
        })
    };
    let input = |key: &str,
                 label: &str,
                 placeholder: &str,
                 edit: &rune::TextEdit,
                 access: fn(&mut Kai) -> &mut rune::TextEdit| {
        Field::new()
            .label(label.to_owned())
            .control(
                TextInput::new(edit)
                    .label(label.to_owned())
                    .placeholder(placeholder.to_owned())
                    .width(None)
                    .on_edit(access)
                    .on_submit(|s: &mut Kai, _| s.submit_infra())
                    .build(k)
                    .key(key.to_owned()),
            )
            .build(k)
    };
    let actions = |submit: &str| {
        row()
            .w_full()
            .gap(8.0)
            .justify_end()
            .child(
                Button::new("Cancel")
                    .on_press(|s: &mut Kai| s.close_infra())
                    .build(k)
                    .key("infra-cancel"),
            )
            .child(
                Button::new(submit.to_owned())
                    .variant(ButtonVariant::Contrast)
                    .disabled(busy)
                    .on_press(|s: &mut Kai| s.submit_infra())
                    .build(k)
                    .key("infra-submit"),
            )
    };
    let (key, title, description, body) = match &s.dialog {
        InfraDialog::Closed => return,
        InfraDialog::Volume { error: e } => {
            let mut body = col().w_full().padding(20.0).gap(12.0).child(input(
                "volume-name",
                "Name (optional)",
                "pg-data",
                &s.forms.volume_name,
                |s| &mut s.forms.volume_name,
            ));
            if let Some(e) = error(e) {
                body = body.child(e);
            }
            (
                "volume",
                "New volume".to_owned(),
                "Named storage that outlives its containers.",
                body.child(actions("Create")),
            )
        }
        InfraDialog::Network { error: e } => {
            let mut body = col()
                .w_full()
                .padding(20.0)
                .gap(12.0)
                .child(input(
                    "network-name",
                    "Name",
                    "app-net",
                    &s.forms.network_name,
                    |s| &mut s.forms.network_name,
                ))
                .child(
                    row()
                        .w_full()
                        .gap(12.0)
                        .child(
                            input(
                                "network-subnet",
                                "Subnet (optional)",
                                "172.28.0.0/16",
                                &s.forms.subnet,
                                |s| &mut s.forms.subnet,
                            )
                            .grow(1.0),
                        )
                        .child(
                            input(
                                "network-gateway",
                                "Gateway (optional)",
                                "172.28.0.1",
                                &s.forms.gateway,
                                |s| &mut s.forms.gateway,
                            )
                            .grow(1.0),
                        ),
                )
                .child(
                    Switch::new(s.forms.internal)
                        .label("Internal: no route out, containers reach only each other")
                        .on_toggle(|s: &mut Kai| s.toggle_internal())
                        .build(k)
                        .key("network-internal"),
                );
            if let Some(e) = error(e) {
                body = body.child(e);
            }
            (
                "network",
                "New network".to_owned(),
                "A bridge network the engine creates.",
                body.child(actions("Create")),
            )
        }
        InfraDialog::Tag { image, error: e } => {
            let mut body = col().w_full().padding(20.0).gap(12.0).child(input(
                "tag-name",
                "New name",
                "my-app:1.0",
                &s.forms.tag,
                |s| &mut s.forms.tag,
            ));
            if let Some(e) = error(e) {
                body = body.child(e);
            }
            (
                "tag",
                format!("Name {image}"),
                "Another name for the same image. A name already on another image is refused.",
                body.child(actions("Add name")),
            )
        }
        InfraDialog::Connect { network, error: e } => {
            let Some(net) = s.networks.iter().find(|n| &n.id == network) else {
                return;
            };
            let mut body = col().w_full().padding(20.0).gap(8.0);
            let choices = connectable(&s.list.containers, net);
            if choices.is_empty() {
                body = body.child(
                    text("Every container is on this network already.")
                        .font(k.ty.small)
                        .color(k.c.text_muted),
                );
            }
            for (i, c) in choices.into_iter().enumerate() {
                let (id, name) = (c.id.clone(), c.name.clone());
                body = body.child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .center_y()
                        .child(
                            text(c.name.clone())
                                .font(k.ty.ui_medium)
                                .color(k.c.text_base)
                                .grow(1.0),
                        )
                        .child(
                            text(c.state.label().to_owned())
                                .font(k.ty.small)
                                .color(k.c.text_muted),
                        )
                        .child(
                            Button::new("Connect")
                                .disabled(busy)
                                .on_press(move |s: &mut Kai| s.connect(id.clone(), name.clone()))
                                .build(k)
                                .key(format!("connect-{i}")),
                        ),
                );
            }
            if let Some(e) = error(e) {
                body = body.child(e);
            }
            (
                "connect",
                format!("Connect to {}", net.name),
                "It joins without a restart; a stopped one gets its address when it starts.",
                body,
            )
        }
    };
    Dialog::new(key, title)
        .description(description)
        .open(true)
        .width(520.0)
        .fit()
        .on_close(|s: &mut Kai| s.close_infra())
        .child(body)
        .build(k, layer);
}
