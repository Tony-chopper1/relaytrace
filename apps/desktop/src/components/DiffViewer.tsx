import { useMemo, useState } from "react";
import { AlertTriangle, Columns2, Rows3 } from "lucide-react";
import {
  buildSplitRows,
  parseUnifiedDiff,
  shortSha,
  type ParsedDiffLine,
} from "../lib/diff";
import type { DiffResult, FileChangeStatus } from "../lib/types";

interface DiffViewerProps {
  diff: DiffResult | null;
  compact?: boolean;
  defaultMode?: "unified" | "split";
}

function fileBadge(status: FileChangeStatus): { label: string; className: string } {
  switch (status) {
    case "added":
      return {
        label: "A",
        className: "border-emerald-500/40 bg-emerald-500/15 text-emerald-300",
      };
    case "deleted":
      return {
        label: "D",
        className: "border-red-500/40 bg-red-500/15 text-red-300",
      };
    case "renamed":
      return {
        label: "R",
        className: "border-violet-500/40 bg-violet-500/15 text-violet-300",
      };
    case "copied":
      return {
        label: "C",
        className: "border-pink-500/40 bg-pink-500/15 text-pink-300",
      };
    case "modified":
      return {
        label: "M",
        className: "border-blue-500/40 bg-blue-500/15 text-blue-300",
      };
    default:
      return {
        label: "?",
        className: "border-[#26314d] bg-[#171e31] text-slate-300",
      };
  }
}

function lineClasses(kind: ParsedDiffLine["kind"]): string {
  switch (kind) {
    case "add":
      return "bg-emerald-500/12 text-emerald-200";
    case "del":
      return "bg-red-500/12 text-red-200";
    case "hunk":
      return "bg-blue-500/15 text-blue-300 font-semibold";
    case "file":
      return "bg-[#171e31] text-violet-200 font-semibold";
    case "meta":
      return "bg-[#0c1120] text-slate-400";
    default:
      return "text-slate-200";
  }
}

export function DiffViewer({ diff, compact = false, defaultMode = "unified" }: DiffViewerProps) {
  const [mode, setMode] = useState<"unified" | "split">(defaultMode);
  const [selectedFile, setSelectedFile] = useState<string | null>(null);

  const parsedFiles = useMemo(
    () => (diff ? parseUnifiedDiff(diff.unified_diff) : []),
    [diff],
  );

  const visibleFiles = useMemo(() => {
    if (!selectedFile) return parsedFiles;
    const match = parsedFiles.filter(
      (file) => file.path === selectedFile || file.path.endsWith(`/${selectedFile}`),
    );
    return match.length > 0 ? match : parsedFiles;
  }, [parsedFiles, selectedFile]);

  if (!diff) {
    return (
      <div className="rounded-lg border border-dashed border-[#26314d] bg-[#0c1120] p-4 text-xs text-slate-400">
        No Shadow Git diff available for this selection.
      </div>
    );
  }

  return (
    <div className="flex flex-col gap-2.5">
      <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-[#26314d] bg-[#101524] px-3 py-2">
        <div className="flex flex-wrap items-center gap-2 text-xs">
          <span className="font-mono-code text-slate-300">
            {shortSha(diff.from_sha)} → {shortSha(diff.to_sha)}
          </span>
          <span className="rounded border border-[#26314d] bg-[#171e31] px-1.5 py-0.5 text-[10px] text-slate-300">
            {diff.files_changed.length} file{diff.files_changed.length === 1 ? "" : "s"}
          </span>
          {selectedFile && (
            <button
              type="button"
              onClick={() => setSelectedFile(null)}
              className="rounded border border-blue-500/40 bg-blue-500/15 px-1.5 py-0.5 text-[10px] text-blue-200 hover:bg-blue-500/25"
            >
              Filter: {selectedFile} ×
            </button>
          )}
        </div>
        <div className="inline-flex rounded-md border border-[#26314d] bg-[#080b14] p-0.5">
          <button
            type="button"
            onClick={() => setMode("unified")}
            className={`inline-flex items-center gap-1 rounded px-2 py-1 text-[11px] font-medium ${
              mode === "unified"
                ? "bg-blue-500/20 text-blue-200"
                : "text-slate-400 hover:text-slate-200"
            }`}
          >
            <Rows3 className="h-3 w-3" />
            Unified
          </button>
          <button
            type="button"
            onClick={() => setMode("split")}
            className={`inline-flex items-center gap-1 rounded px-2 py-1 text-[11px] font-medium ${
              mode === "split"
                ? "bg-violet-500/20 text-violet-200"
                : "text-slate-400 hover:text-slate-200"
            }`}
          >
            <Columns2 className="h-3 w-3" />
            Split
          </button>
        </div>
      </div>

      {diff.truncated && (
        <div className="flex items-center gap-2 rounded-lg border border-pink-500/40 bg-pink-500/12 px-3 py-2 text-xs text-pink-200">
          <AlertTriangle className="h-4 w-4 shrink-0 text-pink-400" />
          <span>
            Unified diff truncated to keep rendering fast (original size: {diff.total_bytes} bytes).
          </span>
        </div>
      )}

      {diff.files_changed.length > 0 && (
        <div className="flex flex-wrap gap-1.5">
          {diff.files_changed.map((change) => {
            const badge = fileBadge(change.status);
            const active = selectedFile === change.path;
            return (
              <button
                key={`${change.status}-${change.old_path ?? ""}-${change.path}`}
                type="button"
                onClick={() => setSelectedFile(active ? null : change.path)}
                className={`inline-flex items-center gap-1.5 rounded-md border px-2 py-1 font-mono-code text-[11px] ${
                  active
                    ? "border-blue-500/60 bg-blue-500/15 text-blue-100"
                    : "border-[#26314d] bg-[#101524] text-slate-300 hover:border-blue-500/40"
                }`}
              >
                <span className={`rounded border px-1 text-[10px] font-semibold ${badge.className}`}>
                  {badge.label}
                </span>
                <span>
                  {change.old_path ? `${change.old_path} → ${change.path}` : change.path}
                </span>
              </button>
            );
          })}
        </div>
      )}

      {!compact && diff.diff_stat.trim().length > 0 && (
        <pre className="overflow-x-auto rounded-lg border border-[#26314d] bg-[#0c1120] p-2.5 font-mono-code text-[11px] leading-relaxed text-slate-300">
          {diff.diff_stat}
        </pre>
      )}

      <div
        className={`overflow-auto rounded-lg border border-[#26314d] bg-[#080b14] ${
          compact ? "max-h-72" : "max-h-[58vh]"
        }`}
      >
        {visibleFiles.length === 0 ? (
          <div className="p-4 text-xs text-slate-400">No textual diff changes between snapshots.</div>
        ) : (
          visibleFiles.map((file) => {
            const splitRows = mode === "split" ? buildSplitRows(file.lines) : [];
            return (
              <div key={file.path} className="border-b border-[#26314d] last:border-b-0">
                {mode === "unified" ? (
                  <table className="w-full border-collapse font-mono-code text-[11px] leading-5">
                    <tbody>
                      {file.lines.map((line, idx) => (
                        <tr key={idx} className={lineClasses(line.kind)}>
                          <td className="w-10 select-none border-r border-[#1f2940] px-2 text-right text-slate-500">
                            {line.oldLine ?? ""}
                          </td>
                          <td className="w-10 select-none border-r border-[#1f2940] px-2 text-right text-slate-500">
                            {line.newLine ?? ""}
                          </td>
                          <td className="whitespace-pre px-3">{line.text}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                ) : (
                  <table className="w-full table-fixed border-collapse font-mono-code text-[11px] leading-5">
                    <tbody>
                      {splitRows.map((row, idx) => {
                        const shared =
                          row.left &&
                          row.right &&
                          (row.left.kind === "file" ||
                            row.left.kind === "hunk" ||
                            row.left.kind === "meta");
                        if (shared && row.left) {
                          return (
                            <tr key={idx} className={lineClasses(row.left.kind)}>
                              <td colSpan={4} className="whitespace-pre px-3">
                                {row.left.text}
                              </td>
                            </tr>
                          );
                        }
                        return (
                          <tr key={idx} className="border-b border-[#111827] last:border-b-0">
                            <td
                              className={`w-10 select-none border-r border-[#1f2940] px-2 text-right text-slate-500 ${
                                row.left ? lineClasses(row.left.kind) : "bg-[#0a0f1c]"
                              }`}
                            >
                              {row.left?.oldLine ?? ""}
                            </td>
                            <td
                              className={`w-[calc(50%-2.5rem)] overflow-hidden whitespace-pre border-r border-[#26314d] px-2 ${
                                row.left ? lineClasses(row.left.kind) : "bg-[#0a0f1c]"
                              }`}
                            >
                              {row.left?.text ?? ""}
                            </td>
                            <td
                              className={`w-10 select-none border-r border-[#1f2940] px-2 text-right text-slate-500 ${
                                row.right ? lineClasses(row.right.kind) : "bg-[#0a0f1c]"
                              }`}
                            >
                              {row.right?.newLine ?? ""}
                            </td>
                            <td
                              className={`w-[calc(50%-2.5rem)] overflow-hidden whitespace-pre px-2 ${
                                row.right ? lineClasses(row.right.kind) : "bg-[#0a0f1c]"
                              }`}
                            >
                              {row.right?.text ?? ""}
                            </td>
                          </tr>
                        );
                      })}
                    </tbody>
                  </table>
                )}
              </div>
            );
          })
        )}
      </div>
    </div>
  );
}
