use std::path::{Path, PathBuf};
use std::str::FromStr;

use relaytrace_core::{
    BridgeService, CoreError, CreateReview, DiffOptions, DiffResult, Event, FileChange,
    GraphOutput, Handoff, HumanStatus, Project, Review, Snapshot, Task, TaskMetrics,
    TrajectoryExportOptions, TrustTier, Verification,
};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::state::AppState;

const DEFAULT_MAX_DIFF_BYTES: usize = 65_536;
const DEFAULT_VERIFY_TIMEOUT_SECS: u64 = 120;
const DEFAULT_VERIFY_MAX_OUTPUT_BYTES: usize = 16_384;
const DEFAULT_TRAJECTORY_MAX_DIFF_BYTES: usize = 16_384;
const RECENT_HANDOFF_LIMIT: usize = 20;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppInfoDto {
    pub version: String,
    pub home_dir: String,
    pub db_path: String,
    pub snapshots_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskWithMetricsDto {
    pub task: Task,
    pub metrics: TaskMetrics,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingReviewCardDto {
    pub review: Review,
    pub handoff: Handoff,
    pub task: Task,
    pub verifications: Vec<Verification>,
    pub diff_stat: String,
    pub files_changed: Vec<FileChange>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HandoffSummaryDto {
    pub handoff: Handoff,
    pub task_title: String,
    pub verification_passed: usize,
    pub verification_total: usize,
    pub runner_verified_count: usize,
    pub pending_review_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectOverviewDto {
    pub project: Project,
    pub latest_snapshot: Option<Snapshot>,
    pub tasks: Vec<TaskWithMetricsDto>,
    pub pending_reviews: Vec<PendingReviewCardDto>,
    pub recent_handoffs: Vec<HandoffSummaryDto>,
    pub snapshots: Vec<Snapshot>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HandoffDetailDto {
    pub handoff: Handoff,
    pub task: Task,
    pub diff: Option<DiffResult>,
    pub verifications: Vec<Verification>,
    pub events: Vec<Event>,
    pub reviews: Vec<Review>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HandoffPacketDto {
    pub handoff_id: String,
    pub task_id: String,
    pub markdown: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubmitWebReviewInput {
    pub handoff_id: String,
    pub reviewer_agent: String,
    pub feedback: String,
    pub proposed_instructions: String,
    pub expected_outcome: Option<String>,
    pub expected_files: Option<Vec<String>>,
    pub risk_notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunVerificationInput {
    pub project_id: String,
    pub task_id: Option<String>,
    pub program: String,
    pub args: Vec<String>,
    pub timeout_secs: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportTrajectoriesInput {
    pub project_id: String,
    pub only_decided: bool,
    pub max_diff_bytes: Option<usize>,
    pub output_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportTrajectoriesDto {
    pub record_count: usize,
    pub total_bytes: usize,
    pub jsonl: String,
    pub written_path: Option<String>,
}

pub async fn impl_get_app_info(service: &BridgeService) -> Result<AppInfoDto, CoreError> {
    let cfg = service.config();
    Ok(AppInfoDto {
        version: env!("CARGO_PKG_VERSION").to_string(),
        home_dir: cfg.home_dir.display().to_string(),
        db_path: cfg.db_path.display().to_string(),
        snapshots_dir: cfg.snapshots_dir.display().to_string(),
    })
}

pub async fn impl_list_projects(service: &BridgeService) -> Result<Vec<Project>, CoreError> {
    service.db().list_projects().await
}

pub async fn impl_init_project(
    service: &BridgeService,
    root_path: String,
    name: Option<String>,
) -> Result<Project, CoreError> {
    service.init_project(Path::new(&root_path), name).await
}

pub async fn impl_get_project_overview(
    service: &BridgeService,
    project_id: String,
) -> Result<ProjectOverviewDto, CoreError> {
    let db = service.db();
    let project = db.get_project_by_id(&project_id).await?;
    let latest_snapshot = db.get_latest_snapshot_for_project(&project.id).await?;

    let raw_tasks = db.list_tasks(&project.id).await?;
    let mut tasks = Vec::with_capacity(raw_tasks.len());
    for task in raw_tasks {
        let metrics = db.get_task_metrics(&task.id).await?;
        tasks.push(TaskWithMetricsDto { task, metrics });
    }

    let raw_pending = db.list_pending_reviews(&project.id).await?;
    let mut pending_reviews = Vec::with_capacity(raw_pending.len());
    for review in raw_pending {
        let handoff = db.get_handoff(&review.handoff_id).await?;
        let task = db.get_task(&handoff.task_id).await?;
        let verifications = db.list_verifications_for_handoff(&handoff.id).await?;
        let (diff_stat, files_changed) = match handoff.after_snapshot_id.as_deref() {
            Some(after_id) => {
                let diff = service
                    .diff_snapshots(
                        &project.id,
                        handoff.before_snapshot_id.as_deref(),
                        after_id,
                        &DiffOptions::default(),
                    )
                    .await?;
                (diff.diff_stat, diff.files_changed)
            }
            None => (String::new(), Vec::new()),
        };
        pending_reviews.push(PendingReviewCardDto {
            review,
            handoff,
            task,
            verifications,
            diff_stat,
            files_changed,
        });
    }

    let mut raw_handoffs = db.list_handoffs_for_project(&project.id).await?;
    raw_handoffs.truncate(RECENT_HANDOFF_LIMIT);
    let all_reviews = db.list_reviews_for_project(&project.id).await?;
    let mut recent_handoffs = Vec::with_capacity(raw_handoffs.len());
    for handoff in raw_handoffs {
        let task_title = tasks
            .iter()
            .find(|item| item.task.id == handoff.task_id)
            .map(|item| item.task.title.clone())
            .unwrap_or_else(|| "Unknown task".to_string());
        let verifications = db.list_verifications_for_handoff(&handoff.id).await?;
        let verification_total = verifications.len();
        let verification_passed = verifications.iter().filter(|v| v.exit_code == 0).count();
        let runner_verified_count = verifications
            .iter()
            .filter(|v| v.trust_tier == TrustTier::RunnerVerified)
            .count();
        let pending_review_count = all_reviews
            .iter()
            .filter(|r| r.handoff_id == handoff.id && r.human_status == HumanStatus::Pending)
            .count();
        recent_handoffs.push(HandoffSummaryDto {
            handoff,
            task_title,
            verification_passed,
            verification_total,
            runner_verified_count,
            pending_review_count,
        });
    }

    let mut snapshots = db.list_snapshots_for_project(&project.id).await?;
    snapshots.reverse();

    Ok(ProjectOverviewDto {
        project,
        latest_snapshot,
        tasks,
        pending_reviews,
        recent_handoffs,
        snapshots,
    })
}

pub async fn impl_get_handoff_detail(
    service: &BridgeService,
    project_id: String,
    handoff_id: String,
    max_diff_bytes: Option<usize>,
) -> Result<HandoffDetailDto, CoreError> {
    let db = service.db();
    let handoff = db.get_handoff(&handoff_id).await?;
    if handoff.project_id != project_id {
        return Err(CoreError::InvalidState(format!(
            "handoff {handoff_id} does not belong to project {project_id}"
        )));
    }
    let task = db.get_task(&handoff.task_id).await?;
    let diff = match handoff.after_snapshot_id.as_deref() {
        Some(after_id) => {
            let options = DiffOptions {
                max_bytes: max_diff_bytes.unwrap_or(DEFAULT_MAX_DIFF_BYTES),
                path_filters: Vec::new(),
            };
            Some(
                service
                    .diff_snapshots(
                        &project_id,
                        handoff.before_snapshot_id.as_deref(),
                        after_id,
                        &options,
                    )
                    .await?,
            )
        }
        None => None,
    };
    let verifications = db.list_verifications_for_handoff(&handoff.id).await?;
    let events = db.list_events_for_task(&task.id).await?;
    let reviews = db
        .list_reviews_for_task(&task.id)
        .await?
        .into_iter()
        .filter(|review| review.handoff_id == handoff.id)
        .collect();

    Ok(HandoffDetailDto {
        handoff,
        task,
        diff,
        verifications,
        events,
        reviews,
    })
}

pub async fn impl_get_snapshot_diff(
    service: &BridgeService,
    project_id: String,
    to_snapshot_id: String,
    from_snapshot_id: Option<String>,
    max_diff_bytes: Option<usize>,
) -> Result<DiffResult, CoreError> {
    let to_snapshot = service.db().get_snapshot(&to_snapshot_id).await?;
    if to_snapshot.project_id != project_id {
        return Err(CoreError::InvalidState(format!(
            "snapshot {to_snapshot_id} does not belong to project {project_id}"
        )));
    }
    let from_id = from_snapshot_id
        .as_deref()
        .or(to_snapshot.parent_snapshot_id.as_deref());
    let options = DiffOptions {
        max_bytes: max_diff_bytes.unwrap_or(DEFAULT_MAX_DIFF_BYTES),
        path_filters: Vec::new(),
    };
    service
        .diff_snapshots(&project_id, from_id, &to_snapshot_id, &options)
        .await
}

pub async fn impl_decide_review(
    service: &BridgeService,
    review_id: String,
    decision: String,
    final_instructions: Option<String>,
    resolved_snapshot_id: Option<String>,
) -> Result<Review, CoreError> {
    let status = HumanStatus::from_str(&decision)?;
    service
        .decide_review_with_auto_links(&review_id, status, final_instructions, resolved_snapshot_id)
        .await
}

pub async fn impl_take_snapshot(
    service: &BridgeService,
    project_id: String,
    task_id: Option<String>,
    message: Option<String>,
) -> Result<Snapshot, CoreError> {
    let msg = match message {
        Some(custom) if !custom.trim().is_empty() => custom,
        _ => "desktop checkpoint".to_string(),
    };
    service
        .take_snapshot(&project_id, task_id.as_deref(), &msg)
        .await
}

pub(crate) async fn impl_get_project_graph(
    service: &BridgeService,
    project_id: String,
    task_id: Option<String>,
) -> Result<GraphOutput, CoreError> {
    match task_id.as_deref() {
        Some(tid) if !tid.trim().is_empty() => service.build_task_graph(&project_id, tid).await,
        _ => service.build_project_graph(&project_id).await,
    }
}

pub(crate) async fn impl_get_handoff_packet(
    service: &BridgeService,
    handoff_id: String,
    max_diff_bytes: Option<usize>,
) -> Result<HandoffPacketDto, CoreError> {
    let handoff = service.db().get_handoff(&handoff_id).await?;
    let markdown = service
        .build_handoff_markdown_packet(
            &handoff.id,
            max_diff_bytes.unwrap_or(DEFAULT_MAX_DIFF_BYTES),
        )
        .await?;
    Ok(HandoffPacketDto {
        handoff_id: handoff.id,
        task_id: handoff.task_id,
        markdown,
    })
}

pub(crate) async fn impl_submit_web_review(
    service: &BridgeService,
    input: SubmitWebReviewInput,
) -> Result<Review, CoreError> {
    if input.handoff_id.trim().is_empty() {
        return Err(CoreError::InvalidState(
            "handoff_id must not be empty".to_string(),
        ));
    }
    if input.reviewer_agent.trim().is_empty() {
        return Err(CoreError::InvalidState(
            "reviewer_agent must not be empty".to_string(),
        ));
    }
    if input.feedback.trim().is_empty() {
        return Err(CoreError::InvalidState(
            "feedback must not be empty".to_string(),
        ));
    }
    if input.proposed_instructions.trim().is_empty() {
        return Err(CoreError::InvalidState(
            "proposed_instructions must not be empty".to_string(),
        ));
    }

    let db = service.db();
    let handoff = db.get_handoff(&input.handoff_id).await?;
    db.create_review(CreateReview {
        handoff_id: handoff.id,
        reviewer_agent: input.reviewer_agent.trim().to_string(),
        feedback: input.feedback.trim().to_string(),
        proposed_instructions: input.proposed_instructions.trim().to_string(),
        expected_outcome: input
            .expected_outcome
            .map(|value| value.trim().to_string())
            .unwrap_or_default(),
        expected_files: input
            .expected_files
            .unwrap_or_default()
            .into_iter()
            .map(|item| item.trim().to_string())
            .filter(|item| !item.is_empty())
            .collect(),
        risk_notes: input
            .risk_notes
            .map(|value| value.trim().to_string())
            .unwrap_or_default(),
    })
    .await
}

pub(crate) async fn impl_run_local_verification(
    service: &BridgeService,
    input: RunVerificationInput,
) -> Result<Verification, CoreError> {
    service
        .run_verification(
            &input.project_id,
            input.task_id.as_deref().filter(|id| !id.trim().is_empty()),
            input.program.trim(),
            &input.args,
            input.timeout_secs.unwrap_or(DEFAULT_VERIFY_TIMEOUT_SECS),
            DEFAULT_VERIFY_MAX_OUTPUT_BYTES,
        )
        .await
}

pub(crate) async fn impl_export_trajectories(
    service: &BridgeService,
    input: ExportTrajectoriesInput,
) -> Result<ExportTrajectoriesDto, CoreError> {
    let project = service.db().get_project_by_id(&input.project_id).await?;
    let options = TrajectoryExportOptions {
        only_decided: input.only_decided,
        max_diff_bytes: input
            .max_diff_bytes
            .unwrap_or(DEFAULT_TRAJECTORY_MAX_DIFF_BYTES),
    };
    let records = service.build_trajectories(&project.id, &options).await?;
    let mut jsonl = String::new();
    for record in &records {
        jsonl.push_str(&serde_json::to_string(record)?);
        jsonl.push('\n');
    }

    let written_path = match input.output_path {
        Some(raw) if !raw.trim().is_empty() => {
            let candidate = PathBuf::from(raw.trim());
            let target = if candidate.is_absolute() {
                candidate
            } else {
                Path::new(&project.root_path).join(candidate)
            };
            if let Some(parent) = target.parent()
                && !parent.as_os_str().is_empty()
            {
                tokio::fs::create_dir_all(parent).await?;
            }
            tokio::fs::write(&target, jsonl.as_bytes()).await?;
            Some(target.display().to_string())
        }
        _ => None,
    };

    Ok(ExportTrajectoriesDto {
        record_count: records.len(),
        total_bytes: jsonl.len(),
        jsonl,
        written_path,
    })
}

fn map_err(err: CoreError) -> String {
    err.to_string()
}

#[tauri::command]
pub async fn get_app_info(state: State<'_, AppState>) -> Result<AppInfoDto, String> {
    impl_get_app_info(&state.service).await.map_err(map_err)
}

#[tauri::command]
pub async fn list_projects(state: State<'_, AppState>) -> Result<Vec<Project>, String> {
    impl_list_projects(&state.service).await.map_err(map_err)
}

#[tauri::command]
pub async fn init_project(
    state: State<'_, AppState>,
    root_path: String,
    name: Option<String>,
) -> Result<Project, String> {
    impl_init_project(&state.service, root_path, name)
        .await
        .map_err(map_err)
}

#[tauri::command]
pub async fn get_project_overview(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<ProjectOverviewDto, String> {
    impl_get_project_overview(&state.service, project_id)
        .await
        .map_err(map_err)
}

#[tauri::command]
pub async fn get_handoff_detail(
    state: State<'_, AppState>,
    project_id: String,
    handoff_id: String,
    max_diff_bytes: Option<usize>,
) -> Result<HandoffDetailDto, String> {
    impl_get_handoff_detail(&state.service, project_id, handoff_id, max_diff_bytes)
        .await
        .map_err(map_err)
}

#[tauri::command]
pub async fn get_snapshot_diff(
    state: State<'_, AppState>,
    project_id: String,
    to_snapshot_id: String,
    from_snapshot_id: Option<String>,
    max_diff_bytes: Option<usize>,
) -> Result<DiffResult, String> {
    impl_get_snapshot_diff(
        &state.service,
        project_id,
        to_snapshot_id,
        from_snapshot_id,
        max_diff_bytes,
    )
    .await
    .map_err(map_err)
}

#[tauri::command]
pub async fn decide_review(
    state: State<'_, AppState>,
    review_id: String,
    decision: String,
    final_instructions: Option<String>,
    resolved_snapshot_id: Option<String>,
) -> Result<Review, String> {
    impl_decide_review(
        &state.service,
        review_id,
        decision,
        final_instructions,
        resolved_snapshot_id,
    )
    .await
    .map_err(map_err)
}

#[tauri::command]
pub async fn take_snapshot(
    state: State<'_, AppState>,
    project_id: String,
    task_id: Option<String>,
    message: Option<String>,
) -> Result<Snapshot, String> {
    impl_take_snapshot(&state.service, project_id, task_id, message)
        .await
        .map_err(map_err)
}

#[tauri::command]
pub async fn get_project_graph(
    state: State<'_, AppState>,
    project_id: String,
    task_id: Option<String>,
) -> Result<GraphOutput, String> {
    impl_get_project_graph(&state.service, project_id, task_id)
        .await
        .map_err(map_err)
}

#[tauri::command]
pub async fn get_handoff_packet(
    state: State<'_, AppState>,
    handoff_id: String,
    max_diff_bytes: Option<usize>,
) -> Result<HandoffPacketDto, String> {
    impl_get_handoff_packet(&state.service, handoff_id, max_diff_bytes)
        .await
        .map_err(map_err)
}

#[tauri::command]
pub async fn submit_web_review(
    state: State<'_, AppState>,
    input: SubmitWebReviewInput,
) -> Result<Review, String> {
    impl_submit_web_review(&state.service, input)
        .await
        .map_err(map_err)
}

#[tauri::command]
pub async fn run_local_verification(
    state: State<'_, AppState>,
    input: RunVerificationInput,
) -> Result<Verification, String> {
    impl_run_local_verification(&state.service, input)
        .await
        .map_err(map_err)
}

#[tauri::command]
pub async fn export_trajectories(
    state: State<'_, AppState>,
    input: ExportTrajectoriesInput,
) -> Result<ExportTrajectoriesDto, String> {
    impl_export_trajectories(&state.service, input)
        .await
        .map_err(map_err)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use relaytrace_core::{
        BridgeService, CreateHandoff, CreateReview, CreateTask, Database, EventType, HumanStatus,
        RecordEvent, RelayTraceConfig, TaskStatus, TelemetrySource, TrajectoryRecord, TrustTier,
    };
    use uuid::Uuid;

    use super::{
        ExportTrajectoriesInput, RunVerificationInput, SubmitWebReviewInput, impl_decide_review,
        impl_export_trajectories, impl_get_handoff_packet, impl_get_project_graph,
        impl_get_project_overview, impl_get_snapshot_diff, impl_run_local_verification,
        impl_submit_web_review,
    };

    struct TempDirGuard {
        path: PathBuf,
    }

    impl TempDirGuard {
        fn new(label: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("relaytrace-desktop-{label}-{}", Uuid::new_v4()));
            std::fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    async fn setup_service(temp: &TempDirGuard) -> (BridgeService, PathBuf) {
        let home = temp.path.join("home");
        let repo = temp.path.join("repo");
        std::fs::create_dir_all(&repo).expect("create repo dir");
        let config = RelayTraceConfig::from_home(home);
        let db = Database::open(&config.db_path).await.expect("open db");
        (BridgeService::new(db, config), repo)
    }

    #[tokio::test]
    async fn test_overview_returns_enriched_verified_loop_card() {
        let temp = TempDirGuard::new("overview");
        let (service, repo) = setup_service(&temp).await;
        let project = service.init_project(&repo, None).await.expect("init");
        let db = service.db();

        let task = db
            .create_task(CreateTask {
                project_id: project.id.clone(),
                title: "Add card UI".to_string(),
                goal: "Render verified loop card".to_string(),
                created_by_agent: "builder-1".to_string(),
            })
            .await
            .expect("create task");
        let _ = db
            .update_task_status(&task.id, TaskStatus::InProgress, 50)
            .await
            .expect("mark in_progress");

        std::fs::write(repo.join("widget.rs"), "pub fn v() -> u32 { 1 }\n").expect("write v1");
        let before = service
            .take_snapshot(&project.id, Some(&task.id), "before")
            .await
            .expect("before");

        std::fs::write(repo.join("widget.rs"), "pub fn v() -> u32 { 2 }\n").expect("write v2");
        let after = service
            .take_snapshot(&project.id, Some(&task.id), "after")
            .await
            .expect("after");

        let _ = service
            .run_verification(
                &project.id,
                Some(&task.id),
                "git",
                &["--version".to_string()],
                30,
                16_384,
            )
            .await
            .expect("verify");

        let handoff = db
            .create_handoff(CreateHandoff {
                project_id: project.id.clone(),
                task_id: task.id.clone(),
                from_agent: "builder-1".to_string(),
                before_snapshot_id: Some(before.id),
                after_snapshot_id: Some(after.id),
                summary: "Updated widget value".to_string(),
                decisions: vec!["return 2".to_string()],
                open_questions: vec![],
                proposed_next_step: "Add regression test".to_string(),
                expected_files: vec!["widget.rs".to_string()],
            })
            .await
            .expect("handoff");
        let _ = db
            .attach_unlinked_verifications_to_handoff(&task.id, &handoff.id)
            .await
            .expect("attach");
        let _ = db
            .create_review(CreateReview {
                handoff_id: handoff.id.clone(),
                reviewer_agent: "reviewer-1".to_string(),
                feedback: "Looks solid".to_string(),
                proposed_instructions: "Proceed".to_string(),
                expected_outcome: "Regression test passes on widget.rs".to_string(),
                expected_files: vec!["widget.rs".to_string()],
                risk_notes: "Low risk; isolated module change".to_string(),
            })
            .await
            .expect("review");

        let overview = impl_get_project_overview(&service, project.id)
            .await
            .expect("overview");
        assert_eq!(overview.pending_reviews.len(), 1);
        let card = &overview.pending_reviews[0];
        assert_eq!(card.verifications.len(), 1);
        assert_eq!(card.verifications[0].trust_tier, TrustTier::RunnerVerified);
        assert_eq!(card.files_changed.len(), 1);
        assert_eq!(card.files_changed[0].path, "widget.rs");
        assert_eq!(card.handoff.proposed_next_step, "Add regression test");
        assert_eq!(
            card.review.expected_outcome,
            "Regression test passes on widget.rs"
        );
        assert_eq!(card.review.expected_files, vec!["widget.rs"]);
        assert_eq!(card.review.risk_notes, "Low risk; isolated module change");
    }

    #[tokio::test]
    async fn test_decide_review_via_command_helper() {
        let temp = TempDirGuard::new("decide");
        let (service, repo) = setup_service(&temp).await;
        let project = service.init_project(&repo, None).await.expect("init");
        let db = service.db();

        let task = db
            .create_task(CreateTask {
                project_id: project.id.clone(),
                title: "Human gate".to_string(),
                goal: "Test editing review".to_string(),
                created_by_agent: "builder-1".to_string(),
            })
            .await
            .expect("task");
        let handoff = db
            .create_handoff(CreateHandoff {
                project_id: project.id.clone(),
                task_id: task.id.clone(),
                from_agent: "builder-1".to_string(),
                before_snapshot_id: None,
                after_snapshot_id: None,
                summary: "Ready".to_string(),
                decisions: vec![],
                open_questions: vec![],
                proposed_next_step: "Wait".to_string(),
                expected_files: vec![],
            })
            .await
            .expect("handoff");
        let review = db
            .create_review(CreateReview {
                handoff_id: handoff.id,
                reviewer_agent: "reviewer-1".to_string(),
                feedback: "Tighten check".to_string(),
                proposed_instructions: "Use default check".to_string(),
                expected_outcome: String::new(),
                expected_files: vec![],
                risk_notes: String::new(),
            })
            .await
            .expect("review");

        let _ = impl_decide_review(
            &service,
            review.id.clone(),
            "edited".to_string(),
            Some("Use strict check".to_string()),
            None,
        )
        .await
        .expect("decide review");

        let overview = impl_get_project_overview(&service, project.id)
            .await
            .expect("overview");
        assert!(overview.pending_reviews.is_empty());

        let approved = db
            .get_approved_reviews_for_task(&task.id)
            .await
            .expect("approved reviews");
        assert_eq!(approved.len(), 1);
        assert_eq!(approved[0].id, review.id);
        assert_eq!(
            approved[0].human_final_instructions.as_deref(),
            Some("Use strict check")
        );
    }

    #[tokio::test]
    async fn test_snapshot_diff_auto_parent_via_command_helper() {
        let temp = TempDirGuard::new("diff");
        let (service, repo) = setup_service(&temp).await;
        let project = service.init_project(&repo, None).await.expect("init");

        std::fs::write(repo.join("notes.txt"), "alpha\n").expect("write v1");
        let _snap1 = service
            .take_snapshot(&project.id, None, "snap 1")
            .await
            .expect("snap 1");

        std::fs::write(repo.join("notes.txt"), "alpha\nbeta change\n").expect("write v2");
        let snap2 = service
            .take_snapshot(&project.id, None, "snap 2")
            .await
            .expect("snap 2");

        let diff = impl_get_snapshot_diff(&service, project.id, snap2.id, None, None)
            .await
            .expect("auto parent diff");
        assert!(diff.unified_diff.contains("+beta change"));
    }

    #[tokio::test]
    async fn test_get_project_graph_project_and_task_zoom() {
        let temp = TempDirGuard::new("graph-zoom");
        let (service, repo) = setup_service(&temp).await;
        let project = service.init_project(&repo, None).await.expect("init");
        let db = service.db();

        let task = db
            .create_task(CreateTask {
                project_id: project.id.clone(),
                title: "Graph UI task".to_string(),
                goal: "Render dual-zoom graph".to_string(),
                created_by_agent: "builder-1".to_string(),
            })
            .await
            .expect("task");
        let _ = db
            .update_task_status(&task.id, TaskStatus::InProgress, 40)
            .await
            .expect("in_progress");

        let _prompt = service
            .record_event_with_auto_links(RecordEvent {
                project_id: project.id.clone(),
                task_id: Some(task.id.clone()),
                snapshot_id: None,
                event_type: EventType::Prompt,
                agent_id: "human".to_string(),
                content: "Wire mermaid viewer".to_string(),
                metadata_json: "{}".to_string(),
                telemetry_source: TelemetrySource::Hook,
            })
            .await
            .expect("prompt");
        let _error = service
            .record_event_with_auto_links(RecordEvent {
                project_id: project.id.clone(),
                task_id: Some(task.id.clone()),
                snapshot_id: None,
                event_type: EventType::Error,
                agent_id: "builder-1".to_string(),
                content: "SVG render failed".to_string(),
                metadata_json: "{}".to_string(),
                telemetry_source: TelemetrySource::Hook,
            })
            .await
            .expect("error");

        std::fs::write(repo.join("graph.tsx"), "export {};\n").expect("write file");
        let _snap = service
            .take_snapshot(&project.id, Some(&task.id), "graph snap")
            .await
            .expect("snap");

        let overview_graph = impl_get_project_graph(&service, project.id.clone(), None)
            .await
            .expect("project graph");
        assert!(overview_graph.mermaid.starts_with("graph TD"));
        assert_eq!(overview_graph.summary.total_tasks, 1);
        assert_eq!(overview_graph.summary.total_prompts, 1);
        assert_eq!(overview_graph.summary.total_errors, 1);

        let task_graph = impl_get_project_graph(&service, project.id, Some(task.id.clone()))
            .await
            .expect("task graph");
        assert!(task_graph.mermaid.starts_with("graph TD"));
        assert_eq!(task_graph.summary.zoom, format!("task:{}", task.id));
        assert!(task_graph.mermaid.contains("caused_error_in"));
    }

    #[tokio::test]
    async fn test_web_handoff_packet_and_submit_web_review_enters_pending_gate() {
        let temp = TempDirGuard::new("web-review");
        let (service, repo) = setup_service(&temp).await;
        let project = service.init_project(&repo, None).await.expect("init");
        let db = service.db();

        let task = db
            .create_task(CreateTask {
                project_id: project.id.clone(),
                title: "Web handoff loop".to_string(),
                goal: "Preview reviewer prompt".to_string(),
                created_by_agent: "builder-1".to_string(),
            })
            .await
            .expect("task");

        std::fs::write(repo.join("service.rs"), "pub fn run() -> u8 { 1 }\n").expect("v1");
        let before = service
            .take_snapshot(&project.id, Some(&task.id), "before")
            .await
            .expect("before");

        std::fs::write(repo.join("service.rs"), "pub fn run() -> u8 { 2 }\n").expect("v2");
        let after = service
            .take_snapshot(&project.id, Some(&task.id), "after")
            .await
            .expect("after");

        let _verif = service
            .run_verification(
                &project.id,
                Some(&task.id),
                "git",
                &["--version".to_string()],
                30,
                16_384,
            )
            .await
            .expect("verify");

        let handoff = db
            .create_handoff(CreateHandoff {
                project_id: project.id.clone(),
                task_id: task.id.clone(),
                from_agent: "builder-1".to_string(),
                before_snapshot_id: Some(before.id),
                after_snapshot_id: Some(after.id),
                summary: "Updated return code".to_string(),
                decisions: vec!["return 2".to_string()],
                open_questions: vec![],
                proposed_next_step: "Add unit test".to_string(),
                expected_files: vec!["service.rs".to_string()],
            })
            .await
            .expect("handoff");
        let _ = db
            .attach_unlinked_verifications_to_handoff(&task.id, &handoff.id)
            .await
            .expect("attach");

        let packet = impl_get_handoff_packet(&service, handoff.id.clone(), None)
            .await
            .expect("packet");
        assert!(packet.markdown.contains("+pub fn run() -> u8 { 2 }"));
        assert!(packet.markdown.contains("[RUNNER VERIFIED]"));

        let review = impl_submit_web_review(
            &service,
            SubmitWebReviewInput {
                handoff_id: handoff.id.clone(),
                reviewer_agent: "claude-web".to_string(),
                feedback: "Good diff, add test coverage.".to_string(),
                proposed_instructions: "Write test asserting run() returns 2.".to_string(),
                expected_outcome: Some("Unit test confirms return value 2".to_string()),
                expected_files: Some(vec!["service.rs".to_string(), "tests/run.rs".to_string()]),
                risk_notes: Some("Minimal risk; test-only addition".to_string()),
            },
        )
        .await
        .expect("submit web review");
        assert_eq!(review.human_status, HumanStatus::Pending);
        assert_eq!(review.expected_outcome, "Unit test confirms return value 2");
        assert_eq!(review.expected_files, vec!["service.rs", "tests/run.rs"]);
        assert_eq!(review.risk_notes, "Minimal risk; test-only addition");

        let overview = impl_get_project_overview(&service, project.id)
            .await
            .expect("overview");
        assert_eq!(overview.pending_reviews.len(), 1);
        assert_eq!(overview.pending_reviews[0].review.id, review.id);
    }

    #[tokio::test]
    async fn test_run_local_verification_and_export_trajectories_file() {
        let temp = TempDirGuard::new("verify-export");
        let (service, repo) = setup_service(&temp).await;
        let project = service.init_project(&repo, None).await.expect("init");
        let db = service.db();

        let task = db
            .create_task(CreateTask {
                project_id: project.id.clone(),
                title: "Verify and export".to_string(),
                goal: "Write trajectories.jsonl".to_string(),
                created_by_agent: "builder-1".to_string(),
            })
            .await
            .expect("task");

        let verification = impl_run_local_verification(
            &service,
            RunVerificationInput {
                project_id: project.id.clone(),
                task_id: Some(task.id.clone()),
                program: "git".to_string(),
                args: vec!["--version".to_string()],
                timeout_secs: Some(30),
            },
        )
        .await
        .expect("run local verification");
        assert_eq!(verification.trust_tier, TrustTier::RunnerVerified);
        assert_eq!(verification.exit_code, 0);

        let handoff = db
            .create_handoff(CreateHandoff {
                project_id: project.id.clone(),
                task_id: task.id.clone(),
                from_agent: "builder-1".to_string(),
                before_snapshot_id: None,
                after_snapshot_id: None,
                summary: "Ready for export".to_string(),
                decisions: vec![],
                open_questions: vec![],
                proposed_next_step: "Ship".to_string(),
                expected_files: vec![],
            })
            .await
            .expect("handoff");
        let _ = db
            .attach_unlinked_verifications_to_handoff(&task.id, &handoff.id)
            .await
            .expect("attach");
        let review = db
            .create_review(CreateReview {
                handoff_id: handoff.id,
                reviewer_agent: "gemini-web".to_string(),
                feedback: "Approved".to_string(),
                proposed_instructions: "Proceed to release".to_string(),
                expected_outcome: "Clean release build".to_string(),
                expected_files: vec![],
                risk_notes: String::new(),
            })
            .await
            .expect("review");
        let _ = impl_decide_review(&service, review.id, "approved".to_string(), None, None)
            .await
            .expect("approve review");

        let exported = impl_export_trajectories(
            &service,
            ExportTrajectoriesInput {
                project_id: project.id,
                only_decided: true,
                max_diff_bytes: Some(16_384),
                output_path: Some("out/trajectories.jsonl".to_string()),
            },
        )
        .await
        .expect("export trajectories");
        assert_eq!(exported.record_count, 1);
        assert!(exported.total_bytes > 0);
        let written_path = repo.join("out/trajectories.jsonl");
        assert!(written_path.is_file());
        assert_eq!(
            exported.written_path.as_deref(),
            Some(written_path.to_string_lossy().as_ref())
        );

        let disk_contents = std::fs::read_to_string(&written_path).expect("read exported file");
        let line = disk_contents.lines().next().expect("at least one line");
        let parsed: TrajectoryRecord = serde_json::from_str(line).expect("parse trajectory json");
        assert_eq!(parsed.task_title, "Verify and export");
        assert_eq!(parsed.signal.verifications.len(), 1);
        assert_eq!(parsed.human_gate.human_status.as_deref(), Some("approved"));
    }
}
