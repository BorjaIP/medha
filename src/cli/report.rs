use std::path::PathBuf;

use clap::Args;

use crate::verbs::status::STALE_AFTER_HOURS;

#[derive(Debug, Args)]
pub struct LintArgs {
    #[arg(help = "The notes to lint")]
    #[arg(value_name = "FILE")]
    pub files: Vec<PathBuf>,
    #[arg(help = "Lint every project of the vault")]
    #[arg(long)]
    pub all: bool,
    #[arg(
        help = "Report the receipts, runs and approvals that no longer say what happened, and the command that resolves each"
    )]
    #[arg(long, conflicts_with_all = ["files", "all"])]
    pub receipts: bool,
    #[arg(
        help = "With --receipts, append an audit Note to each task whose receipt is not its own"
    )]
    #[arg(long, requires = "receipts")]
    pub annotate: bool,
    #[arg(help = "With --receipts, only this project")]
    #[arg(long, value_name = "PROJECT", requires = "receipts")]
    pub project: Option<String>,
}
#[derive(Debug, Args)]
pub struct DailyArgs {
    #[arg(help = "An in-progress agent task started longer ago than this is stale")]
    #[arg(
        long = "stale-hours",
        value_name = "N",
        default_value_t = 24,
        value_parser = clap::value_parser!(u32).range(1..)
    )]
    pub stale_hours: u32,
    #[arg(help = "Hint to archive when more tasks than this are done")]
    #[arg(
        long = "done-hint",
        value_name = "N",
        default_value_t = 20,
        value_parser = clap::value_parser!(u32).range(1..)
    )]
    pub done_hint: u32,
}
#[derive(Debug, Args)]
pub struct StatusArgs {
    #[arg(
        long,
        conflicts_with = "check",
        help = "Show recorded runs by project and harness without writing or querying the forge"
    )]
    pub agents: bool,
    #[arg(
        help = "Also write `<vault>/medha/.board.json`: stale claims and the state of each PR in review"
    )]
    #[arg(long)]
    pub check: bool,
    #[arg(help = "An open Run older than this many hours is stale")]
    #[arg(
        long = "stale-after",
        value_name = "HOURS",
        default_value_t = STALE_AFTER_HOURS,
        requires = "check"
    )]
    pub stale_after: u32,
}
#[derive(Debug, Args)]
pub struct ListArgs {
    #[arg(help = "Only this project (folder or `project:` slug)")]
    #[arg(long, value_name = "SLUG")]
    pub project: Option<String>,
    #[arg(help = "Only tasks in this status")]
    #[arg(
        long,
        value_name = "STATUS",
        value_parser = ["backlog", "in-progress", "review", "done", "blocked"]
    )]
    pub status: Option<String>,
    #[arg(help = "`me`: what waits on the person, that is every task in review")]
    #[arg(long = "waiting-on", value_name = "WHO", value_parser = ["me"])]
    pub waiting_on: Option<String>,
    #[arg(help = "Only the project whose frontmatter `repo:` is this `owner/name`")]
    #[arg(long, value_name = "OWNER/NAME")]
    pub repo: Option<String>,
}
#[derive(Debug, Args)]
pub struct ReadyArgs {
    #[arg(help = "Only this project (folder or `project:` slug)")]
    #[arg(long, value_name = "SLUG")]
    pub project: Option<String>,
}
#[derive(Debug, Args)]
pub struct AuditArgs {
    #[arg(help = "The repository to audit (default: the one you are in)")]
    #[arg(long, value_name = "PATH")]
    pub repo: Option<PathBuf>,
    #[arg(help = "The `git log --since` range (default `14 days ago`)")]
    #[arg(
        long,
        value_name = "DATE",
        default_value = "14 days ago",
        allow_hyphen_values = true
    )]
    pub since: String,
    #[arg(help = "Exit 1 when something is unclaimed")]
    #[arg(long)]
    pub strict: bool,
}
#[derive(Debug, Args)]
pub struct ScoreArgs {
    #[arg(help = "Project folder under `<vault>/medha/`")]
    #[arg(value_name = "PROJECT")]
    pub project: String,
    #[arg(help = "Group by `harness`; any other field is a usage error")]
    #[arg(long, value_name = "FIELD")]
    pub by: Option<String>,
}
#[derive(Debug, Args)]
pub struct IndexArgs {
    #[arg(help = "The project note to digest")]
    pub file: PathBuf,
    #[arg(help = "An in-progress agent task started longer ago than this is stale")]
    #[arg(long = "stale-hours", value_name = "N", default_value_t = 24)]
    pub stale_hours: u32,
    #[arg(help = "Hint to archive when more tasks than this are done")]
    #[arg(long = "done-hint", value_name = "N", default_value_t = 20)]
    pub done_hint: u32,
}
