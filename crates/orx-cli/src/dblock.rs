//! An exclusive lock on the `data/` database (T-OR-215).
//!
//! Every database file is written atomically (`subcmd::write_private`), but
//! `orx cells import`, `orx cells known-import` and `orx gps import` each read
//! the stored file, add to it and write it back. Two such runs at once could
//! each read the old file and the second write would drop the first run's
//! additions. Each of them therefore holds this lock from the read to the
//! write.
//!
//! The lock is an advisory `flock`-style exclusive lock (`File::try_lock`) on
//! `<db>/.lock`, a regular file created owner-only. A run that finds the lock
//! held retries for up to `WAIT` and then fails with a message naming the lock
//! file; it never proceeds unlocked. The lock is released when the returned
//! guard is dropped, and by the kernel if the process dies, so a crashed run
//! cannot leave the database locked.

use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How long a run waits for another to release the lock before failing.
pub const WAIT: Duration = Duration::from_secs(10);

const POLL: Duration = Duration::from_millis(100);

/// Held for as long as the database may be read and rewritten.
#[derive(Debug)]
pub struct DbLock {
    _file: File,
}

/// The lock file of database `db`.
pub fn lock_path(db: &Path) -> PathBuf {
    db.join(".lock")
}

/// Take the database lock, waiting up to `WAIT`.
pub fn lock(db: &Path) -> Result<DbLock, String> {
    lock_with(db, WAIT)
}

/// Take the database lock, waiting up to `wait` for another holder.
pub fn lock_with(db: &Path, wait: Duration) -> Result<DbLock, String> {
    // The database directory: created 0700 when missing, never a symlink (as
    // `subcmd::private_dir` treats it). Without trailing slashes: lstat of
    // `link/` follows the link and would miss it.
    // Byte-wise, so a non-UTF-8 name is kept intact (T-OR-228).
    let db_bare = crate::subcmd::without_trailing_slashes(db);
    let db = if db_bare.as_os_str().is_empty() {
        db
    } else {
        db_bare.as_path()
    };
    if std::fs::symlink_metadata(db).is_err() {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder
            .create(db)
            .map_err(|e| format!("create {}: {e}", db.display()))?;
    }
    let meta = std::fs::symlink_metadata(db).map_err(|e| format!("stat {}: {e}", db.display()))?;
    if !meta.file_type().is_dir() {
        return Err(format!(
            "{} is a symlink or not a directory; refusing to use it as the database",
            db.display()
        ));
    }
    let p = lock_path(db);
    // Never follow a planted symlink or open a FIFO.
    if let Ok(m) = std::fs::symlink_metadata(&p)
        && !m.file_type().is_file()
    {
        return Err(format!("{} is not a regular file", p.display()));
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let file = opts
        .open(&p)
        .map_err(|e| format!("open {}: {e}", p.display()))?;
    // What was opened must be the regular file now at that path: a symlink or FIFO
    // swapped in between the check above and the open is refused.
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let opened = file
            .metadata()
            .map_err(|e| format!("stat {}: {e}", p.display()))?;
        let at_path =
            std::fs::symlink_metadata(&p).map_err(|e| format!("stat {}: {e}", p.display()))?;
        if !opened.file_type().is_file()
            || !at_path.file_type().is_file()
            || (opened.dev(), opened.ino()) != (at_path.dev(), at_path.ino())
        {
            return Err(format!("{} is not a regular file", p.display()));
        }
    }
    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(DbLock { _file: file }),
            Err(TryLockError::WouldBlock) if start.elapsed() < wait => {
                std::thread::sleep(POLL.min(wait.saturating_sub(start.elapsed())));
            }
            Err(TryLockError::WouldBlock) => {
                return Err(format!(
                    "the database {} is in use by another orx run (lock {} held for more than {} s); \
                     wait for it to finish and run this again",
                    db.display(),
                    p.display(),
                    wait.as_secs()
                ));
            }
            Err(TryLockError::Error(e)) => {
                return Err(format!("lock {}: {e}", p.display()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> PathBuf {
        let d = std::env::temp_dir().join(format!("orx-dblock-{}", crate::subcmd::unique_suffix()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn a_second_lock_is_refused_while_the_first_is_held() {
        let d = db();
        let held = lock_with(&d, Duration::ZERO).unwrap();
        let e = lock_with(&d, Duration::from_millis(250)).unwrap_err();
        assert!(e.contains("in use by another orx run"), "{e}");
        drop(held);
        // A short wait, not zero: a child process another test spawns at this
        // moment can hold the inherited descriptor until its exec closes it.
        let again = lock_with(&d, Duration::from_secs(5));
        assert!(again.is_ok(), "released on drop: {again:?}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(lock_path(&d))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
            let mode = std::fs::metadata(&d).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_waiting_run_gets_the_lock_once_it_is_released() {
        let d = db();
        let held = lock_with(&d, Duration::ZERO).unwrap();
        let d2 = d.clone();
        let waiter = std::thread::spawn(move || lock_with(&d2, Duration::from_secs(5)).is_ok());
        std::thread::sleep(Duration::from_millis(300));
        drop(held);
        assert!(waiter.join().unwrap());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_lock_file_is_refused() {
        let d = db();
        std::fs::create_dir_all(&d).unwrap();
        std::os::unix::fs::symlink(d.join("elsewhere"), lock_path(&d)).unwrap();
        assert!(lock_with(&d, Duration::ZERO).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_db_dir_is_refused_even_with_a_trailing_slash() {
        let real = db();
        std::fs::create_dir_all(&real).unwrap();
        let link = real.with_extension("link");
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let slashed = std::path::PathBuf::from(format!("{}/", link.display()));
        assert!(lock_with(&link, Duration::ZERO).is_err());
        assert!(
            lock_with(&slashed, Duration::ZERO).is_err(),
            "link/ follows the link"
        );
        let _ = std::fs::remove_file(&link);
        let _ = std::fs::remove_dir_all(&real);
    }

    #[cfg(unix)]
    #[test]
    fn a_non_utf8_db_dir_with_a_trailing_slash_is_used_as_named() {
        use std::os::unix::ffi::OsStrExt;
        let base = db();
        std::fs::create_dir_all(&base).unwrap();
        let mut raw = base.as_os_str().as_bytes().to_vec();
        raw.extend_from_slice(b"/caf\xe9/");
        let slashed = PathBuf::from(std::ffi::OsStr::from_bytes(&raw));
        let held = lock_with(&slashed, Duration::ZERO).unwrap();
        // The directory created is the one named, not a lossy U+FFFD stand-in.
        let named = base.join(std::ffi::OsStr::from_bytes(b"caf\xe9"));
        assert!(lock_path(&named).is_file());
        assert_eq!(std::fs::read_dir(&base).unwrap().count(), 1);
        drop(held);
        let _ = std::fs::remove_dir_all(&base);
    }
}
