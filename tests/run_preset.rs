use std::error::Error;
use std::path::Path;
use std::process::Command;

use chrono::NaiveDateTime;
use clap::Parser;
use medha::cli::Cli;
use medha::clock::{Clock, FORMAT};

struct ClosingClock;

impl Clock for ClosingClock {
    fn now(&self) -> NaiveDateTime {
        let launched = Path::new("../driver.log")
            .metadata()
            .is_ok_and(|m| m.len() > 0);
        let stamp = if launched {
            "2026-12-19 06:00"
        } else {
            "2026-12-18 23:30"
        };
        NaiveDateTime::parse_from_str(stamp, FORMAT).unwrap_or_default()
    }
}

#[test]
fn stops_between_tasks() -> Result<(), Box<dyn Error>> {
    let exe = std::env::current_exe()?;
    if std::env::var_os("MEDHA_WINDOW_FIXTURE").as_deref() != Some(exe.as_os_str()) {
        let status = Command::new("bash")
            .args(["tests/run-verb-preset-test.sh", "--clock-fixture"])
            .env("MEDHA_WINDOW_FIXTURE", exe)
            .env("MEDHA_BIN", env!("CARGO_BIN_EXE_medha"))
            .status()?;
        assert!(status.success());
        return Ok(());
    }
    let repo = std::env::current_dir()?;
    assert_eq!(repo.file_name(), Some(std::ffi::OsStr::new("repo")));
    assert_eq!(
        repo.with_file_name("vault"),
        std::path::PathBuf::from(std::env::var("MEDHA_VAULT")?)
    );
    let cli = Cli::try_parse_from([
        "medha",
        "run",
        "--project",
        "atlas",
        "--preset",
        "night",
        "--no-pr",
    ])?;
    if let Some(medha::cli::Command::Run(args)) = &cli.command {
        let out = medha::verbs::run::run(&cli, args, &ClosingClock, &|key| std::env::var_os(key))?;
        assert_eq!(out.exit_code, 0);
        assert!(out.stdout.contains("stop: window"), "{}", out.stdout);
    }
    Ok(())
}
