use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use relaytrace_core::{BridgeService, Database, HumanStatus, RelayTraceConfig};
use relaytrace_mcp::RelayTraceMcpServer;
use rmcp::model::{CallToolRequestParams, CallToolResult, ClientConfig};
use rmcp::service::RunningService;
use rmcp::{ClientHandler, RoleClient, ServiceExt};
use serde_json::{Value, json};
use uuid::Uuid;

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!("relaytrace-mcp-{label}-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

#[derive(Debug, Clone, Default)]
struct TestClient;

impl ClientHandler for TestClient {
    fn get_info(&self) -> ClientConfig {
        ClientConfig::default()
    }
}

async fn setup_service(home_dir: &Path) -> Arc<BridgeService> {
    let config = RelayTraceConfig::from_home(home_dir.to_path_buf());
    let db = Database::open(&config.db_path).await.expect("open db");
    Arc::new(BridgeService::new(db, config))
}

async fn connect_pair(
    service: Arc<BridgeService>,
) -> (
    RunningService<RoleClient, TestClient>,
    tokio::task::JoinHandle<()>,
) {
    let (client_io, server_io) = tokio::io::duplex(64 * 1024);
    let server = RelayTraceMcpServer::new(service);
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("serve mcp server");
        let _ = running.waiting().await.expect("wait for mcp server");
    });
    let client = TestClient
        .serve(client_io)
        .await
        .expect("connect mcp client");
    (client, server_task)
}

async fn call_tool_json(
    client: &RunningService<RoleClient, TestClient>,
    name: &'static str,
    args: Value,
) -> Value {
    let obj = args.as_object().expect("tool args object").clone();
    let result = client
        .call_tool(CallToolRequestParams::new(name).with_arguments(obj))
        .await
        .expect("mcp call_tool succeeds at transport level");
    assert_ne!(
        result.is_error,
        Some(true),
        "tool {name} returned error: {:?}",
        result.content
    );
    parse_result_json(&result)
}

fn parse_result_json(result: &CallToolResult) -> Value {
    let text = result
        .content
        .first()
        .and_then(|block| block.as_text())
        .map(|text| text.text.as_str())
        .expect("text content block");
    let parsed: Value = serde_json::from_str(text).expect("parse tool json");
    if let Some(structured) = &result.structured_content {
        assert_eq!(structured, &parsed);
    }
    parsed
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
async fn test_list_tools_exposes_all_9_tools_with_valid_schemas() {
    let temp = TempDirGuard::new("list-tools");
    let service = setup_service(&temp.path.join("home")).await;
    let (client, server_task) = connect_pair(service).await;

    let tools = client.list_all_tools().await.expect("list_all_tools");
    let names: BTreeSet<&str> = tools.iter().map(|tool| tool.name.as_ref()).collect();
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
    assert_eq!(names, expected);

    for tool in &tools {
        let description = tool.description.as_deref().unwrap_or("");
        assert!(
            !description.trim().is_empty(),
            "tool {} missing description",
            tool.name
        );
        assert!(
            tool.input_schema.contains_key("properties"),
            "tool {} input schema missing properties: {:?}",
            tool.name,
            tool.input_schema
        );
    }

    let _ = client.cancel().await;
    let _ = server_task.await;
}

#[tokio::test]
async fn test_full_two_agent_handoff_and_human_gate_loop() {
    let temp = TempDirGuard::new("handoff-loop");
    let repo = temp.path.join("repo");
    std::fs::create_dir_all(&repo).expect("create repo dir");

    run_user_git(&repo, &["init"]);
    std::fs::write(repo.join("app.rs"), "fn main() {}\n").expect("write app.rs");
    run_user_git(&repo, &["add", "app.rs"]);
    run_user_git(&repo, &["commit", "-m", "initial commit"]);

    let head_before = run_user_git(&repo, &["rev-parse", "HEAD"]);
    let refs_before = run_user_git(&repo, &["for-each-ref"]);

    let service = setup_service(&temp.path.join("home")).await;
    let _ = service
        .init_project(&repo, None)
        .await
        .expect("init project");
    let repo_path = repo.to_string_lossy().into_owned();
    let (client, server_task) = connect_pair(Arc::clone(&service)).await;

    // Builder starts task and gets before_snapshot.
    let started = call_tool_json(
        &client,
        "start_or_resume_task",
        json!({
            "project_path": repo_path,
            "agent_id": "builder-1",
            "title": "Add validation",
            "goal": "Validate request inputs cleanly"
        }),
    )
    .await;
    let task_id = started["task"]["id"].as_str().expect("task id").to_string();
    assert_eq!(started["task"]["status"], "in_progress");
    assert!(started["before_snapshot"]["id"].is_string());

    // Builder edits repo and logs an MCP-sourced error event.
    std::fs::write(
        repo.join("app.rs"),
        "fn main() {\n    println!(\"validated\");\n}\n",
    )
    .expect("edit app.rs");
    let logged = call_tool_json(
        &client,
        "log_activity",
        json!({
            "project_path": repo_path,
            "task_id": task_id,
            "event_type": "error",
            "agent_id": "builder-1",
            "content": "validation rejected empty payload",
            "metadata": { "code": "E_EMPTY" }
        }),
    )
    .await;
    assert_eq!(logged["telemetry_source"], "mcp");

    // Run a prior runner_verified command on the active task.
    let project_id = started["project_id"]
        .as_str()
        .expect("project_id")
        .to_string();
    let _ = service
        .run_verification(
            &project_id,
            Some(&task_id),
            "git",
            &["--version".to_string()],
            30,
            16_384,
        )
        .await
        .expect("run runner verification");

    // Builder submits handoff with pre-flight plan and self-reported MCP evidence.
    let submitted = call_tool_json(
        &client,
        "submit_handoff",
        json!({
            "project_path": repo_path,
            "task_id": task_id,
            "from_agent": "builder-1",
            "summary": "Added input validation check",
            "decisions": ["check before processing"],
            "open_questions": ["strict mode?"],
            "progress_pct": 80,
            "proposed_next_step": "Add boundary unit tests",
            "expected_files": ["app.rs"],
            "evidence": [
                {
                    "command": "echo unit-ok",
                    "exit_code": 0,
                    "output_excerpt": "unit-ok"
                }
            ]
        }),
    )
    .await;
    let handoff_id = submitted["handoff"]["id"]
        .as_str()
        .expect("handoff id")
        .to_string();
    assert!(submitted["after_snapshot"]["id"].is_string());
    let submitted_verifications = submitted["verifications"]
        .as_array()
        .expect("submitted verifications array");
    assert_eq!(submitted_verifications.len(), 2);
    assert!(
        submitted_verifications
            .iter()
            .any(|v| v["trust_tier"] == "runner_verified")
    );
    assert!(
        submitted_verifications
            .iter()
            .any(|v| v["trust_tier"] == "agent_reported" && v["command"] == "echo unit-ok")
    );

    // Reviewer fetches handoff context and sees real diff + error event + metrics + loop contract.
    let context = call_tool_json(
        &client,
        "get_handoff_context",
        json!({
            "project_path": repo_path,
            "handoff_id": handoff_id
        }),
    )
    .await;
    let unified_diff = context["diff"]["unified_diff"]
        .as_str()
        .expect("unified_diff");
    assert!(unified_diff.contains("validated"));
    assert_eq!(context["metrics"]["error_count"], 1);
    assert_eq!(context["proposed_next_step"], "Add boundary unit tests");
    assert_eq!(context["expected_files"], json!(["app.rs"]));
    assert_eq!(
        context["verifications"]
            .as_array()
            .expect("context verifications")
            .len(),
        2
    );
    let events = context["events"].as_array().expect("events array");
    assert!(
        events
            .iter()
            .any(|evt| evt["content"] == "validation rejected empty payload")
    );

    // Reviewer submits review (strictly pending) with pre-flight preview fields.
    let review_reply = call_tool_json(
        &client,
        "submit_review",
        json!({
            "handoff_id": handoff_id,
            "reviewer_agent": "reviewer-1",
            "feedback": "Looks close, tighten bounds.",
            "proposed_instructions": "Reject blank strings.",
            "expected_outcome": "Blank input returns validation error",
            "expected_files": ["app.rs"],
            "risk_notes": "Could reject whitespace-only legacy tokens"
        }),
    )
    .await;
    let review_id = review_reply["review_id"]
        .as_str()
        .expect("review_id")
        .to_string();
    assert_eq!(review_reply["human_status"], "pending");
    let stored_review = service
        .db()
        .get_review(&review_id)
        .await
        .expect("fetch submitted review");
    assert_eq!(
        stored_review.expected_outcome,
        "Blank input returns validation error"
    );
    assert_eq!(stored_review.expected_files, vec!["app.rs"]);
    assert_eq!(
        stored_review.risk_notes,
        "Could reject whitespace-only legacy tokens"
    );

    // Builder checks approved feedback BEFORE human gate decision -> must be empty.
    let before_approval = call_tool_json(
        &client,
        "get_approved_feedback",
        json!({ "task_id": task_id }),
    )
    .await;
    assert_eq!(
        before_approval["approved_reviews"]
            .as_array()
            .expect("approved_reviews")
            .len(),
        0
    );

    // Human edits and approves the review out-of-band.
    let _ = service
        .db()
        .decide_review(
            &review_id,
            HumanStatus::Edited,
            Some("Use strict validation".to_string()),
            None,
        )
        .await
        .expect("human decide review");

    // Builder checks approved feedback AFTER human approval -> sees edited instructions.
    let after_approval = call_tool_json(
        &client,
        "get_approved_feedback",
        json!({ "task_id": task_id }),
    )
    .await;
    let approved = after_approval["approved_reviews"]
        .as_array()
        .expect("approved_reviews");
    assert_eq!(approved.len(), 1);
    assert_eq!(approved[0]["human_status"], "edited");
    assert_eq!(
        approved[0]["human_final_instructions"],
        "Use strict validation"
    );

    // Verify project status orientation endpoint reports the handoff & task.
    let status = call_tool_json(
        &client,
        "get_project_status",
        json!({ "project_path": repo_path }),
    )
    .await;
    assert_eq!(status["pending_reviews_count"], 0);
    assert_eq!(
        status["recent_handoffs"]
            .as_array()
            .expect("handoffs")
            .len(),
        1
    );

    // Verify get_project_graph works for both project overview and task drilldown.
    let project_graph = call_tool_json(
        &client,
        "get_project_graph",
        json!({ "project_path": repo_path }),
    )
    .await;
    assert_eq!(project_graph["summary"]["total_tasks"], 1);
    assert!(
        project_graph["mermaid"]
            .as_str()
            .expect("mermaid string")
            .starts_with("graph TD")
    );

    let task_graph = call_tool_json(
        &client,
        "get_project_graph",
        json!({
            "project_path": repo_path,
            "task_id": task_id
        }),
    )
    .await;
    assert_eq!(task_graph["summary"]["zoom"], format!("task:{task_id}"));
    assert!(
        task_graph["mermaid"]
            .as_str()
            .expect("task mermaid string")
            .contains("reviewed_by")
    );

    // Real user repo git metadata must remain completely untouched.
    assert_eq!(run_user_git(&repo, &["rev-parse", "HEAD"]), head_before);
    assert_eq!(run_user_git(&repo, &["for-each-ref"]), refs_before);

    let _ = client.cancel().await;
    let _ = server_task.await;
}

#[tokio::test]
async fn test_tool_level_errors_returned_cleanly() {
    let temp = TempDirGuard::new("tool-errors");
    let uninitialized = temp.path.join("not-registered");
    std::fs::create_dir_all(&uninitialized).expect("create uninit dir");

    let service = setup_service(&temp.path.join("home")).await;
    let (client, server_task) = connect_pair(service).await;

    let result = client
        .call_tool(
            CallToolRequestParams::new("get_project_status").with_arguments(
                json!({ "project_path": uninitialized.to_string_lossy().into_owned() })
                    .as_object()
                    .expect("args object")
                    .clone(),
            ),
        )
        .await
        .expect("call succeeds at protocol level");
    assert_eq!(result.is_error, Some(true));
    let message = result
        .content
        .first()
        .and_then(|block| block.as_text())
        .map(|text| text.text.as_str())
        .expect("error message text");
    assert!(
        message.contains("init"),
        "expected error text mentioning init, got: {message}"
    );

    let _ = client.cancel().await;
    let _ = server_task.await;
}

#[tokio::test]
async fn test_link_nodes_idempotent_over_mcp() {
    let temp = TempDirGuard::new("link-nodes");
    let repo = temp.path.join("repo");
    std::fs::create_dir_all(&repo).expect("create repo dir");

    let service = setup_service(&temp.path.join("home")).await;
    let project = service
        .init_project(&repo, None)
        .await
        .expect("init project");
    let repo_path = repo.to_string_lossy().into_owned();
    let (client, server_task) = connect_pair(Arc::clone(&service)).await;

    let args = json!({
        "project_path": repo_path,
        "from_type": "task",
        "from_id": "task-1",
        "to_type": "snapshot",
        "to_id": "snap-1",
        "relation": "changed_scope",
        "weight": 2.0
    });
    let first = call_tool_json(&client, "link_nodes", args.clone()).await;
    let second = call_tool_json(&client, "link_nodes", args).await;
    assert_eq!(first["id"], second["id"]);

    let edges = service
        .db()
        .list_graph_edges(&project.id)
        .await
        .expect("list graph edges");
    assert_eq!(edges.len(), 1);

    let _ = client.cancel().await;
    let _ = server_task.await;
}
