//! The vault lock: one exclusive write lock per vault, shared by every
//! mutating command, the shell scripts and the plugin on this machine.
//!
//! See `acquire` for the protocol, `stale` for the rules about dead holders and
//! `signal` for interrupts.

mod acquire;
mod error;
mod hash;
mod signal;
mod stale;

pub use acquire::{
    DEFAULT_TIMEOUT_SECS, ENV_LOCK_DEBUG, ENV_LOCK_GRACE, ENV_LOCK_HELD, ENV_LOCK_PID,
    ENV_LOCK_TIMEOUT, LockOptions, VaultLockGuard, acquire_with, resolve_timeout, run_under_lock,
};
pub use error::LockError;
pub use hash::{lock_path, resolve_vault_root, sha256_hex, sha256_hex_32};
pub use signal::{install_signal_handler, is_interrupted};
pub use stale::{ProcessLiveness, check_pid_liveness, inspect};
