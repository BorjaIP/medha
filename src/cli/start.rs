use clap::Args;

/// `medha start <project.md> <slug> [run-body]` or `medha start <slug> --project <P>`.
#[derive(Debug, Args)]
pub struct StartArgs {
    /// `<project.md>` (then SLUG follows), or SLUG when --project is given.
    #[arg(value_name = "PROJECT.MD|SLUG")]
    pub first: Option<String>,
    /// The task slug (positional form).
    #[arg(value_name = "SLUG")]
    pub second: Option<String>,
    /// The body of the **Run:** line (positional form).
    #[arg(value_name = "RUN-BODY", allow_hyphen_values = true)]
    pub third: Option<String>,
    /// Project folder under `<vault>/medha/`.
    #[arg(long, value_name = "SLUG")]
    pub project: Option<String>,
    /// The body of the **Run:** line.
    #[arg(long, value_name = "BODY", allow_hyphen_values = true)]
    pub run: Option<String>,
    /// Start although the review queue is at its cap, and say why.
    #[arg(
        long = "override-wip",
        value_name = "REASON",
        allow_hyphen_values = true
    )]
    pub override_wip: Option<String>,
    /// Do not run the acceptance command; record why.
    #[arg(
        long = "no-baseline",
        value_name = "REASON",
        allow_hyphen_values = true
    )]
    pub no_baseline: Option<String>,
    #[arg(
        long,
        help = "Take over a task that is already in progress; without it the start is refused"
    )]
    pub resume: bool,
    /// The worktree this run works in, written as a `**Worktree:**` line under the run.
    #[arg(long, value_name = "PATH")]
    pub worktree: Option<String>,
    /// The harness and model this run uses, written as `harness <type>:<model>`.
    #[arg(long, value_name = "TYPE[:MODEL]")]
    pub harness: Option<String>,
    /// A question asked before the work, recorded as a `**Question:**` line (up to five).
    #[arg(long, value_name = "QUESTION")]
    pub ask: Vec<String>,
    /// The answer to the --ask in the same position.
    #[arg(long, value_name = "ANSWER", allow_hyphen_values = true)]
    pub answer: Vec<String>,
}
