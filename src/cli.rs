//! The `clap` surface, Phase 0 only.

use std::path::PathBuf;

use clap::{Parser, Subcommand};

use crate::verbs::bench::BenchArgs;
use crate::verbs::findings::FindingsArgs;

mod start;
pub use start::StartArgs;

mod delivery;
mod ops;
mod project;
mod report;
mod task;

pub use delivery::{LoopArgs, PrArgs, QueueArgs, RoundArgs};
pub use ops::{CleanupArgs, HarnessArgs, NightlyArgs};
pub use project::{AcceptanceArgs, ArchiveArgs, InitArgs, MigrateArgs, NoteArgs, VerifyArgs};
pub use report::{
    AuditArgs, DailyArgs, IndexArgs, LintArgs, ListArgs, ReadyArgs, ScoreArgs, StatusArgs,
};
pub use task::{AddArgs, BlockArgs, DoneArgs, ExecArgs, ReviewArgs, TrackArgs};

#[derive(Debug, Parser)]
#[command(name = "medha", version, about = "Medha task ledger")]
pub struct Cli {
    /// Vault directory (overrides the configured one).
    #[arg(long, global = true, value_name = "PATH")]
    pub vault: Option<PathBuf>,

    /// Print failures as a JSON envelope on stderr.
    #[arg(long, global = true)]
    pub json: bool,

    /// Do not colour output.
    #[arg(long = "no-color", global = true)]
    pub no_color: bool,

    /// Override the clock, "YYYY-MM-DD HH:MM" (also `MDN_NOW`).
    #[arg(long, global = true, value_name = "YYYY-MM-DD HH:MM")]
    pub now: Option<String>,

    /// Seconds to wait for the vault lock before timing out (also `MEDHA_LOCK_TIMEOUT`, default 10).
    #[arg(
        long = "wait",
        alias = "lock-timeout",
        global = true,
        value_name = "SECONDS",
        allow_hyphen_values = true
    )]
    pub wait: Option<String>,

    /// Optional so a missing command is reported through `MedhaError`, which
    /// honours `--json`, rather than as a bare clap error.
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Inspect the configuration.
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
    /// The per-vault write lock.
    Lock {
        #[command(subcommand)]
        action: LockAction,
    },
    /// Claim a task: mark it in-progress, stamp its Run and record its baseline.
    Start(StartArgs),
    /// Close a task in review, or send it back with --reopen, or release it with --release.
    Done(DoneArgs),
    /// Move a task to review: finished by the work, not yet seen by a person.
    Review(ReviewArgs),
    /// Mark a task blocked, with the reason in its Note.
    Block(BlockArgs),
    /// Report commits that no task claims (read-only).
    Audit(AuditArgs),
    /// Collect git metadata for a task run (read-only).
    Trace {
        #[command(subcommand)]
        action: TraceAction,
    },
    /// Append to the monthly log, or archive a done task into it.
    Log {
        #[command(subcommand)]
        action: LogAction,
    },
    /// Health report for the configured vault (read-only without --check).
    Status(StatusArgs),
    /// Deterministic digest of one project.md (read-only).
    Index(IndexArgs),
    /// Counts and latency per harness, read from the receipts.
    Score(ScoreArgs),
    /// List the tasks of one project or of the vault (read-only).
    List(ListArgs),
    /// List the backlog tasks an agent may start now (read-only).
    Ready(ReadyArgs),
    /// What needs the person today, across the active projects (read-only).
    Daily(DailyArgs),
    /// Validate project notes against the protocol (read-only).
    Lint(LintArgs),
    /// Add a backlog task to a project.
    Add(AddArgs),
    /// Find or create the task for the work at hand and start it.
    Track(TrackArgs),
    /// Report the acceptance command, where it runs and the baseline recorded before the work.
    Acceptance(AcceptanceArgs),
    /// Run the acceptance command of verify.md and stamp the outcome on the task.
    Verify(VerifyArgs),
    /// Run a command inside the budget its task declares.
    Exec(ExecArgs),
    /// Create or extend a durable note under the project.
    Note(NoteArgs),
    /// Refuse to start an unattended round on a broken environment.
    Preflight,
    /// Close a round: merge branches into `round/<date>`, run e2e, stamp `loop.md`.
    Round(RoundArgs),
    /// Move the done tasks of a project to the month log.
    Archive(ArchiveArgs),
    /// Create the folder layout of a project: project.md, notes/, verify.md and loop.md.
    /// With --skills, write the nine skill files into a directory instead.
    Init(InitArgs),
    /// Copy the `nightly` prerelease of the plugin into a vault, or report what it has.
    Nightly(NightlyArgs),
    /// The queue of tasks waiting on a person: read it, close from it, send back.
    Queue(QueueArgs),
    /// The harness preference order, and the one config line that sets it.
    Harness(HarnessArgs),
    /// Remove the worktrees that done and review tasks no longer need.
    Cleanup(CleanupArgs),
    /// The contract of a round: the KPI, the bookkeeping, the eight stops, the plan gate.
    Loop(LoopArgs),
    /// Convert an old project layout to the single-file layout, on a copy or in place.
    Migrate(MigrateArgs),
    /// Open a pull request whose body is the repository template, filled in.
    Pr(PrArgs),
    /// Copy a done task into one trial per configuration, or compare the trials.
    Bench(BenchArgs),
    /// Write the findings of a pull request's review into `.medha/findings-<N>.md`.
    Findings(FindingsArgs),
}

#[derive(Debug, Subcommand)]
pub enum TraceAction {
    /// Print repo, branch, base, start time and the odd/tasks snapshot.
    Start {
        /// A directory inside the git repository.
        repo: PathBuf,
    },
    /// Print commits, diffstats and the odd docs changed since `start`.
    Finish {
        /// A directory inside the git repository.
        repo: PathBuf,
        /// The `base=` that `start` printed (may be empty).
        #[arg(allow_hyphen_values = true)]
        base_sha: String,
        /// The saved output of `start`.
        start_output_file: PathBuf,
        /// List `odd/tasks/<slug>.md` first, even when unchanged.
        #[arg(long, value_name = "SLUG")]
        slug: Option<String>,
        /// Also look up the pull request of the branch with `gh`.
        #[arg(long)]
        pr: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum LogAction {
    /// Append `- <time> · <event> · <slug>[ · <text>]` to `logs/<YYYY-MM>.md`.
    Event {
        /// The project folder.
        project_dir: PathBuf,
        /// init, created, run-started, run-finished, blocked, review, done, reopened, released, archived, migrated.
        event: String,
        /// A task slug, or `-` for a project-level event.
        #[arg(allow_hyphen_values = true)]
        slug: String,
        /// Free text, joined with spaces.
        #[arg(value_name = "TEXT", num_args = 0..)]
        text: Vec<String>,
    },
    /// Move the block of a done task from project.md into the month log.
    Archive {
        /// The project folder.
        project_dir: PathBuf,
        /// The project note.
        project_md: PathBuf,
        /// The slug of a done task.
        slug: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum ConfigAction {
    /// Print the resolved config file path and nothing else.
    Path,
}

#[derive(Debug, Subcommand)]
pub enum LockAction {
    /// Print the lock file path for the vault that owns DIR; creates nothing.
    Path {
        /// A vault, a project directory or a file inside one.
        dir: PathBuf,
    },
    /// Hold the vault lock of DIR while running a command, then release it.
    Run {
        /// A vault, a project directory or a file inside one.
        dir: PathBuf,
        /// The command and its arguments, after `--`.
        #[arg(required = true, trailing_var_arg = true, allow_hyphen_values = true)]
        command: Vec<String>,
    },
}
