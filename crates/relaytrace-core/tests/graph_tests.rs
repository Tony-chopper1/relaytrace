use std::path::PathBuf;

use relaytrace_core::{
    BridgeService, CreateHandoff, CreateReview, CreateTask, Database, EdgeRelation, EventType,
    HumanStatus, NewGraphEdge, NodeType, RecordEvent, RelayTraceConfig, TaskStatus,
    TelemetrySource,
};
use uuid::Uuid;

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(label: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("relaytrace-graph-{label}-{}", Uuid::new_v4()));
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
async fn test_project_graph_rollups_and_cross_cutting_prompt() {
    let temp = TempDirGuard::new("project-overview");
    let (service, repo) = setup_service(&temp).await;
    let project = service
        .init_project(&repo, None)
        .await
        .expect("init project");
    let db = service.db();

    let t1 = db
        .create_task(CreateTask {
            project_id: project.id.clone(),
            title: "Core schema".to_string(),
            goal: "Create normalized schema".to_string(),
            created_by_agent: "builder-1".to_string(),
        })
        .await
        .expect("create t1");
    let _ = db
        .update_task_status(&t1.id, TaskStatus::Done, 100)
        .await
        .expect("mark t1 done");

    let t2 = db
        .create_task(CreateTask {
            project_id: project.id.clone(),
            title: "Graph engine".to_string(),
            goal: "Render Mermaid graphs".to_string(),
            created_by_agent: "builder-1".to_string(),
        })
        .await
        .expect("create t2");
    let _ = db
        .update_task_status(&t2.id, TaskStatus::InProgress, 50)
        .await
        .expect("mark t2 in_progress");

    // Cross-cutting prompt linked to both tasks.
    let p1 = db
        .record_event(RecordEvent {
            project_id: project.id.clone(),
            task_id: Some(t1.id.clone()),
            snapshot_id: None,
            event_type: EventType::Prompt,
            agent_id: "human".to_string(),
            content: "Cross cutting architecture shift".to_string(),
            metadata_json: "{}".to_string(),
            telemetry_source: TelemetrySource::Hook,
        })
        .await
        .expect("record p1");

    // Routine unlinked events (must NOT appear in project overview nodes).
    let routine_prompt = db
        .record_event(RecordEvent {
            project_id: project.id.clone(),
            task_id: Some(t2.id.clone()),
            snapshot_id: None,
            event_type: EventType::Prompt,
            agent_id: "builder-1".to_string(),
            content: "ROUTINE_HIDDEN_PROMPT".to_string(),
            metadata_json: "{}".to_string(),
            telemetry_source: TelemetrySource::Mcp,
        })
        .await
        .expect("record routine prompt");
    let _routine_error = db
        .record_event(RecordEvent {
            project_id: project.id.clone(),
            task_id: Some(t2.id.clone()),
            snapshot_id: None,
            event_type: EventType::Error,
            agent_id: "builder-1".to_string(),
            content: "ROUTINE_HIDDEN_ERROR".to_string(),
            metadata_json: "{}".to_string(),
            telemetry_source: TelemetrySource::Hook,
        })
        .await
        .expect("record routine error");

    let _ = db
        .add_graph_edge(NewGraphEdge {
            project_id: project.id.clone(),
            from_type: NodeType::Task,
            from_id: t2.id.clone(),
            to_type: NodeType::Task,
            to_id: t1.id.clone(),
            relation: EdgeRelation::DependsOn,
            weight: 1.0,
        })
        .await
        .expect("link t2 -> t1");
    let _ = db
        .add_graph_edge(NewGraphEdge {
            project_id: project.id.clone(),
            from_type: NodeType::Event,
            from_id: p1.id.clone(),
            to_type: NodeType::Task,
            to_id: t1.id.clone(),
            relation: EdgeRelation::ChangedScope,
            weight: 1.0,
        })
        .await
        .expect("link p1 -> t1");
    let _ = db
        .add_graph_edge(NewGraphEdge {
            project_id: project.id.clone(),
            from_type: NodeType::Event,
            from_id: p1.id.clone(),
            to_type: NodeType::Task,
            to_id: t2.id.clone(),
            relation: EdgeRelation::Spawned,
            weight: 1.0,
        })
        .await
        .expect("link p1 -> t2");

    let graph = service
        .build_project_graph(&project.id)
        .await
        .expect("build project graph");

    assert_eq!(graph.summary.total_tasks, 2);
    assert_eq!(graph.summary.completed_tasks, 1);
    assert_eq!(graph.summary.overall_progress_pct, 75);
    assert_eq!(graph.summary.total_prompts, 2);
    assert_eq!(graph.summary.total_errors, 1);
    assert_eq!(graph.summary.hook_verified_events, 2);
    assert_eq!(graph.summary.self_reported_events, 1);

    assert!(graph.mermaid.starts_with("graph TD"));
    assert!(graph.mermaid.contains("Core schema"));
    assert!(graph.mermaid.contains("Graph engine"));
    assert!(graph.mermaid.contains("1 prompts | 0 errs"));
    assert!(graph.mermaid.contains("1 prompts | 1 errs"));
    assert!(graph.mermaid.contains("Cross cutting architecture shift"));
    assert!(graph.mermaid.contains("depends_on"));
    assert!(graph.mermaid.contains("changed_scope"));
    assert!(graph.mermaid.contains("spawned"));
    assert!(!graph.mermaid.contains("ROUTINE_HIDDEN_PROMPT"));
    assert!(!graph.mermaid.contains("ROUTINE_HIDDEN_ERROR"));
    assert!(!graph.nodes.iter().any(|n| n.id == routine_prompt.id));
    assert!(graph.nodes.iter().any(|n| n.id == p1.id));
}

#[tokio::test]
async fn test_task_drilldown_and_auto_linking() {
    let temp = TempDirGuard::new("task-drilldown");
    let (service, repo) = setup_service(&temp).await;
    let project = service
        .init_project(&repo, None)
        .await
        .expect("init project");
    let db = service.db();

    let task = db
        .create_task(CreateTask {
            project_id: project.id.clone(),
            title: "Parser fix".to_string(),
            goal: "Fix edge case in lexer".to_string(),
            created_by_agent: "builder-1".to_string(),
        })
        .await
        .expect("create task");

    std::fs::write(repo.join("lexer.rs"), "pub fn lex() {}\n").expect("write lexer.rs");
    let before_snap = service
        .take_snapshot(&project.id, Some(&task.id), "before fix")
        .await
        .expect("before snapshot");

    let prompt = service
        .record_event_with_auto_links(RecordEvent {
            project_id: project.id.clone(),
            task_id: Some(task.id.clone()),
            snapshot_id: None,
            event_type: EventType::Prompt,
            agent_id: "human".to_string(),
            content: "Handle empty input safely".to_string(),
            metadata_json: "{}".to_string(),
            telemetry_source: TelemetrySource::Hook,
        })
        .await
        .expect("record prompt");

    let error = service
        .record_event_with_auto_links(RecordEvent {
            project_id: project.id.clone(),
            task_id: Some(task.id.clone()),
            snapshot_id: None,
            event_type: EventType::Error,
            agent_id: "builder-1".to_string(),
            content: "index out of bounds on empty slice".to_string(),
            metadata_json: "{}".to_string(),
            telemetry_source: TelemetrySource::Mcp,
        })
        .await
        .expect("record error");

    std::fs::write(
        repo.join("lexer.rs"),
        "pub fn lex() -> &'static str { \"\" }\n",
    )
    .expect("edit lexer.rs");
    let after_snap = service
        .take_snapshot(&project.id, Some(&task.id), "after fix")
        .await
        .expect("after snapshot");

    let handoff = db
        .create_handoff(CreateHandoff {
            project_id: project.id.clone(),
            task_id: task.id.clone(),
            from_agent: "builder-1".to_string(),
            before_snapshot_id: Some(before_snap.id.clone()),
            after_snapshot_id: Some(after_snap.id.clone()),
            summary: "Guarded empty slice".to_string(),
            decisions: vec!["return empty slice".to_string()],
            open_questions: vec![],
            proposed_next_step: "Add property test".to_string(),
            expected_files: vec!["lexer.rs".to_string()],
        })
        .await
        .expect("create handoff");

    let review = db
        .create_review(CreateReview {
            handoff_id: handoff.id.clone(),
            reviewer_agent: "reviewer-1".to_string(),
            feedback: "Looks solid".to_string(),
            proposed_instructions: "Ship it".to_string(),
            expected_outcome: String::new(),
            expected_files: vec![],
            risk_notes: String::new(),
        })
        .await
        .expect("create review");

    let resolved_snap = service
        .take_snapshot(&project.id, Some(&task.id), "resolved fix")
        .await
        .expect("resolved snapshot");

    let _ = service
        .decide_review_with_auto_links(
            &review.id,
            HumanStatus::Approved,
            Some("Approved with test".to_string()),
            Some(resolved_snap.id.clone()),
        )
        .await
        .expect("decide review with auto-links");

    let stored_edges = db
        .list_graph_edges(&project.id)
        .await
        .expect("list graph edges");
    assert!(stored_edges.iter().any(|edge| {
        edge.from_type == NodeType::Event
            && edge.from_id == prompt.id
            && edge.to_type == NodeType::Event
            && edge.to_id == error.id
            && edge.relation == EdgeRelation::CausedErrorIn
    }));
    assert!(stored_edges.iter().any(|edge| {
        edge.from_type == NodeType::Review
            && edge.from_id == review.id
            && edge.to_type == NodeType::Snapshot
            && edge.to_id == resolved_snap.id
            && edge.relation == EdgeRelation::FixedBy
    }));

    let graph = service
        .build_task_graph(&project.id, &task.id)
        .await
        .expect("build task graph");

    assert_eq!(graph.summary.zoom, format!("task:{}", task.id));
    assert!(graph.mermaid.starts_with("graph TD"));
    assert!(graph.nodes.iter().any(|n| n.id == task.id));
    assert!(graph.nodes.iter().any(|n| n.id == before_snap.id));
    assert!(graph.nodes.iter().any(|n| n.id == after_snap.id));
    assert!(graph.nodes.iter().any(|n| n.id == resolved_snap.id));
    assert!(graph.nodes.iter().any(|n| n.id == prompt.id));
    assert!(graph.nodes.iter().any(|n| n.id == error.id));
    assert!(graph.nodes.iter().any(|n| n.id == handoff.id));
    assert!(graph.nodes.iter().any(|n| n.id == review.id));
    assert!(graph.mermaid.contains("caused_error_in"));
    assert!(graph.mermaid.contains("fixed_by"));
    assert!(graph.mermaid.contains("reviewed_by"));
}

#[tokio::test]
async fn test_mermaid_label_sanitization_and_utf8_safety() {
    let temp = TempDirGuard::new("sanitize-utf8");
    let (service, repo) = setup_service(&temp).await;
    let project = service
        .init_project(&repo, None)
        .await
        .expect("init project");
    let db = service.db();

    let tricky_title = "Fix \"quotes\" [brackets] <script>|pipes|\nline2 🚀 ರಿಲೇಟ್ರೇಸ್";
    let tricky_prompt = "Check {braces} (parens); `ticks` <tag>\n\t🌟 ಕನ್ನಡ 日本語";

    let task = db
        .create_task(CreateTask {
            project_id: project.id.clone(),
            title: tricky_title.to_string(),
            goal: "Verify label escaping".to_string(),
            created_by_agent: "builder-1".to_string(),
        })
        .await
        .expect("create tricky task");

    let prompt = db
        .record_event(RecordEvent {
            project_id: project.id.clone(),
            task_id: Some(task.id.clone()),
            snapshot_id: None,
            event_type: EventType::Prompt,
            agent_id: "human".to_string(),
            content: tricky_prompt.to_string(),
            metadata_json: "{}".to_string(),
            telemetry_source: TelemetrySource::Manual,
        })
        .await
        .expect("record tricky prompt");

    let graph = service
        .build_task_graph(&project.id, &task.id)
        .await
        .expect("build sanitized task graph");

    assert!(std::str::from_utf8(graph.mermaid.as_bytes()).is_ok());

    let task_node = graph
        .nodes
        .iter()
        .find(|n| n.id == task.id)
        .expect("task node");
    let prompt_node = graph
        .nodes
        .iter()
        .find(|n| n.id == prompt.id)
        .expect("prompt node");

    assert!(!task_node.label.contains('"'));
    assert!(!task_node.label.contains('\n'));
    assert!(!task_node.label.contains("<script>"));
    assert!(!task_node.label.contains("[brackets]"));
    assert!(!task_node.label.contains("|pipes|"));
    assert!(task_node.label.contains("'quotes'"));

    assert!(!prompt_node.label.contains('"'));
    assert!(!prompt_node.label.contains('\n'));
    assert!(!prompt_node.label.contains('\t'));
    assert!(!prompt_node.label.contains('{'));
    assert!(!prompt_node.label.contains('}'));
    assert!(!prompt_node.label.contains('('));
    assert!(!prompt_node.label.contains(')'));
    assert!(!prompt_node.label.contains(';'));
    assert!(!prompt_node.label.contains('`'));
    assert!(!prompt_node.label.contains('<'));
    assert!(!prompt_node.label.contains('>'));
    assert!(prompt_node.label.contains("ಕನ್ನಡ"));
    assert!(prompt_node.label.contains("🌟"));
}
