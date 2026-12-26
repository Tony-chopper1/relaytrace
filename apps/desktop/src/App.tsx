import { useCallback, useEffect, useRef, useState } from "react";
import { AlertCircle, CheckCircle2, Keyboard } from "lucide-react";
import { ApprovalQueueView } from "./components/ApprovalQueueView";
import { LineageGraphView } from "./components/LineageGraphView";
import { Sidebar, type NavTab } from "./components/Sidebar";
import { SnapshotsView } from "./components/SnapshotsView";
import { TopBar } from "./components/TopBar";
import { WebHandoffView } from "./components/WebHandoffView";
import {
  decideReview,
  formatIpcError,
  getAppInfo,
  getHandoffDetail,
  getProjectOverview,
  getSnapshotDiff,
  initProject,
  listProjects,
  takeSnapshot,
} from "./lib/ipc";
import type {
  AppInfo,
  DiffResult,
  HandoffDetailDto,
  Project,
  ProjectOverviewDto,
} from "./lib/types";

interface Toast {
  tone: "success" | "error";
  message: string;
}

export function App() {
  const [appInfo, setAppInfo] = useState<AppInfo | null>(null);
  const [projects, setProjects] = useState<Project[]>([]);
  const [selectedProjectId, setSelectedProjectId] = useState<string | null>(null);
  const [overview, setOverview] = useState<ProjectOverviewDto | null>(null);
  const [activeTab, setActiveTab] = useState<NavTab>("queue");

  const [selectedReviewId, setSelectedReviewId] = useState<string | null>(null);
  const [handoffDetail, setHandoffDetail] = useState<HandoffDetailDto | null>(null);
  const [loadingDetail, setLoadingDetail] = useState(false);
  const [instructions, setInstructions] = useState("");
  const [deciding, setDeciding] = useState(false);

  const [selectedSnapshotId, setSelectedSnapshotId] = useState<string | null>(null);
  const [fromSnapshotId, setFromSnapshotId] = useState<string | null>(null);
  const [snapshotDiff, setSnapshotDiff] = useState<DiffResult | null>(null);
  const [loadingDiff, setLoadingDiff] = useState(false);

  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [errorBanner, setErrorBanner] = useState<string | null>(null);
  const [toast, setToast] = useState<Toast | null>(null);

  const editorRef = useRef<HTMLTextAreaElement | null>(null);

  const pushToast = useCallback((tone: Toast["tone"], message: string) => {
    setToast({ tone, message });
    window.setTimeout(() => {
      setToast((current) => (current?.message === message ? null : current));
    }, 3500);
  }, []);

  const loadOverview = useCallback(async (projectId: string) => {
    setBusy(true);
    setErrorBanner(null);
    try {
      const data = await getProjectOverview(projectId);
      setOverview(data);
      setSelectedReviewId((prev) =>
        prev && data.pending_reviews.some((c) => c.review.id === prev)
          ? prev
          : (data.pending_reviews[0]?.review.id ?? null),
      );
      setSelectedSnapshotId((prev) =>
        prev && data.snapshots.some((s) => s.id === prev)
          ? prev
          : (data.snapshots[0]?.id ?? null),
      );
    } catch (err) {
      setErrorBanner(formatIpcError(err));
    } finally {
      setBusy(false);
    }
  }, []);

  const bootstrap = useCallback(async () => {
    setLoading(true);
    setErrorBanner(null);
    try {
      const [info, projectList] = await Promise.all([getAppInfo(), listProjects()]);
      setAppInfo(info);
      setProjects(projectList);
      if (projectList.length > 0) {
        const nextId = projectList[0].id;
        setSelectedProjectId(nextId);
        await loadOverview(nextId);
      }
    } catch (err) {
      setErrorBanner(formatIpcError(err));
    } finally {
      setLoading(false);
    }
  }, [loadOverview]);

  useEffect(() => {
    void bootstrap();
  }, [bootstrap]);

  useEffect(() => {
    if (!overview || !selectedReviewId) {
      setHandoffDetail(null);
      setInstructions("");
      return;
    }
    const card = overview.pending_reviews.find((c) => c.review.id === selectedReviewId);
    if (!card) {
      setHandoffDetail(null);
      return;
    }
    setInstructions(card.review.proposed_instructions);

    let cancelled = false;
    setLoadingDetail(true);
    getHandoffDetail(overview.project.id, card.handoff.id)
      .then((detail) => {
        if (!cancelled) setHandoffDetail(detail);
      })
      .catch((err) => {
        if (!cancelled) setErrorBanner(formatIpcError(err));
      })
      .finally(() => {
        if (!cancelled) setLoadingDetail(false);
      });
    return () => {
      cancelled = true;
    };
  }, [overview, selectedReviewId]);

  useEffect(() => {
    if (!overview || !selectedSnapshotId || activeTab !== "snapshots") {
      return;
    }
    let cancelled = false;
    setLoadingDiff(true);
    getSnapshotDiff(overview.project.id, selectedSnapshotId, fromSnapshotId)
      .then((diff) => {
        if (!cancelled) setSnapshotDiff(diff);
      })
      .catch((err) => {
        if (!cancelled) setErrorBanner(formatIpcError(err));
      })
      .finally(() => {
        if (!cancelled) setLoadingDiff(false);
      });
    return () => {
      cancelled = true;
    };
  }, [overview, selectedSnapshotId, fromSnapshotId, activeTab]);

  const handleSelectProject = async (projectId: string) => {
    setSelectedProjectId(projectId);
    setFromSnapshotId(null);
    await loadOverview(projectId);
  };

  const handleRegisterProject = async (rootPath: string, name?: string) => {
    setBusy(true);
    setErrorBanner(null);
    try {
      const project = await initProject(rootPath, name);
      const updated = await listProjects();
      setProjects(updated);
      setSelectedProjectId(project.id);
      await loadOverview(project.id);
      pushToast("success", `Registered project "${project.name}"`);
    } catch (err) {
      const message = formatIpcError(err);
      setErrorBanner(message);
      pushToast("error", message);
    } finally {
      setBusy(false);
    }
  };

  const handleQuickSnapshot = useCallback(async () => {
    if (!selectedProjectId) return;
    setBusy(true);
    setErrorBanner(null);
    try {
      const snap = await takeSnapshot(selectedProjectId, null, "desktop checkpoint");
      await loadOverview(selectedProjectId);
      setSelectedSnapshotId(snap.id);
      pushToast("success", `Captured snapshot ${snap.commit_sha.slice(0, 8)}`);
    } catch (err) {
      const message = formatIpcError(err);
      setErrorBanner(message);
      pushToast("error", message);
    } finally {
      setBusy(false);
    }
  }, [selectedProjectId, loadOverview, pushToast]);

  const handleRefresh = useCallback(async () => {
    try {
      const updated = await listProjects();
      setProjects(updated);
      if (selectedProjectId) {
        await loadOverview(selectedProjectId);
      }
      pushToast("success", "Refreshed workspace state");
    } catch (err) {
      setErrorBanner(formatIpcError(err));
    }
  }, [selectedProjectId, loadOverview, pushToast]);

  const handleDecide = useCallback(
    async (decision: "approved" | "edited" | "rejected") => {
      if (!selectedReviewId || !selectedProjectId || deciding) return;
      setDeciding(true);
      setErrorBanner(null);
      try {
        const finalText =
          decision === "edited"
            ? instructions
            : decision === "approved"
              ? instructions.trim() || null
              : null;
        await decideReview(selectedReviewId, decision, finalText, null);
        await loadOverview(selectedProjectId);
        pushToast("success", `Review marked as ${decision}`);
      } catch (err) {
        const message = formatIpcError(err);
        setErrorBanner(message);
        pushToast("error", message);
      } finally {
        setDeciding(false);
      }
    },
    [selectedReviewId, selectedProjectId, deciding, instructions, loadOverview, pushToast],
  );

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null;
      const tag = target?.tagName.toLowerCase();
      const isEditing =
        tag === "input" || tag === "textarea" || tag === "select" || target?.isContentEditable;

      if ((event.ctrlKey && event.key.toLowerCase() === "r") || event.key === "F5") {
        event.preventDefault();
        void handleRefresh();
        return;
      }

      if (isEditing || event.metaKey || event.ctrlKey || event.altKey) {
        return;
      }

      switch (event.key) {
        case "1":
          setActiveTab("queue");
          break;
        case "2":
          setActiveTab("snapshots");
          break;
        case "3":
          setActiveTab("graph");
          break;
        case "4":
          setActiveTab("export");
          break;
        case "j":
        case "ArrowDown": {
          if (activeTab === "queue" && overview && overview.pending_reviews.length > 0) {
            event.preventDefault();
            const idx = overview.pending_reviews.findIndex(
              (c) => c.review.id === selectedReviewId,
            );
            const next = (idx + 1) % overview.pending_reviews.length;
            setSelectedReviewId(overview.pending_reviews[next].review.id);
          } else if (activeTab === "snapshots" && overview && overview.snapshots.length > 0) {
            event.preventDefault();
            const idx = overview.snapshots.findIndex((s) => s.id === selectedSnapshotId);
            const next = (idx + 1) % overview.snapshots.length;
            setSelectedSnapshotId(overview.snapshots[next].id);
            setFromSnapshotId(null);
          }
          break;
        }
        case "k":
        case "ArrowUp": {
          if (activeTab === "queue" && overview && overview.pending_reviews.length > 0) {
            event.preventDefault();
            const idx = overview.pending_reviews.findIndex(
              (c) => c.review.id === selectedReviewId,
            );
            const prev =
              (idx - 1 + overview.pending_reviews.length) % overview.pending_reviews.length;
            setSelectedReviewId(overview.pending_reviews[prev].review.id);
          } else if (activeTab === "snapshots" && overview && overview.snapshots.length > 0) {
            event.preventDefault();
            const idx = overview.snapshots.findIndex((s) => s.id === selectedSnapshotId);
            const prev = (idx - 1 + overview.snapshots.length) % overview.snapshots.length;
            setSelectedSnapshotId(overview.snapshots[prev].id);
            setFromSnapshotId(null);
          }
          break;
        }
        case "a":
          if (activeTab === "queue" && selectedReviewId) {
            event.preventDefault();
            void handleDecide("approved");
          }
          break;
        case "e":
          if (activeTab === "queue" && selectedReviewId && editorRef.current) {
            event.preventDefault();
            editorRef.current.focus();
          }
          break;
        case "r":
          if (activeTab === "queue" && selectedReviewId) {
            event.preventDefault();
            void handleDecide("rejected");
          }
          break;
        default:
          break;
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [
    activeTab,
    overview,
    selectedReviewId,
    selectedSnapshotId,
    handleDecide,
    handleRefresh,
  ]);

  return (
    <div className="flex h-screen w-screen overflow-hidden bg-[#050506] text-zinc-100">
      <Sidebar
        projects={projects}
        selectedProjectId={selectedProjectId}
        onSelectProject={(id) => void handleSelectProject(id)}
        onRegisterProject={handleRegisterProject}
        activeTab={activeTab}
        onSelectTab={setActiveTab}
        pendingCount={overview?.pending_reviews.length ?? 0}
        snapshotCount={overview?.snapshots.length ?? 0}
        appInfo={appInfo}
        busy={busy}
      />

      <div className="flex min-w-0 flex-1 flex-col">
        <TopBar
          project={overview?.project ?? null}
          latestSnapshot={overview?.latest_snapshot ?? null}
          onQuickSnapshot={() => void handleQuickSnapshot()}
          onRefresh={() => void handleRefresh()}
          busy={busy}
        />

        {errorBanner && (
          <div
            role="alert"
            className="flex items-center justify-between gap-2 border-b border-[#7f1d1d] bg-[rgba(239,68,68,0.08)] px-5 py-2 text-xs text-[#f87171]"
          >
            <span className="flex items-center gap-2">
              <AlertCircle className="h-4 w-4 shrink-0 text-[#f87171]" />
              {errorBanner}
            </span>
            <button
              type="button"
              onClick={() => setErrorBanner(null)}
              className="rounded border border-[#7f1d1d] px-2 py-0.5 text-[11px] text-[#f87171] hover:bg-[rgba(239,68,68,0.14)]"
            >
              Dismiss
            </button>
          </div>
        )}

        <main className="bg-tech-grid min-h-0 flex-1 overflow-hidden">
          {loading ? (
            <div className="flex h-full items-center justify-center text-xs text-zinc-400">
              Loading RelayTrace workspace...
            </div>
          ) : !overview ? (
            <div className="flex h-full items-center justify-center p-8">
              <div className="bg-carbon-panel max-w-md rounded-xl border border-dashed border-[#363640] p-6 text-center">
                <h1 className="text-sm font-semibold text-zinc-100">Welcome to RelayTrace</h1>
                <p className="mt-2 text-xs text-zinc-400">
                  Register a local project folder from the sidebar to start capturing Shadow Git
                  snapshots and gating AI agent handoffs.
                </p>
              </div>
            </div>
          ) : activeTab === "queue" ? (
            <ApprovalQueueView
              pendingReviews={overview.pending_reviews}
              selectedReviewId={selectedReviewId}
              onSelectReview={setSelectedReviewId}
              handoffDetail={handoffDetail}
              loadingDetail={loadingDetail}
              instructions={instructions}
              onInstructionsChange={setInstructions}
              editorRef={editorRef}
              onDecide={handleDecide}
              deciding={deciding}
              recentHandoffs={overview.recent_handoffs}
              tasks={overview.tasks}
            />
          ) : activeTab === "snapshots" ? (
            <SnapshotsView
              snapshots={overview.snapshots}
              selectedSnapshotId={selectedSnapshotId}
              onSelectSnapshot={(id) => {
                setSelectedSnapshotId(id);
                setFromSnapshotId(null);
              }}
              fromSnapshotId={fromSnapshotId}
              onChangeFromSnapshot={setFromSnapshotId}
              diff={snapshotDiff}
              loadingDiff={loadingDiff}
            />
          ) : activeTab === "graph" ? (
            <LineageGraphView
              projectId={overview.project.id}
              tasks={overview.tasks}
              onNotify={pushToast}
            />
          ) : (
            <WebHandoffView
              projectId={overview.project.id}
              handoffs={overview.recent_handoffs}
              tasks={overview.tasks}
              onRefreshOverview={() => loadOverview(overview.project.id)}
              onJumpToQueue={() => setActiveTab("queue")}
              onNotify={pushToast}
            />
          )}
        </main>

        <footer className="flex h-9 shrink-0 items-center justify-between border-t border-[#24242b] bg-[#0a0a0d] px-5 text-[10px] text-zinc-400">
          <div className="flex items-center gap-2">
            <Keyboard className="h-3.5 w-3.5 text-zinc-300" />
            <span>
              <kbd className="rounded border border-[#24242b] bg-[#050506] px-1 text-zinc-300">
                1-4
              </kbd>{" "}
              Tabs ·{" "}
              <kbd className="rounded border border-[#24242b] bg-[#050506] px-1 text-zinc-300">
                j/k
              </kbd>{" "}
              Navigate ·{" "}
              <kbd className="rounded border border-[#24242b] bg-[#050506] px-1 text-zinc-300">
                A
              </kbd>{" "}
              Approve ·{" "}
              <kbd className="rounded border border-[#24242b] bg-[#050506] px-1 text-zinc-300">
                E
              </kbd>{" "}
              Edit ·{" "}
              <kbd className="rounded border border-[#24242b] bg-[#050506] px-1 text-zinc-300">
                R
              </kbd>{" "}
              Reject ·{" "}
              <kbd className="rounded border border-[#24242b] bg-[#050506] px-1 text-zinc-300">
                Ctrl+R
              </kbd>{" "}
              Refresh
            </span>
          </div>
          <span className="font-mono-code text-zinc-500">Monochrome · Low-GPU</span>
        </footer>
      </div>

      {toast && (
        <div
          role="status"
          aria-live="polite"
          className={`fixed right-5 bottom-12 z-50 flex items-center gap-2 rounded-lg border px-3.5 py-2 text-xs font-medium ${
            toast.tone === "success"
              ? "border-[#065f46] bg-[#101014] text-[#34d399]"
              : "border-[#7f1d1d] bg-[#101014] text-[#f87171]"
          }`}
        >
          {toast.tone === "success" ? (
            <CheckCircle2 className="h-4 w-4 text-[#34d399]" />
          ) : (
            <AlertCircle className="h-4 w-4 text-[#f87171]" />
          )}
          {toast.message}
        </div>
      )}
    </div>
  );
}
