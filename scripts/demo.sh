#!/usr/bin/env bash
set -euo pipefail

# Reproducible end-to-end demo of relaytrace against an isolated temp directory.
# Pass --home <PATH> (for example --home ~/.relaytrace) to seed the demo project
# straight into your live CLI/Tauri dashboard.

CUSTOM_HOME=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --home)
      if [[ $# -lt 2 ]]; then
        echo "error: --home requires a path argument" >&2
        exit 1
      fi
      CUSTOM_HOME="$2"
      shift 2
      ;;
    -h|--help)
      echo "Usage: scripts/demo.sh [--home <PATH>]"
      echo "Seeds an isolated demo git repository and runs the full relaytrace loop."
      exit 0
      ;;
    *)
      echo "error: unknown option '$1'" >&2
      exit 1
      ;;
  esac
done

for cmd in git curl jq python3; do
  if ! command -v "$cmd" >/dev/null 2>&1; then
    echo "error: required tool '$cmd' not found in PATH" >&2
    exit 1
  fi
done

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

if command -v relaytrace >/dev/null 2>&1; then
  RELAYTRACE_BIN="$(command -v relaytrace)"
else
  cargo build --quiet --manifest-path "$REPO_ROOT/Cargo.toml" --bin relaytrace
  RELAYTRACE_BIN="$REPO_ROOT/target/debug/relaytrace"
fi

if [[ -n "$CUSTOM_HOME" ]]; then
  mkdir -p "$CUSTOM_HOME"
  DEMO_HOME="$(cd "$CUSTOM_HOME" && pwd)"
  DEMO_REPO="$DEMO_HOME/demo-repo-$(date +%Y%m%d-%H%M%S)"
else
  TMP_ROOT="$(mktemp -d -t relaytrace-demo-XXXXXX)"
  DEMO_HOME="$TMP_ROOT/home"
  DEMO_REPO="$TMP_ROOT/demo-repo"
fi

mkdir -p "$DEMO_HOME" "$DEMO_REPO/src"
SERVER_PID=""
SERVER_LOG="$DEMO_HOME/demo-serve.log"

cleanup() {
  if [[ -n "$SERVER_PID" ]] && kill -0 "$SERVER_PID" 2>/dev/null; then
    kill "$SERVER_PID" 2>/dev/null || true
    wait "$SERVER_PID" 2>/dev/null || true
  fi
}
trap cleanup EXIT

rt() {
  "$RELAYTRACE_BIN" --home "$DEMO_HOME" "$@"
}

echo "==> 1. Creating sample git repository at $DEMO_REPO"
git -C "$DEMO_REPO" init -q
git -C "$DEMO_REPO" config user.name "Demo User"
git -C "$DEMO_REPO" config user.email "demo@example.com"
printf "*.log\n" > "$DEMO_REPO/.gitignore"
cat <<'EOF' > "$DEMO_REPO/src/auth.rs"
pub struct UserClaims {
    pub sub: String,
    pub role: String,
}
EOF
cat <<'EOF' > "$DEMO_REPO/src/main.rs"
mod auth;

fn main() {
    let _ = auth::UserClaims {
        sub: "u_1".to_string(),
        role: "member".to_string(),
    };
}
EOF
git -C "$DEMO_REPO" add -A
git -C "$DEMO_REPO" commit -q -m "initial demo commit"

HEAD_BEFORE="$(git -C "$DEMO_REPO" rev-parse HEAD)"
REFS_BEFORE="$(git -C "$DEMO_REPO" for-each-ref)"
STASH_BEFORE="$(git -C "$DEMO_REPO" stash list)"

echo "==> 2. Registering project & creating tasks"
PROJECT_JSON="$(rt init "$DEMO_REPO" --name "relaytrace-demo" --json)"
PROJECT_ID="$(printf '%s' "$PROJECT_JSON" | jq -r '.id')"

TASK1_ID="$(rt task create --project "$DEMO_REPO" --title "Auth Schema" --goal "Define core UserClaims model" --agent "antigravity" --json | jq -r '.id')"
rt task update "$TASK1_ID" --status done --progress 100 >/dev/null

TASK2_ID="$(rt task create --project "$DEMO_REPO" --title "JWT Middleware" --goal "Validate bearer tokens and attach claims" --agent "antigravity" --json | jq -r '.id')"
rt task update "$TASK2_ID" --status in_progress --progress 60 >/dev/null

echo "==> 3. Capturing before snapshot, editing files & running runner-verified check"
BEFORE_SNAP_ID="$(rt snapshot "$DEMO_REPO" --task "$TASK2_ID" -m "before jwt middleware" --json | jq -r '.id')"

cat <<'EOF' > "$DEMO_REPO/src/jwt.rs"
use crate::auth::UserClaims;

pub fn verify_bearer(token: &str) -> Result<UserClaims, &'static str> {
    if !token.starts_with("Bearer ") {
        return Err("missing bearer prefix");
    }
    Ok(UserClaims {
        sub: "demo-user".to_string(),
        role: "admin".to_string(),
    })
}
EOF
cat <<'EOF' > "$DEMO_REPO/src/main.rs"
mod auth;
mod jwt;

fn main() {
    let _ = jwt::verify_bearer("Bearer demo");
}
EOF

VERIFY_JSON="$(rt verify "$DEMO_REPO" --task "$TASK2_ID" --json -- git status --short)"
VERIFY_TIER="$(printf '%s' "$VERIFY_JSON" | jq -r '.trust_tier')"
echo "    verification recorded: trust_tier=$VERIFY_TIER (git status --short)"

echo "==> 4. Starting ephemeral relaytrace daemon for hooks, MCP handoff & pending review"
PORT="$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1]); s.close()')"
BASE_URL="http://127.0.0.1:$PORT"

"$RELAYTRACE_BIN" --home "$DEMO_HOME" serve --host 127.0.0.1 --port "$PORT" >"$SERVER_LOG" 2>&1 &
SERVER_PID="$!"

HEALTH_OK=0
for _ in $(seq 1 50); do
  if curl -fsS "$BASE_URL/health" >/dev/null 2>&1; then
    HEALTH_OK=1
    break
  fi
  sleep 0.1
done
if [[ "$HEALTH_OK" -ne 1 ]]; then
  echo "error: relaytrace serve failed to become healthy" >&2
  cat "$SERVER_LOG" >&2 || true
  exit 1
fi

PROMPT_EVENT_ID="$(curl -fsS -X POST "$BASE_URL/hooks/prompt" \
  -H "Content-Type: application/json" \
  -d "$(jq -nc --arg p "$DEMO_REPO" '{project_path:$p, agent_id:"antigravity-hook", content:"Add JWT bearer validation linked to Auth Schema"}')" \
  | jq -r '.id')"

curl -fsS -X POST "$BASE_URL/hooks/error" \
  -H "Content-Type: application/json" \
  -d "$(jq -nc --arg p "$DEMO_REPO" '{project_path:$p, agent_id:"antigravity-hook", content:"error[E0433]: unresolved import crate::auth::UserClaims"}')" \
  >/dev/null

HANDOFF_PAYLOAD="$(jq -nc \
  --arg p "$DEMO_REPO" \
  --arg t "$TASK2_ID" \
  --arg b "$BEFORE_SNAP_ID" \
  '{
    jsonrpc: "2.0",
    id: 1,
    method: "tools/call",
    params: {
      name: "submit_handoff",
      arguments: {
        project_path: $p,
        task_id: $t,
        from_agent: "antigravity",
        before_snapshot_id: $b,
        progress_pct: 60,
        summary: "Added src/jwt.rs bearer prefix check and wired it into src/main.rs.",
        decisions: ["Keep auth parsing pure before adding signature verification"],
        open_questions: ["Should expired tokens return 401 with WWW-Authenticate?"],
        proposed_next_step: "Verify HMAC signature and expiry claims with unit tests.",
        expected_files: ["src/jwt.rs", "tests/jwt_tests.rs"],
        evidence: [
          {
            command: "cargo check (agent claim)",
            exit_code: 0,
            output_excerpt: "Finished dev profile (self-reported demo note)"
          }
        ]
      }
    }
  }')"

HANDOFF_ID="$(curl -fsS -X POST "$BASE_URL/mcp" \
  -H "Content-Type: application/json" \
  -H "Accept: application/json, text/event-stream" \
  -d "$HANDOFF_PAYLOAD" \
  | jq -r '.result.structuredContent.handoff.id')"

for link_args in \
  "$(jq -nc --arg p "$DEMO_REPO" --arg e "$PROMPT_EVENT_ID" --arg t "$TASK1_ID" '{project_path:$p, from_type:"event", from_id:$e, to_type:"task", to_id:$t, relation:"changed_scope"}')" \
  "$(jq -nc --arg p "$DEMO_REPO" --arg e "$PROMPT_EVENT_ID" --arg t "$TASK2_ID" '{project_path:$p, from_type:"event", from_id:$e, to_type:"task", to_id:$t, relation:"spawned"}')"; do
  curl -fsS -X POST "$BASE_URL/mcp" \
    -H "Content-Type: application/json" \
    -H "Accept: application/json, text/event-stream" \
    -d "$(jq -nc --argjson a "$link_args" '{jsonrpc:"2.0", id:2, method:"tools/call", params:{name:"link_nodes", arguments:$a}}')" \
    >/dev/null
done

curl -fsS -X POST "$BASE_URL/api/handoffs/$HANDOFF_ID/reviews" \
  -H "Content-Type: application/json" \
  -d "$(jq -nc '{
    reviewer_agent: "claude-web",
    feedback: "Good prefix guard, but verify_bearer currently trusts any Bearer string and hardcodes admin role.",
    proposed_instructions: "Parse and verify JWT signature + exp claim, return lowest-privilege role on decode, and add unit tests for missing/expired/invalid tokens.",
    expected_outcome: "Invalid or expired tokens return typed auth errors; tests verify rejection paths.",
    expected_files: ["src/jwt.rs", "tests/jwt_tests.rs"],
    risk_notes: "Do not hardcode signing secrets or default to admin privileges."
  }')" \
  >/dev/null

cleanup
SERVER_PID=""
rm -f "$SERVER_LOG"

echo "==> 5. Project Overview Mermaid Graph"
rt graph "$DEMO_REPO"

echo "==> 6. Verifying user .git repository stayed untouched"
HEAD_AFTER="$(git -C "$DEMO_REPO" rev-parse HEAD)"
REFS_AFTER="$(git -C "$DEMO_REPO" for-each-ref)"
STASH_AFTER="$(git -C "$DEMO_REPO" stash list)"

if [[ "$HEAD_BEFORE" != "$HEAD_AFTER" || "$REFS_BEFORE" != "$REFS_AFTER" || "$STASH_BEFORE" != "$STASH_AFTER" ]]; then
  echo "error: user .git repository was unexpectedly modified!" >&2
  exit 1
fi
echo "    PASS: HEAD, refs, and stash list are 100% identical."

TRAJ_FILE="$DEMO_HOME/trajectories.jsonl"
echo "==> 7. Exporting trajectories.jsonl"
rt export "$DEMO_REPO" --out "$TRAJ_FILE"

echo ""
echo "==================================================================="
echo "RelayTrace Demo Complete"
echo "  project id:   $PROJECT_ID"
echo "  home dir:     $DEMO_HOME"
echo "  demo repo:    $DEMO_REPO"
echo "  trajectories: $TRAJ_FILE"
echo ""
echo "Inspect in CLI:"
echo "  relaytrace --home \"$DEMO_HOME\" status \"$DEMO_REPO\""
echo "  relaytrace --home \"$DEMO_HOME\" review list --project \"$DEMO_REPO\""
echo "  relaytrace --home \"$DEMO_HOME\" graph \"$DEMO_REPO\" --task \"$TASK2_ID\""
echo ""
echo "Inspect in Desktop UI:"
echo "  (cd apps/desktop && RELAYTRACE_HOME=\"$DEMO_HOME\" npm run tauri:dev)"
echo "  # Low-GPU / Wayland:"
echo "  (cd apps/desktop && RELAYTRACE_HOME=\"$DEMO_HOME\" npm run tauri:dev:lowgpu)"
echo "==================================================================="
