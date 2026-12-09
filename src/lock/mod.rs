//! The vault lock: one exclusive write lock per vault, shared by every
//! mutating command and every agent session on this machine.
//!
//! See `acquire` for the protocol, `reclaim` for the exclusive-create sentinel,
//! `holder` for the diagnostic sidecar, `stale` for the rules about dead
//! holders and `signal` for interrupts.

mod acquire;
mod error;
mod hash;
mod holder;
mod reclaim;
mod signal;
mod stale;

pub use acquire::{
    DEFAULT_TIMEOUT_SECS, ENV_LOCK_ALLOW_SYNCED, ENV_LOCK_BACKEND, ENV_LOCK_DEBUG, ENV_LOCK_HELD,
    ENV_LOCK_TIMEOUT, ENV_LOCK_TOKEN, LockBackend, LockOptions, LockStatus, VaultLockGuard,
    acquire, acquire_with, inspect, resolve_backend, resolve_timeout, run_under_lock,
};
pub use error::LockError;
pub use hash::{excl_path, holder_path, lock_path, resolve_vault_root, sha256_hex_32};
pub use holder::{HolderInfo, local_boot_id, local_hostname};
pub use signal::{install_signal_handler, is_interrupted};
pub use stale::{
    HALF_WRITTEN_GRACE_SECS, ProcessLiveness, StaleVerdict, assess_stale, check_pid_liveness,
    mtime_age_secs,
};
