use std::fmt::Write;

use crate::models::{
    Event, EventType, Handoff, Project, Task, TaskMetrics, TrustTier, Verification,
};
use crate::shadow_git::{DiffResult, FileChangeStatus};

const MAX_RECENT_ERRORS: usize = 10;

/// Formats a self-contained Markdown handoff review packet suitable for pasting into web LLMs.
#[must_use]
pub fn format_handoff_markdown(
    project: &Project,
    task: &Task,
    handoff: &Handoff,
    metrics: &TaskMetrics,
    events: &[Event],
    verifications: &[Verification],
    diff: Option<&DiffResult>,
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# RelayTrace Handoff Review Packet");
    let _ = writeln!(out);
    let _ = writeln!(out, "- **Project:** {}", project.name);
    let _ = writeln!(out, "- **Task:** {}", task.title);
    let _ = writeln!(out, "- **Goal:** {}", task.goal);
    let _ = writeln!(out, "- **Status:** {}", task.status);
    let _ = writeln!(out, "- **Progress:** {}%", task.progress_pct);
    let _ = writeln!(out, "- **Handoff ID:** `{}`", handoff.id);
    let _ = writeln!(out, "- **From Agent:** `{}`", handoff.from_agent);

    let _ = writeln!(out);
    let _ = writeln!(out, "## Summary");
    let _ = writeln!(out);
    let _ = writeln!(out, "{}", handoff.summary);

    let _ = writeln!(out);
    let _ = writeln!(out, "## Decisions");
    let _ = writeln!(out);
    write_bullets(&mut out, &handoff.decisions);

    let _ = writeln!(out);
    let _ = writeln!(out, "## Open Questions");
    let _ = writeln!(out);
    write_bullets(&mut out, &handoff.open_questions);

    let _ = writeln!(out);
    let _ = writeln!(out, "## Proposed Next Step (Pre-Flight Plan)");
    let _ = writeln!(out);
    if handoff.proposed_next_step.trim().is_empty() {
        let _ = writeln!(out, "_Not specified._");
    } else {
        let _ = writeln!(out, "{}", handoff.proposed_next_step);
    }
    if !handoff.expected_files.is_empty() {
        let _ = writeln!(out);
        let _ = writeln!(out, "### Expected Files");
        let _ = writeln!(out);
        write_bullets(&mut out, &handoff.expected_files);
    }

    let _ = writeln!(out);
    let _ = writeln!(out, "## Verification Evidence");
    let _ = writeln!(out);
    if verifications.is_empty() {
        let _ = writeln!(out, "No verification evidence attached.");
    } else {
        for verification in verifications {
            let tier_badge = match verification.trust_tier {
                TrustTier::RunnerVerified => "[RUNNER VERIFIED]",
                TrustTier::AgentReported => "[AGENT REPORTED]",
            };
            let _ = writeln!(
                out,
                "- `{tier_badge}` `{}` — exit `{}` ({} ms)",
                verification.command, verification.exit_code, verification.duration_ms
            );
            if !verification.output_excerpt.trim().is_empty() {
                let fence = code_fence(&verification.output_excerpt);
                let _ = writeln!(out, "{fence}text");
                let _ = writeln!(out, "{}", verification.output_excerpt.trim_end());
                let _ = writeln!(out, "{fence}");
            }
        }
    }

    let _ = writeln!(out);
    let _ = writeln!(out, "## Task Metrics");
    let _ = writeln!(out);
    let _ = writeln!(out, "- Prompts: {}", metrics.prompt_count);
    let _ = writeln!(out, "- Errors: {}", metrics.error_count);
    let _ = writeln!(
        out,
        "- Hook-verified events: {}",
        metrics.hook_verified_count
    );
    let _ = writeln!(
        out,
        "- Self-reported events: {}",
        metrics.self_reported_count
    );
    let _ = writeln!(out, "- Handoffs: {}", metrics.handoff_count);
    let _ = writeln!(out, "- Pending reviews: {}", metrics.pending_review_count);

    let _ = writeln!(out);
    let _ = writeln!(out, "## Recent Errors (up to {MAX_RECENT_ERRORS})");
    let _ = writeln!(out);
    let mut recent_errors: Vec<&Event> = events
        .iter()
        .filter(|event| event.event_type == EventType::Error)
        .rev()
        .take(MAX_RECENT_ERRORS)
        .collect();
    recent_errors.reverse();
    if recent_errors.is_empty() {
        let _ = writeln!(out, "- (none)");
    } else {
        for event in recent_errors {
            let _ = writeln!(
                out,
                "- [{}] `{}` (`{}`): {}",
                event.created_at, event.agent_id, event.telemetry_source, event.content
            );
        }
    }

    let _ = writeln!(out);
    let _ = writeln!(out, "## Shadow Git Diff");
    let _ = writeln!(out);
    match diff {
        Some(diff_result) => {
            let _ = writeln!(
                out,
                "Range: `{}` -> `{}`",
                short_sha(&diff_result.from_sha),
                short_sha(&diff_result.to_sha)
            );
            if !diff_result.diff_stat.is_empty() {
                let _ = writeln!(out);
                let _ = writeln!(out, "```text");
                let _ = writeln!(out, "{}", diff_result.diff_stat);
                let _ = writeln!(out, "```");
            }
            let _ = writeln!(out);
            let _ = writeln!(
                out,
                "### Changed Files ({})",
                diff_result.files_changed.len()
            );
            let _ = writeln!(out);
            if diff_result.files_changed.is_empty() {
                let _ = writeln!(out, "- (none)");
            } else {
                for change in &diff_result.files_changed {
                    let badge = match change.status {
                        FileChangeStatus::Added => "A",
                        FileChangeStatus::Modified => "M",
                        FileChangeStatus::Deleted => "D",
                        FileChangeStatus::Renamed => "R",
                        FileChangeStatus::Copied => "C",
                        FileChangeStatus::Unknown => "?",
                    };
                    if let Some(old_path) = &change.old_path {
                        let _ = writeln!(out, "- `{badge}` `{old_path}` -> `{}`", change.path);
                    } else {
                        let _ = writeln!(out, "- `{badge}` `{}`", change.path);
                    }
                }
            }
            if !diff_result.unified_diff.is_empty() {
                let fence = code_fence(&diff_result.unified_diff);
                let _ = writeln!(out);
                let _ = writeln!(out, "{fence}diff");
                let _ = writeln!(out, "{}", diff_result.unified_diff.trim_end());
                let _ = writeln!(out, "{fence}");
            }
            if diff_result.truncated {
                let _ = writeln!(out);
                let _ = writeln!(
                    out,
                    "_Note: diff truncated from {} total bytes._",
                    diff_result.total_bytes
                );
            }
        }
        None => {
            let _ = writeln!(out, "_No after-snapshot recorded for this handoff._");
        }
    }

    let _ = writeln!(out);
    let _ = writeln!(out, "---");
    let _ = writeln!(
        out,
        "Please review the summary, verification evidence, proposed next step, errors, and diff above. Return: (1) concise feedback/critique, (2) actionable next prompt (`proposed_instructions`), (3) expected outcome (`expected_outcome`), (4) expected files (`expected_files`), and (5) key risk notes (`risk_notes`)."
    );
    out
}

fn write_bullets(out: &mut String, items: &[String]) {
    if items.is_empty() {
        let _ = writeln!(out, "- (none)");
    } else {
        for item in items {
            let _ = writeln!(out, "- {item}");
        }
    }
}

fn code_fence(content: &str) -> &'static str {
    if content.contains("```") {
        "````"
    } else {
        "```"
    }
}

fn short_sha(sha: &str) -> String {
    sha.chars().take(8).collect()
}
