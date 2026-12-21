use std::sync::Mutex;
use std::time::Duration;

use super::{Ctx, MedhaError, lock};

const RETRIES: u32 = 3;
const BACKOFF: Duration = Duration::from_millis(50);

pub(super) fn refs<T>(ctx: &Ctx, op: impl FnOnce() -> T) -> T {
    static REFS: Mutex<()> = Mutex::new(());
    let _guard = (ctx.args.parallel.unwrap_or(1) > 1).then(|| {
        REFS.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    });
    op()
}

pub(super) fn transient(message: &str) -> bool {
    message.contains("lock timed out after ") || crate::worktree::contention(message)
}

pub(super) fn step<T>(
    parallel: bool,
    mut op: impl FnMut() -> Result<T, MedhaError>,
) -> Result<T, MedhaError> {
    let mut result = op();
    if parallel {
        for attempt in 1..=RETRIES {
            if !result
                .as_ref()
                .is_err_and(|err| transient(&err.to_string()))
            {
                break;
            }
            std::thread::sleep(BACKOFF * attempt);
            if lock::is_interrupted() {
                return Err(MedhaError::Interrupted("interrumpido".into()));
            }
            result = op();
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retries_only_parallel_contention_and_bounds_backoff() {
        for (parallel, message, want) in [
            (true, "lock timed out after 0s: vault", 4),
            (true, "fatal: Unable to create 'foo.lock': File exists", 4),
            (
                true,
                "error: could not lock config file .git/config: File exists",
                4,
            ),
            (false, "lock timed out after 0s: vault", 1),
            (true, "task already in progress", 1),
            (
                true,
                "cannot lock ref: refs/heads/task exists; cannot create",
                1,
            ),
            (
                true,
                "could not lock config file .git/config: Permission denied",
                1,
            ),
        ] {
            let mut attempts = 0;
            let _: Result<(), _> = step(parallel, || {
                attempts += 1;
                Err(MedhaError::Conflict(message.into()))
            });
            assert_eq!(attempts, want);
        }
    }
}
