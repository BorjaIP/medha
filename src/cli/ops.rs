use clap::Args;
use std::time::Duration;

use super::quota::{QuotaTerms, duration};

#[derive(Debug, Args)]
pub struct HarnessArgs {
    #[arg(
        help = "`list` shows the drivers; `set` changes the order; with no arguments it shows the order"
    )]
    #[arg(value_name = "COMMAND")]
    pub command: Option<String>,
    #[arg(help = "The names after `set`, comma-separated or one per argument")]
    #[arg(value_name = "NAMES")]
    pub names: Vec<String>,
}
#[derive(Debug, Args)]
pub struct SkillsArgs {
    #[arg(help = "`check` compares installed skills with the embedded ones and writes nothing")]
    #[arg(value_name = "COMMAND")]
    pub command: String,
    #[arg(
        help = "A skills directory to check, repeatable (default: ~/.claude/skills and ~/.hermes/skills)"
    )]
    #[arg(long, value_name = "DIR")]
    pub dir: Vec<std::path::PathBuf>,
}
#[derive(Debug, Args)]
pub struct CleanupArgs {
    #[arg(help = "Only this project (folder or `project:` slug)")]
    #[arg(long, value_name = "SLUG")]
    pub project: Option<String>,
    #[arg(help = "Remove nothing: print each path that would go, with why, and each refusal")]
    #[arg(long = "dry-run")]
    pub dry_run: bool,
}
#[derive(Debug, Args)]
pub struct NightlyArgs {
    #[arg(
        help = "`install` (copy the release assets), `check` (report the versions), `guard` (the overnight launch check, which takes no vault), `due` (exit 0 inside the night window, 7 outside it), `status` (the schedule) or `timer` (the systemd units)"
    )]
    #[arg(value_name = "install|check|guard|due|status|timer")]
    pub first: Option<String>,
    #[arg(
        help = "The vault: a folder that holds `.obsidian/`. `guard`, `due`, `status` and `timer` take none"
    )]
    #[arg(value_name = "VAULT")]
    pub second: Option<String>,
    #[arg(help = "The repository whose `nightly` release is read (default `BorjaIP/medha`)")]
    #[arg(long, value_name = "OWNER/NAME")]
    pub repo: Option<String>,
    #[arg(help = "guard: the executor peer as HOST:PORT (also `MEDHA_PEER`)")]
    #[arg(long, value_name = "HOST:PORT")]
    pub peer: Option<String>,
    #[arg(help = "guard: the clock time the night has to stop, HH:MM")]
    #[arg(long, value_name = "HH:MM")]
    pub until: Option<String>,
    #[arg(help = "guard: keep trying the peer for this many seconds before failing")]
    #[arg(long, value_name = "SECONDS")]
    pub retry: Option<u64>,
    #[arg(
        help = "due, status, timer: the project folder under `<vault>/medha/`, its `project:` slug, or a directory that holds project.md"
    )]
    #[arg(long, value_name = "SLUG")]
    pub project: Option<String>,
    #[arg(help = "timer: print the unit files and write nothing")]
    #[arg(long)]
    pub print: bool,
}
#[derive(Clone, Debug, Args)]
pub struct RunArgs {
    #[arg(long, value_name = "SLUG", conflicts_with_all = ["preset", "tasks", "list_runs"], help = "Iterate one mode::goal task until stop: holds")]
    pub goal: Option<String>,
    #[arg(long, value_name = "N", requires = "goal", value_parser = clap::value_parser!(u8).range(1..=100), help = "Maximum goal iterations (1 to 100; default 10)")]
    pub iterations: Option<u8>,
    #[arg(help = "Project folder or `project:` slug")]
    #[arg(long, value_name = "SLUG")]
    pub project: String,
    #[arg(
        long,
        conflicts_with = "dry_run",
        help = "Resume the newest compatible interrupted run using its original task limit"
    )]
    pub resume: bool,
    #[arg(long, conflicts_with_all = ["resume", "dry_run", "command"], help = "List run states without starting a worker")]
    pub list_runs: bool,
    #[arg(long, value_name = "RUN_ID", conflicts_with_all = ["list_runs", "resume", "dry_run", "command", "goal", "harness", "preset"], help = "Mark an interrupted run as abandoned without stopping processes or changing tasks")]
    pub abandon: Option<String>,
    #[arg(long, value_parser = ["night"], help = "Use the night settings from loop.md")]
    pub preset: Option<String>,
    #[arg(
        long,
        value_name = "HH:MM",
        help = "Start no more tasks after this local time"
    )]
    pub until: Option<String>,
    #[arg(
        long,
        value_name = "N",
        help = "Maximum tasks (default 1; at night 5 or night-tasks)"
    )]
    pub tasks: Option<usize>,
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u8).range(1..=8), help = "Tasks at once (1 to 8; default 1)")]
    pub parallel: Option<u8>,
    #[arg(help = "The cap for a task that declares none, for example `80k,25m,3a`")]
    #[arg(long, value_name = "SPEC", allow_hyphen_values = true)]
    pub budget: Option<String>,
    #[arg(help = "The branch to cut each task from and open pull requests against")]
    #[arg(long, value_name = "BRANCH")]
    pub base: Option<String>,
    #[arg(help = "Do not push or open a pull request; review with the commit as the trace")]
    #[arg(long = "no-pr")]
    pub no_pr: bool,
    #[arg(
        long,
        conflicts_with_all = ["goal", "resume"],
        help = "Commit what a successful driver left uncommitted, before verify"
    )]
    pub commit: bool,
    #[arg(long, help = "Skip the run digest note")]
    pub no_digest: bool,
    #[arg(help = "Print the schedule and change nothing")]
    #[arg(long = "dry-run")]
    pub dry_run: bool,
    #[arg(
        long,
        conflicts_with = "command",
        help = "Driver declared in config.md"
    )]
    pub harness: Option<String>,
    #[arg(long, requires = "command", conflicts_with = "harness", value_name = "A|B", value_parser = crate::config::quota_terms, help = "Pause when the command output contains any of these texts")]
    pub quota: Option<QuotaTerms>,
    #[arg(long, default_value = "15m", value_name = "DURATION", value_parser = duration, help = "Initial wait after a quota hit (90s, 15m, 2h)")]
    pub quota_wait: Duration,
    #[arg(long, default_value = "2h", value_name = "DURATION", value_parser = duration, help = "Longest wait per pause")]
    pub quota_max_wait: Duration,
    #[arg(long, default_value = "6h", value_name = "DURATION", value_parser = duration, help = "Longest total time paused on quota")]
    pub quota_total: Duration,
    #[arg(
        long,
        conflicts_with = "command",
        help = "Value of {model} in the driver command"
    )]
    pub model: Option<String>,
    #[arg(
        help = "The command to run, after `--`; `{slug}`, `{worktree}` and `{brief}` in its arguments are replaced"
    )]
    #[arg(last = true, allow_hyphen_values = true, value_name = "COMMAND")]
    pub command: Vec<String>,
}
