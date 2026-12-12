use std::path::PathBuf;

use clap::{ArgGroup, Args};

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
