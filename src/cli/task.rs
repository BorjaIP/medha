use clap::Args;

#[derive(Debug, Args)]
pub struct TrackArgs {
    #[arg(help = "What you are about to do: a task slug, a title, or a new title")]
    pub what: Option<String>,
    #[arg(
        help = "Project folder or `project:` slug (default: the project whose `repo:` is this repository)"
    )]
    #[arg(long, value_name = "SLUG")]
    pub project: Option<String>,
    #[arg(help = "Slug to match, or to give a new task")]
    #[arg(long, value_name = "KEBAB", requires = "what")]
    pub slug: Option<String>,
    #[arg(help = "Type of a new task (default chore)")]
    #[arg(
        long = "type",
        requires = "what",
        value_parser = ["feature", "fix", "research", "review", "chore"]
    )]
    pub task_type: Option<String>,
    #[arg(help = "Priority of a new task (default medium)")]
    #[arg(long, requires = "what", value_parser = ["high", "medium", "low"])]
    pub priority: Option<String>,
    #[arg(help = "The body of the **Run:** line")]
    #[arg(
        long,
        value_name = "BODY",
        requires = "what",
        allow_hyphen_values = true
    )]
    pub run: Option<String>,
    #[arg(help = "Start the task (the default)")]
    #[arg(long, requires = "what", conflicts_with = "no_start")]
    pub start: bool,
    #[arg(help = "Record the task without starting it")]
    #[arg(long = "no-start", requires = "what")]
    pub no_start: bool,
    #[arg(help = "Do not run the acceptance command; record why")]
    #[arg(
        long = "no-baseline",
        value_name = "REASON",
        requires = "what",
        allow_hyphen_values = true
    )]
    pub no_baseline: Option<String>,
    #[arg(help = "Start although the review queue is at its cap, and say why")]
    #[arg(
        long = "override-wip",
        value_name = "REASON",
        requires = "what",
        allow_hyphen_values = true
    )]
    pub override_wip: Option<String>,
}
#[derive(Debug, Args)]
pub struct AddArgs {
    #[arg(help = "What the task is, in one line")]
    pub title: String,
    #[arg(help = "Project folder or `project:` slug")]
    #[arg(long, value_name = "SLUG")]
    pub project: String,
    #[arg(help = "Kebab-case slug (default: derived from the title)")]
    #[arg(long, value_name = "KEBAB")]
    pub slug: Option<String>,
    #[arg(long, value_parser = ["me", "agent"])]
    pub owner: Option<String>,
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
    #[arg(help = "Comma-separated task slugs or `external:<name>`")]
    #[arg(long = "blocked-by", value_name = "SLUG,...")]
    pub blocked_by: Option<String>,
    #[arg(long, value_name = "SLUG")]
    pub milestone: Option<String>,
    #[arg(help = "For example `80k,25m,3a`")]
    #[arg(long, value_name = "SPEC")]
    pub budget: Option<String>,
    #[arg(help = "Comma-separated globs the task may change")]
    #[arg(long, value_name = "GLOB,...")]
    pub touch: Option<String>,
    #[arg(long, help = "Set mode::goal for iterative runs with medha run --goal")]
    pub goal: bool,
    #[arg(
        long,
        value_name = "SCRIPT",
        help = "Set verify::<script> for an extra task check after the project check"
    )]
    pub verify: Option<String>,
    #[arg(help = "Do nothing when the same task is already there")]
    #[arg(long = "if-absent")]
    pub if_absent: bool,
    #[arg(
        long = "check",
        value_name = "LINE",
        allow_hyphen_values = true,
        help = "A **Check:** line (id: fmt · kind: command · run: cargo fmt); repeatable, backlog only"
    )]
    pub check: Vec<String>,
    #[arg(help = "The in-progress task this one was found while working on")]
    #[arg(long = "discovered-by", value_name = "SLUG")]
    pub discovered_by: Option<String>,
}
#[derive(Debug, Args)]
pub struct ExecArgs {
    #[arg(help = "`<project.md>` (then SLUG follows), or SLUG when --project is given")]
    #[arg(value_name = "PROJECT.MD|SLUG")]
    pub first: Option<String>,
    #[arg(help = "The task slug (positional form)")]
    #[arg(value_name = "SLUG")]
    pub second: Option<String>,
    #[arg(help = "Project folder under `<vault>/medha/`")]
    #[arg(long, value_name = "SLUG")]
    pub project: Option<String>,
    #[arg(help = "In one sentence, what this run was actually optimizing for")]
    #[arg(long, value_name = "ONE_LINE", allow_hyphen_values = true)]
    pub optimizing: Option<String>,
    #[arg(help = "The command and its arguments; one word is a whole shell line")]
    #[arg(
        last = true,
        allow_hyphen_values = true,
        value_name = "COMMAND",
        required = true
    )]
    pub command: Vec<String>,
}
#[derive(Debug, Args)]
pub struct DoneArgs {
    #[arg(help = "`<project.md>` (then SLUG follows), or SLUG when --project is given")]
    #[arg(value_name = "PROJECT.MD|SLUG")]
    pub first: Option<String>,
    #[arg(help = "The task slug (positional form)")]
    #[arg(value_name = "SLUG")]
    pub second: Option<String>,
    #[arg(help = "Project folder under `<vault>/medha/`")]
    #[arg(long, value_name = "SLUG")]
    pub project: Option<String>,
    #[arg(help = "The **Trace:** evidence (required for owner::agent unless already there)")]
    #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
    pub trace: Option<String>,
    #[arg(help = "Replace the **Run:** line")]
    #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
    pub run: Option<String>,
    #[arg(help = "Add a **Note:** line")]
    #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
    pub note: Option<String>,
    #[arg(help = "The sentence worth keeping (required for owner::agent)")]
    #[arg(long, value_name = "ONE_LINE", allow_hyphen_values = true)]
    pub lesson: Option<String>,
    #[arg(help = "Close although the verdict failed or no longer matches the head")]
    #[arg(long)]
    pub force: bool,
    #[arg(help = "Send a task in review back to in-progress, with a reason")]
    #[arg(long, value_name = "REASON", allow_hyphen_values = true)]
    pub reopen: Option<String>,
    #[arg(help = "Release a task in progress back to the backlog, with a reason")]
    #[arg(long, value_name = "REASON", allow_hyphen_values = true)]
    pub release: Option<String>,
    #[arg(help = "Close merged work with no receipt, on this merged pull request")]
    #[arg(long, value_name = "N")]
    pub merged: Option<u64>,
}
#[derive(Debug, Args)]
pub struct ReviewArgs {
    #[arg(help = "`<project.md>` (then SLUG follows), or SLUG when --project is given")]
    #[arg(value_name = "PROJECT.MD|SLUG")]
    pub first: Option<String>,
    #[arg(help = "The task slug (positional form)")]
    #[arg(value_name = "SLUG")]
    pub second: Option<String>,
    #[arg(help = "Project folder under `<vault>/medha/`")]
    #[arg(long, value_name = "SLUG")]
    pub project: Option<String>,
    #[arg(help = "The **Trace:** evidence; merged into the one already there")]
    #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
    pub trace: Option<String>,
}
#[derive(Debug, Args)]
pub struct BlockArgs {
    #[arg(help = "`<project.md>` (then SLUG follows), or SLUG when --project is given")]
    #[arg(value_name = "PROJECT.MD|SLUG")]
    pub first: Option<String>,
    #[arg(help = "The task slug (positional form)")]
    #[arg(value_name = "SLUG")]
    pub second: Option<String>,
    #[arg(help = "Project folder under `<vault>/medha/`")]
    #[arg(long, value_name = "SLUG")]
    pub project: Option<String>,
    #[arg(help = "Why the task cannot continue; merged into its **Note:**")]
    #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
    pub reason: Option<String>,
    #[arg(help = "Block a task that is already done")]
    #[arg(long)]
    pub force: bool,
}
