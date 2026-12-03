//! What the views show, decided without a UI framework: navigation and the
//! buttons a container row offers. Pure, so it is unit-tested directly.

use kai_domain::{Container, ContainerAction};

/// A section the shell can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    Overview,
    Containers,
    Images,
    Volumes,
    Networks,
    Logs,
    Settings,
}

impl Section {
    pub fn title(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Containers => "Containers",
            Self::Images => "Images",
            Self::Volumes => "Volumes",
            Self::Networks => "Networks",
            Self::Logs => "Logs",
            Self::Settings => "Settings",
        }
    }
}

/// One sidebar entry: a section that works, or a roadmap entry that says
/// which phase delivers it. Planned entries are shown, never clickable —
/// there are no placeholder screens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavItem {
    Live(Section),
    Planned { label: &'static str, phase: u8 },
}

impl NavItem {
    pub fn label(self) -> &'static str {
        match self {
            Self::Live(s) => s.title(),
            Self::Planned { label, .. } => label,
        }
    }
}

/// The sidebar, in groups, as the product specification orders it.
pub const NAV: &[(&str, &[NavItem])] = &[
    ("", &[NavItem::Live(Section::Overview)]),
    (
        "AI Workspace",
        &[
            NavItem::Planned {
                label: "Agents",
                phase: 8,
            },
            NavItem::Planned {
                label: "Agent Sessions",
                phase: 8,
            },
            NavItem::Planned {
                label: "Workflows",
                phase: 10,
            },
            NavItem::Planned {
                label: "MCP Servers",
                phase: 9,
            },
            NavItem::Planned {
                label: "Models",
                phase: 8,
            },
            NavItem::Planned {
                label: "Tools",
                phase: 8,
            },
        ],
    ),
    (
        "Infrastructure",
        &[
            NavItem::Live(Section::Containers),
            NavItem::Live(Section::Images),
            NavItem::Live(Section::Volumes),
            NavItem::Live(Section::Networks),
            NavItem::Planned {
                label: "Kubernetes",
                phase: 12,
            },
            NavItem::Planned {
                label: "Machines",
                phase: 6,
            },
        ],
    ),
    (
        "Developer Tools",
        &[
            NavItem::Planned {
                label: "Terminal",
                phase: 7,
            },
            NavItem::Live(Section::Logs),
            NavItem::Planned {
                label: "Traces",
                phase: 11,
            },
            NavItem::Planned {
                label: "Metrics",
                phase: 11,
            },
        ],
    ),
    (
        "System",
        &[
            NavItem::Live(Section::Settings),
            NavItem::Planned {
                label: "Extensions",
                phase: 14,
            },
            NavItem::Planned {
                label: "Security",
                phase: 13,
            },
        ],
    ),
];

/// A button on a container row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowButton {
    Action(ContainerAction),
    /// The second step of a destructive action.
    Confirm(ContainerAction),
    CancelConfirm,
}

impl RowButton {
    pub fn label(self) -> &'static str {
        match self {
            Self::Action(a) => match a {
                ContainerAction::Start => "Start",
                ContainerAction::Stop => "Stop",
                ContainerAction::Restart => "Restart",
                ContainerAction::Pause => "Pause",
                ContainerAction::Unpause => "Resume",
                ContainerAction::Kill => "Kill",
                ContainerAction::Remove => "Remove",
            },
            Self::Confirm(a) => match a {
                ContainerAction::Kill => "Confirm kill",
                _ => "Confirm remove",
            },
            Self::CancelConfirm => "Cancel",
        }
    }

    pub fn is_danger(self) -> bool {
        matches!(self, Self::Confirm(_))
    }
}

/// The buttons a row shows: none while an action on it runs; Confirm and
/// Cancel while a destructive action awaits confirmation; otherwise one per
/// action the container's state allows.
pub fn row_buttons(
    c: &Container,
    busy: bool,
    confirming: Option<ContainerAction>,
) -> Vec<RowButton> {
    if busy {
        return Vec::new();
    }
    if let Some(action) = confirming.filter(|a| c.state.allows(*a)) {
        return vec![RowButton::Confirm(action), RowButton::CancelConfirm];
    }
    c.state
        .allowed_actions()
        .iter()
        .map(|&a| RowButton::Action(a))
        .collect()
}

/// Past tense for a completed action's notice.
pub fn done_notice(action: ContainerAction, name: &str) -> String {
    let verb = match action {
        ContainerAction::Start => "Started",
        ContainerAction::Stop => "Stopped",
        ContainerAction::Restart => "Restarted",
        ContainerAction::Pause => "Paused",
        ContainerAction::Unpause => "Resumed",
        ContainerAction::Kill => "Killed",
        ContainerAction::Remove => "Removed",
    };
    format!("{verb} {name}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use kai_domain::ContainerState;
    use kai_testkit::container;

    #[test]
    fn every_live_section_is_in_the_sidebar_once() {
        for s in [
            Section::Overview,
            Section::Containers,
            Section::Images,
            Section::Volumes,
            Section::Networks,
            Section::Logs,
            Section::Settings,
        ] {
            let n = NAV
                .iter()
                .flat_map(|(_, items)| items.iter())
                .filter(|i| **i == NavItem::Live(s))
                .count();
            assert_eq!(n, 1, "{s:?}");
        }
    }

    #[test]
    fn rows_offer_what_the_state_allows() {
        let running = container("web", ContainerState::Running);
        assert_eq!(
            row_buttons(&running, false, None),
            [
                RowButton::Action(ContainerAction::Stop),
                RowButton::Action(ContainerAction::Restart),
                RowButton::Action(ContainerAction::Pause),
                RowButton::Action(ContainerAction::Kill)
            ]
        );
    }

    #[test]
    fn a_busy_row_offers_nothing() {
        assert!(row_buttons(&container("web", ContainerState::Exited), true, None).is_empty());
    }

    #[test]
    fn remove_asks_for_confirmation_in_place() {
        let c = container("old", ContainerState::Exited);
        let buttons = row_buttons(&c, false, Some(ContainerAction::Remove));
        assert_eq!(
            buttons,
            [
                RowButton::Confirm(ContainerAction::Remove),
                RowButton::CancelConfirm
            ]
        );
        assert!(buttons[0].is_danger());
    }

    #[test]
    fn a_confirmation_the_state_no_longer_allows_is_dropped() {
        // Someone started the container while Confirm was showing.
        let c = container("old", ContainerState::Running);
        assert!(
            !row_buttons(&c, false, Some(ContainerAction::Remove))
                .iter()
                .any(|b| matches!(b, RowButton::Confirm(_)))
        );
    }

    #[test]
    fn notices_say_what_happened() {
        assert_eq!(done_notice(ContainerAction::Unpause, "web"), "Resumed web");
    }
}
