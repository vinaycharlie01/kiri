//! Recent activity card for Overview dashboard.

use std::time::SystemTime;

use gpui::prelude::*;
use gpui::{Div, FontWeight, div, px, rgb};
use kai_application::ActivityFeed;
use kai_domain::DomainEvent;

use crate::components::Card;
use crate::theme::Theme;

fn ago(at: SystemTime) -> String {
    let s = SystemTime::now()
        .duration_since(at)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    match s {
        0..60 => format!("{s}s ago"),
        60..3600 => format!("{}m ago", s / 60),
        _ => format!("{}h ago", s / 3600),
    }
}

pub fn render_recent_activity(theme: &Theme, activity_feed: &ActivityFeed) -> Div {
    let recent = activity_feed.recent(8);
    let mut card = Card::with_title("Recent Activity");

    if recent.is_empty() {
        card =
            card.child(
                div()
                    .p_6()
                    .text_center()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(theme.muted))
                            .child("No activity recorded yet"),
                    )
                    .child(div().text_xs().text_color(rgb(theme.faint)).child(
                        "Operations on containers and engine events show here in real-time.",
                    )),
            );
        return card.render(theme);
    }

    let mut list = div().flex().flex_col().gap(px(6.));

    for e in recent {
        let (icon, icon_col) = match &e {
            DomainEvent::ContainerActionPerformed { action, .. } => match action {
                kai_domain::ContainerAction::Start | kai_domain::ContainerAction::Unpause => {
                    ("▶", theme.ok)
                }
                kai_domain::ContainerAction::Stop => ("■", theme.muted),
                kai_domain::ContainerAction::Restart => ("↻", theme.info),
                kai_domain::ContainerAction::Pause => ("⏸", theme.warn),
                kai_domain::ContainerAction::Kill | kai_domain::ContainerAction::Remove => {
                    ("✕", theme.danger)
                }
            },
            DomainEvent::ContainerActionFailed { .. }
            | DomainEvent::ResourceChangeFailed { .. } => ("⚠", theme.danger),
            DomainEvent::ResourceChanged { change, .. }
                if change.starts_with("removed") || change.starts_with("pruned") =>
            {
                ("✕", theme.muted)
            }
            DomainEvent::ResourceChanged { .. } => ("＋", theme.info),
        };

        let row = div()
            .flex()
            .justify_between()
            .items_center()
            .px_2()
            .py(px(4.))
            .rounded_md()
            .hover(|s| s.bg(rgb(theme.surface_hover)))
            .text_xs()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_1()
                    .min_w(px(0.))
                    .child(
                        div()
                            .text_color(rgb(icon_col))
                            .font_weight(FontWeight::BOLD)
                            .child(icon),
                    )
                    .child(
                        div()
                            .text_color(rgb(theme.text))
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .child(e.summary()),
                    ),
            )
            .child(
                div()
                    .text_color(rgb(theme.faint))
                    .text_size(px(11.))
                    .child(ago(e.at())),
            );

        list = list.child(row);
    }

    card.child(list).render(theme)
}
