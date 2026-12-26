#![forbid(unsafe_code)]

mod cli;
mod output;

use std::net::SocketAddr;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use clap::Parser;
use relaytrace_core::{
    BridgeService, CoreError, CreateTask, DiffOptions, RelayTraceConfig, TrajectoryExportOptions,
};
use relaytrace_mcp::McpServerError;
use tokio::process::Command;
use tracing_subscriber::EnvFilter;

use crate::cli::{
    Cli, Commands, DiffArgs, ExportArgs, GraphArgs, InitArgs, ReviewCommand, ReviewDecideArgs,
    ServeArgs, SetupArgs, SetupClient, SnapshotArgs, StatusArgs, TaskCommand, TaskCreateArgs,
    TaskUpdateArgs, VerifyArgs,
};
use crate::output::{
    DoctorOutput, SnapshotOutput, StatusOutput, TaskListEntry, TaskStatusCounts, print_diff,
    print_doctor, print_error, print_json, print_project, print_review, print_review_list,
    print_snapshot, print_status, print_task, print_task_list, print_verification,
};

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    let json = cli.json;
    match run(cli).await {
        Ok(code) => code,
        Err(err) => {
            print_error(&err.to_string(), json);
            ExitCode::FAILURE
        }
    }
}

async fn run(cli: Cli) -> Result<ExitCode, CliError> {
    let config = resolve_config(cli.home)?;
    let json = cli.json;

    match cli.command {
        Commands::Doctor => {
            handle_doctor(config, json).await?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Init(args) => {
            handle_init(config, args, json).await?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Snapshot(args) => {
            handle_snapshot(config, args, json).await?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Diff(args) => {
            handle_diff(config, args, json).await?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Status(args) => {
            handle_status(config, args, json).await?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Task(task_args) => {
            handle_task(config, task_args.command, json).await?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Review(review_args) => {
            handle_review(config, review_args.command, json).await?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Mcp => {
            handle_mcp(config).await?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Serve(args) => {
            handle_serve(config, args).await?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Graph(args) => {
            handle_graph(config, args, json).await?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Verify(args) => handle_verify(config, args, json).await.map_err(Into::into),
        Commands::Export(args) => {
            handle_export(config, args, json).await?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Setup(args) => {
            handle_setup(args);
            Ok(ExitCode::SUCCESS)
        }
    }
}

enum CliError {
    Core(CoreError),
    Mcp(McpServerError),
}

impl From<CoreError> for CliError {
    fn from(err: CoreError) -> Self {
        Self::Core(err)
    }
}

impl From<McpServerError> for CliError {
    fn from(err: McpServerError) -> Self {
        Self::Mcp(err)
    }
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Core(err) => err.fmt(f),
            Self::Mcp(err) => err.fmt(f),
        }
    }
}

fn init_stderr_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .try_init();
}

async fn handle_mcp(config: RelayTraceConfig) -> Result<(), CliError> {
    init_stderr_tracing();
    tracing::info!(
        home = %config.home_dir.display(),
        db = %config.db_path.display(),
        "starting relaytrace MCP stdio server"
    );
    let service = Arc::new(BridgeService::open(config).await?);
    relaytrace_mcp::serve_stdio(service).await?;
    Ok(())
}

async fn handle_serve(config: RelayTraceConfig, args: ServeArgs) -> Result<(), CliError> {
    init_stderr_tracing();
    let addr = SocketAddr::new(args.host, args.port);
    let service = Arc::new(BridgeService::open(config).await?);
    relaytrace_mcp::serve_http(service, addr).await?;
    Ok(())
}

async fn handle_graph(
    config: RelayTraceConfig,
    args: GraphArgs,
    json: bool,
) -> Result<(), CoreError> {
    let service = BridgeService::open(config).await?;
    let project = service.resolve_project(&args.path).await?;
    let graph = match args.task.as_deref() {
        Some(task_id) => service.build_task_graph(&project.id, task_id).await?,
        None => service.build_project_graph(&project.id).await?,
    };
    if json {
        return print_json(&graph);
    }
    if let Some(out_path) = args.out {
        if let Some(parent) = out_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&out_path, &graph.mermaid)?;
        println!("Wrote Mermaid graph to {}", out_path.display());
    } else {
        print!("{}", graph.mermaid);
    }
    Ok(())
}

async fn handle_verify(
    config: RelayTraceConfig,
    args: VerifyArgs,
    json: bool,
) -> Result<ExitCode, CoreError> {
    let (program, cmd_args) = args
        .command
        .split_first()
        .ok_or_else(|| CoreError::InvalidState("verification command is required".to_string()))?;
    let service = BridgeService::open(config).await?;
    let project = service.resolve_project(&args.path).await?;
    let verification = service
        .run_verification(
            &project.id,
            args.task.as_deref(),
            program,
            cmd_args,
            args.timeout,
            16_384,
        )
        .await?;
    print_verification(&verification, json)?;
    if verification.exit_code == 0 {
        Ok(ExitCode::SUCCESS)
    } else {
        let code = u8::try_from(verification.exit_code)
            .ok()
            .filter(|&value| value > 0)
            .unwrap_or(1);
        Ok(ExitCode::from(code))
    }
}

async fn handle_export(
    config: RelayTraceConfig,
    args: ExportArgs,
    json: bool,
) -> Result<(), CoreError> {
    let service = BridgeService::open(config).await?;
    let project = service.resolve_project(&args.path).await?;
    let options = TrajectoryExportOptions {
        only_decided: args.only_decided,
        max_diff_bytes: args.max_diff_bytes,
    };
    let records = service.build_trajectories(&project.id, &options).await?;
    let mut ndjson = String::new();
    for record in &records {
        ndjson.push_str(&serde_json::to_string(record)?);
        ndjson.push('\n');
    }

    if let Some(out_path) = args.out {
        if let Some(parent) = out_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&out_path, &ndjson)?;
        if json {
            let payload = serde_json::json!({
                "output_path": out_path.display().to_string(),
                "records": records.len(),
            });
            print_json(&payload)?;
        } else {
            println!(
                "Exported {} record(s) to {}",
                records.len(),
                out_path.display()
            );
        }
    } else {
        print!("{ndjson}");
    }
    Ok(())
}

fn handle_setup(args: SetupArgs) {
    let base_url = format!("http://{}:{}", args.host, args.port);
    match args.client {
        SetupClient::ClaudeCode => {
            println!(
                r#"# Claude Code (~/.claude.json or .mcp.json)
{{
  "mcpServers": {{
    "relaytrace": {{
      "command": "relaytrace",
      "args": ["mcp"]
    }}
  }}
}}"#
            );
        }
        SetupClient::Opencode => {
            println!(
                r#"# OpenCode (opencode.json)
{{
  "mcp": {{
    "relaytrace": {{
      "type": "local",
      "command": ["relaytrace", "mcp"],
      "enabled": true
    }}
  }}
}}"#
            );
        }
        SetupClient::Antigravity => {
            println!(
                r#"# Google Antigravity (mcp_config.json)
{{
  "mcpServers": {{
    "relaytrace": {{
      "command": "relaytrace",
      "args": ["mcp"]
    }}
  }}
}}"#
            );
        }
        SetupClient::Http => {
            println!(
                r#"# Start the local daemon:
relaytrace serve --host {} --port {}

# Streamable HTTP MCP client config:
{{
  "mcpServers": {{
    "relaytrace": {{
      "url": "{base_url}/mcp"
    }}
  }}
}}"#,
                args.host, args.port
            );
        }
        SetupClient::Hooks => {
            println!(
                r#"# Silent hook telemetry snippets (requires `relaytrace serve` running at {base_url}):

# 1. User prompt hook
curl -fsS -X POST "{base_url}/hooks/prompt" \
  -H "Content-Type: application/json" \
  -d '{{"project_path":"'"$PWD"'","agent_id":"claude-code","content":"<prompt text>"}}'

# 2. Error / test failure hook
curl -fsS -X POST "{base_url}/hooks/error" \
  -H "Content-Type: application/json" \
  -d '{{"project_path":"'"$PWD"'","agent_id":"claude-code","content":"<error output>"}}'

# 3. Turn-end snapshot hook
curl -fsS -X POST "{base_url}/hooks/turn-end" \
  -H "Content-Type: application/json" \
  -d '{{"project_path":"'"$PWD"'","agent_id":"claude-code","note":"turn complete"}}'"#
            );
        }
    }
}

fn resolve_config(
    home_override: Option<std::path::PathBuf>,
) -> Result<RelayTraceConfig, CoreError> {
    match home_override {
        Some(home) => Ok(RelayTraceConfig::from_home(home)),
        None => RelayTraceConfig::resolve(),
    }
}

async fn check_git_version() -> Result<String, CoreError> {
    let output = Command::new("git")
        .arg("--version")
        .output()
        .await
        .map_err(|err| CoreError::Git(format!("failed to run git --version: {err}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(CoreError::Git(format!(
            "git --version exited with status {:?}: {stderr}",
            output.status.code()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

async fn handle_doctor(config: RelayTraceConfig, json: bool) -> Result<(), CoreError> {
    let git_version = check_git_version().await?;
    let service = BridgeService::open(config).await?;
    let cfg = service.config();
    let output = DoctorOutput {
        status: "ok",
        git_version,
        home_dir: cfg.home_dir.display().to_string(),
        db_path: cfg.db_path.display().to_string(),
        snapshots_dir: cfg.snapshots_dir.display().to_string(),
    };
    print_doctor(&output, json)
}

async fn handle_init(
    config: RelayTraceConfig,
    args: InitArgs,
    json: bool,
) -> Result<(), CoreError> {
    let service = BridgeService::open(config).await?;
    let project = service.init_project(&args.path, args.name).await?;
    print_project(&project, json)
}

async fn handle_snapshot(
    config: RelayTraceConfig,
    args: SnapshotArgs,
    json: bool,
) -> Result<(), CoreError> {
    let service = BridgeService::open(config).await?;
    let project = service.resolve_project(&args.path).await?;
    let snapshot = service
        .take_snapshot(&project.id, args.task.as_deref(), &args.message)
        .await?;
    let output = SnapshotOutput::from(snapshot);
    print_snapshot(&output, json)
}

async fn handle_diff(
    config: RelayTraceConfig,
    args: DiffArgs,
    json: bool,
) -> Result<(), CoreError> {
    let service = BridgeService::open(config).await?;
    let project = service.resolve_project(&args.project).await?;
    let to_snapshot = service.db().get_snapshot(&args.to_snapshot_id).await?;
    if to_snapshot.project_id != project.id {
        return Err(CoreError::InvalidState(format!(
            "snapshot {} does not belong to project {}",
            args.to_snapshot_id, project.id
        )));
    }

    let from_id = args
        .from
        .as_deref()
        .or(to_snapshot.parent_snapshot_id.as_deref());
    let options = DiffOptions {
        max_bytes: args.max_bytes,
        path_filters: args.path,
    };
    let diff = service
        .diff_snapshots(&project.id, from_id, &args.to_snapshot_id, &options)
        .await?;
    print_diff(&diff, json)
}

async fn handle_status(
    config: RelayTraceConfig,
    args: StatusArgs,
    json: bool,
) -> Result<(), CoreError> {
    let service = BridgeService::open(config).await?;
    let project = service.resolve_project(&args.path).await?;
    let latest_snapshot = service
        .db()
        .get_latest_snapshot_for_project(&project.id)
        .await?;
    let tasks = service.db().list_tasks(&project.id).await?;
    let pending_reviews = service.db().list_pending_reviews(&project.id).await?;

    let output = StatusOutput {
        project,
        latest_snapshot,
        task_counts: TaskStatusCounts::from_tasks(&tasks),
        pending_review_count: pending_reviews.len(),
    };
    print_status(&output, json)
}

async fn handle_task(
    config: RelayTraceConfig,
    command: TaskCommand,
    json: bool,
) -> Result<(), CoreError> {
    let service = BridgeService::open(config).await?;
    match command {
        TaskCommand::Create(args) => handle_task_create(&service, args, json).await,
        TaskCommand::List(args) => handle_task_list(&service, &args.project, json).await,
        TaskCommand::Update(args) => handle_task_update(&service, args, json).await,
    }
}

async fn handle_task_create(
    service: &BridgeService,
    args: TaskCreateArgs,
    json: bool,
) -> Result<(), CoreError> {
    let project = service.resolve_project(&args.project).await?;
    let task = service
        .db()
        .create_task(CreateTask {
            project_id: project.id,
            title: args.title,
            goal: args.goal,
            created_by_agent: args.agent,
        })
        .await?;
    print_task(&task, json)
}

async fn handle_task_list(
    service: &BridgeService,
    project_path: &Path,
    json: bool,
) -> Result<(), CoreError> {
    let project = service.resolve_project(project_path).await?;
    let tasks = service.db().list_tasks(&project.id).await?;
    let mut entries = Vec::with_capacity(tasks.len());
    for task in tasks {
        let metrics = service.db().get_task_metrics(&task.id).await?;
        entries.push(TaskListEntry { task, metrics });
    }
    print_task_list(&entries, json)
}

async fn handle_task_update(
    service: &BridgeService,
    args: TaskUpdateArgs,
    json: bool,
) -> Result<(), CoreError> {
    let progress = match args.progress {
        Some(value) => value,
        None => service.db().get_task(&args.task_id).await?.progress_pct,
    };
    let task = service
        .db()
        .update_task_status(&args.task_id, args.status.into(), progress)
        .await?;
    print_task(&task, json)
}

async fn handle_review(
    config: RelayTraceConfig,
    command: ReviewCommand,
    json: bool,
) -> Result<(), CoreError> {
    let service = BridgeService::open(config).await?;
    match command {
        ReviewCommand::List(args) => {
            let project = service.resolve_project(&args.project).await?;
            let reviews = service.db().list_pending_reviews(&project.id).await?;
            print_review_list(&reviews, json)
        }
        ReviewCommand::Decide(args) => handle_review_decide(&service, args, json).await,
    }
}

async fn handle_review_decide(
    service: &BridgeService,
    args: ReviewDecideArgs,
    json: bool,
) -> Result<(), CoreError> {
    let review = service
        .decide_review_with_auto_links(
            &args.review_id,
            args.decision.into(),
            args.instructions,
            None,
        )
        .await?;
    print_review(&review, json)
}
