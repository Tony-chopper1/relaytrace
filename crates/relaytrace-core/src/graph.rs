use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::models::{
    Event, EventType, GraphEdge, Handoff, HumanStatus, NodeType, Project, Review, Snapshot, Task,
    TaskStatus, TelemetrySource, TrustTier, Verification,
};

const MAX_TITLE_CHARS: usize = 48;
const MAX_SNIPPET_CHARS: usize = 56;

const MERMAID_STYLE_DEFS: &[&str] = &[
    "classDef done fill:#0c0c0f,stroke:#34d399,color:#f4f4f5,stroke-width:2px",
    "classDef in_progress fill:#141418,stroke:#e4e4e7,color:#f4f4f5,stroke-width:2px",
    "classDef in_review fill:#1c1c22,stroke:#a1a1aa,color:#f4f4f5,stroke-width:2px",
    "classDef blocked fill:#0c0c0f,stroke:#f87171,color:#f4f4f5,stroke-width:2px",
    "classDef open fill:#101014,stroke:#52525b,color:#f4f4f5,stroke-width:1.5px",
    "classDef prompt_node fill:#141418,stroke:#a1a1aa,color:#f4f4f5,stroke-width:1.5px",
    "classDef error_node fill:#0c0c0f,stroke:#f87171,color:#f4f4f5,stroke-width:2px",
    "classDef handoff_node fill:#1c1c22,stroke:#d4d4d8,color:#f4f4f5,stroke-width:2px",
    "classDef review_pending fill:#141418,stroke:#a1a1aa,color:#f4f4f5,stroke-width:2px",
    "classDef review_approved fill:#0c0c0f,stroke:#34d399,color:#f4f4f5,stroke-width:2px",
    "classDef review_rejected fill:#0c0c0f,stroke:#f87171,color:#f4f4f5,stroke-width:2px",
    "classDef snapshot_node fill:#101014,stroke:#52525b,color:#f4f4f5,stroke-width:1.5px",
];

/// Zoom level requested for graph generation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum GraphZoom {
    Project,
    Task { task_id: String },
}

/// Serializable node in a project or task lineage graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphNode {
    pub id: String,
    pub mermaid_id: String,
    pub node_type: NodeType,
    pub label: String,
    pub status: Option<String>,
    pub progress_pct: Option<i64>,
    pub prompt_count: Option<i64>,
    pub error_count: Option<i64>,
    pub handoff_count: Option<i64>,
    pub short_sha: Option<String>,
    pub telemetry_source: Option<String>,
}

/// Directed edge between two rendered graph nodes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphLink {
    pub from_id: String,
    pub from_mermaid_id: String,
    pub to_id: String,
    pub to_mermaid_id: String,
    pub relation: String,
    pub explicit: bool,
}

/// Rolled-up telemetry and lifecycle counts accompanying a generated graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphSummary {
    pub project_id: String,
    pub project_name: String,
    pub zoom: String,
    pub total_tasks: i64,
    pub completed_tasks: i64,
    pub overall_progress_pct: i64,
    pub total_prompts: i64,
    pub total_errors: i64,
    pub hook_verified_events: i64,
    pub self_reported_events: i64,
    pub total_handoffs: i64,
    pub pending_reviews: i64,
}

/// Dual-zoom lineage graph payload consumed by CLI, MCP, HTTP API, and desktop UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphOutput {
    pub summary: GraphSummary,
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphLink>,
    pub mermaid: String,
}

/// Input bundle for building project or task graphs without coupling `graph.rs` to SQLite.
pub struct ProjectGraphData<'a> {
    pub project: &'a Project,
    pub tasks: &'a [Task],
    pub snapshots: &'a [Snapshot],
    pub events: &'a [Event],
    pub handoffs: &'a [Handoff],
    pub reviews: &'a [Review],
    pub verifications: &'a [Verification],
    pub edges: &'a [GraphEdge],
}

/// Sanitizes arbitrary UTF-8 text into a safe single-line Mermaid node label fragment.
#[must_use]
pub fn sanitize_mermaid_label(text: &str, max_chars: usize) -> String {
    let mut normalized = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '"' => normalized.push('\''),
            '\r' | '\n' | '\t' => normalized.push(' '),
            '[' | ']' | '(' | ')' | '{' | '}' | '<' | '>' | '|' | ';' | '`' => {
                normalized.push(' ');
            }
            other => normalized.push(other),
        }
    }

    let collapsed = normalized.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = collapsed.chars();
    let truncated: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{truncated}...")
    } else {
        truncated
    }
}

struct IdRegistry {
    assigned: HashMap<(NodeType, String), String>,
    used: HashSet<String>,
}

impl IdRegistry {
    fn new() -> Self {
        Self {
            assigned: HashMap::new(),
            used: HashSet::new(),
        }
    }

    fn id_for(&mut self, node_type: NodeType, raw_id: &str) -> String {
        let key = (node_type, raw_id.to_string());
        if let Some(existing) = self.assigned.get(&key) {
            return existing.clone();
        }
        let prefix = match node_type {
            NodeType::Task => 'T',
            NodeType::Event => 'E',
            NodeType::Snapshot => 'S',
            NodeType::Handoff => 'H',
            NodeType::Review => 'R',
        };
        let alnum: String = raw_id
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .take(8)
            .collect();
        let core = if alnum.is_empty() {
            "0".to_string()
        } else {
            alnum
        };
        let base = format!("{prefix}_{core}");
        let mut candidate = base.clone();
        let mut suffix = 2_u32;
        while !self.used.insert(candidate.clone()) {
            candidate = format!("{base}_{suffix}");
            suffix += 1;
        }
        self.assigned.insert(key, candidate.clone());
        candidate
    }
}

struct RenderedNode {
    node: GraphNode,
    shape: NodeShape,
    class_name: &'static str,
}

#[derive(Clone, Copy)]
enum NodeShape {
    Rect,
    Circle,
    Stadium,
    Subroutine,
    Hexagon,
    Rounded,
}

struct TaskRollup<'a> {
    prompt_count: i64,
    error_count: i64,
    handoff_count: i64,
    latest_snapshot: Option<&'a Snapshot>,
}

/// Builds the project-level overview graph (`graph TD`) with rolled-up task stats
/// and only cross-cutting / explicitly task-linked event nodes.
#[must_use]
pub fn build_project_graph(data: &ProjectGraphData<'_>) -> GraphOutput {
    let summary = compute_summary(data, "project".to_string());
    let mut ids = IdRegistry::new();
    let mut rendered: Vec<RenderedNode> = Vec::new();
    let mut node_index: HashSet<(NodeType, String)> = HashSet::new();

    for task in data.tasks {
        let rollup = compute_task_rollup(&task.id, data);
        let node = make_task_node(&mut ids, task, &rollup);
        node_index.insert((NodeType::Task, task.id.clone()));
        rendered.push(RenderedNode {
            node,
            shape: NodeShape::Rect,
            class_name: task_status_class(task.status),
        });
    }

    let included_event_ids = find_overview_event_ids(data);
    for event in data.events {
        if !included_event_ids.contains(&event.id) {
            continue;
        }
        let kind_label = match event.event_type {
            EventType::Prompt => "Prompt",
            EventType::Error => "Error",
            EventType::Note => "Note",
            EventType::ToolCall => "Tool",
        };
        let snippet = sanitize_mermaid_label(&event.content, MAX_SNIPPET_CHARS);
        let mermaid_id = ids.id_for(NodeType::Event, &event.id);
        let class_name = if event.event_type == EventType::Error {
            "error_node"
        } else {
            "prompt_node"
        };
        node_index.insert((NodeType::Event, event.id.clone()));
        rendered.push(RenderedNode {
            node: GraphNode {
                id: event.id.clone(),
                mermaid_id,
                node_type: NodeType::Event,
                label: format!("{kind_label}: {snippet}"),
                status: None,
                progress_pct: None,
                prompt_count: None,
                error_count: None,
                handoff_count: None,
                short_sha: None,
                telemetry_source: Some(event.telemetry_source.to_string()),
            },
            shape: NodeShape::Circle,
            class_name,
        });
    }

    let mut links: Vec<GraphLink> = Vec::new();
    let mut link_types: Vec<(NodeType, NodeType)> = Vec::new();
    for edge in data.edges {
        let from_key = (edge.from_type, edge.from_id.clone());
        let to_key = (edge.to_type, edge.to_id.clone());
        if !node_index.contains(&from_key) || !node_index.contains(&to_key) {
            continue;
        }
        let from_mermaid_id = ids.id_for(edge.from_type, &edge.from_id);
        let to_mermaid_id = ids.id_for(edge.to_type, &edge.to_id);
        links.push(GraphLink {
            from_id: edge.from_id.clone(),
            from_mermaid_id,
            to_id: edge.to_id.clone(),
            to_mermaid_id,
            relation: edge.relation.to_string(),
            explicit: true,
        });
        link_types.push((edge.from_type, edge.to_type));
    }

    let mermaid = render_mermaid(&rendered, &links, &link_types);
    let nodes = rendered.into_iter().map(|entry| entry.node).collect();

    GraphOutput {
        summary,
        nodes,
        edges: links,
        mermaid,
    }
}

/// Builds the task-level drilldown graph containing snapshots, events, handoffs,
/// reviews, inferred structural links, and explicit causal edges (including external stubs).
pub fn build_task_graph(
    data: &ProjectGraphData<'_>,
    task_id: &str,
) -> Result<GraphOutput, CoreError> {
    let task = data
        .tasks
        .iter()
        .find(|item| item.id == task_id)
        .ok_or_else(|| CoreError::NotFound(format!("task {task_id}")))?;
    if task.project_id != data.project.id {
        return Err(CoreError::InvalidState(format!(
            "task {task_id} does not belong to project {}",
            data.project.id
        )));
    }

    let summary = compute_summary(data, format!("task:{task_id}"));
    let mut ids = IdRegistry::new();
    let mut rendered: Vec<RenderedNode> = Vec::new();
    let mut node_index: HashSet<(NodeType, String)> = HashSet::new();
    let mut links: Vec<GraphLink> = Vec::new();
    let mut link_types: Vec<(NodeType, NodeType)> = Vec::new();

    // Root task node.
    let rollup = compute_task_rollup(&task.id, data);
    let task_node = make_task_node(&mut ids, task, &rollup);
    let task_mermaid = task_node.mermaid_id.clone();
    node_index.insert((NodeType::Task, task.id.clone()));
    rendered.push(RenderedNode {
        node: task_node,
        shape: NodeShape::Rect,
        class_name: task_status_class(task.status),
    });

    // Task snapshots.
    let task_snapshots: Vec<&Snapshot> = data
        .snapshots
        .iter()
        .filter(|snap| snap.task_id.as_deref() == Some(task_id))
        .collect();
    let task_snapshot_ids: HashSet<&str> = task_snapshots.iter().map(|s| s.id.as_str()).collect();
    for snap in &task_snapshots {
        let short = short_sha(&snap.commit_sha);
        let mermaid_id = ids.id_for(NodeType::Snapshot, &snap.id);
        node_index.insert((NodeType::Snapshot, snap.id.clone()));
        rendered.push(RenderedNode {
            node: GraphNode {
                id: snap.id.clone(),
                mermaid_id: mermaid_id.clone(),
                node_type: NodeType::Snapshot,
                label: format!("Snapshot {short}<br/>{} file(s)", snap.files_changed.len()),
                status: None,
                progress_pct: None,
                prompt_count: None,
                error_count: None,
                handoff_count: None,
                short_sha: Some(short),
                telemetry_source: None,
            },
            shape: NodeShape::Subroutine,
            class_name: "snapshot_node",
        });

        let (from_id, from_mid, from_type, rel) = match snap.parent_snapshot_id.as_deref() {
            Some(parent_id) if task_snapshot_ids.contains(parent_id) => (
                parent_id.to_string(),
                ids.id_for(NodeType::Snapshot, parent_id),
                NodeType::Snapshot,
                "next_snapshot",
            ),
            _ => (
                task.id.clone(),
                task_mermaid.clone(),
                NodeType::Task,
                "snapshot",
            ),
        };
        links.push(GraphLink {
            from_id,
            from_mermaid_id: from_mid,
            to_id: snap.id.clone(),
            to_mermaid_id: mermaid_id,
            relation: rel.to_string(),
            explicit: false,
        });
        link_types.push((from_type, NodeType::Snapshot));
    }

    // Task events.
    let task_events: Vec<&Event> = data
        .events
        .iter()
        .filter(|event| event.task_id.as_deref() == Some(task_id))
        .collect();
    for event in &task_events {
        let snippet = sanitize_mermaid_label(&event.content, MAX_SNIPPET_CHARS);
        let mermaid_id = ids.id_for(NodeType::Event, &event.id);
        let (shape, class_name) = if event.event_type == EventType::Error {
            (NodeShape::Hexagon, "error_node")
        } else {
            (NodeShape::Stadium, "prompt_node")
        };
        node_index.insert((NodeType::Event, event.id.clone()));
        rendered.push(RenderedNode {
            node: GraphNode {
                id: event.id.clone(),
                mermaid_id,
                node_type: NodeType::Event,
                label: format!(
                    "[{}] {}: {snippet}",
                    event.telemetry_source, event.event_type
                ),
                status: None,
                progress_pct: None,
                prompt_count: None,
                error_count: None,
                handoff_count: None,
                short_sha: None,
                telemetry_source: Some(event.telemetry_source.to_string()),
            },
            shape,
            class_name,
        });
    }

    // Task handoffs.
    let task_handoffs: Vec<&Handoff> = data
        .handoffs
        .iter()
        .filter(|handoff| handoff.task_id == task_id)
        .collect();
    let task_handoff_ids: HashSet<&str> = task_handoffs.iter().map(|h| h.id.as_str()).collect();
    for handoff in &task_handoffs {
        let summary_text = sanitize_mermaid_label(&handoff.summary, MAX_TITLE_CHARS);
        let from_agent = sanitize_mermaid_label(&handoff.from_agent, 24);
        let check_badge = format_verification_badge(handoff.id.as_str(), data.verifications);
        let mermaid_id = ids.id_for(NodeType::Handoff, &handoff.id);
        node_index.insert((NodeType::Handoff, handoff.id.clone()));
        rendered.push(RenderedNode {
            node: GraphNode {
                id: handoff.id.clone(),
                mermaid_id: mermaid_id.clone(),
                node_type: NodeType::Handoff,
                label: format!("Handoff {from_agent}<br/>{summary_text}{check_badge}"),
                status: None,
                progress_pct: None,
                prompt_count: None,
                error_count: None,
                handoff_count: None,
                short_sha: None,
                telemetry_source: None,
            },
            shape: NodeShape::Hexagon,
            class_name: "handoff_node",
        });

        let (src_id, src_mid, src_type) = match handoff.before_snapshot_id.as_deref() {
            Some(before_id)
                if node_index.contains(&(NodeType::Snapshot, before_id.to_string())) =>
            {
                (
                    before_id.to_string(),
                    ids.id_for(NodeType::Snapshot, before_id),
                    NodeType::Snapshot,
                )
            }
            _ => (task.id.clone(), task_mermaid.clone(), NodeType::Task),
        };
        links.push(GraphLink {
            from_id: src_id,
            from_mermaid_id: src_mid,
            to_id: handoff.id.clone(),
            to_mermaid_id: mermaid_id.clone(),
            relation: "handoff".to_string(),
            explicit: false,
        });
        link_types.push((src_type, NodeType::Handoff));

        if let Some(after_id) = handoff.after_snapshot_id.as_deref()
            && node_index.contains(&(NodeType::Snapshot, after_id.to_string()))
        {
            links.push(GraphLink {
                from_id: handoff.id.clone(),
                from_mermaid_id: mermaid_id,
                to_id: after_id.to_string(),
                to_mermaid_id: ids.id_for(NodeType::Snapshot, after_id),
                relation: "after_snapshot".to_string(),
                explicit: false,
            });
            link_types.push((NodeType::Handoff, NodeType::Snapshot));
        }
    }

    // Reviews for task handoffs.
    let task_reviews: Vec<&Review> = data
        .reviews
        .iter()
        .filter(|review| task_handoff_ids.contains(review.handoff_id.as_str()))
        .collect();
    for review in &task_reviews {
        let reviewer = sanitize_mermaid_label(&review.reviewer_agent, 24);
        let feedback = sanitize_mermaid_label(&review.feedback, MAX_TITLE_CHARS);
        let mermaid_id = ids.id_for(NodeType::Review, &review.id);
        let class_name = match review.human_status {
            HumanStatus::Pending => "review_pending",
            HumanStatus::Approved | HumanStatus::Edited => "review_approved",
            HumanStatus::Rejected => "review_rejected",
        };
        node_index.insert((NodeType::Review, review.id.clone()));
        rendered.push(RenderedNode {
            node: GraphNode {
                id: review.id.clone(),
                mermaid_id: mermaid_id.clone(),
                node_type: NodeType::Review,
                label: format!("Review [{}] {reviewer}<br/>{feedback}", review.human_status),
                status: Some(review.human_status.to_string()),
                progress_pct: None,
                prompt_count: None,
                error_count: None,
                handoff_count: None,
                short_sha: None,
                telemetry_source: None,
            },
            shape: NodeShape::Rounded,
            class_name,
        });

        links.push(GraphLink {
            from_id: review.handoff_id.clone(),
            from_mermaid_id: ids.id_for(NodeType::Handoff, &review.handoff_id),
            to_id: review.id.clone(),
            to_mermaid_id: mermaid_id,
            relation: "reviewed_by".to_string(),
            explicit: false,
        });
        link_types.push((NodeType::Handoff, NodeType::Review));
    }

    // Collect explicit graph edges touching any node in this task drilldown,
    // materializing external referenced nodes as stubs for cross-task visibility.
    let core_nodes = node_index.clone();
    let mut explicit_links_keys: HashSet<(NodeType, String, NodeType, String, String)> =
        HashSet::new();
    let mut events_with_incoming: HashSet<String> = HashSet::new();
    for edge in data.edges {
        let from_key = (edge.from_type, edge.from_id.clone());
        let to_key = (edge.to_type, edge.to_id.clone());
        if !core_nodes.contains(&from_key) && !core_nodes.contains(&to_key) {
            continue;
        }
        ensure_stub_node(
            edge.from_type,
            &edge.from_id,
            data,
            &mut ids,
            &mut node_index,
            &mut rendered,
        );
        ensure_stub_node(
            edge.to_type,
            &edge.to_id,
            data,
            &mut ids,
            &mut node_index,
            &mut rendered,
        );

        if edge.to_type == NodeType::Event {
            events_with_incoming.insert(edge.to_id.clone());
        }
        explicit_links_keys.insert((
            edge.from_type,
            edge.from_id.clone(),
            edge.to_type,
            edge.to_id.clone(),
            edge.relation.to_string(),
        ));
        links.push(GraphLink {
            from_id: edge.from_id.clone(),
            from_mermaid_id: ids.id_for(edge.from_type, &edge.from_id),
            to_id: edge.to_id.clone(),
            to_mermaid_id: ids.id_for(edge.to_type, &edge.to_id),
            relation: edge.relation.to_string(),
            explicit: true,
        });
        link_types.push((edge.from_type, edge.to_type));
    }

    // Attach events without explicit incoming edges to their snapshot (if in graph) or root task.
    for event in &task_events {
        if let Some(snap_id) = event.snapshot_id.as_deref()
            && node_index.contains(&(NodeType::Snapshot, snap_id.to_string()))
        {
            links.push(GraphLink {
                from_id: snap_id.to_string(),
                from_mermaid_id: ids.id_for(NodeType::Snapshot, snap_id),
                to_id: event.id.clone(),
                to_mermaid_id: ids.id_for(NodeType::Event, &event.id),
                relation: "event".to_string(),
                explicit: false,
            });
            link_types.push((NodeType::Snapshot, NodeType::Event));
        } else if !events_with_incoming.contains(&event.id) {
            links.push(GraphLink {
                from_id: task.id.clone(),
                from_mermaid_id: task_mermaid.clone(),
                to_id: event.id.clone(),
                to_mermaid_id: ids.id_for(NodeType::Event, &event.id),
                relation: "logged".to_string(),
                explicit: false,
            });
            link_types.push((NodeType::Task, NodeType::Event));
        }
    }

    // Add inferred `fixed_by` links for resolved snapshots only when not already explicitly stored.
    for review in &task_reviews {
        if let Some(snap_id) = review.resolved_snapshot_id.as_deref()
            && node_index.contains(&(NodeType::Snapshot, snap_id.to_string()))
            && !explicit_links_keys.contains(&(
                NodeType::Review,
                review.id.clone(),
                NodeType::Snapshot,
                snap_id.to_string(),
                "fixed_by".to_string(),
            ))
        {
            links.push(GraphLink {
                from_id: review.id.clone(),
                from_mermaid_id: ids.id_for(NodeType::Review, &review.id),
                to_id: snap_id.to_string(),
                to_mermaid_id: ids.id_for(NodeType::Snapshot, snap_id),
                relation: "fixed_by".to_string(),
                explicit: false,
            });
            link_types.push((NodeType::Review, NodeType::Snapshot));
        }
    }

    let mermaid = render_mermaid(&rendered, &links, &link_types);
    let nodes = rendered.into_iter().map(|entry| entry.node).collect();

    Ok(GraphOutput {
        summary,
        nodes,
        edges: links,
        mermaid,
    })
}

fn compute_summary(data: &ProjectGraphData<'_>, zoom: String) -> GraphSummary {
    let total_tasks = data.tasks.len() as i64;
    let completed_tasks = data
        .tasks
        .iter()
        .filter(|task| task.status == TaskStatus::Done)
        .count() as i64;
    let overall_progress_pct = if total_tasks == 0 {
        0
    } else {
        data.tasks.iter().map(|task| task.progress_pct).sum::<i64>() / total_tasks
    };
    let total_prompts = data
        .events
        .iter()
        .filter(|event| event.event_type == EventType::Prompt)
        .count() as i64;
    let total_errors = data
        .events
        .iter()
        .filter(|event| event.event_type == EventType::Error)
        .count() as i64;
    let hook_verified_events = data
        .events
        .iter()
        .filter(|event| event.telemetry_source == TelemetrySource::Hook)
        .count() as i64;
    let self_reported_events = data
        .events
        .iter()
        .filter(|event| {
            matches!(
                event.telemetry_source,
                TelemetrySource::Mcp | TelemetrySource::Manual
            )
        })
        .count() as i64;
    let total_handoffs = data.handoffs.len() as i64;
    let pending_reviews = data
        .reviews
        .iter()
        .filter(|review| review.human_status == HumanStatus::Pending)
        .count() as i64;

    GraphSummary {
        project_id: data.project.id.clone(),
        project_name: data.project.name.clone(),
        zoom,
        total_tasks,
        completed_tasks,
        overall_progress_pct,
        total_prompts,
        total_errors,
        hook_verified_events,
        self_reported_events,
        total_handoffs,
        pending_reviews,
    }
}

fn compute_task_rollup<'a>(task_id: &str, data: &'a ProjectGraphData<'_>) -> TaskRollup<'a> {
    let prompt_count = data
        .events
        .iter()
        .filter(|event| {
            event.task_id.as_deref() == Some(task_id) && event.event_type == EventType::Prompt
        })
        .count() as i64;
    let error_count = data
        .events
        .iter()
        .filter(|event| {
            event.task_id.as_deref() == Some(task_id) && event.event_type == EventType::Error
        })
        .count() as i64;
    let handoff_count = data
        .handoffs
        .iter()
        .filter(|handoff| handoff.task_id == task_id)
        .count() as i64;
    let latest_snapshot = data
        .snapshots
        .iter()
        .rev()
        .find(|snap| snap.task_id.as_deref() == Some(task_id));
    TaskRollup {
        prompt_count,
        error_count,
        handoff_count,
        latest_snapshot,
    }
}

fn make_task_node(ids: &mut IdRegistry, task: &Task, rollup: &TaskRollup<'_>) -> GraphNode {
    let title = sanitize_mermaid_label(&task.title, MAX_TITLE_CHARS);
    let status_upper = task.status.as_str().to_ascii_uppercase();
    let short = rollup
        .latest_snapshot
        .map(|snap| short_sha(&snap.commit_sha));
    let snap_display = short.as_deref().unwrap_or("none");
    let label = format!(
        "[{status_upper} {}%] {title}<br/>{} prompts | {} errs | {} handoffs | snap:{snap_display}",
        task.progress_pct, rollup.prompt_count, rollup.error_count, rollup.handoff_count
    );

    GraphNode {
        id: task.id.clone(),
        mermaid_id: ids.id_for(NodeType::Task, &task.id),
        node_type: NodeType::Task,
        label,
        status: Some(task.status.to_string()),
        progress_pct: Some(task.progress_pct),
        prompt_count: Some(rollup.prompt_count),
        error_count: Some(rollup.error_count),
        handoff_count: Some(rollup.handoff_count),
        short_sha: short,
        telemetry_source: None,
    }
}

fn find_overview_event_ids(data: &ProjectGraphData<'_>) -> HashSet<String> {
    let mut included = HashSet::new();
    let task_ids: HashSet<&str> = data.tasks.iter().map(|task| task.id.as_str()).collect();
    let mut event_tasks: HashMap<&str, HashSet<&str>> = HashMap::new();
    let event_owner: HashMap<&str, &str> = data
        .events
        .iter()
        .filter_map(|event| event.task_id.as_deref().map(|tid| (event.id.as_str(), tid)))
        .collect();

    for edge in data.edges {
        if edge.from_type == NodeType::Event && edge.to_type == NodeType::Task {
            if task_ids.contains(edge.to_id.as_str()) {
                included.insert(edge.from_id.clone());
                event_tasks
                    .entry(edge.from_id.as_str())
                    .or_default()
                    .insert(edge.to_id.as_str());
            }
        } else if edge.to_type == NodeType::Event && edge.from_type == NodeType::Task {
            if task_ids.contains(edge.from_id.as_str()) {
                included.insert(edge.to_id.clone());
                event_tasks
                    .entry(edge.to_id.as_str())
                    .or_default()
                    .insert(edge.from_id.as_str());
            }
        } else if edge.from_type == NodeType::Event
            && edge.to_type == NodeType::Event
            && let (Some(a), Some(b)) = (
                event_owner.get(edge.from_id.as_str()),
                event_owner.get(edge.to_id.as_str()),
            )
            && a != b
        {
            included.insert(edge.from_id.clone());
            included.insert(edge.to_id.clone());
        }
    }

    for (event_id, tasks) in event_tasks {
        if tasks.len() >= 2 {
            included.insert(event_id.to_string());
        }
    }
    included
}

fn ensure_stub_node(
    node_type: NodeType,
    node_id: &str,
    data: &ProjectGraphData<'_>,
    ids: &mut IdRegistry,
    node_index: &mut HashSet<(NodeType, String)>,
    rendered: &mut Vec<RenderedNode>,
) {
    let key = (node_type, node_id.to_string());
    if node_index.contains(&key) {
        return;
    }
    let mermaid_id = ids.id_for(node_type, node_id);
    let (node, shape, class_name) = match node_type {
        NodeType::Task => {
            if let Some(task) = data.tasks.iter().find(|t| t.id == node_id) {
                let title = sanitize_mermaid_label(&task.title, MAX_TITLE_CHARS);
                let node = GraphNode {
                    id: task.id.clone(),
                    mermaid_id,
                    node_type,
                    label: format!(
                        "[{} {}%] {title}",
                        task.status.as_str().to_ascii_uppercase(),
                        task.progress_pct
                    ),
                    status: Some(task.status.to_string()),
                    progress_pct: Some(task.progress_pct),
                    prompt_count: None,
                    error_count: None,
                    handoff_count: None,
                    short_sha: None,
                    telemetry_source: None,
                };
                (node, NodeShape::Rect, task_status_class(task.status))
            } else {
                (
                    stub_node(node_type, node_id, mermaid_id, "Task"),
                    NodeShape::Rect,
                    "open",
                )
            }
        }
        NodeType::Snapshot => {
            if let Some(snap) = data.snapshots.iter().find(|s| s.id == node_id) {
                let short = short_sha(&snap.commit_sha);
                let node = GraphNode {
                    id: snap.id.clone(),
                    mermaid_id,
                    node_type,
                    label: format!("Snapshot {short}<br/>{} file(s)", snap.files_changed.len()),
                    status: None,
                    progress_pct: None,
                    prompt_count: None,
                    error_count: None,
                    handoff_count: None,
                    short_sha: Some(short),
                    telemetry_source: None,
                };
                (node, NodeShape::Subroutine, "snapshot_node")
            } else {
                (
                    stub_node(node_type, node_id, mermaid_id, "Snapshot"),
                    NodeShape::Subroutine,
                    "snapshot_node",
                )
            }
        }
        NodeType::Event => {
            if let Some(event) = data.events.iter().find(|e| e.id == node_id) {
                let snippet = sanitize_mermaid_label(&event.content, MAX_SNIPPET_CHARS);
                let (shape, class_name) = if event.event_type == EventType::Error {
                    (NodeShape::Hexagon, "error_node")
                } else {
                    (NodeShape::Stadium, "prompt_node")
                };
                let node = GraphNode {
                    id: event.id.clone(),
                    mermaid_id,
                    node_type,
                    label: format!(
                        "[{}] {}: {snippet}",
                        event.telemetry_source, event.event_type
                    ),
                    status: None,
                    progress_pct: None,
                    prompt_count: None,
                    error_count: None,
                    handoff_count: None,
                    short_sha: None,
                    telemetry_source: Some(event.telemetry_source.to_string()),
                };
                (node, shape, class_name)
            } else {
                (
                    stub_node(node_type, node_id, mermaid_id, "Event"),
                    NodeShape::Stadium,
                    "prompt_node",
                )
            }
        }
        NodeType::Handoff => (
            stub_node(node_type, node_id, mermaid_id, "Handoff"),
            NodeShape::Hexagon,
            "handoff_node",
        ),
        NodeType::Review => (
            stub_node(node_type, node_id, mermaid_id, "Review"),
            NodeShape::Rounded,
            "review_pending",
        ),
    };
    node_index.insert(key);
    rendered.push(RenderedNode {
        node,
        shape,
        class_name,
    });
}

fn stub_node(node_type: NodeType, raw_id: &str, mermaid_id: String, kind: &str) -> GraphNode {
    let short = sanitize_mermaid_label(&raw_id.chars().take(8).collect::<String>(), 8);
    GraphNode {
        id: raw_id.to_string(),
        mermaid_id,
        node_type,
        label: format!("{kind} {short}"),
        status: None,
        progress_pct: None,
        prompt_count: None,
        error_count: None,
        handoff_count: None,
        short_sha: None,
        telemetry_source: None,
    }
}

const fn task_status_class(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Done => "done",
        TaskStatus::InProgress => "in_progress",
        TaskStatus::InReview => "in_review",
        TaskStatus::Blocked => "blocked",
        TaskStatus::Open => "open",
    }
}

fn format_verification_badge(handoff_id: &str, verifications: &[Verification]) -> String {
    let attached: Vec<&Verification> = verifications
        .iter()
        .filter(|v| v.handoff_id.as_deref() == Some(handoff_id))
        .collect();
    if attached.is_empty() {
        return String::new();
    }
    let total = attached.len();
    let passed = attached.iter().filter(|v| v.exit_code == 0).count();
    let failed = total - passed;
    let verified = attached
        .iter()
        .filter(|v| v.trust_tier == TrustTier::RunnerVerified)
        .count();
    if failed == 0 {
        format!("<br/>checks: {passed}/{total} pass {verified} verified")
    } else {
        format!("<br/>checks: {passed}/{total} pass {failed} FAIL")
    }
}

fn short_sha(sha: &str) -> String {
    sha.chars().take(8).collect()
}

fn render_mermaid(
    nodes: &[RenderedNode],
    links: &[GraphLink],
    link_types: &[(NodeType, NodeType)],
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "graph TD");
    for style in MERMAID_STYLE_DEFS {
        let _ = writeln!(out, "    {style}");
    }
    for entry in nodes {
        let id = &entry.node.mermaid_id;
        let label = &entry.node.label;
        match entry.shape {
            NodeShape::Rect => {
                let _ = writeln!(out, "    {id}[\"{label}\"]");
            }
            NodeShape::Circle => {
                let _ = writeln!(out, "    {id}((\"{label}\"))");
            }
            NodeShape::Stadium => {
                let _ = writeln!(out, "    {id}([\"{label}\"])");
            }
            NodeShape::Subroutine => {
                let _ = writeln!(out, "    {id}[[\"{label}\"]]");
            }
            NodeShape::Hexagon => {
                let _ = writeln!(out, "    {id}{{{{\"{label}\"}}}}");
            }
            NodeShape::Rounded => {
                let _ = writeln!(out, "    {id}(\"{label}\")");
            }
        }
        let _ = writeln!(out, "    class {id} {}", entry.class_name);
    }
    for (link, (from_type, to_type)) in links.iter().zip(link_types.iter()) {
        let arrow = if *from_type == NodeType::Event || *to_type == NodeType::Event {
            "-.->"
        } else {
            "-->"
        };
        let _ = writeln!(
            out,
            "    {} {arrow}|{}| {}",
            link.from_mermaid_id, link.relation, link.to_mermaid_id
        );
    }
    out
}
