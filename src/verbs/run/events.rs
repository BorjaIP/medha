use std::ffi::OsString;

use crate::cli::Cli;
use crate::error::MedhaError;
use crate::lock::{self, LockOptions};
use crate::verbs::log::{Prepared, append_event_locked, month_of, prepare_event};

pub(super) fn record(
    cli: &Cli,
    dir: &std::path::Path,
    now: &str,
    event: (&str, &str, &str),
    env: &dyn Fn(&str) -> Option<OsString>,
) -> String {
    let (name, slug, text) = event;
    let Prepared::Line { line, .. } = prepare_event(now, name, slug, Some(text)) else {
        return String::new();
    };
    let written = LockOptions::from_env(env, cli.wait.as_deref())
        .map_err(MedhaError::from)
        .and_then(|options| lock::acquire_with(dir, &options, env).map_err(MedhaError::from))
        .and_then(|_guard| append_event_locked(dir, month_of(now), &line));
    match written {
        Ok(_) => String::new(),
        Err(err) => format!("medha: warning: the {name} event of {slug} was not logged: {err}\n"),
    }
}
