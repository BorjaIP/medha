use crate::exit;
use crate::verbs::VerbOutput;

pub(super) enum Stop {
    Drained,
    Tasks(usize),
    ReviewCap { in_review: usize, cap: usize },
    Halted,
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
    pub(super) fn finish(&self, mut report: String, reviewed: usize, blocked: usize) -> VerbOutput {
        match self {
            Stop::Drained => report.push_str("stop: drained\n"),
            Stop::Tasks(count) => report.push_str(&format!("stop: tasks ({count} attempted)\n")),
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
