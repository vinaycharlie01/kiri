//! The Images screen: every image in the engine's cache, with Run (the
//! Create dialog, prefilled) and Remove (asked twice; refused while a
//! container uses the image).

use std::borrow::Cow;
use std::rc::Rc;

use kai_domain::ImageRef;
use kai_domain::bytes::format_size;
use rune::{Align, El, col, row, text};
use rune_kit::{Button, Cell, Kit, Table, TableColumn};

use crate::app::Kai;
use crate::infra::{InfraDialog, Pending};
use crate::infra_dialogs::guarded;
use crate::shell::count_of;

pub fn view(s: &Kai, k: &Kit) -> El {
    let total: u64 = s.images.iter().map(|i| i.size_bytes).sum();
    let header = row().key("images-header").w_full().px(20.0).py(12.0).child(
        text(format!(
            "{} · {}",
            count_of(s.images.len(), "image"),
            format_size(total)
        ))
        .font(k.ty.small)
        .color(k.c.text_muted),
    );
    let body = if s.images.is_empty() {
        col().key("images-empty").w_full().grow(1.0).center().child(
            text(if s.is_connected() {
                "No images yet. Creating a container pulls its image."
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
        .key("images")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(header)
        .child(body)
}

fn table(s: &Kai, k: &Kit) -> El {
    let kit = Rc::new(k.clone());
    Table::new(
        |s: &Kai| &s.images_table,
        |s: &mut Kai| &mut s.images_table,
        |s: &Kai| s.images.len(),
        |s: &Kai, i| Cow::Owned(s.images[i].id.clone()),
    )
    .name("Images")
    .column(
        TableColumn::new("repository", "Repository")
            .flex(1.0)
            .min(160.0),
    )
    .column(TableColumn::new("tag", "Tag").width(120.0))
    .column(TableColumn::new("id", "ID").width(120.0))
    .column(
        TableColumn::new("size", "Size")
            .width(96.0)
            .align(Align::End),
    )
    .column(
        TableColumn::new("actions", "")
            .width(320.0)
            .align(Align::End)
            .resizable(false),
    )
    .cell(move |s: &Kai, i, col| {
        let k = &*kit;
        let Some(img) = s.images.get(i) else {
            return Cell::text("");
        };
        match col {
            "repository" => Cell::text(img.repository.clone()),
            "tag" => Cell::text(img.tag.clone()).muted(),
            "id" => Cell::text(img.short_id().to_owned()).mono().muted(),
            "size" => Cell::text(img.formatted_size()).muted(),
            _ => Cell::el(actions(s, i, k)),
        }
    })
    .zebra(true)
    .build(s, k)
    .grow(1.0)
    .min_h(0.0)
}

fn actions(s: &Kai, i: usize, k: &Kit) -> El {
    let img = &s.images[i];
    // An untagged (`<none>`) image is removed by ID and cannot be run by name.
    let dangling = img.repository == "<none>";
    let target = if dangling {
        img.id.clone()
    } else {
        img.reference()
    };
    let mut bar = row().gap(6.0).center_y();
    let run_ref = target.clone();
    bar = bar.child(
        Button::new("Run")
            .disabled(dangling || !s.is_connected())
            .on_press(move |s: &mut Kai| s.run_image(&run_ref))
            .build(k)
            .key(format!("image-{i}-run")),
    );
    match ImageRef::new(target) {
        Ok(r) => bar
            .child({
                // An untagged image gets its first name this way.
                let image = r.clone();
                Button::new(if dangling { "Name" } else { "Tag" })
                    .disabled(!s.is_connected())
                    .on_press(move |s: &mut Kai| {
                        s.open_infra(InfraDialog::Tag {
                            image: image.clone(),
                            error: None,
                        })
                    })
                    .build(k)
                    .key(format!("image-{i}-tag"))
            })
            .child(guarded(
                s,
                k,
                &format!("image-{i}-remove"),
                "Remove",
                Pending::RemoveImage(r),
                s.is_connected(),
            )),
        Err(_) => bar,
    }
}
