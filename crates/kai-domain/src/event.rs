//! Domain events: important state changes the platform itself caused,
//! published through the [`EventPublisher`](crate::ports::EventPublisher)
//! port for activity feeds, audit and observability.

use std::time::SystemTime;

use crate::container::{ContainerAction, ContainerId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DomainEvent {
    /// A lifecycle action was performed on a container and the engine accepted it.
    ContainerActionPerformed {
        id: ContainerId,
        name: String,
        action: ContainerAction,
        at: SystemTime,
    },
    /// A lifecycle action was requested but failed or was refused.
    ContainerActionFailed {
        id: ContainerId,
        action: ContainerAction,
        reason: String,
        at: SystemTime,
    },
    /// An image, volume or network was created, removed, pruned, or had a
    /// container connected or disconnected.
    ResourceChanged {
        kind: ResourceKind,
        name: String,
        /// Past tense, lower case: "created", "removed", "connected web".
        change: String,
        at: SystemTime,
    },
    /// Such a change was asked for but failed or was refused.
    ResourceChangeFailed {
        kind: ResourceKind,
        name: String,
        /// The verb asked for: "remove", "create", "connect web".
        change: String,
        reason: String,
        at: SystemTime,
    },
}

/// The non-container resources the platform manages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ResourceKind {
    Container,
    Image,
    Volume,
    Network,
}

impl ResourceKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Container => "Container",
            Self::Image => "Image",
            Self::Volume => "Volume",
            Self::Network => "Network",
        }
    }
}

impl DomainEvent {
    pub fn at(&self) -> SystemTime {
        match self {
            Self::ContainerActionPerformed { at, .. }
            | Self::ContainerActionFailed { at, .. }
            | Self::ResourceChanged { at, .. }
            | Self::ResourceChangeFailed { at, .. } => *at,
        }
    }

    /// One line for an activity feed or a log.
    pub fn summary(&self) -> String {
        match self {
            Self::ContainerActionPerformed { name, action, .. } => {
                format!("{} {name}: done", capitalized(action.verb()))
            }
            Self::ContainerActionFailed {
                id, action, reason, ..
            } => format!("{} {}: {reason}", capitalized(action.verb()), id.short()),
            Self::ResourceChanged {
                kind, name, change, ..
            } => {
                format!("{} {name}: {change}", kind.label())
            }
            Self::ResourceChangeFailed {
                kind,
                name,
                change,
                reason,
                ..
            } => {
                format!("{} {name}: {change} failed: {reason}", kind.label())
            }
        }
    }
}

fn capitalized(word: &str) -> String {
    let mut c = word.chars();
    c.next()
        .map(|f| f.to_ascii_uppercase().to_string() + c.as_str())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summaries_read_as_activity_lines() {
        let id = ContainerId::new("web").unwrap();
        let ok = DomainEvent::ContainerActionPerformed {
            id: id.clone(),
            name: "web".into(),
            action: ContainerAction::Stop,
            at: SystemTime::UNIX_EPOCH,
        };
        assert_eq!(ok.summary(), "Stop web: done");
        let failed = DomainEvent::ContainerActionFailed {
            id,
            action: ContainerAction::Start,
            reason: "port 80 is taken".into(),
            at: SystemTime::UNIX_EPOCH,
        };
        assert_eq!(failed.summary(), "Start web: port 80 is taken");
    }

    #[test]
    fn resource_changes_read_as_activity_lines() {
        let done = DomainEvent::ResourceChanged {
            kind: ResourceKind::Volume,
            name: "pg-data".into(),
            change: "removed".into(),
            at: SystemTime::UNIX_EPOCH,
        };
        assert_eq!(done.summary(), "Volume pg-data: removed");
        let failed = DomainEvent::ResourceChangeFailed {
            kind: ResourceKind::Network,
            name: "app".into(),
            change: "connect web".into(),
            reason: "no such container".into(),
            at: SystemTime::UNIX_EPOCH,
        };
        assert_eq!(
            failed.summary(),
            "Network app: connect web failed: no such container"
        );
    }
}
