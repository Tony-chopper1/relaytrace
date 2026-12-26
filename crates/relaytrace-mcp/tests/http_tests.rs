use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use relaytrace_core::{
    BridgeService, CreateHandoff, CreateTask, Database, EventType, RecordEvent, RelayTraceConfig,
    TaskStatus, TelemetrySource,
};
use relaytrace_mcp::build_http_router;
use reqwest::StatusCode;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!("relaytrace-http-{label}-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

struct TestServer {
    base_url: String,
    service: Arc<BridgeService>,
    client: reqwest::Client,
    ct: CancellationToken,
    task: tokio::task::JoinHandle<()>,
}

impl TestServer {
    async fn start(home_dir: &Path) -> Self {
        let config = RelayTraceConfig::from_home(home_dir.to_path_buf());
        let db = Database::open(&config.db_path).await.expect("open db");
        let service = Arc::new(BridgeService::new(db, config));
        let ct = CancellationToken::new();
        let router = build_http_router(Arc::clone(&service), Some(ct.clone()));
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral port");
        let addr = listener.local_addr().expect("local addr");
        let shutdown = ct.clone();
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, router)
                .with_graceful_shutdown(async move { shutdown.cancelled_owned().await })
                .await;
        });
        Self {
            base_url: format!("http://{addr}"),
            service,
            client: reqwest::Client::new(),
            ct,
            task,
        }
    }

    async fn stop(self) {
        self.ct.cancel();
        let _ = self.task.await;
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

#[tokio::test]
async fn test_health_and_projects_api() {
    let temp = TempDirGuard::new("health-projects");
    let repo = temp.path.join("alpha");
    std::fs::create_dir_all(&repo).expect("create repo dir");

    let server = TestServer::start(&temp.path.join("home")).await;
    let project = server
        .service
        .init_project(&repo, None)
        .await
        .expect("init project");

    let health_resp = server
        .client
        .get(format!("{}/health", server.base_url))
        .send()
        .await
        .expect("GET /health");
    assert_eq!(health_resp.status(), StatusCode::OK);
    let health: Value = health_resp.json().await.expect("parse health json");
    assert_eq!(health["status"], "ok");
    assert_eq!(health["mcp_endpoint"], "/mcp");

    let projects_resp = server
        .client
        .get(format!("{}/api/projects", server.base_url))
        .send()
        .await
        .expect("GET /api/projects");
    assert_eq!(projects_resp.status(), StatusCode::OK);
    let projects: Value = projects_resp.json().await.expect("parse projects json");
    let items = projects.as_array().expect("projects array");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], project.id);

    server.stop().await;
}

#[tokio::test]
async fn test_silent_hooks_auto_attach_and_snapshot() {
    let temp = TempDirGuard::new("silent-hooks");
    let repo = temp.path.join("hook-repo");
    std::fs::create_dir_all(&repo).expect("create repo dir");

    run_user_git(&repo, &["init"]);
    std::fs::write(repo.join("lib.rs"), "pub fn v() -> u32 { 1 }\n").expect("write lib.rs");
    run_user_git(&repo, &["add", "lib.rs"]);
    run_user_git(&repo, &["commit", "-m", "initial commit"]);
    let head_before = run_user_git(&repo, &["rev-parse", "HEAD"]);
    let refs_before = run_user_git(&repo, &["for-each-ref"]);

    let server = TestServer::start(&temp.path.join("home")).await;
    let project = server
        .service
        .init_project(&repo, None)
        .await
        .expect("init project");
    let task = server
        .service
        .db()
        .create_task(CreateTask {
            project_id: project.id.clone(),
            title: "Hook test".to_string(),
            goal: "Verify silent hook attachment".to_string(),
            created_by_agent: "coder-1".to_string(),
        })
        .await
        .expect("create task");
    let _ = server
        .service
        .db()
        .update_task_status(&task.id, TaskStatus::InProgress, 10)
        .await
        .expect("mark task in_progress");

    let repo_path = repo.to_string_lossy().into_owned();
    let prompt_resp = server
        .client
        .post(format!("{}/hooks/prompt", server.base_url))
        .json(&json!({
            "project_path": repo_path,
            "agent_id": "claude-hook",
            "content": "Add boundary check"
        }))
        .send()
        .await
        .expect("POST /hooks/prompt");
    assert_eq!(prompt_resp.status(), StatusCode::CREATED);
    let prompt_event: Value = prompt_resp.json().await.expect("parse prompt event");
    assert_eq!(prompt_event["task_id"], task.id);
    assert_eq!(prompt_event["telemetry_source"], "hook");

    let error_resp = server
        .client
        .post(format!("{}/hooks/error", server.base_url))
        .json(&json!({
            "project_path": repo_path,
            "agent_id": "claude-hook",
            "content": "compile error E0308"
        }))
        .send()
        .await
        .expect("POST /hooks/error");
    assert_eq!(error_resp.status(), StatusCode::CREATED);
    let error_event: Value = error_resp.json().await.expect("parse error event");
    assert_eq!(error_event["task_id"], task.id);
    assert_eq!(error_event["telemetry_source"], "hook");

    std::fs::write(repo.join("lib.rs"), "pub fn v() -> u32 { 2 }\n").expect("edit lib.rs");
    let turn_end_resp = server
        .client
        .post(format!("{}/hooks/turn-end", server.base_url))
        .json(&json!({
            "project_path": repo_path,
            "agent_id": "claude-hook",
            "note": "turn finished cleanly"
        }))
        .send()
        .await
        .expect("POST /hooks/turn-end");
    assert_eq!(turn_end_resp.status(), StatusCode::CREATED);
    let turn_end: Value = turn_end_resp.json().await.expect("parse turn-end");
    assert_eq!(turn_end["snapshot"]["task_id"], task.id);
    assert!(
        turn_end["snapshot"]["files_changed"]
            .as_array()
            .expect("files_changed array")
            .iter()
            .any(|path| path == "lib.rs")
    );
    assert_eq!(turn_end["event"]["task_id"], task.id);
    assert_eq!(turn_end["event"]["telemetry_source"], "hook");
    assert_eq!(turn_end["event"]["snapshot_id"], turn_end["snapshot"]["id"]);

    let metrics = server
        .service
        .db()
        .get_task_metrics(&task.id)
        .await
        .expect("task metrics");
    assert_eq!(metrics.prompt_count, 1);
    assert_eq!(metrics.error_count, 1);
    assert_eq!(metrics.hook_verified_count, 3);
    assert_eq!(metrics.self_reported_count, 0);

    assert_eq!(run_user_git(&repo, &["rev-parse", "HEAD"]), head_before);
    assert_eq!(run_user_git(&repo, &["for-each-ref"]), refs_before);

    server.stop().await;
}

#[tokio::test]
async fn test_web_handoff_packet_and_http_human_gate() {
    let temp = TempDirGuard::new("web-packet");
    let repo = temp.path.join("web-repo");
    std::fs::create_dir_all(&repo).expect("create repo dir");
    std::fs::write(
        repo.join("calc.rs"),
        "pub fn add(a: i32, b: i32) -> i32 { a + b }\n",
    )
    .expect("write calc.rs");

    let server = TestServer::start(&temp.path.join("home")).await;
    let project = server
        .service
        .init_project(&repo, None)
        .await
        .expect("init project");
    let task = server
        .service
        .db()
        .create_task(CreateTask {
            project_id: project.id.clone(),
            title: "Overflow guard".to_string(),
            goal: "Switch add to checked_add".to_string(),
            created_by_agent: "builder-1".to_string(),
        })
        .await
        .expect("create task");
    let before = server
        .service
        .take_snapshot(&project.id, Some(&task.id), "before edit")
        .await
        .expect("before snapshot");

    std::fs::write(
        repo.join("calc.rs"),
        "pub fn add(a: i32, b: i32) -> Option<i32> { a.checked_add(b) }\n",
    )
    .expect("edit calc.rs");
    let _ = server
        .service
        .db()
        .record_event(RecordEvent {
            project_id: project.id.clone(),
            task_id: Some(task.id.clone()),
            snapshot_id: None,
            event_type: EventType::Error,
            agent_id: "builder-1".to_string(),
            content: "integer overflow on i32::MAX + 1".to_string(),
            metadata_json: "{}".to_string(),
            telemetry_source: TelemetrySource::Hook,
        })
        .await
        .expect("record error event");
    let after = server
        .service
        .take_snapshot(&project.id, Some(&task.id), "after edit")
        .await
        .expect("after snapshot");

    let handoff = server
        .service
        .db()
        .create_handoff(CreateHandoff {
            project_id: project.id.clone(),
            task_id: task.id.clone(),
            from_agent: "builder-1".to_string(),
            before_snapshot_id: Some(before.id),
            after_snapshot_id: Some(after.id.clone()),
            summary: "Changed signature to checked_add".to_string(),
            decisions: vec!["return Option<i32>".to_string()],
            open_questions: vec!["update callers?".to_string()],
            proposed_next_step: "Add unit tests for overflow".to_string(),
            expected_files: vec!["calc.rs".to_string()],
        })
        .await
        .expect("create handoff");

    let packet_resp = server
        .client
        .get(format!(
            "{}/api/handoffs/{}/packet",
            server.base_url, handoff.id
        ))
        .send()
        .await
        .expect("GET packet");
    assert_eq!(packet_resp.status(), StatusCode::OK);
    let packet: Value = packet_resp.json().await.expect("parse packet json");
    assert_eq!(packet["handoff_id"], handoff.id);
    assert_eq!(packet["task_id"], task.id);
    let markdown = packet["markdown"].as_str().expect("markdown string");
    assert!(markdown.contains("Overflow guard"));
    assert!(markdown.contains("integer overflow on i32::MAX + 1"));
    assert!(markdown.contains("+pub fn add(a: i32, b: i32) -> Option<i32>"));

    let review_resp = server
        .client
        .post(format!(
            "{}/api/handoffs/{}/reviews",
            server.base_url, handoff.id
        ))
        .json(&json!({
            "reviewer_agent": "chatgpt-web",
            "feedback": "Good fix; verify callers handle None.",
            "proposed_instructions": "Add overflow unit test.",
            "expected_outcome": "Overflow cases covered by tests",
            "expected_files": ["calc.rs"],
            "risk_notes": "Check downstream Option unwraps"
        }))
        .send()
        .await
        .expect("POST review");
    assert_eq!(review_resp.status(), StatusCode::CREATED);
    let review: Value = review_resp.json().await.expect("parse review json");
    let review_id = review["id"].as_str().expect("review id");
    assert_eq!(review["human_status"], "pending");
    assert_eq!(
        review["expected_outcome"],
        "Overflow cases covered by tests"
    );
    assert_eq!(review["expected_files"], json!(["calc.rs"]));
    assert_eq!(review["risk_notes"], "Check downstream Option unwraps");
    assert!(
        server
            .service
            .db()
            .get_approved_reviews_for_task(&task.id)
            .await
            .expect("approved reviews before gate")
            .is_empty()
    );

    let bad_decide_resp = server
        .client
        .post(format!(
            "{}/api/reviews/{review_id}/decide",
            server.base_url
        ))
        .json(&json!({
            "decision": "edited",
            "final_instructions": "   "
        }))
        .send()
        .await
        .expect("POST invalid decide");
    assert_eq!(bad_decide_resp.status(), StatusCode::BAD_REQUEST);

    let decide_resp = server
        .client
        .post(format!(
            "{}/api/reviews/{review_id}/decide",
            server.base_url
        ))
        .json(&json!({
            "decision": "edited",
            "final_instructions": "Add tests for i32::MAX + 1 and i32::MIN - 1."
        }))
        .send()
        .await
        .expect("POST valid decide");
    assert_eq!(decide_resp.status(), StatusCode::OK);
    let decided: Value = decide_resp.json().await.expect("parse decided review");
    assert_eq!(decided["human_status"], "edited");

    let approved = server
        .service
        .db()
        .get_approved_reviews_for_task(&task.id)
        .await
        .expect("approved reviews after gate");
    assert_eq!(approved.len(), 1);
    assert_eq!(
        approved[0].human_final_instructions.as_deref(),
        Some("Add tests for i32::MAX + 1 and i32::MIN - 1.")
    );

    // Also smoke-check overview and auto-parent diff API endpoints.
    let overview_resp = server
        .client
        .get(format!(
            "{}/api/projects/{}/overview",
            server.base_url, project.id
        ))
        .send()
        .await
        .expect("GET overview");
    assert_eq!(overview_resp.status(), StatusCode::OK);
    let overview: Value = overview_resp.json().await.expect("parse overview");
    assert_eq!(
        overview["pending_reviews"]
            .as_array()
            .expect("pending")
            .len(),
        0
    );

    let diff_resp = server
        .client
        .get(format!(
            "{}/api/projects/{}/snapshots/{}/diff",
            server.base_url, project.id, after.id
        ))
        .send()
        .await
        .expect("GET diff");
    assert_eq!(diff_resp.status(), StatusCode::OK);
    let diff: Value = diff_resp.json().await.expect("parse diff");
    assert!(
        diff["unified_diff"]
            .as_str()
            .expect("unified_diff")
            .contains("checked_add")
    );

    // Run verification via HTTP, attach to handoff, and check verifications + trajectories NDJSON.
    let verify_resp = server
        .client
        .post(format!(
            "{}/api/projects/{}/verify",
            server.base_url, project.id
        ))
        .json(&json!({
            "task_id": task.id,
            "program": "git",
            "args": ["--version"]
        }))
        .send()
        .await
        .expect("POST verify");
    assert_eq!(verify_resp.status(), StatusCode::CREATED);
    let verify_json: Value = verify_resp.json().await.expect("parse verify");
    assert_eq!(verify_json["trust_tier"], "runner_verified");
    assert_eq!(verify_json["exit_code"], 0);

    let attached = server
        .service
        .db()
        .attach_unlinked_verifications_to_handoff(&task.id, &handoff.id)
        .await
        .expect("attach verification to handoff");
    assert_eq!(attached, 1);

    let verifications_resp = server
        .client
        .get(format!(
            "{}/api/handoffs/{}/verifications",
            server.base_url, handoff.id
        ))
        .send()
        .await
        .expect("GET verifications");
    assert_eq!(verifications_resp.status(), StatusCode::OK);
    let verifications: Value = verifications_resp
        .json()
        .await
        .expect("parse verifications");
    assert_eq!(
        verifications.as_array().expect("verifications array").len(),
        1
    );

    let traj_resp = server
        .client
        .get(format!(
            "{}/api/projects/{}/trajectories?only_decided=true",
            server.base_url, project.id
        ))
        .send()
        .await
        .expect("GET trajectories");
    assert_eq!(traj_resp.status(), StatusCode::OK);
    assert!(
        traj_resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|ct| ct.starts_with("application/x-ndjson"))
    );
    let ndjson = traj_resp.text().await.expect("trajectories text");
    let lines: Vec<&str> = ndjson.lines().collect();
    assert_eq!(lines.len(), 1);
    let rec: Value = serde_json::from_str(lines[0]).expect("parse trajectory jsonl line");
    assert_eq!(rec["human_gate"]["human_status"], "edited");
    assert_eq!(
        rec["signal"]["verifications"]
            .as_array()
            .expect("verif")
            .len(),
        1
    );

    server.stop().await;
}

#[tokio::test]
async fn test_streamable_http_mcp_roundtrip() {
    let temp = TempDirGuard::new("mcp-http");
    let repo = temp.path.join("mcp-repo");
    std::fs::create_dir_all(&repo).expect("create repo dir");

    let server = TestServer::start(&temp.path.join("home")).await;
    let project = server
        .service
        .init_project(&repo, None)
        .await
        .expect("init project");
    let mcp_url = format!("{}/mcp", server.base_url);

    let init_resp = server
        .client
        .post(&mcp_url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "http-test-client", "version": "0.1.0" }
            }
        }))
        .send()
        .await
        .expect("POST /mcp initialize");
    assert_eq!(init_resp.status(), StatusCode::OK);
    assert!(init_resp.headers().get("mcp-session-id").is_none());
    let init_body: Value = init_resp.json().await.expect("parse init json");
    assert!(init_body["result"]["capabilities"]["tools"].is_object());
    assert!(init_body["result"]["serverInfo"]["name"].is_string());

    let list_resp = server
        .client
        .post(&mcp_url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list",
            "params": {}
        }))
        .send()
        .await
        .expect("POST /mcp tools/list");
    assert_eq!(list_resp.status(), StatusCode::OK);
    let list_body: Value = list_resp.json().await.expect("parse tools/list json");
    let tool_names: BTreeSet<&str> = list_body["result"]["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    let expected: BTreeSet<&str> = [
        "get_project_status",
        "start_or_resume_task",
        "log_activity",
        "submit_handoff",
        "get_handoff_context",
        "submit_review",
        "get_approved_feedback",
        "link_nodes",
        "get_project_graph",
    ]
    .into_iter()
    .collect();
    assert_eq!(tool_names, expected);

    // Verify graph endpoint in both JSON and Mermaid text formats.
    let graph_json_resp = server
        .client
        .get(format!(
            "{}/api/projects/{}/graph",
            server.base_url, project.id
        ))
        .send()
        .await
        .expect("GET graph json");
    assert_eq!(graph_json_resp.status(), StatusCode::OK);
    let graph_json: Value = graph_json_resp.json().await.expect("parse graph json");
    assert_eq!(graph_json["summary"]["project_id"], project.id);
    assert!(
        graph_json["mermaid"]
            .as_str()
            .expect("mermaid field")
            .starts_with("graph TD")
    );

    let graph_mermaid_resp = server
        .client
        .get(format!(
            "{}/api/projects/{}/graph?format=mermaid",
            server.base_url, project.id
        ))
        .send()
        .await
        .expect("GET graph mermaid");
    assert_eq!(graph_mermaid_resp.status(), StatusCode::OK);
    assert!(
        graph_mermaid_resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|ct| ct.starts_with("text/plain"))
    );
    let graph_mermaid = graph_mermaid_resp.text().await.expect("graph mermaid text");
    assert!(graph_mermaid.starts_with("graph TD"));

    let call_resp = server
        .client
        .post(&mcp_url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "get_project_status",
                "arguments": {
                    "project_path": repo.to_string_lossy().into_owned()
                }
            }
        }))
        .send()
        .await
        .expect("POST /mcp tools/call");
    assert_eq!(call_resp.status(), StatusCode::OK);
    let call_body: Value = call_resp.json().await.expect("parse tools/call json");
    assert_ne!(call_body["result"]["isError"], true);
    let text = call_body["result"]["content"][0]["text"]
        .as_str()
        .expect("tool content text");
    let payload: Value = serde_json::from_str(text).expect("parse tool payload");
    assert_eq!(payload["project"]["id"], project.id);

    server.stop().await;
}
