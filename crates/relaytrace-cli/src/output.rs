use relaytrace_core::{
    CoreError, DiffResult, FileChangeStatus, Project, Review, Snapshot, Task, TaskMetrics,
    TaskStatus, Verification,
};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct DoctorOutput {
    pub status: &'static str,
    pub git_version: String,
    pub home_dir: String,
    pub db_path: String,
    pub snapshots_dir: String,
}

#[derive(Debug, Serialize)]
pub struct SnapshotOutput {
    #[serde(flatten)]
    pub snapshot: Snapshot,
    pub short_sha: String,
    pub files_changed_count: usize,
}

impl From<Snapshot> for SnapshotOutput {
    fn from(snapshot: Snapshot) -> Self {
        let short_sha = short_sha(&snapshot.commit_sha);
        let files_changed_count = snapshot.files_changed.len();
        Self {
            snapshot,
            short_sha,
            files_changed_count,
        }
    }
}

#[derive(Debug, Default, Serialize)]
pub struct TaskStatusCounts {
    pub open: usize,
    pub in_progress: usize,
    pub in_review: usize,
    pub done: usize,
    pub blocked: usize,
    pub total: usize,
}

impl TaskStatusCounts {
    pub fn from_tasks(tasks: &[Task]) -> Self {
        let mut counts = Self {
            total: tasks.len(),
            ..Self::default()
        };
        for task in tasks {
            match task.status {
                TaskStatus::Open => counts.open += 1,
                TaskStatus::InProgress => counts.in_progress += 1,
                TaskStatus::InReview => counts.in_review += 1,
                TaskStatus::Done => counts.done += 1,
                TaskStatus::Blocked => counts.blocked += 1,
            }
        }
        counts
    }
}

#[derive(Debug, Serialize)]
pub struct StatusOutput {
    pub project: Project,
    pub latest_snapshot: Option<Snapshot>,
    pub task_counts: TaskStatusCounts,
    pub pending_review_count: usize,
}

#[derive(Debug, Serialize)]
pub struct TaskListEntry {
    #[serde(flatten)]
    pub task: Task,
    pub metrics: TaskMetrics,
}

pub fn short_sha(commit_sha: &str) -> String {
    commit_sha.chars().take(8).collect()
}

pub fn print_json<T: Serialize + ?Sized>(value: &T) -> Result<(), CoreError> {
    let rendered = serde_json::to_string_pretty(value)?;
    println!("{rendered}");
    Ok(())
}

pub fn print_error(message: &str, json: bool) {
    if json {
        let payload = serde_json::json!({ "error": message });
        if let Ok(rendered) = serde_json::to_string(&payload) {
            eprintln!("{rendered}");
            return;
        }
    }
    eprintln!("error: {message}");
}

pub fn print_doctor(output: &DoctorOutput, json: bool) -> Result<(), CoreError> {
    if json {
        return print_json(output);
    }
    println!("relaytrace doctor: ok");
    println!("git:       {}", output.git_version);
    println!("home:      {}", output.home_dir);
    println!("db:        {}", output.db_path);
    println!("snapshots: {}", output.snapshots_dir);
    Ok(())
}

pub fn print_project(project: &Project, json: bool) -> Result<(), CoreError> {
    if json {
        return print_json(project);
    }
    println!("Initialized project");
    println!("id:          {}", project.id);
    println!("name:        {}", project.name);
    println!("root:        {}", project.root_path);
    println!("shadow repo: {}", project.shadow_repo_path);
    Ok(())
}

pub fn print_snapshot(output: &SnapshotOutput, json: bool) -> Result<(), CoreError> {
    if json {
        return print_json(output);
    }
    println!("Captured snapshot");
    println!("id:      {}", output.snapshot.id);
    println!("sha:     {}", output.short_sha);
    println!("ref:     {}", output.snapshot.ref_name);
    println!("changed: {} file(s)", output.files_changed_count);
    if !output.snapshot.diff_stat.is_empty() {
        println!("\n{}", output.snapshot.diff_stat);
    }
    Ok(())
}

pub fn print_diff(diff: &DiffResult, json: bool) -> Result<(), CoreError> {
    if json {
        return print_json(diff);
    }
    println!(
        "diff {}..{}",
        short_sha(&diff.from_sha),
        short_sha(&diff.to_sha)
    );
    if !diff.diff_stat.is_empty() {
        println!("\n{}", diff.diff_stat);
    }
    println!("\nChanged files ({}):", diff.files_changed.len());
    for change in &diff.files_changed {
        let status = match change.status {
            FileChangeStatus::Added => "A",
            FileChangeStatus::Modified => "M",
            FileChangeStatus::Deleted => "D",
            FileChangeStatus::Renamed => "R",
            FileChangeStatus::Copied => "C",
            FileChangeStatus::Unknown => "?",
        };
        if let Some(old_path) = &change.old_path {
            println!("  {status} {old_path} -> {}", change.path);
        } else {
            println!("  {status} {}", change.path);
        }
    }
    if !diff.unified_diff.is_empty() {
        println!("\n{}", diff.unified_diff.trim_end());
    }
    if diff.truncated {
        eprintln!(
            "warning: unified diff truncated (original size: {} bytes)",
            diff.total_bytes
        );
    }
    Ok(())
}

pub fn print_status(output: &StatusOutput, json: bool) -> Result<(), CoreError> {
    if json {
        return print_json(output);
    }
    println!("Project: {} ({})", output.project.name, output.project.id);
    println!("root:        {}", output.project.root_path);
    println!("shadow repo: {}", output.project.shadow_repo_path);
    match &output.latest_snapshot {
        Some(snap) => println!(
            "latest snap: {} ({}, {})",
            snap.id,
            short_sha(&snap.commit_sha),
            snap.ref_name
        ),
        None => println!("latest snap: none"),
    }
    println!(
        "tasks:       total={} open={} in_progress={} in_review={} done={} blocked={}",
        output.task_counts.total,
        output.task_counts.open,
        output.task_counts.in_progress,
        output.task_counts.in_review,
        output.task_counts.done,
        output.task_counts.blocked
    );
    println!("reviews:     {} pending", output.pending_review_count);
    Ok(())
}

pub fn print_task(task: &Task, json: bool) -> Result<(), CoreError> {
    if json {
        return print_json(task);
    }
    println!(
        "{}  {}  {}%  {}",
        task.id, task.status, task.progress_pct, task.title
    );
    Ok(())
}

pub fn print_task_list(entries: &[TaskListEntry], json: bool) -> Result<(), CoreError> {
    if json {
        return print_json(entries);
    }
    if entries.is_empty() {
        println!("No tasks found.");
        return Ok(());
    }
    for entry in entries {
        println!(
            "{}  {}  {}%  prompts={} errors={}  {}",
            entry.task.id,
            entry.task.status,
            entry.task.progress_pct,
            entry.metrics.prompt_count,
            entry.metrics.error_count,
            entry.task.title
        );
    }
    Ok(())
}

pub fn print_review_list(reviews: &[Review], json: bool) -> Result<(), CoreError> {
    if json {
        return print_json(reviews);
    }
    if reviews.is_empty() {
        println!("No pending reviews.");
        return Ok(());
    }
    for review in reviews {
        println!("review:       {}", review.id);
        println!("handoff:      {}", review.handoff_id);
        println!("reviewer:     {}", review.reviewer_agent);
        println!("instructions: {}", review.proposed_instructions);
        println!();
    }
    Ok(())
}

pub fn print_review(review: &Review, json: bool) -> Result<(), CoreError> {
    if json {
        return print_json(review);
    }
    println!("review:       {}", review.id);
    println!("status:       {}", review.human_status);
    if let Some(reviewed_at) = &review.reviewed_at {
        println!("reviewed_at:  {reviewed_at}");
    }
    if let Some(instructions) = &review.human_final_instructions {
        println!("instructions: {instructions}");
    }
    Ok(())
}

pub fn print_verification(verification: &Verification, json: bool) -> Result<(), CoreError> {
    if json {
        return print_json(verification);
    }
    println!("id:          {}", verification.id);
    println!("command:     {}", verification.command);
    println!("exit_code:   {}", verification.exit_code);
    println!("trust_tier:  {}", verification.trust_tier);
    println!("duration_ms: {}", verification.duration_ms);
    if !verification.output_excerpt.trim().is_empty() {
        println!("\n{}", verification.output_excerpt.trim_end());
    }
    Ok(())
}
