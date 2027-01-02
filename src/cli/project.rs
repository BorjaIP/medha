use std::path::PathBuf;

use clap::{ArgGroup, Args};

#[derive(Debug, Args)]
#[command(group(ArgGroup::new("mode").required(true).args(["dest", "apply"])))]
pub struct MigrateArgs {
    #[arg(help = "The old project folder")]
    pub project_dir: PathBuf,
    #[arg(help = "Dry run: migrate a copy here (absent or empty); the source is never modified")]
    #[arg(long, value_name = "DIR")]
    pub dest: Option<PathBuf>,
    #[arg(help = "Migrate in place, under the vault lock; the git tree must be clean")]
    #[arg(long)]
    pub apply: bool,
    #[arg(help = "Written as `repo:` in the frontmatter when the note has none")]
    #[arg(long, value_name = "PATH")]
    pub repo: Option<String>,
    #[arg(help = "With --apply: proceed although the folder is git-ignored (back it up first)")]
    #[arg(long = "force-ignored")]
    pub force_ignored: bool,
}
#[derive(Debug, Args)]
#[command(group(ArgGroup::new("mode").required(true).args(["dir", "skills"])))]
pub struct InitArgs {
    #[arg(help = "The project folder; created if missing, nothing in it is rewritten")]
    #[arg(value_name = "DIR")]
    pub dir: Option<PathBuf>,
    #[arg(help = "The project slug (default: the folder name); must be kebab-case")]
    #[arg(long, value_name = "SLUG", conflicts_with = "skills")]
    pub project: Option<String>,
    #[arg(
        help = "Write the nine `SKILL.md` files into `<DIR>/<skill>/SKILL.md`; `<DIR>` must exist"
    )]
    #[arg(long, value_name = "DIR")]
    pub skills: Option<PathBuf>,
}
#[derive(Debug, Args)]
pub struct ArchiveArgs {
    #[arg(help = "Project folder, `project:` slug or path of a `project.md`")]
    pub project: String,
    #[arg(help = "Only these tasks (default: every done task)")]
    pub slugs: Vec<String>,
    #[arg(help = "Report what would move and write nothing")]
    #[arg(long = "dry-run")]
    pub dry_run: bool,
}
#[derive(Debug, Args)]
pub struct NoteArgs {
    #[arg(help = "Kebab-case subject; the note is `notes/<topic>.md`")]
    pub topic: String,
    #[arg(help = "Project folder or `project:` slug")]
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
    #[arg(help = "Read the body from standard input")]
    #[arg(long)]
    pub stdin: bool,
    #[arg(help = "Title of a new note (default: the topic, spelled out)")]
    #[arg(long, value_name = "STR", allow_hyphen_values = true)]
    pub title: Option<String>,
    #[arg(help = "Heading of the dated section added by --append (default `Update`)")]
    #[arg(long, value_name = "STR", allow_hyphen_values = true)]
    pub heading: Option<String>,
    #[arg(help = "Add the note to the `**Trace:**` of this task")]
    #[arg(long = "link-task", value_name = "SLUG")]
    pub link_task: Option<String>,
    #[arg(help = "Add a dated section to a note that already exists")]
    #[arg(long)]
    pub append: bool,
}
#[derive(Debug, Args)]
pub struct AcceptanceArgs {
    #[arg(help = "`<project.md>` (then SLUG follows), or SLUG when --project is given")]
    #[arg(value_name = "PROJECT.MD|SLUG")]
    pub first: Option<String>,
    #[arg(help = "The task slug (positional form)")]
    #[arg(value_name = "SLUG")]
    pub second: Option<String>,
    #[arg(help = "Project folder under `<vault>/medha/`")]
    #[arg(long, value_name = "SLUG")]
    pub project: Option<String>,
    #[arg(help = "Write the command found in the repository as a proposal no verb runs")]
    #[arg(long, conflicts_with = "approve")]
    pub propose: bool,
    #[arg(help = "Ask at a terminal for a `y` and write the approval of the command")]
    #[arg(long)]
    pub approve: bool,
    #[arg(help = "With --approve, the command a person types instead of the one in verify.md")]
    #[arg(long, value_name = "CMD", requires = "approve")]
    pub command: Option<String>,
    #[arg(
        long = "check",
        value_name = "LINE",
        allow_hyphen_values = true,
        conflicts_with_all = ["propose", "approve"],
        help = "Write a **Check:** line on a backlog task (id: fmt · kind: command · run: cargo fmt); repeatable"
    )]
    pub check: Vec<String>,
}
#[derive(Debug, Args)]
pub struct VerifyArgs {
    #[arg(help = "`<project.md>` (then SLUG follows), or SLUG when --project is given")]
    #[arg(value_name = "PROJECT.MD|SLUG")]
    pub first: Option<String>,
    #[arg(help = "The task slug (positional form)")]
    #[arg(value_name = "SLUG")]
    pub second: Option<String>,
    #[arg(help = "Project folder under `<vault>/medha/`")]
    #[arg(long, value_name = "SLUG")]
    pub project: Option<String>,
    #[arg(help = "Print what would run and stop")]
    #[arg(long = "dry-run")]
    pub dry_run: bool,
}
