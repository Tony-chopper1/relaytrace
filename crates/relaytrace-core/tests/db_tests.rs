use std::path::PathBuf;

use relaytrace_core::{
    CoreError, CreateHandoff, CreateReview, CreateTask, Database, EdgeRelation, EventType,
    HumanStatus, NewGraphEdge, NodeType, RecordEvent, RecordSnapshot, TaskMetrics, TaskStatus,
    TelemetrySource,
};
use uuid::Uuid;

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("relaytrace-core-test-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

#[tokio::test]
async fn test_foreign_keys_enforced() {
    let db = Database::open_in_memory().await.expect("open in-memory db");
    let err = db
        .create_task(CreateTask {
            project_id: "non-existent-project".to_string(),
            title: "Orphan task".to_string(),
            goal: "Verify FK enforcement".to_string(),
            created_by_agent: "coder-agent".to_string(),
        })
        .await
        .expect_err("foreign key violation must fail");

    assert!(
        matches!(err, CoreError::Db(_)),
        "expected CoreError::Db(_), got {err:?}"
    );
}

#[tokio::test]
async fn test_task_lifecycle_and_completion_timestamp() {
    let db = Database::open_in_memory().await.expect("open in-memory db");
    let project = db
        .create_project(
            "relaytrace",
            "/tmp/relaytrace",
            "/tmp/relaytrace/.relaytrace",
        )
        .await
        .expect("create project");
    let task = db
        .create_task(CreateTask {
            project_id: project.id.clone(),
            title: "Core DB".to_string(),
            goal: "Implement SQLite layer".to_string(),
            created_by_agent: "coder-agent".to_string(),
        })
        .await
        .expect("create task");

    assert_eq!(task.status, TaskStatus::Open);
    assert_eq!(task.progress_pct, 0);
    assert!(task.completed_at.is_none());

    let in_progress = db
        .update_task_status(&task.id, TaskStatus::InProgress, 40)
        .await
        .expect("move to in_progress");
    assert_eq!(in_progress.status, TaskStatus::InProgress);
    assert_eq!(in_progress.progress_pct, 40);
    assert!(in_progress.completed_at.is_none());

    let in_review = db
        .update_task_status(&task.id, TaskStatus::InReview, 90)
        .await
        .expect("move to in_review");
    assert_eq!(in_review.status, TaskStatus::InReview);
    assert_eq!(in_review.progress_pct, 90);
    assert!(in_review.completed_at.is_none());

    let err = db
        .update_task_status(&task.id, TaskStatus::Done, 101)
        .await
        .expect_err("progress > 100 must fail");
    assert!(
        matches!(err, CoreError::InvalidState(_)),
        "expected CoreError::InvalidState(_), got {err:?}"
    );

    let done = db
        .update_task_status(&task.id, TaskStatus::Done, 100)
        .await
        .expect("move to done");
    assert_eq!(done.status, TaskStatus::Done);
    assert_eq!(done.progress_pct, 100);
    assert!(done.completed_at.is_some());

    let listed = db.list_tasks(&project.id).await.expect("list tasks");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0], done);
}

#[tokio::test]
async fn test_telemetry_source_separation() {
    let db = Database::open_in_memory().await.expect("open in-memory db");
    let project = db
        .create_project("relaytrace", "/tmp/rt-telemetry", "/tmp/rt-telemetry/.rt")
        .await
        .expect("create project");
    let task = db
        .create_task(CreateTask {
            project_id: project.id.clone(),
            title: "Telemetry".to_string(),
            goal: "Track source counts".to_string(),
            created_by_agent: "coder-agent".to_string(),
        })
        .await
        .expect("create task");

    let events = [
        (EventType::Prompt, TelemetrySource::Hook, "hook prompt"),
        (EventType::Error, TelemetrySource::Hook, "hook error"),
        (EventType::Prompt, TelemetrySource::Mcp, "mcp prompt"),
        (EventType::Error, TelemetrySource::Mcp, "mcp error"),
        (EventType::Prompt, TelemetrySource::Manual, "manual prompt"),
        (EventType::Error, TelemetrySource::Manual, "manual error"),
        (EventType::Note, TelemetrySource::Hook, "hook note"),
    ];

    for (event_type, telemetry_source, content) in events {
        db.record_event(RecordEvent {
            project_id: project.id.clone(),
            task_id: Some(task.id.clone()),
            snapshot_id: None,
            event_type,
            agent_id: "agent-1".to_string(),
            content: content.to_string(),
            metadata_json: "{}".to_string(),
            telemetry_source,
        })
        .await
        .expect("record event");
    }

    let handoff = db
        .create_handoff(CreateHandoff {
            project_id: project.id.clone(),
            task_id: task.id.clone(),
            from_agent: "agent-1".to_string(),
            before_snapshot_id: None,
            after_snapshot_id: None,
            summary: "Ready for review".to_string(),
            decisions: vec!["use WAL mode".to_string()],
            open_questions: vec![],
            proposed_next_step: String::new(),
            expected_files: vec![],
        })
        .await
        .expect("create handoff");

    db.create_review(CreateReview {
        handoff_id: handoff.id,
        reviewer_agent: "reviewer-1".to_string(),
        feedback: "Looks solid".to_string(),
        proposed_instructions: "Proceed".to_string(),
        expected_outcome: String::new(),
        expected_files: vec![],
        risk_notes: String::new(),
    })
    .await
    .expect("create review");

    let recorded = db
        .list_events_for_task(&task.id)
        .await
        .expect("list events");
    assert_eq!(recorded.len(), 7);

    let metrics = db.get_task_metrics(&task.id).await.expect("task metrics");
    assert_eq!(
        metrics,
        TaskMetrics {
            prompt_count: 3,
            error_count: 3,
            hook_verified_count: 3,
            self_reported_count: 4,
            handoff_count: 1,
            pending_review_count: 1,
        }
    );
}

#[tokio::test]
async fn test_human_gate_strict_isolation() {
    let db = Database::open_in_memory().await.expect("open in-memory db");
    let project = db
        .create_project("relaytrace", "/tmp/rt-gate", "/tmp/rt-gate/.rt")
        .await
        .expect("create project");
    let task = db
        .create_task(CreateTask {
            project_id: project.id.clone(),
            title: "Human gate".to_string(),
            goal: "Enforce approval boundary".to_string(),
            created_by_agent: "coder-agent".to_string(),
        })
        .await
        .expect("create task");
    let snapshot = db
        .record_snapshot(RecordSnapshot {
            project_id: project.id.clone(),
            task_id: Some(task.id.clone()),
            parent_snapshot_id: None,
            commit_sha: "abc123def456".to_string(),
            ref_name: "refs/relaytrace/s1".to_string(),
            files_changed: vec!["src/db.rs".to_string()],
            diff_stat: "1 file changed, 10 insertions(+)".to_string(),
        })
        .await
        .expect("record snapshot");
    let handoff = db
        .create_handoff(CreateHandoff {
            project_id: project.id.clone(),
            task_id: task.id.clone(),
            from_agent: "coder-agent".to_string(),
            before_snapshot_id: None,
            after_snapshot_id: Some(snapshot.id.clone()),
            summary: "Draft ready".to_string(),
            decisions: vec!["keep sql runtime-checked".to_string()],
            open_questions: vec!["add index?".to_string()],
            proposed_next_step: String::new(),
            expected_files: vec![],
        })
        .await
        .expect("create handoff");

    let pending = db
        .create_review(CreateReview {
            handoff_id: handoff.id.clone(),
            reviewer_agent: "reasoner-1".to_string(),
            feedback: "Pending check".to_string(),
            proposed_instructions: "Wait for human".to_string(),
            expected_outcome: String::new(),
            expected_files: vec![],
            risk_notes: String::new(),
        })
        .await
        .expect("create pending review");

    let to_reject = db
        .create_review(CreateReview {
            handoff_id: handoff.id.clone(),
            reviewer_agent: "reasoner-1".to_string(),
            feedback: "Bad idea".to_string(),
            proposed_instructions: "Disable FK checks".to_string(),
            expected_outcome: String::new(),
            expected_files: vec![],
            risk_notes: String::new(),
        })
        .await
        .expect("create review to reject");

    let to_approve = db
        .create_review(CreateReview {
            handoff_id: handoff.id.clone(),
            reviewer_agent: "reasoner-1".to_string(),
            feedback: "Good".to_string(),
            proposed_instructions: "Keep FK checks enabled".to_string(),
            expected_outcome: "FK integrity preserved".to_string(),
            expected_files: vec!["src/db.rs".to_string()],
            risk_notes: "Low risk".to_string(),
        })
        .await
        .expect("create review to approve");
    assert_eq!(to_approve.expected_outcome, "FK integrity preserved");
    assert_eq!(to_approve.expected_files, vec!["src/db.rs"]);
    assert_eq!(to_approve.risk_notes, "Low risk");

    let to_edit = db
        .create_review(CreateReview {
            handoff_id: handoff.id.clone(),
            reviewer_agent: "reasoner-1".to_string(),
            feedback: "Mostly good".to_string(),
            proposed_instructions: "Use default timeout".to_string(),
            expected_outcome: String::new(),
            expected_files: vec![],
            risk_notes: String::new(),
        })
        .await
        .expect("create review to edit");

    let pending_err = db
        .decide_review(&pending.id, HumanStatus::Pending, None, None)
        .await
        .expect_err("pending is not a valid decision");
    assert!(matches!(pending_err, CoreError::InvalidState(_)));

    let empty_edit_err = db
        .decide_review(
            &to_edit.id,
            HumanStatus::Edited,
            Some("   ".to_string()),
            None,
        )
        .await
        .expect_err("edited requires non-empty instructions");
    assert!(matches!(empty_edit_err, CoreError::InvalidState(_)));

    let rejected = db
        .decide_review(&to_reject.id, HumanStatus::Rejected, None, None)
        .await
        .expect("reject review");
    assert_eq!(rejected.human_status, HumanStatus::Rejected);
    assert!(rejected.reviewed_at.is_some());

    let approved = db
        .decide_review(
            &to_approve.id,
            HumanStatus::Approved,
            None,
            Some(snapshot.id.clone()),
        )
        .await
        .expect("approve review");
    assert_eq!(approved.human_status, HumanStatus::Approved);
    assert_eq!(
        approved.human_final_instructions.as_deref(),
        Some("Keep FK checks enabled")
    );
    assert_eq!(
        approved.resolved_snapshot_id.as_deref(),
        Some(snapshot.id.as_str())
    );

    let edited = db
        .decide_review(
            &to_edit.id,
            HumanStatus::Edited,
            Some("Use 5s busy timeout".to_string()),
            Some(snapshot.id.clone()),
        )
        .await
        .expect("edit review");
    assert_eq!(edited.human_status, HumanStatus::Edited);
    assert_eq!(
        edited.human_final_instructions.as_deref(),
        Some("Use 5s busy timeout")
    );

    let double_decide_err = db
        .decide_review(&approved.id, HumanStatus::Rejected, None, None)
        .await
        .expect_err("already decided review must reject second decision");
    assert!(matches!(double_decide_err, CoreError::InvalidState(_)));

    let pending_list = db
        .list_pending_reviews(&project.id)
        .await
        .expect("list pending reviews");
    assert_eq!(pending_list.len(), 1);
    assert_eq!(pending_list[0].id, pending.id);

    let approved_for_task = db
        .get_approved_reviews_for_task(&task.id)
        .await
        .expect("get approved reviews");
    assert_eq!(approved_for_task.len(), 2);
    let returned_ids: Vec<&str> = approved_for_task.iter().map(|r| r.id.as_str()).collect();
    assert!(returned_ids.contains(&approved.id.as_str()));
    assert!(returned_ids.contains(&edited.id.as_str()));
    assert!(!returned_ids.contains(&pending.id.as_str()));
    assert!(!returned_ids.contains(&rejected.id.as_str()));
}

#[tokio::test]
async fn test_graph_edges_idempotent() {
    let db = Database::open_in_memory().await.expect("open in-memory db");
    let project = db
        .create_project("relaytrace", "/tmp/rt-edges", "/tmp/rt-edges/.rt")
        .await
        .expect("create project");

    let input = NewGraphEdge {
        project_id: project.id.clone(),
        from_type: NodeType::Task,
        from_id: "task-1".to_string(),
        to_type: NodeType::Event,
        to_id: "event-1".to_string(),
        relation: EdgeRelation::CausedErrorIn,
        weight: 1.5,
    };

    let first = db
        .add_graph_edge(input.clone())
        .await
        .expect("insert first edge");
    let second = db
        .add_graph_edge(input)
        .await
        .expect("insert duplicate edge idempotently");

    assert_eq!(first, second);

    let edges = db
        .list_graph_edges(&project.id)
        .await
        .expect("list graph edges");
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0], first);
}

#[tokio::test]
async fn test_file_backed_wal_persistence() {
    let temp = TempDirGuard::new();
    let db_path = temp.path.join("relaytrace.db");

    let (project_id, task_id) = {
        let db = Database::open(&db_path).await.expect("open file db");
        let project = db
            .create_project("relaytrace", "/tmp/rt-wal", "/tmp/rt-wal/.rt")
            .await
            .expect("create project");
        let task = db
            .create_task(CreateTask {
                project_id: project.id.clone(),
                title: "Persist".to_string(),
                goal: "Verify WAL persistence".to_string(),
                created_by_agent: "coder-agent".to_string(),
            })
            .await
            .expect("create task");
        (project.id, task.id)
    };

    let reopened = Database::open(&db_path).await.expect("reopen file db");
    let journal_mode: String = sqlx::query_scalar("PRAGMA journal_mode")
        .fetch_one(reopened.pool())
        .await
        .expect("query journal_mode");
    assert_eq!(journal_mode.to_lowercase(), "wal");

    let project = reopened
        .get_project_by_path("/tmp/rt-wal")
        .await
        .expect("fetch persisted project");
    assert_eq!(project.id, project_id);

    let task = reopened
        .get_task(&task_id)
        .await
        .expect("fetch persisted task");
    assert_eq!(task.title, "Persist");
    assert_eq!(task.project_id, project_id);
}
