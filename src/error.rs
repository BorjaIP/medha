//! `MedhaError`: one variant per failure class of the exit-code table.

use std::fmt;

use thiserror::Error;

use crate::exit;

/// Why a loop round stopped; maps to exit codes 10 through 17.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopStop {
    BudgetTokens,
    BudgetWall,
    BudgetCalls,
    BudgetAttempts,
    Stall,
    Regression,
    RedBaseline,
    Gate,
    Goal,
}

impl LoopStop {
    /// Every stop reason, in exit-code order.
    pub const ALL: [LoopStop; 9] = [
        LoopStop::BudgetTokens,
        LoopStop::BudgetWall,
        LoopStop::BudgetCalls,
        LoopStop::BudgetAttempts,
        LoopStop::Stall,
        LoopStop::Regression,
        LoopStop::RedBaseline,
        LoopStop::Gate,
        LoopStop::Goal,
    ];

    #[must_use]
    pub fn code(self) -> i32 {
        exit::LOOP_FIRST
            + match self {
                LoopStop::BudgetTokens => 0,
                LoopStop::BudgetWall => 1,
                LoopStop::BudgetCalls => 2,
                LoopStop::BudgetAttempts => 3,
                LoopStop::Stall => 4,
                LoopStop::Regression => 5,
                LoopStop::RedBaseline => 6,
                LoopStop::Gate => 7,
                LoopStop::Goal => return exit::LOOP_GOAL,
            }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            LoopStop::BudgetTokens => "budget-tokens",
            LoopStop::BudgetWall => "budget-wall",
            LoopStop::BudgetCalls => "budget-calls",
            LoopStop::BudgetAttempts => "budget-attempts",
            LoopStop::Stall => "stall",
            LoopStop::Regression => "regression",
            LoopStop::RedBaseline => "red-baseline",
            LoopStop::Gate => "gate",
            LoopStop::Goal => "goal",
        }
    }
}

impl fmt::Display for LoopStop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Every way a `medha` invocation can fail. Each variant carries the human
/// message; [`MedhaError::code`] gives the process exit code.
#[derive(Debug, Error)]
pub enum MedhaError {
    /// Exit 1: operational failure, lint errors, nothing to do, task not found.
    #[error("{0}")]
    Failure(String),
    /// Exit 2: usage error, invalid flag, unreadable config, unlisted vault.
    #[error("{0}")]
    Usage(String),
    /// Exit 3: lock timeout, or a precondition state mismatch.
    #[error("{0}")]
    Conflict(String),
    /// Exit 4: malformed ledger contract.
    #[error("{0}")]
    Contract(String),
    /// Exit 5: verification failed, or Trace/Baseline missing on close.
    #[error("{0}")]
    Verification(String),
    /// Exit 6: receipt or gate refusal.
    #[error("{0}")]
    Refusal(String),
    /// Exit 7: review WIP cap reached, or the trace cites a harvested transcript.
    #[error("{0}")]
    ReviewCap(String),
    /// Exit 8: budget exceeded, or a preflight check failed.
    #[error("{0}")]
    Budget(String),
    /// Exit 9: a lesson is required or unusable when closing.
    #[error("{0}")]
    Lesson(String),
    /// Exit 20: a review finding has no disposition.
    #[error("{0}")]
    Findings(String),
    /// Exit 10..=17: a loop round stopped for the given reason.
    #[error("{message}")]
    LoopStop { reason: LoopStop, message: String },
    #[error("{0}")]
    Untrusted(String),
    /// Exit 130: interrupted by SIGINT.
    #[error("{0}")]
    Interrupted(String),
}

impl MedhaError {
    /// The process exit code for this failure.
    #[must_use]
    pub fn code(&self) -> i32 {
        match self {
            MedhaError::Failure(_) => exit::FAILURE,
            MedhaError::Usage(_) => exit::USAGE,
            MedhaError::Conflict(_) => exit::CONFLICT,
            MedhaError::Contract(_) => exit::CONTRACT,
            MedhaError::Verification(_) => exit::VERIFICATION,
            MedhaError::Refusal(_) => exit::REFUSAL,
            MedhaError::ReviewCap(_) => exit::REVIEW_CAP,
            MedhaError::Budget(_) => exit::BUDGET,
            MedhaError::Lesson(_) => exit::LESSON,
            MedhaError::Findings(_) => exit::FINDINGS,
            MedhaError::LoopStop { reason, .. } => reason.code(),
            MedhaError::Untrusted(_) => exit::UNTRUSTED,
            MedhaError::Interrupted(_) => exit::INTERRUPTED,
        }
    }

    /// Stable machine-readable name for the `"error"` field of the envelope.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            MedhaError::Failure(_) => "failure",
            MedhaError::Usage(_) => "usage",
            MedhaError::Conflict(_) => "conflict",
            MedhaError::Contract(_) => "contract",
            MedhaError::Verification(_) => "verification",
            MedhaError::Refusal(_) => "refusal",
            MedhaError::ReviewCap(_) => "review-cap",
            MedhaError::Budget(_) => "budget",
            MedhaError::Lesson(_) => "lesson",
            MedhaError::Findings(_) => "findings",
            MedhaError::LoopStop { reason, .. } => reason.as_str(),
            MedhaError::Untrusted(_) => "untrusted",
            MedhaError::Interrupted(_) => "interrupted",
        }
    }
}
