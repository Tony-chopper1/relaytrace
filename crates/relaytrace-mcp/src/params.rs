use relaytrace_core::{
    DiffResult, Event, FileChange, Handoff, Project, Review, Snapshot, Task, TaskMetrics,
    Verification,
};
use rmcp::schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct GetProjectStatusParams {
    /// Absolute or relative path to the registered project root directory.
    pub project_path: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct StartOrResumeTaskParams {
    /// Path to the project root directory.
    pub project_path: String,
    /// Identifier of the agent starting or resuming work.
    pub agent_id: String,
    /// Existing task ID to resume. Omit to create a new task.
    pub task_id: Option<String>,
    /// Title for a newly created task (required when `task_id` is omitted).
    pub title: Option<String>,
    /// Goal description for a newly created task (required when `task_id` is omitted).
    pub goal: Option<String>,
    /// Initialize the project automatically if not yet registered (defaults to false).
    pub auto_init: Option<bool>,
    /// Optional task IDs in the same project that a newly created task depends on.
    pub depends_on_task_ids: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct LogActivityParams {
    /// Path to the registered project root directory.
    pub project_path: String,
    /// Optional task ID associated with the event.
    pub task_id: Option<String>,
    /// Event type: `prompt`, `error`, `note`, or `tool_call`.
    pub event_type: String,
    /// Identifier of the agent emitting the event.
    pub agent_id: String,
    /// Human-readable event message or payload summary.
    pub content: String,
    /// Optional structured JSON metadata.
    pub metadata: Option<Value>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct AgentEvidenceInput {
    /// Command executed or claimed by the agent.
    pub command: String,
    /// Exit code reported by the agent.
    pub exit_code: i32,
    /// Output excerpt reported by the agent.
    pub output_excerpt: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct SubmitHandoffParams {
    /// Path to the registered project root directory.
    pub project_path: String,
    /// Task ID being handed off for review.
    pub task_id: String,
    /// Identifier of the agent submitting the handoff.
    pub from_agent: String,
    /// Concise summary of work completed and current state.
    pub summary: String,
    /// Key engineering decisions taken during this work.
    pub decisions: Option<Vec<String>>,
    /// Open questions for the reviewer or human.
    pub open_questions: Option<Vec<String>>,
    /// Optional starting snapshot ID (defaults to earliest snapshot for `task_id`).
    pub before_snapshot_id: Option<String>,
    /// Optional updated completion percentage (0-100).
    pub progress_pct: Option<i64>,
    /// Pre-flight plan describing the proposed next step.
    pub proposed_next_step: Option<String>,
    /// Files expected to be touched in the next step.
    pub expected_files: Option<Vec<String>>,
    /// Self-reported command evidence (always stored strictly as `agent_reported`).
    pub evidence: Option<Vec<AgentEvidenceInput>>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct GetHandoffContextParams {
    /// Path to the registered project root directory.
    pub project_path: String,
    /// Explicit handoff ID to inspect.
    pub handoff_id: Option<String>,
    /// Optional task ID whose latest handoff should be inspected.
    pub task_id: Option<String>,
    /// Maximum unified diff size in bytes (default and cap: 65536).
    pub max_diff_bytes: Option<usize>,
    /// Optional relative path filters restricting the returned diff.
    pub path_filters: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct SubmitReviewParams {
    /// Handoff ID being reviewed.
    pub handoff_id: String,
    /// Identifier of the reviewer agent submitting the proposal.
    pub reviewer_agent: String,
    /// Review analysis and findings.
    pub feedback: String,
    /// Proposed follow-up instructions queued for human approval.
    pub proposed_instructions: String,
    /// Expected outcome if the human approves the next prompt.
    pub expected_outcome: Option<String>,
    /// Files expected to change when the next prompt runs.
    pub expected_files: Option<Vec<String>>,
    /// Key risks or cautions for the human to check before approving.
    pub risk_notes: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct GetApprovedFeedbackParams {
    /// Task ID whose human-approved or edited reviews should be returned.
    pub task_id: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct LinkNodesParams {
    /// Path to the registered project root directory.
    pub project_path: String,
    /// Source node type: `task`, `event`, `snapshot`, `handoff`, or `review`.
    pub from_type: String,
    /// Source node ID.
    pub from_id: String,
    /// Target node type: `task`, `event`, `snapshot`, `handoff`, or `review`.
    pub to_type: String,
    /// Target node ID.
    pub to_id: String,
    /// Edge relation: `depends_on`, `spawned`, `changed_scope`, `caused_error_in`, `fixed_by`, or `references`.
    pub relation: String,
    /// Optional edge weight (defaults to 1.0).
    pub weight: Option<f64>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct GetProjectGraphParams {
    /// Path to the registered project root directory.
    pub project_path: String,
    /// Optional task ID to drill into; omit for project-level overview.
    pub task_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TaskWithMetrics {
    #[serde(flatten)]
    pub task: Task,
    pub metrics: TaskMetrics,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProjectStatusResponse {
    pub project: Project,
    pub latest_snapshot: Option<Snapshot>,
    pub tasks_with_metrics: Vec<TaskWithMetrics>,
    pub pending_reviews_count: usize,
    pub recent_handoffs: Vec<Handoff>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StartOrResumeTaskResponse {
    pub project_id: String,
    pub task: Task,
    pub before_snapshot: Snapshot,
    pub approved_feedback: Vec<Review>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SubmitHandoffResponse {
    pub handoff: Handoff,
    pub after_snapshot: Snapshot,
    pub diff_stat: String,
    pub files_changed: Vec<FileChange>,
    pub verifications: Vec<Verification>,
}

#[derive(Debug, Clone, Serialize)]
pub struct HandoffContextResponse {
    pub handoff: Handoff,
    pub task: Task,
    pub diff: Option<DiffResult>,
    pub events: Vec<Event>,
    pub metrics: TaskMetrics,
    pub verifications: Vec<Verification>,
    pub proposed_next_step: String,
    pub expected_files: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SubmitReviewResponse {
    pub review_id: String,
    pub handoff_id: String,
    pub human_status: &'static str,
    pub message: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct ApprovedFeedbackResponse {
    pub task_id: String,
    pub approved_reviews: Vec<Review>,
}
