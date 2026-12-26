import { Camera, GitCommitHorizontal } from "lucide-react";
import { shortSha } from "../lib/diff";
import type { DiffResult, Snapshot } from "../lib/types";
import { DiffViewer } from "./DiffViewer";

interface SnapshotsViewProps {
  snapshots: Snapshot[];
  selectedSnapshotId: string | null;
  onSelectSnapshot: (snapshotId: string) => void;
  fromSnapshotId: string | null;
  onChangeFromSnapshot: (snapshotId: string | null) => void;
  diff: DiffResult | null;
  loadingDiff: boolean;
}

export function SnapshotsView({
  snapshots,
  selectedSnapshotId,
  onSelectSnapshot,
  fromSnapshotId,
  onChangeFromSnapshot,
  diff,
  loadingDiff,
}: SnapshotsViewProps) {
  const selected =
    snapshots.find((snap) => snap.id === selectedSnapshotId) ?? snapshots[0] ?? null;

  if (snapshots.length === 0) {
    return (
      <div className="flex h-full items-center justify-center p-8">
        <div className="bg-carbon-panel max-w-md rounded-xl border border-dashed border-[#363640] p-6 text-center">
          <Camera className="mx-auto mb-2 h-8 w-8 text-zinc-300" />
          <h2 className="text-sm font-semibold text-zinc-100">No Shadow Git Snapshots Yet</h2>
          <p className="mt-1 text-xs text-zinc-400">
            Click <span className="text-zinc-100">+ Snapshot</span> in the top bar to capture a
            working-tree checkpoint without touching your real{" "}
            <code className="font-mono-code text-zinc-200">.git</code> repository.
          </p>
        </div>
      </div>
    );
  }

  return (
    <div className="flex h-full min-h-0">
      <div className="flex w-80 shrink-0 flex-col border-r border-[#24242b] bg-[#0a0a0d]">
        <div className="border-b border-[#24242b] px-4 py-3 text-[10px] font-semibold tracking-wider text-zinc-500 uppercase">
          Shadow Git Snapshots ({snapshots.length})
        </div>
        <div className="min-h-0 flex-1 space-y-1.5 overflow-y-auto p-2.5">
          {snapshots.map((snap) => {
            const active = selected?.id === snap.id;
            return (
              <button
                key={snap.id}
                type="button"
                onClick={() => onSelectSnapshot(snap.id)}
                className={`w-full rounded-md border p-3 text-left transition-colors focus-visible:outline-2 focus-visible:outline-zinc-400 ${
                  active
                    ? "border-[#363640] border-l-2 border-l-zinc-100 bg-zinc-900/90 text-zinc-50"
                    : "border-[#24242b] bg-[#101014] text-zinc-300 hover:border-[#363640] hover:bg-[#1d1d24]"
                }`}
              >
                <div className="flex items-center justify-between gap-2">
                  <span className="inline-flex items-center gap-1.5 font-mono-code text-xs font-semibold text-zinc-100">
                    <GitCommitHorizontal className="h-3.5 w-3.5 text-zinc-400" />
                    {shortSha(snap.commit_sha)}
                  </span>
                  <span className="rounded border border-[#24242b] bg-[#050506] px-1.5 py-0.5 text-[10px] text-zinc-300">
                    {snap.files_changed.length} file{snap.files_changed.length === 1 ? "" : "s"}
                  </span>
                </div>
                <div className="mt-1 truncate font-mono-code text-[10px] text-zinc-400">
                  {snap.ref_name}
                </div>
                <div className="mt-0.5 text-[10px] text-zinc-500">
                  {snap.created_at.replace("T", " ").slice(0, 19)} UTC
                </div>
              </button>
            );
          })}
        </div>
      </div>

      {selected && (
        <div className="min-h-0 flex-1 overflow-y-auto p-5">
          <div className="bg-carbon-panel mb-4 flex flex-wrap items-center justify-between gap-3 rounded-xl border border-[#24242b] px-4 py-3">
            <div className="min-w-0">
              <div className="font-mono-code text-xs font-semibold text-zinc-100">
                Snapshot {shortSha(selected.commit_sha)}
              </div>
              <div className="truncate font-mono-code text-[11px] text-zinc-400">
                {selected.ref_name}
              </div>
            </div>
            <div className="flex items-center gap-2">
              <label htmlFor="diff-from-select" className="text-[11px] text-zinc-400">
                Compare From
              </label>
              <select
                id="diff-from-select"
                value={fromSnapshotId ?? ""}
                onChange={(e) => onChangeFromSnapshot(e.target.value || null)}
                className="rounded-md border border-[#24242b] bg-[#050506] px-2.5 py-1.5 font-mono-code text-xs text-zinc-200 focus:border-zinc-400 focus:outline-none"
              >
                <option value="">Auto (parent / empty tree)</option>
                {snapshots
                  .filter((snap) => snap.id !== selected.id)
                  .map((snap) => (
                    <option key={snap.id} value={snap.id}>
                      {shortSha(snap.commit_sha)} · {snap.files_changed.length} files
                    </option>
                  ))}
              </select>
            </div>
          </div>

          {loadingDiff ? (
            <div className="rounded-lg border border-[#24242b] bg-[#101014] p-4 text-xs text-zinc-400">
              Extracting Shadow Git diff...
            </div>
          ) : (
            <DiffViewer diff={diff} />
          )}
        </div>
      )}
    </div>
  );
}
