use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use relaytrace_core::{
    BridgeService, CoreError, CreateReview, DiffOptions, Event, EventType, Handoff, HumanStatus,
    Project, RecordEvent, Review, Snapshot, TelemetrySource, TrajectoryExportOptions, Verification,
};
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

use crate::McpServerError;
use crate::params::TaskWithMetrics;
use crate::server::RelayTraceMcpServer;

const DEFAULT_MAX_DIFF_BYTES: usize = 65_536;
const DEFAULT_VERIFY_TIMEOUT_SECS: u64 = 120;
const DEFAULT_VERIFY_MAX_OUTPUT_BYTES: usize = 16_384;
const DEFAULT_TRAJECTORY_MAX_DIFF_BYTES: usize = 16_384;
const RECENT_HANDOFF_LIMIT: usize = 10;

#[derive(Clone)]
struct HttpState {
    service: Arc<BridgeService>,
}

struct ApiError(CoreError);

impl From<CoreError> for ApiError {
    fn from(err: CoreError) -> Self {
        Self(err)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = match &self.0 {
            CoreError::NotFound(_) => StatusCode::NOT_FOUND,
            CoreError::InvalidState(_) => StatusCode::BAD_REQUEST,
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        };
        (status, Json(json!({ "error": self.0.to_string() }))).into_response()
    }
}

#[derive(Debug, Serialize)]
struct HealthResponse {
    status: &'static str,
    version: &'static str,
    mcp_endpoint: &'static str,
}

#[derive(Debug, Deserialize)]
struct HookEventRequest {
    project_path: String,
    task_id: Option<String>,
    agent_id: String,
    content: String,
    metadata: Option<Value>,
    auto_init: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct HookTurnEndRequest {
    project_path: String,
    task_id: Option<String>,
    agent_id: String,
    message: Option<String>,
    note: Option<String>,
    auto_init: Option<bool>,
}

#[derive(Debug, Serialize)]
struct HookTurnEndResponse {
    snapshot: Snapshot,
    event: Option<Event>,
}

#[derive(Debug, Serialize)]
struct ProjectOverviewResponse {
    project: Project,
    latest_snapshot: Option<Snapshot>,
    tasks_with_metrics: Vec<TaskWithMetrics>,
    pending_reviews: Vec<Review>,
    recent_handoffs: Vec<Handoff>,
}

#[derive(Debug, Deserialize)]
struct PacketQuery {
    max_bytes: Option<usize>,
}

#[derive(Debug, Serialize)]
struct HandoffPacketResponse {
    handoff_id: String,
    task_id: String,
    markdown: String,
}

#[derive(Debug, Deserialize)]
struct CreateReviewRequest {
    reviewer_agent: String,
    feedback: String,
    proposed_instructions: String,
    expected_outcome: Option<String>,
    expected_files: Option<Vec<String>>,
    risk_notes: Option<String>,
}

#[derive(Debug, Deserialize)]
struct DecideReviewRequest {
    decision: HumanStatus,
    final_instructions: Option<String>,
    resolved_snapshot_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct DiffQuery {
    from: Option<String>,
    max_bytes: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct GraphQuery {
    task_id: Option<String>,
    format: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RunVerifyRequest {
    task_id: Option<String>,
    program: String,
    args: Option<Vec<String>>,
    timeout_secs: Option<u64>,
    max_output_bytes: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct TrajectoriesQuery {
    only_decided: Option<bool>,
    max_diff_bytes: Option<usize>,
}

/// Builds the Axum router mounting `/health`, stateless Streamable HTTP `/mcp`,
/// silent `/hooks/*` telemetry endpoints, and local `/api/*` REST routes.
pub fn build_http_router(
    service: Arc<BridgeService>,
    shutdown_token: Option<CancellationToken>,
) -> Router {
    let ct = shutdown_token.unwrap_or_default();
    let mcp_config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_sse_keep_alive(None)
        .with_cancellation_token(ct)
        .with_json_response(true);

    let mcp_service: StreamableHttpService<RelayTraceMcpServer, LocalSessionManager> =
        StreamableHttpService::new(
            {
                let service = Arc::clone(&service);
                move || Ok(RelayTraceMcpServer::new(Arc::clone(&service)))
            },
            Arc::new(LocalSessionManager::default()),
            mcp_config,
        );

    let state = HttpState { service };

    Router::new()
        .route("/health", get(health))
        .nest_service("/mcp", mcp_service)
        .route("/hooks/prompt", post(hook_prompt))
        .route("/hooks/error", post(hook_error))
        .route("/hooks/turn-end", post(hook_turn_end))
        .route("/api/projects", get(list_projects))
        .route("/api/projects/{project_id}/overview", get(project_overview))
        .route("/api/projects/{project_id}/graph", get(project_graph))
        .route(
            "/api/projects/{project_id}/verify",
            post(run_project_verify),
        )
        .route(
            "/api/projects/{project_id}/trajectories",
            get(export_trajectories),
        )
        .route("/api/handoffs/{handoff_id}/packet", get(handoff_packet))
        .route(
            "/api/handoffs/{handoff_id}/verifications",
            get(handoff_verifications),
        )
        .route("/api/handoffs/{handoff_id}/reviews", post(create_review))
        .route("/api/reviews/{review_id}/decide", post(decide_review))
        .route(
            "/api/projects/{project_id}/snapshots/{to_snapshot_id}/diff",
            get(snapshot_diff),
        )
        .with_state(state)
}

/// Binds `addr` and serves the local `relaytrace` HTTP daemon until `Ctrl+C`.
pub async fn serve_http(
    service: Arc<BridgeService>,
    addr: SocketAddr,
) -> Result<(), McpServerError> {
    let ct = CancellationToken::new();
    let router = build_http_router(service, Some(ct.clone()));
    let listener = TcpListener::bind(addr).await?;
    let local_addr = listener.local_addr()?;

    tracing::info!(
        address = %local_addr,
        health = %format!("http://{local_addr}/health"),
        mcp = %format!("http://{local_addr}/mcp"),
        hooks = %format!("http://{local_addr}/hooks/*"),
        api = %format!("http://{local_addr}/api/*"),
        "relaytrace HTTP daemon listening"
    );

    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown_signal(ct))
        .await?;
    tracing::info!("relaytrace HTTP daemon stopped");
    Ok(())
}

async fn shutdown_signal(ct: CancellationToken) {
    match tokio::signal::ctrl_c().await {
        Ok(()) => tracing::info!("received Ctrl+C, shutting down gracefully"),
        Err(err) => tracing::warn!(%err, "failed to listen for Ctrl+C signal"),
    }
    ct.cancel();
}

async fn health() -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        version: env!("CARGO_PKG_VERSION"),
        mcp_endpoint: "/mcp",
    })
}

async fn resolve_hook_target(
    service: &BridgeService,
    project_path: &str,
    task_id: Option<String>,
    auto_init: Option<bool>,
) -> Result<(Project, Option<String>), ApiError> {
    let path = Path::new(project_path);
    let project = if auto_init.unwrap_or(false) {
        service.init_project(path, None).await?
    } else {
        service.resolve_project(path).await?
    };

    let resolved_task_id = match task_id {
        Some(tid) => {
            let task = service.db().get_task(&tid).await?;
            if task.project_id != project.id {
                return Err(ApiError(CoreError::InvalidState(format!(
                    "task {tid} does not belong to project {}",
                    project.id
                ))));
            }
            Some(task.id)
        }
        None => service
            .db()
            .get_active_task_for_project(&project.id)
            .await?
            .map(|task| task.id),
    };

    Ok((project, resolved_task_id))
}

async fn record_hook_event(
    service: &BridgeService,
    event_type: EventType,
    body: HookEventRequest,
) -> Result<(StatusCode, Json<Event>), ApiError> {
    let (project, task_id) =
        resolve_hook_target(service, &body.project_path, body.task_id, body.auto_init).await?;
    let metadata_json = match body.metadata {
        Some(value) => serde_json::to_string(&value).map_err(CoreError::from)?,
        None => "{}".to_string(),
    };
    let event = service
        .record_event_with_auto_links(RecordEvent {
            project_id: project.id,
            task_id,
            snapshot_id: None,
            event_type,
            agent_id: body.agent_id,
            content: body.content,
            metadata_json,
            telemetry_source: TelemetrySource::Hook,
        })
        .await?;
    Ok((StatusCode::CREATED, Json(event)))
}

async fn hook_prompt(
    State(state): State<HttpState>,
    Json(body): Json<HookEventRequest>,
) -> Result<(StatusCode, Json<Event>), ApiError> {
    record_hook_event(&state.service, EventType::Prompt, body).await
}

async fn hook_error(
    State(state): State<HttpState>,
    Json(body): Json<HookEventRequest>,
) -> Result<(StatusCode, Json<Event>), ApiError> {
    record_hook_event(&state.service, EventType::Error, body).await
}

async fn hook_turn_end(
    State(state): State<HttpState>,
    Json(body): Json<HookTurnEndRequest>,
) -> Result<(StatusCode, Json<HookTurnEndResponse>), ApiError> {
    let (project, task_id) = resolve_hook_target(
        &state.service,
        &body.project_path,
        body.task_id,
        body.auto_init,
    )
    .await?;
    let message = match body.message {
        Some(custom) if !custom.trim().is_empty() => custom,
        _ => format!("hook turn-end ({})", body.agent_id),
    };
    let snapshot = state
        .service
        .take_snapshot(&project.id, task_id.as_deref(), &message)
        .await?;

    let event = match body.note {
        Some(note) if !note.trim().is_empty() => Some(
            state
                .service
                .db()
                .record_event(RecordEvent {
                    project_id: project.id,
                    task_id,
                    snapshot_id: Some(snapshot.id.clone()),
                    event_type: EventType::Note,
                    agent_id: body.agent_id,
                    content: note,
                    metadata_json: "{}".to_string(),
                    telemetry_source: TelemetrySource::Hook,
                })
                .await?,
        ),
        _ => None,
    };

    Ok((
        StatusCode::CREATED,
        Json(HookTurnEndResponse { snapshot, event }),
    ))
}

async fn list_projects(State(state): State<HttpState>) -> Result<Json<Vec<Project>>, ApiError> {
    let projects = state.service.db().list_projects().await?;
    Ok(Json(projects))
}

async fn project_overview(
    State(state): State<HttpState>,
    AxumPath(project_id): AxumPath<String>,
) -> Result<Json<ProjectOverviewResponse>, ApiError> {
    let db = state.service.db();
    let project = db.get_project_by_id(&project_id).await?;
    let latest_snapshot = db.get_latest_snapshot_for_project(&project.id).await?;
    let tasks = db.list_tasks(&project.id).await?;
    let mut tasks_with_metrics = Vec::with_capacity(tasks.len());
    for task in tasks {
        let metrics = db.get_task_metrics(&task.id).await?;
        tasks_with_metrics.push(TaskWithMetrics { task, metrics });
    }
    let pending_reviews = db.list_pending_reviews(&project.id).await?;
    let mut recent_handoffs = db.list_handoffs_for_project(&project.id).await?;
    recent_handoffs.truncate(RECENT_HANDOFF_LIMIT);

    Ok(Json(ProjectOverviewResponse {
        project,
        latest_snapshot,
        tasks_with_metrics,
        pending_reviews,
        recent_handoffs,
    }))
}

async fn handoff_packet(
    State(state): State<HttpState>,
    AxumPath(handoff_id): AxumPath<String>,
    Query(query): Query<PacketQuery>,
) -> Result<Json<HandoffPacketResponse>, ApiError> {
    let handoff = state.service.db().get_handoff(&handoff_id).await?;
    let max_bytes = query.max_bytes.unwrap_or(DEFAULT_MAX_DIFF_BYTES);
    let markdown = state
        .service
        .build_handoff_markdown_packet(&handoff.id, max_bytes)
        .await?;
    Ok(Json(HandoffPacketResponse {
        handoff_id: handoff.id,
        task_id: handoff.task_id,
        markdown,
    }))
}

async fn create_review(
    State(state): State<HttpState>,
    AxumPath(handoff_id): AxumPath<String>,
    Json(body): Json<CreateReviewRequest>,
) -> Result<(StatusCode, Json<Review>), ApiError> {
    let db = state.service.db();
    let handoff = db.get_handoff(&handoff_id).await?;
    let review = db
        .create_review(CreateReview {
            handoff_id: handoff.id,
            reviewer_agent: body.reviewer_agent,
            feedback: body.feedback,
            proposed_instructions: body.proposed_instructions,
            expected_outcome: body.expected_outcome.unwrap_or_default(),
            expected_files: body.expected_files.unwrap_or_default(),
            risk_notes: body.risk_notes.unwrap_or_default(),
        })
        .await?;
    Ok((StatusCode::CREATED, Json(review)))
}

async fn decide_review(
    State(state): State<HttpState>,
    AxumPath(review_id): AxumPath<String>,
    Json(body): Json<DecideReviewRequest>,
) -> Result<Json<Review>, ApiError> {
    let review = state
        .service
        .decide_review_with_auto_links(
            &review_id,
            body.decision,
            body.final_instructions,
            body.resolved_snapshot_id,
        )
        .await?;
    Ok(Json(review))
}

async fn project_graph(
    State(state): State<HttpState>,
    AxumPath(project_id): AxumPath<String>,
    Query(query): Query<GraphQuery>,
) -> Result<Response, ApiError> {
    let graph = match query.task_id.as_deref() {
        Some(task_id) => state.service.build_task_graph(&project_id, task_id).await?,
        None => state.service.build_project_graph(&project_id).await?,
    };
    match query.format.as_deref() {
        None | Some("json") => Ok(Json(graph).into_response()),
        Some("mermaid") => Ok((
            StatusCode::OK,
            [(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/plain; charset=utf-8"),
            )],
            graph.mermaid,
        )
            .into_response()),
        Some(other) => Err(ApiError(CoreError::InvalidState(format!(
            "unsupported graph format: {other} (expected `json` or `mermaid`)"
        )))),
    }
}

async fn handoff_verifications(
    State(state): State<HttpState>,
    AxumPath(handoff_id): AxumPath<String>,
) -> Result<Json<Vec<Verification>>, ApiError> {
    let db = state.service.db();
    let _ = db.get_handoff(&handoff_id).await?;
    let verifications = db.list_verifications_for_handoff(&handoff_id).await?;
    Ok(Json(verifications))
}

async fn run_project_verify(
    State(state): State<HttpState>,
    AxumPath(project_id): AxumPath<String>,
    Json(body): Json<RunVerifyRequest>,
) -> Result<(StatusCode, Json<Verification>), ApiError> {
    let args = body.args.unwrap_or_default();
    let timeout_secs = body.timeout_secs.unwrap_or(DEFAULT_VERIFY_TIMEOUT_SECS);
    let max_output_bytes = body
        .max_output_bytes
        .unwrap_or(DEFAULT_VERIFY_MAX_OUTPUT_BYTES);
    let verification = state
        .service
        .run_verification(
            &project_id,
            body.task_id.as_deref(),
            &body.program,
            &args,
            timeout_secs,
            max_output_bytes,
        )
        .await?;
    Ok((StatusCode::CREATED, Json(verification)))
}

async fn export_trajectories(
    State(state): State<HttpState>,
    AxumPath(project_id): AxumPath<String>,
    Query(query): Query<TrajectoriesQuery>,
) -> Result<Response, ApiError> {
    let options = TrajectoryExportOptions {
        only_decided: query.only_decided.unwrap_or(false),
        max_diff_bytes: query
            .max_diff_bytes
            .unwrap_or(DEFAULT_TRAJECTORY_MAX_DIFF_BYTES),
    };
    let ndjson = state
        .service
        .export_trajectories_jsonl(&project_id, &options)
        .await?;
    Ok((
        StatusCode::OK,
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/x-ndjson; charset=utf-8"),
        )],
        ndjson,
    )
        .into_response())
}

async fn snapshot_diff(
    State(state): State<HttpState>,
    AxumPath((project_id, to_snapshot_id)): AxumPath<(String, String)>,
    Query(query): Query<DiffQuery>,
) -> Result<Json<relaytrace_core::DiffResult>, ApiError> {
    let db = state.service.db();
    let to_snapshot = db.get_snapshot(&to_snapshot_id).await?;
    if to_snapshot.project_id != project_id {
        return Err(ApiError(CoreError::InvalidState(format!(
            "snapshot {to_snapshot_id} does not belong to project {project_id}"
        ))));
    }
    let from_id = query
        .from
        .as_deref()
        .or(to_snapshot.parent_snapshot_id.as_deref());
    let options = DiffOptions {
        max_bytes: query.max_bytes.unwrap_or(DEFAULT_MAX_DIFF_BYTES),
        path_filters: Vec::new(),
    };
    let diff = state
        .service
        .diff_snapshots(&project_id, from_id, &to_snapshot_id, &options)
        .await?;
    Ok(Json(diff))
}
