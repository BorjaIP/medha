use clap::Args;

#[derive(Debug, Args)]
pub struct HarnessArgs {
    #[arg(help = "`set` rewrites the `harnesses:` line of config.md; nothing prints the order")]
    #[arg(value_name = "COMMAND")]
    pub command: Option<String>,
    #[arg(help = "The names after `set`, comma-separated or one per argument")]
    #[arg(value_name = "NAMES")]
    pub names: Vec<String>,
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
        help = "`install` (copy the release assets), `check` (report the versions) or `guard` (the overnight launch check, which takes no vault)"
    )]
    #[arg(value_name = "install|check|guard")]
    pub first: Option<String>,
    #[arg(help = "The vault: a folder that holds `.obsidian/`. `guard` takes none")]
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
}
#[derive(Debug, Args)]
pub struct NightArgs {
    #[arg(
        help = "`due` exits 0 inside the window and 7 outside it, `status` prints the schedule, `install` writes the systemd units"
    )]
    #[arg(value_name = "COMMAND", value_parser = ["due", "status", "install"])]
    pub command: String,
    #[arg(
        help = "Project folder under `<vault>/medha/`, its `project:` slug, or a directory that holds project.md"
    )]
    #[arg(long, value_name = "SLUG")]
    pub project: Option<String>,
    #[arg(help = "install: print the unit files and write nothing")]
    #[arg(long)]
    pub print: bool,
}
