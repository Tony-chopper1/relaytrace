use std::path::Path;

use uuid::Uuid;

use crate::config::RelayTraceConfig;
use crate::db::Database;
use crate::error::CoreError;
use crate::graph::{self, GraphOutput, ProjectGraphData};
use crate::models::{
    EdgeRelation, Event, EventType, HumanStatus, NewGraphEdge, NodeType, Project, RecordEvent,
    RecordSnapshot, Review, Snapshot,
};
use crate::packet::format_handoff_markdown;
use crate::shadow_git::{self, DiffOptions, DiffResult};

/// High-level coordinator combining SQLite persistence with Shadow Git snapshots.
#[derive(Clone, Debug)]
pub struct BridgeService {
    db: Database,
    config: RelayTraceConfig,
}

impl BridgeService {
    /// Creates a new service using the given database handle and config.
    #[must_use]
    pub fn new(db: Database, config: RelayTraceConfig) -> Self {
        Self { db, config }
    }

    /// Opens the configured SQLite database and returns a ready `BridgeService`.
    pub async fn open(config: RelayTraceConfig) -> Result<Self, CoreError> {
        let db = Database::open(&config.db_path).await?;
        Ok(Self::new(db, config))
    }

    /// Returns a reference to the backing SQLite database handle.
    #[must_use]
    pub fn db(&self) -> &Database {
        &self.db
    }

    /// Returns a reference to the service configuration.
    #[must_use]
    pub fn config(&self) -> &RelayTraceConfig {
        &self.config
    }

    /// Resolves a registered project from `path` using its canonical directory path.
    pub async fn resolve_project(&self, path: &Path) -> Result<Project, CoreError> {
        let canonical = std::fs::canonicalize(path).map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                CoreError::NotFound(format!("project path {}", path.display()))
            } else {
                CoreError::Io(err)
            }
        })?;
        let root_str = canonical.to_str().ok_or_else(|| {
            CoreError::InvalidState(format!(
                "project path is not valid UTF-8: {}",
                canonical.display()
            ))
        })?;

        self.db
            .get_project_by_path(root_str)
            .await
            .map_err(|err| match err {
                CoreError::NotFound(_) => CoreError::NotFound(format!(
                    "no relaytrace project registered at {root_str}; run `relaytrace init` first"
                )),
                other => other,
            })
    }

    /// Registers a project root and ensures its bare shadow repository exists.
    /// Calling this again for the same canonical path is idempotent.
    pub async fn init_project(
        &self,
        root_path: &Path,
        name: Option<String>,
    ) -> Result<Project, CoreError> {
        let canonical_root = std::fs::canonicalize(root_path).map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                CoreError::NotFound(format!("project root {}", root_path.display()))
            } else {
                CoreError::Io(err)
            }
        })?;
        if !canonical_root.is_dir() {
            return Err(CoreError::InvalidState(format!(
                "project root is not a directory: {}",
                canonical_root.display()
            )));
        }
        let root_str = canonical_root.to_str().ok_or_else(|| {
            CoreError::InvalidState(format!(
                "project root path is not valid UTF-8: {}",
                canonical_root.display()
            ))
        })?;

        match self.db.get_project_by_path(root_str).await {
            Ok(existing) => {
                shadow_git::init_shadow_repo(Path::new(&existing.shadow_repo_path)).await?;
                return Ok(existing);
            }
            Err(CoreError::NotFound(_)) => {}
            Err(err) => return Err(err),
        }

        let project_name = match name {
            Some(custom) if !custom.trim().is_empty() => custom,
            _ => canonical_root
                .file_name()
                .and_then(|segment| segment.to_str())
                .filter(|segment| !segment.is_empty())
                .unwrap_or(root_str)
                .to_string(),
        };

        let project_id = Uuid::new_v4().to_string();
        let shadow_repo_path = self.config.shadow_repo_path_for(&project_id);
        let shadow_repo_str = shadow_repo_path.to_str().ok_or_else(|| {
            CoreError::InvalidState(format!(
                "shadow repo path is not valid UTF-8: {}",
                shadow_repo_path.display()
            ))
        })?;

        shadow_git::init_shadow_repo(&shadow_repo_path).await?;
        self.db
            .create_project_with_id(&project_id, &project_name, root_str, shadow_repo_str)
            .await
    }

    /// Captures a new Shadow Git snapshot chained to the project's latest snapshot and persists it.
    pub async fn take_snapshot(
        &self,
        project_id: &str,
        task_id: Option<&str>,
        message: &str,
    ) -> Result<Snapshot, CoreError> {
        let project = self.db.get_project_by_id(project_id).await?;
        let latest = self.db.get_latest_snapshot_for_project(project_id).await?;
        let parent_snapshot_id = latest.as_ref().map(|snap| snap.id.clone());
        let parent_sha = latest.as_ref().map(|snap| snap.commit_sha.as_str());

        let snapshot_id = Uuid::new_v4().to_string();
        let capture = shadow_git::capture_snapshot(
            Path::new(&project.root_path),
            Path::new(&project.shadow_repo_path),
            &snapshot_id,
            parent_sha,
            message,
        )
        .await?;

        let files_changed = capture
            .files_changed
            .into_iter()
            .map(|change| change.path)
            .collect();

        self.db
            .record_snapshot_with_id(
                &snapshot_id,
                RecordSnapshot {
                    project_id: project.id,
                    task_id: task_id.map(str::to_string),
                    parent_snapshot_id,
                    commit_sha: capture.commit_sha,
                    ref_name: capture.ref_name,
                    files_changed,
                    diff_stat: capture.diff_stat,
                },
            )
            .await
    }

    /// Extracts a diff between two snapshots belonging to `project_id`.
    pub async fn diff_snapshots(
        &self,
        project_id: &str,
        from_snapshot_id: Option<&str>,
        to_snapshot_id: &str,
        options: &DiffOptions,
    ) -> Result<DiffResult, CoreError> {
        let project = self.db.get_project_by_id(project_id).await?;
        let to_snapshot = self.db.get_snapshot(to_snapshot_id).await?;
        if to_snapshot.project_id != project_id {
            return Err(CoreError::InvalidState(format!(
                "snapshot {to_snapshot_id} does not belong to project {project_id}"
            )));
        }

        let from_sha = match from_snapshot_id {
            Some(from_id) => {
                let from_snapshot = self.db.get_snapshot(from_id).await?;
                if from_snapshot.project_id != project_id {
                    return Err(CoreError::InvalidState(format!(
                        "snapshot {from_id} does not belong to project {project_id}"
                    )));
                }
                Some(from_snapshot.commit_sha)
            }
            None => None,
        };

        shadow_git::diff_between(
            Path::new(&project.shadow_repo_path),
            from_sha.as_deref(),
            &to_snapshot.commit_sha,
            options,
        )
        .await
    }

    /// Builds a self-contained Markdown review packet for pasting into external web chats.
    pub async fn build_handoff_markdown_packet(
        &self,
        handoff_id: &str,
        max_diff_bytes: usize,
    ) -> Result<String, CoreError> {
        let handoff = self.db.get_handoff(handoff_id).await?;
        let project = self.db.get_project_by_id(&handoff.project_id).await?;
        let task = self.db.get_task(&handoff.task_id).await?;
        let metrics = self.db.get_task_metrics(&task.id).await?;
        let events = self.db.list_events_for_task(&task.id).await?;
        let diff = match handoff.after_snapshot_id.as_deref() {
            Some(after_id) => {
                let options = DiffOptions {
                    max_bytes: max_diff_bytes,
                    path_filters: Vec::new(),
                };
                Some(
                    self.diff_snapshots(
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

        Ok(format_handoff_markdown(
            &project,
            &task,
            &handoff,
            &metrics,
            &events,
            diff.as_ref(),
        ))
    }

    /// Builds the project-level overview lineage graph with rolled-up task metrics.
    pub async fn build_project_graph(&self, project_id: &str) -> Result<GraphOutput, CoreError> {
        let project = self.db.get_project_by_id(project_id).await?;
        let tasks = self.db.list_tasks(&project.id).await?;
        let snapshots = self.db.list_snapshots_for_project(&project.id).await?;
        let events = self.db.list_events_for_project(&project.id).await?;
        let handoffs = self.db.list_handoffs_for_project(&project.id).await?;
        let reviews = self.db.list_reviews_for_project(&project.id).await?;
        let edges = self.db.list_graph_edges(&project.id).await?;
        let data = ProjectGraphData {
            project: &project,
            tasks: &tasks,
            snapshots: &snapshots,
            events: &events,
            handoffs: &handoffs,
            reviews: &reviews,
            edges: &edges,
        };
        Ok(graph::build_project_graph(&data))
    }

    /// Builds the task-level drilldown lineage graph for a specific task in `project_id`.
    pub async fn build_task_graph(
        &self,
        project_id: &str,
        task_id: &str,
    ) -> Result<GraphOutput, CoreError> {
        let project = self.db.get_project_by_id(project_id).await?;
        let tasks = self.db.list_tasks(&project.id).await?;
        let snapshots = self.db.list_snapshots_for_project(&project.id).await?;
        let events = self.db.list_events_for_project(&project.id).await?;
        let handoffs = self.db.list_handoffs_for_project(&project.id).await?;
        let reviews = self.db.list_reviews_for_project(&project.id).await?;
        let edges = self.db.list_graph_edges(&project.id).await?;
        let data = ProjectGraphData {
            project: &project,
            tasks: &tasks,
            snapshots: &snapshots,
            events: &events,
            handoffs: &handoffs,
            reviews: &reviews,
            edges: &edges,
        };
        graph::build_task_graph(&data, task_id)
    }

    /// Records an event and deterministically links errors to the task's latest prompt.
    pub async fn record_event_with_auto_links(
        &self,
        input: RecordEvent,
    ) -> Result<Event, CoreError> {
        let event = self.db.record_event(input).await?;
        if event.event_type == EventType::Error
            && let Some(task_id) = event.task_id.as_deref()
            && let Some(prompt) = self.db.get_latest_prompt_for_task(task_id).await?
        {
            let _ = self
                .db
                .add_graph_edge(NewGraphEdge {
                    project_id: event.project_id.clone(),
                    from_type: NodeType::Event,
                    from_id: prompt.id,
                    to_type: NodeType::Event,
                    to_id: event.id.clone(),
                    relation: EdgeRelation::CausedErrorIn,
                    weight: 1.0,
                })
                .await?;
        }
        Ok(event)
    }

    /// Decides a pending review and links approved/edited reviews to their `resolved_snapshot_id`.
    pub async fn decide_review_with_auto_links(
        &self,
        review_id: &str,
        decision: HumanStatus,
        final_instructions: Option<String>,
        resolved_snapshot_id: Option<String>,
    ) -> Result<Review, CoreError> {
        let review = self
            .db
            .decide_review(
                review_id,
                decision,
                final_instructions,
                resolved_snapshot_id,
            )
            .await?;
        if let Some(snap_id) = review.resolved_snapshot_id.as_deref()
            && matches!(
                review.human_status,
                HumanStatus::Approved | HumanStatus::Edited
            )
        {
            let handoff = self.db.get_handoff(&review.handoff_id).await?;
            let _ = self
                .db
                .add_graph_edge(NewGraphEdge {
                    project_id: handoff.project_id,
                    from_type: NodeType::Review,
                    from_id: review.id.clone(),
                    to_type: NodeType::Snapshot,
                    to_id: snap_id.to_string(),
                    relation: EdgeRelation::FixedBy,
                    weight: 1.0,
                })
                .await?;
        }
        Ok(review)
    }
}
