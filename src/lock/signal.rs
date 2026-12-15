use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use super::error::LockError;
use crate::exit;

static INTERRUPTED: AtomicBool = AtomicBool::new(false);
static INSTALLED: OnceLock<Result<(), String>> = OnceLock::new();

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

#[must_use]
pub fn is_interrupted() -> bool {
    INTERRUPTED.load(Ordering::SeqCst)
}
