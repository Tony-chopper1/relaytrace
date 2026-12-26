use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::CoreError;

macro_rules! string_enum {
    (
        $(#[$meta:meta])*
        pub enum $name:ident {
            $($variant:ident => $value:literal),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum $name {
            $($variant),+
        }

        impl $name {
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $value),+
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl FromStr for $name {
            type Err = CoreError;

            fn from_str(s: &str) -> Result<Self, Self::Err> {
                match s {
                    $($value => Ok(Self::$variant),)+
                    other => Err(CoreError::InvalidState(format!(
                        "unknown {} value: {other}",
                        stringify!($name)
                    ))),
                }
            }
        }
    };
}

string_enum! {
    /// Lifecycle status of a tracked task.
    pub enum TaskStatus {
        Open => "open",
        InProgress => "in_progress",
        InReview => "in_review",
        Done => "done",
        Blocked => "blocked",
    }
}

string_enum! {
    /// Category of a recorded lineage event.
    pub enum EventType {
        Prompt => "prompt",
        Error => "error",
        Note => "note",
        ToolCall => "tool_call",
    }
}

string_enum! {
    /// Origin used to distinguish hook-verified events from self-reported ones.
    pub enum TelemetrySource {
        Hook => "hook",
        Mcp => "mcp",
        Manual => "manual",
    }
}

string_enum! {
    /// Human-gate status controlling whether a review may guide downstream agents.
    pub enum HumanStatus {
        Pending => "pending",
        Approved => "approved",
        Edited => "edited",
        Rejected => "rejected",
    }
}

string_enum! {
    /// Entity kind referenced by a graph edge endpoint.
    pub enum NodeType {
        Task => "task",
        Event => "event",
        Snapshot => "snapshot",
        Handoff => "handoff",
        Review => "review",
    }
}

string_enum! {
    /// Directed relationship between two lineage graph nodes.
    pub enum EdgeRelation {
        DependsOn => "depends_on",
        Spawned => "spawned",
        ChangedScope => "changed_scope",
        CausedErrorIn => "caused_error_in",
        FixedBy => "fixed_by",
        References => "references",
    }
}

string_enum! {
    /// Trust tier distinguishing runner-executed verification commands from agent claims.
    pub enum TrustTier {
        RunnerVerified => "runner_verified",
        AgentReported => "agent_reported",
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub root_path: String,
    pub shadow_repo_path: String,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub project_id: String,
    pub title: String,
    pub goal: String,
    pub status: TaskStatus,
    pub progress_pct: i64,
    pub created_by_agent: String,
    pub created_at: String,
    pub completed_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateTask {
    pub project_id: String,
    pub title: String,
    pub goal: String,
    pub created_by_agent: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub id: String,
    pub project_id: String,
    pub task_id: Option<String>,
    pub parent_snapshot_id: Option<String>,
    pub commit_sha: String,
    pub ref_name: String,
    pub files_changed: Vec<String>,
    pub diff_stat: String,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordSnapshot {
    pub project_id: String,
    pub task_id: Option<String>,
    pub parent_snapshot_id: Option<String>,
    pub commit_sha: String,
    pub ref_name: String,
    pub files_changed: Vec<String>,
    pub diff_stat: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub id: String,
    pub project_id: String,
    pub task_id: Option<String>,
    pub snapshot_id: Option<String>,
    pub event_type: EventType,
    pub agent_id: String,
    pub content: String,
    pub metadata_json: String,
    pub telemetry_source: TelemetrySource,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordEvent {
    pub project_id: String,
    pub task_id: Option<String>,
    pub snapshot_id: Option<String>,
    pub event_type: EventType,
    pub agent_id: String,
    pub content: String,
    pub metadata_json: String,
    pub telemetry_source: TelemetrySource,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Handoff {
    pub id: String,
    pub project_id: String,
    pub task_id: String,
    pub from_agent: String,
    pub before_snapshot_id: Option<String>,
    pub after_snapshot_id: Option<String>,
    pub summary: String,
    pub decisions: Vec<String>,
    pub open_questions: Vec<String>,
    pub proposed_next_step: String,
    pub expected_files: Vec<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateHandoff {
    pub project_id: String,
    pub task_id: String,
    pub from_agent: String,
    pub before_snapshot_id: Option<String>,
    pub after_snapshot_id: Option<String>,
    pub summary: String,
    pub decisions: Vec<String>,
    pub open_questions: Vec<String>,
    pub proposed_next_step: String,
    pub expected_files: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verification {
    pub id: String,
    pub project_id: String,
    pub task_id: Option<String>,
    pub handoff_id: Option<String>,
    pub command: String,
    pub exit_code: i64,
    pub output_excerpt: String,
    pub trust_tier: TrustTier,
    pub duration_ms: i64,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordVerification {
    pub project_id: String,
    pub task_id: Option<String>,
    pub handoff_id: Option<String>,
    pub command: String,
    pub exit_code: i64,
    pub output_excerpt: String,
    pub trust_tier: TrustTier,
    pub duration_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Review {
    pub id: String,
    pub handoff_id: String,
    pub reviewer_agent: String,
    pub feedback: String,
    pub proposed_instructions: String,
    pub expected_outcome: String,
    pub expected_files: Vec<String>,
    pub risk_notes: String,
    pub human_status: HumanStatus,
    pub human_final_instructions: Option<String>,
    pub resolved_snapshot_id: Option<String>,
    pub created_at: String,
    pub reviewed_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateReview {
    pub handoff_id: String,
    pub reviewer_agent: String,
    pub feedback: String,
    pub proposed_instructions: String,
    #[serde(default)]
    pub expected_outcome: String,
    #[serde(default)]
    pub expected_files: Vec<String>,
    #[serde(default)]
    pub risk_notes: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphEdge {
    pub id: String,
    pub project_id: String,
    pub from_type: NodeType,
    pub from_id: String,
    pub to_type: NodeType,
    pub to_id: String,
    pub relation: EdgeRelation,
    pub weight: f64,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewGraphEdge {
    pub project_id: String,
    pub from_type: NodeType,
    pub from_id: String,
    pub to_type: NodeType,
    pub to_id: String,
    pub relation: EdgeRelation,
    pub weight: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskMetrics {
    pub prompt_count: i64,
    pub error_count: i64,
    pub hook_verified_count: i64,
    pub self_reported_count: i64,
    pub handoff_count: i64,
    pub pending_review_count: i64,
}
