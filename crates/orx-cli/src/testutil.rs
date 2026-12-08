//! Test-only helpers.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A unique temporary directory that is removed when the guard is dropped --
/// including when the test panics -- so a test run never leaves directories
/// behind in `/tmp`. Derefs to `Path`.
///
/// Bind it to a variable: `TestDir::new("x").join("y")` drops the guard (and
/// the directory) at the end of that statement.
#[must_use = "the directory is removed as soon as the TestDir is dropped; bind it to a variable"]
pub struct TestDir(PathBuf);

impl TestDir {
    /// Create `<tmp>/orx-<label>-<pid>-<n>`, unique per call in this process.
    /// A stale entry at that path (an earlier run whose PID was reused) is
    /// cleared first; the directory itself is then created with `create_dir`, so
    /// any other collision fails loudly instead of sharing an existing path.
    pub fn new(label: &str) -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("orx-{label}-{}-{n}", std::process::id()));
        remove_tree(&p);
        std::fs::create_dir(&p).expect("create test temp dir");
        TestDir(p)
    }
}

impl std::ops::Deref for TestDir {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<Path> for TestDir {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        remove_tree(&self.0);
    }
}

/// Remove `p` (a directory tree, a file or a symlink). If a test left a
/// directory without owner write/exec permission (to force a write failure)
/// the first attempt fails; restore owner permissions throughout and retry.
fn remove_tree(p: &Path) {
    let Ok(meta) = std::fs::symlink_metadata(p) else {
        return;
    };
    if !meta.is_dir() {
        let _ = std::fs::remove_file(p);
        return;
    }
    if std::fs::remove_dir_all(p).is_ok() {
        return;
    }
    restore_owner_perms(p);
    let _ = std::fs::remove_dir_all(p);
}

fn restore_owner_perms(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let Ok(meta) = std::fs::symlink_metadata(dir) else {
        return;
    };
    if !meta.is_dir() {
        return;
    }
    let mode = meta.permissions().mode() | 0o700;
    let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(mode));
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            restore_owner_perms(&e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn test_dir_is_removed_on_drop_and_on_panic() {
        let kept;
        {
            let d = TestDir::new("testutil");
            std::fs::write(d.join("f"), b"x").unwrap();
            kept = d.to_path_buf();
            assert!(kept.is_dir());
        }
        assert!(!kept.exists(), "removed on drop");
        let path = std::panic::catch_unwind(|| {
            let d = TestDir::new("testutil-panic");
            std::fs::write(d.join("f"), b"x").unwrap();
            assert!(d.is_dir());
            std::panic::panic_any(d.to_path_buf());
        })
        .unwrap_err()
        .downcast::<PathBuf>()
        .unwrap();
        assert!(!path.exists(), "a non-empty dir is removed while unwinding");
    }

    #[test]
    fn test_dir_is_removed_even_when_left_read_only() {
        let kept;
        {
            let d = TestDir::new("testutil-ro");
            let sub = d.join("sub");
            std::fs::create_dir(&sub).unwrap();
            std::fs::write(sub.join("f"), b"x").unwrap();
            std::fs::set_permissions(&sub, std::fs::Permissions::from_mode(0o500)).unwrap();
            kept = d.to_path_buf();
        }
        assert!(
            !kept.exists(),
            "a read-only subdirectory does not leak the tree"
        );
    }
}
