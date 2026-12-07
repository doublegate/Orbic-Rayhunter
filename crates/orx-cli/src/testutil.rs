//! Test-only helpers.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A unique temporary directory that is removed when the guard is dropped --
/// including when the test panics -- so a test run never leaves directories
/// behind in `/tmp`. Derefs to `Path`.
pub struct TestDir(PathBuf);

impl TestDir {
    /// Create `<tmp>/orx-<label>-<pid>-<n>`, unique per call in this process.
    pub fn new(label: &str) -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("orx-{label}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("create test temp dir");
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
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            let p = d.to_path_buf();
            std::panic::panic_any(p);
        })
        .unwrap_err()
        .downcast::<PathBuf>()
        .unwrap();
        assert!(!path.exists(), "removed while unwinding");
    }
}
