//! Medha: the task ledger behind one binary.
//!
//! Phase 0 holds only the contract: exit codes, the failure envelope, the
//! injected clock and the CLI surface. No ledger logic lives here yet.

pub mod atomic;
pub mod budget;
pub mod cli;
pub mod clock;
pub mod config;
pub mod error;
pub mod exit;
pub mod harness;
pub mod ledger;
pub mod lock;
pub mod loop_contract;
pub mod paths;
pub mod score;
pub mod secrets;
pub mod skills;
pub mod text_safety;
pub mod verbs;
pub mod versions;

use std::ffi::OsString;

use cli::{Cli, Command, ConfigAction, LockAction};
use error::MedhaError;

/// What a successful invocation hands back to `main`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunOutcome {
    /// Text for stdout; the exit code is 0.
    Output(String),
    /// A command that ran under the lock and exited with this code.
    Exit(u8),
    /// A verb that wrote to both streams and chose its exit code.
    Completed {
        stdout: String,
        stderr: String,
        code: u8,
    },
}

impl From<verbs::VerbOutput> for RunOutcome {
    fn from(output: verbs::VerbOutput) -> Self {
        RunOutcome::Completed {
            stdout: output.stdout,
            stderr: output.stderr,
            code: output.exit_code,
        }
    }
}

/// Run one parsed invocation and return what belongs on stdout, or the exit
/// code of a command that ran under the lock.
///
/// `env` looks up environment variables; production passes
/// `std::env::var_os`, tests pass a closure over a fixed map.
///
/// # Errors
/// The [`MedhaError`] for whichever contract the invocation broke.
pub fn run(cli: &Cli, env: &dyn Fn(&str) -> Option<OsString>) -> Result<RunOutcome, MedhaError> {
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
    let clock = clock::resolve(cli.now.as_deref(), env_now.as_deref())?;

    // An explicit `--wait` is checked for every command, like `--now`; the
    // environment is not read when the flag is present.
    if let Some(wait) = cli.wait.as_deref() {
        lock::resolve_timeout(Some(wait), env)?;
    }

    match &cli.command {
        None => Err(MedhaError::Usage(
            "no command given; try `medha --help`".to_owned(),
        )),
        Some(Command::Config {
            action: ConfigAction::Path,
        }) => {
            let path = paths::config_path(env, cfg!(windows))?;
            Ok(RunOutcome::Output(format!("{}\n", path.display())))
        }
        Some(Command::Lock {
            action: LockAction::Path { dir },
        }) => {
            let path = lock::lock_path(dir, env)?;
            Ok(RunOutcome::Output(format!("{}\n", path.display())))
        }
        Some(Command::Lock {
            action: LockAction::Run { dir, command },
        }) => {
            let options = lock::LockOptions::from_env(env, cli.wait.as_deref())?;
            let code = lock::run_under_lock(dir, command, &options, env)?;
            Ok(RunOutcome::Exit(code))
        }
        Some(Command::Start(args)) => {
            verbs::start::run(cli, args, clock.as_ref(), env).map(Into::into)
        }
        Some(Command::Done(args)) => {
            verbs::done::run(cli, args, clock.as_ref(), env).map(Into::into)
        }
        Some(Command::Review(args)) => {
            verbs::review::run(cli, args, clock.as_ref(), env).map(Into::into)
        }
        Some(Command::Block(args)) => verbs::block::run(cli, args, env).map(Into::into),
        Some(Command::Audit(args)) => verbs::audit::run(cli, args, env).map(Into::into),
        Some(Command::Trace { action }) => {
            verbs::trace::run(cli, action, clock.as_ref(), env).map(Into::into)
        }
        Some(Command::Log { action }) => {
            verbs::log::run(cli, action, clock.as_ref(), env).map(Into::into)
        }
        Some(Command::Status(args)) => {
            verbs::status::run(cli, args, clock.as_ref(), env).map(Into::into)
        }
        Some(Command::Score(args)) => verbs::score::run(cli, args, env).map(Into::into),
        Some(Command::Index(args)) => verbs::index::run(cli, args, clock.as_ref()).map(Into::into),
        Some(Command::List(args)) => verbs::list::run(cli, args, env).map(Into::into),
        Some(Command::Ready(args)) => verbs::ready::run(cli, args, env).map(Into::into),
        Some(Command::Daily(args)) => {
            verbs::daily::run(cli, args, clock.as_ref(), env).map(Into::into)
        }
        Some(Command::Lint(args)) => {
            verbs::lint::run(cli, args, clock.as_ref(), env).map(Into::into)
        }
        Some(Command::Add(args)) => verbs::add::run(cli, args, clock.as_ref(), env).map(Into::into),
        Some(Command::Acceptance(args)) => verbs::acceptance::run(cli, args, env).map(Into::into),
        Some(Command::Verify(args)) => {
            verbs::verify::run(cli, args, clock.as_ref(), env).map(Into::into)
        }
        Some(Command::Exec(args)) => {
            verbs::exec::run(cli, args, clock.as_ref(), env).map(Into::into)
        }
        Some(Command::Archive(args)) => {
            verbs::archive::run(cli, args, clock.as_ref(), env).map(Into::into)
        }
        Some(Command::Note(args)) => {
            verbs::note::run(cli, args, clock.as_ref(), env).map(Into::into)
        }
        Some(Command::Preflight) => verbs::preflight::run(cli, clock.as_ref(), env).map(Into::into),
        Some(Command::Round(args)) => {
            verbs::round::run(cli, args, clock.as_ref(), env).map(Into::into)
        }
        Some(Command::Nightly(args)) => {
            verbs::nightly::run(cli, args, clock.as_ref(), env).map(Into::into)
        }
        Some(Command::Init(args)) => verbs::init::run(args).map(Into::into),
        Some(Command::Queue(args)) => {
            verbs::queue::run(cli, args, clock.as_ref(), env).map(Into::into)
        }
        Some(Command::Migrate(args)) => {
            verbs::migrate::run(cli, args, clock.as_ref(), env).map(Into::into)
        }
        Some(Command::Pr(args)) => verbs::pr::run(args).map(Into::into),
        Some(Command::Loop(args)) => {
            verbs::r#loop::run(cli, args, clock.as_ref(), env).map(Into::into)
        }
        Some(Command::Track(args)) => {
            verbs::track::run(cli, args, clock.as_ref(), env).map(Into::into)
        }
        Some(Command::Harness(args)) => verbs::harness::run(args, env).map(Into::into),
        Some(Command::Cleanup(args)) => verbs::cleanup::run(cli, args, env).map(Into::into),
    }
}
