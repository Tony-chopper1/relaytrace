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
        className: "border-[#065f46] bg-[rgba(16,185,129,0.08)] text-[#34d399]",
      };
    case "deleted":
      return {
        label: "D",
        className: "border-[#7f1d1d] bg-[rgba(239,68,68,0.08)] text-[#f87171]",
      };
    case "renamed":
      return {
        label: "R",
        className: "border-[#363640] bg-[#16161b] text-zinc-200",
      };
    case "copied":
      return {
        label: "C",
        className: "border-[#363640] bg-[#16161b] text-zinc-300",
      };
    case "modified":
      return {
        label: "M",
        className: "border-[#52525b] bg-zinc-900 text-zinc-100",
      };
    default:
      return {
        label: "?",
        className: "border-[#24242b] bg-[#16161b] text-zinc-400",
      };
  }
}

function lineClasses(kind: ParsedDiffLine["kind"]): string {
  switch (kind) {
    case "add":
      return "bg-[rgba(16,185,129,0.08)] text-[#34d399]";
    case "del":
      return "bg-[rgba(239,68,68,0.08)] text-[#f87171]";
    case "hunk":
      return "bg-zinc-900 text-zinc-300 border-y border-zinc-800 font-semibold";
    case "file":
      return "bg-[#16161b] text-zinc-100 font-semibold";
    case "meta":
      return "bg-[#0a0a0d] text-zinc-500";
    default:
      return "text-zinc-300";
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
      <div className="bg-carbon-panel rounded-lg border border-dashed border-[#363640] p-4 text-xs text-zinc-400">
        No Shadow Git diff available for this selection.
      </div>
    );
  }

  return (
    <div className="flex flex-col gap-2.5">
      <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-[#24242b] bg-[#101014] px-3 py-2">
        <div className="flex flex-wrap items-center gap-2 text-xs">
          <span className="font-mono-code text-zinc-200">
            {shortSha(diff.from_sha)} → {shortSha(diff.to_sha)}
          </span>
          <span className="rounded border border-[#24242b] bg-[#16161b] px-1.5 py-0.5 text-[10px] text-zinc-300">
            {diff.files_changed.length} file{diff.files_changed.length === 1 ? "" : "s"}
          </span>
          {selectedFile && (
            <button
              type="button"
              onClick={() => setSelectedFile(null)}
              className="rounded border border-zinc-600 bg-zinc-900 px-1.5 py-0.5 text-[10px] text-zinc-100 hover:bg-zinc-800"
            >
              Filter: {selectedFile} ×
            </button>
          )}
        </div>
        <div className="inline-flex rounded-md border border-[#24242b] bg-[#050506] p-0.5">
          <button
            type="button"
            onClick={() => setMode("unified")}
            className={`inline-flex items-center gap-1 rounded px-2 py-1 text-[11px] font-medium ${
              mode === "unified"
                ? "bg-zinc-800 text-zinc-50"
                : "text-zinc-500 hover:text-zinc-200"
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
                ? "bg-zinc-800 text-zinc-50"
                : "text-zinc-500 hover:text-zinc-200"
            }`}
          >
            <Columns2 className="h-3 w-3" />
            Split
          </button>
        </div>
      </div>

      {diff.truncated && (
        <div className="flex items-center gap-2 rounded-lg border border-[#363640] bg-[#16161b] px-3 py-2 text-xs text-zinc-200">
          <AlertTriangle className="h-4 w-4 shrink-0 text-zinc-300" />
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
                className={`inline-flex items-center gap-1.5 rounded-md border px-2 py-1 font-mono-code text-[11px] transition-colors ${
                  active
                    ? "border-zinc-400 bg-zinc-800 text-zinc-50"
                    : "border-[#24242b] bg-[#101014] text-zinc-300 hover:border-[#363640] hover:bg-[#1d1d24]"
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
        <pre className="overflow-x-auto rounded-lg border border-[#24242b] bg-[#0a0a0d] p-2.5 font-mono-code text-[11px] leading-relaxed text-zinc-300">
          {diff.diff_stat}
        </pre>
      )}

      <div
        className={`overflow-auto rounded-lg border border-[#24242b] bg-[#050506] ${
          compact ? "max-h-72" : "max-h-[58vh]"
        }`}
      >
        {visibleFiles.length === 0 ? (
          <div className="p-4 text-xs text-zinc-400">No textual diff changes between snapshots.</div>
        ) : (
          visibleFiles.map((file) => {
            const splitRows = mode === "split" ? buildSplitRows(file.lines) : [];
            return (
              <div key={file.path} className="border-b border-[#24242b] last:border-b-0">
                {mode === "unified" ? (
                  <table className="w-full border-collapse font-mono-code text-[11px] leading-5">
                    <tbody>
                      {file.lines.map((line, idx) => (
                        <tr key={idx} className={lineClasses(line.kind)}>
                          <td className="w-10 select-none border-r border-[#1c1c22] px-2 text-right text-zinc-600">
                            {line.oldLine ?? ""}
                          </td>
                          <td className="w-10 select-none border-r border-[#1c1c22] px-2 text-right text-zinc-600">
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
                          <tr key={idx} className="border-b border-[#141418] last:border-b-0">
                            <td
                              className={`w-10 select-none border-r border-[#1c1c22] px-2 text-right text-zinc-600 ${
                                row.left ? lineClasses(row.left.kind) : "bg-[#0a0a0d]"
                              }`}
                            >
                              {row.left?.oldLine ?? ""}
                            </td>
                            <td
                              className={`w-[calc(50%-2.5rem)] overflow-hidden whitespace-pre border-r border-[#24242b] px-2 ${
                                row.left ? lineClasses(row.left.kind) : "bg-[#0a0a0d]"
                              }`}
                            >
                              {row.left?.text ?? ""}
                            </td>
                            <td
                              className={`w-10 select-none border-r border-[#1c1c22] px-2 text-right text-zinc-600 ${
                                row.right ? lineClasses(row.right.kind) : "bg-[#0a0a0d]"
                              }`}
                            >
                              {row.right?.newLine ?? ""}
                            </td>
                            <td
                              className={`w-[calc(50%-2.5rem)] overflow-hidden whitespace-pre px-2 ${
                                row.right ? lineClasses(row.right.kind) : "bg-[#0a0a0d]"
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
