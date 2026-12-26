use serde::{Deserialize, Serialize};

use crate::models::{Event, EventType, TelemetrySource, Verification};
use crate::shadow_git::FileChange;

/// Schema version tag emitted on every exported trajectory record.
pub const TRAJECTORY_SCHEMA_VERSION: &str = "relaytrace.trajectory.v1";

/// Controls filtering and diff truncation when exporting `trajectories.jsonl`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrajectoryExportOptions {
    pub only_decided: bool,
    pub max_diff_bytes: usize,
}

impl Default for TrajectoryExportOptions {
    fn default() -> Self {
        Self {
            only_decided: false,
            max_diff_bytes: 16_384,
        }
    }
}

/// Compact event projection embedded in trajectory records.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrajectoryEvent {
    pub id: String,
    pub event_type: EventType,
    pub agent_id: String,
    pub content: String,
    pub telemetry_source: TelemetrySource,
    pub created_at: String,
}

impl From<&Event> for TrajectoryEvent {
    fn from(event: &Event) -> Self {
        Self {
            id: event.id.clone(),
            event_type: event.event_type,
            agent_id: event.agent_id.clone(),
            content: event.content.clone(),
            telemetry_source: event.telemetry_source,
            created_at: event.created_at.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrajectoryStateBefore {
    pub before_snapshot_id: Option<String>,
    pub before_sha: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrajectoryAction {
    pub summary: String,
    pub decisions: Vec<String>,
    pub open_questions: Vec<String>,
    pub proposed_next_step: String,
    pub expected_files: Vec<String>,
    pub after_snapshot_id: Option<String>,
    pub after_sha: Option<String>,
    pub diff_stat: Option<String>,
    pub files_changed: Vec<FileChange>,
    pub unified_diff: Option<String>,
    pub diff_truncated: bool,
    pub prompts: Vec<TrajectoryEvent>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrajectorySignal {
    pub errors: Vec<TrajectoryEvent>,
    pub verifications: Vec<Verification>,
    pub reviewer_agent: Option<String>,
    pub feedback: Option<String>,
    pub proposed_instructions: Option<String>,
    #[serde(default)]
    pub expected_outcome: Option<String>,
    #[serde(default)]
    pub expected_files: Vec<String>,
    #[serde(default)]
    pub risk_notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrajectoryHumanGate {
    pub review_id: Option<String>,
    pub human_status: Option<String>,
    pub human_final_instructions: Option<String>,
    pub human_edited: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrajectoryResolution {
    pub resolved_snapshot_id: Option<String>,
    pub resolved_sha: Option<String>,
    pub fix_diff_stat: Option<String>,
    pub fix_unified_diff: Option<String>,
    pub fix_diff_truncated: bool,
}

/// Self-contained learning tuple capturing state, action, signal, human gate, and resolution diff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrajectoryRecord {
    pub schema_version: String,
    pub project_id: String,
    pub project_name: String,
    pub task_id: String,
    pub task_title: String,
    pub task_goal: String,
    pub task_status: String,
    pub handoff_id: String,
    pub from_agent: String,
    pub created_at: String,
    pub state_before: TrajectoryStateBefore,
    pub action: TrajectoryAction,
    pub signal: TrajectorySignal,
    pub human_gate: TrajectoryHumanGate,
    pub resolution: TrajectoryResolution,
}
