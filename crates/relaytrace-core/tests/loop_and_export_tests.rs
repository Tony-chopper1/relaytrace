use std::path::{Path, PathBuf};
use std::process::Command;

use relaytrace_core::{
    BridgeService, CreateHandoff, CreateReview, CreateTask, Database, EventType, HumanStatus,
    RecordEvent, RecordVerification, RelayTraceConfig, TRAJECTORY_SCHEMA_VERSION, TaskStatus,
    TelemetrySource, TrajectoryExportOptions, TrajectoryRecord, TrustTier,
};
use uuid::Uuid;

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!("relaytrace-loop-{label}-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn run_user_git(repo: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(repo)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .args([
            "-c",
            "user.name=Test User",
            "-c",
            "user.email=test@example.com",
        ])
        .args(args)
        .output()
        .expect("spawn user git");
    assert!(
        output.status.success(),
        "user git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("user git utf8 stdout")
}

async fn setup_repo_and_service(temp: &TempDirGuard) -> (BridgeService, PathBuf) {
    let home = temp.path.join("home");
    let repo = temp.path.join("repo");
    std::fs::create_dir_all(&repo).expect("create repo dir");
    run_user_git(&repo, &["init"]);
    std::fs::write(repo.join("main.rs"), "fn main() {}\n").expect("write main.rs");
    run_user_git(&repo, &["add", "main.rs"]);
    run_user_git(&repo, &["commit", "-m", "initial commit"]);

    let config = RelayTraceConfig::from_home(home);
    let db = Database::open(&config.db_path).await.expect("open db");
    (BridgeService::new(db, config), repo)
}

#[tokio::test]
async fn test_runner_verified_vs_agent_reported_and_auto_attach() {
    let temp = TempDirGuard::new("verify-attach");
    let (service, repo) = setup_repo_and_service(&temp).await;
    let project = service
        .init_project(&repo, None)
        .await
        .expect("init project");
    let db = service.db();

    let task = db
        .create_task(CreateTask {
            project_id: project.id.clone(),
            title: "Verify contract".to_string(),
            goal: "Attach runner-verified evidence".to_string(),
            created_by_agent: "builder-1".to_string(),
        })
        .await
        .expect("create task");
    let _ = db
        .update_task_status(&task.id, TaskStatus::InProgress, 25)
        .await
        .expect("mark in_progress");

    let pass = service
        .run_verification(
            &project.id,
            None,
            "git",
            &["--version".to_string()],
            30,
            16_384,
        )
        .await
        .expect("run passing verification");
    assert_eq!(pass.trust_tier, TrustTier::RunnerVerified);
    assert_eq!(pass.exit_code, 0);
    assert_eq!(pass.task_id.as_deref(), Some(task.id.as_str()));

    let fail = service
        .run_verification(
            &project.id,
            None,
            "git",
            &[
                "rev-parse".to_string(),
                "--verify".to_string(),
                "nonexistent-ref-xyz".to_string(),
            ],
            30,
            16_384,
        )
        .await
        .expect("run failing verification");
    assert_eq!(fail.trust_tier, TrustTier::RunnerVerified);
    assert_ne!(fail.exit_code, 0);
    assert_eq!(fail.task_id.as_deref(), Some(task.id.as_str()));

    let handoff = db
        .create_handoff(CreateHandoff {
            project_id: project.id.clone(),
            task_id: task.id.clone(),
            from_agent: "builder-1".to_string(),
            before_snapshot_id: None,
            after_snapshot_id: None,
            summary: "Collected verification evidence".to_string(),
            decisions: vec!["use explicit args".to_string()],
            open_questions: vec![],
            proposed_next_step: "Fix failing ref lookup".to_string(),
            expected_files: vec!["main.rs".to_string(), "tests/lookup.rs".to_string()],
        })
        .await
        .expect("create handoff");

    let attached = db
        .attach_unlinked_verifications_to_handoff(&task.id, &handoff.id)
        .await
        .expect("attach verifications");
    assert_eq!(attached, 2);

    let _agent_claim = db
        .record_verification(RecordVerification {
            project_id: project.id.clone(),
            task_id: Some(task.id.clone()),
            handoff_id: Some(handoff.id.clone()),
            command: "echo claimed-ok".to_string(),
            exit_code: 0,
            output_excerpt: "claimed-ok".to_string(),
            trust_tier: TrustTier::AgentReported,
            duration_ms: 0,
        })
        .await
        .expect("record agent reported claim");

    let packet = service
        .build_handoff_markdown_packet(&handoff.id, 16_384)
        .await
        .expect("build packet");
    assert!(packet.contains("[RUNNER VERIFIED]"));
    assert!(packet.contains("[AGENT REPORTED]"));
    assert!(packet.contains("Proposed Next Step"));
    assert!(packet.contains("Fix failing ref lookup"));
    assert!(packet.contains("tests/lookup.rs"));

    let graph = service
        .build_task_graph(&project.id, &task.id)
        .await
        .expect("build task graph");
    assert!(graph.mermaid.contains("checks: 2/3 pass 1 FAIL"));
}

#[tokio::test]
async fn test_trajectories_jsonl_export_and_only_decided_filter() {
    let temp = TempDirGuard::new("export-jsonl");
    let (service, repo) = setup_repo_and_service(&temp).await;
    let project = service
        .init_project(&repo, None)
        .await
        .expect("init project");
    let db = service.db();

    let task = db
        .create_task(CreateTask {
            project_id: project.id.clone(),
            title: "Export learning tuples".to_string(),
            goal: "Produce valid NDJSON trajectories".to_string(),
            created_by_agent: "builder-1".to_string(),
        })
        .await
        .expect("create task");
    let _ = db
        .update_task_status(&task.id, TaskStatus::InProgress, 40)
        .await
        .expect("mark in_progress");

    let before = service
        .take_snapshot(&project.id, Some(&task.id), "before")
        .await
        .expect("before snapshot");

    let _prompt = service
        .record_event_with_auto_links(RecordEvent {
            project_id: project.id.clone(),
            task_id: Some(task.id.clone()),
            snapshot_id: None,
            event_type: EventType::Prompt,
            agent_id: "human".to_string(),
            content: "Implement parser guard".to_string(),
            metadata_json: "{}".to_string(),
            telemetry_source: TelemetrySource::Hook,
        })
        .await
        .expect("prompt event");
    let _error = service
        .record_event_with_auto_links(RecordEvent {
            project_id: project.id.clone(),
            task_id: Some(task.id.clone()),
            snapshot_id: None,
            event_type: EventType::Error,
            agent_id: "builder-1".to_string(),
            content: "panic on empty input".to_string(),
            metadata_json: "{}".to_string(),
            telemetry_source: TelemetrySource::Hook,
        })
        .await
        .expect("error event");

    std::fs::write(repo.join("main.rs"), "fn main() { /* v1 */ }\n").expect("edit v1");
    let after = service
        .take_snapshot(&project.id, Some(&task.id), "after")
        .await
        .expect("after snapshot");

    let verification = service
        .run_verification(
            &project.id,
            Some(&task.id),
            "git",
            &["--version".to_string()],
            30,
            16_384,
        )
        .await
        .expect("verification");

    let handoff = db
        .create_handoff(CreateHandoff {
            project_id: project.id.clone(),
            task_id: task.id.clone(),
            from_agent: "builder-1".to_string(),
            before_snapshot_id: Some(before.id),
            after_snapshot_id: Some(after.id),
            summary: "Added initial guard".to_string(),
            decisions: vec!["early return".to_string()],
            open_questions: vec![],
            proposed_next_step: "Add edge-case tests".to_string(),
            expected_files: vec!["main.rs".to_string()],
        })
        .await
        .expect("create handoff");
    let _ = db
        .attach_unlinked_verifications_to_handoff(&task.id, &handoff.id)
        .await
        .expect("attach verification");

    let _pending_review = db
        .create_review(CreateReview {
            handoff_id: handoff.id.clone(),
            reviewer_agent: "reviewer-pending".to_string(),
            feedback: "Waiting on human".to_string(),
            proposed_instructions: "Hold".to_string(),
            expected_outcome: String::new(),
            expected_files: vec![],
            risk_notes: String::new(),
        })
        .await
        .expect("pending review");

    let edited_review = db
        .create_review(CreateReview {
            handoff_id: handoff.id.clone(),
            reviewer_agent: "reviewer-1".to_string(),
            feedback: "Tighten guard".to_string(),
            proposed_instructions: "Handle whitespace".to_string(),
            expected_outcome: "Whitespace inputs rejected cleanly".to_string(),
            expected_files: vec!["main.rs".to_string()],
            risk_notes: "May change exit code for blank strings".to_string(),
        })
        .await
        .expect("review to edit");

    std::fs::write(repo.join("main.rs"), "fn main() { /* v2 fixed */ }\n").expect("edit v2");
    let resolved = service
        .take_snapshot(&project.id, Some(&task.id), "resolved")
        .await
        .expect("resolved snapshot");
    let _ = service
        .decide_review_with_auto_links(
            &edited_review.id,
            HumanStatus::Edited,
            Some("Handle whitespace and empty strings".to_string()),
            Some(resolved.id),
        )
        .await
        .expect("decide review");

    let all_jsonl = service
        .export_trajectories_jsonl(&project.id, &TrajectoryExportOptions::default())
        .await
        .expect("export all jsonl");
    let all_lines: Vec<&str> = all_jsonl.lines().collect();
    assert_eq!(all_lines.len(), 2);
    let parsed_all: Vec<TrajectoryRecord> = all_lines
        .iter()
        .map(|line| serde_json::from_str(line).expect("parse trajectory line"))
        .collect();
    let edited_record = parsed_all
        .iter()
        .find(|rec| rec.human_gate.human_edited)
        .expect("edited record");
    assert_eq!(edited_record.schema_version, TRAJECTORY_SCHEMA_VERSION);
    assert!(edited_record.state_before.before_sha.is_some());
    assert!(
        edited_record
            .action
            .unified_diff
            .as_deref()
            .is_some_and(|diff| diff.contains("+fn main() { /* v1 */ }"))
    );
    assert_eq!(edited_record.signal.verifications.len(), 1);
    assert_eq!(edited_record.signal.verifications[0].id, verification.id);
    assert_eq!(
        edited_record.signal.expected_outcome.as_deref(),
        Some("Whitespace inputs rejected cleanly")
    );
    assert_eq!(edited_record.signal.expected_files, vec!["main.rs"]);
    assert_eq!(
        edited_record.signal.risk_notes.as_deref(),
        Some("May change exit code for blank strings")
    );
    assert!(
        edited_record
            .resolution
            .fix_unified_diff
            .as_deref()
            .is_some_and(|diff| diff.contains("+fn main() { /* v2 fixed */ }"))
    );

    let decided_jsonl = service
        .export_trajectories_jsonl(
            &project.id,
            &TrajectoryExportOptions {
                only_decided: true,
                max_diff_bytes: 16_384,
            },
        )
        .await
        .expect("export only decided jsonl");
    let decided_lines: Vec<&str> = decided_jsonl.lines().collect();
    assert_eq!(decided_lines.len(), 1);
    let only_rec: TrajectoryRecord =
        serde_json::from_str(decided_lines[0]).expect("parse decided record");
    assert_eq!(only_rec.human_gate.human_status.as_deref(), Some("edited"));
    assert!(only_rec.human_gate.human_edited);
}
