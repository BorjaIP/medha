//! The `clap` surface, Phase 0 only.

use std::path::PathBuf;

use clap::{Parser, Subcommand};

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
}

#[derive(Debug, Subcommand)]
pub enum ConfigAction {
    /// Print the resolved config file path and nothing else.
    Path,
}
