//! Images view: local container image cache, pull dialog, and run shortcuts.

use gpui::prelude::*;
use gpui::{AnyElement, Context, ElementId, FontWeight, SharedString, div, px, rgb};
use kai_domain::ContainerImage;

use crate::components::{Badge, Button, ButtonSize};
use crate::theme::Theme;

#[allow(clippy::too_many_arguments)] // one callback per row action, like the other views
pub fn render_images_view<V: 'static>(
    theme: &Theme,
    images: &[ContainerImage],
    confirming: Option<&str>,
    cx: &mut Context<V>,
    on_run_image: impl Fn(&mut V, &str, &mut Context<V>) + 'static + Copy,
    on_delete_image: impl Fn(&mut V, &str, &mut Context<V>) + 'static + Copy,
    on_open_pull_modal: impl Fn(&mut V, &mut Context<V>) + 'static + Copy,
    on_confirm: impl Fn(&mut V, &mut Context<V>) + 'static + Copy,
    on_cancel: impl Fn(&mut V, &mut Context<V>) + 'static + Copy,
) -> AnyElement {
    if images.is_empty() {
        return div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .p_12()
            .gap_4()
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(theme.text))
                    .child("No Container Images Cached"),
            )
            .child(div().text_sm().text_color(rgb(theme.muted)).child(
                "Pull images from Docker Hub or create a container to populate local storage.",
            ))
            .child(
                Button::new("pull-empty-btn", "+ Pull Image")
                    .primary()
                    .render(theme)
                    .on_click(cx.listener(move |view, _, _, cx| on_open_pull_modal(view, cx))),
            )
            .into_any_element();
    }

    let head = |w: Option<f32>, t: &'static str| {
        let d = div()
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(theme.faint))
            .child(t.to_uppercase());
        match w {
            Some(w) => d.w(px(w)),
            None => d.flex_1(),
        }
    };

    let mut table = div()
        .id("images-table")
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
                .child(head(Some(220.), "Repository"))
                .child(head(Some(140.), "Tag"))
                .child(head(Some(140.), "Image ID"))
                .child(head(Some(120.), "Size"))
                .child(head(None, "Actions")),
        );

    for img in images {
        let dangling = img.repository == "<none>";
        let run_target = img.reference();
        // What is removed: the tag (other tags of the image stay), or the
        // image by ID when it has no tag.
        let del_id = if dangling {
            img.id.clone()
        } else {
            img.reference()
        };
        let is_confirming = confirming == Some(del_id.as_str());

        let row = div()
            .flex()
            .gap_3()
            .items_center()
            .px_3()
            .py_2()
            .border_t_1()
            .border_color(rgb(theme.border))
            .hover(|s| s.bg(rgb(theme.surface_hover)))
            .text_sm()
            .child(
                div()
                    .w(px(220.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(theme.text))
                    .truncate()
                    .child(img.repository.clone()),
            )
            .child(
                div()
                    .w(px(140.))
                    .child(Badge::new(img.tag.clone()).info().subtle().render(theme)),
            )
            .child(
                div()
                    .w(px(140.))
                    .font_family(".AppleSystemUIFontMonospaced")
                    .text_xs()
                    .text_color(rgb(theme.muted))
                    .child(img.short_id().to_string()),
            )
            .child(
                div()
                    .w(px(120.))
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(theme.text))
                    .child(img.formatted_size()),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new(
                            ElementId::Name(SharedString::from(format!(
                                "run-img-{}",
                                img.reference()
                            ))),
                            "Run Container",
                        )
                        .size(ButtonSize::Sm)
                        .primary()
                        .disabled(dangling)
                        .render(theme)
                        .on_click(cx.listener({
                            let target = run_target.clone();
                            move |view, _, _, cx| {
                                if !dangling {
                                    on_run_image(view, &target, cx)
                                }
                            }
                        })),
                    )
                    .children(if is_confirming {
                        vec![
                            Button::new(
                                ElementId::Name(SharedString::from(format!(
                                    "confirm-img-{del_id}"
                                ))),
                                "Confirm remove",
                            )
                            .size(ButtonSize::Sm)
                            .danger()
                            .render(theme)
                            .on_click(cx.listener(move |view, _, _, cx| on_confirm(view, cx)))
                            .into_any_element(),
                            Button::new(
                                ElementId::Name(SharedString::from(format!("cancel-img-{del_id}"))),
                                "Cancel",
                            )
                            .size(ButtonSize::Sm)
                            .secondary()
                            .render(theme)
                            .on_click(cx.listener(move |view, _, _, cx| on_cancel(view, cx)))
                            .into_any_element(),
                        ]
                    } else {
                        vec![
                            Button::new(
                                ElementId::Name(SharedString::from(format!("del-img-{del_id}"))),
                                "Remove",
                            )
                            .size(ButtonSize::Sm)
                            .secondary()
                            .render(theme)
                            .on_click(cx.listener({
                                let id = del_id.clone();
                                move |view, _, _, cx| on_delete_image(view, &id, cx)
                            }))
                            .into_any_element(),
                        ]
                    }),
            );

        table = table.child(row);
    }

    table.into_any_element()
}
