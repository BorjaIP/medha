//! `medha bench`: one closed task becomes trials, and the trials are compared.
//!
//! A trial is an ordinary backlog task tagged `bench::<tag>`, `variant::<config>` and
//! `base::<sha>`, so `start`, `verify`, `done` and `lint` keep working on it untouched.

mod clone;
mod report;

use std::ffi::OsString;

use clap::Args;

use crate::cli::Cli;
use crate::error::MedhaError;
use crate::verbs::VerbOutput;

/// `medha bench <clone|report> [SLUG] [--configs A,B] [--runs N] [--tag TAG] [--project SLUG]`.
#[derive(Debug, Args)]
pub struct BenchArgs {
    /// `clone` copies a done task into trials; `report` compares them.
    #[arg(value_name = "COMMAND")]
    pub command: String,
    /// The done task to copy (`clone` only).
    #[arg(value_name = "SLUG")]
    pub slug: Option<String>,
    /// The configurations to copy it for, comma-separated.
    #[arg(long, value_name = "A,B", allow_hyphen_values = true)]
    pub configs: Option<String>,
    /// Trials per configuration.
    #[arg(long, value_name = "N", default_value_t = 1)]
    pub runs: u32,
    /// The `bench::<tag>` every trial of this batch carries.
    #[arg(long, value_name = "TAG", allow_hyphen_values = true)]
    pub tag: Option<String>,
    /// Project folder or `project:` slug.
    #[arg(long, value_name = "SLUG")]
    pub project: Option<String>,
}

pub(super) fn part<'a>(value: &'a str, prefix: &str) -> Option<&'a str> {
    value
        .split(" · ")
        .find_map(|piece| piece.strip_prefix(prefix))
}

pub fn run(
    cli: &Cli,
    args: &BenchArgs,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<VerbOutput, MedhaError> {
    match args.command.as_str() {
        "clone" => clone::run(cli, args, env),
        "report" => report::run(cli, args, env),
        other => Err(MedhaError::Usage(format!(
            "usage: medha bench clone|report (not {other})"
        ))),
    }
}
