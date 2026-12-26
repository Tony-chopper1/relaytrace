use std::path::Path;
use std::str::FromStr;

use relaytrace_core::{
    BridgeService, CoreError, DiffOptions, DiffResult, Event, FileChange, Handoff, HumanStatus,
    Project, Review, Snapshot, Task, TaskMetrics, TrustTier, Verification,
};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::state::AppState;

const DEFAULT_MAX_DIFF_BYTES: usize = 65_536;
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

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use relaytrace_core::{
        BridgeService, CreateHandoff, CreateReview, CreateTask, Database, RelayTraceConfig,
        TaskStatus, TrustTier,
    };
    use uuid::Uuid;

    use super::{impl_decide_review, impl_get_project_overview, impl_get_snapshot_diff};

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
}
