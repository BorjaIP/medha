use clap::Args;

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
