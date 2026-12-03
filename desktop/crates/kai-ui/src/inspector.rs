//! The container inspector: a pane beside the table with what the engine
//! knows about the selected container, in tabs.

use kai_domain::{ContainerDetails, ContainerId};
use rune::machine::Attempt;
use rune::{El, ScrollSpec, col, row, text};
use rune_kit::{Badge, BadgeVariant, Kit, SegmentedControl};

use crate::app::Kai;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Overview,
    Logs,
    Edit,
    /// Environment, ports and mounts: what was fixed at creation.
    Config,
    Raw,
}

impl Tab {
    pub const ALL: [Tab; 5] = [
        Self::Overview,
        Self::Logs,
        Self::Edit,
        Self::Config,
        Self::Raw,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Overview => "Info",
            Self::Logs => "Logs",
            Self::Edit => "Edit",
            Self::Config => "Config",
            Self::Raw => "JSON",
        }
    }
}

/// What the pane shows. An answer for a container no longer selected is
/// fenced off by its attempt.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Inspector {
    #[default]
    Closed,
    Loading {
        id: ContainerId,
        attempt: Attempt,
    },
    Open {
        details: Box<ContainerDetails>,
        tab: Tab,
    },
}

impl Inspector {
    pub fn id(&self) -> Option<&ContainerId> {
        match self {
            Self::Closed => None,
            Self::Loading { id, .. } => Some(id),
            Self::Open { details, .. } => Some(&details.id),
        }
    }

    pub fn is_open(&self) -> bool {
        *self != Self::Closed
    }
}

pub fn view(s: &Kai, k: &Kit) -> El {
    let body = match &s.inspector {
        Inspector::Closed => col(),
        Inspector::Loading { .. } => col()
            .padding(16.0)
            .child(text("Loading…").font(k.ty.small).color(k.c.text_muted)),
        Inspector::Open { details, tab } => open(s, details, *tab, k),
    };
    col()
        .key("inspector")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(body)
}

fn open(s: &Kai, d: &ContainerDetails, tab: Tab, k: &Kit) -> El {
    let selected = Tab::ALL.iter().position(|t| *t == tab);
    let labels: Vec<&str> = Tab::ALL.iter().map(|t| t.label()).collect();
    let tabs = SegmentedControl::new(&labels, selected)
        .width(None)
        .as_tabs()
        .on_pick(|s: &mut Kai, i: usize, _: &mut rune::Tx| s.inspect_tab(Tab::ALL[i]))
        .build(k)
        .key("inspector-tabs");
    let state = if d.state.is_active() {
        BadgeVariant::Accent
    } else {
        BadgeVariant::Subtle
    };
    let head = col()
        .w_full()
        .gap(6.0)
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(
                    text(d.name.clone())
                        .key("inspector-name")
                        .font(k.ty.body_medium)
                        .color(k.c.text_base),
                )
                .child(
                    Badge::new(d.state.label().to_owned())
                        .variant(state)
                        .build(k),
                ),
        )
        .child(
            text(d.image.clone())
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate(),
        );
    let content = match tab {
        Tab::Overview => overview(d, k),
        Tab::Logs => return with_head(head, tabs, crate::logs::viewer(s, k)),
        Tab::Edit => crate::edit::tab(s, k),
        Tab::Config => config(d, k),
        Tab::Raw => text(d.raw_json.clone())
            .key("inspector-json")
            .font(k.ty.mono)
            .color(k.c.text_base)
            .wrap()
            .w_full(),
    };
    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .padding(16.0)
        .gap(12.0)
        .child(head)
        .child(tabs)
        .child(
            col()
                .key("inspector-body")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(content),
        )
}

/// The Logs tab: the viewer fills the pane below the head and tabs, and
/// scrolls itself.
fn with_head(head: El, tabs: El, viewer: El) -> El {
    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(
            col()
                .w_full()
                .padding(16.0)
                .pb(8.0)
                .gap(12.0)
                .child(head)
                .child(tabs),
        )
        .child(col().w_full().grow(1.0).min_h(0.0).child(viewer))
}

/// Environment, ports and mounts, under headings.
fn config(d: &ContainerDetails, k: &Kit) -> El {
    let section = |title: &str, body: El| {
        col()
            .w_full()
            .gap(8.0)
            .child(crate::shell::heading(title, k))
            .child(body)
    };
    col()
        .w_full()
        .gap(18.0)
        .child(section(
            "Environment",
            pairs(
                d.env_vars.iter().map(|(a, b)| (a.clone(), b.clone())),
                "No environment variables.",
                k,
            ),
        ))
        .child(section(
            "Ports",
            pairs(
                d.ports.iter().map(|p| {
                    (
                        p.to_string(),
                        p.host_ip.clone().unwrap_or_else(|| "all interfaces".into()),
                    )
                }),
                "No ports exposed.",
                k,
            ),
        ))
        .child(section(
            "Mounts",
            pairs(
                d.mounts.iter().map(|m| {
                    (
                        m.destination.clone(),
                        format!(
                            "{} {} ({})",
                            m.mount_type,
                            m.source,
                            if m.rw { "rw" } else { "ro" }
                        ),
                    )
                }),
                "No mounts.",
                k,
            ),
        ))
}

fn overview(d: &ContainerDetails, k: &Kit) -> El {
    let mut rows = vec![
        ("ID".to_owned(), d.id.short().to_owned()),
        ("Status".to_owned(), d.status.clone()),
        ("Command".to_owned(), d.command.clone()),
        ("Restart".to_owned(), d.restart_policy.clone()),
        ("Created".to_owned(), d.created_at.clone()),
    ];
    if let Some(e) = &d.entrypoint {
        rows.push(("Entrypoint".into(), e.clone()));
    }
    if let Some(w) = &d.working_dir {
        rows.push(("Working dir".into(), w.clone()));
    }
    if let Some(ip) = &d.ip_address {
        rows.push(("IP address".into(), ip.clone()));
    }
    let mut out = col()
        .w_full()
        .gap(12.0)
        .child(pairs(rows.into_iter(), "", k));
    if let Some(x) = d.exit_diagnostics.as_ref().filter(|_| !d.state.is_active()) {
        let mut why = col()
            .key("inspector-exit")
            .w_full()
            .padding(12.0)
            .gap(4.0)
            .radius(k.radius.md)
            .fill(if x.exit_code == 0 {
                k.c.layer_02
            } else {
                k.c.danger.bg
            })
            .child(
                text(format!("Exited with code {}", x.exit_code))
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base),
            )
            .child(
                text(x.explanation())
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .wrap()
                    .w_full(),
            );
        if let Some(m) = &x.error_message {
            why = why.child(
                text(m.clone())
                    .font(k.ty.small)
                    .color(k.c.text_base)
                    .wrap()
                    .w_full(),
            );
        }
        out = out.child(why);
    }
    out
}

fn pairs(items: impl Iterator<Item = (String, String)>, empty: &str, k: &Kit) -> El {
    let mut list = col().w_full().gap(8.0);
    let mut any = false;
    for (name, value) in items {
        any = true;
        list = list.child(
            col()
                .w_full()
                .gap(2.0)
                .child(text(name).font(k.ty.small).color(k.c.text_muted))
                .child(
                    text(value)
                        .font(k.ty.mono)
                        .color(k.c.text_base)
                        .wrap()
                        .w_full(),
                ),
        );
    }
    if any {
        list
    } else {
        list.child(
            text(empty.to_owned())
                .font(k.ty.small)
                .color(k.c.text_muted),
        )
    }
}
