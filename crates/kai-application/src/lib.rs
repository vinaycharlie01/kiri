//! Application layer of the Kai platform: use cases.
//!
//! Each use case has an explicit input, output and error type, and depends on
//! ports only. Driving adapters (the native desktop, a CLI, later an HTTP or
//! MCP server) call these; they never call ports or adapters themselves.

#![forbid(unsafe_code)]

pub mod activity;
pub mod containers;
mod edits;
pub mod engine;
mod error;
pub mod hostports;
pub mod networks;
pub mod overview;
pub mod search;
pub mod settings;
pub mod volumes;

pub use activity::ActivityFeed;
pub use containers::{
    ActionOutcome, ContainerActionRequest, ContainerList, ContainerService, EngineStatus,
    ListContainers, RemoveImageRequest, WatchNotice,
};
pub use engine::{EngineService, EngineStart};
pub use error::AppError;
pub use hostports::PortCheckService;
pub use networks::{NetworkService, RemoveNetworkRequest};
pub use overview::OverviewService;
pub use search::SearchService;
pub use settings::SettingsService;
pub use volumes::{PrunePreview, RemoveVolumeRequest, VolumeList, VolumeService};
