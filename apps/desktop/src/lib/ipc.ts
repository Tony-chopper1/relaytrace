import { invoke } from "@tauri-apps/api/core";
import type {
  AppInfo,
  DiffResult,
  ExportTrajectoriesDto,
  ExportTrajectoriesInput,
  GraphOutput,
  HandoffDetailDto,
  HandoffPacketDto,
  Project,
  ProjectOverviewDto,
  Review,
  RunVerificationInput,
  Snapshot,
  SubmitWebReviewInput,
  Verification,
} from "./types";

const COMMANDS = {
  getAppInfo: "get_app_info",
  listProjects: "list_projects",
  initProject: "init_project",
  getProjectOverview: "get_project_overview",
  getHandoffDetail: "get_handoff_detail",
  getSnapshotDiff: "get_snapshot_diff",
  decideReview: "decide_review",
  takeSnapshot: "take_snapshot",
  getProjectGraph: "get_project_graph",
  getHandoffPacket: "get_handoff_packet",
  submitWebReview: "submit_web_review",
  runLocalVerification: "run_local_verification",
  exportTrajectories: "export_trajectories",
} as const;

export function getAppInfo(): Promise<AppInfo> {
  return invoke<AppInfo>(COMMANDS.getAppInfo);
}

export function listProjects(): Promise<Project[]> {
  return invoke<Project[]>(COMMANDS.listProjects);
}

export function initProject(rootPath: string, name?: string): Promise<Project> {
  return invoke<Project>(COMMANDS.initProject, {
    rootPath,
    name: name && name.trim().length > 0 ? name.trim() : null,
  });
}

export function getProjectOverview(projectId: string): Promise<ProjectOverviewDto> {
  return invoke<ProjectOverviewDto>(COMMANDS.getProjectOverview, { projectId });
}

export function getHandoffDetail(
  projectId: string,
  handoffId: string,
  maxDiffBytes?: number,
): Promise<HandoffDetailDto> {
  return invoke<HandoffDetailDto>(COMMANDS.getHandoffDetail, {
    projectId,
    handoffId,
    maxDiffBytes: maxDiffBytes ?? null,
  });
}

export function getSnapshotDiff(
  projectId: string,
  toSnapshotId: string,
  fromSnapshotId?: string | null,
  maxDiffBytes?: number,
): Promise<DiffResult> {
  return invoke<DiffResult>(COMMANDS.getSnapshotDiff, {
    projectId,
    toSnapshotId,
    fromSnapshotId: fromSnapshotId ?? null,
    maxDiffBytes: maxDiffBytes ?? null,
  });
}

export function decideReview(
  reviewId: string,
  decision: "approved" | "edited" | "rejected",
  finalInstructions?: string | null,
  resolvedSnapshotId?: string | null,
): Promise<Review> {
  return invoke<Review>(COMMANDS.decideReview, {
    reviewId,
    decision,
    finalInstructions: finalInstructions ?? null,
    resolvedSnapshotId: resolvedSnapshotId ?? null,
  });
}

export function takeSnapshot(
  projectId: string,
  taskId?: string | null,
  message?: string | null,
): Promise<Snapshot> {
  return invoke<Snapshot>(COMMANDS.takeSnapshot, {
    projectId,
    taskId: taskId ?? null,
    message: message ?? null,
  });
}

export function getProjectGraph(
  projectId: string,
  taskId?: string | null,
): Promise<GraphOutput> {
  return invoke<GraphOutput>(COMMANDS.getProjectGraph, {
    projectId,
    taskId: taskId ?? null,
  });
}

export function getHandoffPacket(
  handoffId: string,
  maxDiffBytes?: number | null,
): Promise<HandoffPacketDto> {
  return invoke<HandoffPacketDto>(COMMANDS.getHandoffPacket, {
    handoffId,
    maxDiffBytes: maxDiffBytes ?? null,
  });
}

export function submitWebReview(input: SubmitWebReviewInput): Promise<Review> {
  return invoke<Review>(COMMANDS.submitWebReview, { input });
}

export function runLocalVerification(input: RunVerificationInput): Promise<Verification> {
  return invoke<Verification>(COMMANDS.runLocalVerification, { input });
}

export function exportTrajectories(
  input: ExportTrajectoriesInput,
): Promise<ExportTrajectoriesDto> {
  return invoke<ExportTrajectoriesDto>(COMMANDS.exportTrajectories, { input });
}

export function formatIpcError(err: unknown): string {
  if (typeof err === "string") return err;
  if (err instanceof Error) return err.message;
  return "Unexpected error communicating with RelayTrace backend";
}
