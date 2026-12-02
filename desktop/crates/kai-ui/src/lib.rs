//! Kai's native desktop views, on GPUI.
//!
//! A *driving adapter* in hexagonal terms: it turns clicks and keystrokes
//! into application use cases (`kai-application`) and renders their results.
//! It never reaches an adapter, a socket or the engine; the architecture
//! test in `kai-testkit` enforces that this crate does not depend on one.

pub mod command_palette;
pub mod components;
pub mod container_detail;
pub mod create_container;
pub mod form;
pub mod images_view;
pub mod infra;
pub mod infra_views;
pub mod model;
pub mod motion;
pub mod overview;
pub mod settings_view;
mod shell;
pub mod state_machine;
pub mod theme;

pub use command_palette::{CommandPalette, CommandPaletteAction};
pub use container_detail::DetailTab;
pub use create_container::{CreateContainerState, FocusedField, WorkloadPreset};
pub use motion::KaiMotion;
pub use shell::{
    ConfirmSelection, Dismiss, Notice, Refresh, SelectNext, SelectPrev, Services, Shell,
    ShellOptions, ShowContainers, ShowOverview, ShowSettings, ToggleCommandPalette, ToggleStopped,
    bind_keys,
};
pub use state_machine::{ActionEffect, ActionEvent, ActionState, step_action};
pub use theme::ThemePreference;
