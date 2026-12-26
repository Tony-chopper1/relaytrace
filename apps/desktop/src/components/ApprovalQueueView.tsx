import { useState, type RefObject } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Edit3,
  FileCode2,
  ShieldAlert,
  ShieldCheck,
  Terminal,
  XCircle,
} from "lucide-react";
import { DiffViewer } from "./DiffViewer";
import type {
  HandoffDetailDto,
  HandoffSummaryDto,
  PendingReviewCardDto,
  TaskWithMetricsDto,
} from "../lib/types";

interface ApprovalQueueViewProps {
  pendingReviews: PendingReviewCardDto[];
  selectedReviewId: string | null;
  onSelectReview: (reviewId: string) => void;
  handoffDetail: HandoffDetailDto | null;
  loadingDetail: boolean;
  instructions: string;
  onInstructionsChange: (value: string) => void;
  editorRef: RefObject<HTMLTextAreaElement | null>;
  onDecide: (decision: "approved" | "edited" | "rejected") => Promise<void>;
  deciding: boolean;
  recentHandoffs: HandoffSummaryDto[];
  tasks: TaskWithMetricsDto[];
}

export function ApprovalQueueView({
  pendingReviews,
  selectedReviewId,
  onSelectReview,
  handoffDetail,
  loadingDetail,
  instructions,
  onInstructionsChange,
  editorRef,
  onDecide,
  deciding,
  recentHandoffs,
  tasks,
}: ApprovalQueueViewProps) {
  const [expandedOutputs, setExpandedOutputs] = useState<Record<string, boolean>>({});
  const selected =
    pendingReviews.find((item) => item.review.id === selectedReviewId) ?? pendingReviews[0] ?? null;

  const toggleOutput = (verificationId: string) => {
    setExpandedOutputs((prev) => ({ ...prev, [verificationId]: !prev[verificationId] }));
  };

  if (pendingReviews.length === 0) {
    return (
      <div className="flex h-full flex-col gap-5 overflow-y-auto p-6">
        <div className="bg-carbon-panel rounded-xl border border-[#24242b] p-5">
          <div className="flex items-center gap-3">
            <div className="flex h-10 w-10 items-center justify-center rounded-lg border border-[#065f46] bg-[rgba(16,185,129,0.08)]">
              <CheckCircle2 className="h-5 w-5 text-[#34d399]" />
            </div>
            <div>
              <h2 className="text-sm font-semibold text-zinc-100">Human Gate Queue Clear</h2>
              <p className="text-xs text-zinc-400">
                No reviewer proposals are waiting for approval. Recent handoffs and task metrics
                appear below.
              </p>
            </div>
          </div>
        </div>

        <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
          <section className="rounded-xl border border-[#24242b] bg-[#101014] p-4">
            <h3 className="mb-3 text-xs font-semibold tracking-wider text-zinc-300 uppercase">
              Recent Handoffs ({recentHandoffs.length})
            </h3>
            {recentHandoffs.length === 0 ? (
              <p className="text-xs text-zinc-400">No handoffs recorded yet.</p>
            ) : (
              <ul className="space-y-2">
                {recentHandoffs.map((item) => (
                  <li
                    key={item.handoff.id}
                    className="rounded-lg border border-[#24242b] bg-[#16161b] p-3"
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span className="truncate text-xs font-semibold text-zinc-100">
                        {item.task_title}
                      </span>
                      <span
                        className={`rounded border px-1.5 py-0.5 text-[10px] font-medium ${
                          item.verification_total > 0 &&
                          item.verification_passed === item.verification_total
                            ? "border-[#065f46] bg-[rgba(16,185,129,0.08)] text-[#34d399]"
                            : "border-[#24242b] bg-[#050506] text-zinc-300"
                        }`}
                      >
                        checks {item.verification_passed}/{item.verification_total}
                      </span>
                    </div>
                    <p className="mt-1 line-clamp-2 text-xs text-zinc-400">
                      {item.handoff.summary}
                    </p>
                    <div className="mt-2 flex items-center gap-3 text-[10px] text-zinc-500">
                      <span>from {item.handoff.from_agent}</span>
                      <span>{item.runner_verified_count} runner-verified</span>
                    </div>
                  </li>
                ))}
              </ul>
            )}
          </section>

          <section className="rounded-xl border border-[#24242b] bg-[#101014] p-4">
            <h3 className="mb-3 text-xs font-semibold tracking-wider text-zinc-300 uppercase">
              Tasks ({tasks.length})
            </h3>
            {tasks.length === 0 ? (
              <p className="text-xs text-zinc-400">No tasks tracked yet.</p>
            ) : (
              <ul className="space-y-2">
                {tasks.map(({ task, metrics }) => (
                  <li key={task.id} className="rounded-lg border border-[#24242b] bg-[#16161b] p-3">
                    <div className="flex items-center justify-between gap-2">
                      <span className="truncate text-xs font-semibold text-zinc-100">
                        {task.title}
                      </span>
                      <span className="rounded border border-[#363640] bg-[#0a0a0d] px-1.5 py-0.5 text-[10px] font-medium text-zinc-200">
                        {task.status} · {task.progress_pct}%
                      </span>
                    </div>
                    <div className="mt-2 flex flex-wrap gap-3 text-[10px] text-zinc-400">
                      <span>{metrics.prompt_count} prompts</span>
                      <span>{metrics.error_count} errors</span>
                      <span className="text-[#34d399]">
                        {metrics.hook_verified_count} hook
                      </span>
                      <span className="text-zinc-300">
                        {metrics.self_reported_count} self-reported
                      </span>
                    </div>
                  </li>
                ))}
              </ul>
            )}
          </section>
        </div>
      </div>
    );
  }

  const runnerVerifiedCount =
    selected?.verifications.filter((v) => v.trust_tier === "runner_verified").length ?? 0;

  return (
    <div className="flex h-full min-h-0">
      <div className="flex w-80 shrink-0 flex-col border-r border-[#24242b] bg-[#0a0a0d]">
        <div className="border-b border-[#24242b] px-4 py-3 text-[10px] font-semibold tracking-wider text-zinc-500 uppercase">
          Pending Reviews ({pendingReviews.length})
        </div>
        <div className="min-h-0 flex-1 space-y-1.5 overflow-y-auto p-2.5">
          {pendingReviews.map((card) => {
            const active = selected?.review.id === card.review.id;
            const total = card.verifications.length;
            const passed = card.verifications.filter((v) => v.exit_code === 0).length;
            const hasFail = passed < total;
            return (
              <button
                key={card.review.id}
                type="button"
                onClick={() => onSelectReview(card.review.id)}
                className={`w-full rounded-md border p-3 text-left transition-colors focus-visible:outline-2 focus-visible:outline-zinc-400 ${
                  active
                    ? "border-[#363640] border-l-2 border-l-zinc-100 bg-zinc-900/90 text-zinc-50"
                    : "border-[#24242b] bg-[#101014] text-zinc-300 hover:border-[#363640] hover:bg-[#1d1d24]"
                }`}
              >
                <div className="flex items-start justify-between gap-2">
                  <span className="truncate text-xs font-semibold">{card.task.title}</span>
                  <span
                    className={`shrink-0 rounded border px-1.5 py-0.5 text-[10px] font-semibold ${
                      total === 0
                        ? "border-zinc-700 bg-zinc-900 text-zinc-300"
                        : hasFail
                          ? "border-[#7f1d1d] bg-[rgba(239,68,68,0.08)] text-[#f87171]"
                          : "border-[#065f46] bg-[rgba(16,185,129,0.08)] text-[#34d399]"
                    }`}
                  >
                    {total === 0 ? "no checks" : `${passed}/${total} pass`}
                  </span>
                </div>
                <div className="mt-1 flex items-center justify-between text-[10px] text-zinc-400">
                  <span className="truncate">reviewer: {card.review.reviewer_agent}</span>
                  <span>{card.files_changed.length} files</span>
                </div>
              </button>
            );
          })}
        </div>
      </div>

      {selected && (
        <div className="min-h-0 flex-1 overflow-y-auto p-5">
          <div className="mx-auto flex max-w-4xl flex-col gap-4">
            {/* Part 1 — Done & Summary */}
            <section className="rounded-xl border border-[#24242b] bg-[#101014] p-4">
              <div className="mb-3 flex flex-wrap items-start justify-between gap-3">
                <div>
                  <div className="text-[10px] font-semibold tracking-wider text-zinc-400 uppercase">
                    Part 1 · Done &amp; Summary (Builder: {selected.handoff.from_agent})
                  </div>
                  <h2 className="mt-0.5 text-base font-semibold text-zinc-100">
                    {selected.task.title}
                  </h2>
                  <p className="mt-0.5 text-xs text-zinc-400">{selected.task.goal}</p>
                </div>
                <div className="flex items-center gap-2">
                  <span className="rounded-md border border-[#363640] bg-[#16161b] px-2 py-1 text-xs font-medium text-zinc-100">
                    {selected.task.status} · {selected.task.progress_pct}%
                  </span>
                  <span className="rounded-md border border-[#24242b] bg-[#0a0a0d] px-2 py-1 font-mono-code text-[11px] text-zinc-300">
                    from {selected.handoff.from_agent}
                  </span>
                </div>
              </div>

              <p className="mb-3 rounded-lg border border-[#24242b] bg-[#16161b] p-3 text-xs leading-relaxed text-zinc-200">
                {selected.handoff.summary}
              </p>

              {(selected.handoff.decisions.length > 0 ||
                selected.handoff.open_questions.length > 0) && (
                <div className="mb-3 grid grid-cols-1 gap-3 md:grid-cols-2">
                  <div className="rounded-lg border border-[#24242b] bg-[#0a0a0d] p-3">
                    <div className="mb-1.5 text-[10px] font-semibold tracking-wider text-zinc-300 uppercase">
                      Decisions
                    </div>
                    {selected.handoff.decisions.length === 0 ? (
                      <p className="text-xs text-zinc-500">None recorded</p>
                    ) : (
                      <ul className="list-disc space-y-1 pl-4 text-xs text-zinc-300">
                        {selected.handoff.decisions.map((decision, idx) => (
                          <li key={idx}>{decision}</li>
                        ))}
                      </ul>
                    )}
                  </div>
                  <div className="rounded-lg border border-[#24242b] bg-[#0a0a0d] p-3">
                    <div className="mb-1.5 text-[10px] font-semibold tracking-wider text-zinc-300 uppercase">
                      Open Questions
                    </div>
                    {selected.handoff.open_questions.length === 0 ? (
                      <p className="text-xs text-zinc-500">None</p>
                    ) : (
                      <ul className="list-disc space-y-1 pl-4 text-xs text-zinc-300">
                        {selected.handoff.open_questions.map((question, idx) => (
                          <li key={idx}>{question}</li>
                        ))}
                      </ul>
                    )}
                  </div>
                </div>
              )}

              {loadingDetail ? (
                <div className="rounded-lg border border-[#24242b] bg-[#0a0a0d] p-3 text-xs text-zinc-400">
                  Loading Shadow Git diff...
                </div>
              ) : (
                <DiffViewer diff={handoffDetail?.diff ?? null} compact />
              )}
            </section>

            {/* Part 2 — Evidence */}
            <section className="rounded-xl border border-[#24242b] bg-[#101014] p-4">
              <div className="mb-3 flex items-center justify-between gap-2">
                <div className="flex items-center gap-2">
                  <Terminal className="h-4 w-4 text-zinc-300" />
                  <h3 className="text-xs font-semibold tracking-wider text-zinc-200 uppercase">
                    Part 2 · Evidence (Tested Proof · {selected.verifications.length})
                  </h3>
                </div>
                <span className="text-[11px] text-zinc-400">
                  {runnerVerifiedCount} runner-verified
                </span>
              </div>

              {runnerVerifiedCount === 0 && (
                <div className="bg-risk-stripe mb-3 flex items-center gap-2 rounded-lg border border-zinc-600 px-3 py-2 text-xs text-zinc-200">
                  <ShieldAlert className="h-4 w-4 shrink-0 text-zinc-100" />
                  <span>
                    Zero runner-verified checks attached. Run{" "}
                    <code className="font-mono-code text-zinc-50">relaytrace verify -- ...</code>{" "}
                    before trusting claims.
                  </span>
                </div>
              )}

              {selected.verifications.length === 0 ? (
                <div className="bg-carbon-panel rounded-lg border border-dashed border-[#363640] p-3 text-xs text-zinc-400">
                  No verification evidence attached to this handoff.
                </div>
              ) : (
                <div className="space-y-2">
                  {selected.verifications.map((verif) => {
                    const isRunner = verif.trust_tier === "runner_verified";
                    const passed = verif.exit_code === 0;
                    const expanded = Boolean(expandedOutputs[verif.id]);
                    return (
                      <div
                        key={verif.id}
                        className="rounded-lg border border-[#24242b] bg-[#16161b] p-3"
                      >
                        <div className="flex flex-wrap items-center justify-between gap-2">
                          <div className="flex min-w-0 items-center gap-2">
                            {verif.output_excerpt.trim().length > 0 && (
                              <button
                                type="button"
                                onClick={() => toggleOutput(verif.id)}
                                className="rounded p-0.5 text-zinc-400 hover:bg-[#050506] hover:text-zinc-100"
                                aria-label={expanded ? "Collapse output" : "Expand output"}
                              >
                                {expanded ? (
                                  <ChevronDown className="h-3.5 w-3.5" />
                                ) : (
                                  <ChevronRight className="h-3.5 w-3.5" />
                                )}
                              </button>
                            )}
                            <code className="truncate font-mono-code text-xs text-zinc-100">
                              {verif.command}
                            </code>
                          </div>

                          <div className="flex shrink-0 items-center gap-1.5">
                            <span
                              className={`inline-flex items-center gap-1 rounded border px-1.5 py-0.5 text-[10px] font-semibold ${
                                isRunner
                                  ? "border-[#065f46] bg-[rgba(16,185,129,0.08)] text-[#34d399]"
                                  : "border-zinc-700 bg-zinc-900 text-zinc-300"
                              }`}
                            >
                              {isRunner ? (
                                <ShieldCheck className="h-3 w-3" />
                              ) : (
                                <AlertTriangle className="h-3 w-3" />
                              )}
                              {isRunner ? "RUNNER VERIFIED" : "AGENT REPORTED"}
                            </span>
                            <span
                              className={`rounded border px-1.5 py-0.5 font-mono-code text-[10px] font-semibold ${
                                passed
                                  ? "border-[#065f46] bg-[rgba(16,185,129,0.08)] text-[#34d399]"
                                  : "border-[#7f1d1d] bg-[rgba(239,68,68,0.08)] text-[#f87171]"
                              }`}
                            >
                              exit {verif.exit_code}
                            </span>
                            <span className="font-mono-code text-[10px] text-zinc-500">
                              {verif.duration_ms}ms
                            </span>
                          </div>
                        </div>

                        {expanded && verif.output_excerpt.trim().length > 0 && (
                          <pre className="mt-2 max-h-48 overflow-auto rounded border border-[#24242b] bg-[#050506] p-2.5 font-mono-code text-[11px] leading-relaxed text-zinc-300">
                            {verif.output_excerpt}
                          </pre>
                        )}
                      </div>
                    );
                  })}
                </div>
              )}
            </section>

            {/* Part 3 — What Will Happen Next */}
            <section className="rounded-xl border border-[#363640] bg-[#101014] p-4">
              <div className="mb-3 flex items-center justify-between">
                <h3 className="text-xs font-semibold tracking-wider text-zinc-100 uppercase">
                  Part 3 · What Will Happen Next (Reviewer&apos;s Next Prompt)
                </h3>
                <span className="text-[11px] text-zinc-400">
                  Reviewer: <span className="text-zinc-100">{selected.review.reviewer_agent}</span>
                </span>
              </div>

              <div className="mb-3 rounded-lg border border-[#24242b] bg-[#16161b] p-3">
                <div className="mb-1 text-[10px] font-semibold tracking-wider text-zinc-400 uppercase">
                  Expected Outcome
                </div>
                <p className="text-xs text-zinc-100">
                  {selected.review.expected_outcome.trim() ||
                    "No expected outcome preview provided by reviewer."}
                </p>
                {selected.review.expected_files.length > 0 && (
                  <div className="mt-2 flex flex-wrap gap-1.5">
                    {selected.review.expected_files.map((file) => (
                      <span
                        key={file}
                        className="inline-flex items-center gap-1 rounded border border-[#363640] bg-[#0a0a0d] px-2 py-0.5 font-mono-code text-[10px] text-zinc-200"
                      >
                        <FileCode2 className="h-3 w-3 text-zinc-400" />
                        {file}
                      </span>
                    ))}
                  </div>
                )}
              </div>

              {selected.review.risk_notes.trim().length > 0 && (
                <div className="bg-risk-stripe mb-3 flex items-start gap-2.5 rounded-lg border border-zinc-500 px-3 py-2.5 text-xs text-zinc-100">
                  <ShieldAlert className="mt-0.5 h-4 w-4 shrink-0 text-zinc-100" />
                  <div className="min-w-0">
                    <div className="flex items-center gap-2">
                      <span className="rounded border border-zinc-200 bg-zinc-100 px-1.5 py-0.5 text-[9px] font-bold tracking-wider text-zinc-950 uppercase">
                        RISK
                      </span>
                      <span className="text-[10px] font-semibold tracking-wider text-zinc-300 uppercase">
                        Risk Notes
                      </span>
                    </div>
                    <p className="mt-1 text-xs leading-relaxed text-zinc-100">
                      {selected.review.risk_notes}
                    </p>
                  </div>
                </div>
              )}

              <div className="mb-3 rounded-lg border border-[#24242b] bg-[#0a0a0d] p-3">
                <div className="mb-1 text-[10px] font-semibold tracking-wider text-zinc-400 uppercase">
                  Reviewer Critique
                </div>
                <p className="text-xs leading-relaxed text-zinc-200">{selected.review.feedback}</p>
              </div>

              <div className="mb-3">
                <label
                  htmlFor="human-final-instructions"
                  className="mb-1.5 block text-[11px] font-medium text-zinc-300"
                >
                  Next Prompt / Proposed Instructions (sent to builder only after approval)
                </label>
                <textarea
                  id="human-final-instructions"
                  ref={editorRef}
                  rows={4}
                  value={instructions}
                  onChange={(e) => onInstructionsChange(e.target.value)}
                  className="w-full rounded-lg border border-[#24242b] bg-[#050506] p-3 font-mono-code text-xs text-zinc-100 placeholder-zinc-600 focus:border-zinc-400 focus:outline-none"
                  placeholder="Edit instructions before approving..."
                />
              </div>

              <div className="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  disabled={deciding}
                  onClick={() => void onDecide("approved")}
                  className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-200 bg-zinc-100 px-4 py-2 text-xs font-semibold text-zinc-950 transition-colors hover:bg-white disabled:cursor-not-allowed disabled:opacity-50"
                >
                  <CheckCircle2 className="h-4 w-4 text-[#065f46]" />
                  Approve
                  <kbd className="rounded border border-zinc-400 bg-zinc-200 px-1 text-[10px] text-zinc-900">
                    A
                  </kbd>
                </button>
                <button
                  type="button"
                  disabled={deciding || !instructions.trim()}
                  onClick={() => void onDecide("edited")}
                  className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-700 bg-zinc-900 px-4 py-2 text-xs font-semibold text-zinc-100 transition-colors hover:border-zinc-500 hover:bg-zinc-800 disabled:cursor-not-allowed disabled:opacity-50"
                >
                  <Edit3 className="h-4 w-4 text-zinc-300" />
                  Edit &amp; Approve
                  <kbd className="rounded border border-[#24242b] bg-[#050506] px-1 text-[10px] text-zinc-300">
                    E
                  </kbd>
                </button>
                <button
                  type="button"
                  disabled={deciding}
                  onClick={() => void onDecide("rejected")}
                  className="inline-flex items-center gap-1.5 rounded-lg border border-[#7f1d1d] bg-[rgba(239,68,68,0.08)] px-4 py-2 text-xs font-semibold text-[#f87171] transition-colors hover:bg-[rgba(239,68,68,0.14)] disabled:cursor-not-allowed disabled:opacity-50"
                >
                  <XCircle className="h-4 w-4" />
                  Reject
                  <kbd className="rounded border border-[#7f1d1d] bg-[#050506] px-1 text-[10px] text-[#f87171]">
                    R
                  </kbd>
                </button>
              </div>
            </section>
          </div>
        </div>
      )}
    </div>
  );
}
