use std::fs::{self, File, Metadata};
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt, fchown};
use std::path::Path;

use super::error::{AtomicWriteError, WriteStage, classify_io_error};
use super::validate::target_created;

fn unsupported(err: &io::Error) -> bool {
    matches!(
        err.kind(),
        io::ErrorKind::Unsupported | io::ErrorKind::InvalidInput
    )
}

fn owner_differs(current: &Metadata, uid: u32, gid: u32) -> bool {
    (current.uid(), current.gid()) != (uid, gid)
}

pub(super) fn preserve_mode_and_ownership(file: &File, orig_meta: &Metadata) -> io::Result<()> {
    let uid = orig_meta.uid();
    let gid = orig_meta.gid();
    if owner_differs(&file.metadata()?, uid, gid)
        && let Err(err) = fchown(file, Some(uid), Some(gid))
    {
        if err.kind() == io::ErrorKind::PermissionDenied {
            if let Err(gid_err) = fchown(file, None, Some(gid))
                && gid_err.kind() != io::ErrorKind::PermissionDenied
                && !unsupported(&gid_err)
            {
                return Err(gid_err);
            }
        } else if !unsupported(&err) {
            return Err(err);
        }
    }
    let mode = orig_meta.mode() & 0o7777;
    match file.set_permissions(fs::Permissions::from_mode(mode)) {
        Err(err) if !unsupported(&err) => Err(err),
        _ => Ok(()),
    }
}

pub(super) fn replace_file(
    tmp: &Path,
    target: &Path,
    create_only: bool,
) -> Result<(), AtomicWriteError> {
    if create_only {
        match fs::hard_link(tmp, target) {
            Ok(()) => {
                let _ = fs::remove_file(tmp);
                return Ok(());
            }
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
                return Err(target_created(target));
            }
            Err(_) => return rename_unless_taken(tmp, target),
        }
    }
    fs::rename(tmp, target).map_err(|err| classify_io_error(target, WriteStage::Rename, err))
}

fn rename_unless_taken(tmp: &Path, target: &Path) -> Result<(), AtomicWriteError> {
    if target.try_exists().unwrap_or(false) {
        return Err(target_created(target));
    }
    fs::rename(tmp, target).map_err(|err| classify_io_error(target, WriteStage::Rename, err))
}

const EBADF: i32 = 9;

fn dir_fsync_unsupported(err: &io::Error) -> bool {
    unsupported(err) || err.raw_os_error() == Some(EBADF)
}

pub(super) fn sync_parent_dir(parent: &Path, target: &Path) -> Result<(), AtomicWriteError> {
    match File::open(parent).and_then(|dir| dir.sync_all()) {
        Err(err) if !dir_fsync_unsupported(&err) => Err(AtomicWriteError::PostRenameSync {
            path: target.to_path_buf(),
            parent: parent.to_path_buf(),
            message: err.to_string(),
        }),
        _ => Ok(()),
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn dir_fsync_refusals_are_not_failures() {
        for code in [errno::EINVAL, errno::EOPNOTSUPP, errno::ENOSYS, EBADF] {
            assert!(
                dir_fsync_unsupported(&io::Error::from_raw_os_error(code)),
                "errno {code}"
            );
        }
        assert!(dir_fsync_unsupported(&io::ErrorKind::Unsupported.into()));
    }

    #[test]
    fn unsupported_owner_and_mode_errors_are_ignored() {
        for code in [errno::EINVAL, errno::EOPNOTSUPP] {
            assert!(
                unsupported(&io::Error::from_raw_os_error(code)),
                "errno {code}"
            );
        }
        for code in [errno::EIO, errno::ENOSPC] {
            assert!(
                !unsupported(&io::Error::from_raw_os_error(code)),
                "errno {code}"
            );
        }
    }

    #[test]
    fn matching_ownership_skips_fchown() -> io::Result<()> {
        let meta = fs::metadata(std::env::temp_dir())?;
        assert!(!owner_differs(&meta, meta.uid(), meta.gid()));
        assert!(owner_differs(&meta, meta.uid().wrapping_add(1), meta.gid()));
        assert!(owner_differs(&meta, meta.uid(), meta.gid().wrapping_add(1)));
        Ok(())
    }

    #[test]
    fn dir_fsync_real_io_errors_still_fail() {
        for code in [errno::EIO, errno::ENOSPC] {
            assert!(
                !dir_fsync_unsupported(&io::Error::from_raw_os_error(code)),
                "errno {code}"
            );
        }
    }

    #[test]
    fn the_rename_fallback_reports_a_file_that_landed_in_between() -> io::Result<()> {
        let base = std::env::temp_dir().join(format!("medha-fallback-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base)?;
        let tmp = base.join("note.md.tmp");
        let target = base.join("note.md");
        fs::write(&tmp, b"mine")?;
        fs::write(&target, b"external")?;

        let err = rename_unless_taken(&tmp, &target).err();
        assert!(
            matches!(err, Some(AtomicWriteError::TargetModified { .. })),
            "{err:?}"
        );
        assert_eq!(fs::read(&target)?, b"external");
        assert!(tmp.exists());

        fs::remove_file(&target)?;
        rename_unless_taken(&tmp, &target).map_err(io::Error::other)?;
        assert_eq!(fs::read(&target)?, b"mine");
        assert!(!tmp.exists());
        fs::remove_dir_all(&base)
    }

    mod errno {
        pub const EIO: i32 = 5;
        pub const ENOSPC: i32 = 28;
        pub const EINVAL: i32 = 22;
        pub const ENOSYS: i32 = 38;
        pub const EOPNOTSUPP: i32 = 95;
    }
}
