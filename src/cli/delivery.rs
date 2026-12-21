use std::path::PathBuf;

use clap::{ArgGroup, Args};

#[derive(Debug, Args)]
pub struct RoundArgs {
    #[arg(help = "Project folder or `project:` slug")]
    #[arg(long, value_name = "SLUG")]
    pub project: String,
    #[arg(help = "The end-to-end command; run on the round branch")]
    #[arg(long, value_name = "COMMAND", allow_hyphen_values = true)]
    pub e2e: String,
    #[arg(help = "A branch merged into the round, in order; may be repeated")]
    #[arg(long, value_name = "BRANCH")]
    pub branch: Vec<String>,
    #[arg(help = "Print the plan and write nothing")]
    #[arg(long = "dry-run")]
    pub dry_run: bool,
}
#[derive(Debug, Args)]
pub struct LoopArgs {
    #[arg(
        help = "kpi, round-start, round-end, iter-end, status, check, contract, stop, plan-stamp or plan-verify"
    )]
    #[arg(value_name = "COMMAND")]
    pub command: Option<String>,
    #[arg(help = "The condition of `stop`, or the task slug of `plan-stamp`/`plan-verify`")]
    #[arg(value_name = "SLUG")]
    pub operand: Option<String>,
    #[arg(
        help = "Project folder under `<vault>/medha/`, its `project:` slug, or a directory that holds project.md"
    )]
    #[arg(long, value_name = "SLUG")]
    pub project: Option<String>,
    #[arg(help = "round-end: the value the KPI ended at")]
    #[arg(long, value_name = "NUMBER", allow_hyphen_values = true)]
    pub kpi: Option<String>,
    #[arg(
        help = "round-end: the failing criteria; default is to run the suite and count its FAIL lines"
    )]
    #[arg(long, value_name = "COUNT", allow_hyphen_values = true)]
    pub failing: Option<String>,
}
#[derive(Debug, Args)]
pub struct PrArgs {
    #[arg(help = "A Conventional Commit subject: feat|fix|docs|test|refactor|chore")]
    #[arg(long, value_name = "SUBJECT", allow_hyphen_values = true)]
    pub title: String,
    #[arg(help = "Replaces the comment under \"What changed\"")]
    #[arg(long = "what-file", value_name = "FILE")]
    pub what_file: PathBuf,
    #[arg(help = "Replaces the comment under \"Why\"")]
    #[arg(long = "why-file", value_name = "FILE")]
    pub why_file: PathBuf,
    #[arg(help = "Replaces the comment and the console block under \"How it was verified\"")]
    #[arg(long = "verified-file", value_name = "FILE")]
    pub verified_file: PathBuf,
    #[arg(help = "Appends `Closes #N` to the Why section")]
    #[arg(long, value_name = "N")]
    pub closes: Option<String>,
    #[arg(help = "The branch the pull request targets")]
    #[arg(long, value_name = "BRANCH", default_value = "main")]
    pub base: String,
    #[arg(help = "Open it as a draft")]
    #[arg(long)]
    pub draft: bool,
    #[arg(help = "Leave the merge to a person instead of arming auto-merge")]
    #[arg(long = "no-auto")]
    pub no_auto: bool,
    #[arg(help = "Print the rendered body and exit; no `gh`, no network")]
    #[arg(long = "dry-run")]
    pub dry_run: bool,
}
#[derive(Debug, Args)]
#[command(group(
    ArgGroup::new("mode").args(["accept", "accept_merged", "back", "digest", "weekly"])
))]
pub struct QueueArgs {
    #[arg(help = "PROJECT; then SLUG... with --accept, SLUG REASON with --back")]
    #[arg(value_name = "PROJECT [SLUG...|SLUG REASON]")]
    pub args: Vec<String>,
    #[arg(help = "Close the named tasks in review as done")]
    #[arg(long)]
    pub accept: bool,
    #[arg(help = "Close the tasks in review that are already on origin/main")]
    #[arg(long = "accept-merged")]
    pub accept_merged: bool,
    #[arg(help = "Send a task in review back to in-progress, with a reason")]
    #[arg(long)]
    pub back: bool,
    #[arg(help = "Land the tasks in review whose confidence is at or above land.threshold")]
    #[arg(long)]
    pub land: bool,
    #[arg(
        help = "With --land: poll the pull request checks for up to SECONDS instead of refusing while one is still running. Zero refuses at once"
    )]
    #[arg(long = "poll", value_name = "SECONDS", default_value_t = 0)]
    pub poll_seconds: u64,
    #[arg(help = "The queue in a few lines; silent and exit 1 when there is nothing")]
    #[arg(long)]
    pub digest: bool,
    #[arg(help = "The lessons of the week and the older ones no rule quotes")]
    #[arg(long)]
    pub weekly: bool,
    #[arg(help = "The sentence worth keeping, required to close")]
    #[arg(long, value_name = "ONE_LINE", allow_hyphen_values = true)]
    pub lesson: Option<String>,
    #[arg(help = "With --accept: close although the verdict failed or is stale")]
    #[arg(long)]
    pub force: bool,
    #[arg(help = "With --accept-merged: close them instead of printing the plan")]
    #[arg(long)]
    pub yes: bool,
    #[arg(help = "With --accept-merged: print the plan even with --yes")]
    #[arg(long = "dry-run")]
    pub dry_run: bool,
}
