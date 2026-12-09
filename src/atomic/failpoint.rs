//! Fault injection for the write pipeline.
//!
//! This module exists only under `cfg(test)` or `--features test-failpoints`.
//! In every other build the pipeline's `failpoint!` macro expands to `Ok(())`,
//! so nothing of this machinery reaches a release binary.
//!
//! The hook is thread-local: libtest runs tests on separate threads and each
//! installs its own without seeing the others'.

use std::cell::{Cell, RefCell};
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use super::{AtomicWriteError, WriteStage, classify_io_error};

/// Where in the pipeline the hook is being consulted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailpointSite<'a> {
    BeforeWrite {
        tmp_path: &'a Path,
        target: &'a Path,
    },
    /// Half of the buffer is written and flushed into `tmp_path`.
    MidWrite {
        tmp_path: &'a Path,
        target: &'a Path,
        bytes_written: usize,
    },
    BeforeExpectedCheck {
        tmp_path: &'a Path,
        target: &'a Path,
    },
    BeforeRename {
        tmp_path: &'a Path,
        target: &'a Path,
    },
    BeforeDirSync {
        target: &'a Path,
        parent: &'a Path,
    },
}

/// What the hook wants the pipeline to do next.
#[derive(Debug)]
pub enum FailpointAction {
    Continue,
    /// Behave as if the step at this site failed with this OS error.
    FailIo(io::Error),
    /// Return this error verbatim.
    FailAtomic(AtomicWriteError),
}

type Hook = Box<dyn FnMut(FailpointSite<'_>) -> FailpointAction>;

thread_local! {
    static HOOK: RefCell<Option<Hook>> = const { RefCell::new(None) };
    /// Id of the installed hook, 0 when none. Stays set while the hook is
    /// taken out of `HOOK` to run, so re-entrant writes see it as installed.
    static ACTIVE: Cell<u64> = const { Cell::new(0) };
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Clears the current thread's hook when dropped.
#[derive(Debug)]
pub struct FailpointGuard {
    id: u64,
}

impl Drop for FailpointGuard {
    fn drop(&mut self) {
        // A newer hook may have replaced ours; only clear what is still ours.
        let ours = ACTIVE
            .try_with(|active| {
                let ours = active.get() == self.id;
                if ours {
                    active.set(0);
                }
                ours
            })
            .unwrap_or(false);
        if ours {
            // Drop the closure outside the borrow, in case its captures care.
            let old = HOOK
                .try_with(|slot| slot.borrow_mut().take())
                .unwrap_or(None);
            drop(old);
        }
    }
}

/// Install `hook` for the current thread until the returned guard drops.
#[must_use = "the hook is removed as soon as the guard is dropped"]
pub fn install<F>(hook: F) -> FailpointGuard
where
    F: FnMut(FailpointSite<'_>) -> FailpointAction + 'static,
{
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let previous = HOOK.with(|slot| slot.borrow_mut().replace(Box::new(hook)));
    drop(previous);
    ACTIVE.with(|active| active.set(id));
    FailpointGuard { id }
}

/// True when the current thread has a hook installed.
pub(crate) fn is_installed() -> bool {
    ACTIVE.with(Cell::get) != 0
}

fn target_of<'a>(site: FailpointSite<'a>) -> &'a Path {
    match site {
        FailpointSite::BeforeWrite { target, .. }
        | FailpointSite::MidWrite { target, .. }
        | FailpointSite::BeforeExpectedCheck { target, .. }
        | FailpointSite::BeforeRename { target, .. }
        | FailpointSite::BeforeDirSync { target, .. } => target,
    }
}

fn stage_of(site: FailpointSite<'_>) -> WriteStage {
    match site {
        FailpointSite::BeforeWrite { .. } | FailpointSite::MidWrite { .. } => WriteStage::Write,
        FailpointSite::BeforeExpectedCheck { .. } => WriteStage::CheckExpected,
        FailpointSite::BeforeRename { .. } => WriteStage::Rename,
        FailpointSite::BeforeDirSync { .. } => WriteStage::SyncParentDir,
    }
}

/// Consult the hook at `site`.
///
/// The closure is taken out of its cell for the duration of the call so that
/// a hook which itself calls `write_atomic` (a simulated concurrent writer)
/// does not trip a `RefCell` re-entrancy panic.
pub(crate) fn trigger(site: FailpointSite<'_>) -> Result<(), AtomicWriteError> {
    let id = ACTIVE.with(Cell::get);
    if id == 0 {
        return Ok(());
    }
    let Some(mut hook) = HOOK.with(|slot| slot.borrow_mut().take()) else {
        return Ok(());
    };
    let action = hook(site);
    // Put the closure back unless its guard was dropped (or replaced) meanwhile.
    if ACTIVE.with(Cell::get) == id {
        HOOK.with(|slot| {
            let mut slot = slot.borrow_mut();
            if slot.is_none() {
                *slot = Some(hook);
            }
        });
    }
    match action {
        FailpointAction::Continue => Ok(()),
        FailpointAction::FailAtomic(err) => Err(err),
        FailpointAction::FailIo(err) => Err(match site {
            FailpointSite::BeforeDirSync { target, parent } => AtomicWriteError::PostRenameSync {
                path: target.to_path_buf(),
                parent: parent.to_path_buf(),
                message: err.to_string(),
            },
            other => classify_io_error(target_of(other), stage_of(other), err),
        }),
    }
}
