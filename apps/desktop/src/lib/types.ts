export type TaskStatus = "open" | "in_progress" | "in_review" | "done" | "blocked";
export type HumanStatus = "pending" | "approved" | "edited" | "rejected";
export type TrustTier = "runner_verified" | "agent_reported";
export type EventType = "prompt" | "error" | "note" | "tool_call";
export type TelemetrySource = "hook" | "mcp" | "manual";
export type FileChangeStatus = "added" | "modified" | "deleted" | "renamed" | "copied" | "unknown";

export interface AppInfo {
  version: string;
  home_dir: string;
  db_path: string;
  snapshots_dir: string;
}

export interface Project {
  id: string;
  name: string;
  root_path: string;
  shadow_repo_path: string;
  created_at: string;
}

export interface Task {
  id: string;
  project_id: string;
  title: string;
  goal: string;
  status: TaskStatus;
  progress_pct: number;
  created_by_agent: string;
  created_at: string;
  completed_at: string | null;
}

export interface TaskMetrics {
  prompt_count: number;
  error_count: number;
  hook_verified_count: number;
  self_reported_count: number;
  handoff_count: number;
  pending_review_count: number;
}

export interface Snapshot {
  id: string;
  project_id: string;
  task_id: string | null;
  parent_snapshot_id: string | null;
  commit_sha: string;
  ref_name: string;
  files_changed: string[];
  diff_stat: string;
  created_at: string;
}

export interface EventRecord {
  id: string;
  project_id: string;
  task_id: string | null;
  snapshot_id: string | null;
  event_type: EventType;
  agent_id: string;
  content: string;
  metadata_json: string;
  telemetry_source: TelemetrySource;
  created_at: string;
}

export interface Handoff {
  id: string;
  project_id: string;
  task_id: string;
  from_agent: string;
  before_snapshot_id: string | null;
  after_snapshot_id: string | null;
  summary: string;
  decisions: string[];
  open_questions: string[];
  proposed_next_step: string;
  expected_files: string[];
  created_at: string;
}

export interface Review {
  id: string;
  handoff_id: string;
  reviewer_agent: string;
  feedback: string;
  proposed_instructions: string;
  expected_outcome: string;
  expected_files: string[];
  risk_notes: string;
  human_status: HumanStatus;
  human_final_instructions: string | null;
  resolved_snapshot_id: string | null;
  created_at: string;
  reviewed_at: string | null;
}

export interface Verification {
  id: string;
  project_id: string;
  task_id: string | null;
  handoff_id: string | null;
  command: string;
  exit_code: number;
  output_excerpt: string;
  trust_tier: TrustTier;
  duration_ms: number;
  created_at: string;
}

export interface FileChange {
  status: FileChangeStatus;
  path: string;
  old_path: string | null;
}

export interface DiffResult {
  from_sha: string;
  to_sha: string;
  files_changed: FileChange[];
  diff_stat: string;
  unified_diff: string;
  truncated: boolean;
  total_bytes: number;
}

export interface TaskWithMetricsDto {
  task: Task;
  metrics: TaskMetrics;
}

export interface PendingReviewCardDto {
  review: Review;
  handoff: Handoff;
  task: Task;
  verifications: Verification[];
  diff_stat: string;
  files_changed: FileChange[];
}

export interface HandoffSummaryDto {
  handoff: Handoff;
  task_title: string;
  verification_passed: number;
  verification_total: number;
  runner_verified_count: number;
  pending_review_count: number;
}

export interface ProjectOverviewDto {
  project: Project;
  latest_snapshot: Snapshot | null;
  tasks: TaskWithMetricsDto[];
  pending_reviews: PendingReviewCardDto[];
  recent_handoffs: HandoffSummaryDto[];
  snapshots: Snapshot[];
}

export interface HandoffDetailDto {
  handoff: Handoff;
  task: Task;
  diff: DiffResult | null;
  verifications: Verification[];
  events: EventRecord[];
  reviews: Review[];
}
