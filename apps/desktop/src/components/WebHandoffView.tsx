import { useEffect, useState, type FormEvent } from "react";
import {
  ArrowRight,
  Copy,
  Download,
  FileJson,
  Globe,
  Play,
  Send,
  ShieldCheck,
  Terminal,
} from "lucide-react";
import {
  exportTrajectories,
  formatIpcError,
  getHandoffPacket,
  runLocalVerification,
  submitWebReview,
} from "../lib/ipc";
import type {
  ExportTrajectoriesDto,
  HandoffSummaryDto,
  TaskWithMetricsDto,
  Verification,
} from "../lib/types";

interface WebHandoffViewProps {
  projectId: string;
  handoffs: HandoffSummaryDto[];
  tasks: TaskWithMetricsDto[];
  onRefreshOverview: () => Promise<void>;
  onJumpToQueue: () => void;
  onNotify: (tone: "success" | "error", message: string) => void;
}

const VERIFY_PRESETS: Array<{ label: string; program: string; args: string }> = [
  { label: "git status", program: "git", args: "status --short" },
  { label: "cargo test", program: "cargo", args: "test" },
  { label: "cargo clippy", program: "cargo", args: "clippy --all-targets -- -D warnings" },
  { label: "npm run build", program: "npm", args: "run build" },
];

const REVIEWER_PRESETS = ["chatgpt-web", "claude-web", "gemini-web"];

function parseExpectedFiles(raw: string): string[] {
  return raw
    .split(/[\r\n,]+/)
    .map((item) => item.trim())
    .filter((item) => item.length > 0);
}

function parseCommandArgs(raw: string): string[] {
  const args: string[] = [];
  let current = "";
  let quote: '"' | "'" | null = null;
  for (let i = 0; i < raw.length; i += 1) {
    const ch = raw[i];
    if (quote) {
      if (ch === quote) {
        quote = null;
      } else {
        current += ch;
      }
    } else if (ch === '"' || ch === "'") {
      quote = ch;
    } else if (/\s/.test(ch)) {
      if (current.length > 0) {
        args.push(current);
        current = "";
      }
    } else {
      current += ch;
    }
  }
  if (current.length > 0) {
    args.push(current);
  }
  return args;
}

export function WebHandoffView({
  projectId,
  handoffs,
  tasks,
  onRefreshOverview,
  onJumpToQueue,
  onNotify,
}: WebHandoffViewProps) {
  // Panel A — Web Handoff Packet + Review Paste
  const [selectedHandoffId, setSelectedHandoffId] = useState<string>(
    handoffs[0]?.handoff.id ?? "",
  );
  const [maxPacketBytes, setMaxPacketBytes] = useState<number>(65_536);
  const [packetMarkdown, setPacketMarkdown] = useState<string>("");
  const [loadingPacket, setLoadingPacket] = useState(false);

  const [reviewerAgent, setReviewerAgent] = useState("chatgpt-web");
  const [feedback, setFeedback] = useState("");
  const [proposedInstructions, setProposedInstructions] = useState("");
  const [expectedOutcome, setExpectedOutcome] = useState("");
  const [expectedFilesText, setExpectedFilesText] = useState("");
  const [riskNotes, setRiskNotes] = useState("");
  const [submittingReview, setSubmittingReview] = useState(false);
  const [queuedReviewId, setQueuedReviewId] = useState<string | null>(null);

  // Panel B — Local Runner-Verified Check
  const [verifyTaskId, setVerifyTaskId] = useState<string>("");
  const [program, setProgram] = useState("git");
  const [argsText, setArgsText] = useState("status --short");
  const [timeoutSecs, setTimeoutSecs] = useState("120");
  const [runningVerify, setRunningVerify] = useState(false);
  const [lastVerification, setLastVerification] = useState<Verification | null>(null);

  // Panel C — Trajectories Export
  const [onlyDecided, setOnlyDecided] = useState(true);
  const [exportMaxBytes, setExportMaxBytes] = useState<number>(16_384);
  const [outputPath, setOutputPath] = useState("trajectories.jsonl");
  const [exporting, setExporting] = useState(false);
  const [exportResult, setExportResult] = useState<ExportTrajectoriesDto | null>(null);

  useEffect(() => {
    if (handoffs.length === 0) {
      setSelectedHandoffId("");
      setPacketMarkdown("");
      return;
    }
    setSelectedHandoffId((prev) =>
      prev && handoffs.some((item) => item.handoff.id === prev) ? prev : handoffs[0].handoff.id,
    );
  }, [handoffs]);

  useEffect(() => {
    if (!selectedHandoffId) {
      setPacketMarkdown("");
      return;
    }
    let cancelled = false;
    setLoadingPacket(true);
    getHandoffPacket(selectedHandoffId, maxPacketBytes)
      .then((packet) => {
        if (!cancelled) setPacketMarkdown(packet.markdown);
      })
      .catch((err) => {
        if (!cancelled) onNotify("error", formatIpcError(err));
      })
      .finally(() => {
        if (!cancelled) setLoadingPacket(false);
      });
    return () => {
      cancelled = true;
    };
  }, [selectedHandoffId, maxPacketBytes, onNotify]);

  const copyText = async (text: string, label: string) => {
    try {
      await navigator.clipboard.writeText(text);
      onNotify("success", `Copied ${label}`);
    } catch {
      onNotify("error", "Clipboard unavailable in this environment");
    }
  };

  const handleSubmitReview = async (event: FormEvent) => {
    event.preventDefault();
    if (!selectedHandoffId || submittingReview) return;
    setSubmittingReview(true);
    try {
      const review = await submitWebReview({
        handoff_id: selectedHandoffId,
        reviewer_agent: reviewerAgent.trim(),
        feedback: feedback.trim(),
        proposed_instructions: proposedInstructions.trim(),
        expected_outcome: expectedOutcome.trim() || null,
        expected_files: parseExpectedFiles(expectedFilesText),
        risk_notes: riskNotes.trim() || null,
      });
      setQueuedReviewId(review.id);
      setFeedback("");
      setProposedInstructions("");
      setExpectedOutcome("");
      setExpectedFilesText("");
      setRiskNotes("");
      await onRefreshOverview();
      onNotify("success", "Queued web review in Approval Queue (pending)");
    } catch (err) {
      onNotify("error", formatIpcError(err));
    } finally {
      setSubmittingReview(false);
    }
  };

  const handleRunVerify = async (event: FormEvent) => {
    event.preventDefault();
    if (!program.trim() || runningVerify) return;
    setRunningVerify(true);
    try {
      const parsedTimeout = Number.parseInt(timeoutSecs, 10);
      const result = await runLocalVerification({
        project_id: projectId,
        task_id: verifyTaskId || null,
        program: program.trim(),
        args: parseCommandArgs(argsText),
        timeout_secs: Number.isFinite(parsedTimeout) && parsedTimeout > 0 ? parsedTimeout : 120,
      });
      setLastVerification(result);
      await onRefreshOverview();
      onNotify(
        result.exit_code === 0 ? "success" : "error",
        `Verified check exited ${result.exit_code} (${result.duration_ms}ms)`,
      );
    } catch (err) {
      onNotify("error", formatIpcError(err));
    } finally {
      setRunningVerify(false);
    }
  };

  const handleExport = async (writeToDisk: boolean) => {
    if (exporting) return;
    setExporting(true);
    try {
      const result = await exportTrajectories({
        project_id: projectId,
        only_decided: onlyDecided,
        max_diff_bytes: exportMaxBytes,
        output_path: writeToDisk ? outputPath.trim() || "trajectories.jsonl" : null,
      });
      setExportResult(result);
      onNotify(
        "success",
        writeToDisk && result.written_path
          ? `Saved ${result.record_count} record(s) to ${result.written_path}`
          : `Generated preview (${result.record_count} record(s))`,
      );
    } catch (err) {
      onNotify("error", formatIpcError(err));
    } finally {
      setExporting(false);
    }
  };

  const previewLines = exportResult
    ? exportResult.jsonl.split("\n").filter((line) => line.length > 0).slice(0, 5).join("\n")
    : "";

  return (
    <div className="h-full overflow-y-auto p-5">
      <div className="mx-auto flex max-w-6xl flex-col gap-4">
        {/* Panel A — Zero-API Web Handoff Loop */}
        <section className="rounded-xl border border-[#26314d] bg-[#101524] p-4">
          <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <Globe className="h-4 w-4 text-pink-400" />
              <h2 className="text-xs font-semibold tracking-wider text-pink-300 uppercase">
                Panel A · Zero-API Web Handoff Loop (ChatGPT / Claude / Gemini)
              </h2>
            </div>
            {queuedReviewId && (
              <button
                type="button"
                onClick={onJumpToQueue}
                className="inline-flex items-center gap-1 rounded-md border border-emerald-500/40 bg-emerald-500/15 px-2.5 py-1 text-xs font-medium text-emerald-200 hover:bg-emerald-500/25"
              >
                Open in Approval Queue
                <ArrowRight className="h-3.5 w-3.5" />
              </button>
            )}
          </div>

          {handoffs.length === 0 ? (
            <div className="rounded-lg border border-dashed border-[#26314d] bg-[#0c1120] p-4 text-xs text-slate-400">
              No handoffs exist yet. Submit a handoff via MCP or CLI to generate a copy-paste
              Markdown packet for browser models.
            </div>
          ) : (
            <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
              {/* Packet preview */}
              <div className="flex flex-col gap-2.5">
                <div className="flex flex-wrap items-center gap-2">
                  <label htmlFor="packet-handoff-select" className="sr-only">
                    Select handoff
                  </label>
                  <select
                    id="packet-handoff-select"
                    value={selectedHandoffId}
                    onChange={(e) => setSelectedHandoffId(e.target.value)}
                    className="min-w-0 flex-1 rounded-md border border-[#26314d] bg-[#080b14] px-2.5 py-1.5 text-xs text-slate-200 focus:border-blue-500 focus:outline-none"
                  >
                    {handoffs.map((item) => (
                      <option key={item.handoff.id} value={item.handoff.id}>
                        {item.task_title} · {item.handoff.from_agent} · checks{" "}
                        {item.verification_passed}/{item.verification_total} ·{" "}
                        {item.handoff.created_at.slice(0, 16).replace("T", " ")}
                      </option>
                    ))}
                  </select>
                  <label htmlFor="packet-max-bytes" className="sr-only">
                    Max diff size
                  </label>
                  <select
                    id="packet-max-bytes"
                    value={maxPacketBytes}
                    onChange={(e) => setMaxPacketBytes(Number(e.target.value))}
                    className="rounded-md border border-[#26314d] bg-[#080b14] px-2 py-1.5 text-xs text-slate-200 focus:border-blue-500 focus:outline-none"
                  >
                    <option value={16_384}>16 KB</option>
                    <option value={65_536}>64 KB</option>
                    <option value={131_072}>128 KB</option>
                  </select>
                  <button
                    type="button"
                    disabled={!packetMarkdown}
                    onClick={() => void copyText(packetMarkdown, "handoff Markdown packet")}
                    className="inline-flex items-center gap-1.5 rounded-md border border-blue-500/50 bg-blue-500/20 px-3 py-1.5 text-xs font-semibold text-blue-100 hover:bg-blue-500/30 disabled:opacity-50"
                  >
                    <Copy className="h-3.5 w-3.5" />
                    Copy Handoff Packet
                  </button>
                </div>

                <pre className="h-80 overflow-auto rounded-lg border border-[#26314d] bg-[#080b14] p-3 font-mono-code text-[11px] leading-relaxed text-slate-300">
                  {loadingPacket ? "Generating Markdown packet..." : packetMarkdown}
                </pre>
              </div>

              {/* Paste Web Review form */}
              <form
                onSubmit={(e) => void handleSubmitReview(e)}
                className="flex flex-col gap-2.5 rounded-lg border border-[#26314d] bg-[#171e31] p-3"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span className="text-[11px] font-semibold text-violet-300 uppercase">
                    Paste Web Review → Human Gate
                  </span>
                  <div className="flex gap-1">
                    {REVIEWER_PRESETS.map((preset) => (
                      <button
                        key={preset}
                        type="button"
                        onClick={() => setReviewerAgent(preset)}
                        className={`rounded border px-2 py-0.5 text-[10px] ${
                          reviewerAgent === preset
                            ? "border-violet-500/50 bg-violet-500/20 text-violet-100"
                            : "border-[#26314d] bg-[#080b14] text-slate-400 hover:text-slate-200"
                        }`}
                      >
                        {preset}
                      </button>
                    ))}
                  </div>
                </div>

                <div>
                  <label htmlFor="web-reviewer-agent" className="mb-1 block text-[10px] text-slate-300">
                    Reviewer Agent
                  </label>
                  <input
                    id="web-reviewer-agent"
                    type="text"
                    required
                    value={reviewerAgent}
                    onChange={(e) => setReviewerAgent(e.target.value)}
                    className="w-full rounded border border-[#26314d] bg-[#080b14] px-2.5 py-1.5 text-xs text-slate-100 focus:border-violet-500 focus:outline-none"
                  />
                </div>

                <div>
                  <label htmlFor="web-review-feedback" className="mb-1 block text-[10px] text-slate-300">
                    Feedback / Audit Notes
                  </label>
                  <textarea
                    id="web-review-feedback"
                    required
                    rows={2}
                    value={feedback}
                    onChange={(e) => setFeedback(e.target.value)}
                    placeholder="Paste critique from ChatGPT / Claude / Gemini..."
                    className="w-full rounded border border-[#26314d] bg-[#080b14] p-2 text-xs text-slate-100 placeholder-slate-500 focus:border-violet-500 focus:outline-none"
                  />
                </div>

                <div>
                  <label htmlFor="web-review-next" className="mb-1 block text-[10px] text-slate-300">
                    Next Prompt (Proposed Instructions)
                  </label>
                  <textarea
                    id="web-review-next"
                    required
                    rows={2}
                    value={proposedInstructions}
                    onChange={(e) => setProposedInstructions(e.target.value)}
                    placeholder="Paste proposed follow-up instructions..."
                    className="w-full rounded border border-[#26314d] bg-[#080b14] p-2 font-mono-code text-xs text-slate-100 placeholder-slate-500 focus:border-violet-500 focus:outline-none"
                  />
                </div>

                <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                  <div>
                    <label
                      htmlFor="web-review-outcome"
                      className="mb-1 block text-[10px] text-slate-300"
                    >
                      Expected Outcome (What Will Happen)
                    </label>
                    <input
                      id="web-review-outcome"
                      type="text"
                      value={expectedOutcome}
                      onChange={(e) => setExpectedOutcome(e.target.value)}
                      placeholder="Tests pass, API unchanged..."
                      className="w-full rounded border border-[#26314d] bg-[#080b14] px-2 py-1.5 text-xs text-slate-100 placeholder-slate-500 focus:border-blue-500 focus:outline-none"
                    />
                  </div>
                  <div>
                    <label htmlFor="web-review-risks" className="mb-1 block text-[10px] text-slate-300">
                      Risk Notes (optional)
                    </label>
                    <input
                      id="web-review-risks"
                      type="text"
                      value={riskNotes}
                      onChange={(e) => setRiskNotes(e.target.value)}
                      placeholder="Schema migration / edge case..."
                      className="w-full rounded border border-[#26314d] bg-[#080b14] px-2 py-1.5 text-xs text-slate-100 placeholder-slate-500 focus:border-pink-500 focus:outline-none"
                    />
                  </div>
                </div>

                <div>
                  <label htmlFor="web-review-files" className="mb-1 block text-[10px] text-slate-300">
                    Expected Files (comma or newline separated)
                  </label>
                  <input
                    id="web-review-files"
                    type="text"
                    value={expectedFilesText}
                    onChange={(e) => setExpectedFilesText(e.target.value)}
                    placeholder="src/lib.rs, tests/api_tests.rs"
                    className="w-full rounded border border-[#26314d] bg-[#080b14] px-2 py-1.5 font-mono-code text-xs text-slate-100 placeholder-slate-500 focus:border-blue-500 focus:outline-none"
                  />
                </div>

                <button
                  type="submit"
                  disabled={
                    submittingReview ||
                    !feedback.trim() ||
                    !proposedInstructions.trim() ||
                    !reviewerAgent.trim()
                  }
                  className="mt-1 inline-flex items-center justify-center gap-1.5 rounded-md border border-pink-500/50 bg-pink-500/20 px-3 py-2 text-xs font-semibold text-pink-100 hover:bg-pink-500/30 disabled:cursor-not-allowed disabled:opacity-50"
                >
                  <Send className="h-3.5 w-3.5" />
                  {submittingReview ? "Queueing..." : "Queue for Human Approval Gate"}
                </button>
              </form>
            </div>
          )}
        </section>

        <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
          {/* Panel B — Local Runner-Verified Check */}
          <section className="rounded-xl border border-[#26314d] bg-[#101524] p-4">
            <div className="mb-3 flex items-center gap-2">
              <Terminal className="h-4 w-4 text-emerald-400" />
              <h2 className="text-xs font-semibold tracking-wider text-emerald-300 uppercase">
                Panel B · Local Runner-Verified Check
              </h2>
            </div>

            <div className="mb-3 flex flex-wrap gap-1.5">
              {VERIFY_PRESETS.map((preset) => (
                <button
                  key={preset.label}
                  type="button"
                  onClick={() => {
                    setProgram(preset.program);
                    setArgsText(preset.args);
                  }}
                  className="rounded border border-[#26314d] bg-[#171e31] px-2 py-1 font-mono-code text-[11px] text-slate-200 hover:border-emerald-500/50 hover:text-emerald-200"
                >
                  {preset.label}
                </button>
              ))}
            </div>

            <form onSubmit={(e) => void handleRunVerify(e)} className="space-y-2.5">
              <div className="grid grid-cols-1 gap-2 sm:grid-cols-3">
                <div>
                  <label htmlFor="verify-program" className="mb-1 block text-[10px] text-slate-300">
                    Program
                  </label>
                  <input
                    id="verify-program"
                    type="text"
                    required
                    value={program}
                    onChange={(e) => setProgram(e.target.value)}
                    className="w-full rounded border border-[#26314d] bg-[#080b14] px-2 py-1.5 font-mono-code text-xs text-slate-100 focus:border-emerald-500 focus:outline-none"
                  />
                </div>
                <div className="sm:col-span-2">
                  <label htmlFor="verify-args" className="mb-1 block text-[10px] text-slate-300">
                    Arguments
                  </label>
                  <input
                    id="verify-args"
                    type="text"
                    value={argsText}
                    onChange={(e) => setArgsText(e.target.value)}
                    className="w-full rounded border border-[#26314d] bg-[#080b14] px-2 py-1.5 font-mono-code text-xs text-slate-100 focus:border-emerald-500 focus:outline-none"
                  />
                </div>
              </div>

              <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                <div>
                  <label htmlFor="verify-task" className="mb-1 block text-[10px] text-slate-300">
                    Attach to Task (optional)
                  </label>
                  <select
                    id="verify-task"
                    value={verifyTaskId}
                    onChange={(e) => setVerifyTaskId(e.target.value)}
                    className="w-full rounded border border-[#26314d] bg-[#080b14] px-2 py-1.5 text-xs text-slate-200 focus:border-emerald-500 focus:outline-none"
                  >
                    <option value="">Auto (active in_progress task)</option>
                    {tasks.map(({ task }) => (
                      <option key={task.id} value={task.id}>
                        [{task.status}] {task.title}
                      </option>
                    ))}
                  </select>
                </div>
                <div>
                  <label htmlFor="verify-timeout" className="mb-1 block text-[10px] text-slate-300">
                    Timeout (s)
                  </label>
                  <input
                    id="verify-timeout"
                    type="number"
                    min={1}
                    max={3600}
                    value={timeoutSecs}
                    onChange={(e) => setTimeoutSecs(e.target.value)}
                    className="w-full rounded border border-[#26314d] bg-[#080b14] px-2 py-1.5 font-mono-code text-xs text-slate-100 focus:border-emerald-500 focus:outline-none"
                  />
                </div>
              </div>

              <button
                type="submit"
                disabled={runningVerify || !program.trim()}
                className="inline-flex items-center gap-1.5 rounded-md border border-emerald-500/50 bg-emerald-500/20 px-3 py-1.5 text-xs font-semibold text-emerald-100 hover:bg-emerald-500/30 disabled:cursor-not-allowed disabled:opacity-50"
              >
                <Play className="h-3.5 w-3.5" />
                {runningVerify ? "Running..." : "Run Verified Check"}
              </button>
            </form>

            {lastVerification && (
              <div className="mt-3 rounded-lg border border-[#26314d] bg-[#171e31] p-3">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <code className="truncate font-mono-code text-xs text-slate-100">
                    {lastVerification.command}
                  </code>
                  <div className="flex items-center gap-1.5">
                    <span className="inline-flex items-center gap-1 rounded border border-emerald-500/40 bg-emerald-500/15 px-1.5 py-0.5 text-[10px] font-semibold text-emerald-300">
                      <ShieldCheck className="h-3 w-3" />
                      RUNNER VERIFIED
                    </span>
                    <span
                      className={`rounded border px-1.5 py-0.5 font-mono-code text-[10px] font-semibold ${
                        lastVerification.exit_code === 0
                          ? "border-emerald-500/40 bg-emerald-500/15 text-emerald-300"
                          : "border-red-500/40 bg-red-500/15 text-red-300"
                      }`}
                    >
                      exit {lastVerification.exit_code}
                    </span>
                    <span className="font-mono-code text-[10px] text-slate-400">
                      {lastVerification.duration_ms}ms
                    </span>
                  </div>
                </div>
                {lastVerification.output_excerpt.trim().length > 0 && (
                  <pre className="mt-2 max-h-40 overflow-auto rounded border border-[#26314d] bg-[#080b14] p-2 font-mono-code text-[11px] text-slate-300">
                    {lastVerification.output_excerpt}
                  </pre>
                )}
              </div>
            )}
          </section>

          {/* Panel C — Self-Learning Dataset Export */}
          <section className="rounded-xl border border-[#26314d] bg-[#101524] p-4">
            <div className="mb-3 flex items-center gap-2">
              <FileJson className="h-4 w-4 text-violet-400" />
              <h2 className="text-xs font-semibold tracking-wider text-violet-300 uppercase">
                Panel C · Learning Dataset Export (trajectories.jsonl)
              </h2>
            </div>

            <div className="space-y-3">
              <label className="flex items-center gap-2 text-xs text-slate-200">
                <input
                  type="checkbox"
                  checked={onlyDecided}
                  onChange={(e) => setOnlyDecided(e.target.checked)}
                  className="h-3.5 w-3.5 rounded border-[#26314d] bg-[#080b14] accent-violet-500"
                />
                Only Human-Decided Cycles (approved / edited / rejected)
              </label>

              <div className="grid grid-cols-1 gap-2 sm:grid-cols-3">
                <div>
                  <label htmlFor="export-max-bytes" className="mb-1 block text-[10px] text-slate-300">
                    Max Diff Bytes
                  </label>
                  <select
                    id="export-max-bytes"
                    value={exportMaxBytes}
                    onChange={(e) => setExportMaxBytes(Number(e.target.value))}
                    className="w-full rounded border border-[#26314d] bg-[#080b14] px-2 py-1.5 text-xs text-slate-200 focus:border-violet-500 focus:outline-none"
                  >
                    <option value={8_192}>8 KB</option>
                    <option value={16_384}>16 KB</option>
                    <option value={65_536}>64 KB</option>
                  </select>
                </div>
                <div className="sm:col-span-2">
                  <label htmlFor="export-out-path" className="mb-1 block text-[10px] text-slate-300">
                    Output Filename (relative to project root or absolute)
                  </label>
                  <input
                    id="export-out-path"
                    type="text"
                    value={outputPath}
                    onChange={(e) => setOutputPath(e.target.value)}
                    className="w-full rounded border border-[#26314d] bg-[#080b14] px-2 py-1.5 font-mono-code text-xs text-slate-100 focus:border-violet-500 focus:outline-none"
                  />
                </div>
              </div>

              <div className="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  disabled={exporting}
                  onClick={() => void handleExport(false)}
                  className="inline-flex items-center gap-1.5 rounded-md border border-blue-500/50 bg-blue-500/20 px-3 py-1.5 text-xs font-semibold text-blue-100 hover:bg-blue-500/30 disabled:opacity-50"
                >
                  <FileJson className="h-3.5 w-3.5" />
                  Generate Preview
                </button>
                <button
                  type="button"
                  disabled={!exportResult || !exportResult.jsonl}
                  onClick={() =>
                    exportResult && void copyText(exportResult.jsonl, "trajectories JSONL")
                  }
                  className="inline-flex items-center gap-1.5 rounded-md border border-[#26314d] bg-[#171e31] px-3 py-1.5 text-xs font-medium text-slate-200 hover:border-blue-500/40 disabled:opacity-50"
                >
                  <Copy className="h-3.5 w-3.5" />
                  Copy JSONL
                </button>
                <button
                  type="button"
                  disabled={exporting}
                  onClick={() => void handleExport(true)}
                  className="inline-flex items-center gap-1.5 rounded-md border border-violet-500/50 bg-violet-500/20 px-3 py-1.5 text-xs font-semibold text-violet-100 hover:bg-violet-500/30 disabled:opacity-50"
                >
                  <Download className="h-3.5 w-3.5" />
                  Save to Disk
                </button>
              </div>

              {exportResult && (
                <div className="space-y-2 rounded-lg border border-[#26314d] bg-[#171e31] p-3 text-xs">
                  <div className="flex flex-wrap items-center gap-3 text-slate-300">
                    <span>
                      Records: <strong className="text-violet-200">{exportResult.record_count}</strong>
                    </span>
                    <span>
                      Bytes: <strong className="text-blue-200">{exportResult.total_bytes}</strong>
                    </span>
                  </div>
                  {exportResult.written_path && (
                    <div className="truncate font-mono-code text-[11px] text-emerald-300">
                      Saved: {exportResult.written_path}
                    </div>
                  )}
                  <pre className="max-h-40 overflow-auto rounded border border-[#26314d] bg-[#080b14] p-2 font-mono-code text-[10px] leading-relaxed text-slate-300">
                    {previewLines || "(no matching records)"}
                  </pre>
                </div>
              )}
            </div>
          </section>
        </div>
      </div>
    </div>
  );
}
