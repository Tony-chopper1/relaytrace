import { useEffect, useMemo, useRef, useState } from "react";
import {
  AlertCircle,
  ArrowLeft,
  Code2,
  Copy,
  GitBranch,
  Maximize2,
  ZoomIn,
  ZoomOut,
} from "lucide-react";
import { formatIpcError, getProjectGraph } from "../lib/ipc";
import type { GraphOutput, TaskWithMetricsDto } from "../lib/types";

type MermaidApi = typeof import("mermaid").default;

let mermaidLoader: Promise<MermaidApi> | null = null;
let renderCounter = 0;

function loadMermaid(): Promise<MermaidApi> {
  if (!mermaidLoader) {
    mermaidLoader = import("mermaid")
      .then((mod) => {
        const mermaid = mod.default;
        mermaid.initialize({
          startOnLoad: false,
          securityLevel: "strict",
          theme: "dark",
          themeVariables: {
            darkMode: true,
            background: "#080b14",
            primaryColor: "#1e3a8a",
            primaryTextColor: "#eff6ff",
            primaryBorderColor: "#3b82f6",
            secondaryColor: "#4c1d95",
            tertiaryColor: "#0f172a",
            lineColor: "#64748b",
            fontFamily: "ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace",
          },
        });
        return mermaid;
      })
      .catch((err: unknown) => {
        mermaidLoader = null;
        throw err;
      });
  }
  return mermaidLoader;
}

interface LineageGraphViewProps {
  projectId: string;
  tasks: TaskWithMetricsDto[];
  onNotify: (tone: "success" | "error", message: string) => void;
}

export function LineageGraphView({ projectId, tasks, onNotify }: LineageGraphViewProps) {
  const [zoomMode, setZoomMode] = useState<"project" | "task">("project");
  const [selectedTaskId, setSelectedTaskId] = useState<string | null>(tasks[0]?.task.id ?? null);
  const [graph, setGraph] = useState<GraphOutput | null>(null);
  const [loading, setLoading] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [renderError, setRenderError] = useState<string | null>(null);
  const [scale, setScale] = useState(1);
  const [showRaw, setShowRaw] = useState(false);

  const svgContainerRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (tasks.length === 0) {
      setSelectedTaskId(null);
      setZoomMode("project");
      return;
    }
    setSelectedTaskId((prev) =>
      prev && tasks.some((item) => item.task.id === prev) ? prev : tasks[0].task.id,
    );
  }, [tasks]);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setLoadError(null);
    const targetTaskId = zoomMode === "task" ? selectedTaskId : null;
    getProjectGraph(projectId, targetTaskId)
      .then((output) => {
        if (!cancelled) setGraph(output);
      })
      .catch((err) => {
        if (!cancelled) setLoadError(formatIpcError(err));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [projectId, zoomMode, selectedTaskId]);

  const taskByMermaidId = useMemo(() => {
    const map = new Map<string, string>();
    if (!graph) return map;
    for (const node of graph.nodes) {
      if (node.node_type === "task") {
        map.set(node.mermaid_id, node.id);
      }
    }
    return map;
  }, [graph]);

  useEffect(() => {
    const container = svgContainerRef.current;
    if (!container) return;
    if (!graph || graph.nodes.length === 0) {
      container.innerHTML = "";
      setRenderError(null);
      return;
    }

    let cancelled = false;
    renderCounter += 1;
    const renderId = `rt-mermaid-${renderCounter}`;
    setRenderError(null);

    loadMermaid()
      .then((mermaid) => mermaid.render(renderId, graph.mermaid))
      .then(({ svg }) => {
        if (cancelled || !svgContainerRef.current) return;
        svgContainerRef.current.innerHTML = svg;
        const svgEl = svgContainerRef.current.querySelector("svg");
        if (svgEl) {
          svgEl.style.maxWidth = "none";
          svgEl.style.height = "auto";
        }
      })
      .catch((err: unknown) => {
        if (cancelled) return;
        if (svgContainerRef.current) {
          svgContainerRef.current.innerHTML = "";
        }
        setRenderError(err instanceof Error ? err.message : "Failed to render Mermaid SVG");
      });

    return () => {
      cancelled = true;
    };
  }, [graph]);

  const handleSvgClick = (event: React.MouseEvent<HTMLDivElement>) => {
    const target = event.target as HTMLElement | null;
    const nodeGroup = target?.closest("g.node");
    if (!nodeGroup?.id) return;
    for (const [mermaidId, taskId] of taskByMermaidId.entries()) {
      if (nodeGroup.id.includes(mermaidId)) {
        setSelectedTaskId(taskId);
        setZoomMode("task");
        return;
      }
    }
  };

  const handleCopyMermaid = async () => {
    if (!graph) return;
    try {
      await navigator.clipboard.writeText(graph.mermaid);
      onNotify("success", "Copied Mermaid graph source");
    } catch {
      onNotify("error", "Clipboard unavailable — toggle Raw Source to copy manually");
    }
  };

  const clampScale = (next: number) => Math.max(0.5, Math.min(2, Number(next.toFixed(2))));

  if (tasks.length === 0) {
    return (
      <div className="flex h-full items-center justify-center p-8">
        <div className="max-w-md rounded-xl border border-dashed border-[#26314d] bg-[#101524] p-6 text-center">
          <GitBranch className="mx-auto mb-2 h-8 w-8 text-violet-400" />
          <h2 className="text-sm font-semibold text-slate-100">No Lineage Data Yet</h2>
          <p className="mt-1 text-xs text-slate-400">
            Create a task via MCP or <code className="font-mono-code">relaytrace task create</code>{" "}
            to populate the dual-zoom Mermaid lineage graph.
          </p>
        </div>
      </div>
    );
  }

  const summary = graph?.summary;

  return (
    <div className="flex h-full min-h-0 flex-col gap-3 overflow-hidden p-4">
      {/* KPI Summary Strip */}
      <div className="grid shrink-0 grid-cols-2 gap-2.5 lg:grid-cols-6">
        <div className="rounded-lg border border-[#26314d] bg-[#101524] px-3 py-2">
          <div className="text-[10px] text-slate-400 uppercase">Progress</div>
          <div className="mt-0.5 text-sm font-semibold text-blue-200">
            {summary?.overall_progress_pct ?? 0}%
          </div>
          <div className="mt-1 h-1.5 w-full overflow-hidden rounded bg-[#080b14]">
            <div
              className="h-full bg-gradient-to-r from-blue-500 via-violet-500 to-pink-500"
              style={{ width: `${Math.min(100, Math.max(0, summary?.overall_progress_pct ?? 0))}%` }}
            />
          </div>
        </div>

        <div className="rounded-lg border border-[#26314d] bg-[#101524] px-3 py-2">
          <div className="text-[10px] text-slate-400 uppercase">Tasks</div>
          <div className="mt-0.5 text-sm font-semibold text-slate-100">
            {summary?.completed_tasks ?? 0} / {summary?.total_tasks ?? 0}
          </div>
          <div className="text-[10px] text-slate-500">completed / total</div>
        </div>

        <div className="rounded-lg border border-[#26314d] bg-[#101524] px-3 py-2">
          <div className="text-[10px] text-slate-400 uppercase">Prompts / Errors</div>
          <div className="mt-0.5 flex items-center gap-1.5 text-sm font-semibold">
            <span className="text-violet-300">{summary?.total_prompts ?? 0}</span>
            <span className="text-slate-600">/</span>
            <span className="text-red-300">{summary?.total_errors ?? 0}</span>
          </div>
          <div className="text-[10px] text-slate-500">total logged</div>
        </div>

        <div className="rounded-lg border border-[#26314d] bg-[#101524] px-3 py-2">
          <div className="text-[10px] text-slate-400 uppercase">Telemetry Trust</div>
          <div className="mt-0.5 flex items-center gap-1.5 text-sm font-semibold">
            <span className="text-emerald-300">{summary?.hook_verified_events ?? 0}</span>
            <span className="text-slate-600">/</span>
            <span className="text-violet-300">{summary?.self_reported_events ?? 0}</span>
          </div>
          <div className="text-[10px] text-slate-500">hook / self-reported</div>
        </div>

        <div className="rounded-lg border border-[#26314d] bg-[#101524] px-3 py-2">
          <div className="text-[10px] text-slate-400 uppercase">Handoffs</div>
          <div className="mt-0.5 text-sm font-semibold text-violet-200">
            {summary?.total_handoffs ?? 0}
          </div>
          <div className="text-[10px] text-slate-500">snapshots chained</div>
        </div>

        <div className="rounded-lg border border-[#26314d] bg-[#101524] px-3 py-2">
          <div className="text-[10px] text-slate-400 uppercase">Pending Reviews</div>
          <div className="mt-0.5 text-sm font-semibold text-pink-300">
            {summary?.pending_reviews ?? 0}
          </div>
          <div className="text-[10px] text-slate-500">awaiting gate</div>
        </div>
      </div>

      {/* Dual-Zoom Toolbar */}
      <div className="flex shrink-0 flex-wrap items-center justify-between gap-2 rounded-lg border border-[#26314d] bg-[#101524] px-3 py-2">
        <div className="flex flex-wrap items-center gap-2">
          {zoomMode === "task" && (
            <button
              type="button"
              onClick={() => setZoomMode("project")}
              className="inline-flex items-center gap-1 rounded-md border border-[#26314d] bg-[#171e31] px-2.5 py-1 text-xs text-slate-200 hover:border-blue-500/50"
            >
              <ArrowLeft className="h-3.5 w-3.5" />
              Project Overview
            </button>
          )}
          <div className="inline-flex rounded-md border border-[#26314d] bg-[#080b14] p-0.5">
            <button
              type="button"
              onClick={() => setZoomMode("project")}
              className={`rounded px-2.5 py-1 text-xs font-medium ${
                zoomMode === "project"
                  ? "bg-blue-500/20 text-blue-200"
                  : "text-slate-400 hover:text-slate-200"
              }`}
            >
              Project Overview
            </button>
            <button
              type="button"
              onClick={() => setZoomMode("task")}
              disabled={!selectedTaskId}
              className={`rounded px-2.5 py-1 text-xs font-medium disabled:opacity-40 ${
                zoomMode === "task"
                  ? "bg-violet-500/20 text-violet-200"
                  : "text-slate-400 hover:text-slate-200"
              }`}
            >
              Task Drilldown
            </button>
          </div>
          <label htmlFor="graph-task-select" className="sr-only">
            Select task for drilldown
          </label>
          <select
            id="graph-task-select"
            value={selectedTaskId ?? ""}
            onChange={(e) => {
              const id = e.target.value;
              setSelectedTaskId(id || null);
              if (id) setZoomMode("task");
            }}
            className="max-w-xs rounded-md border border-[#26314d] bg-[#080b14] px-2.5 py-1 text-xs text-slate-200 focus:border-violet-500 focus:outline-none"
          >
            {tasks.map(({ task }) => (
              <option key={task.id} value={task.id}>
                [{task.status}] {task.title}
              </option>
            ))}
          </select>
        </div>

        <div className="flex items-center gap-1.5">
          <div className="inline-flex items-center rounded-md border border-[#26314d] bg-[#080b14]">
            <button
              type="button"
              onClick={() => setScale((prev) => clampScale(prev - 0.15))}
              className="p-1.5 text-slate-300 hover:text-white"
              title="Zoom out"
              aria-label="Zoom out"
            >
              <ZoomOut className="h-3.5 w-3.5" />
            </button>
            <button
              type="button"
              onClick={() => setScale(1)}
              className="inline-flex items-center gap-1 border-x border-[#26314d] px-2 py-1 font-mono-code text-[11px] text-slate-300 hover:text-white"
              title="Reset zoom to 100%"
            >
              <Maximize2 className="h-3 w-3" />
              {Math.round(scale * 100)}%
            </button>
            <button
              type="button"
              onClick={() => setScale((prev) => clampScale(prev + 0.15))}
              className="p-1.5 text-slate-300 hover:text-white"
              title="Zoom in"
              aria-label="Zoom in"
            >
              <ZoomIn className="h-3.5 w-3.5" />
            </button>
          </div>
          <button
            type="button"
            onClick={() => void handleCopyMermaid()}
            disabled={!graph}
            className="inline-flex items-center gap-1 rounded-md border border-blue-500/40 bg-blue-500/15 px-2.5 py-1 text-xs font-medium text-blue-200 hover:bg-blue-500/25 disabled:opacity-50"
          >
            <Copy className="h-3.5 w-3.5" />
            Copy Mermaid
          </button>
          <button
            type="button"
            onClick={() => setShowRaw((prev) => !prev)}
            className="inline-flex items-center gap-1 rounded-md border border-[#26314d] bg-[#171e31] px-2.5 py-1 text-xs font-medium text-slate-200 hover:border-violet-500/50"
          >
            <Code2 className="h-3.5 w-3.5" />
            {showRaw ? "Hide Source" : "Raw Source"}
          </button>
        </div>
      </div>

      {/* Main SVG Viewport + Node Explorer */}
      <div className="flex min-h-0 flex-1 gap-3 overflow-hidden">
        <div className="flex min-w-0 flex-1 flex-col gap-2 overflow-hidden">
          {loadError && (
            <div className="flex items-center gap-2 rounded-lg border border-red-500/40 bg-red-500/15 px-3 py-2 text-xs text-red-200">
              <AlertCircle className="h-4 w-4 shrink-0 text-red-400" />
              {loadError}
            </div>
          )}

          {renderError && (
            <div className="rounded-lg border border-pink-500/40 bg-pink-500/12 px-3 py-2 text-xs text-pink-200">
              Mermaid render error: {renderError}. Inspect the raw source below.
            </div>
          )}

          <div className="min-h-0 flex-1 overflow-auto rounded-xl border border-[#26314d] bg-[#080b14] p-4">
            {loading ? (
              <div className="flex h-full items-center justify-center text-xs text-slate-400">
                Building lineage graph...
              </div>
            ) : (
              <div
                onClick={handleSvgClick}
                className="origin-top-left cursor-pointer"
                style={{ transform: `scale(${scale})` }}
                ref={svgContainerRef}
              />
            )}
          </div>

          {(showRaw || renderError) && graph && (
            <pre className="max-h-48 shrink-0 overflow-auto rounded-lg border border-[#26314d] bg-[#0c1120] p-3 font-mono-code text-[11px] leading-relaxed text-slate-300">
              {graph.mermaid}
            </pre>
          )}
        </div>

        {/* Node Explorer Side Panel */}
        <aside className="flex w-72 shrink-0 flex-col overflow-hidden rounded-xl border border-[#26314d] bg-[#101524]">
          <div className="border-b border-[#26314d] px-3 py-2.5 text-[10px] font-semibold tracking-wider text-slate-400 uppercase">
            Nodes ({graph?.nodes.length ?? 0}) · Edges ({graph?.edges.length ?? 0})
          </div>
          <div className="min-h-0 flex-1 space-y-1.5 overflow-y-auto p-2.5">
            {graph?.nodes.map((node) => {
              const isTask = node.node_type === "task";
              const cleanLabel = node.label.replace(/<br\/>/g, " · ");
              const badgeClass =
                node.node_type === "task"
                  ? "border-blue-500/40 bg-blue-500/15 text-blue-200"
                  : node.node_type === "event"
                    ? "border-violet-500/40 bg-violet-500/15 text-violet-200"
                    : node.node_type === "snapshot"
                      ? "border-sky-500/40 bg-sky-500/15 text-sky-200"
                      : node.node_type === "handoff"
                        ? "border-pink-500/40 bg-pink-500/15 text-pink-200"
                        : "border-emerald-500/40 bg-emerald-500/15 text-emerald-200";
              return (
                <button
                  key={`${node.node_type}-${node.id}`}
                  type="button"
                  disabled={!isTask}
                  onClick={() => {
                    if (isTask) {
                      setSelectedTaskId(node.id);
                      setZoomMode("task");
                    }
                  }}
                  className={`w-full rounded-lg border border-[#26314d] bg-[#171e31] p-2 text-left text-xs ${
                    isTask ? "hover:border-blue-500/50 cursor-pointer" : "cursor-default opacity-90"
                  }`}
                >
                  <div className="flex items-center justify-between gap-2">
                    <span className={`rounded border px-1.5 py-0.5 text-[9px] font-semibold uppercase ${badgeClass}`}>
                      {node.node_type}
                    </span>
                    <span className="font-mono-code text-[10px] text-slate-500">
                      {node.mermaid_id}
                    </span>
                  </div>
                  <div className="mt-1 line-clamp-2 text-[11px] text-slate-200">{cleanLabel}</div>
                </button>
              );
            })}
          </div>
        </aside>
      </div>
    </div>
  );
}
