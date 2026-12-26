# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-26

### Added

#### Core & Storage (`relaytrace-core`)
- Portable config (`RelayTraceConfig`) resolving `RELAYTRACE_HOME` or `~/.relaytrace`.
- SQLite WAL database layer with foreign keys enforced and additive migrations:
  - `0001_init.sql` (projects, tasks, snapshots, events, handoffs, reviews, graph edges)
  - `0002_loop_contract.sql` (`proposed_next_step`, `expected_files_json`, and `verifications` table)
  - `0003_review_preview.sql` (reviewer `expected_outcome`, `expected_files_json`, and `risk_notes`)
- Async Shadow Git engine using isolated bare repositories and explicit `git` subprocess calls (never touches user `.git`, supports non-Git folders, UTF-8-safe diff truncation, RAII temp index cleanup).
- `BridgeService` orchestrating projects, snapshots, diffs, auto-linking (`caused_error_in`, `fixed_by`), and strict Human Approval Gate isolation (`pending` / `approved` / `edited` / `rejected`).
- Runner-verified command executor persisting exit code, duration, bounded output excerpt, and unforgeable `TrustTier::RunnerVerified`.
- Self-contained Markdown handoff packet builder for zero-API browser review loops.
- Dual-zoom Mermaid lineage graph generator (Project Overview & Task Drilldown) with safe UTF-8 label sanitization and rolled-up telemetry metrics.
- `trajectories.jsonl` NDJSON exporter with `--only-decided` filtering, initial diff, verification proof, human gate edit metadata, and post-feedback resolution diff.

#### MCP Server & Local HTTP Daemon (`relaytrace-mcp`)
- Stateless MCP server via `rmcp 3.17.0` exposing 9 tools over STDIO (`serve_stdio`) and stateless Streamable HTTP (`POST /mcp`):
  `get_project_status`, `start_or_resume_task`, `log_activity`, `submit_handoff`, `get_handoff_context`, `submit_review`, `get_approved_feedback`, `link_nodes`, and `get_project_graph`.
- Axum local HTTP daemon mounting:
  - `GET /health`
  - `POST /mcp`
  - `POST /hooks/prompt`, `POST /hooks/error`, `POST /hooks/turn-end` (auto-attaching hook telemetry to the active `in_progress` task)
  - `GET /api/projects`, `/overview`, `/graph` (JSON & `?format=mermaid`), `/trajectories`, `/snapshots/{id}/diff`, `/handoffs/{id}/packet`, `/handoffs/{id}/verifications`
  - `POST /api/projects/{id}/verify`, `/api/handoffs/{id}/reviews`, `/api/reviews/{id}/decide`.

#### CLI (`relaytrace`)
- Commands: `doctor`, `init`, `snapshot`, `diff`, `status`, `task {create,list,update}`, `review {list,decide}`, `mcp`, `serve`, `graph`, `verify`, `export`, and `setup` (Antigravity, Claude Code, OpenCode, HTTP, Hooks).
- Global `--home <PATH>` and `--json` flags across subcommands.

#### Desktop Dashboard (`apps/desktop`)
- Tauri v2 + React + TypeScript + Tailwind CSS obsidian dark-mode dashboard built for low-GPU responsiveness (`tauri:dev:lowgpu`).
- Four views: Approval Queue (3-Part Verified Loop Card with reviewer pre-flight preview), Snapshots & Diffs (unified/split diff viewer), Interactive Lineage Graph (lazy-loaded inline Mermaid SVG with dual zoom and clickable task drilldown), and Web Handoff & Export (Markdown packet copy-paste, pending web review submission, local runner-verified checks, and `trajectories.jsonl` export).
- Precision keyboard navigation (`1–4`, `j/k`, `a`, `e`, `r`, `Ctrl+R`).

#### Packaging, CI/CD & Docs
- Dual MIT OR Apache-2.0 license files (`LICENSE-MIT`, `LICENSE-APACHE`) and workspace crate metadata.
- Reproducible isolated end-to-end demo script (`scripts/demo.sh` with optional `--home`).
- GitHub Actions CI (`ci.yml`) and release packaging workflows (`release.yml`).
- Launch documentation (`README.md`, `CONTRIBUTING.md`, `CHANGELOG.md`).
