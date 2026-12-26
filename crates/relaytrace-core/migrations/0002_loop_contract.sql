ALTER TABLE handoffs ADD COLUMN proposed_next_step TEXT NOT NULL DEFAULT '';
ALTER TABLE handoffs ADD COLUMN expected_files_json TEXT NOT NULL DEFAULT '[]';

CREATE TABLE verifications (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    task_id TEXT REFERENCES tasks(id) ON DELETE SET NULL,
    handoff_id TEXT REFERENCES handoffs(id) ON DELETE SET NULL,
    command TEXT NOT NULL,
    exit_code INTEGER NOT NULL,
    output_excerpt TEXT NOT NULL DEFAULT '',
    trust_tier TEXT NOT NULL CHECK(trust_tier IN ('runner_verified', 'agent_reported')),
    duration_ms INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);

CREATE INDEX idx_verifications_task_id_handoff_id ON verifications(task_id, handoff_id);
CREATE INDEX idx_verifications_handoff_id ON verifications(handoff_id);
