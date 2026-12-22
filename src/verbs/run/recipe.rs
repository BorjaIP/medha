use std::ffi::OsString;

use crate::cli::RunArgs;
use crate::config;
use crate::error::MedhaError;

use super::{Journal, USAGE};

pub(super) fn restore(args: &mut RunArgs, journal: &Journal) -> Result<(), MedhaError> {
    if args.harness.is_some() && args.harness != journal.harness
        || journal.harness.is_some() && !args.command.is_empty()
    {
        return Err(MedhaError::Usage(
            "The driver does not match the interrupted run's driver".into(),
        ));
    }
    args.harness.clone_from(&journal.harness);
    args.no_digest |= journal.no_digest;
    Ok(())
}

pub(super) fn resolve(
    args: &mut RunArgs,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<(Vec<String>, Vec<config::Driver>), MedhaError> {
    if args.goal.is_some() && args.parallel.unwrap_or(1) > 1 {
        return Err(MedhaError::Usage(
            "--goal does not support --parallel above 1".into(),
        ));
    }
    let mut alternatives = Vec::new();
    let command = match (&args.harness, args.command.is_empty()) {
        (Some(labels), true) => {
            let mut declared = config::read_drivers(env)?;
            let mut resolve = |label: &str| {
                let index = declared
                    .iter()
                    .position(|d| d.name == label)
                    .ok_or_else(|| {
                        MedhaError::Usage(format!("config.md: driver not declared: {label}"))
                    })?;
                let driver = declared.swap_remove(index);
                if driver.argv.iter().any(|arg| arg.contains("{model}"))
                    && args
                        .model
                        .as_deref()
                        .is_none_or(|model| model.trim().is_empty())
                {
                    return Err(MedhaError::Usage(format!("{label} needs --model")));
                }
                Ok(driver)
            };
            let mut names = labels.split(',');
            let first = names.next().unwrap_or_default();
            let driver = resolve(first)?;
            if !args.dry_run {
                for name in names {
                    if name != first
                        && !alternatives.iter().any(|d: &config::Driver| d.name == name)
                    {
                        alternatives.push(resolve(name)?);
                    }
                }
            }
            args.quota = Some(driver.quota);
            driver.argv
        }
        (None, false) => args.command.clone(),
        (None, true) if args.list_runs || args.resume => Vec::new(),
        _ => return Err(MedhaError::Usage(USAGE.to_owned())),
    };
    Ok((command, alternatives))
}

pub(super) fn run_id(now: &str, env: &dyn Fn(&str) -> Option<OsString>) -> String {
    match env("MEDHA_RUN").filter(|value| !value.is_empty()) {
        Some(value) => value.to_string_lossy().into_owned(),
        None => {
            let digits: String = now.chars().filter(char::is_ascii_digit).collect();
            let short = digits
                .get(digits.len().saturating_sub(6)..)
                .unwrap_or(&digits);
            format!("run-{short}-{}", std::process::id())
        }
    }
}

pub(super) fn safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 180
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
}
