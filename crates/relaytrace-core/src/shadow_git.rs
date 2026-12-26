use std::path::{Path, PathBuf};
use std::process::Output;

use serde::{Deserialize, Serialize};
use tokio::process::Command;
use uuid::Uuid;

use crate::error::CoreError;

/// Git's canonical empty tree SHA-1, used as the baseline for initial snapshots.
pub const EMPTY_TREE_SHA: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

const LATEST_REF_NAME: &str = "refs/relaytrace/latest";
const SNAPSHOT_REF_PREFIX: &str = "refs/relaytrace/snapshots";
const EXCLUDE_PATTERNS: &[&str] = &[".relaytrace/", "*.db-wal", "*.db-shm"];

const GIT_AUTHOR_NAME: &str = "relaytrace";
const GIT_AUTHOR_EMAIL: &str = "relaytrace@local";

/// Kind of change reported for a path between two shadow commits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileChangeStatus {
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
    Unknown,
}

/// Structured entry parsed from `git diff --name-status -M`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileChange {
    pub status: FileChangeStatus,
    pub path: String,
    pub old_path: Option<String>,
}

/// Output produced by capturing a working tree into a bare shadow repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotCapture {
    pub commit_sha: String,
    pub ref_name: String,
    pub files_changed: Vec<FileChange>,
    pub diff_stat: String,
}

/// Options controlling diff extraction and truncation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffOptions {
    pub max_bytes: usize,
    pub path_filters: Vec<String>,
}

impl Default for DiffOptions {
    fn default() -> Self {
        Self {
            max_bytes: 65_536,
            path_filters: Vec::new(),
        }
    }
}

/// Structured diff between two shadow commits (or from the empty tree).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffResult {
    pub from_sha: String,
    pub to_sha: String,
    pub files_changed: Vec<FileChange>,
    pub diff_stat: String,
    pub unified_diff: String,
    pub truncated: bool,
    pub total_bytes: usize,
}

struct TempIndexGuard {
    path: PathBuf,
}

impl TempIndexGuard {
    fn new(shadow_repo: &Path) -> Self {
        Self {
            path: shadow_repo.join(format!("tmp-index-{}", Uuid::new_v4())),
        }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempIndexGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
        let mut lock_path = self.path.as_os_str().to_os_string();
        lock_path.push(".lock");
        let _ = std::fs::remove_file(PathBuf::from(lock_path));
    }
}

/// Initializes a bare shadow Git repository if needed and configures `info/exclude`.
pub async fn init_shadow_repo(shadow_repo_path: &Path) -> Result<(), CoreError> {
    if shadow_repo_path.exists() && !shadow_repo_path.is_dir() {
        return Err(CoreError::InvalidState(format!(
            "shadow repo path is not a directory: {}",
            shadow_repo_path.display()
        )));
    }

    let absolute_repo = std::path::absolute(shadow_repo_path)?;
    if !is_initialized_bare_repo(&absolute_repo) {
        if let Some(parent) = absolute_repo.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }

        let mut cmd = git_command();
        cmd.arg("init").arg("--bare").arg(&absolute_repo);
        let _ = run_git_checked(cmd, "init --bare").await?;
    }

    ensure_info_exclude(&absolute_repo)?;
    tracing::debug!(path = %absolute_repo.display(), "initialized shadow git repo");
    Ok(())
}

/// Captures the current working tree (tracked + untracked, honoring ignore rules) into `shadow_repo`
/// without touching `<work_tree>/.git` or any working tree file.
pub async fn capture_snapshot(
    work_tree: &Path,
    shadow_repo: &Path,
    snapshot_id: &str,
    parent_sha: Option<&str>,
    message: &str,
) -> Result<SnapshotCapture, CoreError> {
    if snapshot_id.trim().is_empty() {
        return Err(CoreError::InvalidState(
            "snapshot_id must not be empty".to_string(),
        ));
    }

    let work_tree = canonicalize_existing_dir(work_tree, "work tree")?;
    let shadow_repo = canonicalize_existing_dir(shadow_repo, "shadow repo")?;
    let temp_index = TempIndexGuard::new(&shadow_repo);

    // Stage into an isolated index file so user indexes and `.git/` are never touched.
    let mut add_cmd = git_command();
    add_cmd
        .current_dir(&work_tree)
        .env("GIT_DIR", &shadow_repo)
        .env("GIT_WORK_TREE", &work_tree)
        .env("GIT_INDEX_FILE", temp_index.path())
        .args(["add", "-A"]);
    let _ = run_git_checked(add_cmd, "add -A").await?;

    let mut write_tree_cmd = git_command();
    write_tree_cmd
        .env("GIT_DIR", &shadow_repo)
        .env("GIT_INDEX_FILE", temp_index.path())
        .arg("write-tree");
    let tree_output = run_git_checked(write_tree_cmd, "write-tree").await?;
    let tree_sha = String::from_utf8(tree_output.stdout)
        .map_err(|err| CoreError::Git(format!("git write-tree returned non-UTF-8 output: {err}")))?
        .trim()
        .to_string();

    let mut commit_cmd = git_command();
    commit_cmd
        .env("GIT_DIR", &shadow_repo)
        .env("GIT_AUTHOR_NAME", GIT_AUTHOR_NAME)
        .env("GIT_AUTHOR_EMAIL", GIT_AUTHOR_EMAIL)
        .env("GIT_COMMITTER_NAME", GIT_AUTHOR_NAME)
        .env("GIT_COMMITTER_EMAIL", GIT_AUTHOR_EMAIL)
        .arg("commit-tree")
        .arg(&tree_sha);
    if let Some(parent) = parent_sha {
        commit_cmd.arg("-p").arg(parent);
    }
    commit_cmd.arg("-m").arg(message);
    let commit_output = run_git_checked(commit_cmd, "commit-tree").await?;
    let commit_sha = String::from_utf8(commit_output.stdout)
        .map_err(|err| CoreError::Git(format!("git commit-tree returned non-UTF-8 output: {err}")))?
        .trim()
        .to_string();

    let ref_name = format!("{SNAPSHOT_REF_PREFIX}/{snapshot_id}");
    update_ref(&shadow_repo, &ref_name, &commit_sha).await?;
    update_ref(&shadow_repo, LATEST_REF_NAME, &commit_sha).await?;

    let from_sha = parent_sha.unwrap_or(EMPTY_TREE_SHA);
    let files_changed = collect_name_status(&shadow_repo, from_sha, &commit_sha, &[]).await?;
    let diff_stat = collect_diff_stat(&shadow_repo, from_sha, &commit_sha, &[]).await?;

    tracing::debug!(
        snapshot_id,
        commit_sha,
        ref_name,
        changed_count = files_changed.len(),
        "captured shadow git snapshot"
    );

    Ok(SnapshotCapture {
        commit_sha,
        ref_name,
        files_changed,
        diff_stat,
    })
}

/// Computes changed files, stat summary, and optionally truncated unified diff between two commits.
pub async fn diff_between(
    shadow_repo: &Path,
    from_sha: Option<&str>,
    to_sha: &str,
    options: &DiffOptions,
) -> Result<DiffResult, CoreError> {
    let shadow_repo = canonicalize_existing_dir(shadow_repo, "shadow repo")?;
    let from = from_sha.unwrap_or(EMPTY_TREE_SHA);
    let filters = options.path_filters.as_slice();

    let files_changed = collect_name_status(&shadow_repo, from, to_sha, filters).await?;
    let diff_stat = collect_diff_stat(&shadow_repo, from, to_sha, filters).await?;
    let raw_unified = collect_unified_diff(&shadow_repo, from, to_sha, filters).await?;
    let (unified_diff, truncated, total_bytes) = truncate_diff(raw_unified, options.max_bytes);

    Ok(DiffResult {
        from_sha: from.to_string(),
        to_sha: to_sha.to_string(),
        files_changed,
        diff_stat,
        unified_diff,
        truncated,
        total_bytes,
    })
}

/// Checks whether `ref_name` exists inside `shadow_repo`.
pub async fn verify_ref_exists(shadow_repo: &Path, ref_name: &str) -> Result<bool, CoreError> {
    let shadow_repo = canonicalize_existing_dir(shadow_repo, "shadow repo")?;
    let mut cmd = git_command();
    cmd.env("GIT_DIR", &shadow_repo)
        .args(["show-ref", "--verify", "--quiet"])
        .arg(ref_name);
    let output = run_git_output(cmd, "show-ref --verify --quiet").await?;
    match output.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(format_git_failure("show-ref --verify --quiet", &output)),
    }
}

fn is_initialized_bare_repo(repo_path: &Path) -> bool {
    repo_path.join("HEAD").is_file() && repo_path.join("objects").is_dir()
}

fn ensure_info_exclude(shadow_repo: &Path) -> Result<(), CoreError> {
    let info_dir = shadow_repo.join("info");
    std::fs::create_dir_all(&info_dir)?;
    let exclude_path = info_dir.join("exclude");

    let mut content = if exclude_path.exists() {
        std::fs::read_to_string(&exclude_path)?
    } else {
        String::new()
    };

    let existing_lines: Vec<String> = content
        .lines()
        .map(|line| line.trim().to_string())
        .collect();
    let missing: Vec<&str> = EXCLUDE_PATTERNS
        .iter()
        .copied()
        .filter(|pattern| !existing_lines.iter().any(|line| line == pattern))
        .collect();

    if missing.is_empty() {
        return Ok(());
    }

    if !content.is_empty() && !content.ends_with('\n') {
        content.push('\n');
    }
    for pattern in missing {
        content.push_str(pattern);
        content.push('\n');
    }
    std::fs::write(&exclude_path, content)?;
    Ok(())
}

fn canonicalize_existing_dir(path: &Path, label: &str) -> Result<PathBuf, CoreError> {
    let canonical = std::fs::canonicalize(path).map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            CoreError::NotFound(format!("{label} {}", path.display()))
        } else {
            CoreError::Io(err)
        }
    })?;
    if !canonical.is_dir() {
        return Err(CoreError::InvalidState(format!(
            "{label} is not a directory: {}",
            canonical.display()
        )));
    }
    Ok(canonical)
}

fn git_command() -> Command {
    let mut cmd = Command::new("git");
    cmd.env_clear();
    if let Some(path) = std::env::var_os("PATH") {
        cmd.env("PATH", path);
    }
    if let Some(tmpdir) = std::env::var_os("TMPDIR") {
        cmd.env("TMPDIR", tmpdir);
    }
    #[cfg(windows)]
    if let Some(system_root) = std::env::var_os("SystemRoot") {
        cmd.env("SystemRoot", system_root);
    }
    let null_dev = null_device();
    let hooks_config = format!("core.hooksPath={null_dev}");
    cmd.env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", null_dev)
        .env("GIT_ATTR_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C.UTF-8")
        .args([
            "-c",
            "core.autocrlf=false",
            "-c",
            "core.quotepath=false",
            "-c",
            "gc.auto=0",
            "-c",
            &hooks_config,
        ]);
    cmd
}

const fn null_device() -> &'static str {
    if cfg!(windows) { "NUL" } else { "/dev/null" }
}

async fn run_git_output(mut cmd: Command, op: &str) -> Result<Output, CoreError> {
    cmd.output()
        .await
        .map_err(|err| CoreError::Git(format!("failed to spawn git {op}: {err}")))
}

async fn run_git_checked(cmd: Command, op: &str) -> Result<Output, CoreError> {
    let output = run_git_output(cmd, op).await?;
    if !output.status.success() {
        return Err(format_git_failure(op, &output));
    }
    Ok(output)
}

fn format_git_failure(op: &str, output: &Output) -> CoreError {
    let status = output
        .status
        .code()
        .map_or_else(|| "signal".to_string(), |code| code.to_string());
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let detail = if stderr.is_empty() {
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    } else {
        stderr
    };
    CoreError::Git(format!("git {op} exited with status {status}: {detail}"))
}

async fn update_ref(shadow_repo: &Path, ref_name: &str, commit_sha: &str) -> Result<(), CoreError> {
    let mut cmd = git_command();
    cmd.env("GIT_DIR", shadow_repo)
        .args(["update-ref", ref_name, commit_sha]);
    let _ = run_git_checked(cmd, "update-ref").await?;
    Ok(())
}

async fn collect_name_status(
    shadow_repo: &Path,
    from_sha: &str,
    to_sha: &str,
    path_filters: &[String],
) -> Result<Vec<FileChange>, CoreError> {
    let mut cmd = git_command();
    cmd.env("GIT_DIR", shadow_repo)
        .args([
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--name-status",
            "-M",
            "-z",
        ])
        .arg(from_sha)
        .arg(to_sha);
    append_path_filters(&mut cmd, path_filters);
    let output = run_git_checked(cmd, "diff --name-status").await?;
    let raw = String::from_utf8_lossy(&output.stdout);
    parse_name_status_z(&raw)
}

async fn collect_diff_stat(
    shadow_repo: &Path,
    from_sha: &str,
    to_sha: &str,
    path_filters: &[String],
) -> Result<String, CoreError> {
    let mut cmd = git_command();
    cmd.env("GIT_DIR", shadow_repo)
        .args(["diff", "--no-color", "--no-ext-diff", "--stat"])
        .arg(from_sha)
        .arg(to_sha);
    append_path_filters(&mut cmd, path_filters);
    let output = run_git_checked(cmd, "diff --stat").await?;
    Ok(String::from_utf8_lossy(&output.stdout)
        .trim_end()
        .to_string())
}

async fn collect_unified_diff(
    shadow_repo: &Path,
    from_sha: &str,
    to_sha: &str,
    path_filters: &[String],
) -> Result<String, CoreError> {
    let mut cmd = git_command();
    cmd.env("GIT_DIR", shadow_repo)
        .args(["diff", "--no-color", "--no-ext-diff", "--no-textconv", "-M"])
        .arg(from_sha)
        .arg(to_sha);
    append_path_filters(&mut cmd, path_filters);
    let output = run_git_checked(cmd, "diff").await?;
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn append_path_filters(cmd: &mut Command, path_filters: &[String]) {
    if !path_filters.is_empty() {
        cmd.arg("--");
        cmd.args(path_filters);
    }
}

fn parse_name_status_z(output: &str) -> Result<Vec<FileChange>, CoreError> {
    let mut changes = Vec::new();
    let mut parts = output.split('\0');
    while let Some(status_token) = parts.next() {
        if status_token.is_empty() {
            continue;
        }
        let status = match status_token.as_bytes().first().copied() {
            Some(b'A') => FileChangeStatus::Added,
            Some(b'M') => FileChangeStatus::Modified,
            Some(b'D') => FileChangeStatus::Deleted,
            Some(b'R') => FileChangeStatus::Renamed,
            Some(b'C') => FileChangeStatus::Copied,
            _ => FileChangeStatus::Unknown,
        };
        match status {
            FileChangeStatus::Renamed | FileChangeStatus::Copied => {
                let old_path = parts.next().ok_or_else(|| {
                    CoreError::Git(format!(
                        "malformed git diff --name-status -z output: missing old path for {status_token}"
                    ))
                })?;
                let new_path = parts.next().ok_or_else(|| {
                    CoreError::Git(format!(
                        "malformed git diff --name-status -z output: missing new path for {status_token}"
                    ))
                })?;
                changes.push(FileChange {
                    status,
                    path: new_path.to_string(),
                    old_path: Some(old_path.to_string()),
                });
            }
            _ => {
                let path = parts.next().ok_or_else(|| {
                    CoreError::Git(format!(
                        "malformed git diff --name-status -z output: missing path for {status_token}"
                    ))
                })?;
                changes.push(FileChange {
                    status,
                    path: path.to_string(),
                    old_path: None,
                });
            }
        }
    }
    Ok(changes)
}

fn truncate_diff(diff: String, max_bytes: usize) -> (String, bool, usize) {
    let total_bytes = diff.len();
    if total_bytes <= max_bytes {
        return (diff, false, total_bytes);
    }
    let cut = diff.floor_char_boundary(max_bytes);
    let mut truncated = diff[..cut].to_string();
    truncated.push_str(&format!(
        "\n... [diff truncated at {cut} of {total_bytes} bytes]"
    ));
    (truncated, true, total_bytes)
}
