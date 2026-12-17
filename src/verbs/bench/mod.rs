mod clone;
mod report;

use std::ffi::OsString;

use clap::Args;

use crate::cli::Cli;
use crate::error::MedhaError;
use crate::verbs::VerbOutput;

#[derive(Debug, Args)]
pub struct BenchArgs {
    #[arg(help = "`clone` copies a done task into trials; `report` compares them")]
    #[arg(value_name = "COMMAND")]
    pub command: String,
    #[arg(help = "The done task to copy (`clone` only)")]
    #[arg(value_name = "SLUG")]
    pub slug: Option<String>,
    #[arg(help = "The configurations to copy it for, comma-separated")]
    #[arg(long, value_name = "A,B", allow_hyphen_values = true)]
    pub configs: Option<String>,
    #[arg(help = "Trials per configuration")]
    #[arg(long, value_name = "N", default_value_t = 1)]
    pub runs: u32,
    #[arg(help = "The `bench::<tag>` every trial of this batch carries")]
    #[arg(long, value_name = "TAG", allow_hyphen_values = true)]
    pub tag: Option<String>,
    #[arg(help = "Mark the trials `holdout::true`; `report` hides them unless given `--holdout`")]
    #[arg(long)]
    pub holdout: bool,
    #[arg(help = "Group the report by `<tag>/<variant>`, one row per arm of a decay check")]
    #[arg(long)]
    pub arms: bool,
    #[arg(help = "Project folder or `project:` slug")]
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
