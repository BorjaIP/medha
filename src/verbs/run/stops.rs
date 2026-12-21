use crate::exit;
use crate::verbs::VerbOutput;

pub(super) enum Stop {
    Drained,
    Tasks(usize),
    ReviewCap { in_review: usize, cap: usize },
    Halted,
}

impl Stop {
    pub(super) fn finish(&self, mut report: String) -> VerbOutput {
        match self {
            Stop::Drained => report.push_str("stop: drained\n"),
            Stop::Tasks(count) => report.push_str(&format!("stop: tasks ({count} attempted)\n")),
            Stop::Halted => report.push_str("stop: stop-file\n"),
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
        VerbOutput::new(report, String::new())
    }
}
