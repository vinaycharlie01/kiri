//! The Create Container dialog and its port-conflict step, on `rune-kit`'s
//! `Dialog`, `Field`, `TextInput`, `TextArea` and `Switch`.

use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, Dialog, Field, Kit, Switch, TextArea, TextInput};

use crate::app::Kai;
use crate::create::{Create, Preset};

pub fn build(s: &Kai, k: &Kit, layer: &mut Vec<El>) {
    match &s.create {
        Create::Closed => {}
        Create::Conflict { conflicts, .. } => {
            let mut body = col().w_full().padding(20.0).gap(10.0);
            for (i, c) in conflicts.iter().enumerate() {
                body = body.child(
                    text(c.describe())
                        .key(format!("conflict-{i}"))
                        .font(k.ty.body)
                        .color(k.c.text_base)
                        .wrap()
                        .w_full(),
                );
            }
            let remap = Button::new("Use free ports")
                .variant(ButtonVariant::Contrast)
                .disabled(!s.create.can_remap())
                .on_press(|s: &mut Kai| s.remap_ports())
                .build(k)
                .key("conflict-remap");
            let back = Button::new("Back")
                .on_press(|s: &mut Kai| s.back_to_form())
                .build(k)
                .key("conflict-back");
            body = body.child(
                row()
                    .w_full()
                    .gap(8.0)
                    .justify_end()
                    .child(back)
                    .child(remap),
            );
            Dialog::new("port-conflict", "Ports already in use")
                .description("Another program on this machine listens on these ports.")
                .open(true)
                .fit()
                .on_close(|s: &mut Kai| s.back_to_form())
                .child(body)
                .build(k, layer);
        }
        flow => form(s, flow, k, layer),
    }
}

fn form(s: &Kai, flow: &Create, k: &Kit, layer: &mut Vec<El>) {
    let f = &s.create_form;
    let busy = flow.is_busy();
    let presets = Preset::ALL.iter().fold(row().gap(6.0), |r, p| {
        let p = *p;
        r.child(
            Button::new(p.label())
                .variant(if f.preset == Some(p) {
                    ButtonVariant::Outline
                } else {
                    ButtonVariant::Ghost
                })
                .on_press(move |s: &mut Kai| s.create_form.apply(p))
                .build(k)
                .key(format!("preset-{}", p.label().to_lowercase())),
        )
    });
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
                    .disabled(busy)
                    .on_edit(access)
                    .on_submit(|s: &mut Kai, _| s.submit_create())
                    .build(k)
                    .key(key.to_owned()),
            )
            .build(k)
            .grow(1.0)
    };
    let error = match flow {
        Create::Editing { error: Some(e) } => Some(
            text(e.clone())
                .key("create-error")
                .font(k.ty.small)
                .color(k.c.danger.fg)
                .wrap()
                .w_full(),
        ),
        _ => None,
    };
    let status = match flow {
        Create::Checking { .. } => "Checking ports…",
        Create::Creating { .. } => "Creating…",
        _ => "",
    };
    let submit = Button::new(if busy { status } else { "Create" })
        .variant(ButtonVariant::Contrast)
        .disabled(busy)
        .on_press(|s: &mut Kai| s.submit_create())
        .build(k)
        .key("create-submit");
    let cancel = Button::new("Cancel")
        .disabled(busy)
        .on_press(|s: &mut Kai| s.close_create())
        .build(k)
        .key("create-cancel");
    let mut body = col()
        .w_full()
        .padding(20.0)
        .gap(12.0)
        .child(presets)
        .child(input(
            "create-image",
            "Image",
            "nginx:latest",
            &f.image,
            |s| &mut s.create_form.image,
        ))
        .child(input(
            "create-name",
            "Name (optional)",
            "web",
            &f.name,
            |s| &mut s.create_form.name,
        ))
        .child(
            row()
                .w_full()
                .gap(12.0)
                .child(input(
                    "create-host-port",
                    "Host port",
                    "8080",
                    &f.host_port,
                    |s| &mut s.create_form.host_port,
                ))
                .child(input(
                    "create-container-port",
                    "Container port",
                    "80",
                    &f.container_port,
                    |s| &mut s.create_form.container_port,
                )),
        )
        .child(
            Field::new()
                .label("Environment")
                .suffix("KEY=value, one per line")
                .control(
                    TextArea::new(&f.env)
                        .label("Environment")
                        .placeholder("NODE_ENV=production")
                        .width(None)
                        .disabled(busy)
                        .on_edit(|s: &mut Kai| &mut s.create_form.env)
                        .build(k)
                        .key("create-env"),
                )
                .build(k),
        )
        .child(
            Switch::new(f.init)
                .label("Run an init process (reaps zombies, forwards signals)")
                .on_toggle(|s: &mut Kai| s.create_form.init = !s.create_form.init)
                .build(k)
                .key("create-init"),
        );
    if let Some(e) = error {
        body = body.child(e);
    }
    body = body.child(
        row()
            .w_full()
            .gap(8.0)
            .justify_end()
            .child(cancel)
            .child(submit),
    );
    Dialog::new("create", "New container")
        .description("Run an image as a new container.")
        .open(true)
        .width(560.0)
        .fit()
        .close_disabled(busy)
        .on_close(|s: &mut Kai| s.close_create())
        .child(
            col()
                .w_full()
                .shrink()
                .min_h(0.0)
                .scroll(Default::default())
                .child(body),
        )
        .build(k, layer);
}
