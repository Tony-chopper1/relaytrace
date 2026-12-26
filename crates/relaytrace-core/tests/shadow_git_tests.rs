use std::path::{Path, PathBuf};
use std::process::Command;

use relaytrace_core::{
    BridgeService, CoreError, Database, DiffOptions, FileChangeStatus, RelayTraceConfig, shadow_git,
};
use uuid::Uuid;

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(label: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("relaytrace-shadow-{label}-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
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

async fn setup_service(home_dir: &Path) -> BridgeService {
    let config = RelayTraceConfig::from_home(home_dir.to_path_buf());
    let db = Database::open(&config.db_path).await.expect("open db");
    BridgeService::new(db, config)
}

#[tokio::test]
async fn test_real_git_repo_completely_untouched() {
    let temp = TempDirGuard::new("real-repo");
    let home_dir = temp.path.join("relaytrace-home");
    let repo_dir = temp.path.join("user-repo");
    std::fs::create_dir_all(&repo_dir).expect("create repo dir");

    run_user_git(&repo_dir, &["init"]);
    std::fs::write(repo_dir.join("tracked.txt"), "line 1\n").expect("write tracked.txt");
    std::fs::write(repo_dir.join(".gitignore"), "*.log\n").expect("write .gitignore");
    run_user_git(&repo_dir, &["add", "tracked.txt", ".gitignore"]);
    run_user_git(&repo_dir, &["commit", "-m", "initial commit"]);

    // Uncommitted edit, untracked file, and ignored file.
    std::fs::write(repo_dir.join("tracked.txt"), "line 1\nline 2\n").expect("edit tracked.txt");
    std::fs::write(repo_dir.join("notes.md"), "draft notes\n").expect("write notes.md");
    std::fs::write(repo_dir.join("debug.log"), "secret log\n").expect("write debug.log");

    let head_before = run_user_git(&repo_dir, &["rev-parse", "HEAD"]);
    let status_before = run_user_git(&repo_dir, &["status", "--porcelain"]);
    let stash_before = run_user_git(&repo_dir, &["stash", "list"]);
    let refs_before = run_user_git(&repo_dir, &["for-each-ref"]);

    let service = setup_service(&home_dir).await;
    let project = service
        .init_project(&repo_dir, None)
        .await
        .expect("init project");
    let project_again = service
        .init_project(&repo_dir, Some("ignored-rename".to_string()))
        .await
        .expect("idempotent init project");
    assert_eq!(project.id, project_again.id);
    assert_eq!(
        PathBuf::from(&project.shadow_repo_path),
        service.config().shadow_repo_path_for(&project.id)
    );

    let snap1 = service
        .take_snapshot(&project.id, None, "snapshot 1")
        .await
        .expect("capture snap1");
    assert_eq!(snap1.parent_snapshot_id, None);
    assert_eq!(
        snap1.ref_name,
        format!("refs/relaytrace/snapshots/{}", snap1.id)
    );
    assert!(snap1.files_changed.contains(&"tracked.txt".to_string()));
    assert!(snap1.files_changed.contains(&"notes.md".to_string()));
    assert!(!snap1.files_changed.contains(&"debug.log".to_string()));

    // Snapshot 1 must not alter working tree status or user git metadata.
    assert_eq!(
        run_user_git(&repo_dir, &["status", "--porcelain"]),
        status_before
    );

    // Edit tracked.txt and delete notes.md before snapshot 2.
    std::fs::write(
        repo_dir.join("tracked.txt"),
        "line 1\nline 2 modified\nline 3\n",
    )
    .expect("second edit");
    std::fs::remove_file(repo_dir.join("notes.md")).expect("delete notes.md");

    let snap2 = service
        .take_snapshot(&project.id, None, "snapshot 2")
        .await
        .expect("capture snap2");
    assert_eq!(snap2.parent_snapshot_id.as_deref(), Some(snap1.id.as_str()));

    let head_after = run_user_git(&repo_dir, &["rev-parse", "HEAD"]);
    let stash_after = run_user_git(&repo_dir, &["stash", "list"]);
    let refs_after = run_user_git(&repo_dir, &["for-each-ref"]);
    assert_eq!(head_after, head_before);
    assert_eq!(stash_after, stash_before);
    assert_eq!(refs_after, refs_before);
    assert!(!refs_after.contains("relaytrace"));

    let diff = service
        .diff_snapshots(
            &project.id,
            Some(&snap1.id),
            &snap2.id,
            &DiffOptions::default(),
        )
        .await
        .expect("diff snap1..snap2");
    assert_eq!(diff.from_sha, snap1.commit_sha);
    assert_eq!(diff.to_sha, snap2.commit_sha);
    assert!(!diff.truncated);

    let modified = diff
        .files_changed
        .iter()
        .find(|c| c.path == "tracked.txt")
        .expect("tracked.txt change");
    assert_eq!(modified.status, FileChangeStatus::Modified);

    let deleted = diff
        .files_changed
        .iter()
        .find(|c| c.path == "notes.md")
        .expect("notes.md change");
    assert_eq!(deleted.status, FileChangeStatus::Deleted);

    assert!(diff.unified_diff.contains("-line 2"));
    assert!(diff.unified_diff.contains("+line 2 modified"));
    assert!(diff.unified_diff.contains("-draft notes"));
    assert!(!diff.diff_stat.is_empty());

    let shadow_repo = Path::new(&project.shadow_repo_path);
    assert!(
        shadow_git::verify_ref_exists(shadow_repo, &snap1.ref_name)
            .await
            .expect("verify snap1 ref")
    );
    assert!(
        shadow_git::verify_ref_exists(shadow_repo, &snap2.ref_name)
            .await
            .expect("verify snap2 ref")
    );
    assert!(
        shadow_git::verify_ref_exists(shadow_repo, "refs/relaytrace/latest")
            .await
            .expect("verify latest ref")
    );
}

#[tokio::test]
async fn test_non_git_folder_supported() {
    let temp = TempDirGuard::new("non-git");
    let home_dir = temp.path.join("relaytrace-home");
    let folder = temp.path.join("plain folder");
    std::fs::create_dir_all(folder.join(".relaytrace")).expect("create .relaytrace dir");
    std::fs::write(folder.join("hello world.txt"), "plain text\n").expect("write spaced file");
    std::fs::write(folder.join(".relaytrace/state.db"), "internal\n").expect("write internal file");
    std::fs::write(folder.join("temp.db-wal"), "wal\n").expect("write wal file");
    std::fs::write(folder.join("temp.db-shm"), "shm\n").expect("write shm file");

    let service = setup_service(&home_dir).await;
    let project = service
        .init_project(&folder, None)
        .await
        .expect("init plain folder project");
    assert_eq!(project.name, "plain folder");

    let snap = service
        .take_snapshot(&project.id, None, "initial plain snapshot")
        .await
        .expect("take snapshot on plain folder");

    assert!(!folder.join(".git").exists());
    assert!(snap.files_changed.contains(&"hello world.txt".to_string()));
    assert!(
        !snap
            .files_changed
            .iter()
            .any(|path| path.contains(".relaytrace")
                || path.ends_with(".db-wal")
                || path.ends_with(".db-shm"))
    );

    let shadow_repo = Path::new(&project.shadow_repo_path);
    assert!(
        shadow_git::verify_ref_exists(shadow_repo, &snap.ref_name)
            .await
            .expect("verify ref exists")
    );
    assert!(
        !shadow_git::verify_ref_exists(shadow_repo, "refs/relaytrace/snapshots/does-not-exist")
            .await
            .expect("verify missing ref returns false")
    );
}

#[tokio::test]
async fn test_diff_truncation_utf8_safe() {
    let temp = TempDirGuard::new("utf8-trunc");
    let home_dir = temp.path.join("relaytrace-home");
    let folder = temp.path.join("unicode-proj");
    std::fs::create_dir_all(&folder).expect("create unicode dir");

    let sample = "🚀✨ ರಿಲೇಟ್ರೇಸ್ 中文テスト ".repeat(20);
    std::fs::write(folder.join("unicode.txt"), format!("{sample}\n")).expect("write unicode.txt");

    let service = setup_service(&home_dir).await;
    let project = service
        .init_project(&folder, None)
        .await
        .expect("init unicode project");
    let snap = service
        .take_snapshot(&project.id, None, "unicode snapshot")
        .await
        .expect("capture unicode snapshot");

    let max_bytes = 120;
    let diff = service
        .diff_snapshots(
            &project.id,
            None,
            &snap.id,
            &DiffOptions {
                max_bytes,
                path_filters: Vec::new(),
            },
        )
        .await
        .expect("diff unicode snapshot");

    assert!(diff.truncated);
    assert!(diff.total_bytes > max_bytes);

    let marker_prefix = "\n... [diff truncated at ";
    let (prefix, marker_rest) = diff
        .unified_diff
        .split_once(marker_prefix)
        .expect("truncation marker present");
    assert!(prefix.len() <= max_bytes);
    assert!(std::str::from_utf8(prefix.as_bytes()).is_ok());
    assert_eq!(
        marker_rest,
        format!("{} of {} bytes]", prefix.len(), diff.total_bytes)
    );
}

#[tokio::test]
async fn test_empty_and_unchanged_snapshot() {
    let temp = TempDirGuard::new("empty-unchanged");
    let home_dir = temp.path.join("relaytrace-home");
    let folder = temp.path.join("empty-proj");
    std::fs::create_dir_all(&folder).expect("create empty dir");

    let service = setup_service(&home_dir).await;
    let project = service
        .init_project(&folder, None)
        .await
        .expect("init empty project");

    let snap1 = service
        .take_snapshot(&project.id, None, "first empty snapshot")
        .await
        .expect("capture snap1");
    let snap2 = service
        .take_snapshot(&project.id, None, "second unchanged snapshot")
        .await
        .expect("capture snap2");

    assert_ne!(snap1.id, snap2.id);
    assert!(snap1.files_changed.is_empty());
    assert!(snap2.files_changed.is_empty());
    assert_eq!(snap2.parent_snapshot_id.as_deref(), Some(snap1.id.as_str()));

    let shadow_repo = Path::new(&project.shadow_repo_path);
    assert!(
        shadow_git::verify_ref_exists(shadow_repo, &snap1.ref_name)
            .await
            .expect("verify snap1 ref")
    );
    assert!(
        shadow_git::verify_ref_exists(shadow_repo, &snap2.ref_name)
            .await
            .expect("verify snap2 ref")
    );
}

#[tokio::test]
async fn test_temp_index_cleaned_up() {
    let temp = TempDirGuard::new("tmp-index");
    let home_dir = temp.path.join("relaytrace-home");
    let folder = temp.path.join("index-proj");
    std::fs::create_dir_all(&folder).expect("create project dir");
    std::fs::write(folder.join("a.txt"), "hello\n").expect("write a.txt");

    let service = setup_service(&home_dir).await;
    let project = service
        .init_project(&folder, None)
        .await
        .expect("init project");
    let shadow_repo = Path::new(&project.shadow_repo_path);

    let _ = service
        .take_snapshot(&project.id, None, "clean snapshot")
        .await
        .expect("capture snapshot");

    // Force a failure inside commit-tree after `git add -A` wrote the temp index.
    let err = shadow_git::capture_snapshot(
        &folder,
        shadow_repo,
        "failing-snap",
        Some("0000000000000000000000000000000000000000"),
        "should fail",
    )
    .await
    .expect_err("bogus parent sha must fail");
    assert!(
        matches!(err, CoreError::Git(_)),
        "expected CoreError::Git(_), got {err:?}"
    );

    let leftovers: Vec<String> = std::fs::read_dir(shadow_repo)
        .expect("read shadow repo dir")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("tmp-index-"))
        .collect();
    assert!(
        leftovers.is_empty(),
        "expected zero tmp-index-* files, found {leftovers:?}"
    );
}
