import { Camera, GitCommitHorizontal, RefreshCw } from "lucide-react";
import { shortSha } from "../lib/diff";
import type { Project, Snapshot } from "../lib/types";

interface TopBarProps {
  project: Project | null;
  latestSnapshot: Snapshot | null;
  onQuickSnapshot: () => void;
  onRefresh: () => void;
  busy: boolean;
}

export function TopBar({
  project,
  latestSnapshot,
  onQuickSnapshot,
  onRefresh,
  busy,
}: TopBarProps) {
  return (
    <header className="flex h-14 shrink-0 items-center justify-between gap-4 border-b border-[#26314d] bg-[#101524] px-5">
      <div className="flex min-w-0 items-center gap-3">
        {project ? (
          <>
            <span className="rounded-md border border-blue-500/40 bg-blue-500/15 px-2 py-0.5 text-xs font-semibold text-blue-200">
              {project.name}
            </span>
            <span
              className="truncate font-mono-code text-xs text-slate-400"
              title={project.root_path}
            >
              {project.root_path}
            </span>
            <span className="inline-flex shrink-0 items-center gap-1.5 rounded-md border border-[#26314d] bg-[#080b14] px-2 py-0.5 font-mono-code text-[11px] text-slate-300">
              <GitCommitHorizontal className="h-3.5 w-3.5 text-violet-400" />
              {latestSnapshot ? shortSha(latestSnapshot.commit_sha) : "no snapshots"}
            </span>
          </>
        ) : (
          <span className="text-xs text-slate-400">Select or register a project to begin</span>
        )}
      </div>

      <div className="flex shrink-0 items-center gap-2">
        <button
          type="button"
          onClick={onQuickSnapshot}
          disabled={!project || busy}
          className="inline-flex items-center gap-1.5 rounded-md border border-violet-500/50 bg-violet-600/20 px-3 py-1.5 text-xs font-medium text-violet-100 hover:bg-violet-600/30 disabled:cursor-not-allowed disabled:opacity-50 focus-visible:outline-2 focus-visible:outline-violet-500"
        >
          <Camera className="h-3.5 w-3.5" />
          + Snapshot
        </button>
        <button
          type="button"
          onClick={onRefresh}
          disabled={busy}
          className="inline-flex items-center gap-1.5 rounded-md border border-[#26314d] bg-[#171e31] px-3 py-1.5 text-xs font-medium text-slate-200 hover:border-blue-500/50 disabled:cursor-not-allowed disabled:opacity-50 focus-visible:outline-2 focus-visible:outline-blue-500"
          title="Refresh project overview (Ctrl+R)"
        >
          <RefreshCw className="h-3.5 w-3.5 text-blue-300" />
          Refresh
        </button>
      </div>
    </header>
  );
}
