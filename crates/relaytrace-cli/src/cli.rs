use std::net::IpAddr;
use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};
use relaytrace_core::{HumanStatus, TaskStatus};

#[derive(Debug, Parser)]
#[command(
    name = "relaytrace",
    version,
    about = "Local-first bridge for Shadow Git snapshots, human-gated handoffs, and task lineage"
)]
pub struct Cli {
    /// Override the relaytrace home directory (defaults to RELAYTRACE_HOME or ~/.relaytrace).
    #[arg(long, global = true, value_name = "PATH")]
    pub home: Option<PathBuf>,

    /// Output structured JSON instead of human-readable text.
    #[arg(long, global = true)]
    pub json: bool,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Verify git availability, config paths, and SQLite initialization.
    Doctor,

    /// Register a project directory and initialize its bare shadow repository.
    Init(InitArgs),

    /// Capture the current working tree into the project's shadow repository.
    Snapshot(SnapshotArgs),

    /// Show changed files, stat summary, and unified diff for a snapshot.
    Diff(DiffArgs),

    /// Show project summary, latest snapshot, task counts, and pending reviews.
    Status(StatusArgs),

    /// Manage tracked tasks for a project.
    Task(TaskArgs),

    /// List and decide pending human-gate reviews.
    Review(ReviewArgs),

    /// Run the stateless MCP server over stdio (logs routed strictly to stderr).
    Mcp,

    /// Run the local HTTP daemon exposing /mcp, /hooks/*, and /api/*.
    Serve(ServeArgs),

    /// Generate a project overview or task drilldown Mermaid lineage graph.
    Graph(GraphArgs),

    /// Run a verification command and persist runner-verified evidence.
    Verify(VerifyArgs),

    /// Export handoff/review learning trajectories as NDJSON (`trajectories.jsonl`).
    Export(ExportArgs),

    /// Print ready-to-paste MCP and hook setup snippets.
    Setup(SetupArgs),
}

#[derive(Debug, Args)]
pub struct VerifyArgs {
    /// Path to the registered project root directory.
    #[arg(default_value = ".")]
    pub path: PathBuf,

    /// Optional task ID to attach verification evidence to (defaults to active task).
    #[arg(long = "task")]
    pub task: Option<String>,

    /// Timeout in seconds for the verification command.
    #[arg(long = "timeout", default_value_t = 120)]
    pub timeout: u64,

    /// Command and arguments to execute after `--`.
    #[arg(last = true, required = true, num_args = 1..)]
    pub command: Vec<String>,
}

#[derive(Debug, Args)]
pub struct ExportArgs {
    /// Path to the registered project root directory.
    #[arg(default_value = ".")]
    pub path: PathBuf,

    /// Optional output file path for `trajectories.jsonl`.
    #[arg(long = "out", value_name = "FILE_PATH")]
    pub out: Option<PathBuf>,

    /// Export only records with human-decided reviews (approved, edited, rejected).
    #[arg(long = "only-decided")]
    pub only_decided: bool,

    /// Maximum byte length of each embedded unified diff.
    #[arg(long = "max-diff-bytes", default_value_t = 16_384)]
    pub max_diff_bytes: usize,
}

#[derive(Debug, Args)]
pub struct SetupArgs {
    /// Client or integration snippet to print.
    #[arg(long, value_enum, default_value_t = SetupClient::ClaudeCode)]
    pub client: SetupClient,

    /// Host IP for HTTP and hook endpoints.
    #[arg(long, default_value = "127.0.0.1")]
    pub host: IpAddr,

    /// Port for HTTP and hook endpoints.
    #[arg(long, default_value_t = 4317)]
    pub port: u16,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
#[value(rename_all = "kebab-case")]
pub enum SetupClient {
    ClaudeCode,
    Opencode,
    Antigravity,
    Http,
    Hooks,
}

#[derive(Debug, Args)]
pub struct GraphArgs {
    /// Path to the registered project root directory.
    #[arg(default_value = ".")]
    pub path: PathBuf,

    /// Optional task ID for task-level drilldown.
    #[arg(long = "task")]
    pub task: Option<String>,

    /// Optional file path to write the rendered Mermaid output to.
    #[arg(long = "out", value_name = "FILE_PATH")]
    pub out: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub struct ServeArgs {
    /// Interface IP address to bind.
    #[arg(long, default_value = "127.0.0.1")]
    pub host: IpAddr,

    /// TCP port to bind.
    #[arg(long, default_value_t = 4317)]
    pub port: u16,
}

#[derive(Debug, Args)]
pub struct InitArgs {
    /// Project root directory to register.
    #[arg(default_value = ".")]
    pub path: PathBuf,

    /// Optional display name for the project (defaults to folder name).
    #[arg(long)]
    pub name: Option<String>,
}

#[derive(Debug, Args)]
pub struct SnapshotArgs {
    /// Path to the registered project root directory.
    #[arg(default_value = ".")]
    pub path: PathBuf,

    /// Optional task ID to link with this snapshot.
    #[arg(long = "task")]
    pub task: Option<String>,

    /// Snapshot commit message.
    #[arg(short = 'm', long = "message", default_value = "manual snapshot")]
    pub message: String,
}

#[derive(Debug, Args)]
pub struct DiffArgs {
    /// Target snapshot ID.
    pub to_snapshot_id: String,

    /// Base snapshot ID (defaults to target snapshot's parent snapshot).
    #[arg(long = "from")]
    pub from: Option<String>,

    /// Restrict diff to specific relative paths (repeatable).
    #[arg(long = "path")]
    pub path: Vec<String>,

    /// Maximum byte length of the returned unified diff.
    #[arg(long = "max-bytes", default_value_t = 65_536)]
    pub max_bytes: usize,

    /// Path to the registered project root directory.
    #[arg(long = "project", default_value = ".")]
    pub project: PathBuf,
}

#[derive(Debug, Args)]
pub struct StatusArgs {
    /// Path to the registered project root directory.
    #[arg(default_value = ".")]
    pub path: PathBuf,
}

#[derive(Debug, Args)]
pub struct TaskArgs {
    #[command(subcommand)]
    pub command: TaskCommand,
}

#[derive(Debug, Subcommand)]
pub enum TaskCommand {
    /// Create a new task in a project.
    Create(TaskCreateArgs),

    /// List tasks and telemetry counts for a project.
    List(TaskListArgs),

    /// Update a task's lifecycle status and optional progress percentage.
    Update(TaskUpdateArgs),
}

#[derive(Debug, Args)]
pub struct TaskCreateArgs {
    /// Short task title.
    #[arg(long)]
    pub title: String,

    /// Description of the task goal.
    #[arg(long)]
    pub goal: String,

    /// Agent or actor creating the task.
    #[arg(long, default_value = "human")]
    pub agent: String,

    /// Path to the registered project root directory.
    #[arg(long, default_value = ".")]
    pub project: PathBuf,
}

#[derive(Debug, Args)]
pub struct TaskListArgs {
    /// Path to the registered project root directory.
    #[arg(long, default_value = ".")]
    pub project: PathBuf,
}

#[derive(Debug, Args)]
pub struct TaskUpdateArgs {
    /// Task ID to update.
    pub task_id: String,

    /// New lifecycle status.
    #[arg(long, value_enum)]
    pub status: TaskStatusArg,

    /// Completion percentage (0-100; preserves existing value if omitted).
    #[arg(long)]
    pub progress: Option<i64>,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
#[value(rename_all = "snake_case")]
pub enum TaskStatusArg {
    Open,
    InProgress,
    InReview,
    Done,
    Blocked,
}

impl From<TaskStatusArg> for TaskStatus {
    fn from(value: TaskStatusArg) -> Self {
        match value {
            TaskStatusArg::Open => Self::Open,
            TaskStatusArg::InProgress => Self::InProgress,
            TaskStatusArg::InReview => Self::InReview,
            TaskStatusArg::Done => Self::Done,
            TaskStatusArg::Blocked => Self::Blocked,
        }
    }
}

#[derive(Debug, Args)]
pub struct ReviewArgs {
    #[command(subcommand)]
    pub command: ReviewCommand,
}

#[derive(Debug, Subcommand)]
pub enum ReviewCommand {
    /// List pending human-gate reviews for a project.
    List(ReviewListArgs),

    /// Record a human decision for a pending review.
    Decide(ReviewDecideArgs),
}

#[derive(Debug, Args)]
pub struct ReviewListArgs {
    /// Path to the registered project root directory.
    #[arg(long, default_value = ".")]
    pub project: PathBuf,
}

#[derive(Debug, Args)]
pub struct ReviewDecideArgs {
    /// Review ID to decide.
    pub review_id: String,

    /// Human gate decision.
    #[arg(long, value_enum)]
    pub decision: ReviewDecisionArg,

    /// Final instructions (required when decision is `edited`).
    #[arg(long)]
    pub instructions: Option<String>,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
#[value(rename_all = "snake_case")]
pub enum ReviewDecisionArg {
    Approved,
    Edited,
    Rejected,
}

impl From<ReviewDecisionArg> for HumanStatus {
    fn from(value: ReviewDecisionArg) -> Self {
        match value {
            ReviewDecisionArg::Approved => Self::Approved,
            ReviewDecisionArg::Edited => Self::Edited,
            ReviewDecisionArg::Rejected => Self::Rejected,
        }
    }
}
