# Contributing to RelayTrace

Thank you for helping improve RelayTrace!

## Workspace Layout

```text
crates/
  relaytrace-core/   # SQLite WAL DB, portable config, Shadow Git engine, packet/graph/export
  relaytrace-mcp/    # Stateless MCP server (rmcp v3) over STDIO + Axum HTTP (/mcp, /hooks/*, /api/*)
  relaytrace-cli/    # `relaytrace` CLI binary (`doctor`, `init`, `snapshot`, `verify`, `mcp`, `serve`, ...)
apps/
  desktop/           # Vite + React + TypeScript + Tailwind frontend (npm)
  desktop/src-tauri/ # Excluded Tauri v2 backend linking relaytrace-core directly
scripts/
  demo.sh            # Self-contained end-to-end demo script
```

`apps/desktop/src-tauri` is intentionally listed in root `Cargo.toml`'s `exclude` so headless CLI/MCP builds and tests never require WebKitGTK.

## Development Setup

### Prerequisites

- **Rust** stable toolchain (edition 2024) with `rustfmt` and `clippy`
- **Git** (`>= 2.30`)
- **Node.js** `22+` and `npm` (for `apps/desktop`)
- **Tauri v2 system dependencies**:
  - **Ubuntu / Debian:**
    ```bash
    sudo apt-get update && sudo apt-get install -y \
      libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf \
      build-essential curl wget file libssl-dev libxdo-dev
    ```
  - **Arch / CachyOS:** install `webkit2gtk-4.1`, `libayatana-appindicator`, `librsvg`, `patchelf`, `openssl`, `xdotool`, and `base-devel`.
  - **Windows:** MSVC Build Tools + WebView2 Runtime (preinstalled on Windows 11).

### Running Locally

```bash
# Headless workspace (core, mcp, cli)
cargo test --workspace
bash scripts/demo.sh

# Desktop UI (use tauri:dev:lowgpu on software/Wayland renderers)
cd apps/desktop
npm ci
npm run tauri:dev
```

## Coding Guardrails

- Keep `#![forbid(unsafe_code)]` enabled across all crates and `apps/desktop/src-tauri`.
- **Zero `.unwrap()` / `.expect()`** in non-test production code (`crates/*/src/` and `apps/desktop/src-tauri/src/`).
- **Zero `println!` in `crates/relaytrace-mcp/src/`** — `stdout` is the JSON-RPC STDIO transport; route all logs strictly to `stderr` via `tracing`.
- **No C-binding Git crates** (do not add `git2`); invoke `git` via `tokio::process::Command` with explicit args and isolated environment variables.
- **Shadow Git isolation:** never mutate `<work_tree>/.git` or user working tree files.
- **Human Approval Gate:** reviews must always enter `human_status = 'pending'`; never expose unapproved feedback via agent-facing tools.
- **Desktop UI performance:** preserve the dark obsidian theme (royal blue/purple/pink + emerald/crimson; no gold/maroon) and avoid `backdrop-filter: blur()` or continuous CSS animations so low-GPU rendering stays responsive.
- Use `npm` (not `pnpm`) inside `apps/desktop/`.

## PR Verification Checklist

Before opening a pull request, confirm all checks pass:

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cargo test --workspace`
- [ ] `bash -n scripts/demo.sh && bash scripts/demo.sh`
- [ ] `(cd apps/desktop && npm run build)`
- [ ] `(cd apps/desktop/src-tauri && cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test)`
- [ ] `grep -rnE "\.(unwrap|expect)\(" crates/*/src/` returns zero matches
- [ ] `grep -rn "println!" crates/relaytrace-mcp/src/` returns zero matches
- [ ] New behavior includes focused unit or integration tests using isolated temp directories (never touching real `$HOME`).
