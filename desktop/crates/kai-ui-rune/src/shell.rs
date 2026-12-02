//! The window: a `rune-kit` split view with the sidebar, a toolbar for the
//! section, the section's screen, and notices in the corner.

use kai_application::EngineStatus;
use rune::tok::type_;
use rune::{Cx, El, col, row, text};
use rune_kit::{
    Badge, BadgeVariant, Button, ButtonVariant, Kit, Sidebar, SidebarRow, SidebarSection,
    SplitView, Toast, ToastRegion, Toolbar,
};

use crate::app::Kai;
use crate::model::{NAV, NavItem, Section};
use crate::{
    containers, create_view, images, infra_dialogs, inspector, networks, overview, volumes,
};

/// `AppSpec::view`.
pub fn view(s: &Kai, cx: &mut Cx<Kai>) -> El {
    let k = s.kit(cx.system_dark());
    let mut layer = Vec::new();
    let main = col()
        .key("main")
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(k.c.bg_base)
        .child(screen(s, k, &mut layer));
    let mut split = SplitView::new(main)
        .sidebar(&s.sidebar, |s: &mut Kai| &mut s.sidebar, sidebar(s, k))
        .toolbar(toolbar(s, k));
    if s.section == Section::Containers && s.inspector.is_open() {
        split = split.inspector(
            &s.inspector_pane,
            |s: &mut Kai| &mut s.inspector_pane,
            inspector::view(s, k),
        );
    }
    let shell = split.build(k);
    create_view::build(s, k, &mut layer);
    infra_dialogs::build(s, k, &mut layer);
    if !s.notices.is_empty() {
        layer.push(notices(s, k));
    }
    rune_kit::root(shell, layer)
}

fn screen(s: &Kai, k: &Kit, layer: &mut Vec<El>) -> El {
    match s.section {
        Section::Overview => overview::view(s, k),
        Section::Containers => containers::view(s, k, layer),
        Section::Images => images::view(s, k),
        Section::Volumes => volumes::view(s, k),
        Section::Networks => networks::view(s, k),
        other => moving(other, k),
    }
}

/// Sections whose Rune screen is not built yet say so, and where it is.
fn moving(section: Section, k: &Kit) -> El {
    col()
        .key("moving")
        .w_full()
        .h_full()
        .center()
        .gap(6.0)
        .child(
            text(section.title())
                .font(k.ty.body_medium)
                .color(k.c.text_base),
        )
        .child(
            text("This screen is moving to Rune; it is still in the GPUI build of Kai.")
                .font(k.ty.small)
                .color(k.c.text_muted),
        )
}

pub(crate) fn sidebar(s: &Kai, k: &Kit) -> El {
    let mut bar = Sidebar::new().label("Kai");
    for (i, (group, items)) in NAV.iter().enumerate() {
        let rows = items.iter().map(|item| nav_row(s, *item, k));
        let title = if group.is_empty() { "Kai" } else { group };
        bar = bar.section(
            SidebarSection::new(title)
                .key(format!("nav-group-{i}"))
                .rows(rows),
        );
    }
    bar.build(k)
}

fn nav_row(s: &Kai, item: NavItem, k: &Kit) -> El {
    match item {
        NavItem::Live(section) => {
            let mut row = SidebarRow::new(section.title())
                .selected(s.section == section)
                .on_select(move |s: &mut Kai, _| s.show(section));
            if let Some(n) = count(s, section) {
                row = row.badge(n.to_string());
            }
            row.build(k).key(nav_key(section))
        }
        // A roadmap entry: shown with its phase, never a screen.
        NavItem::Planned { label, phase } => SidebarRow::new(label)
            .detail(format!("Phase {phase}"))
            .build(k)
            .key(format!(
                "nav-planned-{}",
                label.to_lowercase().replace(' ', "-")
            ))
            .opacity(0.55)
            .inert(),
    }
}

fn count(s: &Kai, section: Section) -> Option<usize> {
    match section {
        Section::Containers => Some(s.list.containers.len()),
        Section::Images => Some(s.images.len()),
        Section::Volumes => Some(s.volumes.volumes.len()),
        Section::Networks => Some(s.networks.len()),
        _ => None,
    }
    .filter(|_| s.is_connected())
}

pub fn nav_key(section: Section) -> String {
    format!("nav-{}", section.title().to_lowercase())
}

fn toolbar(s: &Kai, k: &Kit) -> Toolbar {
    let status = match &s.status {
        None => Badge::new("Connecting…").variant(BadgeVariant::Subtle),
        Some(EngineStatus::Connected(info)) => {
            let version = if info.engine_version.is_empty() {
                "connected".to_owned()
            } else {
                format!("Kiri {}", info.engine_version)
            };
            Badge::new(version).variant(BadgeVariant::Accent)
        }
        Some(EngineStatus::Unreachable(_)) => {
            Badge::new("Engine offline").variant(BadgeVariant::Neutral)
        }
    };
    let refresh = Button::new(if s.is_loading() {
        "Refreshing…"
    } else {
        "Refresh"
    })
    .variant(ButtonVariant::Ghost)
    .shortcut("⌘R")
    .disabled(s.is_loading())
    .on_press(|s: &mut Kai| s.refresh())
    .build(k)
    .key("refresh");
    Toolbar::new().title(s.section.title()).trailing(
        row()
            .gap(8.0)
            .center_y()
            .child(status.build(k).key("engine-status"))
            .child(refresh),
    )
}

fn notices(s: &Kai, k: &Kit) -> El {
    let mut region = ToastRegion::new();
    for n in &s.notices {
        let id = n.id;
        let title = if n.failed {
            "Something went wrong"
        } else {
            "Done"
        };
        let mut toast = Toast::new(format!("notice-{id}"), title)
            .description(n.text.clone())
            .on_close(move |s: &mut Kai| s.dismiss(id));
        if n.failed {
            toast = toast.closable();
        }
        region = region.toast(toast.build(k));
    }
    region.build(k)
}

/// "1 volume", "2 volumes".
pub(crate) fn count_of(n: usize, noun: &str) -> String {
    if n == 1 {
        format!("1 {noun}")
    } else {
        format!("{n} {noun}s")
    }
}

/// A heading for a block of a screen.
pub(crate) fn heading(label: &str, k: &Kit) -> El {
    text(label).font(type_::LABEL).color(k.c.text_muted)
}
