//! The `clap` surface, Phase 0 only.

use std::path::PathBuf;

use clap::{ArgGroup, Args, Parser, Subcommand};

use crate::verbs::findings::FindingsArgs;
use crate::verbs::status::STALE_AFTER_HOURS;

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
    /// Write the findings of a pull request's review into `.medha/findings-<N>.md`.
    Findings(FindingsArgs),
}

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

/// `medha migrate <PROJECT_DIR> --dest <DIR>` or `--apply`.
#[derive(Debug, Args)]
#[command(group(ArgGroup::new("mode").required(true).args(["dest", "apply"])))]
pub struct MigrateArgs {
    /// The old project folder.
    pub project_dir: PathBuf,
    /// Dry run: migrate a copy here (absent or empty); the source is never modified.
    #[arg(long, value_name = "DIR")]
    pub dest: Option<PathBuf>,
    /// Migrate in place, under the vault lock; the git tree must be clean.
    #[arg(long)]
    pub apply: bool,
    /// Written as `repo:` in the frontmatter when the note has none.
    #[arg(long, value_name = "PATH")]
    pub repo: Option<String>,
    /// With --apply: proceed although the folder is git-ignored (back it up first).
    #[arg(long = "force-ignored")]
    pub force_ignored: bool,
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

/// `medha harness` or `medha harness set <NAMES>`.
#[derive(Debug, Args)]
pub struct HarnessArgs {
    /// `set` rewrites the `harnesses:` line of config.md; nothing prints the order.
    #[arg(value_name = "COMMAND")]
    pub command: Option<String>,
    /// The names after `set`, comma-separated or one per argument.
    #[arg(value_name = "NAMES")]
    pub names: Vec<String>,
}

/// `medha cleanup [--project <SLUG>] [--dry-run]`.
#[derive(Debug, Args)]
pub struct CleanupArgs {
    /// Only this project (folder or `project:` slug).
    #[arg(long, value_name = "SLUG")]
    pub project: Option<String>,
    /// Remove nothing and print only what would be refused.
    #[arg(long = "dry-run")]
    pub dry_run: bool,
}

/// `medha init <DIR> [--project SLUG]` or `medha init --skills <DIR>`.
#[derive(Debug, Args)]
#[command(group(ArgGroup::new("mode").required(true).args(["dir", "skills"])))]
pub struct InitArgs {
    /// The project folder; created if missing, nothing in it is rewritten.
    #[arg(value_name = "DIR")]
    pub dir: Option<PathBuf>,
    /// The project slug (default: the folder name); must be kebab-case.
    #[arg(long, value_name = "SLUG", conflicts_with = "skills")]
    pub project: Option<String>,
    /// Write the nine `SKILL.md` files into `<DIR>/<skill>/SKILL.md`; `<DIR>` must exist.
    #[arg(long, value_name = "DIR")]
    pub skills: Option<PathBuf>,
}

/// `medha nightly <install|check|guard> [VAULT] [--repo OWNER/NAME]`.
#[derive(Debug, Args)]
pub struct NightlyArgs {
    /// `install` (copy the release assets), `check` (report the versions) or `guard`
    /// (the overnight launch check, which takes no vault).
    #[arg(value_name = "install|check|guard")]
    pub first: Option<String>,
    /// The vault: a folder that holds `.obsidian/`. `guard` takes none.
    #[arg(value_name = "VAULT")]
    pub second: Option<String>,
    /// The repository whose `nightly` release is read (default `BorjaIP/medha`).
    #[arg(long, value_name = "OWNER/NAME")]
    pub repo: Option<String>,
    /// guard: the executor peer as HOST:PORT (also `MEDHA_PEER`).
    #[arg(long, value_name = "HOST:PORT")]
    pub peer: Option<String>,
    /// guard: the clock time the night has to stop, HH:MM.
    #[arg(long, value_name = "HH:MM")]
    pub until: Option<String>,
    /// guard: keep trying the peer for this many seconds before failing.
    #[arg(long, value_name = "SECONDS")]
    pub retry: Option<u64>,
}

/// `medha archive <PROJECT> [SLUG...] [--dry-run]`.
#[derive(Debug, Args)]
pub struct ArchiveArgs {
    /// Project folder, `project:` slug or path of a `project.md`.
    pub project: String,
    /// Only these tasks (default: every done task).
    pub slugs: Vec<String>,
    /// Report what would move and write nothing.
    #[arg(long = "dry-run")]
    pub dry_run: bool,
}

/// `medha note <TOPIC> --project <SLUG> [...]`.
#[derive(Debug, Args)]
pub struct NoteArgs {
    /// Kebab-case subject; the note is `notes/<topic>.md`.
    pub topic: String,
    /// Project folder or `project:` slug.
    #[arg(long, value_name = "SLUG")]
    pub project: String,
    #[arg(
        long,
        value_name = "TEXT",
        allow_hyphen_values = true,
        conflicts_with_all = ["body_file", "stdin"]
    )]
    pub body: Option<String>,
    #[arg(long = "body-file", value_name = "PATH", conflicts_with = "stdin")]
    pub body_file: Option<PathBuf>,
    /// Read the body from standard input.
    #[arg(long)]
    pub stdin: bool,
    /// Title of a new note (default: the topic, spelled out).
    #[arg(long, value_name = "STR", allow_hyphen_values = true)]
    pub title: Option<String>,
    /// Heading of the dated section added by --append (default `Update`).
    #[arg(long, value_name = "STR", allow_hyphen_values = true)]
    pub heading: Option<String>,
    /// Add the note to the `**Trace:**` of this task.
    #[arg(long = "link-task", value_name = "SLUG")]
    pub link_task: Option<String>,
    /// Add a dated section to a note that already exists.
    #[arg(long)]
    pub append: bool,
}

/// `medha acceptance <project.md> <slug>` or `medha acceptance <slug> --project <P>`.
#[derive(Debug, Args)]
pub struct AcceptanceArgs {
    /// `<project.md>` (then SLUG follows), or SLUG when --project is given.
    #[arg(value_name = "PROJECT.MD|SLUG")]
    pub first: Option<String>,
    /// The task slug (positional form).
    #[arg(value_name = "SLUG")]
    pub second: Option<String>,
    /// Project folder under `<vault>/medha/`.
    #[arg(long, value_name = "SLUG")]
    pub project: Option<String>,
}

/// `medha verify <project.md> <slug> [--dry-run]` or `medha verify <slug> --project <P>`.
#[derive(Debug, Args)]
pub struct VerifyArgs {
    /// `<project.md>` (then SLUG follows), or SLUG when --project is given.
    #[arg(value_name = "PROJECT.MD|SLUG")]
    pub first: Option<String>,
    /// The task slug (positional form).
    #[arg(value_name = "SLUG")]
    pub second: Option<String>,
    /// Project folder under `<vault>/medha/`.
    #[arg(long, value_name = "SLUG")]
    pub project: Option<String>,
    /// Print what would run and stop.
    #[arg(long = "dry-run")]
    pub dry_run: bool,
}

/// `medha track [WHAT] [--project SLUG] [...]`; without WHAT it only reads the board.
#[derive(Debug, Args)]
pub struct TrackArgs {
    /// What you are about to do: a task slug, a title, or a new title.
    pub what: Option<String>,
    /// Project folder or `project:` slug (default: the project whose `repo:` is this repository).
    #[arg(long, value_name = "SLUG")]
    pub project: Option<String>,
    /// Slug to match, or to give a new task.
    #[arg(long, value_name = "KEBAB", requires = "what")]
    pub slug: Option<String>,
    /// Type of a new task (default chore).
    #[arg(
        long = "type",
        requires = "what",
        value_parser = ["feature", "fix", "research", "review", "chore"]
    )]
    pub task_type: Option<String>,
    /// Priority of a new task (default medium).
    #[arg(long, requires = "what", value_parser = ["high", "medium", "low"])]
    pub priority: Option<String>,
    /// The body of the **Run:** line.
    #[arg(
        long,
        value_name = "BODY",
        requires = "what",
        allow_hyphen_values = true
    )]
    pub run: Option<String>,
    /// Start the task (the default).
    #[arg(long, requires = "what", conflicts_with = "no_start")]
    pub start: bool,
    /// Record the task without starting it.
    #[arg(long = "no-start", requires = "what")]
    pub no_start: bool,
    /// Do not run the acceptance command; record why.
    #[arg(
        long = "no-baseline",
        value_name = "REASON",
        requires = "what",
        allow_hyphen_values = true
    )]
    pub no_baseline: Option<String>,
    /// Start although the review queue is at its cap, and say why.
    #[arg(
        long = "override-wip",
        value_name = "REASON",
        requires = "what",
        allow_hyphen_values = true
    )]
    pub override_wip: Option<String>,
}

/// `medha add <TITLE> --project <SLUG> [...]`.
#[derive(Debug, Args)]
pub struct AddArgs {
    /// What the task is, in one line.
    pub title: String,
    /// Project folder or `project:` slug.
    #[arg(long, value_name = "SLUG")]
    pub project: String,
    /// Kebab-case slug (default: derived from the title).
    #[arg(long, value_name = "KEBAB")]
    pub slug: Option<String>,
    #[arg(long, default_value = "agent", value_parser = ["me", "agent"])]
    pub owner: String,
    #[arg(long, default_value = "medium", value_parser = ["high", "medium", "low"])]
    pub priority: String,
    #[arg(
        long = "type",
        default_value = "chore",
        value_parser = ["feature", "fix", "research", "review", "chore"]
    )]
    pub task_type: String,
    #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
    pub description: Option<String>,
    #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
    pub acceptance: Option<String>,
    /// Comma-separated task slugs or `external:<name>`.
    #[arg(long = "blocked-by", value_name = "SLUG,...")]
    pub blocked_by: Option<String>,
    #[arg(long, value_name = "SLUG")]
    pub milestone: Option<String>,
    /// For example `80k,25m,3a`.
    #[arg(long, value_name = "SPEC")]
    pub budget: Option<String>,
    /// Comma-separated globs the task may change.
    #[arg(long, value_name = "GLOB,...")]
    pub touch: Option<String>,
    /// Do nothing when the same task is already there.
    #[arg(long = "if-absent")]
    pub if_absent: bool,
}

/// `medha exec <project.md> <slug> -- <command...>`: run it inside its budget.
#[derive(Debug, Args)]
pub struct ExecArgs {
    /// `<project.md>` (then SLUG follows), or SLUG when --project is given.
    #[arg(value_name = "PROJECT.MD|SLUG")]
    pub first: Option<String>,
    /// The task slug (positional form).
    #[arg(value_name = "SLUG")]
    pub second: Option<String>,
    /// Project folder under `<vault>/medha/`.
    #[arg(long, value_name = "SLUG")]
    pub project: Option<String>,
    /// The command and its arguments; one word is a whole shell line.
    #[arg(
        last = true,
        allow_hyphen_values = true,
        value_name = "COMMAND",
        required = true
    )]
    pub command: Vec<String>,
}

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
}

/// `medha done <project.md> <slug> ...` or `medha done <slug> --project <P> ...`.
#[derive(Debug, Args)]
pub struct DoneArgs {
    /// `<project.md>` (then SLUG follows), or SLUG when --project is given.
    #[arg(value_name = "PROJECT.MD|SLUG")]
    pub first: Option<String>,
    /// The task slug (positional form).
    #[arg(value_name = "SLUG")]
    pub second: Option<String>,
    /// Project folder under `<vault>/medha/`.
    #[arg(long, value_name = "SLUG")]
    pub project: Option<String>,
    /// The **Trace:** evidence (required for owner::agent unless already there).
    #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
    pub trace: Option<String>,
    /// Replace the **Run:** line.
    #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
    pub run: Option<String>,
    /// Add a **Note:** line.
    #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
    pub note: Option<String>,
    /// The sentence worth keeping (required for owner::agent).
    #[arg(long, value_name = "ONE_LINE", allow_hyphen_values = true)]
    pub lesson: Option<String>,
    /// Close although the verdict failed or no longer matches the head.
    #[arg(long)]
    pub force: bool,
    /// Send a task in review back to in-progress, with a reason.
    #[arg(long, value_name = "REASON", allow_hyphen_values = true)]
    pub reopen: Option<String>,
    /// Release a task in progress back to the backlog, with a reason.
    #[arg(long, value_name = "REASON", allow_hyphen_values = true)]
    pub release: Option<String>,
}

/// `medha review <project.md> <slug>` or `medha review <slug> --project <P>`.
#[derive(Debug, Args)]
pub struct ReviewArgs {
    /// `<project.md>` (then SLUG follows), or SLUG when --project is given.
    #[arg(value_name = "PROJECT.MD|SLUG")]
    pub first: Option<String>,
    /// The task slug (positional form).
    #[arg(value_name = "SLUG")]
    pub second: Option<String>,
    /// Project folder under `<vault>/medha/`.
    #[arg(long, value_name = "SLUG")]
    pub project: Option<String>,
    /// The **Trace:** evidence; merged into the one already there.
    #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
    pub trace: Option<String>,
}

/// `medha block <project.md> <slug> --reason <TEXT>` or `medha block <slug> --project <P>`.
#[derive(Debug, Args)]
pub struct BlockArgs {
    /// `<project.md>` (then SLUG follows), or SLUG when --project is given.
    #[arg(value_name = "PROJECT.MD|SLUG")]
    pub first: Option<String>,
    /// The task slug (positional form).
    #[arg(value_name = "SLUG")]
    pub second: Option<String>,
    /// Project folder under `<vault>/medha/`.
    #[arg(long, value_name = "SLUG")]
    pub project: Option<String>,
    /// Why the task cannot continue; merged into its **Note:**.
    #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
    pub reason: Option<String>,
    /// Block a task that is already done.
    #[arg(long)]
    pub force: bool,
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
