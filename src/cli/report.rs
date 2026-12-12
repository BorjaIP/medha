use std::path::PathBuf;

use clap::Args;

use crate::verbs::status::STALE_AFTER_HOURS;

/// `medha lint <project.md>...` or `medha lint --all`.
#[derive(Debug, Args)]
pub struct LintArgs {
    /// The notes to lint.
    #[arg(value_name = "FILE")]
    pub files: Vec<PathBuf>,
    /// Lint every project of the vault.
    #[arg(long)]
    pub all: bool,
}
/// `medha daily [--stale-hours N] [--done-hint N]`.
#[derive(Debug, Args)]
pub struct DailyArgs {
    /// An in-progress agent task started longer ago than this is stale.
    #[arg(
        long = "stale-hours",
        value_name = "N",
        default_value_t = 24,
        value_parser = clap::value_parser!(u32).range(1..)
    )]
    pub stale_hours: u32,
    /// Hint to archive when more tasks than this are done.
    #[arg(
        long = "done-hint",
        value_name = "N",
        default_value_t = 20,
        value_parser = clap::value_parser!(u32).range(1..)
    )]
    pub done_hint: u32,
}
/// `medha status [--check [--stale-after HOURS]]`.
#[derive(Debug, Args)]
pub struct StatusArgs {
    /// Also write `<vault>/medha/.board.json`: stale claims and the state of each PR in review.
    #[arg(long)]
    pub check: bool,
    /// An open Run older than this many hours is stale.
    #[arg(
        long = "stale-after",
        value_name = "HOURS",
        default_value_t = STALE_AFTER_HOURS,
        requires = "check"
    )]
    pub stale_after: u32,
}
/// `medha list [--project P] [--status S] [--waiting-on me] [--repo OWNER/NAME]`.
#[derive(Debug, Args)]
pub struct ListArgs {
    /// Only this project (folder or `project:` slug).
    #[arg(long, value_name = "SLUG")]
    pub project: Option<String>,
    /// Only tasks in this status.
    #[arg(
        long,
        value_name = "STATUS",
        value_parser = ["backlog", "in-progress", "review", "done", "blocked"]
    )]
    pub status: Option<String>,
    /// `me`: what waits on the person, that is every task in review.
    #[arg(long = "waiting-on", value_name = "WHO", value_parser = ["me"])]
    pub waiting_on: Option<String>,
    /// Only the project whose frontmatter `repo:` is this `owner/name`.
    #[arg(long, value_name = "OWNER/NAME")]
    pub repo: Option<String>,
}
/// `medha ready [--project P]`.
#[derive(Debug, Args)]
pub struct ReadyArgs {
    /// Only this project (folder or `project:` slug).
    #[arg(long, value_name = "SLUG")]
    pub project: Option<String>,
}
/// `medha audit [--repo PATH] [--since DATE] [--strict]`.
#[derive(Debug, Args)]
pub struct AuditArgs {
    /// The repository to audit (default: the one you are in).
    #[arg(long, value_name = "PATH")]
    pub repo: Option<PathBuf>,
    /// The `git log --since` range (default `14 days ago`).
    #[arg(
        long,
        value_name = "DATE",
        default_value = "14 days ago",
        allow_hyphen_values = true
    )]
    pub since: String,
    /// Exit 1 when something is unclaimed.
    #[arg(long)]
    pub strict: bool,
}
/// `medha index <project.md> [--stale-hours N] [--done-hint N]`.
/// `medha score <project> [--by harness]`.
#[derive(Debug, Args)]
pub struct ScoreArgs {
    /// Project folder under `<vault>/medha/`.
    #[arg(value_name = "PROJECT")]
    pub project: String,
    /// Group by `harness`; any other field is a usage error.
    #[arg(long, value_name = "FIELD")]
    pub by: Option<String>,
}
#[derive(Debug, Args)]
pub struct IndexArgs {
    /// The project note to digest.
    pub file: PathBuf,
    /// An in-progress agent task started longer ago than this is stale.
    #[arg(long = "stale-hours", value_name = "N", default_value_t = 24)]
    pub stale_hours: u32,
    /// Hint to archive when more tasks than this are done.
    #[arg(long = "done-hint", value_name = "N", default_value_t = 20)]
    pub done_hint: u32,
}
