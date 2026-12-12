use std::path::PathBuf;

use clap::{ArgGroup, Args};

/// `medha round --project <SLUG> --e2e <COMMAND> [--branch <NAME>]... [--dry-run]`.
#[derive(Debug, Args)]
pub struct RoundArgs {
    /// Project folder or `project:` slug.
    #[arg(long, value_name = "SLUG")]
    pub project: String,
    /// The end-to-end command; run on the round branch.
    #[arg(long, value_name = "COMMAND", allow_hyphen_values = true)]
    pub e2e: String,
    /// A branch merged into the round, in order; may be repeated.
    #[arg(long, value_name = "BRANCH")]
    pub branch: Vec<String>,
    /// Print the plan and write nothing.
    #[arg(long = "dry-run")]
    pub dry_run: bool,
}
/// `medha loop <COMMAND> [SLUG]` with `--project`, `--kpi` and `--failing`.
#[derive(Debug, Args)]
pub struct LoopArgs {
    /// kpi, round-start, round-end, status, check, stop, plan-stamp or plan-verify.
    #[arg(value_name = "COMMAND")]
    pub command: Option<String>,
    /// The condition of `stop`, or the task slug of `plan-stamp`/`plan-verify`.
    #[arg(value_name = "SLUG")]
    pub operand: Option<String>,
    /// Project folder under `<vault>/medha/`, its `project:` slug, or a directory that holds project.md.
    #[arg(long, value_name = "SLUG")]
    pub project: Option<String>,
    /// round-end: the value the KPI ended at.
    #[arg(long, value_name = "NUMBER", allow_hyphen_values = true)]
    pub kpi: Option<String>,
    /// round-end: the failing criteria; default is to run the suite and count its FAIL lines.
    #[arg(long, value_name = "COUNT", allow_hyphen_values = true)]
    pub failing: Option<String>,
}
/// `medha pr --title T --what-file F --why-file F --verified-file F [...]`.
#[derive(Debug, Args)]
pub struct PrArgs {
    /// A Conventional Commit subject: feat|fix|docs|test|refactor|chore.
    #[arg(long, value_name = "SUBJECT", allow_hyphen_values = true)]
    pub title: String,
    /// Replaces the comment under "What changed".
    #[arg(long = "what-file", value_name = "FILE")]
    pub what_file: PathBuf,
    /// Replaces the comment under "Why".
    #[arg(long = "why-file", value_name = "FILE")]
    pub why_file: PathBuf,
    /// Replaces the comment and the console block under "How it was verified".
    #[arg(long = "verified-file", value_name = "FILE")]
    pub verified_file: PathBuf,
    /// Appends `Closes #N` to the Why section.
    #[arg(long, value_name = "N")]
    pub closes: Option<String>,
    /// The branch the pull request targets.
    #[arg(long, value_name = "BRANCH", default_value = "main")]
    pub base: String,
    /// Open it as a draft.
    #[arg(long)]
    pub draft: bool,
    /// Leave the merge to a person instead of arming auto-merge.
    #[arg(long = "no-auto")]
    pub no_auto: bool,
    /// Print the rendered body and exit; no `gh`, no network.
    #[arg(long = "dry-run")]
    pub dry_run: bool,
}
/// `medha queue [PROJECT]`, or one mode flag with its arguments.
#[derive(Debug, Args)]
#[command(group(
    ArgGroup::new("mode").args(["accept", "accept_merged", "back", "digest", "weekly"])
))]
pub struct QueueArgs {
    /// PROJECT; then SLUG... with --accept, SLUG REASON with --back.
    #[arg(value_name = "PROJECT [SLUG...|SLUG REASON]")]
    pub args: Vec<String>,
    /// Close the named tasks in review as done.
    #[arg(long)]
    pub accept: bool,
    /// Close the tasks in review that are already on origin/main.
    #[arg(long = "accept-merged")]
    pub accept_merged: bool,
    /// Send a task in review back to in-progress, with a reason.
    #[arg(long)]
    pub back: bool,
    /// Land the tasks in review whose confidence is at or above land.threshold.
    #[arg(long)]
    pub land: bool,
    /// With --land: poll the pull request checks for up to SECONDS instead of refusing while one
    /// is still running. Zero refuses at once.
    #[arg(long = "poll", value_name = "SECONDS", default_value_t = 0)]
    pub poll_seconds: u64,
    /// The queue in a few lines; silent and exit 1 when there is nothing.
    #[arg(long)]
    pub digest: bool,
    /// The lessons of the week and the older ones no rule quotes.
    #[arg(long)]
    pub weekly: bool,
    /// The sentence worth keeping, required to close.
    #[arg(long, value_name = "ONE_LINE", allow_hyphen_values = true)]
    pub lesson: Option<String>,
    /// With --accept: close although the verdict failed or is stale.
    #[arg(long)]
    pub force: bool,
    /// With --accept-merged: close them instead of printing the plan.
    #[arg(long)]
    pub yes: bool,
    /// With --accept-merged: print the plan even with --yes.
    #[arg(long = "dry-run")]
    pub dry_run: bool,
}
