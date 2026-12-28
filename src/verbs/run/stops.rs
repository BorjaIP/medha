use crate::exit;
use crate::verbs::VerbOutput;

#[derive(Clone)]
pub(super) enum Stop {
    Quota,
    Loop(crate::error::LoopStop, String),
    BudgetUsd(String),
    BudgetTokens,
    Drained,
    Tasks(usize),
    Failures(usize),
    ReviewCap { in_review: usize, cap: usize },
    Halted,
    Window,
    Interrupted,
    Stuck,
}

fn ended(report: String, exit_code: i32) -> VerbOutput {
    VerbOutput {
        stdout: report,
        stderr: String::new(),
        exit_code: u8::try_from(exit_code).unwrap_or(1),
    }
}

impl Stop {
    pub(super) fn pause_reason(&self) -> &'static str {
        match self {
            Self::BudgetUsd(_) => "budget-usd",
            Self::BudgetTokens => "budget-tokens",
            Self::Interrupted => "interrupted",
            Self::Stuck => "block-failed",
            _ => "quota",
        }
    }

    pub(super) fn recoverable(&self, resume: bool) -> bool {
        matches!(self, Self::Interrupted | Self::Stuck | Self::Quota)
            || resume
                && matches!(
                    self,
                    Self::Halted
                        | Self::Window
                        | Self::ReviewCap { .. }
                        | Self::BudgetUsd(_)
                        | Self::BudgetTokens
                )
    }

    pub(super) fn finish(&self, mut report: String, reviewed: usize, blocked: usize) -> VerbOutput {
        match self {
            Stop::Loop(reason, detail) => {
                report.push_str(&format!("stop: {} ({detail})\n", reason.as_str()));
                return ended(report, reason.code());
            }
            Stop::Quota => {
                report.push_str("stop: quota\n");
                return ended(report, exit::RUN_QUOTA);
            }
            Stop::BudgetUsd(detail) => {
                report.push_str(&format!("stop: budget-usd ({detail})\n"));
                return ended(report, exit::LOOP_BUDGET_USD);
            }
            Stop::BudgetTokens => {
                report.push_str("stop: budget-tokens\n");
                return ended(report, crate::error::LoopStop::BudgetTokens.code());
            }
            Stop::Drained => report.push_str("stop: drained\n"),
            Stop::Failures(count) => {
                report.push_str(&format!("stop: failures ({count} consecutive blocked)\n"));
                return ended(report, exit::REFUSAL);
            }
            Stop::Tasks(count) => report.push_str(&format!("stop: tasks ({count} attempted)\n")),
            Stop::Window => {
                report.push_str("stop: window\n");
                return VerbOutput::new(report, String::new());
            }
            Stop::Halted => report.push_str("stop: stop-file\n"),
            Stop::Interrupted => {
                report.push_str("stop: interrupted\n");
                return ended(report, exit::INTERRUPTED);
            }
            Stop::Stuck => {
                report.push_str("stop: block-failed\n");
                return ended(report, exit::FAILURE);
            }
            Stop::ReviewCap { in_review, cap } => {
                report.push_str(&format!(
                    "stop: review-cap ({in_review} in review, review_wip_cap {cap})\n"
                ));
                return VerbOutput {
                    stdout: report,
                    stderr: String::new(),
                    exit_code: u8::try_from(exit::RUN_REVIEW_CAP).unwrap_or(1),
                };
            }
        }
        if reviewed == 0 && blocked > 0 {
            return ended(report, exit::REFUSAL);
        }
        VerbOutput::new(report, String::new())
    }
}
