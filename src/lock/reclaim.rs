//! The `.lock.excl` sentinel: publishing it, judging a leftover one, taking it over.
//!
//! The sentinel is the fallback for filesystems that refuse advisory locks.
//! Two rules keep it from ever admitting two owners:
//!
//! * **A sentinel that exists is complete.** The record is written to a
//!   temporary file next to it and *published* with `hard_link`, which fails
//!   when the name is taken and never replaces anything. A process killed
//!   half-way leaves a temporary file, never a half-written sentinel.
//! * **A takeover only removes what it inspected.** Moving a sentinel aside is
//!   not atomic with checking it, so the moved file is checked again, and a
//!   record that turns out to be someone else's is put back. The aside is
//!   deleted only once the put-back has demonstrably succeeded.

use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::holder::{HolderInfo, local_boot_id, local_hostname, next_seq};
use super::stale::{HALF_WRITTEN_GRACE_SECS, StaleVerdict, assess_stale, mtime_age_secs};

// --- publishing ----------------------------------------------------------------

/// Whether [`publish_sentinel`] took the name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Published {
    Yes,
    /// Another sentinel is there; nothing was changed.
    Taken,
}

/// Put `holder`'s record at `excl` if the name is free, as one atomic step.
pub(super) fn publish_sentinel(excl: &Path, holder: &HolderInfo) -> io::Result<Published> {
    // A cheap look first, so a contended poll does not stage a file each time.
    // `hard_link` below is still the authority.
    if excl.symlink_metadata().is_ok() {
        return Ok(Published::Taken);
    }
    let mut json = serde_json::to_vec(holder).map_err(io::Error::other)?;
    json.push(b'\n');
    let staged = stage(excl, &json)?;
    let outcome = commit(&staged, excl, &json);
    let _ = fs::remove_file(&staged);
    outcome
}

/// A complete copy of the record in a fresh file beside `excl`.
fn stage(excl: &Path, json: &[u8]) -> io::Result<PathBuf> {
    let staged = sibling(excl, "tmp");
    let written = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&staged)
        .and_then(|mut file| file.write_all(json).and_then(|()| file.flush()));
    match written {
        Ok(()) => Ok(staged),
        Err(err) => {
            let _ = fs::remove_file(&staged);
            Err(err)
        }
    }
}

/// Link the staged file in as the sentinel. A filesystem without hard links
/// falls back to [`create_in_place`], never to `rename`: `rename` replaces an
/// existing file on every platform, so two racing publishers would both win.
fn commit(staged: &Path, excl: &Path, json: &[u8]) -> io::Result<Published> {
    match fs::hard_link(staged, excl) {
        Ok(()) => Ok(Published::Yes),
        Err(err) if err.kind() == ErrorKind::AlreadyExists => Ok(Published::Taken),
        Err(_) => create_in_place(excl, json),
    }
}

/// `O_CREAT | O_EXCL` and write: exclusive, but not atomic with its content.
/// Only used where hard links are unavailable; an empty sentinel left by a
/// crash here is reclaimed by [`assess_sentinel`] after a short grace.
fn create_in_place(excl: &Path, json: &[u8]) -> io::Result<Published> {
    let mut file = match OpenOptions::new().write(true).create_new(true).open(excl) {
        Ok(file) => file,
        Err(err) if err.kind() == ErrorKind::AlreadyExists => return Ok(Published::Taken),
        Err(err) => return Err(err),
    };
    if let Err(err) = file.write_all(json).and_then(|()| file.flush()) {
        drop(file);
        let _ = fs::remove_file(excl);
        return Err(err);
    }
    Ok(Published::Yes)
}

/// `<excl>.<kind>.<pid>.<seq>`, a name no other process or call will pick.
fn sibling(excl: &Path, kind: &str) -> PathBuf {
    let name = excl
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    excl.with_file_name(format!(
        "{name}.{kind}.{}.{}",
        std::process::id(),
        next_seq()
    ))
}

// --- inspecting ------------------------------------------------------------------

/// What a read of the sentinel found.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Seen {
    Record(HolderInfo),
    /// Zero bytes: a writer of an older version died between creating the file
    /// and writing the record. Identified by its mtime, so a different empty
    /// file is not mistaken for it.
    Empty {
        modified: Option<SystemTime>,
    },
    /// Missing, unreadable or not a record this version understands.
    Other,
}

impl Seen {
    /// Whether `self` and `other` are the same sentinel, as far as a takeover
    /// is concerned: the same acquisition, or the same empty file.
    fn is_same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Record(a), Self::Record(b)) => a.token == b.token,
            (Self::Empty { modified: a }, Self::Empty { modified: b }) => a == b,
            _ => false,
        }
    }
}

fn look(path: &Path) -> Seen {
    let Ok(bytes) = fs::read(path) else {
        return Seen::Other;
    };
    if bytes.is_empty() {
        let modified = fs::metadata(path).and_then(|meta| meta.modified()).ok();
        return Seen::Empty { modified };
    }
    serde_json::from_slice(&bytes).map_or(Seen::Other, Seen::Record)
}

/// The sentinel as read, and the verdict on whoever left it.
#[derive(Debug)]
pub(super) struct Assessment {
    pub holder: Option<HolderInfo>,
    pub verdict: StaleVerdict,
    seen: Seen,
}

/// Judge the sentinel at `excl`.
///
/// A readable record is judged by `assess_stale`. An *empty* sentinel has no
/// holder at all, so there is nobody to be alive: once it is older than
/// [`HALF_WRITTEN_GRACE_SECS`] it is `ProvablyDead`, and a younger one is
/// still taken for a writer mid-acquire. Anything unreadable but not empty
/// stays `Indeterminate`: it may be a newer version's record.
pub(super) fn assess_sentinel(excl: &Path) -> Assessment {
    let seen = look(excl);
    let (holder, verdict) = match &seen {
        Seen::Record(record) => (
            Some(record.clone()),
            assess_stale(
                Some(record),
                excl,
                &local_hostname(),
                local_boot_id().as_deref(),
            ),
        ),
        Seen::Empty { .. } => (None, assess_empty(excl)),
        Seen::Other => (None, assess_stale(None, excl, &local_hostname(), None)),
    };
    Assessment {
        holder,
        verdict,
        seen,
    }
}

fn assess_empty(excl: &Path) -> StaleVerdict {
    match mtime_age_secs(excl) {
        Some(age) if age >= HALF_WRITTEN_GRACE_SECS => StaleVerdict::ProvablyDead {
            reason: "empty sentinel: its writer died before publishing a record".to_owned(),
        },
        _ => assess_stale(None, excl, &local_hostname(), None),
    }
}

// --- taking over -----------------------------------------------------------------

/// The result of [`reclaim_dead`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reclaim {
    /// A dead holder's sentinel was removed: try to publish again at once.
    Taken,
    /// Not reclaimed, because the holder is not provably dead or the name
    /// changed hands. Whatever was displaced is back, or kept aside.
    Backoff,
}

/// Where a takeover is, for the tests that need to interleave a second process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// The sentinel was re-read and is still the one that was judged.
    Rechecked,
    /// The sentinel is moved aside and the name is free.
    Displaced,
}

/// Remove the sentinel at `excl` if, and only if, its holder is provably dead.
pub(super) fn reclaim_dead(excl: &Path) -> Reclaim {
    reclaim_with(excl, &|_| {})
}

fn reclaim_with(excl: &Path, at: &dyn Fn(Step)) -> Reclaim {
    let Assessment { verdict, seen, .. } = assess_sentinel(excl);
    let StaleVerdict::ProvablyDead { reason } = verdict else {
        return Reclaim::Backoff;
    };
    if !look(excl).is_same(&seen) {
        return Reclaim::Backoff;
    }
    at(Step::Rechecked);

    let aside = sibling(excl, "stale");
    if fs::rename(excl, &aside).is_err() {
        return Reclaim::Backoff;
    }
    at(Step::Displaced);

    if look(&aside).is_same(&seen) {
        let _ = fs::remove_file(&aside);
        eprintln!(
            "medha: reclaimed stale excl lock {} ({reason})",
            excl.display()
        );
        return Reclaim::Taken;
    }

    // The name changed hands after the check, so the file moved aside is a
    // live holder's. Put it back. Only a restore that worked lets the aside
    // go: if another process took the name meanwhile, the aside is the one copy
    // of the displaced record and stays, and we back off.
    if restore(&aside, excl) {
        let _ = fs::remove_file(&aside);
    } else {
        eprintln!(
            "medha: warning: another process took {} while a live record was moved aside; \
             that record is kept at {}",
            excl.display(),
            aside.display()
        );
    }
    Reclaim::Backoff
}

/// Give the moved-aside record its name back, without ever replacing a file.
fn restore(aside: &Path, excl: &Path) -> bool {
    match fs::hard_link(aside, excl) {
        Ok(()) => true,
        Err(err) if err.kind() == ErrorKind::AlreadyExists => false,
        Err(_) => fs::read(aside)
            .and_then(|bytes| create_in_place(excl, &bytes))
            .is_ok_and(|published| published == Published::Yes),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::error::Error;
    use std::fs::File;
    use std::time::Duration;

    use super::*;

    type TestResult = Result<(), Box<dyn Error>>;

    struct Dir(PathBuf);

    impl Dir {
        fn new(tag: &str) -> Result<Self, Box<dyn Error>> {
            let dir = std::env::temp_dir().join(format!(
                "medha-reclaim-{tag}-{}-{}",
                std::process::id(),
                next_seq()
            ));
            fs::create_dir_all(&dir)?;
            Ok(Self(dir))
        }

        fn excl(&self) -> PathBuf {
            self.0.join("abc.lock.excl")
        }

        fn names(&self) -> Result<Vec<String>, Box<dyn Error>> {
            let mut names = Vec::new();
            for entry in fs::read_dir(&self.0)? {
                names.push(entry?.file_name().to_string_lossy().into_owned());
            }
            names.sort();
            Ok(names)
        }

        fn asides(&self) -> Result<Vec<PathBuf>, Box<dyn Error>> {
            Ok(self
                .names()?
                .into_iter()
                .filter(|name| name.contains(".stale."))
                .map(|name| self.0.join(name))
                .collect())
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// A holder on this host. Pid 0 is never a running process, so `dead` is
    /// provably gone without spawning anything.
    fn record(pid: u32, token: &str) -> HolderInfo {
        HolderInfo {
            pid,
            hostname: local_hostname(),
            boot_id: None,
            cmd: "unit test".to_owned(),
            started_at: "2026-12-09 14:05".to_owned(),
            started_epoch: 1_796_000_000,
            vault: "/v".to_owned(),
            token: token.to_owned(),
        }
    }

    fn dead(token: &str) -> HolderInfo {
        record(0, token)
    }

    fn live(token: &str) -> HolderInfo {
        record(std::process::id(), token)
    }

    fn plant(path: &Path, holder: &HolderInfo) -> TestResult {
        fs::write(path, serde_json::to_vec(holder)?)?;
        Ok(())
    }

    fn token_at(path: &Path) -> Option<String> {
        match look(path) {
            Seen::Record(found) => Some(found.token),
            Seen::Empty { .. } | Seen::Other => None,
        }
    }

    fn age(path: &Path, secs: u64) -> TestResult {
        let then = SystemTime::now() - Duration::from_secs(secs);
        File::options().write(true).open(path)?.set_modified(then)?;
        Ok(())
    }

    #[test]
    fn a_crash_between_staging_and_linking_leaves_no_sentinel() -> TestResult {
        let dir = Dir::new("crash")?;
        let excl = dir.excl();
        // The old code died here with an empty `.lock.excl`; the new code has
        // only written a temporary file by this point.
        let json = serde_json::to_vec(&live("a"))?;
        let staged = stage(&excl, &json)?;
        assert!(staged.exists());
        assert!(!excl.exists(), "nothing is published before the link");
        assert!(matches!(
            assess_sentinel(&excl).verdict,
            StaleVerdict::Indeterminate { .. }
        ));

        // The next process finds the name free and takes it at once.
        assert_eq!(publish_sentinel(&excl, &live("b"))?, Published::Yes);
        assert_eq!(token_at(&excl).as_deref(), Some("b"));
        Ok(())
    }

    #[test]
    fn publishing_leaves_a_complete_record_and_no_temporary_file() -> TestResult {
        let dir = Dir::new("publish")?;
        assert_eq!(publish_sentinel(&dir.excl(), &live("a"))?, Published::Yes);
        assert_eq!(token_at(&dir.excl()).as_deref(), Some("a"));
        assert_eq!(dir.names()?, ["abc.lock.excl"]);
        Ok(())
    }

    #[test]
    fn publishing_onto_a_taken_name_changes_nothing() -> TestResult {
        let dir = Dir::new("taken")?;
        let excl = dir.excl();
        plant(&excl, &live("first"))?;
        let before = fs::read(&excl)?;
        assert_eq!(publish_sentinel(&excl, &live("second"))?, Published::Taken);
        // The staged path too: the cheap look is skipped and `hard_link` decides.
        let json = serde_json::to_vec(&live("third"))?;
        let staged = stage(&excl, &json)?;
        assert_eq!(commit(&staged, &excl, &json)?, Published::Taken);
        fs::remove_file(staged)?;
        assert_eq!(fs::read(&excl)?, before);
        assert_eq!(dir.names()?, ["abc.lock.excl"]);
        Ok(())
    }

    #[test]
    fn the_in_place_fallback_is_still_exclusive() -> TestResult {
        let dir = Dir::new("inplace")?;
        let excl = dir.excl();
        let json = serde_json::to_vec(&live("a"))?;
        assert_eq!(create_in_place(&excl, &json)?, Published::Yes);
        let other = serde_json::to_vec(&live("b"))?;
        assert_eq!(create_in_place(&excl, &other)?, Published::Taken);
        assert_eq!(token_at(&excl).as_deref(), Some("a"));
        Ok(())
    }

    #[test]
    fn an_empty_sentinel_is_reclaimable_once_past_the_grace_and_not_before() -> TestResult {
        let dir = Dir::new("empty")?;
        let excl = dir.excl();
        fs::write(&excl, b"")?;

        let fresh = assess_sentinel(&excl);
        assert!(fresh.holder.is_none());
        assert!(
            matches!(fresh.verdict, StaleVerdict::Indeterminate { .. }),
            "a writer of an older version may be mid-acquire: {:?}",
            fresh.verdict
        );
        assert_eq!(reclaim_dead(&excl), Reclaim::Backoff);
        assert!(excl.exists());

        age(&excl, HALF_WRITTEN_GRACE_SECS + 5)?;
        let old = assess_sentinel(&excl);
        assert!(old.holder.is_none());
        assert!(
            matches!(old.verdict, StaleVerdict::ProvablyDead { .. }),
            "{:?}",
            old.verdict
        );
        assert_eq!(reclaim_dead(&excl), Reclaim::Taken);
        assert!(!excl.exists());
        assert!(dir.asides()?.is_empty());
        Ok(())
    }

    #[test]
    fn a_truncated_non_empty_sentinel_is_never_reclaimed() -> TestResult {
        let dir = Dir::new("garbled")?;
        let excl = dir.excl();
        fs::write(&excl, b"{\"pid\":")?;
        age(&excl, 3600)?;
        assert!(matches!(
            assess_sentinel(&excl).verdict,
            StaleVerdict::Indeterminate { .. }
        ));
        assert_eq!(reclaim_dead(&excl), Reclaim::Backoff);
        assert!(excl.exists());
        Ok(())
    }

    #[test]
    fn a_dead_record_is_taken_and_leaves_nothing_behind() -> TestResult {
        let dir = Dir::new("take")?;
        let excl = dir.excl();
        plant(&excl, &dead("gone"))?;
        assert_eq!(reclaim_dead(&excl), Reclaim::Taken);
        assert_eq!(dir.names()?, Vec::<String>::new());
        Ok(())
    }

    #[test]
    fn a_live_record_is_never_taken() -> TestResult {
        let dir = Dir::new("alive")?;
        let excl = dir.excl();
        plant(&excl, &live("mine"))?;
        assert_eq!(reclaim_dead(&excl), Reclaim::Backoff);
        assert_eq!(token_at(&excl).as_deref(), Some("mine"));
        Ok(())
    }

    /// Between the re-check and the rename another process reclaims the dead
    /// sentinel and publishes its own live one, so the rename moves a live
    /// record aside. With the name free the put-back works: the live record is
    /// back, nothing is left over, and the takeover backs off.
    #[test]
    fn a_swapped_in_live_record_is_put_back_and_the_takeover_backs_off() -> TestResult {
        let dir = Dir::new("swap")?;
        let excl = dir.excl();
        plant(&excl, &dead("gone"))?;
        let swapped = Cell::new(false);
        let outcome = reclaim_with(&excl, &|step| {
            if step == Step::Rechecked {
                let ok = fs::remove_file(&excl)
                    .and_then(|()| fs::write(&excl, serde_json::to_vec(&live("second"))?))
                    .is_ok();
                swapped.set(ok);
            }
        });
        assert!(swapped.get(), "the interleaving must have happened");
        assert_eq!(outcome, Reclaim::Backoff);
        assert_eq!(token_at(&excl).as_deref(), Some("second"));
        assert!(
            dir.asides()?.is_empty(),
            "a successful restore removes the aside"
        );
        Ok(())
    }

    /// The same interleaving, and then a third process wins the free name
    /// before the put-back. The restore fails, so the first process must back
    /// off and must NOT delete the aside: it holds the displaced live holder's
    /// record, the only copy of it.
    #[test]
    fn a_lost_restore_backs_off_and_keeps_the_live_holders_record() -> TestResult {
        let dir = Dir::new("lost")?;
        let excl = dir.excl();
        plant(&excl, &dead("gone"))?;
        let swapped = Cell::new(false);
        let won = Cell::new(false);
        let outcome = reclaim_with(&excl, &|step| match step {
            Step::Rechecked => {
                let ok = fs::remove_file(&excl)
                    .and_then(|()| fs::write(&excl, serde_json::to_vec(&live("second"))?))
                    .is_ok();
                swapped.set(ok);
            }
            Step::Displaced => {
                let free = !excl.exists();
                let published = publish_sentinel(&excl, &live("third"));
                won.set(free && matches!(published, Ok(Published::Yes)));
            }
        });
        assert!(
            swapped.get() && won.get(),
            "the interleaving must have happened"
        );
        assert_eq!(outcome, Reclaim::Backoff, "a lost restore is not a success");
        assert_eq!(
            token_at(&excl).as_deref(),
            Some("third"),
            "the winner's record is not overwritten"
        );
        let asides = dir.asides()?;
        assert_eq!(asides.len(), 1, "{asides:?}");
        assert_eq!(
            token_at(&asides[0]).as_deref(),
            Some("second"),
            "the displaced live record survives"
        );
        Ok(())
    }
}
