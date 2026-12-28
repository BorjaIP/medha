use std::fmt;

use thiserror::Error;

use crate::exit;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopStop {
    BudgetUsd,
    BudgetTokens,
    BudgetWall,
    BudgetCalls,
    BudgetAttempts,
    Stall,
    Regression,
    RedBaseline,
    Gate,
    Goal,
    Plateau,
}

impl LoopStop {
    pub const ALL: [LoopStop; 11] = [
        LoopStop::BudgetUsd,
        LoopStop::BudgetTokens,
        LoopStop::BudgetWall,
        LoopStop::BudgetCalls,
        LoopStop::BudgetAttempts,
        LoopStop::Stall,
        LoopStop::Regression,
        LoopStop::RedBaseline,
        LoopStop::Gate,
        LoopStop::Goal,
        LoopStop::Plateau,
    ];

    #[must_use]
    pub fn code(self) -> i32 {
        exit::LOOP_FIRST
            + match self {
                LoopStop::BudgetUsd => return exit::LOOP_BUDGET_USD,
                LoopStop::BudgetTokens => 0,
                LoopStop::BudgetWall => 1,
                LoopStop::BudgetCalls => 2,
                LoopStop::BudgetAttempts => 3,
                LoopStop::Stall => 4,
                LoopStop::Regression => 5,
                LoopStop::RedBaseline => 6,
                LoopStop::Gate => 7,
                LoopStop::Goal => return exit::LOOP_GOAL,
                LoopStop::Plateau => return exit::LOOP_PLATEAU,
            }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            LoopStop::BudgetUsd => "budget-usd",
            LoopStop::BudgetTokens => "budget-tokens",
            LoopStop::BudgetWall => "budget-wall",
            LoopStop::BudgetCalls => "budget-calls",
            LoopStop::BudgetAttempts => "budget-attempts",
            LoopStop::Stall => "stall",
            LoopStop::Regression => "regression",
            LoopStop::RedBaseline => "red-baseline",
            LoopStop::Gate => "gate",
            LoopStop::Goal => "goal",
            LoopStop::Plateau => "plateau",
        }
    }
}

impl fmt::Display for LoopStop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Error)]
pub enum MedhaError {
    #[error("{0}")]
    Failure(String),
    #[error("{0}")]
    Usage(String),
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    Contract(String),
    #[error("{0}")]
    Verification(String),
    #[error("{0}")]
    Refusal(String),
    #[error("{0}")]
    ReviewCap(String),
    #[error("{0}")]
    Budget(String),
    #[error("{0}")]
    Lesson(String),
    #[error("{0}")]
    Findings(String),
    #[error("{message}")]
    LoopStop { reason: LoopStop, message: String },
    #[error("{0}")]
    Untrusted(String),
    #[error("{0}")]
    Interrupted(String),
}

impl MedhaError {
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
