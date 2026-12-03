use std::fmt;

use kai_domain::container::ActionNotAllowed;
use kai_domain::{ContainerAction, ContainerId, RuntimeError};

/// Why a use case did not complete.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppError {
    /// A destructive action was asked for without explicit confirmation.
    ConfirmationRequired {
        action: ContainerAction,
        name: String,
    },
    /// The container does not exist (any more).
    NotFound(ContainerId),
    /// The container's state does not allow the action.
    NotAllowed(ActionNotAllowed),
    /// The engine failed or refused.
    Runtime(RuntimeError),
    /// A destructive change to an image, volume or network was asked for
    /// without explicit confirmation. `what` reads "remove volume pg-data".
    ConfirmRequired { what: String },
    /// The image, volume or network is in use: `by` names the users.
    InUse { what: String, by: Vec<String> },
    /// The input breaks a rule (an invalid name, a gateway outside its subnet).
    Invalid(String),
    /// The image, volume or network does not exist (any more).
    Missing(String),
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ConfirmationRequired { action, name } => {
                write!(f, "{action} {name} needs confirmation")
            }
            Self::NotFound(id) => write!(f, "no container {id}"),
            Self::NotAllowed(e) => e.fmt(f),
            Self::Runtime(e) => e.fmt(f),
            Self::ConfirmRequired { what } => write!(f, "{what} needs confirmation"),
            Self::InUse { what, by } => write!(f, "{what} is in use by {}", by.join(", ")),
            Self::Invalid(why) => f.write_str(why),
            Self::Missing(what) => write!(f, "no {what}"),
        }
    }
}

impl std::error::Error for AppError {}

impl From<RuntimeError> for AppError {
    fn from(e: RuntimeError) -> Self {
        Self::Runtime(e)
    }
}
