use clap::Args;

#[derive(Debug, Args)]
pub struct StartArgs {
    #[arg(help = "`<project.md>` (then SLUG follows), or SLUG when --project is given")]
    #[arg(value_name = "PROJECT.MD|SLUG")]
    pub first: Option<String>,
    #[arg(help = "The task slug (positional form)")]
    #[arg(value_name = "SLUG")]
    pub second: Option<String>,
    #[arg(help = "The body of the **Run:** line (positional form)")]
    #[arg(value_name = "RUN-BODY", allow_hyphen_values = true)]
    pub third: Option<String>,
    #[arg(help = "Project folder under `<vault>/medha/`")]
    #[arg(long, value_name = "SLUG")]
    pub project: Option<String>,
    #[arg(help = "The body of the **Run:** line")]
    #[arg(long, value_name = "BODY", allow_hyphen_values = true)]
    pub run: Option<String>,
    #[arg(help = "Start although the review queue is at its cap, and say why")]
    #[arg(
        long = "override-wip",
        value_name = "REASON",
        allow_hyphen_values = true
    )]
    pub override_wip: Option<String>,
    #[arg(help = "Do not run the acceptance command; record why")]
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
    #[arg(
        help = "The worktree this run works in, written as a `**Worktree:**` line under the run"
    )]
    #[arg(long, value_name = "PATH")]
    pub worktree: Option<String>,
    #[arg(help = "The harness and model this run uses, written as `harness <type>:<model>`")]
    #[arg(long, value_name = "TYPE[:MODEL]")]
    pub harness: Option<String>,
    #[arg(
        long,
        help = "The tier this run is on: haiku|sonnet|opus|top (read from --harness MODEL when omitted)"
    )]
    #[arg(value_name = "TIER")]
    pub tier: Option<String>,
    #[arg(help = "Run above the tier the task allows, and say why; earned by two failed fixes")]
    #[arg(long, value_name = "REASON", allow_hyphen_values = true)]
    pub escalate: Option<String>,
    #[arg(
        help = "A question asked before the work, recorded as a `**Question:**` line (up to five)"
    )]
    #[arg(long, value_name = "QUESTION")]
    pub ask: Vec<String>,
    #[arg(help = "The answer to the --ask in the same position")]
    #[arg(long, value_name = "ANSWER", allow_hyphen_values = true)]
    pub answer: Vec<String>,
}
