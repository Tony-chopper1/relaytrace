# RelayTrace

**Local-first AI handoff & lineage bridge built in Rust.**  
Real Shadow Git diffs, runner-verified proof, strict human approval gates, dual-zoom Mermaid lineage graphs, and `trajectories.jsonl` exports — zero cloud lock-in, zero `.git` pollution.

[![CI](https://github.com/Tony-chopper1/relaytrace/actions/workflows/ci.yml/badge.svg)](https://github.com/Tony-chopper1/relaytrace/actions/workflows/ci.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-3b82f6.svg)](./LICENSE-MIT)
[![Rust](https://img.shields.io/badge/rust-edition%202024-8b5cf6.svg)](https://www.rust-lang.org/)
[![Tauri v2](https://img.shields.io/badge/desktop-Tauri%20v2-10b981.svg)](https://v2.tauri.app/)

---

## The Problem & Why RelayTrace Stands Out

When you bounce between coding agents (Antigravity, Claude Code, OpenCode) and reviewer models (or web chats), context degrades into prose summaries, unverified claims ("tests pass!"), and copy-pasted diffs that pollute your mental model or `.git` history.

| Capability | Plain Memory MCPs | Multi-Agent Mail | **RelayTrace** |
| :--- | :---: | :---: | :---: |
| Ground-truth file diffs without touching `.git` | No | No | **Yes — Shadow Git bare repos** |
| Machine-verified command exit codes vs agent claims | No | No | **Yes — `[RUNNER VERIFIED]` vs `[AGENT REPORTED]`** |
| Pre-flight preview of what the next prompt will touch | No | Partial | **Yes — `expected_outcome`, `expected_files`, `risk_notes`** |
| Strict Human Approval Gate before agents read feedback | No | No | **Yes — `pending` isolated until approved/edited** |
| Zero-API web reviewer loop (free ChatGPT/Claude/Gemini tabs) | No | No | **Yes — 1-click Markdown packets + paste-back review** |
| Dual-zoom lineage graph (Project Overview + Task Drilldown) | Flat notes | Thread list | **Yes — auto-linked Mermaid SVG graphs** |
| Self-learning dataset export (`trajectories.jsonl`) | No | No | **Yes — state, diff, proof, human edit & fix diff** |

### Four Core Differentiators

1. **Shadow Git Ground Truth** — Captures tracked and untracked files into isolated bare repositories under `~/.relaytrace/snapshots/<project_id>.git` (respecting `.gitignore`). Never touches your `.git/HEAD`, stash, refs, or working tree — and works on non-Git folders too.
2. **Verified Loop Contract** — Pairs every handoff with real diffs, `[RUNNER VERIFIED]` exit codes recorded by the local runner (unforgeable by agents), and reviewer **Pre-Flight Previews** showing what the next prompt intends to change before you approve it.
3. **Strict Human Approval Gate + Zero-API Web Fallback** — Reviews stay locked in `pending` state until a human approves, edits, or rejects them in the CLI or Tauri dashboard. Works over MCP *or* by copying a self-contained Markdown packet into any free browser AI chat.
4. **Dual-Zoom Mermaid Lineage Graph + `trajectories.jsonl` Export** — Auto-links causal prompt → error (`caused_error_in`) and review → fix snapshot (`fixed_by`) edges, renders Project Overview and Task Drilldown graphs, and exports NDJSON training tuples for future evaluation or fine-tuning.

---

## Architecture Flow

```mermaid
flowchart LR
    Builder["Coding Agent\n(Antigravity / OpenCode / Claude Code)"]
    Shadow["Shadow Git\n(Isolated Bare Repo)"]
    Core["RelayTrace Core\n(SQLite WAL + MCP / Hooks)"]
    Runner["Local Verifier\n([RUNNER VERIFIED] exit codes)"]
    Reviewer["Reviewer Model\n(MCP Client or Web Chat Tab)"]
    Gate["Human Approval Gate\n(CLI or Tauri v2 Desktop UI)"]
    Out["Approved Instructions\n+ trajectories.jsonl"]

    Builder -->|"task / handoff"| Core
    Builder -.->|"silent /hooks/*"| Core
    Core -->|"diff ground truth"| Shadow
    Runner -->|"command proof"| Core
    Core -->|"handoff packet + diff"| Reviewer
    Reviewer -->|"pending review + pre-flight plan"| Gate
    Gate -->|"approved / edited"| Out
    Out -->|"get_approved_feedback"| Builder
```

---

## 60-Second Quickstart

### Build or Install

```bash
git clone https://github.com/Tony-chopper1/relaytrace.git
cd relaytrace
cargo build --release --bin relaytrace
# Optionally install to your PATH:
cargo install --path crates/relaytrace-cli
```

### Run the 5-Second Reproducible Demo

Runs completely inside an isolated temp directory (never touches your real `~/.relaytrace` or repo):

```bash
bash scripts/demo.sh
```

Want to inspect the seeded demo project straight inside the Tauri Desktop UI?

```bash
bash scripts/demo.sh --home ~/.relaytrace
```

### Core CLI Workflow

```bash
# 1. Verify git, config paths, and SQLite initialization
relaytrace doctor

# 2. Register a project folder (works on git repos and plain folders)
relaytrace init .

# 3. Create and track a task
relaytrace task create --title "JWT Middleware" --goal "Validate bearer tokens"
relaytrace task update <TASK_ID> --status in_progress --progress 40

# 4. Capture a Shadow Git checkpoint & run runner-verified evidence
relaytrace snapshot -m "before jwt edits"
relaytrace verify -- cargo test

# 5. Inspect diffs (auto-diffs against parent snapshot if --from is omitted)
relaytrace diff <SNAPSHOT_ID>

# 6. Check status, render Mermaid graph, or export learning trajectories
relaytrace status
relaytrace graph                          # Project Overview Mermaid
relaytrace graph --task <TASK_ID>         # Task Drilldown Mermaid
relaytrace export --only-decided --out trajectories.jsonl

# 7. Manage the Human Approval Gate from CLI
relaytrace review list
relaytrace review decide <REVIEW_ID> --decision edited --instructions "Add expiry check tests"

# 8. Start MCP STDIO or local HTTP daemon (/mcp, /hooks/*, /api/*)
relaytrace mcp
relaytrace serve --host 127.0.0.1 --port 4317

# 9. Print client configuration snippets
relaytrace setup --client antigravity
relaytrace setup --client claude-code
relaytrace setup --client opencode
relaytrace setup --client http
relaytrace setup --client hooks
```

### Launch the Tauri v2 Desktop Dashboard

```bash
cd apps/desktop
npm ci
npm run tauri:dev

# Linux / Wayland or low-GPU software rendering fallback:
npm run tauri:dev:lowgpu
```

---

## MCP Tool Reference

All 9 tools are stateless, handle-based, and exposed over both STDIO (`relaytrace mcp`) and Streamable HTTP (`POST /mcp`).

| Tool | Purpose |
| :--- | :--- |
| `get_project_status` | Return project info, latest snapshot, tasks with metrics, pending review count, and recent handoffs. |
| `start_or_resume_task` | Create or resume a task (with optional `auto_init` and `depends_on_task_ids`), capture a `before` snapshot, and fetch approved feedback. |
| `log_activity` | Record a `prompt`, `error`, `note`, or `tool_call` event tagged `telemetry_source = "mcp"` (auto-links `caused_error_in` for errors). |
| `submit_handoff` | Capture an `after` snapshot, attach unlinked runner-verified checks + optional `agent_reported` evidence, store `proposed_next_step`, and move task to `in_review`. |
| `get_handoff_context` | Return a structured reviewer packet containing real Shadow Git diff, task metrics, events, verifications, and next-step plan. |
| `submit_review` | Queue a reviewer critique, proposed next prompt, and pre-flight preview (`expected_outcome`, `expected_files`, `risk_notes`) strictly in `pending` state. |
| `get_approved_feedback` | Strictly return only `approved` or `edited` human-gated reviews for a task (never `pending` or `rejected`). |
| `link_nodes` | Idempotently create typed causal edges (`depends_on`, `spawned`, `changed_scope`, `caused_error_in`, `fixed_by`, `references`). |
| `get_project_graph` | Return the Project Overview or Task Drilldown `GraphOutput` (`summary`, `nodes`, `edges`, and Mermaid syntax). |

---

## Client Setup Snippets

### Google Antigravity (`mcp_config.json`)

```json
{
  "mcpServers": {
    "relaytrace": {
      "command": "relaytrace",
      "args": ["mcp"]
    }
  }
}
```

### Claude Code (`~/.claude.json` or `.mcp.json`)

```json
{
  "mcpServers": {
    "relaytrace": {
      "command": "relaytrace",
      "args": ["mcp"]
    }
  }
}
```

### OpenCode (`opencode.json`)

```json
{
  "mcp": {
    "relaytrace": {
      "type": "local",
      "command": ["relaytrace", "mcp"],
      "enabled": true
    }
  }
}
```

### Streamable HTTP (`/mcp`)

```bash
relaytrace serve --host 127.0.0.1 --port 4317
```

```json
{
  "mcpServers": {
    "relaytrace": {
      "url": "http://127.0.0.1:4317/mcp"
    }
  }
}
```

### Silent Hooks (`/hooks/*`)

With `relaytrace serve` running at `http://127.0.0.1:4317`, hook events automatically attach to the active `in_progress` task and are tagged `telemetry_source = "hook"`:

```bash
# 1. User prompt hook
curl -fsS -X POST "http://127.0.0.1:4317/hooks/prompt" \
  -H "Content-Type: application/json" \
  -d '{"project_path":"'"$PWD"'","agent_id":"claude-code","content":"<prompt text>"}'

# 2. Error / test failure hook
curl -fsS -X POST "http://127.0.0.1:4317/hooks/error" \
  -H "Content-Type: application/json" \
  -d '{"project_path":"'"$PWD"'","agent_id":"claude-code","content":"<error output>"}'

# 3. Turn-end snapshot hook
curl -fsS -X POST "http://127.0.0.1:4317/hooks/turn-end" \
  -H "Content-Type: application/json" \
  -d '{"project_path":"'"$PWD"'","agent_id":"claude-code","note":"turn complete"}'
```

---

## Desktop Dashboard Overview

Built with **Tauri v2 + React + TypeScript + Tailwind CSS** in a CPU-friendly obsidian dark theme (zero `backdrop-filter: blur()`, zero continuous animations, lazy-loaded Mermaid SVG):

<!-- TODO(release): drop in screenshots/demo.gif right before publishing -->
> _Screenshots / demo GIF slot — capture Approval Queue, Diff Viewer, and Lineage Graph after running `bash scripts/demo.sh --home ~/.relaytrace`._

1. **Approval Queue** — Split master-detail view with the **3-Part Verified Loop Card**:
   - *Part 1 — Done & Summary:* handoff summary, decisions, open questions, and Shadow Git diff.
   - *Part 2 — Evidence:* `[RUNNER VERIFIED]` vs `[AGENT REPORTED]` checks with exit codes and raw output excerpts.
   - *Part 3 — What Will Happen Next:* reviewer `expected_outcome`, `expected_files` pills, `risk_notes`, editable next prompt, and **Approve / Edit & Approve / Reject** gate buttons.
2. **Snapshots & Diffs** — Browse Shadow Git snapshots, compare any base snapshot (auto-parent by default), inspect changed file badges (`A`/`M`/`D`/`R`), and toggle unified/split views.
3. **Lineage Graph** — Dual-zoom interactive Mermaid SVG (Project Overview & Task Drilldown), KPI strip, zoom controls (`50%–200%`), raw source toggle, and clickable task drilldown.
4. **Web Handoff & Export** — Copy self-contained Markdown handoff packets into free browser AI chats, paste reviews back into the `pending` gate, launch local runner-verified checks, and preview/copy/save `trajectories.jsonl`.

### Keyboard Shortcuts

Disabled automatically while typing in `<input>`, `<textarea>`, or `<select>`:

| Key | Action |
| :--- | :--- |
| `1` – `4` | Switch dashboard tabs |
| `j` / `k` or `↓` / `↑` | Select next / previous review or snapshot |
| `a` | Approve selected pending review |
| `e` | Focus instructions editor for Edit & Approve |
| `r` | Reject selected pending review |
| `Ctrl+R` / `F5` | Refresh current project overview |

---

## License

Dual-licensed under either of:

- **MIT License** ([LICENSE-MIT](./LICENSE-MIT))
- **Apache License, Version 2.0** ([LICENSE-APACHE](./LICENSE-APACHE))

at your option.
