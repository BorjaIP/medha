//! Interrupt flag. `ctrlc` (with `termination`) turns SIGINT, SIGTERM and
//! SIGHUP on Unix, and Ctrl-C, Ctrl-Break and close on Windows, into a store
//! on one `AtomicBool`; the wait loops poll it, so `Drop` runs and the process
//! exits 130 instead of dying with the lock half-released.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use super::error::LockError;
use crate::exit;

static INTERRUPTED: AtomicBool = AtomicBool::new(false);
static INSTALLED: OnceLock<Result<(), String>> = OnceLock::new();

/// Install the handler once; later calls report the first outcome.
///
/// A second signal while the first is still being handled exits at once with
/// 130, so a stuck command cannot make the process unkillable.
///
/// # Errors
/// [`LockError::Io`] when the platform refuses the handler.
pub fn install_signal_handler() -> Result<(), LockError> {
    INSTALLED
        .get_or_init(|| {
            ctrlc::set_handler(|| {
                if INTERRUPTED.swap(true, Ordering::SeqCst) {
                    std::process::exit(exit::INTERRUPTED);
                }
            })
            .map_err(|err| err.to_string())
        })
        .clone()
        .map_err(|reason| LockError::Io {
            path: "signal handler".into(),
            reason,
        })
}

/// Whether an interrupt signal has arrived.
#[must_use]
pub fn is_interrupted() -> bool {
    INTERRUPTED.load(Ordering::SeqCst)
}

/// The process-wide flag or the caller's own.
pub(crate) fn interrupted(local: Option<&AtomicBool>) -> bool {
    is_interrupted() || local.is_some_and(|flag| flag.load(Ordering::SeqCst))
}
