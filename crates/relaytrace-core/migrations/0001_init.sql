CREATE TABLE projects (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    root_path TEXT NOT NULL UNIQUE,
    shadow_repo_path TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE tasks (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    title TEXT NOT NULL,
    goal TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('open','in_progress','in_review','done','blocked')),
    progress_pct INTEGER NOT NULL DEFAULT 0 CHECK(progress_pct BETWEEN 0 AND 100),
    created_by_agent TEXT NOT NULL,
    created_at TEXT NOT NULL,
    completed_at TEXT
);

CREATE TABLE snapshots (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    task_id TEXT REFERENCES tasks(id) ON DELETE SET NULL,
    parent_snapshot_id TEXT REFERENCES snapshots(id) ON DELETE SET NULL,
    commit_sha TEXT NOT NULL,
    ref_name TEXT NOT NULL,
    files_changed_json TEXT NOT NULL DEFAULT '[]',
    diff_stat TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);

CREATE TABLE events (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    task_id TEXT REFERENCES tasks(id) ON DELETE SET NULL,
    snapshot_id TEXT REFERENCES snapshots(id) ON DELETE SET NULL,
    event_type TEXT NOT NULL CHECK(event_type IN ('prompt','error','note','tool_call')),
    agent_id TEXT NOT NULL,
    content TEXT NOT NULL,
    metadata_json TEXT NOT NULL DEFAULT '{}',
    telemetry_source TEXT NOT NULL CHECK(telemetry_source IN ('hook','mcp','manual')),
    created_at TEXT NOT NULL
);

CREATE TABLE handoffs (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    from_agent TEXT NOT NULL,
    before_snapshot_id TEXT REFERENCES snapshots(id) ON DELETE SET NULL,
    after_snapshot_id TEXT REFERENCES snapshots(id) ON DELETE SET NULL,
    summary TEXT NOT NULL,
    decisions_json TEXT NOT NULL DEFAULT '[]',
    open_questions_json TEXT NOT NULL DEFAULT '[]',
    created_at TEXT NOT NULL
);

CREATE TABLE reviews (
    id TEXT PRIMARY KEY,
    handoff_id TEXT NOT NULL REFERENCES handoffs(id) ON DELETE CASCADE,
    reviewer_agent TEXT NOT NULL,
    feedback TEXT NOT NULL,
    proposed_instructions TEXT NOT NULL,
    human_status TEXT NOT NULL DEFAULT 'pending' CHECK(human_status IN ('pending','approved','edited','rejected')),
    human_final_instructions TEXT,
    resolved_snapshot_id TEXT REFERENCES snapshots(id) ON DELETE SET NULL,
    created_at TEXT NOT NULL,
    reviewed_at TEXT
);

CREATE TABLE graph_edges (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    from_type TEXT NOT NULL CHECK(from_type IN ('task','event','snapshot','handoff','review')),
    from_id TEXT NOT NULL,
    to_type TEXT NOT NULL CHECK(to_type IN ('task','event','snapshot','handoff','review')),
    to_id TEXT NOT NULL,
    relation TEXT NOT NULL CHECK(relation IN ('depends_on','spawned','changed_scope','caused_error_in','fixed_by','references')),
    weight REAL NOT NULL DEFAULT 1.0,
    created_at TEXT NOT NULL
);

CREATE UNIQUE INDEX idx_graph_edges_unique
    ON graph_edges(project_id, from_type, from_id, to_type, to_id, relation);

CREATE INDEX idx_tasks_project_id ON tasks(project_id);
CREATE INDEX idx_snapshots_task_id ON snapshots(task_id);
CREATE INDEX idx_events_task_id_event_type ON events(task_id, event_type);
CREATE INDEX idx_handoffs_task_id ON handoffs(task_id);
CREATE INDEX idx_reviews_handoff_id_human_status ON reviews(handoff_id, human_status);
