use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;
use uuid::Uuid;

const BIN: &str = env!("CARGO_BIN_EXE_relaytrace");

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!("relaytrace-cli-{label}-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn run_cli(home: &Path, args: &[&str]) -> Output {
    Command::new(BIN)
        .arg("--home")
        .arg(home)
        .args(args)
        .output()
        .expect("spawn relaytrace binary")
}

fn run_cli_json(home: &Path, args: &[&str]) -> Value {
    let output = run_cli(home, args);
    assert!(
        output.status.success(),
        "relaytrace {:?} failed (status {:?}):\nstdout: {}\nstderr: {}",
        args,
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    serde_json::from_slice(&output.stdout).expect("parse cli json stdout")
}

fn run_user_git(repo: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(repo)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .args([
            "-c",
            "user.name=Test User",
            "-c",
            "user.email=test@example.com",
        ])
        .args(args)
        .output()
        .expect("spawn user git");
    assert!(
        output.status.success(),
        "user git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("user git utf8 stdout")
}

#[test]
fn test_cli_doctor_and_init_json() {
    let temp = TempDirGuard::new("doctor-init");
    let home = temp.path.join("home");
    let repo = temp.path.join("sample-repo");
    std::fs::create_dir_all(&repo).expect("create repo dir");

    let doctor = run_cli_json(&home, &["doctor", "--json"]);
    assert_eq!(doctor["status"], "ok");
    assert!(
        doctor["git_version"]
            .as_str()
            .expect("git_version string")
            .contains("git version")
    );
    assert_eq!(
        PathBuf::from(doctor["home_dir"].as_str().expect("home_dir")),
        home
    );
    assert!(PathBuf::from(doctor["db_path"].as_str().expect("db_path")).is_file());

    let repo_arg = repo.to_string_lossy().into_owned();
    let project = run_cli_json(&home, &["init", &repo_arg, "--json"]);
    assert_eq!(project["name"], "sample-repo");
    let shadow_repo = PathBuf::from(project["shadow_repo_path"].as_str().expect("shadow path"));
    assert!(shadow_repo.is_dir());
    assert!(shadow_repo.join("HEAD").is_file());
}

#[test]
fn test_cli_snapshot_and_auto_parent_diff() {
    let temp = TempDirGuard::new("snap-diff");
    let home = temp.path.join("home");
    let repo = temp.path.join("user-git-repo");
    std::fs::create_dir_all(&repo).expect("create repo dir");

    run_user_git(&repo, &["init"]);
    std::fs::write(repo.join("README.md"), "# demo\n").expect("write README");
    run_user_git(&repo, &["add", "README.md"]);
    run_user_git(&repo, &["commit", "-m", "initial commit"]);

    let head_before = run_user_git(&repo, &["rev-parse", "HEAD"]);
    let refs_before = run_user_git(&repo, &["for-each-ref"]);

    let repo_arg = repo.to_string_lossy().into_owned();
    let _ = run_cli_json(&home, &["init", &repo_arg, "--json"]);

    std::fs::write(repo.join("feature.txt"), "first version\n").expect("write feature v1");
    let snap1 = run_cli_json(&home, &["snapshot", &repo_arg, "-m", "snap one", "--json"]);
    let snap1_sha = snap1["commit_sha"].as_str().expect("snap1 commit_sha");

    std::fs::write(repo.join("feature.txt"), "first version\nsecond edit\n")
        .expect("write feature v2");
    let snap2 = run_cli_json(&home, &["snapshot", &repo_arg, "-m", "snap two", "--json"]);
    let snap2_id = snap2["id"].as_str().expect("snap2 id");
    let snap2_sha = snap2["commit_sha"].as_str().expect("snap2 commit_sha");
    assert_eq!(snap2["parent_snapshot_id"], snap1["id"]);

    let diff = run_cli_json(&home, &["diff", snap2_id, "--project", &repo_arg, "--json"]);
    assert_eq!(diff["from_sha"], snap1_sha);
    assert_eq!(diff["to_sha"], snap2_sha);
    assert_eq!(diff["truncated"], false);
    let unified = diff["unified_diff"].as_str().expect("unified_diff string");
    assert!(unified.contains("+second edit"));

    let head_after = run_user_git(&repo, &["rev-parse", "HEAD"]);
    let refs_after = run_user_git(&repo, &["for-each-ref"]);
    assert_eq!(head_after, head_before);
    assert_eq!(refs_after, refs_before);
}

#[test]
fn test_cli_task_and_status_lifecycle() {
    let temp = TempDirGuard::new("task-status");
    let home = temp.path.join("home");
    let repo = temp.path.join("project-dir");
    std::fs::create_dir_all(&repo).expect("create project dir");
    let repo_arg = repo.to_string_lossy().into_owned();

    let _ = run_cli_json(&home, &["init", &repo_arg, "--json"]);

    let created = run_cli_json(
        &home,
        &[
            "task",
            "create",
            "--title",
            "Build CLI",
            "--goal",
            "Expose relaytrace commands",
            "--project",
            &repo_arg,
            "--json",
        ],
    );
    let task_id = created["id"].as_str().expect("task id");
    assert_eq!(created["status"], "open");
    assert_eq!(created["progress_pct"], 0);
    assert_eq!(created["created_by_agent"], "human");

    let updated = run_cli_json(
        &home,
        &[
            "task",
            "update",
            task_id,
            "--status",
            "in_progress",
            "--progress",
            "50",
            "--json",
        ],
    );
    assert_eq!(updated["status"], "in_progress");
    assert_eq!(updated["progress_pct"], 50);

    let list = run_cli_json(&home, &["task", "list", "--project", &repo_arg, "--json"]);
    let items = list.as_array().expect("task list array");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], task_id);
    assert_eq!(items[0]["status"], "in_progress");
    assert_eq!(items[0]["progress_pct"], 50);
    assert_eq!(items[0]["metrics"]["prompt_count"], 0);
    assert_eq!(items[0]["metrics"]["error_count"], 0);

    let status = run_cli_json(&home, &["status", &repo_arg, "--json"]);
    assert_eq!(status["project"]["name"], "project-dir");
    assert!(status["latest_snapshot"].is_null());
    assert_eq!(status["task_counts"]["total"], 1);
    assert_eq!(status["task_counts"]["in_progress"], 1);
    assert_eq!(status["task_counts"]["open"], 0);
    assert_eq!(status["pending_review_count"], 0);
}

#[test]
fn test_cli_uninitialized_project_fails_cleanly() {
    let temp = TempDirGuard::new("uninit");
    let home = temp.path.join("home");
    let unregistered = temp.path.join("not-initialized");
    std::fs::create_dir_all(&unregistered).expect("create unregistered dir");
    let path_arg = unregistered.to_string_lossy().into_owned();

    let output = run_cli(&home, &["status", &path_arg]);
    assert!(!output.status.success(), "expected non-zero exit status");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("init"),
        "expected stderr to mention `init`, got: {stderr}"
    );
    assert!(
        !stderr.contains("panicked at"),
        "unexpected panic in stderr: {stderr}"
    );
}

#[test]
fn test_cli_graph_mermaid_and_json() {
    let temp = TempDirGuard::new("graph");
    let home = temp.path.join("home");
    let repo = temp.path.join("graph-proj");
    std::fs::create_dir_all(&repo).expect("create project dir");
    let repo_arg = repo.to_string_lossy().into_owned();

    let project = run_cli_json(&home, &["init", &repo_arg, "--json"]);
    let _ = run_cli_json(
        &home,
        &[
            "task",
            "create",
            "--title",
            "Render graph",
            "--goal",
            "Emit Mermaid diagram from CLI",
            "--project",
            &repo_arg,
            "--json",
        ],
    );

    let mermaid_output = run_cli(&home, &["graph", &repo_arg]);
    assert!(
        mermaid_output.status.success(),
        "relaytrace graph failed: {}",
        String::from_utf8_lossy(&mermaid_output.stderr)
    );
    let mermaid = String::from_utf8(mermaid_output.stdout).expect("utf8 mermaid stdout");
    assert!(mermaid.starts_with("graph TD"));
    assert!(mermaid.contains("Render graph"));

    let graph_json = run_cli_json(&home, &["graph", &repo_arg, "--json"]);
    assert_eq!(graph_json["summary"]["project_id"], project["id"]);
    assert_eq!(graph_json["summary"]["total_tasks"], 1);
    assert!(
        graph_json["mermaid"]
            .as_str()
            .expect("mermaid json field")
            .starts_with("graph TD")
    );
}

#[test]
fn test_cli_verify_export_and_setup() {
    let temp = TempDirGuard::new("verify-export-setup");
    let home = temp.path.join("home");
    let repo = temp.path.join("cli-loop-proj");
    std::fs::create_dir_all(&repo).expect("create project dir");
    let repo_arg = repo.to_string_lossy().into_owned();

    let _ = run_cli_json(&home, &["init", &repo_arg, "--json"]);
    let task = run_cli_json(
        &home,
        &[
            "task",
            "create",
            "--title",
            "CLI verify",
            "--goal",
            "Run verification command",
            "--project",
            &repo_arg,
            "--json",
        ],
    );
    let task_id = task["id"].as_str().expect("task id");
    let _ = run_cli_json(
        &home,
        &[
            "task",
            "update",
            task_id,
            "--status",
            "in_progress",
            "--progress",
            "30",
            "--json",
        ],
    );

    let pass = run_cli_json(
        &home,
        &["verify", &repo_arg, "--json", "--", "git", "--version"],
    );
    assert_eq!(pass["trust_tier"], "runner_verified");
    assert_eq!(pass["exit_code"], 0);
    assert_eq!(pass["task_id"], task_id);

    let fail_output = run_cli(
        &home,
        &[
            "verify",
            &repo_arg,
            "--json",
            "--",
            "git",
            "rev-parse",
            "--verify",
            "does-not-exist-xyz",
        ],
    );
    assert!(!fail_output.status.success());
    let fail_json: Value =
        serde_json::from_slice(&fail_output.stdout).expect("parse failed verify json");
    assert_eq!(fail_json["trust_tier"], "runner_verified");
    assert_ne!(fail_json["exit_code"], 0);

    let export_out = run_cli(&home, &["export", &repo_arg, "--only-decided"]);
    assert!(
        export_out.status.success(),
        "export failed: {}",
        String::from_utf8_lossy(&export_out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&export_out.stdout).trim(), "");

    let setup_out = run_cli(&home, &["setup", "--client", "antigravity"]);
    assert!(setup_out.status.success());
    let setup_text = String::from_utf8_lossy(&setup_out.stdout);
    assert!(setup_text.contains("mcpServers"));
    assert!(setup_text.contains("relaytrace"));
}
