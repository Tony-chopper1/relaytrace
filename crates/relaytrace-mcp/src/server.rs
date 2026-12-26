use std::path::Path;
use std::str::FromStr;
use std::sync::Arc;

use relaytrace_core::{
    BridgeService, CoreError, CreateHandoff, CreateReview, CreateTask, DiffOptions, EdgeRelation,
    EventType, NewGraphEdge, NodeType, RecordEvent, RecordVerification, TaskStatus,
    TelemetrySource, TrustTier,
};
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig};
use rmcp::{ErrorData as McpError, ServerHandler, tool, tool_handler, tool_router};
use serde::Serialize;

use crate::params::{
    ApprovedFeedbackResponse, GetApprovedFeedbackParams, GetHandoffContextParams,
    GetProjectGraphParams, GetProjectStatusParams, HandoffContextResponse, LinkNodesParams,
    LogActivityParams, ProjectStatusResponse, StartOrResumeTaskParams, StartOrResumeTaskResponse,
    SubmitHandoffParams, SubmitHandoffResponse, SubmitReviewParams, SubmitReviewResponse,
    TaskWithMetrics,
};

const MAX_DIFF_BYTES: usize = 65_536;
const RECENT_HANDOFF_LIMIT: usize = 10;
const REVIEW_QUEUED_MESSAGE: &str = "Review queued for human approval. Coding agent cannot read it until approved or edited via relaytrace CLI/UI.";
const SERVER_INSTRUCTIONS: &str = "Use relaytrace tools for stateless Shadow Git snapshots, task lineage, and human-gated agent handoffs. Builders should call start_or_resume_task, log_activity, submit_handoff, and check get_approved_feedback before acting on reviewer guidance. Reviewers should inspect get_handoff_context and submit_review (which stays pending until a human approves or edits it via relaytrace CLI/UI).";

/// Stateless handle-based MCP server exposing `relaytrace-core` over stdio or any `rmcp` transport.
#[derive(Clone)]
pub struct RelayTraceMcpServer {
    service: Arc<BridgeService>,
    tool_router: ToolRouter<Self>,
}

#[tool_router]
impl RelayTraceMcpServer {
    /// Creates a new MCP server backed by a shared `BridgeService`.
    #[must_use]
    pub fn new(service: Arc<BridgeService>) -> Self {
        Self {
            service,
            tool_router: Self::tool_router(),
        }
    }

    #[tool(
        description = "Return project summary, latest snapshot, tasks with metrics, pending review count, and recent handoffs."
    )]
    async fn get_project_status(
        &self,
        Parameters(params): Parameters<GetProjectStatusParams>,
    ) -> Result<CallToolResult, McpError> {
        let result = self.run_get_project_status(params).await;
        domain_result(result)
    }

    #[tool(
        description = "Start a new task or resume an existing task, capture a Shadow Git before_snapshot, and return human-approved feedback."
    )]
    async fn start_or_resume_task(
        &self,
        Parameters(params): Parameters<StartOrResumeTaskParams>,
    ) -> Result<CallToolResult, McpError> {
        let result = self.run_start_or_resume_task(params).await;
        domain_result(result)
    }

    #[tool(
        description = "Record a self-reported MCP telemetry event (prompt, error, note, or tool_call) tagged with telemetry_source='mcp'."
    )]
    async fn log_activity(
        &self,
        Parameters(params): Parameters<LogActivityParams>,
    ) -> Result<CallToolResult, McpError> {
        let result = self.run_log_activity(params).await;
        domain_result(result)
    }

    #[tool(
        description = "Capture a fresh Shadow Git after_snapshot, mark the task in_review, record a handoff, and return the diff summary."
    )]
    async fn submit_handoff(
        &self,
        Parameters(params): Parameters<SubmitHandoffParams>,
    ) -> Result<CallToolResult, McpError> {
        let result = self.run_submit_handoff(params).await;
        domain_result(result)
    }

    #[tool(
        description = "Fetch a structured review packet containing handoff metadata, task info, real Shadow Git diff, logged events, and metrics."
    )]
    async fn get_handoff_context(
        &self,
        Parameters(params): Parameters<GetHandoffContextParams>,
    ) -> Result<CallToolResult, McpError> {
        let result = self.run_get_handoff_context(params).await;
        domain_result(result)
    }

    #[tool(
        description = "Queue a reviewer agent's feedback and proposed instructions strictly as human_status='pending' awaiting human approval."
    )]
    async fn submit_review(
        &self,
        Parameters(params): Parameters<SubmitReviewParams>,
    ) -> Result<CallToolResult, McpError> {
        let result = self.run_submit_review(params).await;
        domain_result(result)
    }

    #[tool(
        description = "Return ONLY human-approved or human-edited reviews for a task (never pending or rejected reviews)."
    )]
    async fn get_approved_feedback(
        &self,
        Parameters(params): Parameters<GetApprovedFeedbackParams>,
    ) -> Result<CallToolResult, McpError> {
        let result = self.run_get_approved_feedback(params).await;
        domain_result(result)
    }

    #[tool(
        description = "Idempotently link two lineage graph nodes (task, event, snapshot, handoff, or review) with a typed edge relation."
    )]
    async fn link_nodes(
        &self,
        Parameters(params): Parameters<LinkNodesParams>,
    ) -> Result<CallToolResult, McpError> {
        let result = self.run_link_nodes(params).await;
        domain_result(result)
    }

    #[tool(
        description = "Return the dual-zoom lineage graph (summary, nodes, edges, and Mermaid syntax) for a project overview or specific task drilldown."
    )]
    async fn get_project_graph(
        &self,
        Parameters(params): Parameters<GetProjectGraphParams>,
    ) -> Result<CallToolResult, McpError> {
        let result = self.run_get_project_graph(params).await;
        domain_result(result)
    }
}

impl RelayTraceMcpServer {
    async fn run_get_project_status(
        &self,
        params: GetProjectStatusParams,
    ) -> Result<ProjectStatusResponse, CoreError> {
        let project = self
            .service
            .resolve_project(Path::new(&params.project_path))
            .await?;
        let db = self.service.db();
        let latest_snapshot = db.get_latest_snapshot_for_project(&project.id).await?;
        let tasks = db.list_tasks(&project.id).await?;
        let mut tasks_with_metrics = Vec::with_capacity(tasks.len());
        for task in tasks {
            let metrics = db.get_task_metrics(&task.id).await?;
            tasks_with_metrics.push(TaskWithMetrics { task, metrics });
        }
        let pending_reviews_count = db.list_pending_reviews(&project.id).await?.len();
        let mut recent_handoffs = db.list_handoffs_for_project(&project.id).await?;
        recent_handoffs.truncate(RECENT_HANDOFF_LIMIT);

        Ok(ProjectStatusResponse {
            project,
            latest_snapshot,
            tasks_with_metrics,
            pending_reviews_count,
            recent_handoffs,
        })
    }

    async fn run_start_or_resume_task(
        &self,
        params: StartOrResumeTaskParams,
    ) -> Result<StartOrResumeTaskResponse, CoreError> {
        let project_path = Path::new(&params.project_path);
        let project = if params.auto_init.unwrap_or(false) {
            self.service.init_project(project_path, None).await?
        } else {
            self.service.resolve_project(project_path).await?
        };

        let db = self.service.db();
        let task = match params.task_id {
            Some(task_id) => {
                let existing = db.get_task(&task_id).await?;
                if existing.project_id != project.id {
                    return Err(CoreError::InvalidState(format!(
                        "task {task_id} does not belong to project {}",
                        project.id
                    )));
                }
                if matches!(existing.status, TaskStatus::Open | TaskStatus::Blocked) {
                    db.update_task_status(
                        &existing.id,
                        TaskStatus::InProgress,
                        existing.progress_pct,
                    )
                    .await?
                } else {
                    existing
                }
            }
            None => {
                let title = require_non_empty(params.title, "title")?;
                let goal = require_non_empty(params.goal, "goal")?;
                let depends_on = params.depends_on_task_ids.unwrap_or_default();
                for dep_id in &depends_on {
                    let dep_task = db.get_task(dep_id).await?;
                    if dep_task.project_id != project.id {
                        return Err(CoreError::InvalidState(format!(
                            "dependency task {dep_id} does not belong to project {}",
                            project.id
                        )));
                    }
                }
                let created = db
                    .create_task(CreateTask {
                        project_id: project.id.clone(),
                        title,
                        goal,
                        created_by_agent: params.agent_id,
                    })
                    .await?;
                let started = db
                    .update_task_status(&created.id, TaskStatus::InProgress, 0)
                    .await?;
                for dep_id in depends_on {
                    let _ = db
                        .add_graph_edge(NewGraphEdge {
                            project_id: project.id.clone(),
                            from_type: NodeType::Task,
                            from_id: started.id.clone(),
                            to_type: NodeType::Task,
                            to_id: dep_id,
                            relation: EdgeRelation::DependsOn,
                            weight: 1.0,
                        })
                        .await?;
                }
                started
            }
        };

        let message = format!("task start: {}", task.title);
        let before_snapshot = self
            .service
            .take_snapshot(&project.id, Some(&task.id), &message)
            .await?;
        let approved_feedback = db.get_approved_reviews_for_task(&task.id).await?;

        Ok(StartOrResumeTaskResponse {
            project_id: project.id,
            task,
            before_snapshot,
            approved_feedback,
        })
    }

    async fn run_log_activity(
        &self,
        params: LogActivityParams,
    ) -> Result<relaytrace_core::Event, CoreError> {
        let project = self
            .service
            .resolve_project(Path::new(&params.project_path))
            .await?;
        let event_type = EventType::from_str(&params.event_type)?;
        let db = self.service.db();
        if let Some(task_id) = params.task_id.as_deref() {
            let task = db.get_task(task_id).await?;
            if task.project_id != project.id {
                return Err(CoreError::InvalidState(format!(
                    "task {task_id} does not belong to project {}",
                    project.id
                )));
            }
        }
        let metadata_json = match params.metadata {
            Some(value) => serde_json::to_string(&value)?,
            None => "{}".to_string(),
        };

        self.service
            .record_event_with_auto_links(RecordEvent {
                project_id: project.id,
                task_id: params.task_id,
                snapshot_id: None,
                event_type,
                agent_id: params.agent_id,
                content: params.content,
                metadata_json,
                telemetry_source: TelemetrySource::Mcp,
            })
            .await
    }

    async fn run_submit_handoff(
        &self,
        params: SubmitHandoffParams,
    ) -> Result<SubmitHandoffResponse, CoreError> {
        let project = self
            .service
            .resolve_project(Path::new(&params.project_path))
            .await?;
        let db = self.service.db();
        let task = db.get_task(&params.task_id).await?;
        if task.project_id != project.id {
            return Err(CoreError::InvalidState(format!(
                "task {} does not belong to project {}",
                params.task_id, project.id
            )));
        }

        if let Some(progress_pct) = params.progress_pct
            && !(0..=100).contains(&progress_pct)
        {
            return Err(CoreError::InvalidState(format!(
                "progress_pct must be between 0 and 100, got {progress_pct}"
            )));
        }

        let before_snapshot_id = match params.before_snapshot_id {
            Some(snapshot_id) => {
                let snap = db.get_snapshot(&snapshot_id).await?;
                if snap.project_id != project.id {
                    return Err(CoreError::InvalidState(format!(
                        "snapshot {snapshot_id} does not belong to project {}",
                        project.id
                    )));
                }
                Some(snap.id)
            }
            None => db
                .list_snapshots_for_task(&task.id)
                .await?
                .into_iter()
                .next()
                .map(|snap| snap.id),
        };

        let message = format!("handoff: {}", task.title);
        let after_snapshot = self
            .service
            .take_snapshot(&project.id, Some(&task.id), &message)
            .await?;
        let next_progress = params.progress_pct.unwrap_or(task.progress_pct);
        let _ = db
            .update_task_status(&task.id, TaskStatus::InReview, next_progress)
            .await?;

        let handoff = db
            .create_handoff(CreateHandoff {
                project_id: project.id.clone(),
                task_id: task.id.clone(),
                from_agent: params.from_agent,
                before_snapshot_id: before_snapshot_id.clone(),
                after_snapshot_id: Some(after_snapshot.id.clone()),
                summary: params.summary,
                decisions: params.decisions.unwrap_or_default(),
                open_questions: params.open_questions.unwrap_or_default(),
                proposed_next_step: params.proposed_next_step.unwrap_or_default(),
                expected_files: params.expected_files.unwrap_or_default(),
            })
            .await?;

        let _ = db
            .attach_unlinked_verifications_to_handoff(&task.id, &handoff.id)
            .await?;
        for item in params.evidence.unwrap_or_default() {
            let _ = db
                .record_verification(RecordVerification {
                    project_id: project.id.clone(),
                    task_id: Some(task.id.clone()),
                    handoff_id: Some(handoff.id.clone()),
                    command: item.command,
                    exit_code: i64::from(item.exit_code),
                    output_excerpt: item.output_excerpt,
                    trust_tier: TrustTier::AgentReported,
                    duration_ms: 0,
                })
                .await?;
        }
        let verifications = db.list_verifications_for_handoff(&handoff.id).await?;

        let diff = self
            .service
            .diff_snapshots(
                &project.id,
                before_snapshot_id.as_deref(),
                &after_snapshot.id,
                &DiffOptions::default(),
            )
            .await?;

        Ok(SubmitHandoffResponse {
            handoff,
            after_snapshot,
            diff_stat: diff.diff_stat,
            files_changed: diff.files_changed,
            verifications,
        })
    }

    async fn run_get_handoff_context(
        &self,
        params: GetHandoffContextParams,
    ) -> Result<HandoffContextResponse, CoreError> {
        let project = self
            .service
            .resolve_project(Path::new(&params.project_path))
            .await?;
        let db = self.service.db();

        let handoff = if let Some(handoff_id) = params.handoff_id {
            db.get_handoff(&handoff_id).await?
        } else if let Some(task_id) = params.task_id.as_deref() {
            let task = db.get_task(task_id).await?;
            if task.project_id != project.id {
                return Err(CoreError::InvalidState(format!(
                    "task {task_id} does not belong to project {}",
                    project.id
                )));
            }
            db.get_latest_handoff_for_task(task_id)
                .await?
                .ok_or_else(|| {
                    CoreError::NotFound(format!("no handoffs found for task {task_id}"))
                })?
        } else {
            db.get_latest_handoff_for_project(&project.id)
                .await?
                .ok_or_else(|| {
                    CoreError::NotFound(format!("no handoffs found for project {}", project.id))
                })?
        };

        if handoff.project_id != project.id {
            return Err(CoreError::InvalidState(format!(
                "handoff {} does not belong to project {}",
                handoff.id, project.id
            )));
        }
        if let Some(expected_task_id) = params.task_id.as_deref()
            && handoff.task_id != expected_task_id
        {
            return Err(CoreError::InvalidState(format!(
                "handoff {} does not belong to task {expected_task_id}",
                handoff.id
            )));
        }

        let task = db.get_task(&handoff.task_id).await?;
        let diff = match handoff.after_snapshot_id.as_deref() {
            Some(after_id) => {
                let max_bytes = params
                    .max_diff_bytes
                    .unwrap_or(MAX_DIFF_BYTES)
                    .min(MAX_DIFF_BYTES);
                let options = DiffOptions {
                    max_bytes,
                    path_filters: params.path_filters.unwrap_or_default(),
                };
                Some(
                    self.service
                        .diff_snapshots(
                            &project.id,
                            handoff.before_snapshot_id.as_deref(),
                            after_id,
                            &options,
                        )
                        .await?,
                )
            }
            None => None,
        };
        let events = db.list_events_for_task(&task.id).await?;
        let metrics = db.get_task_metrics(&task.id).await?;
        let verifications = db.list_verifications_for_handoff(&handoff.id).await?;
        let proposed_next_step = handoff.proposed_next_step.clone();
        let expected_files = handoff.expected_files.clone();

        Ok(HandoffContextResponse {
            handoff,
            task,
            diff,
            events,
            metrics,
            verifications,
            proposed_next_step,
            expected_files,
        })
    }

    async fn run_submit_review(
        &self,
        params: SubmitReviewParams,
    ) -> Result<SubmitReviewResponse, CoreError> {
        let db = self.service.db();
        let handoff = db.get_handoff(&params.handoff_id).await?;
        let review = db
            .create_review(CreateReview {
                handoff_id: handoff.id.clone(),
                reviewer_agent: params.reviewer_agent,
                feedback: params.feedback,
                proposed_instructions: params.proposed_instructions,
                expected_outcome: params.expected_outcome.unwrap_or_default(),
                expected_files: params.expected_files.unwrap_or_default(),
                risk_notes: params.risk_notes.unwrap_or_default(),
            })
            .await?;

        Ok(SubmitReviewResponse {
            review_id: review.id,
            handoff_id: handoff.id,
            human_status: "pending",
            message: REVIEW_QUEUED_MESSAGE,
        })
    }

    async fn run_get_approved_feedback(
        &self,
        params: GetApprovedFeedbackParams,
    ) -> Result<ApprovedFeedbackResponse, CoreError> {
        let db = self.service.db();
        let task = db.get_task(&params.task_id).await?;
        let approved_reviews = db.get_approved_reviews_for_task(&task.id).await?;

        Ok(ApprovedFeedbackResponse {
            task_id: task.id,
            approved_reviews,
        })
    }

    async fn run_link_nodes(
        &self,
        params: LinkNodesParams,
    ) -> Result<relaytrace_core::GraphEdge, CoreError> {
        let project = self
            .service
            .resolve_project(Path::new(&params.project_path))
            .await?;
        let from_type = NodeType::from_str(&params.from_type)?;
        let to_type = NodeType::from_str(&params.to_type)?;
        let relation = EdgeRelation::from_str(&params.relation)?;

        self.service
            .db()
            .add_graph_edge(NewGraphEdge {
                project_id: project.id,
                from_type,
                from_id: params.from_id,
                to_type,
                to_id: params.to_id,
                relation,
                weight: params.weight.unwrap_or(1.0),
            })
            .await
    }

    async fn run_get_project_graph(
        &self,
        params: GetProjectGraphParams,
    ) -> Result<relaytrace_core::GraphOutput, CoreError> {
        let project = self
            .service
            .resolve_project(Path::new(&params.project_path))
            .await?;
        match params.task_id.as_deref() {
            Some(task_id) => self.service.build_task_graph(&project.id, task_id).await,
            None => self.service.build_project_graph(&project.id).await,
        }
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for RelayTraceMcpServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::from_build_env())
            .with_instructions(SERVER_INSTRUCTIONS)
    }
}

fn require_non_empty(value: Option<String>, field: &str) -> Result<String, CoreError> {
    match value {
        Some(text) if !text.trim().is_empty() => Ok(text),
        _ => Err(CoreError::InvalidState(format!(
            "{field} is required and must be non-empty when creating a new task"
        ))),
    }
}

fn domain_result<T: Serialize>(result: Result<T, CoreError>) -> Result<CallToolResult, McpError> {
    match result {
        Ok(value) => {
            let json = serde_json::to_value(value).map_err(|err| {
                McpError::internal_error(format!("failed to serialize tool response: {err}"), None)
            })?;
            Ok(CallToolResult::structured(json))
        }
        Err(err) => Ok(CallToolResult::error(vec![ContentBlock::text(
            err.to_string(),
        )])),
    }
}
