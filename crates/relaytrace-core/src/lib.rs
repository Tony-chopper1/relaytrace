//! Core storage, configuration, Shadow Git engine, models, and error types for `relaytrace`.

#![forbid(unsafe_code)]

pub mod config;
pub mod db;
pub mod error;
pub mod export;
pub mod graph;
pub mod models;
pub mod packet;
pub mod service;
pub mod shadow_git;

pub use config::RelayTraceConfig;
pub use db::Database;
pub use error::CoreError;
pub use export::{
    TRAJECTORY_SCHEMA_VERSION, TrajectoryAction, TrajectoryEvent, TrajectoryExportOptions,
    TrajectoryHumanGate, TrajectoryRecord, TrajectoryResolution, TrajectorySignal,
    TrajectoryStateBefore,
};
pub use graph::{
    GraphLink, GraphNode, GraphOutput, GraphSummary, GraphZoom, ProjectGraphData,
    sanitize_mermaid_label,
};
pub use models::*;
pub use packet::format_handoff_markdown;
pub use service::BridgeService;
pub use shadow_git::{
    DiffOptions, DiffResult, EMPTY_TREE_SHA, FileChange, FileChangeStatus, SnapshotCapture,
};
