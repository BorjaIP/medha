use std::path::PathBuf;

use clap::{Parser, Subcommand};

use crate::verbs::bench::BenchArgs;
use crate::verbs::findings::FindingsArgs;

mod start;
pub use start::StartArgs;

mod delivery;
mod ops;
mod project;
mod quota;
mod report;
mod task;

pub use delivery::{LoopArgs, PrArgs, QueueArgs, RoundArgs};
pub use ops::{CleanupArgs, HarnessArgs, NightlyArgs, RunArgs, SkillsArgs};
pub use project::{AcceptanceArgs, ArchiveArgs, InitArgs, MigrateArgs, NoteArgs, VerifyArgs};
pub use report::{
    AuditArgs, DailyArgs, IndexArgs, LintArgs, ListArgs, ReadyArgs, ScoreArgs, StatusArgs,
};
pub use task::{AddArgs, BlockArgs, DoneArgs, ExecArgs, ReviewArgs, TrackArgs};

#[derive(Debug, Parser)]
#[command(name = "medha", version, about = "Medha task ledger")]
pub struct Cli {
    #[arg(help = "Vault directory (overrides the configured one)")]
    #[arg(long, global = true, value_name = "PATH")]
    pub vault: Option<PathBuf>,

    #[arg(help = "Print failures as a JSON envelope on stderr")]
    #[arg(long, global = true)]
    pub json: bool,

    #[arg(help = "Do not colour output")]
    #[arg(long = "no-color", global = true)]
    pub no_color: bool,

    #[arg(help = "Override the clock, \"YYYY-MM-DD HH:MM\" (also `MDN_NOW`)")]
    #[arg(long, global = true, value_name = "YYYY-MM-DD HH:MM")]
    pub now: Option<String>,

    #[arg(
        help = "Seconds to wait for the vault lock before timing out (also `MEDHA_LOCK_TIMEOUT`, default 10)"
    )]
    #[arg(
        long = "wait",
        alias = "lock-timeout",
        global = true,
        value_name = "SECONDS",
        allow_hyphen_values = true
    )]
    pub wait: Option<String>,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    #[command(about = "Inspect the configuration")]
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
    #[command(about = "The per-vault write lock")]
    Lock {
        #[command(subcommand)]
        action: LockAction,
    },
    #[command(about = "Claim a task: mark it in-progress, stamp its Run and record its baseline")]
    Start(StartArgs),
    #[command(
        about = "Close a task in review, or send it back with --reopen, or release it with --release"
    )]
    Done(DoneArgs),
    #[command(about = "Move a task to review: finished by the work, not yet seen by a person")]
    Review(ReviewArgs),
    #[command(about = "Mark a task blocked, with the reason in its Note")]
    Block(BlockArgs),
    #[command(about = "Report commits that no task claims (read-only)")]
    Audit(AuditArgs),
    #[command(about = "Collect git metadata for a task run (read-only)")]
    Trace {
        #[command(subcommand)]
        action: TraceAction,
    },
    #[command(about = "Append to the monthly log, or archive a done task into it")]
    Log {
        #[command(subcommand)]
        action: LogAction,
    },
    #[command(about = "Health report for the configured vault (read-only without --check)")]
    Status(StatusArgs),
    #[command(about = "Deterministic digest of one project.md (read-only)")]
    Index(IndexArgs),
    #[command(about = "Counts and latency per harness, read from the receipts")]
    Score(ScoreArgs),
    #[command(about = "List the tasks of one project or of the vault (read-only)")]
    List(ListArgs),
    #[command(about = "List the backlog tasks an agent may start now (read-only)")]
    Ready(ReadyArgs),
    #[command(about = "What needs the person today, across the active projects (read-only)")]
    Daily(DailyArgs),
    #[command(about = "Validate project notes against the protocol (read-only)")]
    Lint(LintArgs),
    #[command(about = "Add a backlog task to a project")]
    Add(AddArgs),
    #[command(about = "Find or create the task for the work at hand and start it")]
    Track(TrackArgs),
    #[command(
        about = "Report the acceptance command, where it runs and the baseline recorded before the work"
    )]
    Acceptance(AcceptanceArgs),
    #[command(about = "Run the acceptance command of verify.md and stamp the outcome on the task")]
    Verify(VerifyArgs),
    #[command(about = "Run a command inside the budget its task declares")]
    Exec(ExecArgs),
    #[command(about = "Create or extend a durable note under the project")]
    Note(NoteArgs),
    #[command(about = "Refuse to start an unattended round on a broken environment")]
    Preflight,
    #[command(
        about = "Close a round: merge branches into `round/<date>`, run e2e, stamp `loop.md`"
    )]
    Round(RoundArgs),
    #[command(about = "Move the done tasks of a project to the month log")]
    Archive(ArchiveArgs),
    #[command(
        about = "Create the folder layout of a project: project.md, notes/, verify.md and loop.md. With --skills, write the nine skill files into a directory instead"
    )]
    Init(InitArgs),
    #[command(
        about = "The `nightly` plugin prerelease, the overnight launch guard, and when the night loop runs"
    )]
    Nightly(NightlyArgs),
    #[command(about = "The queue of tasks waiting on a person: read it, close from it, send back")]
    Queue(QueueArgs),
    #[command(about = "The harness preference order, and the one config line that sets it")]
    Harness(HarnessArgs),
    #[command(
        about = "Report installed skills that differ from the embedded ones, or call a retired script (read-only)"
    )]
    Skills(SkillsArgs),
    #[command(about = "Remove the worktrees that done and review tasks no longer need")]
    Cleanup(CleanupArgs),
    #[command(
        about = "Run the owner's command on ready tasks, one at a time by default, each in its own worktree, and leave each in review or blocked"
    )]
    Run(RunArgs),
    #[command(
        about = "The contract of a round: the KPI, the bookkeeping, the eight stops, the plan gate"
    )]
    Loop(LoopArgs),
    #[command(
        about = "Convert an old project layout to the single-file layout, on a copy or in place"
    )]
    Migrate(MigrateArgs),
    #[command(about = "Open a pull request whose body is the repository template, filled in")]
    Pr(PrArgs),
    #[command(about = "Copy a done task into one trial per configuration, or compare the trials")]
    Bench(BenchArgs),
    #[command(
        about = "Write the findings of a pull request's review into `.medha/findings-<N>.md`"
    )]
    Findings(FindingsArgs),
}

#[derive(Debug, Subcommand)]
pub enum TraceAction {
    #[command(
        about = "Print repo, branch, base, start time and the configured trace.docs snapshot"
    )]
    Start {
        #[arg(help = "A directory inside the git repository (default: the current one)")]
        #[arg(default_value = ".")]
        repo: PathBuf,
    },
    #[command(about = "Print commits, diffstats and the documents changed since `start`")]
    Finish {
        #[arg(help = "A directory inside the git repository")]
        repo: PathBuf,
        #[arg(help = "The `base=` that `start` printed (may be empty)")]
        #[arg(allow_hyphen_values = true)]
        base_sha: String,
        #[arg(help = "The saved output of `start`")]
        start_output_file: PathBuf,
        #[arg(help = "List `<slug>.md` in trace.docs first, even when unchanged")]
        #[arg(long, value_name = "SLUG")]
        slug: Option<String>,
        #[arg(help = "Also look up the pull request of the branch with `gh`")]
        #[arg(long)]
        pr: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum LogAction {
    #[command(about = "Append `- <time> · <event> · <slug>[ · <text>]` to `logs/<YYYY-MM>.md`")]
    Event {
        #[arg(help = "The project folder")]
        project_dir: PathBuf,
        #[arg(
            help = "init, created, run-started, run-finished, blocked, review, done, reopened, released, archived, migrated, audited"
        )]
        event: String,
        #[arg(help = "A task slug, or `-` for a project-level event")]
        #[arg(allow_hyphen_values = true)]
        slug: String,
        #[arg(help = "Free text, joined with spaces")]
        #[arg(value_name = "TEXT", num_args = 0..)]
        text: Vec<String>,
    },
    #[command(about = "Move the block of a done task from project.md into the month log")]
    Archive {
        #[arg(help = "The project folder")]
        project_dir: PathBuf,
        #[arg(help = "The project note")]
        project_md: PathBuf,
        #[arg(help = "The slug of a done task")]
        slug: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum ConfigAction {
    #[command(about = "Print the resolved config file path and nothing else")]
    Path,
}

#[derive(Debug, Subcommand)]
pub enum LockAction {
    #[command(about = "Print the lock file path for the vault that owns DIR; creates nothing")]
    Path {
        #[arg(help = "A vault, a project directory or a file inside one")]
        dir: PathBuf,
    },
    #[command(about = "Hold the vault lock of DIR while running a command, then release it")]
    Run {
        #[arg(help = "A vault, a project directory or a file inside one")]
        dir: PathBuf,
        #[arg(help = "The command and its arguments, after `--`")]
        #[arg(required = true, trailing_var_arg = true, allow_hyphen_values = true)]
        command: Vec<String>,
    },
}
