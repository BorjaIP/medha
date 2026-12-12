use clap::Args;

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
    /// Remove nothing: print each path that would go, with why, and each refusal.
    #[arg(long = "dry-run")]
    pub dry_run: bool,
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
