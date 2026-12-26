use std::path::Path;
use std::str::FromStr;
use std::time::Duration;

use chrono::Utc;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::{FromRow, SqlitePool};
use uuid::Uuid;

use crate::error::CoreError;
use crate::models::{
    CreateHandoff, CreateReview, CreateTask, EdgeRelation, Event, EventType, GraphEdge, Handoff,
    HumanStatus, NewGraphEdge, NodeType, Project, RecordEvent, RecordSnapshot, RecordVerification,
    Review, Snapshot, Task, TaskMetrics, TaskStatus, TelemetrySource, TrustTier, Verification,
};

const INSERT_PROJECT_SQL: &str = "INSERT INTO projects (id, name, root_path, shadow_repo_path, created_at) \
     VALUES (?, ?, ?, ?, ?)";
const SELECT_PROJECT_BY_ID_SQL: &str = "SELECT id, name, root_path, shadow_repo_path, created_at \
     FROM projects WHERE id = ?";
const SELECT_PROJECT_BY_PATH_SQL: &str = "SELECT id, name, root_path, shadow_repo_path, created_at \
     FROM projects WHERE root_path = ?";
const LIST_PROJECTS_SQL: &str = "SELECT id, name, root_path, shadow_repo_path, created_at \
     FROM projects ORDER BY created_at DESC, rowid DESC";

const INSERT_TASK_SQL: &str = "INSERT INTO tasks \
     (id, project_id, title, goal, status, progress_pct, created_by_agent, created_at, completed_at) \
     VALUES (?, ?, ?, ?, ?, ?, ?, ?, NULL)";
const SELECT_TASK_BY_ID_SQL: &str = "SELECT id, project_id, title, goal, status, progress_pct, \
     created_by_agent, created_at, completed_at FROM tasks WHERE id = ?";
const UPDATE_TASK_STATUS_SQL: &str = "UPDATE tasks \
     SET status = ?, progress_pct = ?, \
     completed_at = CASE WHEN ? = 'done' THEN COALESCE(completed_at, ?) ELSE NULL END \
     WHERE id = ?";
const LIST_TASKS_BY_PROJECT_SQL: &str = "SELECT id, project_id, title, goal, status, progress_pct, \
     created_by_agent, created_at, completed_at FROM tasks \
     WHERE project_id = ? ORDER BY created_at ASC, rowid ASC";
const SELECT_ACTIVE_TASK_BY_PROJECT_SQL: &str = "SELECT id, project_id, title, goal, status, progress_pct, \
     created_by_agent, created_at, completed_at FROM tasks \
     WHERE project_id = ? AND status = 'in_progress' ORDER BY created_at DESC, rowid DESC LIMIT 1";

const INSERT_SNAPSHOT_SQL: &str = "INSERT INTO snapshots \
     (id, project_id, task_id, parent_snapshot_id, commit_sha, ref_name, files_changed_json, diff_stat, created_at) \
     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)";
const SELECT_SNAPSHOT_BY_ID_SQL: &str = "SELECT id, project_id, task_id, parent_snapshot_id, \
     commit_sha, ref_name, files_changed_json, diff_stat, created_at FROM snapshots WHERE id = ?";
const LIST_SNAPSHOTS_BY_TASK_SQL: &str = "SELECT id, project_id, task_id, parent_snapshot_id, \
     commit_sha, ref_name, files_changed_json, diff_stat, created_at FROM snapshots \
     WHERE task_id = ? ORDER BY created_at ASC, rowid ASC";
const LIST_SNAPSHOTS_BY_PROJECT_SQL: &str = "SELECT id, project_id, task_id, parent_snapshot_id, \
     commit_sha, ref_name, files_changed_json, diff_stat, created_at FROM snapshots \
     WHERE project_id = ? ORDER BY created_at ASC, rowid ASC";
const SELECT_LATEST_SNAPSHOT_BY_PROJECT_SQL: &str = "SELECT id, project_id, task_id, parent_snapshot_id, \
     commit_sha, ref_name, files_changed_json, diff_stat, created_at FROM snapshots \
     WHERE project_id = ? ORDER BY created_at DESC, rowid DESC LIMIT 1";

const INSERT_EVENT_SQL: &str = "INSERT INTO events \
     (id, project_id, task_id, snapshot_id, event_type, agent_id, content, metadata_json, telemetry_source, created_at) \
     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)";
const SELECT_EVENT_BY_ID_SQL: &str = "SELECT id, project_id, task_id, snapshot_id, event_type, \
     agent_id, content, metadata_json, telemetry_source, created_at FROM events WHERE id = ?";
const LIST_EVENTS_BY_TASK_SQL: &str = "SELECT id, project_id, task_id, snapshot_id, event_type, \
     agent_id, content, metadata_json, telemetry_source, created_at FROM events \
     WHERE task_id = ? ORDER BY created_at ASC, rowid ASC";
const LIST_EVENTS_BY_PROJECT_SQL: &str = "SELECT id, project_id, task_id, snapshot_id, event_type, \
     agent_id, content, metadata_json, telemetry_source, created_at FROM events \
     WHERE project_id = ? ORDER BY created_at ASC, rowid ASC";
const SELECT_LATEST_PROMPT_BY_TASK_SQL: &str = "SELECT id, project_id, task_id, snapshot_id, event_type, \
     agent_id, content, metadata_json, telemetry_source, created_at FROM events \
     WHERE task_id = ? AND event_type = 'prompt' ORDER BY created_at DESC, rowid DESC LIMIT 1";

const INSERT_HANDOFF_SQL: &str = "INSERT INTO handoffs \
     (id, project_id, task_id, from_agent, before_snapshot_id, after_snapshot_id, summary, \
     decisions_json, open_questions_json, proposed_next_step, expected_files_json, created_at) \
     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)";
const SELECT_HANDOFF_BY_ID_SQL: &str = "SELECT id, project_id, task_id, from_agent, \
     before_snapshot_id, after_snapshot_id, summary, decisions_json, open_questions_json, \
     proposed_next_step, expected_files_json, created_at \
     FROM handoffs WHERE id = ?";
const LIST_HANDOFFS_BY_TASK_SQL: &str = "SELECT id, project_id, task_id, from_agent, \
     before_snapshot_id, after_snapshot_id, summary, decisions_json, open_questions_json, \
     proposed_next_step, expected_files_json, created_at \
     FROM handoffs WHERE task_id = ? ORDER BY created_at ASC, rowid ASC";
const SELECT_LATEST_HANDOFF_BY_TASK_SQL: &str = "SELECT id, project_id, task_id, from_agent, \
     before_snapshot_id, after_snapshot_id, summary, decisions_json, open_questions_json, \
     proposed_next_step, expected_files_json, created_at \
     FROM handoffs WHERE task_id = ? ORDER BY created_at DESC, rowid DESC LIMIT 1";
const SELECT_LATEST_HANDOFF_BY_PROJECT_SQL: &str = "SELECT id, project_id, task_id, from_agent, \
     before_snapshot_id, after_snapshot_id, summary, decisions_json, open_questions_json, \
     proposed_next_step, expected_files_json, created_at \
     FROM handoffs WHERE project_id = ? ORDER BY created_at DESC, rowid DESC LIMIT 1";
const LIST_HANDOFFS_BY_PROJECT_SQL: &str = "SELECT id, project_id, task_id, from_agent, \
     before_snapshot_id, after_snapshot_id, summary, decisions_json, open_questions_json, \
     proposed_next_step, expected_files_json, created_at \
     FROM handoffs WHERE project_id = ? ORDER BY created_at DESC, rowid DESC";

const INSERT_VERIFICATION_SQL: &str = "INSERT INTO verifications \
     (id, project_id, task_id, handoff_id, command, exit_code, output_excerpt, trust_tier, duration_ms, created_at) \
     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)";
const SELECT_VERIFICATION_BY_ID_SQL: &str = "SELECT id, project_id, task_id, handoff_id, command, \
     exit_code, output_excerpt, trust_tier, duration_ms, created_at \
     FROM verifications WHERE id = ?";
const ATTACH_UNLINKED_VERIFICATIONS_SQL: &str = "UPDATE verifications \
     SET handoff_id = ? WHERE task_id = ? AND handoff_id IS NULL";
const LIST_VERIFICATIONS_BY_HANDOFF_SQL: &str = "SELECT id, project_id, task_id, handoff_id, command, \
     exit_code, output_excerpt, trust_tier, duration_ms, created_at \
     FROM verifications WHERE handoff_id = ? ORDER BY created_at ASC, rowid ASC";
const LIST_VERIFICATIONS_BY_TASK_SQL: &str = "SELECT id, project_id, task_id, handoff_id, command, \
     exit_code, output_excerpt, trust_tier, duration_ms, created_at \
     FROM verifications WHERE task_id = ? ORDER BY created_at ASC, rowid ASC";
const LIST_VERIFICATIONS_BY_PROJECT_SQL: &str = "SELECT id, project_id, task_id, handoff_id, command, \
     exit_code, output_excerpt, trust_tier, duration_ms, created_at \
     FROM verifications WHERE project_id = ? ORDER BY created_at ASC, rowid ASC";

const INSERT_REVIEW_SQL: &str = "INSERT INTO reviews \
     (id, handoff_id, reviewer_agent, feedback, proposed_instructions, expected_outcome, \
     expected_files_json, risk_notes, human_status, human_final_instructions, resolved_snapshot_id, created_at, reviewed_at) \
     VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'pending', NULL, NULL, ?, NULL)";
const SELECT_REVIEW_BY_ID_SQL: &str = "SELECT id, handoff_id, reviewer_agent, feedback, \
     proposed_instructions, expected_outcome, expected_files_json, risk_notes, human_status, \
     human_final_instructions, resolved_snapshot_id, created_at, reviewed_at \
     FROM reviews WHERE id = ?";
const LIST_PENDING_REVIEWS_SQL: &str = "SELECT r.id, r.handoff_id, r.reviewer_agent, r.feedback, \
     r.proposed_instructions, r.expected_outcome, r.expected_files_json, r.risk_notes, \
     r.human_status, r.human_final_instructions, r.resolved_snapshot_id, r.created_at, r.reviewed_at \
     FROM reviews r \
     INNER JOIN handoffs h ON h.id = r.handoff_id \
     WHERE h.project_id = ? AND r.human_status = 'pending' \
     ORDER BY r.created_at ASC, r.rowid ASC";
const LIST_REVIEWS_BY_PROJECT_SQL: &str = "SELECT r.id, r.handoff_id, r.reviewer_agent, r.feedback, \
     r.proposed_instructions, r.expected_outcome, r.expected_files_json, r.risk_notes, \
     r.human_status, r.human_final_instructions, r.resolved_snapshot_id, r.created_at, r.reviewed_at \
     FROM reviews r \
     INNER JOIN handoffs h ON h.id = r.handoff_id \
     WHERE h.project_id = ? \
     ORDER BY r.created_at ASC, r.rowid ASC";
const LIST_REVIEWS_BY_TASK_SQL: &str = "SELECT r.id, r.handoff_id, r.reviewer_agent, r.feedback, \
     r.proposed_instructions, r.expected_outcome, r.expected_files_json, r.risk_notes, \
     r.human_status, r.human_final_instructions, r.resolved_snapshot_id, r.created_at, r.reviewed_at \
     FROM reviews r \
     INNER JOIN handoffs h ON h.id = r.handoff_id \
     WHERE h.task_id = ? \
     ORDER BY r.created_at ASC, r.rowid ASC";
const DECIDE_REVIEW_SQL: &str = "UPDATE reviews \
     SET human_status = ?, human_final_instructions = ?, resolved_snapshot_id = ?, reviewed_at = ? \
     WHERE id = ? AND human_status = 'pending'";
const SELECT_APPROVED_REVIEWS_FOR_TASK_SQL: &str = "SELECT r.id, r.handoff_id, r.reviewer_agent, r.feedback, \
     r.proposed_instructions, r.expected_outcome, r.expected_files_json, r.risk_notes, \
     r.human_status, r.human_final_instructions, r.resolved_snapshot_id, r.created_at, r.reviewed_at \
     FROM reviews r \
     INNER JOIN handoffs h ON h.id = r.handoff_id \
     WHERE h.task_id = ? AND r.human_status IN ('approved', 'edited') \
     ORDER BY r.reviewed_at ASC, r.rowid ASC";

const INSERT_GRAPH_EDGE_SQL: &str = "INSERT OR IGNORE INTO graph_edges \
     (id, project_id, from_type, from_id, to_type, to_id, relation, weight, created_at) \
     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)";
const SELECT_GRAPH_EDGE_BY_KEY_SQL: &str = "SELECT id, project_id, from_type, from_id, to_type, \
     to_id, relation, weight, created_at FROM graph_edges \
     WHERE project_id = ? AND from_type = ? AND from_id = ? AND to_type = ? AND to_id = ? AND relation = ?";
const LIST_GRAPH_EDGES_BY_PROJECT_SQL: &str = "SELECT id, project_id, from_type, from_id, to_type, \
     to_id, relation, weight, created_at FROM graph_edges \
     WHERE project_id = ? ORDER BY created_at ASC, rowid ASC";

const SELECT_TASK_METRICS_SQL: &str = "SELECT \
     COALESCE((SELECT COUNT(*) FROM events WHERE task_id = ? AND event_type = 'prompt'), 0) AS prompt_count, \
     COALESCE((SELECT COUNT(*) FROM events WHERE task_id = ? AND event_type = 'error'), 0) AS error_count, \
     COALESCE((SELECT COUNT(*) FROM events WHERE task_id = ? AND telemetry_source = 'hook'), 0) AS hook_verified_count, \
     COALESCE((SELECT COUNT(*) FROM events WHERE task_id = ? AND telemetry_source IN ('mcp', 'manual')), 0) AS self_reported_count, \
     COALESCE((SELECT COUNT(*) FROM handoffs WHERE task_id = ?), 0) AS handoff_count, \
     COALESCE((SELECT COUNT(*) FROM reviews r INNER JOIN handoffs h ON h.id = r.handoff_id \
         WHERE h.task_id = ? AND r.human_status = 'pending'), 0) AS pending_review_count";

/// Async SQLite storage handle for `relaytrace-core`.
#[derive(Clone, Debug)]
pub struct Database {
    pool: SqlitePool,
}

impl Database {
    /// Opens or creates a file-backed SQLite database in WAL mode with foreign keys enabled.
    pub async fn open(path: &Path) -> Result<Self, CoreError> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }

        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .foreign_keys(true)
            .journal_mode(SqliteJournalMode::Wal)
            .busy_timeout(Duration::from_secs(5));

        let pool = SqlitePoolOptions::new().connect_with(options).await?;
        sqlx::migrate!("./migrations").run(&pool).await?;
        tracing::debug!(path = %path.display(), "opened relaytrace sqlite database");
        Ok(Self { pool })
    }

    /// Opens an isolated single-connection in-memory SQLite database with foreign keys enabled.
    pub async fn open_in_memory() -> Result<Self, CoreError> {
        let options = SqliteConnectOptions::from_str("sqlite::memory:")?.foreign_keys(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await?;
        sqlx::migrate!("./migrations").run(&pool).await?;
        tracing::debug!("opened in-memory relaytrace sqlite database");
        Ok(Self { pool })
    }

    /// Returns a reference to the underlying SQLite connection pool.
    #[must_use]
    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    pub async fn create_project(
        &self,
        name: &str,
        root_path: &str,
        shadow_repo_path: &str,
    ) -> Result<Project, CoreError> {
        let id = new_id();
        self.create_project_with_id(&id, name, root_path, shadow_repo_path)
            .await
    }

    pub async fn create_project_with_id(
        &self,
        id: &str,
        name: &str,
        root_path: &str,
        shadow_repo_path: &str,
    ) -> Result<Project, CoreError> {
        let created_at = now_rfc3339();
        sqlx::query(INSERT_PROJECT_SQL)
            .bind(id)
            .bind(name)
            .bind(root_path)
            .bind(shadow_repo_path)
            .bind(&created_at)
            .execute(&self.pool)
            .await?;

        self.get_project_by_id(id).await
    }

    pub async fn get_project_by_id(&self, project_id: &str) -> Result<Project, CoreError> {
        let row = sqlx::query_as::<_, ProjectRow>(SELECT_PROJECT_BY_ID_SQL)
            .bind(project_id)
            .fetch_optional(&self.pool)
            .await?
            .ok_or_else(|| CoreError::NotFound(format!("project {project_id}")))?;
        Ok(row.into())
    }

    pub async fn get_project_by_path(&self, root_path: &str) -> Result<Project, CoreError> {
        let row = sqlx::query_as::<_, ProjectRow>(SELECT_PROJECT_BY_PATH_SQL)
            .bind(root_path)
            .fetch_optional(&self.pool)
            .await?
            .ok_or_else(|| CoreError::NotFound(format!("project at path {root_path}")))?;
        Ok(row.into())
    }

    pub async fn list_projects(&self) -> Result<Vec<Project>, CoreError> {
        let rows = sqlx::query_as::<_, ProjectRow>(LIST_PROJECTS_SQL)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    pub async fn create_task(&self, input: CreateTask) -> Result<Task, CoreError> {
        let id = new_id();
        let created_at = now_rfc3339();
        sqlx::query(INSERT_TASK_SQL)
            .bind(&id)
            .bind(&input.project_id)
            .bind(&input.title)
            .bind(&input.goal)
            .bind(TaskStatus::Open.as_str())
            .bind(0_i64)
            .bind(&input.created_by_agent)
            .bind(&created_at)
            .execute(&self.pool)
            .await?;

        self.get_task(&id).await
    }

    pub async fn get_task(&self, task_id: &str) -> Result<Task, CoreError> {
        let row = sqlx::query_as::<_, TaskRow>(SELECT_TASK_BY_ID_SQL)
            .bind(task_id)
            .fetch_optional(&self.pool)
            .await?
            .ok_or_else(|| CoreError::NotFound(format!("task {task_id}")))?;
        row.try_into()
    }

    pub async fn update_task_status(
        &self,
        task_id: &str,
        status: TaskStatus,
        progress_pct: i64,
    ) -> Result<Task, CoreError> {
        if !(0..=100).contains(&progress_pct) {
            return Err(CoreError::InvalidState(format!(
                "progress_pct must be between 0 and 100, got {progress_pct}"
            )));
        }

        let now = now_rfc3339();
        let status_str = status.as_str();
        let result = sqlx::query(UPDATE_TASK_STATUS_SQL)
            .bind(status_str)
            .bind(progress_pct)
            .bind(status_str)
            .bind(&now)
            .bind(task_id)
            .execute(&self.pool)
            .await?;

        if result.rows_affected() == 0 {
            return Err(CoreError::NotFound(format!("task {task_id}")));
        }

        self.get_task(task_id).await
    }

    pub async fn list_tasks(&self, project_id: &str) -> Result<Vec<Task>, CoreError> {
        let rows = sqlx::query_as::<_, TaskRow>(LIST_TASKS_BY_PROJECT_SQL)
            .bind(project_id)
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    /// Returns the most recently created `in_progress` task for a project, if any.
    pub async fn get_active_task_for_project(
        &self,
        project_id: &str,
    ) -> Result<Option<Task>, CoreError> {
        let row = sqlx::query_as::<_, TaskRow>(SELECT_ACTIVE_TASK_BY_PROJECT_SQL)
            .bind(project_id)
            .fetch_optional(&self.pool)
            .await?;
        row.map(TryInto::try_into).transpose()
    }

    pub async fn record_snapshot(&self, input: RecordSnapshot) -> Result<Snapshot, CoreError> {
        let id = new_id();
        self.record_snapshot_with_id(&id, input).await
    }

    pub async fn record_snapshot_with_id(
        &self,
        id: &str,
        input: RecordSnapshot,
    ) -> Result<Snapshot, CoreError> {
        let created_at = now_rfc3339();
        let files_changed_json = serde_json::to_string(&input.files_changed)?;
        sqlx::query(INSERT_SNAPSHOT_SQL)
            .bind(id)
            .bind(&input.project_id)
            .bind(&input.task_id)
            .bind(&input.parent_snapshot_id)
            .bind(&input.commit_sha)
            .bind(&input.ref_name)
            .bind(&files_changed_json)
            .bind(&input.diff_stat)
            .bind(&created_at)
            .execute(&self.pool)
            .await?;

        self.get_snapshot(id).await
    }

    pub async fn get_snapshot(&self, snapshot_id: &str) -> Result<Snapshot, CoreError> {
        let row = sqlx::query_as::<_, SnapshotRow>(SELECT_SNAPSHOT_BY_ID_SQL)
            .bind(snapshot_id)
            .fetch_optional(&self.pool)
            .await?
            .ok_or_else(|| CoreError::NotFound(format!("snapshot {snapshot_id}")))?;
        row.try_into()
    }

    pub async fn get_latest_snapshot_for_project(
        &self,
        project_id: &str,
    ) -> Result<Option<Snapshot>, CoreError> {
        let row = sqlx::query_as::<_, SnapshotRow>(SELECT_LATEST_SNAPSHOT_BY_PROJECT_SQL)
            .bind(project_id)
            .fetch_optional(&self.pool)
            .await?;
        row.map(TryInto::try_into).transpose()
    }

    pub async fn list_snapshots_for_task(&self, task_id: &str) -> Result<Vec<Snapshot>, CoreError> {
        let rows = sqlx::query_as::<_, SnapshotRow>(LIST_SNAPSHOTS_BY_TASK_SQL)
            .bind(task_id)
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    pub async fn list_snapshots_for_project(
        &self,
        project_id: &str,
    ) -> Result<Vec<Snapshot>, CoreError> {
        let rows = sqlx::query_as::<_, SnapshotRow>(LIST_SNAPSHOTS_BY_PROJECT_SQL)
            .bind(project_id)
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    pub async fn record_event(&self, input: RecordEvent) -> Result<Event, CoreError> {
        serde_json::from_str::<serde_json::Value>(&input.metadata_json)?;
        let id = new_id();
        let created_at = now_rfc3339();
        sqlx::query(INSERT_EVENT_SQL)
            .bind(&id)
            .bind(&input.project_id)
            .bind(&input.task_id)
            .bind(&input.snapshot_id)
            .bind(input.event_type.as_str())
            .bind(&input.agent_id)
            .bind(&input.content)
            .bind(&input.metadata_json)
            .bind(input.telemetry_source.as_str())
            .bind(&created_at)
            .execute(&self.pool)
            .await?;

        let row = sqlx::query_as::<_, EventRow>(SELECT_EVENT_BY_ID_SQL)
            .bind(&id)
            .fetch_optional(&self.pool)
            .await?
            .ok_or_else(|| CoreError::NotFound(format!("event {id}")))?;
        row.try_into()
    }

    pub async fn list_events_for_task(&self, task_id: &str) -> Result<Vec<Event>, CoreError> {
        let rows = sqlx::query_as::<_, EventRow>(LIST_EVENTS_BY_TASK_SQL)
            .bind(task_id)
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    pub async fn list_events_for_project(&self, project_id: &str) -> Result<Vec<Event>, CoreError> {
        let rows = sqlx::query_as::<_, EventRow>(LIST_EVENTS_BY_PROJECT_SQL)
            .bind(project_id)
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    pub async fn get_latest_prompt_for_task(
        &self,
        task_id: &str,
    ) -> Result<Option<Event>, CoreError> {
        let row = sqlx::query_as::<_, EventRow>(SELECT_LATEST_PROMPT_BY_TASK_SQL)
            .bind(task_id)
            .fetch_optional(&self.pool)
            .await?;
        row.map(TryInto::try_into).transpose()
    }

    pub async fn create_handoff(&self, input: CreateHandoff) -> Result<Handoff, CoreError> {
        let id = new_id();
        let created_at = now_rfc3339();
        let decisions_json = serde_json::to_string(&input.decisions)?;
        let open_questions_json = serde_json::to_string(&input.open_questions)?;
        let expected_files_json = serde_json::to_string(&input.expected_files)?;
        sqlx::query(INSERT_HANDOFF_SQL)
            .bind(&id)
            .bind(&input.project_id)
            .bind(&input.task_id)
            .bind(&input.from_agent)
            .bind(&input.before_snapshot_id)
            .bind(&input.after_snapshot_id)
            .bind(&input.summary)
            .bind(&decisions_json)
            .bind(&open_questions_json)
            .bind(&input.proposed_next_step)
            .bind(&expected_files_json)
            .bind(&created_at)
            .execute(&self.pool)
            .await?;

        self.get_handoff(&id).await
    }

    pub async fn get_handoff(&self, handoff_id: &str) -> Result<Handoff, CoreError> {
        let row = sqlx::query_as::<_, HandoffRow>(SELECT_HANDOFF_BY_ID_SQL)
            .bind(handoff_id)
            .fetch_optional(&self.pool)
            .await?
            .ok_or_else(|| CoreError::NotFound(format!("handoff {handoff_id}")))?;
        row.try_into()
    }

    pub async fn list_handoffs_for_task(&self, task_id: &str) -> Result<Vec<Handoff>, CoreError> {
        let rows = sqlx::query_as::<_, HandoffRow>(LIST_HANDOFFS_BY_TASK_SQL)
            .bind(task_id)
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    pub async fn get_latest_handoff_for_task(
        &self,
        task_id: &str,
    ) -> Result<Option<Handoff>, CoreError> {
        let row = sqlx::query_as::<_, HandoffRow>(SELECT_LATEST_HANDOFF_BY_TASK_SQL)
            .bind(task_id)
            .fetch_optional(&self.pool)
            .await?;
        row.map(TryInto::try_into).transpose()
    }

    pub async fn get_latest_handoff_for_project(
        &self,
        project_id: &str,
    ) -> Result<Option<Handoff>, CoreError> {
        let row = sqlx::query_as::<_, HandoffRow>(SELECT_LATEST_HANDOFF_BY_PROJECT_SQL)
            .bind(project_id)
            .fetch_optional(&self.pool)
            .await?;
        row.map(TryInto::try_into).transpose()
    }

    pub async fn list_handoffs_for_project(
        &self,
        project_id: &str,
    ) -> Result<Vec<Handoff>, CoreError> {
        let rows = sqlx::query_as::<_, HandoffRow>(LIST_HANDOFFS_BY_PROJECT_SQL)
            .bind(project_id)
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    pub async fn record_verification(
        &self,
        input: RecordVerification,
    ) -> Result<Verification, CoreError> {
        let id = new_id();
        let created_at = now_rfc3339();
        sqlx::query(INSERT_VERIFICATION_SQL)
            .bind(&id)
            .bind(&input.project_id)
            .bind(&input.task_id)
            .bind(&input.handoff_id)
            .bind(&input.command)
            .bind(input.exit_code)
            .bind(&input.output_excerpt)
            .bind(input.trust_tier.as_str())
            .bind(input.duration_ms)
            .bind(&created_at)
            .execute(&self.pool)
            .await?;

        let row = sqlx::query_as::<_, VerificationRow>(SELECT_VERIFICATION_BY_ID_SQL)
            .bind(&id)
            .fetch_optional(&self.pool)
            .await?
            .ok_or_else(|| CoreError::NotFound(format!("verification {id}")))?;
        row.try_into()
    }

    /// Attaches all unlinked verifications for `task_id` to `handoff_id`.
    pub async fn attach_unlinked_verifications_to_handoff(
        &self,
        task_id: &str,
        handoff_id: &str,
    ) -> Result<u64, CoreError> {
        let result = sqlx::query(ATTACH_UNLINKED_VERIFICATIONS_SQL)
            .bind(handoff_id)
            .bind(task_id)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected())
    }

    pub async fn list_verifications_for_handoff(
        &self,
        handoff_id: &str,
    ) -> Result<Vec<Verification>, CoreError> {
        let rows = sqlx::query_as::<_, VerificationRow>(LIST_VERIFICATIONS_BY_HANDOFF_SQL)
            .bind(handoff_id)
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    pub async fn list_verifications_for_task(
        &self,
        task_id: &str,
    ) -> Result<Vec<Verification>, CoreError> {
        let rows = sqlx::query_as::<_, VerificationRow>(LIST_VERIFICATIONS_BY_TASK_SQL)
            .bind(task_id)
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    pub async fn list_verifications_for_project(
        &self,
        project_id: &str,
    ) -> Result<Vec<Verification>, CoreError> {
        let rows = sqlx::query_as::<_, VerificationRow>(LIST_VERIFICATIONS_BY_PROJECT_SQL)
            .bind(project_id)
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    pub async fn create_review(&self, input: CreateReview) -> Result<Review, CoreError> {
        let id = new_id();
        let created_at = now_rfc3339();
        let expected_files_json = serde_json::to_string(&input.expected_files)?;
        sqlx::query(INSERT_REVIEW_SQL)
            .bind(&id)
            .bind(&input.handoff_id)
            .bind(&input.reviewer_agent)
            .bind(&input.feedback)
            .bind(&input.proposed_instructions)
            .bind(&input.expected_outcome)
            .bind(&expected_files_json)
            .bind(&input.risk_notes)
            .bind(&created_at)
            .execute(&self.pool)
            .await?;

        self.get_review(&id).await
    }

    pub async fn get_review(&self, review_id: &str) -> Result<Review, CoreError> {
        let row = sqlx::query_as::<_, ReviewRow>(SELECT_REVIEW_BY_ID_SQL)
            .bind(review_id)
            .fetch_optional(&self.pool)
            .await?
            .ok_or_else(|| CoreError::NotFound(format!("review {review_id}")))?;
        row.try_into()
    }

    pub async fn list_pending_reviews(&self, project_id: &str) -> Result<Vec<Review>, CoreError> {
        let rows = sqlx::query_as::<_, ReviewRow>(LIST_PENDING_REVIEWS_SQL)
            .bind(project_id)
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    pub async fn list_reviews_for_project(
        &self,
        project_id: &str,
    ) -> Result<Vec<Review>, CoreError> {
        let rows = sqlx::query_as::<_, ReviewRow>(LIST_REVIEWS_BY_PROJECT_SQL)
            .bind(project_id)
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    pub async fn list_reviews_for_task(&self, task_id: &str) -> Result<Vec<Review>, CoreError> {
        let rows = sqlx::query_as::<_, ReviewRow>(LIST_REVIEWS_BY_TASK_SQL)
            .bind(task_id)
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    /// Transitions a pending review to an approved, edited, or rejected human decision.
    pub async fn decide_review(
        &self,
        review_id: &str,
        decision: HumanStatus,
        final_instructions: Option<String>,
        resolved_snapshot_id: Option<String>,
    ) -> Result<Review, CoreError> {
        if decision == HumanStatus::Pending {
            return Err(CoreError::InvalidState(
                "cannot set review decision back to pending".to_string(),
            ));
        }

        let mut tx = self.pool.begin().await?;
        let current_row = sqlx::query_as::<_, ReviewRow>(SELECT_REVIEW_BY_ID_SQL)
            .bind(review_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| CoreError::NotFound(format!("review {review_id}")))?;
        let current: Review = current_row.try_into()?;

        if current.human_status != HumanStatus::Pending {
            return Err(CoreError::InvalidState(format!(
                "review {review_id} is already decided with status {}",
                current.human_status
            )));
        }

        let resolved_instructions = match decision {
            HumanStatus::Edited => match final_instructions {
                Some(text) if !text.trim().is_empty() => Some(text),
                _ => {
                    return Err(CoreError::InvalidState(
                        "edited review requires non-empty final_instructions".to_string(),
                    ));
                }
            },
            HumanStatus::Approved => final_instructions.or(Some(current.proposed_instructions)),
            HumanStatus::Rejected => final_instructions,
            HumanStatus::Pending => {
                return Err(CoreError::InvalidState(
                    "cannot set review decision back to pending".to_string(),
                ));
            }
        };

        let reviewed_at = now_rfc3339();
        let result = sqlx::query(DECIDE_REVIEW_SQL)
            .bind(decision.as_str())
            .bind(&resolved_instructions)
            .bind(&resolved_snapshot_id)
            .bind(&reviewed_at)
            .bind(review_id)
            .execute(&mut *tx)
            .await?;

        if result.rows_affected() != 1 {
            return Err(CoreError::InvalidState(format!(
                "review {review_id} could not be transitioned from pending"
            )));
        }

        let updated_row = sqlx::query_as::<_, ReviewRow>(SELECT_REVIEW_BY_ID_SQL)
            .bind(review_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| CoreError::NotFound(format!("review {review_id}")))?;
        tx.commit().await?;
        tracing::debug!(review_id, decision = decision.as_str(), "decided review");
        updated_row.try_into()
    }

    /// Returns only reviews explicitly approved or edited by a human for the given task.
    pub async fn get_approved_reviews_for_task(
        &self,
        task_id: &str,
    ) -> Result<Vec<Review>, CoreError> {
        let rows = sqlx::query_as::<_, ReviewRow>(SELECT_APPROVED_REVIEWS_FOR_TASK_SQL)
            .bind(task_id)
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    /// Inserts a graph edge idempotently, returning the newly created or existing edge.
    pub async fn add_graph_edge(&self, input: NewGraphEdge) -> Result<GraphEdge, CoreError> {
        if !input.weight.is_finite() {
            return Err(CoreError::InvalidState(format!(
                "edge weight must be finite, got {}",
                input.weight
            )));
        }

        let id = new_id();
        let created_at = now_rfc3339();
        let mut tx = self.pool.begin().await?;
        sqlx::query(INSERT_GRAPH_EDGE_SQL)
            .bind(&id)
            .bind(&input.project_id)
            .bind(input.from_type.as_str())
            .bind(&input.from_id)
            .bind(input.to_type.as_str())
            .bind(&input.to_id)
            .bind(input.relation.as_str())
            .bind(input.weight)
            .bind(&created_at)
            .execute(&mut *tx)
            .await?;

        let row = sqlx::query_as::<_, GraphEdgeRow>(SELECT_GRAPH_EDGE_BY_KEY_SQL)
            .bind(&input.project_id)
            .bind(input.from_type.as_str())
            .bind(&input.from_id)
            .bind(input.to_type.as_str())
            .bind(&input.to_id)
            .bind(input.relation.as_str())
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| CoreError::NotFound("graph edge after insert".to_string()))?;
        tx.commit().await?;
        row.try_into()
    }

    pub async fn list_graph_edges(&self, project_id: &str) -> Result<Vec<GraphEdge>, CoreError> {
        let rows = sqlx::query_as::<_, GraphEdgeRow>(LIST_GRAPH_EDGES_BY_PROJECT_SQL)
            .bind(project_id)
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    pub async fn get_task_metrics(&self, task_id: &str) -> Result<TaskMetrics, CoreError> {
        let _ = self.get_task(task_id).await?;
        let row = sqlx::query_as::<_, TaskMetricsRow>(SELECT_TASK_METRICS_SQL)
            .bind(task_id)
            .bind(task_id)
            .bind(task_id)
            .bind(task_id)
            .bind(task_id)
            .bind(task_id)
            .fetch_one(&self.pool)
            .await?;
        Ok(row.into())
    }
}

fn new_id() -> String {
    Uuid::new_v4().to_string()
}

fn now_rfc3339() -> String {
    Utc::now().to_rfc3339()
}

#[derive(FromRow)]
struct ProjectRow {
    id: String,
    name: String,
    root_path: String,
    shadow_repo_path: String,
    created_at: String,
}

impl From<ProjectRow> for Project {
    fn from(row: ProjectRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            root_path: row.root_path,
            shadow_repo_path: row.shadow_repo_path,
            created_at: row.created_at,
        }
    }
}

#[derive(FromRow)]
struct TaskRow {
    id: String,
    project_id: String,
    title: String,
    goal: String,
    status: String,
    progress_pct: i64,
    created_by_agent: String,
    created_at: String,
    completed_at: Option<String>,
}

impl TryFrom<TaskRow> for Task {
    type Error = CoreError;

    fn try_from(row: TaskRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: row.id,
            project_id: row.project_id,
            title: row.title,
            goal: row.goal,
            status: TaskStatus::from_str(&row.status)?,
            progress_pct: row.progress_pct,
            created_by_agent: row.created_by_agent,
            created_at: row.created_at,
            completed_at: row.completed_at,
        })
    }
}

#[derive(FromRow)]
struct SnapshotRow {
    id: String,
    project_id: String,
    task_id: Option<String>,
    parent_snapshot_id: Option<String>,
    commit_sha: String,
    ref_name: String,
    files_changed_json: String,
    diff_stat: String,
    created_at: String,
}

impl TryFrom<SnapshotRow> for Snapshot {
    type Error = CoreError;

    fn try_from(row: SnapshotRow) -> Result<Self, Self::Error> {
        let files_changed = serde_json::from_str(&row.files_changed_json)?;
        Ok(Self {
            id: row.id,
            project_id: row.project_id,
            task_id: row.task_id,
            parent_snapshot_id: row.parent_snapshot_id,
            commit_sha: row.commit_sha,
            ref_name: row.ref_name,
            files_changed,
            diff_stat: row.diff_stat,
            created_at: row.created_at,
        })
    }
}

#[derive(FromRow)]
struct EventRow {
    id: String,
    project_id: String,
    task_id: Option<String>,
    snapshot_id: Option<String>,
    event_type: String,
    agent_id: String,
    content: String,
    metadata_json: String,
    telemetry_source: String,
    created_at: String,
}

impl TryFrom<EventRow> for Event {
    type Error = CoreError;

    fn try_from(row: EventRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: row.id,
            project_id: row.project_id,
            task_id: row.task_id,
            snapshot_id: row.snapshot_id,
            event_type: EventType::from_str(&row.event_type)?,
            agent_id: row.agent_id,
            content: row.content,
            metadata_json: row.metadata_json,
            telemetry_source: TelemetrySource::from_str(&row.telemetry_source)?,
            created_at: row.created_at,
        })
    }
}

#[derive(FromRow)]
struct HandoffRow {
    id: String,
    project_id: String,
    task_id: String,
    from_agent: String,
    before_snapshot_id: Option<String>,
    after_snapshot_id: Option<String>,
    summary: String,
    decisions_json: String,
    open_questions_json: String,
    proposed_next_step: String,
    expected_files_json: String,
    created_at: String,
}

impl TryFrom<HandoffRow> for Handoff {
    type Error = CoreError;

    fn try_from(row: HandoffRow) -> Result<Self, Self::Error> {
        let decisions = serde_json::from_str(&row.decisions_json)?;
        let open_questions = serde_json::from_str(&row.open_questions_json)?;
        let expected_files = serde_json::from_str(&row.expected_files_json)?;
        Ok(Self {
            id: row.id,
            project_id: row.project_id,
            task_id: row.task_id,
            from_agent: row.from_agent,
            before_snapshot_id: row.before_snapshot_id,
            after_snapshot_id: row.after_snapshot_id,
            summary: row.summary,
            decisions,
            open_questions,
            proposed_next_step: row.proposed_next_step,
            expected_files,
            created_at: row.created_at,
        })
    }
}

#[derive(FromRow)]
struct VerificationRow {
    id: String,
    project_id: String,
    task_id: Option<String>,
    handoff_id: Option<String>,
    command: String,
    exit_code: i64,
    output_excerpt: String,
    trust_tier: String,
    duration_ms: i64,
    created_at: String,
}

impl TryFrom<VerificationRow> for Verification {
    type Error = CoreError;

    fn try_from(row: VerificationRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: row.id,
            project_id: row.project_id,
            task_id: row.task_id,
            handoff_id: row.handoff_id,
            command: row.command,
            exit_code: row.exit_code,
            output_excerpt: row.output_excerpt,
            trust_tier: TrustTier::from_str(&row.trust_tier)?,
            duration_ms: row.duration_ms,
            created_at: row.created_at,
        })
    }
}

#[derive(FromRow)]
struct ReviewRow {
    id: String,
    handoff_id: String,
    reviewer_agent: String,
    feedback: String,
    proposed_instructions: String,
    expected_outcome: String,
    expected_files_json: String,
    risk_notes: String,
    human_status: String,
    human_final_instructions: Option<String>,
    resolved_snapshot_id: Option<String>,
    created_at: String,
    reviewed_at: Option<String>,
}

impl TryFrom<ReviewRow> for Review {
    type Error = CoreError;

    fn try_from(row: ReviewRow) -> Result<Self, Self::Error> {
        let expected_files = serde_json::from_str(&row.expected_files_json)?;
        Ok(Self {
            id: row.id,
            handoff_id: row.handoff_id,
            reviewer_agent: row.reviewer_agent,
            feedback: row.feedback,
            proposed_instructions: row.proposed_instructions,
            expected_outcome: row.expected_outcome,
            expected_files,
            risk_notes: row.risk_notes,
            human_status: HumanStatus::from_str(&row.human_status)?,
            human_final_instructions: row.human_final_instructions,
            resolved_snapshot_id: row.resolved_snapshot_id,
            created_at: row.created_at,
            reviewed_at: row.reviewed_at,
        })
    }
}

#[derive(FromRow)]
struct GraphEdgeRow {
    id: String,
    project_id: String,
    from_type: String,
    from_id: String,
    to_type: String,
    to_id: String,
    relation: String,
    weight: f64,
    created_at: String,
}

impl TryFrom<GraphEdgeRow> for GraphEdge {
    type Error = CoreError;

    fn try_from(row: GraphEdgeRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: row.id,
            project_id: row.project_id,
            from_type: NodeType::from_str(&row.from_type)?,
            from_id: row.from_id,
            to_type: NodeType::from_str(&row.to_type)?,
            to_id: row.to_id,
            relation: EdgeRelation::from_str(&row.relation)?,
            weight: row.weight,
            created_at: row.created_at,
        })
    }
}

#[derive(FromRow)]
struct TaskMetricsRow {
    prompt_count: i64,
    error_count: i64,
    hook_verified_count: i64,
    self_reported_count: i64,
    handoff_count: i64,
    pending_review_count: i64,
}

impl From<TaskMetricsRow> for TaskMetrics {
    fn from(row: TaskMetricsRow) -> Self {
        Self {
            prompt_count: row.prompt_count,
            error_count: row.error_count,
            hook_verified_count: row.hook_verified_count,
            self_reported_count: row.self_reported_count,
            handoff_count: row.handoff_count,
            pending_review_count: row.pending_review_count,
        }
    }
}
