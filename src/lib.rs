//! Medha: the task ledger behind one binary.
//!
//! Phase 0 holds only the contract: exit codes, the failure envelope, the
//! injected clock and the CLI surface. No ledger logic lives here yet.

pub mod atomic;
pub mod cli;
pub mod clock;
pub mod error;
pub mod exit;
pub mod ledger;
pub mod paths;

use std::ffi::OsString;

use cli::{Cli, Command, ConfigAction};
use error::MedhaError;

/// Run one parsed invocation and return what belongs on stdout.
///
/// `env` looks up environment variables; production passes
/// `std::env::var_os`, tests pass a closure over a fixed map.
///
/// # Errors
/// The [`MedhaError`] for whichever contract the invocation broke.
pub fn run(cli: &Cli, env: &dyn Fn(&str) -> Option<OsString>) -> Result<String, MedhaError> {
    // Resolved before dispatch so a bad `--now` / `MDN_NOW` is a usage error
    // for every command, even one that does not read the time.
    // The environment is read only when the flag is absent, as `resolve` documents.
    let env_now = match cli.now {
        Some(_) => None,
        None => env(clock::ENV_NOW)
            .map(|value| {
                value.into_string().map_err(|_| {
                    MedhaError::Usage(format!("{}: value is not valid UTF-8", clock::ENV_NOW))
                })
            })
            .transpose()?,
    };
    let _clock = clock::resolve(cli.now.as_deref(), env_now.as_deref())?;

    match &cli.command {
        None => Err(MedhaError::Usage(
            "no command given; try `medha --help`".to_owned(),
        )),
        Some(Command::Config {
            action: ConfigAction::Path,
        }) => {
            let path = paths::config_path(env, cfg!(windows))?;
            Ok(format!("{}\n", path.display()))
        }
    }
}
