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
    <header className="flex h-14 shrink-0 items-center justify-between gap-4 border-b border-[#24242b] bg-[#0a0a0d] px-5">
      <div className="flex min-w-0 items-center gap-3">
        {project ? (
          <>
            <span className="rounded-md border border-[#363640] bg-[#16161b] px-2 py-0.5 text-xs font-semibold text-zinc-100">
              {project.name}
            </span>
            <span
              className="truncate font-mono-code text-xs text-zinc-400"
              title={project.root_path}
            >
              {project.root_path}
            </span>
            <span className="inline-flex shrink-0 items-center gap-1.5 rounded-md border border-[#24242b] bg-[#050506] px-2 py-0.5 font-mono-code text-[11px] text-zinc-300">
              <GitCommitHorizontal className="h-3.5 w-3.5 text-zinc-400" />
              {latestSnapshot ? shortSha(latestSnapshot.commit_sha) : "no snapshots"}
            </span>
          </>
        ) : (
          <span className="text-xs text-zinc-400">Select or register a project to begin</span>
        )}
      </div>

      <div className="flex shrink-0 items-center gap-2">
        <button
          type="button"
          onClick={onQuickSnapshot}
          disabled={!project || busy}
          className="inline-flex items-center gap-1.5 rounded-md border border-zinc-200 bg-zinc-100 px-3 py-1.5 text-xs font-semibold text-zinc-950 transition-colors hover:bg-white disabled:cursor-not-allowed disabled:opacity-50 focus-visible:outline-2 focus-visible:outline-zinc-300"
        >
          <Camera className="h-3.5 w-3.5" />
          + Snapshot
        </button>
        <button
          type="button"
          onClick={onRefresh}
          disabled={busy}
          className="inline-flex items-center gap-1.5 rounded-md border border-zinc-700 bg-zinc-900 px-3 py-1.5 text-xs font-medium text-zinc-100 transition-colors hover:border-zinc-500 hover:bg-zinc-800 disabled:cursor-not-allowed disabled:opacity-50 focus-visible:outline-2 focus-visible:outline-zinc-400"
          title="Refresh project overview (Ctrl+R)"
        >
          <RefreshCw className="h-3.5 w-3.5 text-zinc-300" />
          Refresh
        </button>
      </div>
    </header>
  );
}
